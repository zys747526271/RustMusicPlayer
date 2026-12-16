//! 封面呼吸光圈的音频驱动分析。
//!
//! 两种可切换、可关闭的分析器：
//! - `Rms`：能量探针，取短时窗口均方根，跟随整体响度起伏。CPU 近乎为零。
//! - `Fft`：频段驱动，用 `rustfft` 把单声道混合信号做 1024 点 FFT，拆成
//!   低 / 中 / 高三个频段，低频驱动外扩、高频驱动亮度，对鼓点与人声更敏感。
//! - `Off`：完全关闭，音效链不插入任何分析节点，零开销。
//!
//! 音频线程只写原子量，UI 线程只读，互不阻塞；切换模式通过共享的
//! `Arc<RwLock<GlowDriver>>` 完成，无需重新播放当前曲目。

use rodio::{ChannelCount, Sample, SampleRate, Source};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// 呼吸光圈的驱动方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GlowDriver {
    /// 关闭：整圈光晕都不绘制，零开销。
    Off,
    /// 正常呼吸：按固定时间正弦缓慢起伏，不读取音频数据。
    #[default]
    Normal,
    /// RMS 能量探针：跟随整体音量，成本极低。
    Rms,
    /// FFT 频段驱动：低频推外扩、高频提亮度，成本中等。
    Fft,
}

impl GlowDriver {
    pub const ALL: [GlowDriver; 4] = [
        GlowDriver::Off,
        GlowDriver::Normal,
        GlowDriver::Rms,
        GlowDriver::Fft,
    ];

    pub fn parse(value: &str) -> Self {
        match value {
            // 新语义：none = 整圈关闭。
            "none" => GlowDriver::Off,
            // 兼容 v2.0.0：旧配置里 "off" 表示「按时间正弦呼吸」，即现在的 Normal，
            // 所以 off / normal / 缺省都落到 Normal，升级不会让已有光圈突然消失。
            "off" | "normal" => GlowDriver::Normal,
            "rms" => GlowDriver::Rms,
            "fft" => GlowDriver::Fft,
            _ => GlowDriver::Normal,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            GlowDriver::Off => "none",
            GlowDriver::Normal => "off",
            GlowDriver::Rms => "rms",
            GlowDriver::Fft => "fft",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GlowDriver::Off => "关闭光圈",
            GlowDriver::Normal => "正常呼吸",
            GlowDriver::Rms => "RMS 能量探针",
            GlowDriver::Fft => "FFT 频段驱动",
        }
    }

    /// 选择后提示与设置弹窗里的说明：视觉效果与性能成本都写清楚。
    pub fn description(self) -> &'static str {
        match self {
            GlowDriver::Off => "整圈光晕完全关闭，封面周围不再有彩色光圈，最省电。",
            GlowDriver::Normal => "光圈按固定节奏缓慢柔和地呼吸，不读取音频数据，零额外开销。",
            GlowDriver::Rms => {
                "取 10ms 窗口的整体响度，音量越大光晕越亮越外扩；经慢速平滑，柔和跟随、几乎不占 CPU。"
            }
            GlowDriver::Fft => {
                "1024 点频谱拆成低/中/高频：鼓点推动外扩、高频提升亮度；经慢速平滑，节奏感强、CPU 占用中等。"
            }
        }
    }
}

/// 音频线程写、UI 线程读的分析结果。全部用原子量存 f32 位模式，读写无锁。
#[derive(Default)]
pub struct AnalysisSnapshot {
    /// 驱动光圈的脉冲值（0~1）。RMS 模式为平滑后能量，FFT 模式为频段加权和。
    pulse: AtomicU32,
    /// 低频能量（0~1），仅 FFT 模式写入。
    bass: AtomicU32,
    /// 中频能量（0~1），仅 FFT 模式写入。
    mid: AtomicU32,
    /// 高频能量（0~1），仅 FFT 模式写入。
    treble: AtomicU32,
}

