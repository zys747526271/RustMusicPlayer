//! 基础 DSP 组件库（音效预设的公共底座）。
//!
//! 设计约束（用户明确要求）：
//! - 内部统一 `f32` 处理；Biquad 状态用 `f64` 防长时漂移；系数一律按实际
//!   `sample_rate` 计算，禁止硬编码 44100。
//! - 音频回调内零堆分配、零锁、零 `unwrap`：延迟线用定长数组环形缓冲
//!   （const generic，编译期定长），所有方法只返回普通值或 `Option` 由调用方处理。
//! - 立体声用 `StereoFrame { l, r }` 成对处理，避免逐采样借用冲突。
//!
//! 本模块只提供可复用的纯 DSP 件，不涉及 rodio / 参数同步；音频链接入在
//! `effects.rs` 的后续模块完成。

#![allow(dead_code)] // 组件按模块逐步接入，未接入期不产生告警

/// dB → 线性幅度。
#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

/// 限幅器统一阈值：-0.3 dBFS（约 0.966 线性）。
pub const LIMITER_THRESHOLD_DB: f32 = -0.3;

/// 一阶平滑系数 alpha = 1 - e^(-1/τ_samples)，供包络/限幅器共用。
/// `ms` 为时间常数（毫秒），越大 alpha 越小（越慢）。
#[inline]
fn smoothing_alpha(ms: f32, sample_rate: f32) -> f32 {
    let tau_samples = (ms.max(0.01) / 1000.0) * sample_rate.max(8_000.0);
    1.0 - (-1.0 / tau_samples).exp()
}

// ---------------------------------------------------------------------------
// 1. Biquad（RBJ Audio EQ Cookbook，状态 f64）
// ---------------------------------------------------------------------------

/// RBJ Cookbook 六种双二阶滤波器类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiquadKind {
    LowPass,
    HighPass,
    Peak,
    LowShelf,
    HighShelf,
    AllPass,
}

/// 双二阶滤波器：系数与状态均为 f64（防漂移），仅输入输出为 f32。
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }
}

impl Biquad {
    /// 按 RBJ Cookbook 计算系数。所有频率/时间基于传入的实际 `sample_rate`。
    ///
    /// `freq` 被夹到 `[10, sample_rate*0.45]`，避免高于奈奎斯特导致系数发散。
    /// Shelf 采用 S=1 斜率（α = sin(w0)/2·√2），Peak/LP/HP/AP 采用 Q 定义。
    pub fn configure(
        &mut self,
        kind: BiquadKind,
        sample_rate: f32,
        freq: f32,
        q: f32,
        gain_db: f32,
    ) {
        let fs = sample_rate.max(8_000.0) as f64;
        let f0 = (freq as f64).clamp(10.0, fs * 0.45);
        let w0 = std::f64::consts::TAU * f0 / fs;
        let (sin, cos) = w0.sin_cos();
        let q = (q as f64).max(0.05);
        let a = 10.0_f64.powf(gain_db as f64 / 40.0);

        // 各类型的 α 定义不同：shelf 用 S=1，其余用 Q。
        let alpha_shelf = sin * std::f64::consts::FRAC_1_SQRT_2;
        let alpha_q = sin / (2.0 * q);

        let (b0, b1, b2, a0, a1, a2) = match kind {
            BiquadKind::LowPass => {
                let alpha = alpha_q;
                (
                    (1.0 - cos) / 2.0,
                    1.0 - cos,
                    (1.0 - cos) / 2.0,
                    1.0 + alpha,
                    -2.0 * cos,
                    1.0 - alpha,
                )
            }
            BiquadKind::HighPass => {
                let alpha = alpha_q;
                (
                    (1.0 + cos) / 2.0,
                    -(1.0 + cos),
                    (1.0 + cos) / 2.0,
                    1.0 + alpha,
                    -2.0 * cos,
                    1.0 - alpha,
                )
            }
            BiquadKind::Peak => {
                let alpha = alpha_q;
                (
                    1.0 + alpha * a,
                    -2.0 * cos,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cos,
                    1.0 - alpha / a,
                )
            }
            BiquadKind::LowShelf => {
                let alpha = alpha_shelf;
                let two = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + two),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - two),
                    (a + 1.0) + (a - 1.0) * cos + two,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - two,
                )
            }
            BiquadKind::HighShelf => {
                let alpha = alpha_shelf;
                let two = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + two),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - two),
                    (a + 1.0) - (a - 1.0) * cos + two,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - two,
                )
            }
            BiquadKind::AllPass => {
                let alpha = alpha_q;
                (
                    1.0 - alpha,
                    -2.0 * cos,
                    1.0 + alpha,
                    1.0 + alpha,
                    -2.0 * cos,
                    1.0 - alpha,
                )
            }
        };
        // 用 a0 归一化，运算时省一次除法。
        let inv = 1.0 / a0;
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
        self.reset();
    }

    /// 处理单个采样。内部 f64 累加，输出回转 f32。
    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let xf = x as f64;
        let y = self.b0 * xf + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = xf;
        self.y2 = self.y1;
        self.y1 = y;
        y as f32
    }

    /// 清空状态（切换预设 / seek 时调用，防止残留拖音）。
    #[inline]
    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

