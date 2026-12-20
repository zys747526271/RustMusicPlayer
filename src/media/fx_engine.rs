//! FX 预设引擎：配置表驱动的统一处理链。
//!
//! 处理链顺序（所有预设统一）：
//!   输入 → 高通/DC 校正 → 预设主体（EQ/谐波/M-S/空间）→ 动态处理 → AGC → Limiter(-0.3dBFS)
//!
//! 设计约束（用户明确要求）：
//! - 参数抽成配置表 `FxParams`，每个预设一个编译期常量，不散落硬编码。
//! - 回调内零堆分配、零锁、零 unwrap：所有 DSP 状态定长持有，切预设只 reset + configure。
//! - 系数一律按实际 sample_rate 计算。
//! - 所有预设末尾强制串联 Limiter，峰值 ≤ -0.3dBFS。

// 公共 API / 测试常量在部分构建配置下未直接引用，保留以免误删。
#![allow(dead_code)]

use crate::media::dsp::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

/// 预设索引（与 FxPreset::ALL 顺序一致：off/smart/bass/surround/stage/vocal/outdoor/hall）。
pub const FX_OFF: u8 = 0;
pub const FX_SMART: u8 = 1;
pub const FX_BASS: u8 = 2;
pub const FX_SURROUND: u8 = 3;
pub const FX_STAGE: u8 = 4;
pub const FX_VOCAL: u8 = 5;
pub const FX_OUTDOOR: u8 = 6;
pub const FX_HALL: u8 = 7;

/// 早期反射最多 6 个抽头。
pub const MAX_EARLY_TAPS: usize = 6;

/// 单个预设的完整参数配置表。全部为 Copy POD，零堆分配。
#[derive(Clone, Copy, Debug)]
pub struct FxParams {
    pub key: &'static str,
    pub label: &'static str,
    // 输入高通/DC 校正（0 = 关闭）
    pub hp_hz: f32,
    pub hp_q: f32,
    // 低频架 / 高频架
    pub ls_hz: f32,
    pub ls_db: f32,
    pub hs_hz: f32,
    pub hs_db: f32,
    // 三个通用 peak（作用于每声道）
    pub p1: (f32, f32, f32), // (hz, q, db)
    pub p2: (f32, f32, f32),
    pub p3: (f32, f32, f32),
    // M/S 域处理
    pub side_gain: f32,             // Side 倍数，1.0 = 不变
    pub mid_gain_db: f32,           // Mid 增益 dB
    pub side_hp_hz: f32,            // Side 高通（防低频相位抵消），0 = 关
    pub side_peak: (f32, f32, f32), // Side 域 peak（如人声 1~4kHz 凹陷）
    // 低频谐波激励（超重低音）
    pub harm_hp_hz: f32,
    pub harm_lp_hz: f32,
    pub harm_drive: f32,
    pub harm_mix: f32,
    // 空间：交叉延迟（右声道）
    pub cross_ms: f32,
    pub cross_gain: f32,
    // 早期反射（交叉混入对侧）
    pub early_ms: [f32; MAX_EARLY_TAPS],
    pub early_gain: [f32; MAX_EARLY_TAPS],
    // 混响尾（Schroeder）
    pub predelay_ms: f32,
    pub reverb_mix: f32,
    pub reverb_rt60: f32,
    // 瞬态增强
    pub transient_boost: f32,
    pub transient_attack: f32,
    pub transient_release: f32,
    // 动态压缩（0 ratio = 关闭）
    pub comp_db: f32,
    pub comp_ratio: f32,
    pub comp_attack: f32,
    pub comp_release: f32,
    pub comp_rms: bool,
    // AGC 开关
    pub agc: bool,
}

const NO_TAPS: [f32; MAX_EARLY_TAPS] = [0.0; MAX_EARLY_TAPS];

/// 关闭：全旁路。
const P_OFF: FxParams = FxParams {
    key: "off",
    label: "关闭",
    hp_hz: 0.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (0.0, 1.0, 0.0),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.0,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 0.0,
    cross_gain: 0.0,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: false,
    agc: false,
};

/// 智能音效：70Hz +3dB 低架、8kHz +2.5dB 高架、Side×1.15、轻压缩 2:1。
const P_SMART: FxParams = FxParams {
    key: "smart",
    label: "智能音效",
    hp_hz: 0.0,
    hp_q: 0.707,
    ls_hz: 70.0,
    ls_db: 3.0,
    hs_hz: 8000.0,
    hs_db: 2.5,
    p1: (0.0, 1.0, 0.0),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.15,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 0.0,
    cross_gain: 0.0,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: -18.0,
    comp_ratio: 2.0,
    comp_attack: 10.0,
    comp_release: 120.0,
    comp_rms: true,
    agc: true,
};

