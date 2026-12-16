//! 音效：十段均衡器 + 前置增益 + 软限幅。
//!
//! 滤波器用 RBJ Audio EQ Cookbook 的峰值均衡（peaking EQ）双二阶系数，
//! 这是业界公用的公开公式（Web Audio API 的 BiquadFilterNode 也用同一套），
//! 因此不引入任何额外 crate，也不受第三方许可证约束。
//!
//! 均衡器作为 rodio 的 `Source` 包在解码器外面：解码 → 10 段滤波 → 前置增益 → 软限幅 → 播放。
//! 参数放在 `Arc<RwLock<_>>` 里，界面上拖动滑块立刻生效（源每 512 帧同步一次系数）。

use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// 十个频段（Hz），按倍频程分布，覆盖 31Hz ~ 16kHz。
pub const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

/// 各频段的 Q 值：低频宽一点，高频窄一点，听感更自然。
const QS: [f32; 10] = [0.7, 0.8, 0.9, 1.0, 1.0, 1.0, 1.0, 0.9, 0.85, 0.8];

/// 均衡器预设。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Flat,
    Pop,
    Rock,
    Vocal,
    Bass,
    Classical,
    Electronic,
}

impl Preset {
    pub const ALL: [Preset; 7] = [
        Preset::Flat,
        Preset::Pop,
        Preset::Rock,
        Preset::Vocal,
        Preset::Bass,
        Preset::Classical,
        Preset::Electronic,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Preset::Flat => "flat",
            Preset::Pop => "pop",
            Preset::Rock => "rock",
            Preset::Vocal => "vocal",
            Preset::Bass => "bass",
            Preset::Classical => "classical",
            Preset::Electronic => "electronic",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "pop" => Preset::Pop,
            "rock" => Preset::Rock,
            "vocal" => Preset::Vocal,
            "bass" => Preset::Bass,
            "classical" => Preset::Classical,
            "electronic" => Preset::Electronic,
            _ => Preset::Flat,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Preset::Flat => "原声",
            Preset::Pop => "流行",
            Preset::Rock => "摇滚",
            Preset::Vocal => "人声",
            Preset::Bass => "低音增强",
            Preset::Classical => "古典",
            Preset::Electronic => "电子",
        }
    }

    /// 各频段增益（dB）
    pub fn gains(self) -> [f32; 10] {
        match self {
            Preset::Flat => [0.0; 10],
            Preset::Pop => [1.5, 2.2, 1.4, 0.6, -0.4, 0.2, 1.2, 2.0, 2.4, 1.6],
            Preset::Rock => [4.0, 3.2, 2.0, 0.6, -1.2, -0.6, 1.6, 3.0, 3.6, 3.0],
            Preset::Vocal => [-2.5, -2.0, -0.8, 1.4, 3.2, 3.6, 2.6, 1.2, -0.6, -1.4],
            Preset::Bass => [6.0, 5.2, 3.6, 1.4, -0.8, -1.6, -1.2, -0.4, 0.4, 0.8],
            Preset::Classical => [1.0, 0.6, 0.2, 0.0, 0.0, -0.4, -0.8, -1.0, -0.6, -0.2],
            Preset::Electronic => [5.0, 4.2, 2.4, 0.6, -1.0, 0.4, 1.8, 3.2, 4.0, 3.6],
        }
    }
}

/// 均衡器参数。`version` 变更时音源重新计算系数。
#[derive(Clone, Debug)]
pub struct EqSettings {
    pub enabled: bool,
    pub preset: Preset,
    pub gains: [f32; 10],
    /// 前置增益（dB），用于补回均衡后的削波余量
    pub preamp: f32,
    /// 低音增强（dB，0~12）：90Hz 低架滤波器，独立于均衡器开关
    pub bass_boost: f32,
    /// 混响混合量（0~1）：Schroeder 梳状 + 全通网络，0 为直通
    pub reverb: f32,
    /// 立体声展宽（0~1）：中置/侧向处理，0 为直通，1 为最大展宽
    pub stereo_width: f32,
    pub version: u64,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: Preset::Flat,
            gains: [0.0; 10],
            preamp: 0.0,
            bass_boost: 0.0,
            reverb: 0.0,
            stereo_width: 0.0,
            version: 1,
        }
    }
}

