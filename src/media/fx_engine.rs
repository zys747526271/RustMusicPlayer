//! FX 预设引擎：配置表驱动的统一处理链。
//!
//! 处理链顺序（所有预设统一）：
//!   输入 → 高通/DC 校正 → 预设主体（EQ/谐波列/M-S/全通去相关/早期反射/FDN 混响）
//!   → 动态处理（瞬态设计器/动态频段/压缩）→ K 加权 AGC → 真峰值 Limiter(-0.3dBFS)
//!
//! 设计约束（用户明确要求）：
//! - 参数抽成配置表 `FxParams`，每个预设一个编译期常量，不散落硬编码。
//! - 回调内零堆分配、零锁、零 unwrap、零大栈临时对象：延迟线缓冲在构造期
//!   一次性放堆上，切预设只原地 reset + configure。
//! - 系数一律按实际 sample_rate 计算，容量覆盖 384kHz。
//! - 所有预设末尾强制串联真峰值 Limiter，峰值 ≤ -0.3dBFS。

// 公共 API / 测试常量在部分构建配置下未直接引用，保留以免误删。
#![allow(dead_code)]

use crate::media::apo::{ApoFilter, FilterKind, MAX_APO_FILTERS};
use crate::media::dsp::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering, fence};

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

/// 一阶平滑系数（与 dsp 内部同式，供动态频段/瞬态增益平滑用）。
#[inline]
fn alpha(ms: f32, sample_rate: f32) -> f32 {
    let tau = (ms.max(0.01) / 1000.0) * sample_rate.max(8_000.0);
    1.0 - (-1.0 / tau).exp()
}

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
    // 低频谐波列激励（超重低音）
    pub harm_hp_hz: f32,
    pub harm_lp_hz: f32,
    pub harm_drive: f32,
    pub harm_mix: f32,
    // 空间：全通相位去相关（幅度恒 1，只打散相位，无梳状染色）
    pub decorr: bool,
    // 早期反射（交叉混入对侧）
    pub early_ms: [f32; MAX_EARLY_TAPS],
    pub early_gain: [f32; MAX_EARLY_TAPS],
    // 混响尾（FDN）
    pub predelay_ms: f32,
    pub reverb_mix: f32,
    pub reverb_rt60: f32,
    // 瞬态设计器（快/慢双包络差值调制增益，>1 启用）
    pub transient_boost: f32,
    pub transient_attack: f32,
    pub transient_release: f32,
    // 动态频段（并联分频 + 包络驱动增益）：
    // dyn_lp=true 为动态低频控制（智能音效），false 为侧链 de-esser（人声）。
    pub dyn_lp: bool,
    pub dyn_hz: f32, // 分频频率，0 = 关闭
    pub dyn_thresh_db: f32,
    pub dyn_max_cut_db: f32,
    pub dyn_attack: f32,
    pub dyn_release: f32,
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
    decorr: false,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: false,
    dyn_hz: 0.0,
    dyn_thresh_db: 0.0,
    dyn_max_cut_db: 0.0,
    dyn_attack: 0.0,
    dyn_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: false,
    agc: false,
};

/// 智能音效：115Hz +4dB 低架（60~100Hz 实际 +2.5~3.7dB，体感明显）、
/// 9kHz +2.5dB 高架、2.8kHz +1.5dB 人声/乐器存在感、Side×1.2（Side 150Hz 高通），
/// 外加动态低频控制：低频过载时最多压 3dB（-12dBFS 起控，正常曲目不触发）。
/// 不加全带压缩，避免把音乐压平。
const P_SMART: FxParams = FxParams {
    key: "smart",
    label: "智能音效",
    hp_hz: 0.0,
    hp_q: 0.707,
    ls_hz: 115.0,
    ls_db: 4.0,
    hs_hz: 9000.0,
    hs_db: 2.5,
    p1: (2800.0, 0.9, 1.5),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.2,
    mid_gain_db: 0.0,
    side_hp_hz: 150.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    decorr: false,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: true,
    dyn_hz: 120.0,
    dyn_thresh_db: -12.0,
    dyn_max_cut_db: 3.0,
    dyn_attack: 15.0,
    dyn_release: 150.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: true,
    agc: true,
};

/// 超重低音：HP32 去次声、75Hz +3dB 低架 + 55Hz +3.5dB 峰值（Q0.8）+
/// 95Hz +1.8dB，约 +4dB 的干净下潜；谐波列只做小比例点缀（mix 0.08，
/// 输出已收小到线性级），给小喇叭一点低音感知，不再嗡成失真。
/// 取消全带压缩，保留鼓点冲击。
const P_BASS: FxParams = FxParams {
    key: "bass",
    label: "超重低音",
    hp_hz: 32.0,
    hp_q: 0.707,
    ls_hz: 75.0,
    ls_db: 3.0,
    hs_hz: 0.0,
    hs_db: 0.0,
    p1: (55.0, 0.8, 3.5),
    p2: (95.0, 0.9, 1.8),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.0,
    mid_gain_db: 0.0,
    side_hp_hz: 0.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 60.0,
    harm_lp_hz: 140.0,
    harm_drive: 1.2,
    harm_mix: 0.08,
    decorr: false,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: false,
    dyn_hz: 0.0,
    dyn_thresh_db: 0.0,
    dyn_max_cut_db: 0.0,
    dyn_attack: 0.0,
    dyn_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: true,
    agc: true,
};

/// 全景环绕：Side×1.35（Side 160Hz 高通）、全通相位去相关（幅频恒 1）、
/// 6 tap 左右交替早期反射 + 短混响尾（RT60 0.65s），让耳机有包围感、
/// 外放也有真实的厅堂反射与空气感；旧版只有相位变化，听感不立体。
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
    side_gain: 1.35,
    mid_gain_db: 0.0,
    side_hp_hz: 160.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    decorr: true,
    early_ms: [9.0, 17.0, 29.0, 43.0, 61.0, 79.0],
    early_gain: [0.26, 0.21, 0.17, 0.13, 0.09, 0.06],
    predelay_ms: 8.0,
    reverb_mix: 0.16,
    reverb_rt60: 0.65,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: false,
    dyn_hz: 0.0,
    dyn_thresh_db: 0.0,
    dyn_max_cut_db: 0.0,
    dyn_attack: 0.0,
    dyn_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: false,
    agc: true,
};

/// 现场律动：40Hz 高通去淤积 + 70Hz +3dB 峰值（Q0.9）、2.5kHz +2dB；
/// 4 tap 早期反射 + RT60 0.45s 短混响 + 预延迟营造临场感；
/// 瞬态设计器（RMS 快/慢双包络，不产生波形纹波）只放大鼓点/拨弦的起音；
/// 取消全带压缩，保留现场动态。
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
    side_hp_hz: 120.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    decorr: false,
    early_ms: [12.0, 23.0, 37.0, 53.0, 0.0, 0.0],
    early_gain: [0.26, 0.21, 0.16, 0.11, 0.0, 0.0],
    predelay_ms: 10.0,
    reverb_mix: 0.18,
    reverb_rt60: 0.45,
    transient_boost: 1.35,
    transient_attack: 1.5,
    transient_release: 120.0,
    dyn_lp: false,
    dyn_hz: 0.0,
    dyn_thresh_db: 0.0,
    dyn_max_cut_db: 0.0,
    dyn_attack: 0.0,
    dyn_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: true,
    agc: true,
};