// ---------------------------------------------------------------------------
// 2. DelayLine（定长环形缓冲 + 线性插值分数延迟）
// ---------------------------------------------------------------------------

/// 延迟线：`N` 为编译期容量（采样数），回调内零分配。
/// `read(delay)` 用线性插值读取 `delay` 个采样之前的信号，支持分数延迟。
#[derive(Clone, Copy, Debug)]
pub struct DelayLine<const N: usize> {
    buf: [f32; N],
    /// 下一个写入位置。
    idx: usize,
}

impl<const N: usize> DelayLine<N> {
    pub const fn new() -> Self {
        Self {
            buf: [0.0; N],
            idx: 0,
        }
    }

    #[inline]
    pub fn write(&mut self, x: f32) {
        self.buf[self.idx] = x;
        self.idx = (self.idx + 1) % N;
    }

    /// 读取 `delay_samples` 个采样之前的值（线性插值，不写缓冲）。
    #[inline]
    pub fn read(&self, delay_samples: f32) -> f32 {
        let d = delay_samples.max(0.0).min((N - 1) as f32);
        let d0 = d as usize;
        let frac = d - d0 as f32;
        let base = (self.idx + N - 1) % N; // 最近写入的采样
        let i0 = (base + N - d0) % N;
        let i1 = (base + N - d0 - 1) % N;
        let a = self.buf[i0];
        let b = self.buf[i1];
        a + (b - a) * frac
    }

    /// 写入当前采样并读取延迟信号（一步完成，常用于梳状/全通）。
    #[inline]
    pub fn write_read(&mut self, x: f32, delay_samples: f32) -> f32 {
        self.write(x);
        self.read(delay_samples)
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }
}

/// 常用延迟线容量别名。
pub type ShortDelay = DelayLine<4096>; // @48k ≈ 85ms，@192k ≈ 21ms（交叉延迟/相位差够用）
pub type LongDelay = DelayLine<8192>; // @48k ≈ 170ms，@192k ≈ 43ms（混响 comb 最长 28ms、预延迟 24ms 够用）

// ---------------------------------------------------------------------------
// 3. EnvelopeFollower（RMS / Peak 检测，attack/release）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detect {
    Rms,
    Peak,
}

/// 包络跟随器：对信号幅度做带 attack/release 的低通检测。
/// RMS 模式对平方值平滑后开方；Peak 模式对绝对值平滑。
#[derive(Clone, Copy, Debug)]
pub struct EnvelopeFollower {
    env: f32,
    attack_coef: f32,
    release_coef: f32,
    detect: Detect,
}