/// 超重低音：HP32 去次声、80Hz +3dB 低架 + 55Hz +4dB 峰值（Q0.8）+ 100Hz +2dB。
/// 上一版 80Hz +6dB 宽低架会连带抬 150Hz 以上造成浑浊；改为「低架给量感、
/// 峰值给下潜」的组合：55Hz 峰值集中提升下潜段，低架收敛到 +3dB 保整体力度。
/// 带限谐波（60~120Hz 经三次软饱和，只生成奇次谐波、不叠加基频）补"缺失基频"，
/// 让小喇叭也有下潜感，mix 很小且被带通限制，避免奇次谐波泛滥成"电音"。
/// 压缩放宽到 2.5:1 减少泵感。
const P_BASS: FxParams = FxParams {
    key: "bass",
    label: "超重低音",
    hp_hz: 32.0,
    hp_q: 0.707,
    ls_hz: 80.0,
    ls_db: 3.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (55.0, 0.8, 4.0),
    p2: (100.0, 0.9, 2.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.0,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    // 带限谐波：只取 60~120Hz 经三次软饱和谐波，mix 0.12，补下潜不浑浊。
    harm_hp_hz: 60.0,
    harm_lp_hz: 120.0,
    harm_drive: 1.4,
    harm_mix: 0.12,
    cross_ms: 0.0,
    cross_gain: 0.0,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: -14.0,
    comp_ratio: 2.5,
    comp_attack: 20.0,
    comp_release: 200.0,
    comp_rms: true,
    agc: true,
};

/// 全景环绕：Side×1.3、Side HP180、左右对称的 8ms/7ms 互质相位去相关、
/// 3 tap 非等距早期反射。展宽收敛到 1.3 避免声像空洞；左右对称避免单侧低频被削。
const P_SURROUND: FxParams = FxParams {
    key: "surround",
    label: "全景环绕",
    hp_hz: 0.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (0.0, 1.0, 0.0),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.3,
    mid_gain_db: 0.0,
    side_hp_hz: 180.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 8.0,
    cross_gain: 0.7,
    early_ms: [17.0, 37.0, 61.0, 0.0, 0.0, 0.0],
    early_gain: [0.22, 0.15, 0.10, 0.0, 0.0, 0.0],
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: false,
    agc: true,
};

/// 现场律动：40Hz 高通去淤积 + 70Hz +3dB 峰值（Q0.9，比宽低架更干净）、
/// 2.5kHz +2dB；3 tap 早期反射（15/35/60ms）+ RT60 0.4s 短混响营造临场感；
/// 轻瞬态增强 1.2x、压缩 2.5:1、Side×1.2。
const P_STAGE: FxParams = FxParams {
    key: "stage",
    label: "现场律动",
    hp_hz: 40.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (70.0, 0.9, 3.0),
    p2: (2500.0, 1.0, 2.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.2,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 0.0,
    cross_gain: 0.0,
    early_ms: [15.0, 35.0, 60.0, 0.0, 0.0, 0.0],
    early_gain: [0.20, 0.14, 0.09, 0.0, 0.0, 0.0],
    predelay_ms: 12.0,
    reverb_mix: 0.10,
    reverb_rt60: 0.4,
    transient_boost: 1.2,
    transient_attack: 3.0,
    transient_release: 120.0,
    comp_db: -16.0,
    comp_ratio: 2.5,
    comp_attack: 15.0,
    comp_release: 150.0,
    comp_rms: true,
    agc: true,
};

/// 清澈人声：HP80（保男声厚度，120Hz 会削掉基频）、3kHz +3.5dB Q1.0、
/// 200Hz -3dB 宽峰压底鼓/军鼓主体（居中的鼓在 Mid 域，双声道衰减即可压住）、
/// Mid+1.5dB、Side 3kHz -2dB、7kHz -1.5dB 去齿音、轻压缩 2:1。
const P_VOCAL: FxParams = FxParams {
    key: "vocal",
    label: "清澈人声",
    hp_hz: 80.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (3000.0, 1.0, 3.5),
    p2: (200.0, 0.7, -3.0),
    p3: (7000.0, 2.0, -1.5),
    side_gain: 1.0,
    mid_gain_db: 1.5,
    side_hp_hz: 0.0,
    side_peak: (3000.0, 1.0, -2.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 0.0,
    cross_gain: 0.0,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: -20.0,
    comp_ratio: 2.0,
    comp_attack: 10.0,
    comp_release: 120.0,
    comp_rms: true,
    agc: true,
};

/// 外放环绕：HP120、1.5kHz +3dB、交叉延迟 8ms（左右对称）+ 2 tap 早期反射、
/// Side×1.2、压缩 2:1。上一版交叉混合仅 0.22 几乎听不出虚拟立体声，
/// 提到 0.55 并加早期反射，让外放也有可感知的空间感（HP120 保留防轰头）。
const P_OUTDOOR: FxParams = FxParams {
    key: "outdoor",
    label: "外放环绕",
    hp_hz: 120.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (1500.0, 1.0, 3.0),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.2,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 8.0,
    cross_gain: 0.55,
    early_ms: [21.0, 43.0, 0.0, 0.0, 0.0, 0.0],
    early_gain: [0.16, 0.10, 0.0, 0.0, 0.0, 0.0],
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: -18.0,
    comp_ratio: 2.0,
    comp_attack: 15.0,
    comp_release: 150.0,
    comp_rms: true,
    agc: true,
};

/// 虚拟音乐厅：预延迟 24ms、6 tap 非等距早期反射 + 带低通阻尼的多 comb 混响。
/// 早期反射 tap 用互质间隔（不再等距 15ms）避免梳状染色；混响尾由 4 个互质
/// comb + 低通阻尼生成，RT60 1.0s、干湿 78/22，去除上一版的金属电音。
const P_HALL: FxParams = FxParams {
    key: "hall",
    label: "虚拟音乐厅",
    hp_hz: 120.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (0.0, 1.0, 0.0),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.0,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    cross_ms: 0.0,
    cross_gain: 0.0,
    early_ms: [23.0, 41.0, 59.0, 83.0, 109.0, 137.0],
    early_gain: [0.22, 0.18, 0.14, 0.11, 0.08, 0.06],
    predelay_ms: 24.0,
    reverb_mix: 0.22,
    reverb_rt60: 1.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: false,
    agc: true,
};

/// 全部预设配置表（索引 = FX_* 常量）。
pub const PRESETS: [FxParams; 8] = [
    P_OFF, P_SMART, P_BASS, P_SURROUND, P_STAGE, P_VOCAL, P_OUTDOOR, P_HALL,
];

pub fn params_for(index: u8) -> &'static FxParams {
    let i = (index as usize).min(PRESETS.len() - 1);
    &PRESETS[i]
}

/// 按 key 找预设索引（默认 OFF）。UI 传入 key 时用。
pub fn index_for_key(key: &str) -> u8 {
    for (i, p) in PRESETS.iter().enumerate() {
        if p.key == key {
            return i as u8;
        }
    }
    FX_OFF
}

// ---------------------------------------------------------------------------
// Schroeder 混响尾（每声道 2 comb + 2 allpass，基于定长 DelayLine）
// ---------------------------------------------------------------------------

// 每声道 2 个 comb，互质基准延迟（samples @44.1k，来自 Freeverb），按实际
// sample_rate 缩放；互质延迟把共振峰打散、避免出现单一音高的金属铃音。
const COMB_BASE: [f32; 4] = [1116.0, 1188.0, 1277.0, 1356.0];
const ALLPASS_BASE: f32 = 556.0;
const REVERB_REF_SR: f32 = 44_100.0;

#[derive(Clone, Copy, Debug)]
struct ReverbTail {
    combs: [LongDelay; 4],
    comb_damp: [f32; 4], // 每个 comb 的反馈低通状态
    ap_l: ShortDelay,
    ap_r: ShortDelay,
    comb_delay: [f32; 4],
    ap_delay: f32,
    /// 每个 comb 独立反馈系数。上一版在循环里反复覆盖同一个值，
    /// 4 个 comb 最终全用最后一个延迟算出的系数，RT60 不一致。
    feedback: [f32; 4],
    damp: f32, // 反馈路径低通系数：越大高频衰减越快，去金属音
    ap_feedback: f32,
    /// 进入 comb 前的输入归一化。高反馈 comb 的稳态增益约 1/(1-feedback)，
    /// 两个 comb 平均后不缩放会达到 6 倍以上（音乐厅 RT60=1s 时），导致湿声
    /// 过响、泵动和限幅失真。按 `4 / Σ(1/(1-feedback_i))` 归一化到单声道稳态
    /// 增益约 1，再按 reverb_mix 混合。
    input_gain: f32,
    enabled: bool,
}

impl ReverbTail {
    fn new() -> Self {
        Self {
            combs: std::array::from_fn(|_| LongDelay::new()),
            comb_damp: [0.0; 4],
            ap_l: ShortDelay::new(),
            ap_r: ShortDelay::new(),
            comb_delay: [0.0; 4],
            ap_delay: 0.0,
            feedback: [0.0; 4],
            damp: 0.5,
            ap_feedback: 0.5,
            input_gain: 0.25,
            enabled: false,
        }
    }

    fn configure(&mut self, sample_rate: f32, mix: f32, rt60: f32) {
        self.enabled = mix > 0.001 && rt60 > 0.0;
        if !self.enabled {
            return;
        }
        let scale = sample_rate / REVERB_REF_SR;
        let rt_samples = (rt60.max(0.1) * sample_rate).max(1.0);
        let mut inv_gain_sum = 0.0_f32;
        for i in 0..4 {
            self.comb_delay[i] = COMB_BASE[i] * scale;
            // feedback 由 RT60 反推：衰减到 -60dB 所需的反馈系数。
            // 每个 comb 延迟不同，必须各自计算，不能共用最后一个值。
            self.feedback[i] = 10.0_f32.powf(-3.0 * self.comb_delay[i] / rt_samples);
            inv_gain_sum += 1.0 / (1.0 - self.feedback[i]).max(1e-3);
        }
        // 左右各两个 comb 取平均（*0.5），4 个 comb 的稳态总增益为
        // `input_gain * 0.25 * inv_gain_sum`，设为 1 得 input_gain = 4 / sum。
        self.input_gain = 4.0 / inv_gain_sum.max(1e-3);
        self.ap_delay = ALLPASS_BASE * scale;
        self.ap_feedback = 0.5;
        // 低通阻尼：反馈路径一阶低通，抑制高频共振（去金属音的关键）。
        // 0.5 对应约 0.11*sr 的截止，能留住空间感又压掉刺耳金属泛音。
        self.damp = 0.5;
    }

    /// comb：反馈经一阶低通阻尼后再送回延迟线，避免高频不断提升形成金属音。
    #[inline]
    fn comb(
        line: &mut LongDelay,
        damp_state: &mut f32,
        input: f32,
        delay: f32,
        feedback: f32,
        damp: f32,
    ) -> f32 {
        let out = line.read(delay);
        *damp_state = out * (1.0 - damp) + *damp_state * damp;
        line.write(input + *damp_state * feedback);
        out
    }

    #[inline]
    fn allpass(line: &mut ShortDelay, input: f32, delay: f32, feedback: f32) -> f32 {
        let buf = line.read(delay);
        let out = -input + buf;
        line.write(input + buf * feedback);
        out
    }

    #[inline]
    fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        if !self.enabled {
            return frame;
        }
        let (d, af) = (self.damp, self.ap_feedback);
        let in_l = frame.l * self.input_gain;
        let in_r = frame.r * self.input_gain;
        // 左右各 2 个 comb（交错分配互质延迟），叠加后乘 0.5 归一。
        let mut wl = 0.0_f32;
        let mut wr = 0.0_f32;
        for i in 0..4 {
            let c = Self::comb(
                &mut self.combs[i],
                &mut self.comb_damp[i],
                if i % 2 == 0 { in_l } else { in_r },
                self.comb_delay[i],
                self.feedback[i],
                d,
            );
            if i % 2 == 0 {
                wl += c;
            } else {
                wr += c;
            }
        }
        wl *= 0.5;
        wr *= 0.5;
        // allpass 只扩散脉冲、不改变幅度，打散 comb 的规律性。
        wl = Self::allpass(&mut self.ap_l, wl, self.ap_delay, af);
        wr = Self::allpass(&mut self.ap_r, wr, self.ap_delay, af);
        StereoFrame::new(wl, wr)
    }

    fn reset(&mut self) {
        for line in &mut self.combs {
            line.reset();
        }
        self.comb_damp = [0.0; 4];
        self.ap_l.reset();
        self.ap_r.reset();
    }
}

// ---------------------------------------------------------------------------
// FxProcessor：统一处理链
// ---------------------------------------------------------------------------

/// 预设处理器：持有全部定长 DSP 状态，按配置表逐帧处理立体声。
/// 切换预设/采样率时调用 `configure`，内部全部 reset，无残留。
#[derive(Clone, Copy, Debug)]
pub struct FxProcessor {
    sample_rate: f32,
    // 每声道频谱塑形
    hp: [Biquad; 2],
    ls: [Biquad; 2],
    hs: [Biquad; 2],
    p1: [Biquad; 2],
    p2: [Biquad; 2],
    p3: [Biquad; 2],
    // 谐波带通
    harm_hp: [Biquad; 2],
    harm_lp: [Biquad; 2],
    // M/S 域
    side_hp: Biquad,
    side_peak: Biquad,
    // 空间
    /// 左右各一条交叉延迟线。上一版只有一条且只作用于右声道，8ms 延迟
    /// 在 62.5Hz 附近反相相消，右耳低频掉约 8dB，听感是左耳比右耳响。
    cross_l: ShortDelay,
    cross_r: ShortDelay,
    /// 早期反射最长 137ms：@192k 需要 26304 samples，容量必须覆盖高采样率。
    early_l: EarlyReflections<32768, MAX_EARLY_TAPS>,
    early_r: EarlyReflections<32768, MAX_EARLY_TAPS>,
    /// 左右各一条预延迟线。上一版只有一条：`write_read(l)` 后紧接 `read()`
    /// 读的是同一位置，左右拿到同一个左声道样本，混响输入被单声道化。
    predelay_l: LongDelay,
    predelay_r: LongDelay,
    reverb: ReverbTail,
    // 动态
    transient_env: [EnvelopeFollower; 2],
    /// 立体声联动压缩器：左右共用同一检测器与增益，避免单侧瞬态导致声像偏移。
    comp: Compressor,
    agc: Agc,
    limiter: Limiter,
    // 当前配置
    params: FxParams,
    /// 关闭预设时直接旁路，避免每采样比较字符串。
    bypass: bool,
    /// 设置页「自动增益补偿」开关：关闭后不做响度对齐（保留预设自身的 EQ/空间处理）。
    agc_enabled: bool,
}

impl FxProcessor {
    pub fn new(sample_rate: f32) -> Self {
        let mut p = Self {
            sample_rate,
            hp: [Biquad::default(); 2],
            ls: [Biquad::default(); 2],
            hs: [Biquad::default(); 2],
            p1: [Biquad::default(); 2],
            p2: [Biquad::default(); 2],
            p3: [Biquad::default(); 2],
            harm_hp: [Biquad::default(); 2],
            harm_lp: [Biquad::default(); 2],
            side_hp: Biquad::default(),
            side_peak: Biquad::default(),
            cross_l: ShortDelay::new(),
            cross_r: ShortDelay::new(),
            early_l: EarlyReflections::new(sample_rate, &NO_TAPS, &NO_TAPS),
            early_r: EarlyReflections::new(sample_rate, &NO_TAPS, &NO_TAPS),
            predelay_l: LongDelay::new(),
            predelay_r: LongDelay::new(),
            reverb: ReverbTail::new(),
            transient_env: [
                EnvelopeFollower::new(Detect::Peak, 2.0, 100.0, sample_rate),
                EnvelopeFollower::new(Detect::Peak, 2.0, 100.0, sample_rate),
            ],
            comp: Compressor::new(sample_rate, 0.0, 1.0, 10.0, 120.0, Detect::Rms),
            agc: Agc::new(sample_rate),
            limiter: Limiter::new(sample_rate, 2.0, 300.0),
            params: P_OFF,
            bypass: true,
            agc_enabled: true,
        };
        p.configure(0, sample_rate, true);
        p
    }

    fn cfg_bq(bq: &mut Biquad, enabled: bool, kind: BiquadKind, sr: f32, f: f32, q: f32, db: f32) {
        if enabled && f > 0.0 {
            bq.configure(kind, sr, f, q, db);
        } else {
            *bq = Biquad::default(); // identity：直通
        }
    }

    /// 切换到指定预设。全部状态先 reset 再按新参数 configure，杜绝残留。
    /// `agc_enabled` 来自设置页「自动增益补偿」开关。
    pub fn configure(&mut self, index: u8, sample_rate: f32, agc_enabled: bool) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.params = *params_for(index);
        self.agc_enabled = agc_enabled;
        self.bypass = self.params.key == "off";
        let p = self.params;
        let sr = self.sample_rate;

        for ch in 0..2 {
            Self::cfg_bq(
                &mut self.hp[ch],
                p.hp_hz > 0.0,
                BiquadKind::HighPass,
                sr,
                p.hp_hz,
                p.hp_q,
                0.0,
            );
            Self::cfg_bq(
                &mut self.ls[ch],
                p.ls_db.abs() > 0.01,
                BiquadKind::LowShelf,
                sr,
                p.ls_hz,
                0.7,
                p.ls_db,
            );
            Self::cfg_bq(
                &mut self.hs[ch],
                p.hs_db.abs() > 0.01,
                BiquadKind::HighShelf,
                sr,
                p.hs_hz,
                0.7,
                p.hs_db,
            );
            Self::cfg_bq(
                &mut self.p1[ch],
                p.p1.2.abs() > 0.01,
                BiquadKind::Peak,
                sr,
                p.p1.0,
                p.p1.1,
                p.p1.2,
            );
            Self::cfg_bq(
                &mut self.p2[ch],
                p.p2.2.abs() > 0.01,
                BiquadKind::Peak,
                sr,
                p.p2.0,
                p.p2.1,
                p.p2.2,
            );
            Self::cfg_bq(
                &mut self.p3[ch],
                p.p3.2.abs() > 0.01,
                BiquadKind::Peak,
                sr,
                p.p3.0,
                p.p3.1,
                p.p3.2,
            );
            Self::cfg_bq(
                &mut self.harm_hp[ch],
                p.harm_mix > 0.0,
                BiquadKind::HighPass,
                sr,
                p.harm_hp_hz,
                0.707,
                0.0,
            );
            Self::cfg_bq(
                &mut self.harm_lp[ch],
                p.harm_mix > 0.0,
                BiquadKind::LowPass,
                sr,
                p.harm_lp_hz,
                0.707,
                0.0,
            );
        }
        Self::cfg_bq(
            &mut self.side_hp,
            p.side_hp_hz > 0.0,
            BiquadKind::HighPass,
            sr,
            p.side_hp_hz,
            0.707,
            0.0,
        );
        Self::cfg_bq(
            &mut self.side_peak,
            p.side_peak.2.abs() > 0.01,
            BiquadKind::Peak,
            sr,
            p.side_peak.0,
            p.side_peak.1,
            p.side_peak.2,
        );

        self.early_l.reconfigure(sr, &p.early_ms, &p.early_gain);
        self.early_r.reconfigure(sr, &p.early_ms, &p.early_gain);
        self.cross_l.reset();
        self.cross_r.reset();
        self.predelay_l.reset();
        self.predelay_r.reset();
        self.reverb = ReverbTail::new();
        self.reverb.configure(sr, p.reverb_mix, p.reverb_rt60);

        let detect = if p.comp_rms {
            Detect::Rms
        } else {
            Detect::Peak
        };
        if p.comp_ratio > 0.0 {
            self.comp = Compressor::new(
                sr,
                p.comp_db,
                p.comp_ratio,
                p.comp_attack,
                p.comp_release,
                detect,
            );
        } else {
            self.comp = Compressor::new(sr, 0.0, 1.0, 10.0, 120.0, detect);
        }
        self.transient_env = [
            EnvelopeFollower::new(
                Detect::Peak,
                p.transient_attack.max(1.0),
                p.transient_release.max(1.0),
                sr,
            ),
            EnvelopeFollower::new(
                Detect::Peak,
                p.transient_attack.max(1.0),
                p.transient_release.max(1.0),
                sr,
            ),
        ];
        self.agc = Agc::new(sr);
        self.limiter = Limiter::new(sr, 2.0, 300.0);
    }

    /// 只更新 AGC 开关，不重置混响/延迟线状态（切换开关时不截断尾音）。
    pub fn set_agc_enabled(&mut self, enabled: bool) {
        self.agc_enabled = enabled;
    }

    /// 处理一帧立体声。
    #[inline]
    pub fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        let p = self.params;
        if self.bypass {
            return frame; // 彻底旁路，无任何状态推进
        }
        // 记录干声参考能量，供末尾相对 AGC 对齐响度（开/关音效音量一致）。
        let ref_mono = ((frame.l * frame.l + frame.r * frame.r) * 0.5).sqrt();

        // 1. 每声道：高通 → 低架 → 高架 → peak1/2/3
        let mut l = self.hp[0].process_sample(frame.l);
        let mut r = self.hp[1].process_sample(frame.r);
        l = self.ls[0].process_sample(l);
        r = self.ls[1].process_sample(r);
        l = self.hs[0].process_sample(l);
        r = self.hs[1].process_sample(r);
        l = self.p1[0].process_sample(l);
        r = self.p1[1].process_sample(r);
        l = self.p2[0].process_sample(l);
        r = self.p2[1].process_sample(r);
        l = self.p3[0].process_sample(l);
        r = self.p3[1].process_sample(r);

        // 2. 低频谐波激励：带通 → 三次软饱和谐波（去掉线性基频，仅补谐波）→ 混回
        if p.harm_mix > 0.0 {
            let bp_l = self.harm_lp[0].process_sample(self.harm_hp[0].process_sample(l));
            let bp_r = self.harm_lp[1].process_sample(self.harm_hp[1].process_sample(r));
            let h_l = cubic_harmonic(bp_l, p.harm_drive * 2.0) * p.harm_mix;
            let h_r = cubic_harmonic(bp_r, p.harm_drive * 2.0) * p.harm_mix;
            l += h_l;
            r += h_r;
        }

        // 3. M/S 域：Mid 增益、Side 高通/peak/展宽
        let (mid, side0) = StereoFrame::new(l, r).to_ms();
        let mid = mid * db_to_linear(p.mid_gain_db);
        let mut side = self.side_hp.process_sample(side0);
        side = self.side_peak.process_sample(side);
        side *= p.side_gain;
        let fused = StereoFrame::from_ms(mid, side);
        l = fused.l;
        r = fused.r;

        // 4. 空间：左右对称的相位去相关 + 早期反射交叉混入对侧。
        // 上一版只对右声道做自延迟，8ms 在 62.5Hz 反相相消，右耳低频掉约 8dB。
        // 现在左右各一条延迟线，用互质延迟（基准 cross_ms 与 cross_ms×7/8）打散
        // 梳状共振峰，两声道能量对称、不再一边倒。
        if p.cross_ms > 0.0 {
            let dl = p.cross_ms / 1000.0 * self.sample_rate;
            let dr = (p.cross_ms * 7.0 / 8.0) / 1000.0 * self.sample_rate;
            let delayed_l = self.cross_l.write_read(l, dl);
            let delayed_r = self.cross_r.write_read(r, dr);
            l = delayed_l * p.cross_gain + l * (1.0 - p.cross_gain);
            r = delayed_r * p.cross_gain + r * (1.0 - p.cross_gain);
        }
        if p.early_gain[0] > 0.0 {
            let wet_l = self.early_l.process(l);
            let wet_r = self.early_r.process(r);
            l += wet_r;
            r += wet_l;
        }

        // 5. 混响尾（音乐厅）：预延迟 + Schroeder，干湿混合
        if self.reverb.enabled {
            let pd = p.predelay_ms / 1000.0 * self.sample_rate;
            let dl = self.predelay_l.write_read(l, pd);
            let dr = self.predelay_r.write_read(r, pd);
            let wet = self.reverb.process(StereoFrame::new(dl, dr));
            let dry = 1.0 - p.reverb_mix;
            l = l * dry + wet.l * p.reverb_mix;
            r = r * dry + wet.r * p.reverb_mix;
        }

        // 6. 动态：瞬态增强 + 压缩
        if p.transient_boost > 1.0 {
            let el = self.transient_env[0].process(l);
            let er = self.transient_env[1].process(r);
            // 包络上升沿（当前 > 平滑包络的部分）视为瞬态，放大之。
            let tl = if l.abs() > el {
                (l.abs() - el) * (p.transient_boost - 1.0)
            } else {
                0.0
            };
            let tr = if r.abs() > er {
                (r.abs() - er) * (p.transient_boost - 1.0)
            } else {
                0.0
            };
            l += tl.copysign(l);
            r += tr.copysign(r);
        }
        if p.comp_ratio > 0.0 {
            let (cl, cr) = self.comp.process_stereo(l, r);
            l = cl;
            r = cr;
        }

        // 7. AGC（长时相对响度估计：以处理前干声为参考）
        // 左右能量均值 sqrt((l²+r²)/2) 对声像/相位不敏感；目标增益使输出
        // 长时 RMS 贴近输入干声，关闭/开启音效及各预设之间响度一致。
        if p.agc && self.agc_enabled {
            let mono = ((l * l + r * r) * 0.5).sqrt();
            let g = self.agc.process(ref_mono, mono);
            l *= g;
            r *= g;
        }

        // 8. Limiter（强制，-0.3dBFS 天花板，2ms lookahead）
        self.limiter.process(StereoFrame::new(l, r))
    }

    pub fn reset(&mut self) {
        self.configure(self.params_index_hint(), self.sample_rate, self.agc_enabled);
    }

    /// 测试专用：覆盖 AGC 开关。算法效果验收需关闭 AGC 测纯 DSP 增益，
    /// 响度对齐验收需开启 AGC。生产路径不调用，始终用配置表值。
    pub fn set_agc_for_test(&mut self, enabled: bool) {
        self.params.agc = enabled;
    }

    /// 由当前 params.key 反推索引（用于 reset；configure 已存 params）。
    fn params_index_hint(&self) -> u8 {
        index_for_key(self.params.key)
    }
}

