//! 音效：十段均衡器 / FX 预设统一链（EffectChain）+ 参数模型。
//!
//! 实际 DSP 全部在 `fx_engine`（FxProcessor / EqProcessor）：
//! 解码 → EffectChain（按模式分派）→ K 加权 AGC → 真峰值 Limiter → 播放。
//! 参数经 `Arc<FxControl>` 原子快照无锁同步，界面拖动实时生效。
//!
//! 本模块只保留：参数模型（EqSettings / FxPreset / Preset）、模式互斥逻辑、
//! rodio Source 包装（EffectChain）与设置页展示用的阶段清单。

// 部分公共 API / 测试常量在个别构建配置下未直接引用，保留以免误删。
#![allow(dead_code)]

use crate::media::apo::ApoFilter;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::time::Duration;

/// 十个频段（Hz），按倍频程分布，覆盖 31Hz ~ 16kHz。
pub const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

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

/// 音效预设（UI 元数据：key / 文案 / 展示参数）。
/// 实际 DSP 参数以 `fx_engine::PRESETS` 配置表为准，这里的数值仅供
/// 设置页阶段清单展示，文案必须与引擎实际行为一致。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxPreset {
    pub key: &'static str,
    pub label: &'static str,
    /// 效果说明（选中后展示给用户）
    pub description: &'static str,
    /// 低音增强（dB，0~4，展示用）
    pub bass: f32,
    /// 立体声展宽（0~1，展示用）
    pub width: f32,
    /// 混响量（0~0.35，展示用）
    pub reverb: f32,
    /// 中频人声突出（dB，展示用）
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

    /// 内置预设（精选 + 空间/场景），文案与 fx_engine 实际处理一致。
    pub const ALL: &'static [FxPreset] = &[
        FxPreset::OFF,
        FxPreset {
            key: "smart",
            label: "智能音效",
            description: "低架提量感 + 高架提亮 + 轻展宽；低音过量时动态收敛，不轰头",
            bass: 1.5,
            width: 0.18,
            reverb: 0.0,
            presence: 0.6,
        },
        FxPreset {
            key: "bass",
            label: "超重低音",
            description: "低频架 + 下潜峰值 + 2~5 次谐波列，小喇叭也有下潜感，中频干净",
            bass: 4.0,
            width: 0.12,
            reverb: 0.0,
            presence: -0.4,
        },
        FxPreset {
            key: "surround",
            label: "全景环绕",
            description: "全通相位去相关 + 交叉早期反射，包围感强且不染音色，适合耳机",
            bass: 1.2,
            width: 0.62,
            reverb: 0.0,
            presence: 0.2,
        },
        FxPreset {
            key: "stage",
            label: "现场律动",
            description: "短混响模拟小型现场 + 瞬态设计器，鼓点冲击更鲜明，持续音不失真",
            bass: 2.4,
            width: 0.34,
            reverb: 0.22,
            presence: 1.2,
        },
        FxPreset {
            key: "vocal",
            label: "清澈人声",
            description: "中频人声突出 + 侧链去齿音（有齿音才压），压低浑浊低频",
            bass: 0.8,
            width: 0.20,
            reverb: 0.0,
            presence: 2.6,
        },
        FxPreset {
            key: "outdoor",
            label: "外放环绕",
            description: "相位去相关 + 早期反射补偿外放声场的单薄感，小音量下依然饱满",
            bass: 2.0,
            width: 0.48,
            reverb: 0.0,
            presence: 0.8,
        },
        FxPreset {
            key: "hall",
            label: "虚拟音乐厅",
            description: "FDN 音乐厅混响 + 非等距早期反射，尾音绵密自然，适合古典与器乐",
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

    /// 预设用于中频塑形的 EQ 增益（仅 1k/2k 两段，展示用）。
    pub fn fx_gains(self) -> [f32; 10] {
        let mut gains = [0.0; 10];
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
    /// 低音增强（dB，0~12，展示用）
    pub bass_boost: f32,
    /// 混响混合量（0~1，展示用）
    pub reverb: f32,
    /// 立体声展宽（0~1，展示用）
    pub stereo_width: f32,
    /// DSP 工作模式：均衡器 / 音效互斥，Off 为原声直通
    pub dsp_mode: DspMode,
    /// 音效预设（FX 模式下生效）
    pub fx: FxPreset,
    /// 自动增益补偿：开启后 K 加权 AGC 做响度对齐（防削波由 AGC+Limiter 承担）；
    /// 关闭时改用启发式前置衰减预留限幅余量。
    pub auto_gain: bool,
    /// APO 导入的原生参数滤波链（EQ 模式下优先于十段渲染）。
    pub apo_filters: Vec<ApoFilter>,
    /// 是否按原生链渲染；拖动频段滑块 / 选预设 / 重置后退出，回到十段。
    /// 前置增益仍作用于原生链（APO 的 Preamp 语义），不会退出。
    pub apo_active: bool,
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
            apo_filters: Vec::new(),
            apo_active: false,
            version: 1,
        }
    }
}