impl EqSettings {
    /// 应用预设（会覆盖手动增益）。
    pub fn apply_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.gains = preset.gains();
        self.version += 1;
    }

    /// 拖动某个频段：自动切换成「自定义」，预设名保留 Flat 语义。
    pub fn set_band(&mut self, band: usize, gain: f32) {
        if band < BANDS.len() {
            self.gains[band] = gain.clamp(-12.0, 12.0);
            self.version += 1;
        }
    }

    pub fn set_preamp(&mut self, preamp: f32) {
        self.preamp = preamp.clamp(-12.0, 12.0);
        self.version += 1;
    }

    pub fn set_bass_boost(&mut self, gain: f32) {
        self.bass_boost = gain.clamp(0.0, 12.0);
        self.version += 1;
    }

    pub fn set_reverb(&mut self, mix: f32) {
        self.reverb = mix.clamp(0.0, 1.0);
        self.version += 1;
    }

    pub fn set_stereo_width(&mut self, width: f32) {
        self.stereo_width = width.clamp(0.0, 1.0);
        self.version += 1;
    }

    fn preamp_factor(&self) -> f32 {
        if self.enabled {
            10f32.powf(self.preamp / 20.0)
        } else {
            1.0
        }
    }
}

/// 单通道的双二阶滤波器状态（Direct Form I）。
#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn set_peaking(&mut self, sample_rate: f32, freq: f32, q: f32, gain_db: f32) {
        let freq = freq.clamp(20.0, sample_rate * 0.45);
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = std::f32::consts::TAU * freq / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / a;
        self.b0 = (1.0 + alpha * a) / a0;
        self.b1 = (-2.0 * cos) / a0;
        self.b2 = (1.0 - alpha * a) / a0;
        self.a1 = (-2.0 * cos) / a0;
        self.a2 = (1.0 - alpha / a) / a0;
    }

    /// RBJ 低架滤波器（low shelf）：抬升 / 衰减低频段，边界频率 90Hz。
    fn set_low_shelf(&mut self, sample_rate: f32, freq: f32, gain_db: f32) {
        let freq = freq.clamp(20.0, sample_rate * 0.45);
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = std::f32::consts::TAU * freq / sample_rate;
        let (sin, cos) = w0.sin_cos();
        // S = 1 的 shelf slope
        let alpha = sin * std::f32::consts::FRAC_1_SQRT_2;
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cos + two_sqrt_a_alpha;
        self.b0 = a * ((a + 1.0) - (a - 1.0) * cos + two_sqrt_a_alpha) / a0;
        self.b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos) / a0;
        self.b2 = a * ((a + 1.0) - (a - 1.0) * cos - two_sqrt_a_alpha) / a0;
        self.a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos) / a0;
        self.a2 = ((a + 1.0) + (a - 1.0) * cos - two_sqrt_a_alpha) / a0;
    }

    fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }

    fn process(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = input;
        self.y2 = self.y1;
        self.y1 = output;
        output
    }
}

/// 软限幅：超过阈值后平滑压缩，避免均衡抬升造成的数字削波爆音。
fn soft_clip(sample: f32) -> f32 {
    const THRESHOLD: f32 = 0.92;
    let magnitude = sample.abs();
    if magnitude <= THRESHOLD {
        sample
    } else {
        let over = (magnitude - THRESHOLD) / (1.0 - THRESHOLD);
        let shaped = THRESHOLD + (1.0 - THRESHOLD) * over.tanh();
        shaped.copysign(sample)
    }
}

/// 均衡器音源：包在解码器外面。
pub struct Equalizer<S> {
    inner: S,
    settings: Arc<RwLock<EqSettings>>,
    version: u64,
    channels: u16,
    sample_rate: f32,
    /// 每通道一组滤波器
    filters: Vec<Vec<Biquad>>,
    channel: usize,
    preamp: f32,
    counter: usize,
    /// 均衡关闭且前置增益为 0dB 时直通，省掉每采样 10 段滤波与软限幅。
    bypass: bool,
}