// ---------------------------------------------------------------------------
// 离线验收测试
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// 原子参数快照（无锁：UI 写原子，音频回调读原子）
// ---------------------------------------------------------------------------

/// DSP 工作模式：0=原声直通，1=音效(FxProcessor)，2=均衡器(EqProcessor)。
pub const DSP_OFF: u8 = 0;
pub const DSP_FX: u8 = 1;
pub const DSP_EQ: u8 = 2;

/// 一帧参数快照（Copy，回调内从原子读取，零锁零分配）。
#[derive(Clone, Copy, Debug)]
pub struct DspSnapshot {
    pub mode: u8,
    pub preset: u8,
    pub eq_enabled: bool,
    pub agc_enabled: bool,
    pub eq_gains: [f32; 10],
    pub eq_preamp: f32,
    pub version: u64,
}

/// 无锁参数控制块：UI 侧 `publish` 用 seqlock 写（写开始 version 变奇数，
/// 写完再变偶数），音频回调 `snapshot` 读前后两次 version 一致才采用，
/// 杜绝 mode/增益撕裂读。version 每次发布 +2，仍保持单调递增。
pub struct FxControl {
    mode: AtomicU8,
    preset: AtomicU8,
    eq_enabled: AtomicU8,
    agc_enabled: AtomicU8,
    eq_gains: [AtomicU32; 10],
    eq_preamp: AtomicU32,
    version: AtomicU64,
}