impl EnvelopeFollower {
    /// `attack_ms` / `release_ms` 为时间常数；时间越长系数越接近 1（越慢）。
    pub fn new(detect: Detect, attack_ms: f32, release_ms: f32, sample_rate: f32) -> Self {
        Self {
            env: 0.0,
            attack_coef: smoothing_alpha(attack_ms, sample_rate),
            release_coef: smoothing_alpha(release_ms, sample_rate),
            detect,
        }
    }

    /// 输入一个采样，返回当前包络值（非负）。
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let target = match self.detect {
            Detect::Rms => x * x,
            Detect::Peak => x.abs(),
        };
        let coef = if target > self.env {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.env += (target - self.env) * coef;
        match self.detect {
            Detect::Rms => self.env.sqrt(),
            Detect::Peak => self.env,
        }
    }

    #[inline]
    pub fn value(&self) -> f32 {
        match self.detect {
            Detect::Rms => self.env.sqrt(),
            Detect::Peak => self.env,
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.env = 0.0;
    }
}

// ---------------------------------------------------------------------------
// 4. SoftClipper（tanh / 三次多项式谐波生成）
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoftClipKind {
    Tanh,
    Cubic,
}

/// 软削波：小信号近似线性，大信号平滑压向 ±1，同时产生偶次/奇次谐波。
#[inline]
pub fn soft_clip(x: f32, drive: f32, kind: SoftClipKind) -> f32 {
    let driven = x * drive.max(0.01);
    match kind {
        SoftClipKind::Tanh => driven.tanh(),
        SoftClipKind::Cubic => {
            let a = driven.clamp(-1.0, 1.0);
            a * (1.5 - 0.5 * a * a)
        }
    }
}

// ---------------------------------------------------------------------------
// 5. 立体声 / MidSide
// ---------------------------------------------------------------------------

/// 一对立体声采样。所有空间类处理以整帧为单位，避免借用冲突。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StereoFrame {
    pub l: f32,
    pub r: f32,
}

impl StereoFrame {
    #[inline]
    pub const fn new(l: f32, r: f32) -> Self {
        Self { l, r }
    }

    /// 分解为中置 (L+R)/2 与侧向 (L-R)/2。
    #[inline]
    pub const fn to_ms(self) -> (f32, f32) {
        ((self.l + self.r) * 0.5, (self.l - self.r) * 0.5)
    }

    /// 由中置/侧向重组左右声道。
    #[inline]
    pub const fn from_ms(mid: f32, side: f32) -> Self {
        Self {
            l: mid + side,
            r: mid - side,
        }
    }
}

/// M/S 立体声展宽：只缩放 Side，Mid 保持不变。
#[derive(Clone, Copy, Debug)]
pub struct StereoWidth {
    /// Side 增益倍数：1.0 不变，>1 展宽，<1 收窄。
    pub side_gain: f32,
}

impl StereoWidth {
    pub const fn new(side_gain: f32) -> Self {
        Self { side_gain }
    }

    #[inline]
    pub fn process(&self, frame: StereoFrame) -> StereoFrame {
        let (mid, side) = frame.to_ms();
        StereoFrame::from_ms(mid, side * self.side_gain)
    }
}

// ---------------------------------------------------------------------------
// 6. Limiter（峰值限幅，阈值 -0.3dBFS，带 attack/release）
// ---------------------------------------------------------------------------

/// 峰值限幅器：Gain Computer + 硬天花板。保证输出峰值 ≤ -0.3dBFS。
///
/// 抽动根因（上一版）：desired 由每帧瞬时峰值计算，鼓点一来 desired 猛降、
/// 间隙又瞬间回 1.0，`safe = gain.min(desired)` 让 gain 平滑形同虚设，
/// 输出跟着鼓点一压一放形成呼吸声。
///
/// 修复：desired 改由**峰值包络**（快 attack 抓瞬态、慢 release 不追间隙）
/// 驱动，包络稳定后增益才平滑变化；硬天花板仍保留，杜绝任何单帧过冲。
#[derive(Clone, Copy, Debug)]
pub struct Limiter {
    threshold: f32,
    gain: f32,
    peak_env: EnvelopeFollower,
    attack_coef: f32,
    release_coef: f32,
}