impl<S> Equalizer<S>
where
    S: Source,
{
    pub fn new(inner: S, settings: Arc<RwLock<EqSettings>>) -> Self {
        let channels = inner.channels().get();
        let sample_rate = inner.sample_rate().get() as f32;
        let snapshot = settings.read().map(|s| s.clone()).unwrap_or_default();
        let mut eq = Self {
            inner,
            settings,
            version: 0,
            channels,
            sample_rate,
            filters: vec![vec![Biquad::default(); BANDS.len()]; channels.max(1) as usize],
            channel: 0,
            preamp: 1.0,
            counter: 0,
            bypass: true,
        };
        eq.rebuild(&snapshot);
        eq
    }

    fn rebuild(&mut self, settings: &EqSettings) {
        self.version = settings.version;
        self.preamp = settings.preamp_factor();
        // 关闭或全部频段归零且无前置增益时，输出与输入完全相同，直接走直通分支。
        self.bypass = !settings.enabled
            || (settings.gains.iter().all(|gain| *gain == 0.0) && settings.preamp.abs() < 0.01);
        for channel in &mut self.filters {
            for (band, filter) in channel.iter_mut().enumerate() {
                let gain = if settings.enabled {
                    settings.gains[band]
                } else {
                    0.0
                };
                filter.set_peaking(self.sample_rate, BANDS[band], QS[band], gain);
                // 参数切换时清空历史状态，避免从直通切回滤波的瞬间残留拖音。
                filter.x1 = 0.0;
                filter.x2 = 0.0;
                filter.y1 = 0.0;
                filter.y2 = 0.0;
            }
        }
    }

    /// 每 512 帧同步一次参数，实现界面拖动实时生效。
    fn sync(&mut self) {
        let Ok(settings) = self.settings.read() else {
            return;
        };
        if settings.version != self.version {
            let snapshot = settings.clone();
            drop(settings);
            self.rebuild(&snapshot);
        }
    }
}

impl<S> Iterator for Equalizer<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        if self.counter >= 512 {
            self.counter = 0;
            self.sync();
        }
        self.counter += 1;
        let channel = self.channel;
        self.channel = (self.channel + 1) % self.channels.max(1) as usize;
        if self.bypass {
            return Some(sample);
        }
        let mut value = sample * self.preamp;
        if let Some(filters) = self.filters.get_mut(channel) {
            for filter in filters.iter_mut() {
                value = filter.process(value);
            }
        }
        Some(soft_clip(value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for Equalizer<S>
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
        // 跳转后滤波器历史已无意义，清空状态避免残留拖音
        for channel in &mut self.filters {
            for filter in channel.iter_mut() {
                filter.x1 = 0.0;
                filter.x2 = 0.0;
                filter.y1 = 0.0;
                filter.y2 = 0.0;
            }
        }
        self.inner.try_seek(pos)
    }
}

/// 低音增强：90Hz 低架滤波器，独立于十段均衡器开关。
///
/// 参数与均衡器共用 `Arc<RwLock<EqSettings>>`，界面拖动滑块时每 512 帧同步一次。
pub struct BassBoost<S> {
    inner: S,
    settings: Arc<RwLock<EqSettings>>,
    version: u64,
    filters: Vec<Biquad>,
    channels: usize,
    sample_rate: f32,
    channel: usize,
    gain: f32,
    bypass: bool,
    counter: usize,
}