impl AnalysisSnapshot {
    fn set(atom: &AtomicU32, value: f32) {
        atom.store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    fn get(atom: &AtomicU32) -> f32 {
        f32::from_bits(atom.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    pub fn pulse(&self) -> f32 {
        Self::get(&self.pulse)
    }

    // 频段读数供 UI 未来做更细的视觉反馈（如低频脉冲描边）；当前 pulse 已聚合三者。
    #[allow(dead_code)]
    pub fn bass(&self) -> f32 {
        Self::get(&self.bass)
    }

    #[allow(dead_code)]
    pub fn mid(&self) -> f32 {
        Self::get(&self.mid)
    }

    #[allow(dead_code)]
    pub fn treble(&self) -> f32 {
        Self::get(&self.treble)
    }

    fn reset(&self) {
        Self::set(&self.pulse, 0.0);
        Self::set(&self.bass, 0.0);
        Self::set(&self.mid, 0.0);
        Self::set(&self.treble, 0.0);
    }

    pub(crate) fn publish_simple(&self, pulse: f32) {
        Self::set(&self.pulse, pulse);
    }

    pub(crate) fn publish_bands(&self, bass: f32, mid: f32, treble: f32, pulse: f32) {
        Self::set(&self.bass, bass);
        Self::set(&self.mid, mid);
        Self::set(&self.treble, treble);
        Self::set(&self.pulse, pulse);
    }
}

/// FFT 窗口长度：48kHz 下每点约 46.9Hz，21ms 一帧，兼顾鼓点响应与频率分辨率。
const FFT_SIZE: usize = 1024;

/// FFT 初始化产物：频谱器 + Hann 窗 + 复用的变换缓冲。
type FftParts = (Option<Arc<dyn Fft<f32>>>, Vec<f32>, Vec<Complex<f32>>);

/// 把线性幅度映射到 0~1，留足动态余量避免普通音量就顶满。
fn scaled(amplitude: f32, gain: f32) -> f32 {
    (amplitude * gain).clamp(0.0, 1.0)
}

/// 挂在音效链最外层的分析节点：透传采样，同时按当前驱动做分析。
pub struct AnalysisTap<S> {
    inner: S,
    snapshot: Arc<AnalysisSnapshot>,
    driver: Arc<RwLock<GlowDriver>>,
    channels: usize,
    sample_rate: usize,

    active: GlowDriver,
    sync_tick: usize,

    // RMS 状态
    rms_sum: f64,
    rms_count: usize,
    smooth_rms: f32,

    // FFT 状态
    fft: Option<Arc<dyn Fft<f32>>>,
    hann: Vec<f32>,
    fft_buf: Vec<Complex<f32>>,
    fft_pos: usize,
    smooth_bass: f32,
    smooth_mid: f32,
    smooth_treble: f32,
}

impl<S> AnalysisTap<S>
where
    S: Source,
{
    pub fn new(inner: S, snapshot: Arc<AnalysisSnapshot>, driver: Arc<RwLock<GlowDriver>>) -> Self {
        let channels = inner.channels().get() as usize;
        let sample_rate = inner.sample_rate().get() as usize;
        let active = driver.read().map(|d| *d).unwrap_or_default();
        let (fft, hann, fft_buf) = if active == GlowDriver::Fft {
            Self::build_fft()
        } else {
            (None, Vec::new(), Vec::new())
        };
        Self {
            inner,
            snapshot,
            driver,
            channels,
            sample_rate,
            active,
            sync_tick: 0,
            rms_sum: 0.0,
            rms_count: 0,
            smooth_rms: 0.0,
            fft,
            hann,
            fft_buf,
            fft_pos: 0,
            smooth_bass: 0.0,
            smooth_mid: 0.0,
            smooth_treble: 0.0,
        }
    }

    fn build_fft() -> FftParts {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        // Hann 窗：降低谱泄漏，让频段能量更稳定。
        let hann: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (FFT_SIZE - 1) as f32).cos())
            .collect();
        let buf = vec![Complex::new(0.0f32, 0.0f32); FFT_SIZE];
        (Some(fft), hann, buf)
    }

    /// 每 512 个采样同步一次驱动：切换延迟约 10ms，避免每采样都加锁。
    fn sync_driver(&mut self) {
        let next = self.driver.read().map(|d| *d).unwrap_or_default();
        if next == self.active {
            return;
        }
        self.active = next;
        self.snapshot.reset();
        self.rms_sum = 0.0;
        self.rms_count = 0;
        self.smooth_rms = 0.0;
        self.fft_pos = 0;
        self.smooth_bass = 0.0;
        self.smooth_mid = 0.0;
        self.smooth_treble = 0.0;
        if next == GlowDriver::Fft && self.fft.is_none() {
            let (fft, hann, buf) = Self::build_fft();
            self.fft = fft;
            self.hann = hann;
            self.fft_buf = buf;
        }
    }

    fn tap_rms(&mut self, sample: Sample) {
        self.rms_sum += (sample as f64) * (sample as f64);
        self.rms_count += 1;
        // 约 10ms 发布一次（48kHz 立体声 ≈ 960 采样）。
        let window = (self.sample_rate * self.channels / 100).max(1);
        if self.rms_count >= window {
            let rms = (self.rms_sum / self.rms_count as f64).sqrt() as f32;
            self.rms_sum = 0.0;
            self.rms_count = 0;
            let pulse = scaled(rms, 3.2);
            // EMA 平滑：起落都柔和，避免光晕抖成频闪。
            self.smooth_rms = 0.68 * self.smooth_rms + 0.32 * pulse;
            self.snapshot.publish_simple(self.smooth_rms);
        }
    }

    fn tap_fft(&mut self, sample: Sample) {
        let Some(fft) = self.fft.clone() else {
            return;
        };
        let i = self.fft_pos.min(FFT_SIZE - 1);
        self.fft_buf[i] = Complex::new(sample * self.hann[i], 0.0);
        self.fft_pos += 1;
        if self.fft_pos < FFT_SIZE {
            return;
        }
        self.fft_pos = 0;
        fft.process(&mut self.fft_buf);

        let bin_hz = self.sample_rate as f32 / FFT_SIZE as f32;
        let band = |lo: f32, hi: f32| -> f32 {
            let from = (lo / bin_hz) as usize;
            let to = ((hi / bin_hz) as usize).min(FFT_SIZE / 2);
            if to <= from {
                return 0.0;
            }
            let sum: f32 = self.fft_buf[from..to].iter().map(|c| c.norm_sqr()).sum();
            (sum / (to - from) as f32).sqrt()
        };
        // 高频噪声底更弱，给更高的增益让高音也有可见反馈。
        let bass = scaled(band(20.0, 250.0), 0.28);
        let mid = scaled(band(250.0, 2_000.0), 0.40);
        let treble = scaled(band(2_000.0, 8_000.0), 0.75);
        self.smooth_bass = 0.62 * self.smooth_bass + 0.38 * bass;
        self.smooth_mid = 0.70 * self.smooth_mid + 0.30 * mid;
        self.smooth_treble = 0.74 * self.smooth_treble + 0.26 * treble;
        // 低频是外扩主力，高频提亮，中频做基础，避免静音段落完全黑掉。
        let pulse = self.smooth_bass * 0.55 + self.smooth_mid * 0.30 + self.smooth_treble * 0.15;
        self.snapshot
            .publish_bands(self.smooth_bass, self.smooth_mid, self.smooth_treble, pulse);
    }
}

impl<S> Iterator for AnalysisTap<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        match self.active {
            GlowDriver::Off | GlowDriver::Normal => {}
            GlowDriver::Rms => self.tap_rms(sample),
            GlowDriver::Fft => self.tap_fft(sample),
        }
        self.sync_tick += 1;
        if self.sync_tick >= 512 {
            self.sync_tick = 0;
            self.sync_driver();
        }
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for AnalysisTap<S>
where
    S: Source,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.fft_pos = 0;
        self.rms_sum = 0.0;
        self.rms_count = 0;
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_round_trip() {
        for driver in GlowDriver::ALL {
            assert_eq!(GlowDriver::parse(driver.key()), driver);
        }
        assert_eq!(GlowDriver::parse("nope"), GlowDriver::Normal);
        // 兼容旧配置：off 语义升级为「正常呼吸」，none 才是整圈关闭。
        assert_eq!(GlowDriver::parse("off"), GlowDriver::Normal);
        assert_eq!(GlowDriver::parse(""), GlowDriver::Normal);
        assert_eq!(GlowDriver::parse("none"), GlowDriver::Off);
    }

    #[test]
    fn snapshot_stores_fractional_bits() {
        let snap = AnalysisSnapshot::default();
        assert_eq!(snap.pulse(), 0.0);
        snap.publish_bands(0.25, 0.5, 0.75, 0.6);
        assert!((snap.bass() - 0.25).abs() < 1e-6);
        assert!((snap.mid() - 0.5).abs() < 1e-6);
        assert!((snap.treble() - 0.75).abs() < 1e-6);
        assert!((snap.pulse() - 0.6).abs() < 1e-6);
    }

    #[test]
    fn scaled_is_bounded() {
        assert_eq!(scaled(-1.0, 3.2), 0.0);
        assert_eq!(scaled(10.0, 3.2), 1.0);
        assert!(scaled(0.2, 3.2) > 0.0 && scaled(0.2, 3.2) < 1.0);
    }
}
