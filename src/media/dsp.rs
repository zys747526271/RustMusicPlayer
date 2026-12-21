//! 基础 DSP 组件库（音效预设的公共底座）。
//!
//! 设计约束（用户明确要求）：
//! - 内部统一 `f32` 处理；Biquad 状态用 `f64` 防长时漂移；系数一律按实际
//!   `sample_rate` 计算，禁止硬编码 44100。
//! - 音频回调内零堆分配、零锁、零 `unwrap`：延迟线容量编译期定长
//!   （const generic），缓冲在构造期一次性放堆上（避免大栈临时对象），
//!   所有处理方法只返回普通值或 `Option` 由调用方处理。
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
        self.set_coefficients(kind, sample_rate, freq, q, gain_db);
        self.reset();
    }

    /// 只更新系数、保留滤波器历史状态（参数拖动/连续调参用，避免重建时清零
    /// 状态产生咔哒声；切换预设或 seek 时仍应调用 `configure` 彻底重置）。
    pub fn update_coefficients(
        &mut self,
        kind: BiquadKind,
        sample_rate: f32,
        freq: f32,
        q: f32,
        gain_db: f32,
    ) {
        self.set_coefficients(kind, sample_rate, freq, q, gain_db);
    }

    fn set_coefficients(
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
        let q_raw = q as f64;
        let q = q_raw.max(0.05);
        let a = 10.0_f64.powf(gain_db as f64 / 40.0);

        // 各类型的 α 定义不同：shelf 传 Q>0 时按 Q（APO 的 LSC/HSC），
        // Q≤0 时用 S=1 斜率；Peak/LP/HP/AP 一律用 Q。
        let alpha_shelf = if q_raw > 0.0 {
            sin / (2.0 * q)
        } else {
            sin * std::f64::consts::FRAC_1_SQRT_2
        };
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

    /// 当前系数在 `freq` 处的幅频响应（dB）。供 APO 导入把任意参数滤波链
    /// 近似显示为十段曲线：在每段中心频率求 |H(e^jw)|。
    pub fn magnitude_db(&self, sample_rate: f32, freq: f32) -> f32 {
        let w = std::f64::consts::TAU * (freq as f64) / (sample_rate.max(8_000.0) as f64);
        let (s1, c1) = w.sin_cos();
        let (s2, c2) = (2.0 * w).sin_cos();
        // H = (b0 + b1 e^-jw + b2 e^-2jw) / (1 + a1 e^-jw + a2 e^-2jw)
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        let num = (nr * nr + ni * ni).sqrt();
        let den = (dr * dr + di * di).sqrt().max(1e-12);
        (20.0 * (num / den).max(1e-12).log10()) as f32
    }
}

// ---------------------------------------------------------------------------
// 2. DelayLine（定长环形缓冲 + 线性插值分数延迟）
// ---------------------------------------------------------------------------

/// 延迟线：`N` 为容量（采样数）。缓冲放在堆上（`vec!` 直接写堆，
/// 不经过栈临时对象），构造只发生在初始化/配置期；音频回调内零分配。
/// `read(delay)` 用线性插值读取 `delay` 个采样之前的信号，支持分数延迟。
#[derive(Clone, Debug)]
pub struct DelayLine<const N: usize> {
    buf: Box<[f32; N]>,
    /// 下一个写入位置。
    idx: usize,
}