impl<S> BassBoost<S>
where
    S: Source,
{
    pub fn new(inner: S, settings: Arc<RwLock<EqSettings>>) -> Self {
        let channels = inner.channels().get().max(1) as usize;
        let sample_rate = inner.sample_rate().get() as f32;
        let snapshot = settings.read().map(|s| s.clone()).unwrap_or_default();
        let mut boost = Self {
            inner,
            settings,
            version: 0,
            filters: vec![Biquad::default(); channels],
            channels,
            sample_rate,
            channel: 0,
            gain: 0.0,
            bypass: true,
            counter: 0,
        };
        boost.rebuild(&snapshot);
        boost
    }

    fn rebuild(&mut self, settings: &EqSettings) {
        self.version = settings.version;
        self.gain = settings.bass_boost.clamp(0.0, 12.0);
        self.bypass = self.gain.abs() < 0.05;
        for filter in &mut self.filters {
            filter.set_low_shelf(self.sample_rate, 90.0, self.gain);
            filter.reset();
        }
    }

    fn sync(&mut self) {
        let Ok(settings) = self.settings.read() else {
            return;
        };
        if settings.version != self.version {
            let snapshot = settings.clone();
            drop(settings);
            self.rebuild(&snapshot);
        }
    }
}

impl<S> Iterator for BassBoost<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        if self.counter >= 512 {
            self.counter = 0;
            self.sync();
        }
        self.counter += 1;
        let channel = self.channel;
        self.channel = (self.channel + 1) % self.channels;
        if self.bypass {
            return Some(sample);
        }
        let output = self
            .filters
            .get_mut(channel)
            .map(|filter| filter.process(sample))
            .unwrap_or(sample);
        Some(soft_clip(output))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for BassBoost<S>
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
        for filter in &mut self.filters {
            filter.reset();
        }
        self.inner.try_seek(pos)
    }
}

/// 单通道梳状滤波器（带阻尼），混响网络的基础延迟单元。
struct Comb {
    buffer: Vec<f32>,
    index: usize,
    filter: f32,
    feedback: f32,
    damping: f32,
}