impl FxControl {
    pub fn new() -> Self {
        Self {
            mode: AtomicU8::new(DSP_OFF),
            preset: AtomicU8::new(FX_OFF),
            eq_enabled: AtomicU8::new(0),
            agc_enabled: AtomicU8::new(1),
            eq_gains: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            eq_preamp: AtomicU32::new(0.0_f32.to_bits()),
            version: AtomicU64::new(0),
        }
    }

    /// UI 侧发布完整参数（无锁）。`bands` 为 10 段增益 dB，`preamp` 为前置增益 dB。
    /// `agc_enabled` 对应设置页「自动增益补偿」开关，关闭后 FX/EQ 都不做响度对齐。
    pub fn publish(
        &self,
        mode: u8,
        preset: u8,
        eq_enabled: bool,
        agc_enabled: bool,
        bands: &[f32; 10],
        preamp: f32,
    ) {
        // 进入写临界区：version 变奇数（SeqCst 保证后续字段写入不会被重排到前面）。
        self.version.fetch_add(1, Ordering::SeqCst);
        for i in 0..10 {
            self.eq_gains[i].store(bands[i].to_bits(), Ordering::Relaxed);
        }
        self.eq_preamp.store(preamp.to_bits(), Ordering::Relaxed);
        self.preset.store(preset, Ordering::Relaxed);
        self.eq_enabled
            .store(if eq_enabled { 1 } else { 0 }, Ordering::Relaxed);
        self.agc_enabled
            .store(if agc_enabled { 1 } else { 0 }, Ordering::Relaxed);
        self.mode.store(mode, Ordering::Relaxed);
        // 退出写临界区：version 变偶数，作为新快照的发布点。
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    /// 音频回调侧读取一致快照（无锁、无分配）。seqlock 重试直到前后 version 相同；
    /// 写端只在设置变更时短暂进入临界区，正常一两次即可成功。
    #[inline]
    pub fn snapshot(&self) -> DspSnapshot {
        loop {
            let v1 = self.version.load(Ordering::SeqCst);
            if v1 & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let eq_gains =
                std::array::from_fn(|i| f32::from_bits(self.eq_gains[i].load(Ordering::Relaxed)));
            let snap = DspSnapshot {
                mode: self.mode.load(Ordering::Relaxed),
                preset: self.preset.load(Ordering::Relaxed),
                eq_enabled: self.eq_enabled.load(Ordering::Relaxed) != 0,
                agc_enabled: self.agc_enabled.load(Ordering::Relaxed) != 0,
                eq_gains,
                eq_preamp: f32::from_bits(self.eq_preamp.load(Ordering::Relaxed)),
                version: v1,
            };
            if self.version.load(Ordering::SeqCst) == v1 {
                return snap;
            }
            std::hint::spin_loop();
        }
    }
}

/// 供 UI/AudioEngine 持有的共享控制块。
pub type SharedFxControl = Arc<FxControl>;

// ---------------------------------------------------------------------------
// EqProcessor：十段均衡器模式（同样过 AGC + Limiter，与 FX 链顺序一致）
// ---------------------------------------------------------------------------

/// 十段峰值均衡器（频率与 effects::BANDS 一致），含前置增益、AGC、Limiter。
/// 用于「均衡器」模式和 APO 导入，与 FX 共享同一处理链语义。
#[derive(Clone, Copy, Debug)]
pub struct EqProcessor {
    sample_rate: f32,
    bands: [[Biquad; 2]; 10],
    preamp: f32,
    agc: Agc,
    agc_enabled: bool,
    limiter: Limiter,
    version: u64,
}

impl EqProcessor {
    pub const BANDS: [f32; 10] = [
        31.0, 62.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
    ];
    const QS: [f32; 10] = [0.7, 0.8, 0.9, 1.0, 1.0, 1.0, 1.0, 0.9, 0.85, 0.8];

