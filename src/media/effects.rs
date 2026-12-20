//! 音效：十段均衡器 + 前置增益 + 软限幅。
//!
//! 滤波器用 RBJ Audio EQ Cookbook 的峰值均衡（peaking EQ）双二阶系数，
//! 这是业界公用的公开公式（Web Audio API 的 BiquadFilterNode 也用同一套），
//! 因此不引入任何额外 crate，也不受第三方许可证约束。
//!
//! 均衡器作为 rodio 的 `Source` 包在解码器外面：解码 → 10 段滤波 → 前置增益 → 软限幅 → 播放。
//! 参数放在 `Arc<RwLock<_>>` 里，界面上拖动滑块立刻生效（源每 512 帧同步一次系数）。

// 旧的 Equalizer/BassBoost/Reverb/StereoWiden 等 struct 已由 fx_engine 取代，
// 但保留其单测覆盖，故允许未使用告警。
#![allow(dead_code)]

use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// 十个频段（Hz），按倍频程分布，覆盖 31Hz ~ 16kHz。
pub const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

/// 各频段的 Q 值：低频宽一点，高频窄一点，听感更自然。
const QS: [f32; 10] = [0.7, 0.8, 0.9, 1.0, 1.0, 1.0, 1.0, 0.9, 0.85, 0.8];

/// DSP 工作模式：均衡器与音效两条链互斥。
/// `Off` 两者都停（原声直通）；只可能有一侧生效。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DspMode {
    Off,
    Eq,
    Fx,
}

impl DspMode {
    pub fn parse(value: &str) -> Self {
        match value {
            "eq" => Self::Eq,
            "fx" => Self::Fx,
            _ => Self::Off,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Eq => "eq",
            Self::Fx => "fx",
        }
    }
}

/// 音效预设：一条 DSP 工具链的组合参数，而不是单纯拉 EQ 曲线。
/// 约束（用户明确要求）：低频 ≤ +4dB、高频 ≤ +3dB，禁止纯混响（会糊），
/// 优先用低音增强通道 / 立体声展宽 / 多段动态塑形。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxPreset {
    pub key: &'static str,
    pub label: &'static str,
    /// 效果说明（选中后展示给用户）
    pub description: &'static str,
    /// 低音增强（dB，0~4）
    pub bass: f32,
    /// 立体声展宽（0~1）
    pub width: f32,
    /// 混响量（0~0.35，避免糊）
    pub reverb: f32,
    /// 中频人声突出（dB，作用于 1k/2k 段）
    pub presence: f32,
}

impl FxPreset {
    pub const OFF: FxPreset = FxPreset {
        key: "off",
        label: "关闭",
        description: "原声直通，不施加任何音效处理",
        bass: 0.0,
        width: 0.0,
        reverb: 0.0,
        presence: 0.0,
    };