impl Comb {
    fn new(len: usize, feedback: f32, damping: f32) -> Self {
        Self {
            buffer: vec![0.0; len.max(1)],
            index: 0,
            filter: 0.0,
            feedback,
            damping,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let output = self.buffer[self.index];
        self.filter = output * (1.0 - self.damping) + self.filter * self.damping;
        self.buffer[self.index] = input + self.filter * self.feedback;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
        self.filter = 0.0;
    }
}

/// 全通滤波器：打散梳状滤波的金属回声，让尾音更自然。
struct Allpass {
    buffer: Vec<f32>,
    index: usize,
    feedback: f32,
}

impl Allpass {
    fn new(len: usize, feedback: f32) -> Self {
        Self {
            buffer: vec![0.0; len.max(1)],
            index: 0,
            feedback,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let buffered = self.buffer[self.index];
        let output = -input + buffered;
        self.buffer[self.index] = input + buffered * self.feedback;
        self.index = (self.index + 1) % self.buffer.len();
        output
    }

    fn clear(&mut self) {
        self.buffer.fill(0.0);
    }
}

/// 单通道混响：4 个梳状 + 2 个全通（Freeverb 常用拓扑）。
struct ReverbChannel {
    combs: Vec<Comb>,
    allpasses: Vec<Allpass>,
}

impl ReverbChannel {
    fn new(sample_rate: f32, spread: usize) -> Self {
        let scale = (sample_rate / 44_100.0).max(0.25);
        let len = |seconds: f32| ((seconds * 44_100.0 * scale) as usize).max(1) + spread;
        // 互质延迟长度（ms）避免梳状峰谷完全重合
        let comb_times = [29.7, 37.1, 41.1, 43.7];
        let allpass_times = [5.0, 1.7];
        Self {
            combs: comb_times
                .iter()
                .map(|ms| Comb::new(len(ms / 1000.0), 0.78, 0.28))
                .collect(),
            allpasses: allpass_times
                .iter()
                .map(|ms| Allpass::new(len(ms / 1000.0), 0.5))
                .collect(),
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let feed = input * 0.25;
        let mut wet = 0.0;
        for comb in &mut self.combs {
            wet += comb.process(feed);
        }
        wet *= 0.25;
        for allpass in &mut self.allpasses {
            wet = allpass.process(wet);
        }
        wet
    }

    fn clear(&mut self) {
        for comb in &mut self.combs {
            comb.clear();
        }
        for allpass in &mut self.allpasses {
            allpass.clear();
        }
    }
}

/// 混响音源：干湿混合，湿声比例由设置实时控制；0 时完全直通。
pub struct Reverb<S> {
    inner: S,
    settings: Arc<RwLock<EqSettings>>,
    version: u64,
    channels: usize,
    channel: usize,
    mix: f32,
    bypass: bool,
    channels_dsp: Vec<ReverbChannel>,
    counter: usize,
}

impl<S> Reverb<S>
where
    S: Source,
{
    pub fn new(inner: S, settings: Arc<RwLock<EqSettings>>) -> Self {
        let channels = inner.channels().get().max(1) as usize;
        let sample_rate = inner.sample_rate().get() as f32;
        let snapshot = settings.read().map(|s| s.clone()).unwrap_or_default();
        let mut reverb = Self {
            inner,
            settings,
            version: 0,
            channels,
            channel: 0,
            mix: 0.0,
            bypass: true,
            channels_dsp: (0..channels)
                .map(|ch| ReverbChannel::new(sample_rate, if ch % 2 == 1 { 23 } else { 0 }))
                .collect(),
            counter: 0,
        };
        reverb.rebuild(&snapshot);
        reverb
    }

    fn rebuild(&mut self, settings: &EqSettings) {
        self.version = settings.version;
        self.mix = settings.reverb.clamp(0.0, 1.0);
        self.bypass = self.mix < 0.001;
        if self.bypass {
            for channel in &mut self.channels_dsp {
                channel.clear();
            }
        }
    }

    fn sync(&mut self) {
        let Ok(settings) = self.settings.read() else {
            return;
        };
        if settings.version != self.version {
            let snapshot = settings.clone();
            drop(settings);
            self.rebuild(&snapshot);
        }
    }
}

impl<S> Iterator for Reverb<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        if self.counter >= 512 {
            self.counter = 0;
            self.sync();
        }
        self.counter += 1;
        let channel = self.channel;
        self.channel = (self.channel + 1) % self.channels;
        if self.bypass {
            return Some(sample);
        }
        let wet = self
            .channels_dsp
            .get_mut(channel)
            .map(|dsp| dsp.process(sample))
            .unwrap_or(0.0);
        // 湿声混入时略减干声，避免整体响度飙升；末端软限幅兜底。
        let mixed = sample * (1.0 - self.mix * 0.25) + wet * self.mix * 1.8;
        Some(soft_clip(mixed))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for Reverb<S>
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
        for channel in &mut self.channels_dsp {
            channel.clear();
        }
        self.inner.try_seek(pos)
    }
}

/// 音效链中的处理阶段。顺序是刻意固定的：先做频谱塑形，再做空间感，
/// 最后做声场展宽；每级在参数归零时自动直通，避免无谓 CPU 消耗。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectId {
    Equalizer,
    BassBoost,
    Reverb,
    StereoWiden,
}

impl EffectId {
    pub const ALL: [EffectId; 4] = [
        EffectId::Equalizer,
        EffectId::BassBoost,
        EffectId::Reverb,
        EffectId::StereoWiden,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EffectId::Equalizer => "十段均衡器",
            EffectId::BassBoost => "低音增强",
            EffectId::Reverb => "混响",
            EffectId::StereoWiden => "立体声展宽",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            EffectId::Equalizer => "31Hz~16kHz 十段峰值滤波，含前置增益与软限幅",
            EffectId::BassBoost => "90Hz 低架滤波，抬升低频而不糊掉人声",
            EffectId::Reverb => "梳状 + 全通网络，干湿混合模拟空间残响",
            EffectId::StereoWiden => "中置/侧向分离，扩大声场而不改变总音量",
        }
    }

    /// 当前参数下这一级是否真正工作（供设置页显示状态）。
    pub fn active(self, settings: &EqSettings) -> bool {
        match self {
            EffectId::Equalizer => {
                settings.enabled && settings.gains.iter().any(|gain| gain.abs() > 0.01)
            }
            EffectId::BassBoost => settings.bass_boost > 0.05,
            EffectId::Reverb => settings.reverb > 0.01,
            EffectId::StereoWiden => settings.stereo_width > 0.01,
        }
    }
}