impl EqSettings {
    /// 应用预设（会覆盖手动增益，并退出 APO 原生渲染）。
    pub fn apply_preset(&mut self, preset: Preset) {
        self.preset = preset;
        self.gains = preset.gains();
        self.apo_active = false;
        self.version += 1;
    }

    /// 拖动某个频段：退出 APO 原生渲染，以当前近似曲线为起点手动调整。
    pub fn set_band(&mut self, band: usize, gain: f32) {
        if band < BANDS.len() {
            self.gains[band] = gain.clamp(-12.0, 12.0);
            self.apo_active = false;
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

    /// 当前 FX 模式下低音增强的有效值（dB，展示用）。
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

    /// 均衡器实际生效的频段增益（展示用）：EQ 模式用手动曲线，FX 用预设中频塑形。
    pub fn effective_gains(&self) -> [f32; 10] {
        match self.dsp_mode {
            DspMode::Eq if self.enabled => self.gains,
            DspMode::Fx => self.fx.fx_gains(),
            DspMode::Off | DspMode::Eq => [0.0; 10],
        }
    }

    /// 启发式前置衰减：按正增益频段的能量反推前置衰减，预留限幅余量。
    /// **只在自动增益补偿关闭时使用**——开启时由 K 加权 AGC + Limiter 承担
    /// 防削波与响度对齐，若再叠加这层衰减会双重压低音量（开 EQ 反而变轻）。
    pub fn compensated_preamp_db(&self) -> f32 {
        let base = self.preamp;
        let gains = self.effective_gains();
        let boost_energy: f32 = gains
            .iter()
            .filter(|gain| **gain > 0.0)
            .map(|gain| gain / 12.0)
            .sum();
        // 每段最多贡献 1dB 衰减，累计上限 -6dB，避免过度压低音量。
        base - (boost_energy * 2.0).min(6.0)
    }
}

/// 音效链中的处理阶段（设置页展示用）。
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
            EffectId::Equalizer => "31Hz~16kHz 十段峰值滤波（Q≈1.41），含前置增益与真峰值限幅",
            EffectId::BassBoost => "低频架 + 下潜峰值 + 谐波列，抬升低频而不糊掉人声",
            EffectId::Reverb => "FDN 反馈延迟网络 + 早期反射，模拟空间残响",
            EffectId::StereoWiden => "中置/侧向分离 + 全通去相关，扩大声场而不染音色",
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

/// 统一音效链：解码源只需包一层，参数从原子快照读取（无锁），
/// 按模式分派到 FX 预设处理器或均衡器处理器，两者末尾都强制过真峰值 Limiter。
///
/// 采样对齐约定（n 进 n 出）：
/// - 立体声一次消费一对 L/R，输出左、缓存右，下次 next() 输出右；
/// - seek 时**保留** pending_right：丢弃它会吞掉一个采样，导致此后 L/R 永久互换；
/// - 流末尾不成对的左样本按单声道处理输出，不吞样本；
/// - 多声道（>2）源整链旁路（DSP 按立体声对设计，错配会串扰中置/低音炮）。
pub struct EffectChain<S> {
    inner: S,
    control: crate::media::fx_engine::SharedFxControl,
    // Box 堆分配：处理器本体不大（延迟线缓冲已各自堆化），Box 保持回调内零分配。
    fx: Box<crate::media::fx_engine::FxProcessor>,
    eq: Box<crate::media::fx_engine::EqProcessor>,
    channels: u16,
    sample_rate: f32,
    /// 处理完一帧后缓存右声道，下一次 next() 输出（保证 n 进 n 出）。
    pending_right: Option<Sample>,
    last_version: u64,
    last_mode: u8,
    last_preset: u8,
    /// 当前实际处理模式（DSP_FX / DSP_EQ / DSP_OFF）。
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
        // 构造时立即同步一次：播放开始的第一帧就用当前配置。
        chain.sync();
        chain
    }

    /// 设置页展示用的阶段清单。
    pub fn stages(settings: &EqSettings) -> Vec<(EffectId, bool)> {
        EffectId::ALL
            .into_iter()
            .map(|id| (id, id.active(settings)))
            .collect()
    }

    /// 读取原子快照，必要时重建处理器状态（无锁、不自旋）。
    /// 写线程正在发布（version 奇数）时跳过本次同步，512 帧后重试。
    #[inline]
    fn sync(&mut self) {
        use crate::media::fx_engine::{DSP_EQ, DSP_FX, DSP_OFF};
        let Some(snap) = self.control.try_snapshot() else {
            return;
        };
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
                // 只有切预设 / 从其它模式进入才重建；单纯切换 AGC 开关
                // 只更新开关，不截断尾音、不重置 AGC。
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
                // 重新进入 EQ（或首次）清一次历史状态；连续拖动只更新系数。
                if self.active_mode != DSP_EQ {
                    self.eq.reset_state();
                }
                self.eq.configure(
                    &snap.eq_gains,
                    snap.eq_preamp,
                    snap.version,
                    snap.agc_enabled,
                    snap.apo_active,
                    &snap.apo[..snap.apo_count as usize],
                );
                self.active_mode = DSP_EQ;
            }
            _ => self.active_mode = DSP_OFF,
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
        // 多声道（>2）：DSP 按立体声对设计，整链旁路避免错配串扰。
        if self.channels > 2 {
            return self.inner.next();
        }
        // 每 512 个音频帧同步一次参数。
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
        // 处理后输出左、把右缓存到 pending_right。严格 n 进 n 出。
        let left = self.inner.next()?;
        let Some(right) = self.inner.next() else {
            // 流末尾剩一个不成对的左样本：按单声道处理输出，不吞样本。
            let (l, _) = self.process_frame(left, left);
            return Some(l);
        };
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
        // seek 后 DSP 历史无意义：清空滤波器/延迟/动态状态，保留当前预设与
        // EQ 系数。**不清 pending_right**：丢弃缓存的右声道会吞掉一个采样，
        // 使输出奇偶错位、此后左右声道永久互换。让旧右声道照常输出
        // （一个过期采样无害），保持采样对齐。
        self.fx.reset();
        self.eq.reset_state();
        self.inner.try_seek(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::fx_engine::{DSP_EQ, DSP_FX, DSP_OFF, FX_BASS, FX_OFF, FX_SURROUND, FxControl};
    use std::sync::Arc;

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

        let (off_l, _) = render(&control, FX_OFF, 100.0);
        let (bass_l, _) = render(&control, FX_BASS, 100.0);
        assert!(
            bass_l > off_l * 1.5,
            "超重低音应通过原子快照生效: off={off_l} bass={bass_l}"
        );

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
    #[test]
    fn stereo_off_mode_is_sample_exact_identity() {
        let control = Arc::new(FxControl::new());
        control.publish(DSP_OFF, FX_OFF, false, true, &[0.0; 10], 0.0);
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
        assert_eq!(out.len(), expected.len());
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

    /// 流末尾不成对的左样本不得被吞掉（奇数长度流）。
    #[test]
    fn odd_trailing_sample_is_not_dropped() {
        for mode in [DSP_OFF, DSP_FX] {
            let control = Arc::new(FxControl::new());
            control.publish(mode, FX_BASS, false, true, &[0.0; 10], 0.0);
            let mut input = Vec::new();
            for i in 0..64 {
                input.push(i as f32 * 0.01 - 0.3);
                input.push(0.25 - i as f32 * 0.007);
            }
            input.push(0.123); // 第 129 个：不成对的左样本
            let n = input.len();
            let src = StereoTestSource {
                samples: input.into_iter(),
            };
            let chain = EffectChain::new(src, control);
            let out: Vec<f32> = chain.collect();
            assert_eq!(out.len(), n, "mode={mode} 奇数长度流不得吞样本");
            if mode == DSP_OFF {
                assert!((out[n - 1] - 0.123).abs() < 1e-6);
            }
        }
    }

    /// 多声道（5.1）源整链旁路：逐采样恒等，不得按 L/R 错配处理。
    #[test]
    fn multichannel_source_is_bypassed() {
        struct SixChannelSource {
            samples: std::vec::IntoIter<f32>,
        }
        impl Iterator for SixChannelSource {
            type Item = f32;
            fn next(&mut self) -> Option<f32> {
                self.samples.next()
            }
        }
        impl Source for SixChannelSource {
            fn current_span_len(&self) -> Option<usize> {
                None
            }
            fn channels(&self) -> ChannelCount {
                std::num::NonZeroU16::new(6).unwrap()
            }
            fn sample_rate(&self) -> SampleRate {
                std::num::NonZeroU32::new(48_000).unwrap()
            }
            fn total_duration(&self) -> Option<Duration> {
                None
            }
        }
        let control = Arc::new(FxControl::new());
        control.publish(DSP_FX, FX_BASS, false, true, &[0.0; 10], 0.0);
        let input: Vec<f32> = (0..384).map(|i| (i as f32 * 0.013).sin() * 0.4).collect();
        let expected = input.clone();
        let src = SixChannelSource {
            samples: input.into_iter(),
        };
        let chain = EffectChain::new(src, control);
        let out: Vec<f32> = chain.collect();
        assert_eq!(out.len(), expected.len());
        for (a, b) in out.iter().zip(expected.iter()) {
            assert!((a - b).abs() < 1e-6, "多声道必须逐采样旁路");
        }
    }

    /// 可 seek 的立体声源：L 恒 +0.1、R 恒 -0.1，便于校验声道奇偶对齐。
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

    /// 回归：seek 不得把 EQ 配置清空。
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
        assert!(peak > 0.12, "seek 后 EQ 增益应保持: peak={peak}");
    }

    /// 回归：seek 发生在「左已输出、右还在缓存」时不得吞掉右声道，
    /// 否则输出奇偶错位、左右声道永久互换。
    #[test]
    fn seek_preserves_channel_parity() {
        let control = Arc::new(FxControl::new());
        control.publish(DSP_OFF, FX_OFF, false, true, &[0.0; 10], 0.0);
        // L 恒 +0.1、R 恒 -0.1：任何时刻输出都必须 +,-,+,- 交替。
        let mut samples = Vec::with_capacity(96_000);
        for _ in 0..48_000 {
            samples.push(0.1);
            samples.push(-0.1);
        }
        let mut chain = EffectChain::new(SeekableStereoSource::new(samples), control);
        // 消费奇数个样本 → pending_right 必有缓存。
        let first = chain.next().unwrap();
        assert!(first > 0.0);
        chain
            .try_seek(Duration::from_millis(200))
            .expect("seek should succeed");
        // seek 后第一个输出应是缓存的旧右声道（-0.1），随后继续 +,- 交替。
        let mut expect_negative = true;
        for i in 0..2_000 {
            let s = chain.next().unwrap();
            if expect_negative {
                assert!(s < 0.0, "seek 后第 {i} 个样本应为右声道: {s}");
            } else {
                assert!(s > 0.0, "seek 后第 {i} 个样本应为左声道: {s}");
            }
            expect_negative = !expect_negative;
        }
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
        assert!(eq.enabled);
        assert_eq!(eq.fx, FxPreset::OFF);

        eq.set_band(0, 12.0);
        eq.switch_to_fx(FxPreset::ALL[2]);
        assert_eq!(eq.dsp_mode, DspMode::Fx);
        assert_eq!(eq.fx.bass, 4.0);
        assert_eq!(eq.effective_gains(), FxPreset::ALL[2].fx_gains());
        assert_eq!(eq.effective_bass(), 4.0);

        eq.switch_off();
        assert_eq!(eq.dsp_mode, DspMode::Off);
        assert_eq!(eq.effective_bass(), 0.0);
        assert_eq!(eq.effective_reverb(), 0.0);
        assert_eq!(eq.effective_width(), 0.0);
        assert_eq!(eq.effective_gains(), [0.0; 10]);
    }

    /// 启发式前置衰减只补偿正增益、上限 -6dB；是否启用由调用方按
    /// auto_gain 开关决定（开启 AGC 时不叠加，避免双重衰减）。
    #[test]
    fn heuristic_preamp_compensates_positive_boost() {
        let mut eq = EqSettings::default();
        eq.switch_to_eq();
        for gain in eq.gains.iter_mut() {
            *gain = 6.0;
        }
        let compensated = eq.compensated_preamp_db();
        assert!(compensated < 0.0, "正增益应触发衰减补偿：{compensated}");
        assert!(compensated >= -6.0, "补偿不应超过 -6dB");
        // 全平曲线不补偿。
        eq.gains = [0.0; 10];
        assert_eq!(eq.compensated_preamp_db(), eq.preamp);
    }

    /// 拖动滑块 / 应用预设会退出 APO 原生渲染。
    #[test]
    fn editing_exits_apo_native_mode() {
        let mut eq = EqSettings::default();
        eq.apo_filters = vec![ApoFilter::default()];
        eq.apo_active = true;
        eq.set_band(3, 2.0);
        assert!(!eq.apo_active, "拖动滑块应退出原生渲染");
        eq.apo_active = true;
        eq.apply_preset(Preset::Pop);
        assert!(!eq.apo_active, "应用预设应退出原生渲染");
    }
}