/// 清澈人声：HP45（不再砍掉低频厚度）、3kHz +1.6dB Q0.9 提清晰度、
/// 250Hz -1dB 轻压浑浊、8kHz +1.2dB 保空气感、Mid+0.5dB、Side 3kHz -1dB；
/// 侧链 de-esser 只在 5kHz 以上能量超过 -18dBFS 时轻压齿音（最多 4dB），
/// 不再固定砍高频或全程压暗，避免"收音机/电话音"。
const P_VOCAL: FxParams = FxParams {
    key: "vocal",
    label: "清澈人声",
    hp_hz: 45.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 8000.0,
    hs_db: 1.2,
    p1: (3000.0, 0.9, 1.6),
    p2: (250.0, 0.7, -1.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.05,
    mid_gain_db: 0.5,
    side_hp_hz: 0.0,
    side_peak: (3000.0, 1.0, -1.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    decorr: false,
    early_ms: NO_TAPS,
    early_gain: NO_TAPS,
    predelay_ms: 0.0,
    reverb_mix: 0.0,
    reverb_rt60: 0.0,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: false,
    dyn_hz: 5000.0,
    dyn_thresh_db: -18.0,
    dyn_max_cut_db: 4.0,
    dyn_attack: 1.0,
    dyn_release: 80.0,
    comp_db: -12.0,
    comp_ratio: 1.6,
    comp_attack: 15.0,
    comp_release: 150.0,
    comp_rms: true,
    agc: true,
};

/// 外放环绕：HP70（不再一刀切砍掉低频）、1.5kHz +2dB、9kHz +1.5dB 空气感、
/// 全通相位去相关 + 4 tap 早期反射 + 短混响（RT60 0.5s）、Side×1.35，
/// 让小音箱也有明显展宽和空间包围感，同时避免轰头。
const P_OUTDOOR: FxParams = FxParams {
    key: "outdoor",
    label: "外放环绕",
    hp_hz: 70.0,
    hp_q: 0.707,
    ls_hz: 0.0,
    ls_db: 0.0,
    hs_hz: 9000.0,
    hs_db: 1.5,
    p1: (1500.0, 1.0, 2.0),
    p2: (0.0, 1.0, 0.0),
    p3: (0.0, 1.0, 0.0),
    side_gain: 1.35,
    mid_gain_db: 0.0,
    side_hp_hz: 150.0,
    side_peak: (0.0, 1.0, 0.0),
    harm_hp_hz: 0.0,
    harm_lp_hz: 0.0,
    harm_drive: 0.0,
    harm_mix: 0.0,
    decorr: true,
    early_ms: [11.0, 19.0, 31.0, 47.0, 0.0, 0.0],
    early_gain: [0.24, 0.19, 0.14, 0.09, 0.0, 0.0],
    predelay_ms: 6.0,
    reverb_mix: 0.08,
    reverb_rt60: 0.5,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: false,
    dyn_hz: 0.0,
    dyn_thresh_db: 0.0,
    dyn_max_cut_db: 0.0,
    dyn_attack: 0.0,
    dyn_release: 0.0,
    comp_db: 0.0,
    comp_ratio: 0.0,
    comp_attack: 0.0,
    comp_release: 0.0,
    comp_rms: true,
    agc: true,
};

/// 虚拟音乐厅：HP30、预延迟 20ms、6 tap 早期反射 + FDN 混响尾
/// （混响输入 150Hz 高通、吸收阻尼、RT60 1.2s、干湿 68/32）。
/// FDN 只处理中高频并改为固定宽带增益，尾音清晰可闻、不轰不闷。
const P_HALL: FxParams = FxParams {
    key: "hall",
    label: "虚拟音乐厅",
    hp_hz: 30.0,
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
    decorr: false,
    early_ms: [17.0, 31.0, 47.0, 67.0, 89.0, 113.0],
    early_gain: [0.25, 0.20, 0.16, 0.12, 0.09, 0.06],
    predelay_ms: 20.0,
    reverb_mix: 0.32,
    reverb_rt60: 1.2,
    transient_boost: 0.0,
    transient_attack: 0.0,
    transient_release: 0.0,
    dyn_lp: false,
    dyn_hz: 0.0,
    dyn_thresh_db: 0.0,
    dyn_max_cut_db: 0.0,
    dyn_attack: 0.0,
    dyn_release: 0.0,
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
// FDN 混响尾（8×8 Hadamard 反馈延迟网络 + 吸收滤波 + 真全通扩散）
// ---------------------------------------------------------------------------

// 8 条互质延迟线基准（samples @44.1k，约 24~42ms）。@384k 最长
// 1847×8.707≈16082 < LongDelay 16384，容量覆盖 DXD。
const FDN_BASE: [f32; 8] = [1051.0, 1153.0, 1277.0, 1381.0, 1489.0, 1601.0, 1723.0, 1847.0];
// 每声道两级真全通扩散基准（@384k 最长 853×8.707≈7427 < ShortDelay 8192）。
// 左右使用不同延迟，进一步打散双耳尾音相关性。
const AP_BASE_L: [f32; 2] = [556.0, 787.0];
const AP_BASE_R: [f32; 2] = [613.0, 853.0];
const REVERB_REF_SR: f32 = 44_100.0;

/// Sylvester-Hadamard 矩阵元素（±1/√8，正交归一化）。
/// 正交性保证 FDN 反馈稳定且能量守恒；不能用 1/√2，否则矩阵范数为 2，
/// 高反馈时 DC / 低频会指数发散。
#[inline]
fn hadamard(i: usize, j: usize) -> f32 {
    const SCALE: f32 = 0.353_553_38; // 1/√8
    if (i & j).count_ones() % 2 == 0 {
        SCALE
    } else {
        -SCALE
    }
}

/// 8×8 FDN：正交反馈矩阵把能量在 8 条延迟线间无损打散，尾音密度远高于
/// Schroeder comb 并联；每条线独立 RT60 反馈 + 一阶吸收低通（高频先衰减）。
#[derive(Clone, Debug)]
struct ReverbTail {
    lines: [LongDelay; 8],
    delay: [f32; 8],
    feedback: [f32; 8],
    /// 吸收滤波状态（反馈路径一阶低通）。
    absorb: [f32; 8],
    damp: f32,
    /// 每声道两级真全通扩散。
    ap: [ShortDelay; 4],
    ap_delay: [[f32; 2]; 2],
    ap_feedback: f32,
    /// 混响输入高通（每声道）：FDN 只处理 ~150Hz 以上，低频保持干净紧致，
    /// 也避免 FDN 在近直流处的高增益把低音/底噪放大。
    input_hp: [Biquad; 2],
    /// 固定宽带增益：FDN 已去掉次低频，不再按 DC 归一化（那样会把整个
    /// 中高频尾音压到几乎听不见，音乐厅像没开混响）。
    out_gain: [f32; 2],
    enabled: bool,
}

impl ReverbTail {
    fn new() -> Self {
        Self {
            lines: std::array::from_fn(|_| LongDelay::new()),
            delay: [0.0; 8],
            feedback: [0.0; 8],
            absorb: [0.0; 8],
            damp: 0.22,
            ap: std::array::from_fn(|_| ShortDelay::new()),
            ap_delay: [[0.0; 2]; 2],
            ap_feedback: 0.5,
            input_hp: [Biquad::default(); 2],
            out_gain: [1.35, 1.35],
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
        for i in 0..8 {
            self.delay[i] = (FDN_BASE[i] * scale).min(16_383.0);
            // feedback 由 RT60 反推：衰减到 -60dB 所需的反馈系数（每线独立）。
            self.feedback[i] = 10.0_f32.powf(-3.0 * self.delay[i] / rt_samples);
        }
        // 吸收低通：越大高频衰减越快（去金属音）；0.22 保留厅堂空气感。
        self.damp = 0.22;
        for (k, base) in AP_BASE_L.iter().enumerate() {
            self.ap_delay[0][k] = (base * scale).min(8_191.0);
        }
        for (k, base) in AP_BASE_R.iter().enumerate() {
            self.ap_delay[1][k] = (base * scale).min(8_191.0);
        }
        self.ap_feedback = 0.5;
        for bq in &mut self.input_hp {
            bq.configure(BiquadKind::HighPass, sample_rate, 150.0, 0.707, 0.0);
        }
    }

    /// 真全通（Schroeder）：H(z) = (z^-D − g)/(1 − g·z^-D)，|H| ≡ 1。
    /// 旧 Freeverb 式 `-input + buf` 不是真全通（g=0.5 时幅频有 +4dB 波纹）。
    #[inline]
    fn allpass(line: &mut ShortDelay, input: f32, delay: f32, g: f32) -> f32 {
        let buf = line.read(delay);
        let w = input + buf * g;
        line.write(w);
        buf * (1.0 - g * g) - g * input
    }

    #[inline]
    fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        if !self.enabled {
            return frame;
        }
        let in_l = self.input_hp[0].process_sample(frame.l);
        let in_r = self.input_hp[1].process_sample(frame.r);
        // 读出全部延迟线。
        let mut v = [0.0_f32; 8];
        for i in 0..8 {
            v[i] = self.lines[i].read(self.delay[i]);
        }
        // 吸收滤波 + RT60 反馈。
        let mut f = [0.0_f32; 8];
        for i in 0..8 {
            self.absorb[i] = v[i] * (1.0 - self.damp) + self.absorb[i] * self.damp;
            f[i] = self.absorb[i] * self.feedback[i];
        }
        // 正交矩阵混合后写回；前 4 条线注入左、后 4 条线注入右（真立体声交叉反馈）。
        for i in 0..8 {
            let mut m = if i < 4 { in_l } else { in_r };
            for j in 0..8 {
                m += hadamard(i, j) * f[j];
            }
            self.lines[i].write(m);
        }
        // 左声道取前 4 条线、右声道取后 4 条线（两组延迟/反馈不同，
        // 尾音天然去相关，是真实厅堂双耳脉冲响应互不相同的物理近似）。
        let mut wl = (v[0] + v[1] + v[2] + v[3]) * 0.25;
        let mut wr = (v[4] + v[5] + v[6] + v[7]) * 0.25;
        for k in 0..2 {
            wl = Self::allpass(&mut self.ap[k], wl, self.ap_delay[0][k], self.ap_feedback);
            wr = Self::allpass(
                &mut self.ap[k + 2],
                wr,
                self.ap_delay[1][k],
                self.ap_feedback,
            );
        }
        wl *= self.out_gain[0];
        wr *= self.out_gain[1];
        StereoFrame::new(wl, wr)
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        self.absorb = [0.0; 8];
        for line in &mut self.ap {
            line.reset();
        }
        for bq in &mut self.input_hp {
            bq.reset();
        }
    }
}

// ---------------------------------------------------------------------------
// DynBand：并联分频动态频段（动态低频控制 / 侧链 de-esser）
// ---------------------------------------------------------------------------

/// 并联动态频段：split 滤波提取目标频段，包络超阈值时按比例压低该频段，
/// 再以 `x + (g−1)·split(x)` 并联混回。g=1 时数学上严格直通；
/// 低频模式（LP 分频）做内容自适应低音控制，高频模式（HP 分频）做 de-esser。
#[derive(Clone, Debug)]
struct DynBand {
    split: [Biquad; 2],
    env: EnvelopeFollower,
    threshold: f32,
    max_cut_db: f32,
    attack_coef: f32,
    release_coef: f32,
    gain: f32,
    enabled: bool,
}

impl DynBand {
    fn new(sample_rate: f32) -> Self {
        Self {
            split: [Biquad::default(); 2],
            env: EnvelopeFollower::new(Detect::Rms, 10.0, 100.0, sample_rate),
            threshold: 1.0,
            max_cut_db: 0.0,
            attack_coef: alpha(2.0, sample_rate),
            release_coef: alpha(100.0, sample_rate),
            gain: 1.0,
            enabled: false,
        }
    }

    fn configure(&mut self, p: &FxParams, sr: f32) {
        self.enabled = p.dyn_hz > 0.0 && p.dyn_max_cut_db > 0.0;
        if !self.enabled {
            return;
        }
        let kind = if p.dyn_lp {
            BiquadKind::LowPass
        } else {
            BiquadKind::HighPass
        };
        for ch in &mut self.split {
            ch.configure(kind, sr, p.dyn_hz, 0.707, 0.0);
        }
        self.env = EnvelopeFollower::new(
            Detect::Rms,
            p.dyn_attack.max(0.5),
            p.dyn_release.max(5.0),
            sr,
        );
        self.threshold = db_to_linear(p.dyn_thresh_db);
        self.max_cut_db = p.dyn_max_cut_db;
        self.attack_coef = alpha(2.0, sr);
        self.release_coef = alpha(p.dyn_release.max(5.0), sr);
        self.gain = 1.0;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        let sl = self.split[0].process_sample(l);
        let sr = self.split[1].process_sample(r);
        // 立体声联动检测，避免单侧瞬态导致声像偏移。
        let input = ((sl * sl + sr * sr) * 0.5).sqrt();
        let e = self.env.process(input);
        let cut_db = if e > self.threshold {
            (20.0 * (e / self.threshold).log10() * 0.5).min(self.max_cut_db)
        } else {
            0.0
        };
        let target = db_to_linear(-cut_db);
        let coef = if target < self.gain {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain += (target - self.gain) * coef;
        (l + (self.gain - 1.0) * sl, r + (self.gain - 1.0) * sr)
    }

    fn reset(&mut self) {
        for ch in &mut self.split {
            ch.reset();
        }
        self.env.reset();
        self.gain = 1.0;
    }
}

// ---------------------------------------------------------------------------
// FxProcessor：统一处理链
// ---------------------------------------------------------------------------

/// 预设处理器：持有全部定长 DSP 状态，按配置表逐帧处理立体声。
/// 切换预设/采样率时调用 `configure`，内部全部原地 reset，无残留、无大栈临时。
#[derive(Clone, Debug)]
pub struct FxProcessor {
    sample_rate: f32,
    // 每声道频谱塑形
    hp: [Biquad; 2],
    ls: [Biquad; 2],
    hs: [Biquad; 2],
    p1: [Biquad; 2],
    p2: [Biquad; 2],
    p3: [Biquad; 2],
    // 谐波带通 + DC blocker（偶次谐波的功率直流必须滤掉）
    harm_hp: [Biquad; 2],
    harm_lp: [Biquad; 2],
    harm_x: [f32; 2],
    harm_y: [f32; 2],
    harm_dc_r: f32,
    // M/S 域
    side_hp: Biquad,
    side_peak: Biquad,
    // 空间：全通相位去相关（每声道三级，中心频率左右错开）
    decorr_l: [Biquad; 3],
    decorr_r: [Biquad; 3],
    /// 早期反射最长 137ms：@384k 需要 52608 samples，容量 65536 覆盖 DXD。
    early_l: EarlyReflections<65536, MAX_EARLY_TAPS>,
    early_r: EarlyReflections<65536, MAX_EARLY_TAPS>,
    predelay_l: LongDelay,
    predelay_r: LongDelay,
    reverb: ReverbTail,
    // 动态：瞬态设计器（快/慢双包络，立体声联动）
    transient_fast: EnvelopeFollower,
    transient_slow: EnvelopeFollower,
    transient_gain: f32,
    transient_coef: f32,
    dyn_band: DynBand,
    comp: Compressor,
    agc: Agc,
    limiter: Limiter,
    // 当前配置
    params: FxParams,
    bypass: bool,
    /// 设置页「自动增益补偿」开关。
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
            harm_x: [0.0; 2],
            harm_y: [0.0; 2],
            harm_dc_r: 0.995,
            side_hp: Biquad::default(),
            side_peak: Biquad::default(),
            decorr_l: [Biquad::default(); 3],
            decorr_r: [Biquad::default(); 3],
            early_l: EarlyReflections::new(sample_rate, &NO_TAPS, &NO_TAPS),
            early_r: EarlyReflections::new(sample_rate, &NO_TAPS, &NO_TAPS),
            predelay_l: LongDelay::new(),
            predelay_r: LongDelay::new(),
            reverb: ReverbTail::new(),
            transient_fast: EnvelopeFollower::new(Detect::Rms, 1.5, 15.0, sample_rate),
            transient_slow: EnvelopeFollower::new(Detect::Rms, 25.0, 120.0, sample_rate),
            transient_gain: 1.0,
            transient_coef: alpha(2.0, sample_rate),
            dyn_band: DynBand::new(sample_rate),
            comp: Compressor::new(sample_rate, 0.0, 1.0, 10.0, 120.0, Detect::Rms),
            agc: Agc::new(sample_rate),
            limiter: Limiter::new(sample_rate, 2.0, 100.0),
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

    /// 切换到指定预设。全部状态原地 reset 再按新参数 configure，杜绝残留；
    /// 不构造任何大栈临时对象（混响/延迟线只 reset + 重配系数）。
    pub fn configure(&mut self, index: u8, sample_rate: f32, agc_enabled: bool) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.params = *params_for(index);
        self.agc_enabled = agc_enabled;
        self.bypass = self.params.key == "off";
        let p = self.params;
        let sr = self.sample_rate;

        for ch in 0..2 {
            Self::cfg_bq(&mut self.hp[ch], p.hp_hz > 0.0, BiquadKind::HighPass, sr, p.hp_hz, p.hp_q, 0.0);
            Self::cfg_bq(&mut self.ls[ch], p.ls_db.abs() > 0.01, BiquadKind::LowShelf, sr, p.ls_hz, 0.0, p.ls_db);
            Self::cfg_bq(&mut self.hs[ch], p.hs_db.abs() > 0.01, BiquadKind::HighShelf, sr, p.hs_hz, 0.0, p.hs_db);
            Self::cfg_bq(&mut self.p1[ch], p.p1.2.abs() > 0.01, BiquadKind::Peak, sr, p.p1.0, p.p1.1, p.p1.2);
            Self::cfg_bq(&mut self.p2[ch], p.p2.2.abs() > 0.01, BiquadKind::Peak, sr, p.p2.0, p.p2.1, p.p2.2);
            Self::cfg_bq(&mut self.p3[ch], p.p3.2.abs() > 0.01, BiquadKind::Peak, sr, p.p3.0, p.p3.1, p.p3.2);
            Self::cfg_bq(&mut self.harm_hp[ch], p.harm_mix > 0.0, BiquadKind::HighPass, sr, p.harm_hp_hz, 0.707, 0.0);
            Self::cfg_bq(&mut self.harm_lp[ch], p.harm_mix > 0.0, BiquadKind::LowPass, sr, p.harm_lp_hz, 0.707, 0.0);
        }
        Self::cfg_bq(&mut self.side_hp, p.side_hp_hz > 0.0, BiquadKind::HighPass, sr, p.side_hp_hz, 0.707, 0.0);
        Self::cfg_bq(&mut self.side_peak, p.side_peak.2.abs() > 0.01, BiquadKind::Peak, sr, p.side_peak.0, p.side_peak.1, p.side_peak.2);

        // 全通去相关：三级中心频率错开且左右分布在不同频段（150/450/1200Hz vs
    // 230/700/1900Hz），相位差在宽频带内充分展开，相关性明显下降而幅频响应恒 1。
        let decorr_l_hz = [150.0, 450.0, 1200.0];
        let decorr_r_hz = [230.0, 700.0, 1900.0];
        for k in 0..3 {
            Self::cfg_bq(&mut self.decorr_l[k], p.decorr, BiquadKind::AllPass, sr, decorr_l_hz[k], 0.6, 0.0);
            Self::cfg_bq(&mut self.decorr_r[k], p.decorr, BiquadKind::AllPass, sr, decorr_r_hz[k], 0.6, 0.0);
        }

        // 早期反射：左右耳取交替抽头（偶数 tap → 左、奇数 tap → 右），
        // 双耳脉冲响应不再相同，是真实厅堂的立体声早期反射近似。
        let mut early_gain_l = [0.0_f32; MAX_EARLY_TAPS];
        let mut early_gain_r = [0.0_f32; MAX_EARLY_TAPS];
        for i in 0..MAX_EARLY_TAPS {
            if i % 2 == 0 {
                early_gain_l[i] = p.early_gain[i];
            } else {
                early_gain_r[i] = p.early_gain[i];
            }
        }
        self.early_l.reconfigure(sr, &p.early_ms, &early_gain_l);
        self.early_r.reconfigure(sr, &p.early_ms, &early_gain_r);
        self.predelay_l.reset();
        self.predelay_r.reset();
        self.reverb.reset();
        self.reverb.configure(sr, p.reverb_mix, p.reverb_rt60);

        // 谐波 DC blocker：一阶高通 ~15Hz，去掉偶次项的固定/功率直流。
        self.harm_dc_r = (-std::f32::consts::TAU * 15.0 / sr).exp();
        self.harm_x = [0.0; 2];
        self.harm_y = [0.0; 2];

        let detect = if p.comp_rms { Detect::Rms } else { Detect::Peak };
        if p.comp_ratio > 0.0 {
            self.comp = Compressor::new(sr, p.comp_db, p.comp_ratio, p.comp_attack, p.comp_release, detect);
        } else {
            self.comp = Compressor::new(sr, 0.0, 1.0, 10.0, 120.0, detect);
        }
        // 瞬态设计器：快包络抓瞬态、慢包络给 sustain 基线，差值调制增益。
        // 瞬态设计器：RMS 快/慢双包络。RMS 对波形平方做平滑，持续正弦/高频
        // 也不会在包络里留下 2f 纹波（旧的 Peak 快包络在 1kHz 正弦上产生
        // 2kHz 增益调制，THD 恶化到 -8dB，听感就是一层杂音）。
        self.transient_fast = EnvelopeFollower::new(
            Detect::Rms,
            p.transient_attack.max(0.5),
            15.0,
            sr,
        );
        self.transient_slow = EnvelopeFollower::new(
            Detect::Rms,
            25.0,
            p.transient_release.max(50.0),
            sr,
        );
        self.transient_gain = 1.0;
        self.transient_coef = alpha(3.0, sr);
        self.dyn_band.configure(&p, sr);
        self.agc = Agc::new(sr);
        self.limiter = Limiter::new(sr, 2.0, 100.0);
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

        // 2. 低频谐波列激励：带通 → 2~5 次切比雪夫谐波列 → DC blocker → 混回
        if p.harm_mix > 0.0 {
            let bp_l = self.harm_lp[0].process_sample(self.harm_hp[0].process_sample(l));
            let bp_r = self.harm_lp[1].process_sample(self.harm_hp[1].process_sample(r));
            let h_l = harmonic_series(bp_l, p.harm_drive);
            let h_r = harmonic_series(bp_r, p.harm_drive);
            let d_l = h_l - self.harm_x[0] + self.harm_dc_r * self.harm_y[0];
            let d_r = h_r - self.harm_x[1] + self.harm_dc_r * self.harm_y[1];
            self.harm_x[0] = h_l;
            self.harm_y[0] = d_l;
            self.harm_x[1] = h_r;
            self.harm_y[1] = d_r;
            l += d_l * p.harm_mix;
            r += d_r * p.harm_mix;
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

        // 4. 空间：全通相位去相关（幅度恒 1）+ 左右交替抽头的早期反射交叉混入对侧。
        if p.decorr {
            for bq in &mut self.decorr_l {
                l = bq.process_sample(l);
            }
            for bq in &mut self.decorr_r {
                r = bq.process_sample(r);
            }
        }
        if self.early_l.is_active() {
            let wet_l = self.early_l.process(l);
            let wet_r = self.early_r.process(r);
            l += wet_r;
            r += wet_l;
        }

        // 5. 混响尾（FDN）：预延迟 + 干湿混合
        if self.reverb.enabled {
            let pd = p.predelay_ms / 1000.0 * self.sample_rate;
            let dl = self.predelay_l.write_read(l, pd);
            let dr = self.predelay_r.write_read(r, pd);
            let wet = self.reverb.process(StereoFrame::new(dl, dr));
            let dry = 1.0 - p.reverb_mix;
            l = l * dry + wet.l * p.reverb_mix;
            r = r * dry + wet.r * p.reverb_mix;
        }

        // 6. 动态：瞬态设计器 + 动态频段 + 压缩
        if p.transient_boost > 1.0 {
            // 快/慢双包络差值 → 增益调制（乘性，持续信号 fast≈slow → 增益 1，
            // 零波形失真；只有真正的瞬态上升沿才被放大）。
            let x = l.abs().max(r.abs());
            let fast = self.transient_fast.process(x);
            let slow = self.transient_slow.process(x);
            let amount = ((fast - slow).max(0.0) / (slow + 1e-6)).min(1.0);
            let target = 1.0 + (p.transient_boost - 1.0) * amount;
            self.transient_gain += (target - self.transient_gain) * self.transient_coef;
            l *= self.transient_gain;
            r *= self.transient_gain;
        }
        let (dl, dr) = self.dyn_band.process(l, r);
        l = dl;
        r = dr;
        if p.comp_ratio > 0.0 {
            let (cl, cr) = self.comp.process_stereo(l, r);
            l = cl;
            r = cr;
        }

        // 7. K 加权 AGC（长时相对响度：以处理前干声为参考）
        if p.agc && self.agc_enabled {
            let g = self.agc.process(frame, StereoFrame::new(l, r));
            l *= g;
            r *= g;
        }

        // 8. 真峰值 Limiter（强制，-0.3dBFS 天花板，2ms lookahead，4× ISP 检测）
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
    /// APO 原生参数滤波链（EQ 模式下优先于十段渲染）。
    pub apo_active: bool,
    pub apo_count: u8,
    pub apo: [ApoFilter; MAX_APO_FILTERS],
}

#[inline]
fn kind_to_u8(kind: FilterKind) -> u8 {
    match kind {
        FilterKind::Pk => 0,
        FilterKind::Ls => 1,
        FilterKind::Hs => 2,
    }
}

#[inline]
fn u8_to_kind(v: u8) -> FilterKind {
    match v {
        1 => FilterKind::Ls,
        2 => FilterKind::Hs,
        _ => FilterKind::Pk,
    }
}

/// 无锁参数控制块：UI 侧 `publish` 用 seqlock 写（写开始 version 变奇数，
/// 写完再变偶数），音频回调读前后两次 version 一致才采用，杜绝撕裂读。
/// version 每次发布 +2，仍保持单调递增。
pub struct FxControl {
    mode: AtomicU8,
    preset: AtomicU8,
    eq_enabled: AtomicU8,
    agc_enabled: AtomicU8,
    eq_gains: [AtomicU32; 10],
    eq_preamp: AtomicU32,
    apo_active: AtomicU8,
    apo_count: AtomicU8,
    apo_kind: [AtomicU8; MAX_APO_FILTERS],
    apo_fc: [AtomicU32; MAX_APO_FILTERS],
    apo_gain: [AtomicU32; MAX_APO_FILTERS],
    apo_q: [AtomicU32; MAX_APO_FILTERS],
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
            apo_active: AtomicU8::new(0),
            apo_count: AtomicU8::new(0),
            apo_kind: std::array::from_fn(|_| AtomicU8::new(0)),
            apo_fc: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            apo_gain: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            apo_q: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
            version: AtomicU64::new(0),
        }
    }

    /// UI 侧发布完整参数（无 APO 链的简化入口，保持旧签名）。
    pub fn publish(
        &self,
        mode: u8,
        preset: u8,
        eq_enabled: bool,
        agc_enabled: bool,
        bands: &[f32; 10],
        preamp: f32,
    ) {
        self.publish_full(mode, preset, eq_enabled, agc_enabled, bands, preamp, false, &[]);
    }

    /// UI 侧发布完整参数（含 APO 原生滤波链）。
    pub fn publish_full(
        &self,
        mode: u8,
        preset: u8,
        eq_enabled: bool,
        agc_enabled: bool,
        bands: &[f32; 10],
        preamp: f32,
        apo_active: bool,
        apo: &[ApoFilter],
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
        let count = apo.len().min(MAX_APO_FILTERS);
        for i in 0..count {
            self.apo_kind[i].store(kind_to_u8(apo[i].kind), Ordering::Relaxed);
            self.apo_fc[i].store(apo[i].fc.to_bits(), Ordering::Relaxed);
            self.apo_gain[i].store(apo[i].gain_db.to_bits(), Ordering::Relaxed);
            self.apo_q[i].store(apo[i].q.to_bits(), Ordering::Relaxed);
        }
        self.apo_count.store(count as u8, Ordering::Relaxed);
        self.apo_active
            .store(if apo_active { 1 } else { 0 }, Ordering::Relaxed);
        self.mode.store(mode, Ordering::Relaxed);
        // 退出写临界区：version 变偶数，作为新快照的发布点。
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    /// 读一次快照；version 为奇数（写进行中）或前后不一致时返回 None。
    /// 音频回调用这个入口：写线程被抢占时直接跳过本次同步（512 帧后重试），
    /// 绝不自旋等待，避免优先级反转卡音频。
    #[inline]
    pub fn try_snapshot(&self) -> Option<DspSnapshot> {
        let v1 = self.version.load(Ordering::SeqCst);
        if v1 & 1 != 0 {
            return None;
        }
        let eq_gains =
            std::array::from_fn(|i| f32::from_bits(self.eq_gains[i].load(Ordering::Relaxed)));
        let apo_count = self.apo_count.load(Ordering::Relaxed) as usize;
        let apo_count = apo_count.min(MAX_APO_FILTERS);
        let mut apo = [ApoFilter::default(); MAX_APO_FILTERS];
        for (i, slot) in apo.iter_mut().enumerate().take(apo_count) {
            *slot = ApoFilter {
                kind: u8_to_kind(self.apo_kind[i].load(Ordering::Relaxed)),
                fc: f32::from_bits(self.apo_fc[i].load(Ordering::Relaxed)),
                gain_db: f32::from_bits(self.apo_gain[i].load(Ordering::Relaxed)),
                q: f32::from_bits(self.apo_q[i].load(Ordering::Relaxed)),
            };
        }
        let snap = DspSnapshot {
            mode: self.mode.load(Ordering::Relaxed),
            preset: self.preset.load(Ordering::Relaxed),
            eq_enabled: self.eq_enabled.load(Ordering::Relaxed) != 0,
            agc_enabled: self.agc_enabled.load(Ordering::Relaxed) != 0,
            eq_gains,
            eq_preamp: f32::from_bits(self.eq_preamp.load(Ordering::Relaxed)),
            version: v1,
            apo_active: self.apo_active.load(Ordering::Relaxed) != 0,
            apo_count: apo_count as u8,
            apo,
        };
        // Acquire fence：保证上面的 Relaxed 字段读取不会被重排到 version 复核之后
        // （弱内存序平台如 ARM64 上缺这道栅栏会有撕裂读风险）。
        fence(Ordering::Acquire);
        if self.version.load(Ordering::SeqCst) == v1 {
            Some(snap)
        } else {
            None
        }
    }

    /// 阻塞式读一致快照（测试 / UI 用）：seqlock 重试直到前后 version 相同。
    #[inline]
    pub fn snapshot(&self) -> DspSnapshot {
        loop {
            if let Some(snap) = self.try_snapshot() {
                return snap;
            }
            std::hint::spin_loop();
        }
    }
}

/// 供 UI/AudioEngine 持有的共享控制块。
pub type SharedFxControl = Arc<FxControl>;

// ---------------------------------------------------------------------------
// EqProcessor：十段均衡器 / APO 原生参数链（同样过 AGC + Limiter）
// ---------------------------------------------------------------------------

/// 均衡器处理器：十段峰值（图示 EQ 标准 Q≈1.41）或 APO 原生参数滤波链，
/// 含前置增益、K 加权 AGC、真峰值 Limiter。
#[derive(Clone, Debug)]
pub struct EqProcessor {
    sample_rate: f32,
    bands: [[Biquad; 2]; 10],
    /// APO 原生参数滤波链（保真渲染，不坍缩成十段）。
    apo: [ApoFilter; MAX_APO_FILTERS],
    apo_bq: [[Biquad; 2]; MAX_APO_FILTERS],
    apo_count: usize,
    apo_active: bool,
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
    /// 倍频程图示均衡标准 Q≈√2：相邻段叠加纹波小。旧 0.7~1.0 偏宽，
    /// 相邻段提升会过度叠加。
    const QS: [f32; 10] = [1.41; 10];

    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            bands: std::array::from_fn(|_| [Biquad::default(), Biquad::default()]),
            apo: [ApoFilter::default(); MAX_APO_FILTERS],
            apo_bq: std::array::from_fn(|_| [Biquad::default(), Biquad::default()]),
            apo_count: 0,
            apo_active: false,
            preamp: 1.0,
            agc: Agc::new(sample_rate),
            agc_enabled: true,
            limiter: Limiter::new(sample_rate, 2.0, 100.0),
            version: u64::MAX,
        }
    }

    /// 当用户调整增益（version 变化）时重建系数。
    /// 连续拖动只更新系数并保留滤波器 / AGC / Limiter 状态，避免每帧清零
    /// 造成咔哒声、AGC 反复从 1.0 重启；首次配置 / 渲染链切换时重置状态。
    pub fn configure(
        &mut self,
        gains: &[f32; 10],
        preamp_db: f32,
        version: u64,
        agc_enabled: bool,
        apo_active: bool,
        apo_filters: &[ApoFilter],
    ) {
        if version == self.version {
            return;
        }
        let first = self.version == u64::MAX;
        let chain_switch = apo_active != self.apo_active;
        self.version = version;
        self.agc_enabled = agc_enabled;
        self.preamp = db_to_linear(preamp_db);
        for b in 0..10 {
            for ch in 0..2 {
                if first || chain_switch {
                    self.bands[b][ch].configure(
                        BiquadKind::Peak,
                        self.sample_rate,
                        Self::BANDS[b],
                        Self::QS[b],
                        gains[b],
                    );
                } else {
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
        // APO 原生链。
        let count = apo_filters.len().min(MAX_APO_FILTERS);
        // 原生链在 active 状态下被替换（例如再次拖入 .apo）时，旧滤波器的
        // 历史状态与新的 kind/fc 不对应，必须重新 apply + reset，避免瞬态杂音。
        let apo_changed = apo_active
            && (count != self.apo_count
                || (0..count).any(|i| self.apo[i] != apo_filters[i]));
        let reset = first || chain_switch || apo_changed;
        self.apo_count = count;
        self.apo_active = apo_active;
        for i in 0..count {
            self.apo[i] = apo_filters[i];
            for ch in 0..2 {
                if reset {
                    self.apo[i].apply(&mut self.apo_bq[i][ch], self.sample_rate);
                } else {
                    self.apo[i].update(&mut self.apo_bq[i][ch], self.sample_rate);
                }
            }
        }
        if reset {
            self.reset_state();
        }
    }

    /// 清空全部动态/滤波历史状态但保留当前系数与 version（seek / 重新进入 EQ 用）。
    pub fn reset_state(&mut self) {
        for bands in &mut self.bands {
            for band in bands {
                band.reset();
            }
        }
        for filter in &mut self.apo_bq {
            for bq in filter {
                bq.reset();
            }
        }
        self.agc.reset();
        self.limiter.reset();
    }

    #[inline]
    pub fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        // 参考输入 = 干声 × 前置增益，AGC 只补偿均衡后的净提升，不抵消静态
        // 前置增益（用户意图），同时保证开/关 EQ 音量接近。
        let reference = StereoFrame::new(frame.l * self.preamp, frame.r * self.preamp);
        let mut l = reference.l;
        let mut r = reference.r;
        if self.apo_active && self.apo_count > 0 {
            for i in 0..self.apo_count {
                l = self.apo_bq[i][0].process_sample(l);
                r = self.apo_bq[i][1].process_sample(r);
            }
        } else {
            for b in 0..10 {
                l = self.bands[b][0].process_sample(l);
                r = self.bands[b][1].process_sample(r);
            }
        }
        if self.agc_enabled {
            let g = self.agc.process(reference, StereoFrame::new(l, r));
            l *= g;
            r *= g;
        }
        self.limiter.process(StereoFrame::new(l, r))
    }
}

// ---------------------------------------------------------------------------
// 离线验收测试
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// 渲染一段信号经过指定预设，返回逐帧输出。
    /// 延迟线缓冲已堆化，FxProcessor 本体很小，普通测试线程即可构造。
    fn render(
        signal: impl FnMut(usize) -> StereoFrame + Send + 'static,
        frames: usize,
        preset: u8,
        agc: bool,
    ) -> Vec<StereoFrame> {
        std::thread::Builder::new()
            .stack_size(4 * 1024 * 1024)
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

    /// 稳态失真+噪声比（相对基波），跳过前 20% 让滤波器/动态状态稳定。
    fn thdn_db(preset: u8, freq: f32, amp_in: f32) -> (f64, f64) {
        let frames = (SR * 1.0) as usize;
        let sine = render(
            move |i| {
                let x = amp_in * (std::f32::consts::TAU * freq * i as f32 / SR).sin();
                StereoFrame::new(x, x)
            },
            frames,
            preset,
            false,
        );
        let skip = frames / 5;
        let n = (frames - skip) as f64;
        let w = std::f32::consts::TAU * freq / SR;
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for (k, f) in sine[skip..].iter().enumerate() {
            let i = k + skip;
            let s = (w * i as f32).sin() as f64;
            let c = (w * i as f32).cos() as f64;
            a += f.l as f64 * s;
            b += f.l as f64 * c;
        }
        let amp = 2.0 * (a * a + b * b).sqrt() / n;
        let tail_rms = rms(&sine[skip..]) as f64;
        let resid = (tail_rms * tail_rms - 0.5 * amp * amp).max(0.0).sqrt();
        let thdn = 20.0 * (resid / (amp / std::f64::consts::SQRT_2).max(1e-9)).log10();
        (thdn, amp)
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

    /// 立体声相关性（Pearson 相关系数，越接近 1 越像单声道）。
    fn correlation(frames: &[StereoFrame]) -> f32 {
        let mut sl = 0.0_f64;
        let mut sr = 0.0_f64;
        let mut sll = 0.0_f64;
        let mut srr = 0.0_f64;
        let mut slr = 0.0_f64;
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

    /// Goertzel 单频点幅度提取（跳过前 20% 让状态稳定）。
    fn goertzel(frames: &[StereoFrame], freq: f32) -> f32 {
        let skip = frames.len() / 5;
        let w = std::f32::consts::TAU * freq / SR;
        let coeff = 2.0 * w.cos();
        let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
        let mut n = 0usize;
        for f in &frames[skip..] {
            let x = (f.l + f.r) * 0.5;
            let s0 = x + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
            n += 1;
        }
        (s1 * s1 + s2 * s2 - coeff * s1 * s2).sqrt() / n.max(1) as f32
    }

    fn sine_at(freq: f32, amp: f32) -> impl Fn(usize) -> StereoFrame {
        move |i| {
            let x = amp * (std::f32::consts::TAU * freq * i as f32 / SR).sin();
            StereoFrame::new(x, x)
        }
    }

    fn sine_100hz() -> impl Fn(usize) -> StereoFrame {
        sine_at(100.0, 0.03)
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
            let sine = render(sine_100hz(), frames, idx, false);
            let sine_rms = rms(&sine);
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
        assert!(
            (3.0..=8.0).contains(&gain_db),
            "超重低音 100Hz 提升应在 3~8dB 音乐区间，实测 {:.2}dB",
            gain_db
        );
    }

    /// 低音谐波激励必须克制：100Hz 稳态正弦 THD+N 应低于 -35dB，
    /// 否则低频带上会听成嗡嗡的失真/杂音（旧切比雪夫谐波列约 -19dB）。
    #[test]
    fn bass_preset_100hz_distortion_is_low() {
        let (thdn, amp) = thdn_db(FX_BASS, 100.0, 0.2);
        println!("超重低音 100Hz THD+N={:.1}dB amp={:.3}", thdn, amp);
        assert!(
            thdn < -35.0,
            "超重低音 100Hz 失真过高: THD+N={thdn:.1}dB"
        );
    }

    #[test]
    fn surround_reduces_correlation_below_070() {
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

    /// 去相关必须幅频平坦：旧自混合延迟在 62.5/187.5/312.5Hz 产生 -8~-20dB
    /// 梳状凹口。全通去相关后这些频点增益不得深跌（早期反射可能略抬，只查下限）。
    #[test]
    fn surround_decorrelation_has_no_comb_notches() {
        let frames = (SR * 1.0) as usize;
        for freq in [62.5_f32, 187.5, 312.5, 437.5] {
            let off = rms(&render(sine_at(freq, 0.2), frames, FX_OFF, false));
            let sur = rms(&render(sine_at(freq, 0.2), frames, FX_SURROUND, false));
            let gain_db = 20.0 * (sur / off).log10();
            println!("全景环绕 {:.1}Hz 增益: {:.2} dB", freq, gain_db);
            assert!(
                gain_db > -2.0,
                "去相关不得在 {:.1}Hz 产生梳状凹口: {:.2}dB",
                freq,
                gain_db
            );
        }
        // 外放环绕同样检查（旧版 g=0.55 凹口深达 -20dB）。
        for freq in [187.5_f32, 312.5] {
            let off = rms(&render(sine_at(freq, 0.2), frames, FX_OFF, false));
            let out = rms(&render(sine_at(freq, 0.2), frames, FX_OUTDOOR, false));
            let gain_db = 20.0 * (out / off).log10();
            assert!(
                gain_db > -2.0,
                "外放环绕不得在 {:.1}Hz 产生梳状凹口: {:.2}dB",
                freq,
                gain_db
            );
        }
    }

    /// 瞬态设计器对持续正弦必须零失真：旧逐采样加幅会在每个波峰产生谐波。
    #[test]
    fn transient_designer_does_not_distort_sine() {
        let frames = (SR * 1.0) as usize;
        let out = render(sine_at(220.0, 0.3), frames, FX_STAGE, false);
        let fund = goertzel(&out, 220.0);
        let h3 = goertzel(&out, 660.0);
        let h5 = goertzel(&out, 1100.0);
        let thd = (h3.max(h5)) / fund.max(1e-9);
        println!("现场律动 220Hz 正弦谐波比: {:.4}", thd);
        assert!(
            thd < 0.02,
            "持续正弦不应被瞬态增强产生谐波失真: THD≈{:.3}",
            thd
        );
    }

    /// 瞬态设计器对真正的瞬态要有可感提升：脉冲后短窗能量应高于关闭时。
    #[test]
    fn transient_designer_boosts_real_transients() {
        let frames = (SR * 0.5) as usize;
        let burst = |i: usize| {
            // 每 100ms 一个 5ms 短音簇（瞬态），其余静音。
            let phase = i % 4800;
            let x = if phase < 240 {
                0.4 * (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin()
            } else {
                0.0
            };
            StereoFrame::new(x, x)
        };
        let off = render(burst, frames, FX_OFF, false);
        let stage = render(burst, frames, FX_STAGE, false);
        // 比较每个 5ms 音簇的峰值均值（瞬态窗）；Limiter 有 2ms lookahead 延迟，
        // 对比窗需同步后移，避免把处理链延迟当成瞬态缺失。
        let latency = (SR * 0.002).round() as usize;
        let burst_len = (SR * 0.005).round() as usize;
        let onset_peak = |out: &[StereoFrame]| {
            let mut sum = 0.0_f64;
            let mut n = 0;
            for start in (4800..out.len() - latency - burst_len).step_by(4800) {
                let p = out[start + latency..start + latency + burst_len]
                    .iter()
                    .fold(0.0_f32, |m, f| m.max(f.l.abs()));
                sum += p as f64;
                n += 1;
            }
            (sum / n.max(1) as f64) as f32
        };
        let p_off = onset_peak(&off);
        let p_stage = onset_peak(&stage);
        println!("瞬态窗峰值: off={:.4} stage={:.4}", p_off, p_stage);
        assert!(
            p_stage > p_off * 1.03,
            "瞬态设计器应放大真实瞬态: off={p_off} stage={p_stage}"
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

    /// 侧链 de-esser：强齿音（7kHz 高电平）应被动态压低，低电平时高频基本不动。
    #[test]
    fn vocal_deesser_is_level_dependent() {
        let frames = (SR * 0.8) as usize;
        let gain_db = |amp: f32| {
            let off = rms(&render(sine_at(7000.0, amp), frames, FX_OFF, false));
            let voc = rms(&render(sine_at(7000.0, amp), frames, FX_VOCAL, false));
            20.0 * (voc / off).log10()
        };
        let low = gain_db(0.02);
        let high = gain_db(0.4);
        println!("de-esser 7kHz 增益: 低电平={:.2}dB 高电平={:.2}dB", low, high);
        assert!(
            low - high > 2.0,
            "高电平齿音应被额外压低 ≥2dB: low={low} high={high}"
        );
    }

    /// 智能音效动态低频：低音过量（高电平 60Hz）时低频被压，正常电平保持量感。
    #[test]
    fn smart_dyn_bass_is_level_dependent() {
        let frames = (SR * 0.8) as usize;
        let gain_db = |amp: f32| {
            let off = rms(&render(sine_at(60.0, amp), frames, FX_OFF, false));
            let smart = rms(&render(sine_at(60.0, amp), frames, FX_SMART, false));
            20.0 * (smart / off).log10()
        };
        let low = gain_db(0.02);
        let high = gain_db(0.5);
        println!("智能音效 60Hz 增益: 低电平={:.2}dB 高电平={:.2}dB", low, high);
        assert!(
            low - high > 1.0,
            "高电平低频应被动态压低 ≥1dB: low={low} high={high}"
        );
    }

    #[test]
    fn all_presets_respect_ceiling_with_agc() {
        let frames = (SR * 1.0) as usize;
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

    /// 音乐厅混响必须带高频阻尼：脉冲响应的后半段高频能量占比应明显低于前半段。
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
        fn hf_ratio(seg: &[f32]) -> f32 {
            let mut hi = 0.0_f64;
            let mut total = 0.0_f64;
            for w in seg.windows(2) {
                let d = (w[1] - w[0]) as f64;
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
    /// 应与第一次响音接近（±2dB）。用 1kHz 正弦音簇（K 加权会挡掉直流）。
    #[test]
    fn agc_does_not_pump_after_silence() {
        let sr = SR as usize;
        let frames = sr; // 1 秒
        let out = render(
            move |i| {
                let t = i as f32;
                let active = (t > 0.05 * sr as f32 && t < 0.25 * sr as f32)
                    || (t > 0.65 * sr as f32 && t < 0.95 * sr as f32);
                let x = if active {
                    0.08 * (std::f32::consts::TAU * 1000.0 * t / SR).sin()
                } else {
                    0.0
                };
                StereoFrame::new(x, x)
            },
            frames,
            FX_SMART,
            true,
        );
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
                true,
            );
            let half = &out[out.len() / 2..];
            levels.push((PRESETS[idx as usize].label, rms(half)));
        }
        println!("\n=== AGC 响度对齐（开启 AGC 后各预设稳态 RMS）===");
        for (name, lv) in &levels {
            println!("  {}: {:.5} ({:.2} dBFS)", name, lv, 20.0 * lv.log10());
        }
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
    fn hall_reverb_is_audible_stereo_and_dc_safe() {
        let mut reverb = ReverbTail::new();
        reverb.configure(SR, 1.0, 1.2);
        // 输入直流不得在 FDN 里累积（混响输入 150Hz 高通）。
        let mut last = StereoFrame::new(0.0, 0.0);
        for _ in 0..(SR * 1.0) as usize {
            last = reverb.process(StereoFrame::new(0.1, 0.1));
        }
        assert!(
            last.l.abs() < 0.005 && last.r.abs() < 0.005,
            "FDN 不应放大直流: {:.4} / {:.4}",
            last.l,
            last.r
        );
        // 1kHz 稳态湿声必须清晰可闻（此前按 DC 归一化把中高频尾音压到 -30dB 以下），
        // 且左右尾音应去相关（真立体声而非单声道复制）。
        reverb.reset();
        reverb.configure(SR, 1.0, 1.2);
        let n = (SR * 1.2) as usize;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let x = 0.1 * (std::f32::consts::TAU * 1000.0 * i as f32 / SR).sin();
            out.push(reverb.process(StereoFrame::new(x, x)));
        }
        let wet_rms = rms(&out[n / 2..]);
        let corr = correlation(&out);
        println!("FDN 1kHz 湿声 RMS={:.4} L/R相关={:.3}", wet_rms, corr);
        assert!(
            (0.03..0.25).contains(&wet_rms),
            "混响湿声应清晰可闻且不过载: RMS={wet_rms:.4}"
        );
        assert!(corr < 0.8, "混响左右应去相关: corr={corr:.3}");
    }

    /// FDN 在 384kHz 下延迟线不得退化：最长线 1847×8.707≈16082 < 16384。
    #[test]
    fn fdn_delays_fit_at_384k() {
        let mut reverb = ReverbTail::new();
        reverb.configure(384_000.0, 0.22, 1.0);
        for (i, d) in reverb.delay.iter().enumerate() {
            let expect = FDN_BASE[i] * (384_000.0 / REVERB_REF_SR);
            assert!(
                (d - expect).abs() < 1.0,
                "384k 下第 {i} 条延迟线被钳制退化: {d} vs {expect}"
            );
        }
        // 早期反射 137ms @384k = 52608 < 65536。
        let taps = [137.0_f32, 0.0, 0.0, 0.0, 0.0, 0.0];
        let gains = [0.2_f32, 0.0, 0.0, 0.0, 0.0, 0.0];
        let er = EarlyReflections::<65536, MAX_EARLY_TAPS>::new(384_000.0, &taps, &gains);
        assert!(er.is_active(), "384k 下 137ms 早期反射抽头不得被丢弃");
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

    /// APO 原生链快照往返：publish_full → snapshot 参数一致。
    #[test]
    fn fx_control_carries_apo_filters() {
        let control = FxControl::new();
        let filters = [
            ApoFilter { kind: FilterKind::Ls, fc: 105.0, gain_db: 6.5, q: 0.7 },
            ApoFilter { kind: FilterKind::Pk, fc: 2500.0, gain_db: -3.0, q: 2.0 },
        ];
        control.publish_full(DSP_EQ, 0, true, true, &[0.0; 10], -6.0, true, &filters);
        let snap = control.snapshot();
        assert!(snap.apo_active);
        assert_eq!(snap.apo_count, 2);
        assert_eq!(snap.apo[0], filters[0]);
        assert_eq!(snap.apo[1], filters[1]);
    }

    #[test]
    fn eq_reset_state_preserves_configured_gain() {
        let mut eq = EqProcessor::new(SR);
        let mut gains = [0.0_f32; 10];
        gains[5] = 12.0;
        eq.configure(&gains, 0.0, 7, false, false, &[]);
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
        assert!(peak > 0.14, "reset_state 后 EQ 增益应保留: peak={peak}");
    }

    /// APO 原生渲染保真：105Hz 低架 +6dB 应抬升整个低频段（60Hz 也抬），
    /// 而不是旧版坍缩成 31Hz 窄峰（60Hz 几乎不动）。
    #[test]
    fn eq_native_apo_renders_shelf_faithfully() {
        let mut eq = EqProcessor::new(SR);
        let filters = [ApoFilter {
            kind: FilterKind::Ls,
            fc: 105.0,
            gain_db: 6.0,
            q: 0.7,
        }];
        eq.configure(&[0.0; 10], 0.0, 3, false, true, &filters);
        let mut peak = 0.0_f32;
        for i in 0..(SR * 0.3) as usize {
            let x = 0.1 * (std::f32::consts::TAU * 60.0 * i as f32 / SR).sin();
            let out = eq.process(StereoFrame::new(x, x));
            if i > (SR * 0.2) as usize {
                peak = peak.max(out.l.abs());
            }
        }
        // 60Hz 低架增益 ≈ +5.8dB ≈ ×1.95；旧 31Hz 窄峰在 60Hz 只有 ~+1dB。
        assert!(peak > 0.16, "105Hz 低架应显著抬升 60Hz: peak={peak}");
    }

    #[test]
    fn presets_are_clean_and_spatial() {
        println!("\n=== 预设纯净度 / 空间感验收（agc=off 测纯 DSP）===");
        let mut widths = [0.0_f64; 8];
        for idx in 0..PRESETS.len() as u8 {
            // 1kHz 稳态正弦测 THD+N。
            let (thdn, amp) = thdn_db(idx, 1000.0, 0.25);
            // 立体声宽度：近似单声道但带少量侧向信息的输入，测 side/mid。
            let mut pa = PinkNoise::new();
            let mut pb = PinkNoise::new();
            let stereo_sig = move |_| {
                let a = pa.next();
                let b = pb.next();
                StereoFrame::new(a, 0.8 * a + 0.4 * b)
            };
            let st = render(stereo_sig, (SR * 1.0) as usize, idx, true);
            let skip2 = st.len() / 5;
            let (mut mid_e, mut side_e) = (0.0f64, 0.0f64);
            for f in &st[skip2..] {
                let m = (f.l as f64 + f.r as f64) * 0.5;
                let s = (f.l as f64 - f.r as f64) * 0.5;
                mid_e += m * m;
                side_e += s * s;
            }
            let width_db = 10.0 * (side_e / mid_e.max(1e-12)).log10();
            widths[idx as usize] = width_db;
            println!(
                "[{}] {} thdn={:.1}dB amp={:.3} width={:.1}dB",
                idx, PRESETS[idx as usize].label, thdn, amp, width_db
            );
            assert!(
                thdn < -45.0,
                "预设[{}]{} 1kHz 失真/噪声过高: THD+N={thdn:.1}dB（听感会有杂音）",
                idx,
                PRESETS[idx as usize].label
            );
        }
        // 环绕/外放/音乐厅必须实际展宽声场，而不是只改相位听不出立体感。
        assert!(
            widths[FX_SURROUND as usize] > -15.0,
            "全景环绕缺少可闻展宽: {:.1}dB",
            widths[FX_SURROUND as usize]
        );
        assert!(
            widths[FX_OUTDOOR as usize] > -15.0,
            "外放环绕缺少可闻展宽: {:.1}dB",
            widths[FX_OUTDOOR as usize]
        );
        assert!(
            widths[FX_HALL as usize] > -15.0,
            "虚拟音乐厅缺少空间感: {:.1}dB",
            widths[FX_HALL as usize]
        );
        // FDN 湿声在 RT60 1.2s 时不得被压到听不见，左右应去相关。
        let mut rev = ReverbTail::new();
        rev.configure(SR, 1.0, 1.2);
        let mut pl = PinkNoise::new();
        let mut pr = PinkNoise::new();
        let (mut in_e, mut out_e, mut corr_lr, mut l2, mut r2) = (0.0f64, 0.0, 0.0, 0.0, 0.0);
        let n = (SR * 1.5) as usize;
        let skip = n / 3;
        for i in 0..n {
            let x = StereoFrame::new(pl.next() * 3.0, pr.next() * 3.0);
            let wet = rev.process(x);
            if i >= skip {
                in_e += x.l as f64 * x.l as f64;
                out_e += (wet.l as f64 * wet.l as f64 + wet.r as f64 * wet.r as f64) * 0.5;
                corr_lr += wet.l as f64 * wet.r as f64;
                l2 += wet.l as f64 * wet.l as f64;
                r2 += wet.r as f64 * wet.r as f64;
            }
        }
        let wet_db = 10.0 * (out_e / in_e.max(1e-12)).log10();
        let corr = corr_lr / (l2 * r2).max(1e-12).sqrt();
        println!("FDN(rt=1.2s) wet_gain={wet_db:.1}dB L/R corr={corr:.2}");
        assert!(
            (-4.0..=3.0).contains(&wet_db),
            "音乐厅混响湿声电平异常（太低=没空间感 / 太高=轰鸣）: {wet_db:.1}dB"
        );
        assert!(corr < 0.5, "音乐厅双耳尾音应去相关: {corr:.2}");
    }
}