impl Limiter {
    pub fn new(sample_rate: f32, attack_ms: f32, release_ms: f32) -> Self {
        Self {
            threshold: db_to_linear(LIMITER_THRESHOLD_DB),
            gain: 1.0,
            // 峰值包络：attack 用传入值（抓瞬态），release 固定 300ms（不追间隙）。
            peak_env: EnvelopeFollower::new(Detect::Peak, attack_ms, 300.0, sample_rate),
            attack_coef: smoothing_alpha(attack_ms, sample_rate),
            release_coef: smoothing_alpha(release_ms, sample_rate),
        }
    }

    /// 处理一帧；两声道共用同一增益，避免声像偏移。
    #[inline]
    pub fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        let peak = frame.l.abs().max(frame.r.abs());
        let env = self.peak_env.process(peak);
        let desired = if env > self.threshold {
            self.threshold / env
        } else {
            1.0
        };
        let coef = if desired < self.gain {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain += (desired - self.gain) * coef;
        // 硬天花板：包络 attack 有延迟，瞬态峰值来时包络可能还没跟上，
        // 因此除平滑 gain 外，再对当前瞬时峰值做一次兜底，杜绝任何单帧过冲。
        let instant = if peak > self.threshold {
            self.threshold / peak
        } else {
            1.0
        };
        let safe = self.gain.min(desired).min(instant);
        StereoFrame {
            l: (frame.l * safe).clamp(-1.0, 1.0),
            r: (frame.r * safe).clamp(-1.0, 1.0),
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.gain = 1.0;
        self.peak_env.reset();
    }
}

// ---------------------------------------------------------------------------
// 7. EarlyReflections（3~5 tap 抽头延迟，可交叉混入对侧）
// ---------------------------------------------------------------------------

/// 早期反射：单个延迟线 + 固定抽头表（延迟 ms / 增益）。
/// `T` 为抽头数量（编译期定长），`N` 为延迟线容量。
#[derive(Clone, Copy, Debug)]
pub struct EarlyReflections<const N: usize, const T: usize> {
    line: DelayLine<N>,
    taps: [(f32, f32); T], // (delay_samples, gain)
}

impl<const N: usize, const T: usize> EarlyReflections<N, T> {
    /// `taps_ms` 与 `gains` 等长，逐个换算为采样延迟。
    pub fn new(sample_rate: f32, taps_ms: &[f32; T], gains: &[f32; T]) -> Self {
        let mut taps = [(0.0_f32, 0.0_f32); T];
        for i in 0..T {
            taps[i] = (
                taps_ms[i].max(0.0) / 1000.0 * sample_rate.max(8_000.0),
                gains[i],
            );
        }
        Self {
            line: DelayLine::<N>::new(),
            taps,
        }
    }

    /// 写入当前采样，返回所有抽头的湿声之和。
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.line.write(x);
        let mut wet = 0.0_f32;
        for &(delay, gain) in &self.taps {
            wet += self.line.read(delay) * gain;
        }
        wet
    }

    pub fn reset(&mut self) {
        self.line.reset();
    }
}

// ---------------------------------------------------------------------------
// 8. Compressor（动态压缩：threshold / ratio / attack / release）
// ---------------------------------------------------------------------------

/// 反馈式动态压缩器：包络超阈值时按 ratio 压低增益，attack/release 平滑。
/// `rms` 选择 RMS 检测（用于中频/总总线）或 Peak 检测（用于低频瞬态）。
#[derive(Clone, Copy, Debug)]
pub struct Compressor {
    detector: EnvelopeFollower,
    threshold: f32, // 线性幅度
    ratio: f32,
    attack_coef: f32,
    release_coef: f32,
    gain: f32,
}