    /// 内置预设（精选 + 空间/场景），每条都遵守幅度约束。
    pub const ALL: &'static [FxPreset] = &[
        FxPreset::OFF,
        FxPreset {
            key: "smart",
            label: "智能音效",
            description: "轻微展宽 + 低音补偿，通用场景自动适配，不改变整体音量",
            bass: 1.5,
            width: 0.18,
            reverb: 0.04,
            presence: 0.6,
        },
        FxPreset {
            key: "bass",
            label: "超重低音",
            description: "独立低音通道提升 90Hz 以下能量，中频保持干净，人声不发闷",
            bass: 4.0,
            width: 0.12,
            reverb: 0.0,
            presence: -0.4,
        },
        FxPreset {
            key: "surround",
            label: "全景环绕",
            description: "强立体声展宽配合少量空间残响，营造包围感，适合耳机",
            bass: 1.2,
            width: 0.62,
            reverb: 0.16,
            presence: 0.2,
        },
        FxPreset {
            key: "stage",
            label: "现场律动",
            description: "中等混响模拟小型现场，低音与中频同步抬升，节奏更鲜明",
            bass: 2.4,
            width: 0.34,
            reverb: 0.22,
            presence: 1.2,
        },
        FxPreset {
            key: "vocal",
            label: "清澈人声",
            description: "中频人声突出 + 高频轻提，压低浑浊低频，适合流行与人声",
            bass: 0.8,
            width: 0.20,
            reverb: 0.06,
            presence: 2.6,
        },
        FxPreset {
            key: "outdoor",
            label: "外放环绕",
            description: "展宽 + 适当残响补偿外放声场的单薄感，小音量下依然饱满",
            bass: 2.0,
            width: 0.48,
            reverb: 0.20,
            presence: 0.8,
        },
        FxPreset {
            key: "hall",
            label: "虚拟音乐厅",
            description: "较长混响模拟音乐厅空间，配合温和展宽，适合古典与器乐",
            bass: 1.0,
            width: 0.40,
            reverb: 0.32,
            presence: 0.4,
        },
    ];

    pub fn parse(value: &str) -> FxPreset {
        Self::ALL
            .iter()
            .copied()
            .find(|preset| preset.key == value)
            .unwrap_or(FxPreset::OFF)
    }

    /// 预设用于中频塑形的 EQ 增益（仅 1k/2k 两段），幅度受限。
    pub fn fx_gains(self) -> [f32; 10] {
        let mut gains = [0.0; 10];
        // 中频突出：1k(段5) 与 2k(段6)，上限 +3dB 约束
        gains[5] = self.presence.clamp(-3.0, 3.0);
        gains[6] = self.presence.clamp(-3.0, 3.0) * 0.7;
        gains
    }
}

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
    Dance,
    Blues,
    Jazz,
    Slow,
    Country,
}