/// 立体声展宽：把左右声道拆成中置 (L+R)/2 与侧向 (L-R)/2，
/// 放大侧向后再合回去。单声道自动直通。
pub struct StereoWiden<S> {
    inner: S,
    settings: Arc<RwLock<EqSettings>>,
    version: u64,
    channels: usize,
    /// 下一个采样是左声道（rodio 交错输出 L,R,L,R…）
    expect_left: bool,
    width: f32,
    pending_left: Option<Sample>,
    /// 左声道延后一帧输出，等右声道到达后才能算出侧向分量
    delayed_left: Option<Sample>,
    counter: usize,
}

impl<S> StereoWiden<S>
where
    S: Source,
{
    pub fn new(inner: S, settings: Arc<RwLock<EqSettings>>) -> Self {
        let channels = inner.channels().get().max(1) as usize;
        let mut widen = Self {
            inner,
            settings,
            version: 0,
            channels,
            expect_left: true,
            width: 0.0,
            pending_left: None,
            delayed_left: None,
            counter: 0,
        };
        widen.sync();
        widen
    }

    fn sync(&mut self) {
        let Ok(settings) = self.settings.read() else {
            return;
        };
        if settings.version != self.version {
            self.width = settings.stereo_width.clamp(0.0, 1.0);
            self.version = settings.version;
        }
    }
}

impl<S> Iterator for StereoWiden<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        if self.counter >= 512 {
            self.counter = 0;
            self.sync();
        }
        self.counter += 1;
        if self.channels != 2 || self.width <= 0.01 {
            return Some(sample);
        }
        if self.expect_left {
            self.expect_left = false;
            self.pending_left = Some(sample);
            // 第一帧还没有右声道，直接放行；此后输出上一对处理好的左声道。
            return Some(self.delayed_left.take().unwrap_or(sample));
        }
        self.expect_left = true;
        if let Some(left) = self.pending_left.take() {
            let (left, right) = widen_pair(left, sample, self.width);
            self.delayed_left = Some(left);
            return Some(right);
        }
        Some(sample)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for StereoWiden<S>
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
        self.pending_left = None;
        self.delayed_left = None;
        self.expect_left = true;
        self.inner.try_seek(pos)
    }
}

/// 纯函数便于验证：展宽只放大侧向分量，中置不变，且不会凭空放大整体音量。
pub fn widen_pair(left: Sample, right: Sample, width: f32) -> (Sample, Sample) {
    let width = width.clamp(0.0, 1.0);
    let mid = (left + right) * 0.5;
    let side = (left - right) * 0.5 * (1.0 + width * 1.6);
    (soft_clip(mid + side), soft_clip(mid - side))
}

/// 统一音效链：解码源只需包一层，阶段顺序与直通规则集中在这里管理。
/// 新增效果时只需加入枚举、实现对应 Source 并在 `wrap` 里串联。
pub struct EffectChain<S>(StereoWiden<Reverb<BassBoost<Equalizer<S>>>>);

impl<S> EffectChain<S>
where
    S: Source,
{
    pub fn new(inner: S, settings: Arc<RwLock<EqSettings>>) -> Self {
        let eq = Equalizer::new(inner, settings.clone());
        let bass = BassBoost::new(eq, settings.clone());
        let reverb = Reverb::new(bass, settings.clone());
        Self(StereoWiden::new(reverb, settings))
    }

    /// 设置页展示用的阶段清单。
    pub fn stages(settings: &EqSettings) -> Vec<(EffectId, bool)> {
        EffectId::ALL
            .into_iter()
            .map(|id| (id, id.active(settings)))
            .collect()
    }
}