impl Compressor {
    pub fn new(
        sample_rate: f32,
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
        detect: Detect,
    ) -> Self {
        Self {
            detector: EnvelopeFollower::new(detect, attack_ms, release_ms, sample_rate),
            threshold: db_to_linear(threshold_db),
            ratio: ratio.max(1.0),
            attack_coef: smoothing_alpha(attack_ms, sample_rate),
            release_coef: smoothing_alpha(release_ms, sample_rate),
            gain: 1.0,
        }
    }

    /// 输入采样，返回压缩后采样。
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let env = self.detector.process(x);
        let desired = if env > self.threshold {
            // dB 域增益衰减：over_db * (1 - 1/ratio)，负分贝。
            let over_db = 20.0 * (env / self.threshold).log10();
            db_to_linear(-over_db * (1.0 - 1.0 / self.ratio))
        } else {
            1.0
        };
        let coef = if desired < self.gain {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain += (desired - self.gain) * coef;
        x * self.gain
    }

    #[inline]
    pub fn reset(&mut self) {
        self.detector.reset();
        self.gain = 1.0;
    }
}

// ---------------------------------------------------------------------------
// 9. Agc（自动增益补偿：长时响度对齐，跟不上节拍、无 pumping）
// ---------------------------------------------------------------------------

/// 自动增益补偿：用较慢的 RMS 包络估计长时响度，向目标 -13dBFS 收敛。
///
/// 听感要点（上一版的问题是 pumping，即"一会儿大一会儿小"）：
/// - **方向**：信号变响需要压低增益时用快速 attack（防过响），信号变轻需要
///   恢复增益时用慢速 release（不追着停顿猛拉）。上一版把两者写反了。
/// - **时间常数**：检测 1000ms + attack 200ms / release 2000ms。检测窗从
///   300ms 拉长到 1000ms，慢到彻底跟不上鼓点与句间停顿，只对齐长时响度；
///   300ms 能跟上鼓点，会把音乐动态压成呼吸声。
/// - **增益范围**：-6dB ~ +3dB。目标 -13dBFS 接近主流母带 RMS（-12~-9），
///   增益因此接近 1，开/关音效的音量差基本消失。上限 +3dB 防止安静曲目被拉爆；
///   下限 -6dB 用于压住空间类预设（全景环绕 / 音乐厅）叠加后的能量抬升。
#[derive(Clone, Copy, Debug)]
pub struct Agc {
    detector: EnvelopeFollower,
    target: f32, // -13dBFS 线性
    gain: f32,
    attack_coef: f32,
    release_coef: f32,
}

impl Agc {
    pub const TARGET_DB: f32 = -13.0;
    pub const MIN_GAIN_DB: f32 = -6.0;
    pub const MAX_GAIN_DB: f32 = 3.0;

    pub fn new(sample_rate: f32) -> Self {
        Self {
            detector: EnvelopeFollower::new(Detect::Rms, 1_000.0, 1_000.0, sample_rate),
            target: db_to_linear(Self::TARGET_DB),
            gain: 1.0,
            // 压低快、恢复慢：这才能避免安静处被快速拉高、音乐进来又被慢压。
            attack_coef: smoothing_alpha(200.0, sample_rate),
            release_coef: smoothing_alpha(2_000.0, sample_rate),
        }
    }

    /// 用立体声能量均值估计响度，返回应施加的增益（调用方在 Limiter 前施加）。
    #[inline]
    pub fn process(&mut self, mono: f32) -> f32 {
        let env = self.detector.process(mono);
        let desired = if env > 1e-5 {
            (self.target / env).clamp(
                db_to_linear(Self::MIN_GAIN_DB),
                db_to_linear(Self::MAX_GAIN_DB),
            )
        } else {
            1.0
        };
        // desired < gain 表示要压低（变响）→ 快 attack；
        // desired > gain 表示要恢复（变轻）→ 慢 release。
        let coef = if desired < self.gain {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain += (desired - self.gain) * coef;
        self.gain
    }

    #[inline]
    pub fn reset(&mut self) {
        self.detector.reset();
        self.gain = 1.0;
    }
}

// ---------------------------------------------------------------------------
// 离线单测
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn sine_rms<F: FnMut(f32) -> f32>(freq: f32, sample_rate: f32, mut process: F) -> f32 {
        let total = (sample_rate * 1.5) as usize;
        let settle = (sample_rate * 0.5) as usize;
        let mut sum = 0.0_f64;
        let mut count = 0usize;
        for i in 0..total {
            let t = i as f64 / sample_rate as f64;
            let x = (std::f64::consts::TAU * freq as f64 * t).sin() as f32;
            let y = process(x);
            if i >= settle {
                sum += (y as f64) * (y as f64);
                count += 1;
            }
        }
        (sum / count as f64).sqrt() as f32
    }