    pub fn new(sample_rate: f32) -> Self {
        // Rust 不支持 [[T;2];10] 直接写，用 from_fn 生成。
        let bands: [[Biquad; 2]; 10] =
            std::array::from_fn(|_| [Biquad::default(), Biquad::default()]);
        Self {
            sample_rate,
            bands,
            preamp: 1.0,
            agc: Agc::new(sample_rate),
            agc_enabled: true,
            limiter: Limiter::new(sample_rate, 2.0, 300.0),
            version: u64::MAX,
        }
    }

    /// 当用户调整增益（version 变化）时重建系数。
    /// 连续拖动只更新系数并保留滤波器 / AGC / Limiter 状态，避免每帧清零
    /// 造成咔哒声、AGC 反复从 1.0 重启；首次配置时由调用方先 reset_state。
    pub fn configure(
        &mut self,
        gains: &[f32; 10],
        preamp_db: f32,
        version: u64,
        agc_enabled: bool,
    ) {
        if version == self.version {
            return;
        }
        let first = self.version == u64::MAX;
        self.version = version;
        self.agc_enabled = agc_enabled;
        self.preamp = db_to_linear(preamp_db);
        for b in 0..10 {
            for ch in 0..2 {
                if first {
                    self.bands[b][ch].configure(
                        BiquadKind::Peak,
                        self.sample_rate,
                        Self::BANDS[b],
                        Self::QS[b],
                        gains[b],
                    );
                } else {
                    // 保留滤波器历史状态，仅更新系数。
                    self.bands[b][ch].update_coefficients(
                        BiquadKind::Peak,
                        self.sample_rate,
                        Self::BANDS[b],
                        Self::QS[b],
                        gains[b],
                    );
                }
            }
        }
        if first {
            self.agc.reset();
            self.limiter.reset();
        }
    }