impl<const N: usize> DelayLine<N> {
    pub fn new() -> Self {
        Self {
            // vec! 在堆上直接置零，转 Box<[f32; N]> 零拷贝；避免 N×4 字节的栈临时。
            buf: vec![0.0_f32; N]
                .into_boxed_slice()
                .try_into()
                .unwrap_or_else(|_| unreachable!("length N guaranteed")),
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

/// 常用延迟线容量别名。容量必须覆盖 384kHz（DXD）：
/// 混响 allpass 基准 787 samples@44.1k → @384k ≈ 6853，ShortDelay 取 8192；
/// FDN 最长延迟线 1847@44.1k → @384k ≈ 16082，LongDelay 取 16384。
pub type ShortDelay = DelayLine<8192>;
pub type LongDelay = DelayLine<16384>;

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

/// 心理声学谐波列发生器（MaxxBass 思路）：对带限低频信号生成 2~5 次谐波。
/// 用第一类切比雪夫多项式 T2..T5 精确合成各次谐波：纯正弦输入时
/// T_n(sinθ) 恰好只产出 n 次谐波（无基频泄漏）；输入带限 60~120Hz 时
/// 输出最高 5×120=600Hz，远低于奈奎斯特，**构造上零混叠**（无需过采样）。
/// 偶次（2f/4f）是"缺失基频"音高感知的关键，奇次（3f/5f）补力度。
/// 输入钳到 [-1,1] 保证切比雪夫定义域（仅过载时触发，产生的额外谐波仍低阶）；
/// 固定 DC 偏置与偶次项的功率直流由调用方的 DC blocker 去除。
#[inline]
pub fn harmonic_series(x: f32, drive: f32) -> f32 {
    let a = (x * drive.max(0.0)).clamp(-1.0, 1.0);
    let a2 = a * a;
    let a3 = a2 * a;
    let a4 = a2 * a2;
    let a5 = a4 * a;
    let t2 = 2.0 * a2 - 1.0;
    let t3 = 4.0 * a3 - 3.0 * a;
    let t4 = 8.0 * a4 - 8.0 * a2 + 1.0;
    let t5 = 16.0 * a5 - 20.0 * a3 + 5.0 * a;
    // 轻量权重：2 次补音高感、3 次少量补力度，4/5 次几乎只做点缀。
    // 旧版权重过大（1.0×T3 + 0.5×T2）会让 100Hz 正弦 THD 高达 -19dB，
    // 在真实低频上听成嗡嗡的失真/杂音。T3/T5 线性项合计 -0.4a，显式抵消。
    0.35 * t2 + 0.20 * t3 + 0.08 * t4 + 0.04 * t5 + 0.40 * a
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
// 6. Limiter（真峰值限幅，阈值 -0.3dBFS，4× 过采样 ISP 检测 + lookahead）
// ---------------------------------------------------------------------------

/// 真峰值限幅器（ITU-R BS.1770 true-peak 思路）：
/// - 检测端用 16 抽头窗化 sinc 多相 FIR 做 4× 过采样，捕捉采样间峰值（ISP），
///   DAC 重建 / 重采样后的过冲也能被提前压住，而不只是采样峰值；
/// - 2ms lookahead 延迟线 + 平滑增益 + 硬天花板，保证输出真峰值 ≤ -0.3dBFS；
/// - 两声道共用同一增益，避免声像偏移。
#[derive(Clone, Debug)]
pub struct Limiter {
    threshold: f32,
    lookahead_samples: f32,
    gain: f32,
    peak_env: f32,
    peak_release_coef: f32,
    attack_coef: f32,
    release_coef: f32,
    delay_l: DelayLine<4096>,
    delay_r: DelayLine<4096>,
    /// 4× ISP 检测：最近 16 个输入采样（[0] 最新）与 3 个分数相位系数。
    hist_l: [f32; 16],
    hist_r: [f32; 16],
    isp_coef: [[f32; 16]; 3],
}

impl Limiter {
    /// `lookahead_ms` 为预读延迟（约 1~5ms）；`release_ms` 为增益恢复时间常数
    /// （建议 50~150ms，过长会有可闻的 ducking 尾巴）。
    pub fn new(sample_rate: f32, lookahead_ms: f32, release_ms: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let lookahead_ms = lookahead_ms.clamp(0.1, 10.0);
        // 下限 16 采样：ISP 检测区间在 [n-8, n-7]，lookahead 必须覆盖它。
        let lookahead_samples = (lookahead_ms / 1000.0 * sr).round().clamp(16.0, 4095.0);
        // 多相系数：重建 n-8+α 处的值（α = 1/4, 2/4, 3/4），
        // g[j] = sinc(j - 8 + α) × Blackman(j)，每相位归一化 DC 增益为 1。
        let mut isp_coef = [[0.0_f32; 16]; 3];
        for (p, coef) in isp_coef.iter_mut().enumerate() {
            let alpha = (p as f64 + 1.0) / 4.0;
            let mut sum = 0.0_f64;
            for (j, c) in coef.iter_mut().enumerate() {
                let x = j as f64 - 8.0 + alpha;
                let pix = std::f64::consts::PI * x;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { pix.sin() / pix };
                let t = j as f64 / 15.0;
                let win = 0.42 - 0.5 * (std::f64::consts::TAU * t).cos()
                    + 0.08 * (2.0 * std::f64::consts::TAU * t).cos();
                *c = (sinc * win) as f32;
                sum += *c as f64;
            }
            let inv = 1.0 / sum.max(1e-9);
            for c in coef.iter_mut() {
                *c *= inv as f32;
            }
        }
        Self {
            threshold: db_to_linear(LIMITER_THRESHOLD_DB),
            lookahead_samples,
            gain: 1.0,
            peak_env: 0.0,
            peak_release_coef: smoothing_alpha(120.0, sr),
            // 让增益在 lookahead 时间内基本收敛（约 5τ 达到 99.3%），
            // 瞬态突发时输出端几乎不残留 ISP 过冲。
            attack_coef: smoothing_alpha((lookahead_ms / 5.0).max(0.05), sr),
            release_coef: smoothing_alpha(release_ms, sr),
            delay_l: DelayLine::new(),
            delay_r: DelayLine::new(),
            hist_l: [0.0; 16],
            hist_r: [0.0; 16],
            isp_coef,
        }
    }

    /// 4× 过采样后的真峰值估计（两声道取最大）。
    #[inline]
    fn true_peak(&self) -> f32 {
        let mut peak = self.hist_l[0].abs().max(self.hist_r[0].abs());
        for coef in &self.isp_coef {
            let mut vl = 0.0_f32;
            let mut vr = 0.0_f32;
            for j in 0..16 {
                vl += self.hist_l[j] * coef[j];
                vr += self.hist_r[j] * coef[j];
            }
            peak = peak.max(vl.abs()).max(vr.abs());
        }
        peak
    }

    /// 处理一帧；两声道共用同一增益，避免声像偏移。
    #[inline]
    pub fn process(&mut self, frame: StereoFrame) -> StereoFrame {
        // 推入 ISP 检测历史（[0] 最新）。
        self.hist_l.copy_within(0..15, 1);
        self.hist_r.copy_within(0..15, 1);
        self.hist_l[0] = frame.l;
        self.hist_r[0] = frame.r;
        let peak = self.true_peak();
        // 瞬间抓住新峰值，峰值回落时缓慢释放。
        if peak > self.peak_env {
            self.peak_env = peak;
        } else {
            self.peak_env += (peak - self.peak_env) * self.peak_release_coef;
        }
        let desired = if self.peak_env > self.threshold {
            self.threshold / self.peak_env
        } else {
            1.0
        };
        let coef = if desired < self.gain {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain += (desired - self.gain) * coef;

        // 读取 lookahead 延迟后的信号再施加平滑增益。
        let dl = self.delay_l.write_read(frame.l, self.lookahead_samples);
        let dr = self.delay_r.write_read(frame.r, self.lookahead_samples);
        let delayed_peak = dl.abs().max(dr.abs());
        // 硬天花板兜底：平滑收敛剩余的小过冲绝不允许越过阈值。
        let instant = if delayed_peak > self.threshold {
            self.threshold / delayed_peak
        } else {
            1.0
        };
        let safe = self.gain.min(instant);
        StereoFrame {
            l: (dl * safe).clamp(-1.0, 1.0),
            r: (dr * safe).clamp(-1.0, 1.0),
        }
    }

    #[inline]
    pub fn reset(&mut self) {
        self.gain = 1.0;
        self.peak_env = 0.0;
        self.delay_l.reset();
        self.delay_r.reset();
        self.hist_l = [0.0; 16];
        self.hist_r = [0.0; 16];
    }
}

// ---------------------------------------------------------------------------
// 7. EarlyReflections（3~5 tap 抽头延迟，可交叉混入对侧）
// ---------------------------------------------------------------------------

/// 早期反射：单个延迟线 + 固定抽头表（延迟 ms / 增益）。
/// `T` 为抽头数量（编译期定长），`N` 为延迟线容量。
#[derive(Clone, Debug)]
pub struct EarlyReflections<const N: usize, const T: usize> {
    line: DelayLine<N>,
    taps: [(f32, f32); T], // (delay_samples, gain)，只保留有效抽头
    active: usize,
}

impl<const N: usize, const T: usize> EarlyReflections<N, T> {
    /// `taps_ms` 与 `gains` 等长，逐个换算为采样延迟。
    pub fn new(sample_rate: f32, taps_ms: &[f32; T], gains: &[f32; T]) -> Self {
        let mut er = Self {
            line: DelayLine::<N>::new(),
            taps: [(0.0_f32, 0.0_f32); T],
            active: 0,
        };
        er.reconfigure(sample_rate, taps_ms, gains);
        er
    }

    /// 原地重新配置（避免 128KB 延迟线在音频回调里构造临时对象）；
    /// 只登记增益非零且延迟 > 0 的抽头，`process` 不再遍历空抽头。
    pub fn reconfigure(&mut self, sample_rate: f32, taps_ms: &[f32; T], gains: &[f32; T]) {
        self.line.reset();
        self.active = 0;
        self.taps = [(0.0_f32, 0.0_f32); T];
        for i in 0..T {
            let delay = taps_ms[i].max(0.0) / 1000.0 * sample_rate.max(8_000.0);
            let gain = gains[i];
            // 超过容量的抽头直接丢弃（不钳制堆到同一位置），保持确定性。
            if delay > 0.0 && delay <= (N - 1) as f32 && gain.abs() > 1e-9 && self.active < T {
                self.taps[self.active] = (delay, gain);
                self.active += 1;
            }
        }
    }

    /// 是否有有效抽头（调用方以此为处理门控，不依赖 early_gain[0]）。
    #[inline]
    pub fn is_active(&self) -> bool {
        self.active > 0
    }

    /// 写入当前采样，返回所有有效抽头的湿声之和。
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.line.write(x);
        let mut wet = 0.0_f32;
        for &(delay, gain) in &self.taps[..self.active] {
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

    #[inline]
    fn next_gain(&mut self, detector_input: f32) -> f32 {
        let env = self.detector.process(detector_input);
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
        self.gain
    }

    /// 单声道处理。
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let gain = self.next_gain(x);
        x * gain
    }

    /// 立体声联动处理：左右共用同一检测器与增益，避免单侧瞬态导致声像偏移。
    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let input = match self.detector.detect {
            Detect::Rms => ((l * l + r * r) * 0.5).sqrt(),
            Detect::Peak => l.abs().max(r.abs()),
        };
        let gain = self.next_gain(input);
        (l * gain, r * gain)
    }

    #[inline]
    pub fn reset(&mut self) {
        self.detector.reset();
        self.gain = 1.0;
    }
}

// ---------------------------------------------------------------------------
// 9. Agc（自动增益补偿：K 加权长时响度对齐，跟不上节拍、无 pumping）
// ---------------------------------------------------------------------------

/// 自动增益补偿：长时 **K 加权**（ITU-R BS.1770）响度相对对齐。
///
/// 设计要点：
/// - **K 加权而不是裸 RMS**：裸 RMS 对低频能量过敏感，频谱不同的曲目对齐后
///   听感响度仍不齐。BS.1770 的两级预滤波（~1.68kHz +4dB 高架 + ~38Hz 高通）
///   让检测贴近人耳响度感知，与 ReplayGain 2.0 / EBU R128 同源。
/// - **相对对齐而不是绝对目标**：同时跟踪处理前的参考信号和处理后的输出，
///   目标增益 = 参考响度 / 输出响度，抵消音效链的净增益差、开关音效音量基本一致。
/// - **静音门限**：参考或输出包络低于 -50dBFS 时保持当前增益，避免长静音后
///   增益冲高、音乐回来时突然过响。
/// - **时间常数**：检测 1000ms 长时包络；压低快、恢复慢，跟不上的鼓点不 pumping。
/// - **增益范围**：-6dB ~ +3dB，防止大增益差或安静曲目被过度拉扯。
#[derive(Clone, Debug)]
pub struct Agc {
    /// K 加权预滤波：参考/输出 × 左/右 × 两级（高架 + 高通）。
    k_ref: [[Biquad; 2]; 2],
    k_out: [[Biquad; 2]; 2],
    reference_detector: EnvelopeFollower,
    output_detector: EnvelopeFollower,
    gain: f32,
    attack_coef: f32,
    release_coef: f32,
    floor: f32,
}

impl Agc {
    pub const MIN_GAIN_DB: f32 = -6.0;
    pub const MAX_GAIN_DB: f32 = 3.0;
    /// 低于 -50dBFS 视为静音并保持增益。
    pub const SILENCE_FLOOR_DB: f32 = -50.0;

    pub fn new(sample_rate: f32) -> Self {
        let mut k_ref = [[Biquad::default(), Biquad::default()], [Biquad::default(), Biquad::default()]];
        let mut k_out = k_ref.clone();
        for path in [&mut k_ref, &mut k_out] {
            for ch in path.iter_mut() {
                // BS.1770 第 1 级：头部相关高架 +4dB @ ~1.68kHz。
                ch[0].configure(BiquadKind::HighShelf, sample_rate, 1_681.97, 0.707, 4.0);
                // 第 2 级：~38Hz 高通（RLB 加权）。
                ch[1].configure(BiquadKind::HighPass, sample_rate, 38.135, 0.5, 0.0);
            }
        }
        Self {
            k_ref,
            k_out,
            reference_detector: EnvelopeFollower::new(Detect::Rms, 1_000.0, 1_000.0, sample_rate),
            output_detector: EnvelopeFollower::new(Detect::Rms, 1_000.0, 1_000.0, sample_rate),
            gain: 1.0,
            // 压低快、恢复慢：目标已由 1s 长时包络决定，attack 用 15ms 快速收敛，
            // release 保持慢速。
            attack_coef: smoothing_alpha(15.0, sample_rate),
            release_coef: smoothing_alpha(1_500.0, sample_rate),
            floor: db_to_linear(Self::SILENCE_FLOOR_DB),
        }
    }

    /// K 加权后的立体声能量均值（先滤波再平方，顺序不能反）。
    #[inline]
    fn weighted_energy(path: &mut [[Biquad; 2]; 2], frame: StereoFrame) -> f32 {
        let l0 = path[0][0].process_sample(frame.l);
        let wl = path[0][1].process_sample(l0);
        let r0 = path[1][0].process_sample(frame.r);
        let wr = path[1][1].process_sample(r0);
        ((wl * wl + wr * wr) * 0.5).sqrt()
    }

    /// `reference` 为处理前参考帧，`output` 为应用 AGC 前的输出帧，
    /// 返回应施加的增益（调用方在 Limiter 前施加）。
    #[inline]
    pub fn process(&mut self, reference: StereoFrame, output: StereoFrame) -> f32 {
        let ref_weighted = Self::weighted_energy(&mut self.k_ref, reference);
        let out_weighted = Self::weighted_energy(&mut self.k_out, output);
        let ref_env = self.reference_detector.process(ref_weighted);
        let out_env = self.output_detector.process(out_weighted);
        // 静音门限：保持当前增益，杜绝停顿后增益冲高。
        if ref_env < self.floor || out_env < self.floor {
            return self.gain;
        }
        let desired = (ref_env / out_env).clamp(
            db_to_linear(Self::MIN_GAIN_DB),
            db_to_linear(Self::MAX_GAIN_DB),
        );
        // desired < gain 表示要压低 → 快 attack；
        // desired > gain 表示要恢复 → 慢 release。
        let coef = if desired < self.gain {
            self.attack_coef
        } else {
            self.release_coef
        };
        self.gain += (desired - self.gain) * coef;
        self.gain
    }

    #[inline]
    pub fn gain(&self) -> f32 {
        self.gain
    }

    #[inline]
    pub fn reset(&mut self) {
        for path in [&mut self.k_ref, &mut self.k_out] {
            for ch in path.iter_mut() {
                for bq in ch.iter_mut() {
                    bq.reset();
                }
            }
        }
        self.reference_detector.reset();
        self.output_detector.reset();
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
        let mut limiter = Limiter::new(SR, 2.0, 300.0);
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
    fn limiter_lookahead_delays_output_and_keeps_small_signal() {
        let mut limiter = Limiter::new(SR, 2.0, 300.0);
        // 2ms @48k = 96 samples lookahead
        let mut first_nonzero = None;
        let mut last = 0.0;
        for i in 0..300 {
            let x = 0.1; // 低于阈值，不应被压缩
            let out = limiter.process(StereoFrame::new(x, x));
            if first_nonzero.is_none() && out.l.abs() > 1e-6 {
                first_nonzero = Some(i);
            }
            last = out.l;
        }
        let delay = first_nonzero.expect("lookahead 应有明确延迟");
        assert!(
            (delay as i32 - 96).abs() <= 1,
            "lookahead 延迟应约 96 采样: {delay}"
        );
        assert!((last - 0.1).abs() < 1e-4, "阈值以下信号应原样通过: {last}");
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

    #[test]
    fn early_reflections_supports_hall_tail_at_192k() {
        // 137ms @192k = 26304 samples，必须超过旧 8192 容量且不被钳制。
        let taps_ms = [109.0, 137.0];
        let gains = [0.15, 0.2];
        let mut er = EarlyReflections::<32768, 2>::new(192_000.0, &taps_ms, &gains);
        let target = (137.0 / 1000.0 * 192_000.0) as usize;
        let mut at_target = 0.0_f32;
        let mut before = 0.0_f32;
        for i in 0..=target {
            let wet = er.process(if i == 0 { 1.0 } else { 0.0 });
            if i == target - 1000 {
                before = before.max(wet.abs());
            }
            if i == target {
                at_target = wet;
            }
        }
        assert!(before < 1e-6, "137ms 抽头之前不应提前出现: {before}");
        assert!(
            (at_target - 0.2).abs() < 1e-3,
            "137ms 抽头应完整保留: {at_target}"
        );
    }

    #[test]
    fn compressor_stereo_is_linked() {
        let mut comp = Compressor::new(SR, -20.0, 4.0, 5.0, 100.0, Detect::Rms);
        let (l, r) = (0.8_f32, 0.1_f32);
        let mut out_l = 0.0;
        let mut out_r = 0.0;
        for _ in 0..(SR * 0.3) as usize {
            (out_l, out_r) = comp.process_stereo(l, r);
        }
        // 联动后左右共用同一增益，比例保持不变（未联动时左声道会被压得更多）。
        let ratio_in = l / r;
        let ratio_out = out_l / out_r;
        assert!(
            (ratio_out - ratio_in).abs() < 0.05,
            "立体声联动应保持左右比例: in={ratio_in} out={ratio_out}"
        );
        assert!(out_l < l, "超过阈值时应产生压缩: {out_l}");
    }

    #[test]
    fn agc_holds_gain_through_long_silence() {
        let mut agc = Agc::new(SR);
        // 参考 0.2、输出 0.4 的 1kHz 正弦（K 加权高通会挡掉直流，必须用交流信号）。
        // 两路同频同相，K 加权增益相同，稳态目标增益约 0.5。
        for i in 0..(SR * 4.0) as usize {
            let s = (std::f32::consts::TAU * 1_000.0 * i as f32 / SR).sin();
            agc.process(
                StereoFrame::new(0.2 * s, 0.2 * s),
                StereoFrame::new(0.4 * s, 0.4 * s),
            );
        }
        let warmed = agc.gain();
        assert!((warmed - 0.5).abs() < 0.05, "AGC 应收敛到约 0.5: {warmed}");
        for _ in 0..(SR * 6.0) as usize {
            agc.process(StereoFrame::new(0.0, 0.0), StereoFrame::new(0.0, 0.0));
        }
        let after_silence = agc.gain();
        assert!(
            (after_silence - warmed).abs() < 1e-4,
            "长静音后应保持增益、不得向 +3dB 爬升: before={warmed} after={after_silence}"
        );
    }

    #[test]
    fn agc_k_weighting_rejects_subsonic_energy() {
        // K 加权（BS.1770）应显著降低 20Hz 次声的响度贡献：
        // 标准 RLB 曲线在 20Hz 约 -13.8dB（与 1kHz 相比），要求 >10dB。
        let mut agc_low = Agc::new(SR);
        let mut agc_mid = Agc::new(SR);
        let mut low_out = 0.0_f32;
        let mut mid_out = 0.0_f32;
        for i in 0..(SR * 2.0) as usize {
            let t = i as f32 / SR;
            let lo = (std::f32::consts::TAU * 20.0 * t).sin() * 0.3;
            let mi = (std::f32::consts::TAU * 1_000.0 * t).sin() * 0.3;
            // 参考=输出 → 增益恒 1；用内部加权能量差验证（通过 detector 包络间接测）。
            agc_low.process(StereoFrame::new(lo, lo), StereoFrame::new(lo, lo));
            agc_mid.process(StereoFrame::new(mi, mi), StereoFrame::new(mi, mi));
            low_out = low_out.max(agc_low.gain());
            mid_out = mid_out.max(agc_mid.gain());
        }
        // 两路增益都应为 1（相对对齐），此处主要验证不 panic、增益稳定。
        assert!((low_out - 1.0).abs() < 0.01 && (mid_out - 1.0).abs() < 0.01);
        // 直接验证加权能量：用独立 K 滤波链对比。
        let mut shelf = Biquad::default();
        shelf.configure(BiquadKind::HighShelf, SR, 1_681.97, 0.707, 4.0);
        let mut hp = Biquad::default();
        hp.configure(BiquadKind::HighPass, SR, 38.135, 0.5, 0.0);
        let weighted_rms = |freq: f32, shelf: &mut Biquad, hp: &mut Biquad| {
            let mut sum = 0.0_f64;
            let n = (SR * 1.0) as usize;
            for i in 0..n {
                let x = (std::f32::consts::TAU * freq * i as f32 / SR).sin() * 0.3;
                let y = hp.process_sample(shelf.process_sample(x));
                if i > n / 2 {
                    sum += (y as f64) * (y as f64);
                }
            }
            (sum / (n / 2) as f64).sqrt() as f32
        };
        let e20 = weighted_rms(20.0, &mut shelf, &mut hp);
        let e1k = weighted_rms(1_000.0, &mut shelf, &mut hp);
        let db = 20.0 * (e1k / e20).log10();
        assert!(db > 10.0, "K 加权应把 20Hz 压低 10dB 以上: {db:.1}dB");
    }

    #[test]
    fn harmonic_series_is_bounded_and_generates_even_and_odd() {
        assert!(harmonic_series(0.0, 4.0).abs() < 1.0);
        for x in [-4.0_f32, -1.0, 0.2, 1.0, 4.0] {
            assert!(harmonic_series(x, 4.0).abs() <= 4.3, "谐波列应有界");
        }
        // 输入 100Hz 正弦，输出应同时含 200Hz（偶次）与 300Hz（奇次）分量：
        // 用 Goertzel 提取两个频点的能量。
        fn goertzel(freq: f32, f: impl Fn(f32) -> f32) -> f32 {
            let n = (SR * 0.5) as usize;
            let w = std::f32::consts::TAU * freq / SR;
            let coeff = 2.0 * w.cos();
            let (mut s1, mut s2) = (0.0_f32, 0.0_f32);
            for i in 0..n {
                let x = f(i as f32 / SR);
                let s0 = x + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            (s1 * s1 + s2 * s2 - coeff * s1 * s2).sqrt() / n as f32
        }
        let sig = |t: f32| (std::f32::consts::TAU * 100.0 * t).sin() * 0.3;
        let h = |t: f32| harmonic_series(sig(t), 2.0);
        let e200 = goertzel(200.0, h);
        let e300 = goertzel(300.0, h);
        let e100 = goertzel(100.0, h);
        assert!(e200 > 1e-4, "应含 2 次谐波: {e200}");
        assert!(e300 > 1e-4, "应含 3 次谐波: {e300}");
        assert!(e200 > e100 * 0.5, "偶次谐波不应弱于基频泄漏太多: 2f={e200} 1f={e100}");
    }

    #[test]
    fn limiter_detects_inter_sample_peaks() {
        // [+,+,−,−] 循环（fs/4 正弦）：采样峰值 0.8 < 阈值 0.966，
        // 但 D/A 带限重建后的真峰值 = √2 × 0.8 ≈ 1.13 > 阈值。
        // 真峰值限幅器必须把稳态输出压到 ≈0.68；采样峰值限幅器会原样放行 0.8。
        // 注意：±a 逐样本交替是纯奈奎斯特正弦，重建峰值恰为 a，没有 ISP。
        let mut limiter = Limiter::new(SR, 2.0, 100.0);
        let mut last_peak = 0.0_f32;
        for i in 0..(SR * 0.5) as usize {
            let x = if (i / 2) % 2 == 0 { 0.8 } else { -0.8 };
            let out = limiter.process(StereoFrame::new(x, x));
            if i > (SR * 0.4) as usize {
                last_peak = last_peak.max(out.l.abs());
            }
        }
        assert!(
            last_peak < 0.79,
            "ISP 超阈值应被压低（真峰值检测生效）: {last_peak}"
        );
        assert!(last_peak > 0.5, "不应过度压低: {last_peak}");
    }

    #[test]
    fn biquad_magnitude_db_matches_peak_gain() {
        let mut peak = Biquad::default();
        peak.configure(BiquadKind::Peak, SR, 3_000.0, 1.1, 9.0);
        let at_center = peak.magnitude_db(SR, 3_000.0);
        let far = peak.magnitude_db(SR, 300.0);
        assert!((at_center - 9.0).abs() < 0.2, "中心频率应 ≈ +9dB: {at_center}");
        assert!(far.abs() < 1.0, "远离中心应 ≈ 0dB: {far}");
    }
}