    #[test]
    fn biquad_lowpass_passes_low_and_attenuates_high() {
        let mut lp = Biquad::default();
        lp.configure(BiquadKind::LowPass, SR, 500.0, 0.707, 0.0);
        let low = sine_rms(100.0, SR, |x| lp.process_sample(x));
        let high = sine_rms(5_000.0, SR, |x| lp.process_sample(x));
        assert!(
            low > high * 5.0,
            "低通应显著衰减高频: low={low} high={high}"
        );
    }

    #[test]
    fn biquad_highpass_attenuates_low() {
        let mut hp = Biquad::default();
        hp.configure(BiquadKind::HighPass, SR, 1_000.0, 0.707, 0.0);
        let low = sine_rms(80.0, SR, |x| hp.process_sample(x));
        let high = sine_rms(5_000.0, SR, |x| hp.process_sample(x));
        assert!(
            high > low * 5.0,
            "高通应显著衰减低频: low={low} high={high}"
        );
    }

    #[test]
    fn biquad_peak_boost_lifts_target_band() {
        let mut peak = Biquad::default();
        peak.configure(BiquadKind::Peak, SR, 3_000.0, 1.1, 9.0);
        let y = sine_rms(3_000.0, SR, |x| peak.process_sample(x));
        let reference = 0.7071_f32; // 单位幅正弦 RMS
        assert!(y > reference * 1.8, "3kHz +9dB 应明显抬升: {y}");
    }

    #[test]
    fn biquad_shelves_lift_low_and_high() {
        let mut ls = Biquad::default();
        ls.configure(BiquadKind::LowShelf, SR, 100.0, 0.7, 9.0);
        let low = sine_rms(60.0, SR, |x| ls.process_sample(x));
        let high = sine_rms(5_000.0, SR, |x| ls.process_sample(x));
        assert!(
            low > high * 2.0,
            "低架应抬低频不抬高频: low={low} high={high}"
        );

        let mut hs = Biquad::default();
        hs.configure(BiquadKind::HighShelf, SR, 8_000.0, 0.7, 8.0);
        let low2 = sine_rms(200.0, SR, |x| hs.process_sample(x));
        let high2 = sine_rms(12_000.0, SR, |x| hs.process_sample(x));
        assert!(high2 > low2 * 1.3, "高架应抬高频: low={low2} high={high2}");
    }

    #[test]
    fn biquad_allpass_has_unity_magnitude() {
        let mut ap = Biquad::default();
        ap.configure(BiquadKind::AllPass, SR, 500.0, 0.707, 0.0);
        let y = sine_rms(1_000.0, SR, |x| ap.process_sample(x));
        assert!((y - 0.7071).abs() < 0.05, "全通幅度应≈1: {y}");
    }

    #[test]
    fn biquad_f64_state_does_not_drift() {
        let mut peak = Biquad::default();
        peak.configure(BiquadKind::Peak, SR, 1_000.0, 8.0, 6.0);
        // 一个脉冲后灌入 200 万采样静音，输出必须收敛到 0 且不发散。
        let _ = peak.process_sample(1.0);
        let mut last = 0.0_f32;
        for _ in 0..2_000_000 {
            last = peak.process_sample(0.0);
            assert!(last.is_finite(), "f64 状态不应产生 NaN/Inf");
        }
        assert!(last.abs() < 1e-6, "长时静音后应无残留漂移: {last}");
    }