    /// 清空全部动态/滤波历史状态但保留当前系数与 version（seek / 重新进入 EQ 用）。
    pub fn reset_state(&mut self) {
        for bands in &mut self.bands {
            for band in bands {
                band.reset();
            }
        }
        self.agc.reset();
        self.limiter.reset();
    }

    #[inline]
    pub fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        // 参考输入 = 干声 × 前置增益，AGC 只补偿均衡后的净提升，不抵消静态
        // 前置增益衰减，同时保证开/关 EQ 音量接近。
        let ref_mono = ((frame.l * frame.l + frame.r * frame.r) * 0.5).sqrt() * self.preamp;
        let mut l = frame.l * self.preamp;
        let mut r = frame.r * self.preamp;
        for b in 0..10 {
            l = self.bands[b][0].process_sample(l);
            r = self.bands[b][1].process_sample(r);
        }
        if self.agc_enabled {
            let mono = ((l * l + r * r) * 0.5).sqrt();
            let g = self.agc.process(ref_mono, mono);
            l *= g;
            r *= g;
        }
        self.limiter.process(StereoFrame::new(l, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// 渲染一段信号经过指定预设，返回逐帧输出与统计。
    /// FxProcessor 含 4×128KB 混响延迟线，构造期栈峰值较大，放到 16MB 栈的
    /// 专用线程里跑，避免测试线程默认栈（2MB）溢出。生产路径已在 EffectChain
    /// 中 Box 化，不受影响。
    fn render(
        signal: impl FnMut(usize) -> StereoFrame + Send + 'static,
        frames: usize,
        preset: u8,
        agc: bool,
    ) -> Vec<StereoFrame> {
        std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                let mut fx = FxProcessor::new(SR);
                fx.configure(preset, SR, agc);
                let mut out = Vec::with_capacity(frames);
                let mut signal = signal;
                for i in 0..frames {
                    out.push(fx.process(signal(i)));
                }
                out
            })
            .expect("spawn render thread")
            .join()
            .expect("render thread finished")
    }

    fn rms(frames: &[StereoFrame]) -> f32 {
        let mut sum = 0.0_f64;
        for f in frames {
            sum += (f.l as f64) * (f.l as f64) + (f.r as f64) * (f.r as f64);
        }
        (sum / (frames.len() as f64 * 2.0) as f64).sqrt() as f32
    }

    fn peak(frames: &[StereoFrame]) -> f32 {
        let mut p = 0.0_f32;
        for f in frames {
            p = p.max(f.l.abs()).max(f.r.abs());
        }
        p
    }

    /// 立体声相关性（ Pearson 相关系数，越接近 1 越像单声道）。
    fn correlation(frames: &[StereoFrame]) -> f32 {
        let mut sl = 0.0_f64;
        let mut sr = 0.0_f64;
        let mut sll = 0.0_f64;
        let mut srr = 0.0_f64;
        let mut slr = 0.0_f64;
        // 跳过前 20% 让 DSP 状态稳定
        let skip = frames.len() / 5;
        for f in &frames[skip..] {
            let l = f.l as f64;
            let r = f.r as f64;
            sl += l;
            sr += r;
            sll += l * l;
            srr += r * r;
            slr += l * r;
        }
        let n = (frames.len() - skip) as f64;
        let cov = slr / n - (sl / n) * (sr / n);
        let vl = sll / n - (sl / n) * (sl / n);
        let vr = srr / n - (sr / n) * (sr / n);
        if vl <= 0.0 || vr <= 0.0 {
            return 1.0;
        }
        (cov / (vl * vr).sqrt()) as f32
    }

    /// 带通能量占比：1~4kHz 能量 / 总能量（HP1k + LP4k 级联提取）。
    fn band_ratio_1k_4k(frames: &[StereoFrame]) -> f32 {
        let mut hp = Biquad::default();
        hp.configure(BiquadKind::HighPass, SR, 1000.0, 0.707, 0.0);
        let mut lp = Biquad::default();
        lp.configure(BiquadKind::LowPass, SR, 4000.0, 0.707, 0.0);
        let mut band = 0.0_f64;
        let mut total = 0.0_f64;
        let skip = frames.len() / 5;
        for f in &frames[skip..] {
            for x in [f.l, f.r] {
                total += (x as f64) * (x as f64);
                let y = lp.process_sample(hp.process_sample(x));
                band += (y as f64) * (y as f64);
            }
        }
        if total <= 0.0 {
            0.0
        } else {
            (band / total) as f32
        }
    }

    fn sine_100hz() -> impl Fn(usize) -> StereoFrame {
        |i| {
            let x = 0.03 * (std::f32::consts::TAU * 100.0 * i as f32 / SR).sin();
            StereoFrame::new(x, x)
        }
    }

    /// 粉红噪声：Voss-McCartney 简化（一阶低通混合白噪声）。
    struct PinkNoise {
        b: [f32; 7],
        seed: u32,
    }
    impl PinkNoise {
        fn new() -> Self {
            Self {
                b: [0.0; 7],
                seed: 1_234_567,
            }
        }
        fn next(&mut self) -> f32 {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let white = (self.seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
            self.b[0] = 0.99886 * self.b[0] + white * 0.0555179;
            self.b[1] = 0.99332 * self.b[1] + white * 0.0750759;
            self.b[2] = 0.96900 * self.b[2] + white * 0.1538520;
            self.b[3] = 0.86650 * self.b[3] + white * 0.3104856;
            self.b[4] = 0.55000 * self.b[4] + white * 0.5329522;
            self.b[5] = -0.7616 * self.b[5] - white * 0.0168980;
            let out = self.b[0]
                + self.b[1]
                + self.b[2]
                + self.b[3]
                + self.b[4]
                + self.b[5]
                + self.b[6]
                + white * 0.5362;
            self.b[6] = white * 0.115926;
            out * 0.06
        }
    }