impl<S> Iterator for EffectChain<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<S> Source for EffectChain<S>
where
    S: Source,
{
    fn current_span_len(&self) -> Option<usize> {
        self.0.current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        self.0.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.0.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.0.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        self.0.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_widening_keeps_center_and_expands_side() {
        let (l, r) = widen_pair(0.5, 0.5, 1.0);
        assert!((l - r).abs() < 0.0001, "中置信号不应产生声像偏移");
        assert!(l.abs() <= 1.0 && r.abs() <= 1.0);
        let (l, r) = widen_pair(0.8, 0.2, 1.0);
        assert!(l > r, "左侧信号应更靠左");
        assert!(l - r > 0.6 - 0.2, "侧向分量应被放大");
    }

    #[test]
    fn effect_chain_exposes_active_stages() {
        let mut settings = EqSettings::default();
        let stages = EffectChain::<rodio::source::SineWave>::stages(&settings);
        assert!(stages.iter().all(|(_, active)| !*active));
        settings.enabled = true;
        settings.set_band(1, 4.0);
        settings.set_bass_boost(6.0);
        settings.set_reverb(0.5);
        settings.set_stereo_width(0.5);
        let stages = EffectChain::<rodio::source::SineWave>::stages(&settings);
        assert_eq!(stages.len(), 4);
        assert!(stages.iter().all(|(_, active)| *active));
    }

    fn settings(enabled: bool, gains: [f32; 10]) -> Arc<RwLock<EqSettings>> {
        let mut eq = EqSettings {
            enabled,
            gains,
            ..Default::default()
        };
        eq.version += 1;
        Arc::new(RwLock::new(eq))
    }

    /// 用给定频率的正弦波跑一遍均衡器，返回处理后峰值。
    fn peak_after(freq: f32, gain_band: usize, gain_db: f32) -> f32 {
        let sample_rate = 44_100u32;
        let mut gains = [0.0f32; 10];
        gains[gain_band] = gain_db;
        let settings = settings(true, gains);
        let source = rodio::source::SineWave::new(freq)
            .take_duration(Duration::from_millis(200))
            .amplify(0.3);
        let mut eq = Equalizer::new(source, settings);
        let mut peak: f32 = 0.0;
        for _ in 0..(sample_rate / 5) {
            if let Some(sample) = eq.next() {
                peak = peak.max(sample.abs());
            }
        }
        peak
    }

    #[test]
    fn flat_curve_is_transparent() {
        let neutral = peak_after(1_000.0, 5, 0.0);
        assert!(
            (neutral - 0.3).abs() < 0.02,
            "平坦曲线不应改变音量：{neutral}"
        );
    }

    #[test]
    fn boosting_a_band_lifts_matching_frequency() {
        let boosted = peak_after(1_000.0, 5, 8.0);
        let neutral = peak_after(1_000.0, 5, 0.0);
        assert!(
            boosted > neutral * 1.5,
            "1kHz 提升 8dB 后峰值应明显变大：{boosted} vs {neutral}"
        );
    }

    #[test]
    fn boosting_other_band_keeps_frequency_almost_unchanged() {
        let untouched = peak_after(1_000.0, 0, 9.0);
        let neutral = peak_after(1_000.0, 0, 0.0);
        assert!(
            (untouched - neutral).abs() < neutral * 0.2,
            "31Hz 的提升不应显著影响 1kHz：{untouched} vs {neutral}"
        );
    }

    #[test]
    fn presets_are_not_all_flat() {
        for preset in Preset::ALL {
            let gains = preset.gains();
            if preset == Preset::Flat {
                assert!(gains.iter().all(|g| *g == 0.0));
            } else {
                assert!(
                    gains.iter().any(|gain| gain.abs() > 0.5),
                    "{} 预设应有实际增益",
                    preset.label()
                );
            }
        }
    }

    #[test]
    fn preset_round_trip() {
        for preset in Preset::ALL {
            assert_eq!(Preset::parse(preset.key()), preset);
        }
        assert_eq!(Preset::parse("nope"), Preset::Flat);
    }

    #[test]
    fn soft_clip_keeps_output_bounded() {
        assert!(soft_clip(0.5).abs() < 0.51);
        assert!(soft_clip(4.0).abs() <= 1.0);
        assert!(soft_clip(-4.0) >= -1.0);
    }

    #[test]
    fn disabling_eq_restores_flat_response() {
        let mut gains = [0.0f32; 10];
        gains[0] = 12.0;
        let settings = settings(false, gains);
        let source = rodio::source::SineWave::new(31.0)
            .take_duration(Duration::from_millis(200))
            .amplify(0.3);
        let mut eq = Equalizer::new(source, settings);
        let mut peak: f32 = 0.0;
        for _ in 0..8_000 {
            if let Some(sample) = eq.next() {
                peak = peak.max(sample.abs());
            }
        }
        assert!((peak - 0.3).abs() < 0.03, "关闭后应直通：{peak}");
    }

    #[test]
    fn bypass_skips_all_filtering() {
        let settings = settings(false, [8.0; 10]);
        let source =
            rodio::source::SineWave::new(1_000.0).take_duration(Duration::from_millis(100));
        let eq = Equalizer::new(source, settings);
        assert!(eq.bypass, "关闭均衡后应进入直通状态");
    }

    #[test]
    fn flat_but_enabled_still_bypasses() {
        let settings = settings(true, [0.0; 10]);
        let source =
            rodio::source::SineWave::new(1_000.0).take_duration(Duration::from_millis(100));
        let eq = Equalizer::new(source, settings);
        assert!(eq.bypass, "全频段 0dB 且无前置增益也应直通");
    }

    #[test]
    fn enabling_eq_leaves_bypass() {
        let mut gains = [0.0f32; 10];
        gains[5] = 6.0;
        let settings = settings(true, gains);
        let source =
            rodio::source::SineWave::new(1_000.0).take_duration(Duration::from_millis(100));
        let eq = Equalizer::new(source, settings);
        assert!(!eq.bypass, "有实际增益时应走滤波路径");
    }
    #[test]
    fn bass_boost_lifts_low_frequency() {
        fn peak(freq: f32, boost: f32) -> f32 {
            let mut eq = EqSettings::default();
            eq.set_bass_boost(boost);
            let settings = Arc::new(RwLock::new(eq));
            let source = rodio::source::SineWave::new(freq)
                .take_duration(Duration::from_millis(200))
                .amplify(0.2);
            let mut source = BassBoost::new(source, settings);
            let mut peak: f32 = 0.0;
            for _ in 0..8_000 {
                if let Some(sample) = source.next() {
                    peak = peak.max(sample.abs());
                }
            }
            peak
        }
        let boosted = peak(60.0, 9.0);
        let neutral = peak(60.0, 0.0);
        assert!(
            boosted > neutral * 1.5,
            "低音增强应显著提升 60Hz：{boosted} vs {neutral}"
        );
        // 低架滤波器不应明显抬高高频
        let high_boosted = peak(4_000.0, 9.0);
        let high_neutral = peak(4_000.0, 0.0);
        assert!((high_boosted - high_neutral).abs() < high_neutral * 0.25);
    }

    #[test]
    fn reverb_is_transparent_when_mix_is_zero() {
        let mut eq = EqSettings::default();
        eq.set_reverb(0.0);
        let settings = Arc::new(RwLock::new(eq));
        let source = rodio::source::SineWave::new(440.0)
            .take_duration(Duration::from_millis(80))
            .amplify(0.25);
        let mut reverb = Reverb::new(source, settings);
        let mut peak: f32 = 0.0;
        for _ in 0..2_000 {
            if let Some(sample) = reverb.next() {
                peak = peak.max(sample.abs());
            }
        }
        assert!((peak - 0.25).abs() < 0.03, "0 混响应直通：{peak}");
    }

    #[test]
    fn reverb_mix_changes_output_and_stays_bounded() {
        fn render(mix: f32) -> Vec<f32> {
            let mut eq = EqSettings::default();
            eq.set_reverb(mix);
            let settings = Arc::new(RwLock::new(eq));
            let source = rodio::source::SineWave::new(440.0)
                .take_duration(Duration::from_millis(120))
                .amplify(0.3);
            let reverb = Reverb::new(source, settings);
            reverb.collect()
        }
        let dry = render(0.0);
        let wet = render(0.8);
        assert!(!wet.is_empty());
        assert!(
            wet.iter()
                .all(|sample| sample.is_finite() && sample.abs() <= 1.0)
        );
        let diff = dry
            .iter()
            .zip(wet.iter())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(diff > 0.02, "混响开启后输出应明显不同：{diff}");
    }
}