    #[test]
    fn delay_line_exact_and_fractional() {
        let mut line = DelayLine::<1024>::new();
        for i in 0..10 {
            line.write(i as f32);
        }
        // 最近写入是 9，延迟 1 → 8，延迟 0.5 → 8.5 的线性插值。
        assert!((line.read(0.0) - 9.0).abs() < 1e-6);
        assert!((line.read(1.0) - 8.0).abs() < 1e-6);
        assert!((line.read(0.5) - 8.5).abs() < 1e-6, "分数延迟应线性插值");
    }

    #[test]
    fn envelope_follower_rms_tracks_sine() {
        // RMS 用对称时间常数（50ms 窗口），读数才准确对应正弦 RMS。
        let mut env = EnvelopeFollower::new(Detect::Rms, 50.0, 50.0, SR);
        let mut value = 0.0;
        for i in 0..(SR * 0.5) as usize {
            let t = i as f32 / SR;
            value = env.process((t * 2.0 * std::f32::consts::PI * 1_000.0).sin());
        }
        assert!((value - 0.7071).abs() < 0.08, "RMS 应≈0.707: {value}");
    }

    #[test]
    fn soft_clip_is_bounded_and_monotonic() {
        for x in [-4.0, -1.0, -0.2, 0.0, 0.2, 1.0, 4.0] {
            let t = soft_clip(x, 2.5, SoftClipKind::Tanh);
            let c = soft_clip(x, 2.5, SoftClipKind::Cubic);
            assert!(t.abs() <= 1.0 && c.abs() <= 1.0, "软削波应 bounded");
        }
        assert!(soft_clip(0.5, 1.0, SoftClipKind::Tanh) > soft_clip(0.2, 1.0, SoftClipKind::Tanh));
    }

    #[test]
    fn mid_side_roundtrip_is_lossless() {
        let frame = StereoFrame::new(0.8, -0.3);
        let (mid, side) = frame.to_ms();
        let back = StereoFrame::from_ms(mid, side);
        assert!((back.l - frame.l).abs() < 1e-6);
        assert!((back.r - frame.r).abs() < 1e-6);
    }

    #[test]
    fn stereo_width_expands_side_keeps_mid() {
        let frame = StereoFrame::new(0.8, 0.2); // mid=0.5 side=0.3
        let wide = StereoWidth::new(1.5).process(frame);
        let (mid, side) = wide.to_ms();
        assert!((mid - 0.5).abs() < 1e-6, "Mid 不应被展宽改变");
        assert!((side - 0.45).abs() < 1e-6, "Side 应×1.5");
    }

    #[test]
    fn limiter_enforces_ceiling() {
        let mut limiter = Limiter::new(SR, 0.5, 300.0);
        let ceiling = db_to_linear(LIMITER_THRESHOLD_DB);
        let mut max_out = 0.0_f32;
        // 大幅瞬态 + 持续满幅，任何一帧都不得越界。
        for i in 0..(SR * 0.5) as usize {
            let x = if i % 1000 == 0 { 4.0 } else { 1.5 };
            let out = limiter.process(StereoFrame::new(x, -x));
            max_out = max_out.max(out.l.abs()).max(out.r.abs());
        }
        assert!(
            max_out <= ceiling + 1e-6,
            "限幅后峰值不得超过 -0.3dBFS: {max_out} > {ceiling}"
        );
    }

    #[test]
    fn early_reflections_produces_delayed_wet() {
        let taps_ms = [18.0, 32.0, 50.0];
        let gains = [0.25, 0.18, 0.12];
        let mut er = EarlyReflections::<8192, 3>::new(SR, &taps_ms, &gains);
        let mut first_wet = 0.0;
        for i in 0..(SR * 0.1) as usize {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let wet = er.process(x);
            if i < 100 {
                first_wet += wet.abs();
            }
        }
        assert!(first_wet < 1e-6, "预延迟期内不应有早期反射");
    }
}