    /// 交替 L/R 瞬态：左声道脉冲与右声道脉冲交替。
    fn alternating_lr(i: usize) -> StereoFrame {
        let phase = i % 2400;
        let hit = if phase == 0 { 0.9 } else { 0.0 };
        let left = (i / 2400) % 2 == 0;
        StereoFrame::new(if left { hit } else { 0.0 }, if left { 0.0 } else { hit })
    }

    #[test]
    fn report_all_preset_metrics() {
        let frames = (SR * 1.0) as usize;
        println!("\n=== 音效预设离线验收指标 (agc=off 测算法) ===");
        for idx in 0..PRESETS.len() as u8 {
            // 100Hz 正弦（关闭 AGC 测纯低频提升）
            let sine = render(sine_100hz(), frames, idx, false);
            let sine_rms = rms(&sine);
            // 粉红噪声（关闭 AGC 测能量占比与相关性）
            let pink_frames = render(
                {
                    let mut pl = PinkNoise::new();
                    let mut pr = PinkNoise::new();
                    move |_| StereoFrame::new(pl.next(), pr.next())
                },
                frames,
                idx,
                false,
            );
            let ratio = band_ratio_1k_4k(&pink_frames);
            // 交替 L/R 瞬态测相关性
            let lr = render(alternating_lr, frames, idx, false);
            let corr = correlation(&lr);
            println!(
                "[{}] {} | 100Hz RMS={:.4} | 1-4k占比={:.4} | L/R相关={:.3}",
                idx, PRESETS[idx as usize].label, sine_rms, ratio, corr
            );
        }
    }

    #[test]
    fn bass_lifts_100hz_in_musical_range() {
        let frames = (SR * 1.0) as usize;
        let off = rms(&render(sine_100hz(), frames, FX_OFF, false));
        let bass = rms(&render(sine_100hz(), frames, FX_BASS, false));
        let gain_db = 20.0 * (bass / off).log10();
        println!(
            "\nBass 100Hz 提升: {:.2} dB (off={:.4}, bass={:.4})",
            gain_db, off, bass
        );
        // 主流重低音 +3~6dB 已明显可辨；+9dB 以上会浑浊、与小喇叭失真。
        // 旧版为凑 ≥8dB 叠到 +14dB + 谐波激励，用户实测"难听、电音"。
        // 断言锁定"明显但不浑"区间 3~8dB。
        assert!(
            (3.0..=8.0).contains(&gain_db),
            "超重低音 100Hz 提升应在 3~8dB 音乐区间，实测 {:.2}dB",
            gain_db
        );
    }

    #[test]
    fn surround_reduces_correlation_below_070() {
        // 用高度相关的双声道信号（L≈R 的同源粉红噪声）作基线：
        // 开启环绕后，Side 展宽 + 右声道延迟 + 早期反射应把相关性从 >0.85 拉低。
        // 目标 0.5~0.7：有明显包围感又不至于声像空洞。旧版拉到 0.36 听感发飘。
        let frames = (SR * 1.5) as usize;
        let off = correlation(&render(
            {
                let mut p = PinkNoise::new();
                move |_| {
                    let x = p.next();
                    StereoFrame::new(x, x)
                }
            },
            frames,
            FX_OFF,
            false,
        ));
        let sur = correlation(&render(
            {
                let mut p = PinkNoise::new();
                move |_| {
                    let x = p.next();
                    StereoFrame::new(x, x)
                }
            },
            frames,
            FX_SURROUND,
            false,
        ));
        println!("全景环绕相关性: off={:.3} → surround={:.3}", off, sur);
        assert!(off > 0.85, "基线应高度相关，实测 {:.3}", off);
        assert!(
            sur < 0.70,
            "全景环绕相关性应 <0.70（有包围感且不空洞），实测 {:.3}",
            sur
        );
    }

    #[test]
    fn vocal_lifts_1k_4k_ratio_by_at_least_15pct() {
        let frames = (SR * 1.5) as usize;
        let off = render(
            {
                let mut p = PinkNoise::new();
                move |_| {
                    let x = p.next();
                    StereoFrame::new(x, x * 0.99)
                }
            },
            frames,
            FX_OFF,
            false,
        );
        let vocal = render(
            {
                let mut p = PinkNoise::new();
                move |_| {
                    let x = p.next();
                    StereoFrame::new(x, x * 0.99)
                }
            },
            frames,
            FX_VOCAL,
            false,
        );
        let r_off = band_ratio_1k_4k(&off);
        let r_vocal = band_ratio_1k_4k(&vocal);
        let rel = (r_vocal / r_off - 1.0) * 100.0;
        println!(
            "清澈人声 1-4k 占比: {:.4} → {:.4} (相对 +{:.1}%)",
            r_off, r_vocal, rel
        );
        assert!(
            rel >= 15.0,
            "清澈人声 1-4kHz 占比应提升 ≥15%，实测 +{:.1}%",
            rel
        );
    }

    #[test]
    fn all_presets_respect_ceiling_with_agc() {
        let frames = (SR * 1.0) as usize;
        // 满幅粉红噪声 + 交替瞬态，开启 AGC（生产路径），所有生效预设峰值不越界。
        // 「关闭」预设按用户要求彻底旁路（原样直通），不施加限幅，故排除。
        let ceiling = db_to_linear(LIMITER_THRESHOLD_DB);
        for idx in (FX_OFF + 1)..PRESETS.len() as u8 {
            let out = render(
                {
                    let mut pink = PinkNoise::new();
                    move |i| {
                        let base = pink.next() * 3.0; // 故意过载
                        if i % 1000 == 0 {
                            StereoFrame::new(4.0, -4.0)
                        } else {
                            StereoFrame::new(base, -base * 0.9)
                        }
                    }
                },
                frames,
                idx,
                true,
            );
            let p = peak(&out);
            assert!(
                p <= ceiling + 1e-5,
                "预设[{}]{} 峰值越界: {:.5} > {:.5}",
                idx,
                PRESETS[idx as usize].label,
                p,
                ceiling
            );
        }
    }

    /// 音乐厅混响必须带高频阻尼：脉冲响应的后半段高频能量占比应明显低于
    /// 前半段。旧版单 comb 无阻尼会产生持续的等间距金属共振峰（"电音"），
    /// 高频占比不随衰减下降；新版互质 comb + 低通阻尼应让高频先衰减。
    #[test]
    fn hall_reverb_high_frequency_decays_faster_than_low() {
        let frames = (SR * 1.2) as usize;
        let out = render(
            |i| {
                if i == 100 {
                    StereoFrame::new(0.9, 0.9)
                } else {
                    StereoFrame::new(0.0, 0.0)
                }
            },
            frames,
            FX_HALL,
            false,
        );
        let mono: Vec<f32> = out.iter().map(|f| (f.l + f.r) * 0.5).collect();
        // 分组能量（0~0.4s、0.4~0.8s），用一阶差分近似高通提取高频分量。
        fn hf_ratio(seg: &[f32]) -> f32 {
            let mut hi = 0.0_f64;
            let mut total = 0.0_f64;
            for w in seg.windows(2) {
                let d = (w[1] - w[0]) as f64; // 差分 ≈ 高频
                hi += d * d;
                total += (w[1] as f64) * (w[1] as f64);
            }
            if total <= 1e-12 {
                0.0
            } else {
                (hi / total).sqrt() as f32
            }
        }
        let n = mono.len();
        let early = hf_ratio(&mono[n / 6..n / 3]);
        let late = hf_ratio(&mono[n / 2..n * 5 / 6]);
        println!("\n音乐厅混响高频占比: 早期={:.4} 后期={:.4}", early, late);
        assert!(
            late < early,
            "带阻尼混响的高频应比早期衰减更快（去金属音）：early={early} late={late}"
        );
    }