impl Preset {
    pub const ALL: [Preset; 12] = [
        Preset::Flat,
        Preset::Pop,
        Preset::Rock,
        Preset::Vocal,
        Preset::Bass,
        Preset::Classical,
        Preset::Electronic,
        Preset::Dance,
        Preset::Blues,
        Preset::Jazz,
        Preset::Slow,
        Preset::Country,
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
            Preset::Dance => "dance",
            Preset::Blues => "blues",
            Preset::Jazz => "jazz",
            Preset::Slow => "slow",
            Preset::Country => "country",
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
            "dance" => Preset::Dance,
            "blues" => Preset::Blues,
            "jazz" => Preset::Jazz,
            "slow" => Preset::Slow,
            "country" => Preset::Country,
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
            Preset::Electronic => "电子乐",
            Preset::Dance => "舞曲",
            Preset::Blues => "蓝调",
            Preset::Jazz => "爵士",
            Preset::Slow => "慢歌",
            Preset::Country => "乡村",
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
            Preset::Dance => [4.5, 3.0, 1.2, -0.4, -0.8, 0.4, 1.6, 2.8, 3.4, 2.6],
            Preset::Blues => [2.0, 1.4, 0.4, 0.2, -0.6, -0.4, 0.6, 1.4, 1.8, 1.2],
            Preset::Jazz => [1.2, 0.8, 0.2, 0.6, 1.0, 1.2, 1.6, 1.2, 0.8, 0.4],
            Preset::Slow => [-1.0, -0.6, 0.0, 0.6, 1.2, 1.4, 1.0, 0.4, -0.2, -0.6],
            Preset::Country => [2.4, 1.8, 0.8, 0.2, -0.2, 0.4, 1.2, 1.8, 2.0, 1.4],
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
    /// DSP 工作模式：均衡器 / 音效互斥，Off 为原声直通
    pub dsp_mode: DspMode,
    /// 音效预设（FX 模式下生效）
    pub fx: FxPreset,
    /// 自动增益补偿：开启后按均衡净增益反向补偿前置增益，防止削波
    pub auto_gain: bool,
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
            dsp_mode: DspMode::Off,
            fx: FxPreset::OFF,
            auto_gain: true,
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

    /// 切到均衡器：关闭音效链（互斥），自动开 EQ 开关。
    pub fn switch_to_eq(&mut self) {
        self.dsp_mode = DspMode::Eq;
        self.fx = FxPreset::OFF;
        self.enabled = true;
        self.version += 1;
    }

    /// 切到音效：关闭均衡器（互斥）。
    pub fn switch_to_fx(&mut self, preset: FxPreset) {
        self.dsp_mode = DspMode::Fx;
        self.enabled = false;
        self.fx = preset;
        self.version += 1;
    }

    /// 切换到原声直通：两条链都停。
    pub fn switch_off(&mut self) {
        self.dsp_mode = DspMode::Off;
        self.enabled = false;
        self.fx = FxPreset::OFF;
        self.version += 1;
    }

    /// 当前 FX 模式下低音增强的有效值（dB）。EQ 模式下用手动值，Off 为 0。
    /// 这条统一入口修复「旁路联动」：关掉一条链时另一条不会残留。
    pub fn effective_bass(&self) -> f32 {
        match self.dsp_mode {
            DspMode::Fx => self.fx.bass,
            DspMode::Eq => self.bass_boost,
            DspMode::Off => 0.0,
        }
    }

    pub fn effective_width(&self) -> f32 {
        match self.dsp_mode {
            DspMode::Fx => self.fx.width,
            DspMode::Eq => self.stereo_width,
            DspMode::Off => 0.0,
        }
    }

    pub fn effective_reverb(&self) -> f32 {
        match self.dsp_mode {
            DspMode::Fx => self.fx.reverb,
            DspMode::Eq => self.reverb,
            DspMode::Off => 0.0,
        }
    }

    /// 均衡器实际生效的频段增益：EQ 模式用手动曲线，FX 模式用预设中频塑形，Off 全 0。
    pub fn effective_gains(&self) -> [f32; 10] {
        match self.dsp_mode {
            DspMode::Eq if self.enabled => self.gains,
            DspMode::Fx => self.fx.fx_gains(),
            DspMode::Off | DspMode::Eq => [0.0; 10],
        }
    }

    /// 自动增益补偿：按正增益频段的能量反推前置增益衰减，避免叠加后削波。
    /// 只补偿正增益（提升），负增益不会让信号变小到需要补回来。
    pub fn compensated_preamp_db(&self) -> f32 {
        let base = self.preamp;
        if !self.auto_gain {
            return base;
        }
        let gains = self.effective_gains();
        let boost_energy: f32 = gains
            .iter()
            .filter(|gain| **gain > 0.0)
            .map(|gain| gain / 12.0)
            .sum();
        // 每段最多贡献 1dB 衰减，累计上限 -6dB，避免过度压低音量。
        base - (boost_energy * 2.0).min(6.0)
    }

    fn preamp_factor(&self) -> f32 {
        // FX 模式也要走前置增益（含补偿），EQ/Off 同逻辑；effective_gains 决定是否有滤波。
        if self.dsp_mode == DspMode::Off {
            1.0
        } else {
            10f32.powf(self.compensated_preamp_db() / 20.0)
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
        // Off 模式或曲线全平且前置增益为 0 时走直通；FX 模式即使曲线平坦也要保留前置补偿。
        let gains = settings.effective_gains();
        let has_gain = gains.iter().any(|gain| gain.abs() > 0.01);
        self.bypass = settings.dsp_mode == DspMode::Off
            || (!has_gain && settings.compensated_preamp_db().abs() < 0.01);
        for channel in &mut self.filters {
            for (band, filter) in channel.iter_mut().enumerate() {
                let gain = gains[band];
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
        // bypass 只跳过频段滤波；前置增益（含自动补偿）与软限幅始终施加，
        // 这样 FX 模式即使曲线平坦，增益补偿仍然有效，且任何链都不会削波。
        let mut value = sample * self.preamp;
        if !self.bypass
            && let Some(filters) = self.filters.get_mut(channel)
        {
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
        self.gain = settings.effective_bass().clamp(0.0, 12.0);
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
        self.mix = settings.effective_reverb().clamp(0.0, 1.0);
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
        if settings.dsp_mode == DspMode::Off {
            return false;
        }
        match self {
            EffectId::Equalizer => settings
                .effective_gains()
                .iter()
                .any(|gain| gain.abs() > 0.01),
            EffectId::BassBoost => settings.effective_bass() > 0.05,
            EffectId::Reverb => settings.effective_reverb() > 0.01,
            EffectId::StereoWiden => settings.effective_width() > 0.01,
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
            self.width = settings.effective_width().clamp(0.0, 1.0);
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

/// 统一音效链：解码源只需包一层，参数从原子快照读取（无锁），
/// 按模式分派到 FX 预设处理器或十段均衡器处理器，两者末尾都强制过 Limiter。
///
/// 用户要求「无锁」：不再用 `Arc<RwLock<EqSettings>>` 在回调里 read()，
/// 改为 `Arc<FxControl>` 原子快照——UI 写原子，回调只读原子。
pub struct EffectChain<S> {
    inner: S,
    control: crate::media::fx_engine::SharedFxControl,
    // Box 堆分配：处理器含多个 128KB 延迟线（约 690KB），栈上构造会溢出。
    // new() 时分配一次，音频回调内只解引用、不再分配。
    fx: Box<crate::media::fx_engine::FxProcessor>,
    eq: Box<crate::media::fx_engine::EqProcessor>,
    channels: u16,
    sample_rate: f32,
    /// 处理完一帧后缓存右声道，下一次 next() 输出（保证 n 进 n 出）。
    pending_right: Option<Sample>,
    last_version: u64,
    last_mode: u8,
    last_preset: u8,
    /// 当前实际处理模式（DSP_FX / DSP_EQ / DSP_OFF）：sync 时缓存，
    /// process_frame 直接使用，避免每帧读原子快照以及看到未配置的新 mode。
    active_mode: u8,
    counter: usize,
}

impl<S> EffectChain<S>
where
    S: Source,
{
    pub fn new(inner: S, control: crate::media::fx_engine::SharedFxControl) -> Self {
        let channels = inner.channels().get();
        let sample_rate = inner.sample_rate().get() as f32;
        use crate::media::fx_engine::FxProcessor;
        let fx = Box::new(FxProcessor::new(sample_rate));
        let eq = Box::new(crate::media::fx_engine::EqProcessor::new(sample_rate));
        let mut chain = Self {
            inner,
            control,
            fx,
            eq,
            channels,
            sample_rate,
            pending_right: None,
            last_version: u64::MAX,
            last_mode: u8::MAX,
            last_preset: u8::MAX,
            active_mode: crate::media::fx_engine::DSP_OFF,
            counter: 0,
        };
        // 构造时立即同步一次：播放开始的第一帧就用当前配置（预设/均衡器），
        // 而不是等前 512 帧跑完才生效（否则切歌/重进会有约 10ms 的旧参数或旁通）。
        chain.sync();
        chain
    }

    /// 设置页展示用的阶段清单（静态，保持旧签名）。
    pub fn stages(settings: &EqSettings) -> Vec<(EffectId, bool)> {
        EffectId::ALL
            .into_iter()
            .map(|id| (id, id.active(settings)))
            .collect()
    }

    /// 读取原子快照，必要时重建处理器状态（无锁）。
    #[inline]
    fn sync(&mut self) {
        use crate::media::fx_engine::{DSP_EQ, DSP_FX, DspSnapshot};
        let snap: DspSnapshot = self.control.snapshot();
        let mode_changed = snap.mode != self.last_mode;
        let preset_changed = snap.preset != self.last_preset;
        let version_changed = snap.version != self.last_version;
        if !mode_changed && !preset_changed && !version_changed {
            return;
        }
        let old_mode = self.last_mode;
        let old_preset = self.last_preset;
        self.last_mode = snap.mode;
        self.last_preset = snap.preset;
        self.last_version = snap.version;
        match snap.mode {
            DSP_FX => {
                // 只有切预设 / 从其它模式进入才重建并清空混响与延迟线；单纯切换
                // AGC 开关只更新开关，不截断尾音、不重置 AGC。
                if self.active_mode != DSP_FX || snap.mode != old_mode || snap.preset != old_preset
                {
                    self.fx
                        .configure(snap.preset, self.sample_rate, snap.agc_enabled);
                    self.active_mode = DSP_FX;
                } else {
                    self.fx.set_agc_enabled(snap.agc_enabled);
                }
            }
            DSP_EQ if snap.eq_enabled => {
                // 重新进入 EQ（或首次）清一次历史状态；连续拖动只更新系数并
                // 保留滤波器/AGC/Limiter 状态，避免每帧咔哒与 AGC 重启。
                if self.active_mode != DSP_EQ {
                    self.eq.reset_state();
                }
                self.eq.configure(
                    &snap.eq_gains,
                    snap.eq_preamp,
                    snap.version,
                    snap.agc_enabled,
                );
                self.active_mode = DSP_EQ;
            }
            _ => self.active_mode = crate::media::fx_engine::DSP_OFF,
        }
    }

    #[inline]
    fn process_frame(&mut self, l: Sample, r: Sample) -> (Sample, Sample) {
        use crate::media::dsp::StereoFrame;
        use crate::media::fx_engine::{DSP_EQ, DSP_FX};
        let frame = StereoFrame::new(l, r);
        let out = match self.active_mode {
            DSP_FX => self.fx.process(frame),
            DSP_EQ => self.eq.process(frame),
            _ => frame,
        };
        (out.l, out.r)
    }
}

impl<S> Iterator for EffectChain<S>
where
    S: Source,
{
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        // 先输出上一帧缓存的右声道，不计入帧同步计数。
        if let Some(right) = self.pending_right.take() {
            return Some(right);
        }
        // 每 512 个音频帧同步一次参数（立体声与单声道节奏一致）。
        if self.counter >= 512 {
            self.counter = 0;
            self.sync();
        }
        self.counter += 1;

        if self.channels < 2 {
            // 单声道：复制成 L=R 处理，只取左声道输出。
            let s = self.inner.next()?;
            let (l, _) = self.process_frame(s, s);
            return Some(l);
        }

        // 立体声：inner 是交错流 L,R,L,R…。一次 next() 消费一对 L/R，
        // 处理后输出左、把右缓存到 pending_right，下一次 next() 输出右。
        // 严格 n 进 n 出：不会重复左声道、不会变调。
        let left = self.inner.next()?;
        let right = self.inner.next()?;
        let (out_l, out_r) = self.process_frame(left, right);
        self.pending_right = Some(out_r);
        Some(out_l)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<S> Source for EffectChain<S>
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
        // seek 后 DSP 历史无意义：只清空滤波器/延迟/动态状态，保留当前预设与
        // EQ 系数（旧实现把 EQ 重置为全 0dB，导致 seek 后均衡器失效）。
        self.fx.reset();
        self.eq.reset_state();
        self.pending_right = None;
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::fx_engine::{
        DSP_EQ, DSP_FX, DSP_OFF, FX_BASS, FX_OFF, FX_SURROUND, FxControl,
    };

    /// 端到端：原子快照切换预设，EffectChain 输出确实变化（无锁链路生效）。
    #[test]
    fn effect_chain_is_driven_by_atomic_snapshot() {
        let control = Arc::new(FxControl::new());

        fn render(control: &Arc<FxControl>, preset: u8, freq: f32) -> (f32, f32) {
            control.publish(DSP_FX, preset, false, true, &[0.0; 10], 0.0);
            let src = rodio::source::SineWave::new(freq)
                .take_duration(Duration::from_millis(300))
                .amplify(0.05);
            let mut chain = EffectChain::new(src, control.clone());
            let mut peak_l = 0.0_f32;
            let mut peak_r = 0.0_f32;
            let mut left = true;
            while let Some(s) = chain.next() {
                if left {
                    peak_l = peak_l.max(s.abs());
                } else {
                    peak_r = peak_r.max(s.abs());
                }
                left = !left;
            }
            (peak_l, peak_r)
        }

        // Off 与 Bass 在 100Hz 上的峰值应有明显差异（Bass 低频增强生效）。
        let (off_l, _) = render(&control, FX_OFF, 100.0);
        let (bass_l, _) = render(&control, FX_BASS, 100.0);
        assert!(
            bass_l > off_l * 1.5,
            "超重低音应通过原子快照生效: off={off_l} bass={bass_l}"
        );

        // 全景环绕应让左右输出不同（去相关生效）。
        control.publish(DSP_FX, FX_SURROUND, false, true, &[0.0; 10], 0.0);
        let src = rodio::source::SineWave::new(1000.0)
            .take_duration(Duration::from_millis(300))
            .amplify(0.05);
        let mut chain = EffectChain::new(src, control.clone());
        let mut diff = 0.0_f32;
        let mut prev_l = 0.0_f32;
        let mut left = true;
        while let Some(s) = chain.next() {
            if left {
                prev_l = s;
            } else {
                diff = diff.max((prev_l - s).abs());
            }
            left = !left;
        }
        assert!(diff > 0.0, "全景环绕应让左右声道产生差异");
    }

    /// 互斥：Off 模式彻底旁路，输出与输入逐采样一致（无残留状态）。
    #[test]
    fn off_mode_is_transparent_bypass() {
        let control = Arc::new(FxControl::new());
        control.publish(DSP_OFF, FX_OFF, false, true, &[0.0; 10], 0.0);
        let src = rodio::source::SineWave::new(440.0)
            .take_duration(Duration::from_millis(100))
            .amplify(0.2);
        let mut chain = EffectChain::new(src, control.clone());
        while let Some(_) = chain.next() {}
        // 旁路时输出峰值应等于输入幅度 0.2（无增益、无限幅残留）。
        control.publish(DSP_OFF, FX_OFF, false, true, &[0.0; 10], 0.0);
        let src = rodio::source::SineWave::new(440.0)
            .take_duration(Duration::from_millis(100))
            .amplify(0.2);
        let mut chain = EffectChain::new(src, control);
        let mut peak = 0.0_f32;
        while let Some(s) = chain.next() {
            peak = peak.max(s.abs());
        }
        assert!((peak - 0.2).abs() < 0.02, "Off 应彻底直通: {peak}");
    }

    /// 测试用立体声源：样本数固定为 2 声道，产生可预测的交错 L/R 序列。
    struct StereoTestSource {
        samples: std::vec::IntoIter<f32>,
    }
    impl Iterator for StereoTestSource {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            self.samples.next()
        }
    }
    impl Source for StereoTestSource {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            std::num::NonZeroU16::new(2).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            std::num::NonZeroU32::new(48_000).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    /// 立体声 Off 必须是逐采样恒等：数量一致、值一一对应。
    /// 这条测试专门捕获「左声道被输出两次」的采样对齐 bug（输出变 3:2、变调）。
    #[test]
    fn stereo_off_mode_is_sample_exact_identity() {
        let control = Arc::new(FxControl::new());
        control.publish(DSP_OFF, FX_OFF, false, true, &[0.0; 10], 0.0);
        // 64 帧立体声：左右样本刻意不同，便于发现错位/重复。
        let mut input = Vec::with_capacity(128);
        for i in 0..64 {
            input.push(i as f32 * 0.01 - 0.3); // L
            input.push(0.25 - i as f32 * 0.007); // R
        }
        let expected = input.clone();
        let src = StereoTestSource {
            samples: input.into_iter(),
        };
        let chain = EffectChain::new(src, control);
        let out: Vec<f32> = chain.collect();
        assert_eq!(
            out.len(),
            expected.len(),
            "Off 模式立体声输出样本数必须等于输入（不得重复/丢失）。实测 out={} in={}",
            out.len(),
            expected.len()
        );
        for (i, (a, b)) in out.iter().zip(expected.iter()).enumerate() {
            assert!(
                (a - b).abs() < 1e-6,
                "Off 模式第 {} 个样本须逐采样一致：out={} expected={}",
                i,
                a,
                b
            );
        }
    }

    /// 立体声开启音效时也必须 n 进 n 出，且输出有界不破音。
    /// 这条与 stereo_off_mode_is_sample_exact_identity 一起锁定「采样对齐」：
    /// 无论 Off 还是任意预设，输出样本数恒等于输入，杜绝变调/重复。
    #[test]
    fn stereo_fx_preserves_sample_count_and_is_bounded() {
        for preset in [FX_BASS, FX_SURROUND, 3, 4, 5, 6, 7] {
            let control = Arc::new(FxControl::new());
            control.publish(DSP_FX, preset, false, true, &[0.0; 10], 0.0);
            let mut input = Vec::with_capacity(256);
            for i in 0..128 {
                let t = i as f32 / 48_000.0;
                input.push((t * 2.0 * std::f32::consts::PI * 220.0).sin() * 0.25); // L
                input.push((t * 2.0 * std::f32::consts::PI * 330.0).sin() * 0.25); // R
            }
            let n = input.len();
            let src = StereoTestSource {
                samples: input.into_iter(),
            };
            let chain = EffectChain::new(src, control);
            let out: Vec<f32> = chain.collect();
            assert_eq!(
                out.len(),
                n,
                "预设 {preset} 立体声输出样本数须等于输入：out={} in={}",
                out.len(),
                n
            );
            let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!(peak <= 1.0, "预设 {preset} 输出不得破音：peak={peak}");
        }
    }

    /// 可 seek 的立体声源：样本为交替 L/R 的 48k 正弦/数据。
    struct SeekableStereoSource {
        samples: Vec<f32>,
        idx: usize,
    }
    impl SeekableStereoSource {
        fn new(samples: Vec<f32>) -> Self {
            Self { samples, idx: 0 }
        }
    }
    impl Iterator for SeekableStereoSource {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            let v = self.samples.get(self.idx).copied();
            if v.is_some() {
                self.idx += 1;
            }
            v
        }
        fn size_hint(&self) -> (usize, Option<usize>) {
            let rem = self.samples.len().saturating_sub(self.idx);
            (rem, Some(rem))
        }
    }
    impl Source for SeekableStereoSource {
        fn current_span_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> ChannelCount {
            std::num::NonZeroU16::new(2).unwrap()
        }
        fn sample_rate(&self) -> SampleRate {
            std::num::NonZeroU32::new(48_000).unwrap()
        }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs_f64(
                self.samples.len() as f64 / 2.0 / 48_000.0,
            ))
        }
        fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
            let frame = (pos.as_secs_f64() * 48_000.0).round() as usize;
            self.idx = (frame * 2).min(self.samples.len());
            Ok(())
        }
    }

    /// 回归：seek 不得把 EQ 配置清空（旧实现会重置成 0dB 且吞掉下一次调节）。
    #[test]
    fn seek_preserves_eq_configuration() {
        let control = Arc::new(FxControl::new());
        let mut gains = [0.0_f32; 10];
        gains[5] = 12.0;
        control.publish(DSP_EQ, 0, true, false, &gains, 0.0);
        let mut samples = Vec::with_capacity(96_000);
        for i in 0..48_000 {
            let x = 0.05 * (std::f32::consts::TAU * 1_000.0 * i as f32 / 48_000.0).sin();
            samples.push(x);
            samples.push(x);
        }
        let mut chain = EffectChain::new(SeekableStereoSource::new(samples), control);
        // 先处理一段让 EQ 进入工作状态。
        for _ in 0..8_192 {
            let _ = chain.next();
        }
        chain
            .try_seek(Duration::from_millis(100))
            .expect("test source seek should succeed");
        let mut peak = 0.0_f32;
        for _ in 0..28_800 {
            if let Some(s) = chain.next() {
                peak = peak.max(s.abs());
            }
        }
        // 1kHz +12dB ≈ ×4，输入幅度 0.05 → 约 0.2；若被清零则只有约 0.05。
        assert!(peak > 0.12, "seek 后 EQ 增益应保持: peak={peak}");
    }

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
        settings.switch_to_eq();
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
        // 新互斥模型：启用均衡器即进入 EQ 模式，否则原声直通。
        eq.dsp_mode = if enabled { DspMode::Eq } else { DspMode::Off };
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
    fn fx_presets_round_trip_and_obey_amplitude_limits() {
        for preset in FxPreset::ALL {
            assert_eq!(FxPreset::parse(preset.key), *preset);
            assert!((0.0..=4.0).contains(&preset.bass), "低频须 ≤ +4dB");
            assert!((0.0..=1.0).contains(&preset.width));
            assert!((0.0..=0.35).contains(&preset.reverb), "混响不可过糊");
            for gain in preset.fx_gains() {
                assert!(gain.abs() <= 3.0 + f32::EPSILON, "高频/中频须 ≤ +3dB");
            }
        }
        assert_eq!(FxPreset::parse("nope"), FxPreset::OFF);
    }

    #[test]
    fn dsp_modes_are_mutually_exclusive() {
        let mut eq = EqSettings::default();
        eq.switch_to_eq();
        assert_eq!(eq.dsp_mode, DspMode::Eq);
        assert!(eq.enabled, "切到 EQ 时均衡器链开启");
        assert_eq!(eq.fx, FxPreset::OFF, "切到 EQ 时音效侧必须关闭");

        // 切到 FX：EQ 侧的 enabled 与手动增益都不再生效。
        eq.set_band(0, 12.0);
        eq.switch_to_fx(FxPreset::ALL[2]);
        assert_eq!(eq.dsp_mode, DspMode::Fx);
        assert_eq!(eq.fx.bass, 4.0);
        assert_eq!(
            eq.effective_gains(),
            FxPreset::ALL[2].fx_gains(),
            "FX 模式只走预设曲线"
        );
        assert_eq!(
            eq.effective_bass(),
            4.0,
            "FX 模式低音走预设，与手动 EQ 值无关"
        );

        // 关闭后所有链都直通，无残留。
        eq.switch_off();
        assert_eq!(eq.dsp_mode, DspMode::Off);
        assert_eq!(eq.effective_bass(), 0.0);
        assert_eq!(eq.effective_reverb(), 0.0);
        assert_eq!(eq.effective_width(), 0.0);
        assert_eq!(eq.effective_gains(), [0.0; 10]);
    }

    #[test]
    fn auto_gain_compensates_positive_boost() {
        let mut eq = EqSettings::default();
        eq.switch_to_eq();
        for gain in eq.gains.iter_mut() {
            *gain = 6.0;
        }
        let compensated = eq.compensated_preamp_db();
        assert!(compensated < 0.0, "正增益应触发衰减补偿：{compensated}");
        assert!(compensated >= -6.0, "补偿不应超过 -6dB");
        eq.auto_gain = false;
        assert_eq!(
            eq.compensated_preamp_db(),
            eq.preamp,
            "关闭补偿后回落原前置增益"
        );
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
            eq.dsp_mode = DspMode::Eq;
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
            eq.dsp_mode = DspMode::Eq;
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