    /// AGC 不得 pumping：响→静→响的信号里，静音后重新进入的响音峰值
    /// 应与第一次响音接近（±2dB）。旧版 AGC 方向写反 + 20ms 猛拉，会在
    /// 停顿后把增益冲高造成"一会儿大一会儿小"。
    #[test]
    fn agc_does_not_pump_after_silence() {
        let sr = SR as usize;
        let frames = sr * 1; // 1 秒
        let onset = 0.05 * sr as f32;
        let out = render(
            move |i| {
                let t = i as f32;
                // 0.05~0.25s 响，0.25~0.65s 静，0.65~0.95s 响（用智能音效测，它开 AGC）
                let active = (t > onset && t < 0.25 * sr as f32)
                    || (t > 0.65 * sr as f32 && t < 0.95 * sr as f32);
                let x = if active { 0.08 } else { 0.0 };
                StereoFrame::new(x, x)
            },
            frames,
            FX_SMART,
            true,
        );
        // 每个响段去掉头 10ms 后的稳态峰值
        let seg_peak =
            |a: usize, b: usize| -> f32 { out[a..b].iter().fold(0.0_f32, |m, f| m.max(f.l.abs())) };
        let first = seg_peak((0.07 * sr as f32) as usize, (0.24 * sr as f32) as usize);
        let second = seg_peak((0.67 * sr as f32) as usize, (0.94 * sr as f32) as usize);
        let ratio_db = 20.0 * (second / first).log10();
        println!(
            "\nAGC 静音前后响音峰值: 首次={:.4} 再次={:.4} 差={:.2}dB",
            first, second, ratio_db
        );
        assert!(
            ratio_db.abs() <= 2.0,
            "静音后响音不应被 AGC 冲高/压低（±2dB），实测 {:.2}dB",
            ratio_db
        );
    }

    #[test]
    fn agc_aligns_loudness_across_presets() {
        // 同一段粉红噪声过各预设（均开启 AGC），稳态 RMS 应接近（±1.5dB）。
        // 输入电平需接近真实母带（约 -12dBFS），否则会顶在 AGC ±3dB 调节边界，
        // 失去对齐能力——这不是 AGC 缺陷，而是信号不在其工作区间。
        // 时长 4 秒：AGC 检测窗 1000ms + release 2000ms，需足够长才收敛到稳态。
        let frames = (SR * 4.0) as usize;
        let mut levels: Vec<(&str, f32)> = Vec::new();
        for idx in (FX_OFF + 1)..PRESETS.len() as u8 {
            let out = render(
                {
                    let mut pink = PinkNoise::new();
                    move |_| {
                        let x = pink.next() * 6.0;
                        StereoFrame::new(x, x * 0.97)
                    }
                },
                frames,
                idx,
                true, // AGC 开启
            );
            // 取后 50% 稳态 RMS
            let half = &out[out.len() / 2..];
            levels.push((PRESETS[idx as usize].label, rms(half)));
        }
        println!("\n=== AGC 响度对齐（开启 AGC 后各预设稳态 RMS）===");
        for (name, lv) in &levels {
            println!("  {}: {:.5} ({:.2} dBFS)", name, lv, 20.0 * lv.log10());
        }
        // 最大/最小响度差
        let max = levels.iter().map(|(_, v)| *v).fold(0.0_f32, f32::max);
        let min = levels
            .iter()
            .map(|(_, v)| *v)
            .filter(|v| *v > 0.0)
            .fold(f32::MAX, f32::min);
        let spread_db = 20.0 * (max / min).log10();
        println!("  响度跨度: {:.2} dB", spread_db);
        assert!(
            spread_db <= 3.0,
            "各预设 AGC 后响度跨度应 ≤3dB（±1.5dB），实测 {:.2}dB",
            spread_db
        );
    }

    #[test]
    fn hall_reverb_wet_gain_is_normalized() {
        let mut reverb = ReverbTail::new();
        reverb.configure(SR, 0.22, 1.0);
        let mut last = StereoFrame::new(0.0, 0.0);
        for _ in 0..(SR * 2.0) as usize {
            last = reverb.process(StereoFrame::new(0.1, 0.1));
        }
        // 归一化后湿声稳态应接近输入（不再被高反馈 comb 放大 6 倍）。
        assert!(
            (last.l - 0.1).abs() < 0.02 && (last.r - 0.1).abs() < 0.02,
            "音乐厅混响湿声稳态增益应约 1: {:.3} / {:.3}",
            last.l,
            last.r
        );
    }

    #[test]
    fn fx_control_snapshot_is_consistent() {
        use std::sync::Arc;
        let control = Arc::new(FxControl::new());
        let bands_a = [1.0; 10];
        let bands_b = [-2.0; 10];
        control.publish(DSP_FX, 3, true, true, &bands_a, 2.0);
        let writer_control = control.clone();
        let writer = std::thread::spawn(move || {
            for i in 0..20_000 {
                if i % 2 == 0 {
                    writer_control.publish(DSP_FX, 3, true, true, &bands_a, 2.0);
                } else {
                    writer_control.publish(DSP_EQ, 5, false, false, &bands_b, -3.0);
                }
            }
        });
        for _ in 0..20_000 {
            let snap = control.snapshot();
            if snap.preset == 3 {
                assert_eq!(snap.mode, DSP_FX);
                assert!(snap.eq_enabled && snap.agc_enabled);
                assert_eq!(snap.eq_preamp, 2.0);
                assert_eq!(snap.eq_gains[0], 1.0);
            } else {
                assert_eq!(snap.preset, 5, "不应出现撕裂预设: {snap:?}");
                assert_eq!(snap.mode, DSP_EQ);
                assert!(!snap.eq_enabled && !snap.agc_enabled);
                assert_eq!(snap.eq_preamp, -3.0);
                assert_eq!(snap.eq_gains[0], -2.0);
            }
        }
        writer.join().expect("writer thread");
        let snap = control.snapshot();
        assert!(
            snap.version & 1 == 0,
            "写完 version 应为偶数: {}",
            snap.version
        );
    }

    #[test]
    fn eq_reset_state_preserves_configured_gain() {
        let mut eq = EqProcessor::new(SR);
        let mut gains = [0.0_f32; 10];
        gains[5] = 12.0;
        eq.configure(&gains, 0.0, 7, false);
        for i in 0..4_000 {
            let x = 0.05 * (std::f32::consts::TAU * 1_000.0 * i as f32 / SR).sin();
            eq.process(StereoFrame::new(x, x));
        }
        eq.reset_state();
        assert_eq!(eq.version, 7, "reset_state 不应改动 version");
        let mut peak = 0.0_f32;
        for i in 0..4_000 {
            let x = 0.05 * (std::f32::consts::TAU * 1_000.0 * i as f32 / SR).sin();
            let out = eq.process(StereoFrame::new(x, x));
            peak = peak.max(out.l.abs());
        }
        // +12dB 约 4 倍；被清零成平直时峰值只会约 0.05。
        assert!(peak > 0.14, "reset_state 后 EQ 增益应保留: peak={peak}");
    }
}
