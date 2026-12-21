//! 歌词效果配置（对齐 BetterLyrics `LyricsEffectSettings`）。
//!
//! 所有字段都带 serde 默认值，旧配置缺少 `[lyric_effect]` 表时自动补齐。
//! 默认参数对齐当前推荐的歌词观感：阴影 / 辉光 / 长音节缩放 / 间奏呼吸点默认开启。

use serde::{Deserialize, Serialize};

/// 逐字高亮模式（`WordByWordEffectMode`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WordByWordMode {
    /// 自动：有逐字时间轴时按字扫色，否则按整行匀速扫色
    #[default]
    Auto,
    /// 从不：当前行直接整体高亮，不做逐字扫色
    Never,
    /// 总是：始终逐字扫色
    Always,
}

impl WordByWordMode {
    pub fn label(self) -> &'static str {
        match self {
            WordByWordMode::Auto => "自动",
            WordByWordMode::Never => "从不",
            WordByWordMode::Always => "总是",
        }
    }
    pub const ALL: [WordByWordMode; 3] = [
        WordByWordMode::Auto,
        WordByWordMode::Never,
        WordByWordMode::Always,
    ];
}

/// 效果作用范围（`LyricsEffectScope`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EffectScope {
    /// 仅长音节（达到时长阈值）
    #[default]
    LongDurationSyllable,
    /// 从行首到当前字
    LineStartToCurrentChar,
}

impl EffectScope {
    pub fn label(self) -> &'static str {
        match self {
            EffectScope::LongDurationSyllable => "仅长音节",
            EffectScope::LineStartToCurrentChar => "行首到当前字",
        }
    }
    pub const ALL: [EffectScope; 2] = [
        EffectScope::LongDurationSyllable,
        EffectScope::LineStartToCurrentChar,
    ];
}

/// 滚动缓动曲线。除弹簧与线性外，采用精心调校的 Apple 风格三次贝塞尔曲线，
/// 不再使用回弹夸张的旧式 CSS 曲线；每个预设都自带最合适的缓入/缓出方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ScrollEasing {
    /// 弹簧（Apple Music 风格，物理模拟）
    #[default]
    Spring,
    Linear,
    /// 平滑：柔和起步、从容收尾（对称）
    #[serde(
        alias = "SmoothStep",
        alias = "Sine",
        alias = "Quad",
        alias = "Cubic",
        alias = "Quart",
        alias = "Quint",
        alias = "Expo",
        alias = "Circ",
        alias = "Back",
        alias = "Elastic",
        alias = "Bounce"
    )]
    Smooth,
    /// 利落：迅速响应，干脆落位
    Snappy,
    /// 轻盈：轻快而不失柔和
    Gentle,
    /// 丝滑：快速滑入，长尾慢慢停稳
    Silky,
    /// 迅捷：干脆的缓出
    Swift,
    /// 柔和：标准的自然减速
    Soft,
    /// 微弹：克制的轻微过冲，带一点生命感
    Overshoot,
}

impl ScrollEasing {
    pub fn label(self) -> &'static str {
        match self {
            ScrollEasing::Spring => "弹簧",
            ScrollEasing::Linear => "线性",
            ScrollEasing::Smooth => "平滑",
            ScrollEasing::Snappy => "利落",
            ScrollEasing::Gentle => "轻盈",
            ScrollEasing::Silky => "丝滑",
            ScrollEasing::Swift => "迅捷",
            ScrollEasing::Soft => "柔和",
            ScrollEasing::Overshoot => "微弹",
        }
    }
    pub const ALL: [ScrollEasing; 9] = [
        ScrollEasing::Spring,
        ScrollEasing::Linear,
        ScrollEasing::Smooth,
        ScrollEasing::Snappy,
        ScrollEasing::Gentle,
        ScrollEasing::Silky,
        ScrollEasing::Swift,
        ScrollEasing::Soft,
        ScrollEasing::Overshoot,
    ];

    /// 每个预设的三次贝塞尔控制点 `(x1, y1, x2, y2)`；None 表示弹簧/线性。
    fn bezier(self) -> Option<(f32, f32, f32, f32)> {
        match self {
            ScrollEasing::Spring | ScrollEasing::Linear => None,
            ScrollEasing::Smooth => Some((0.42, 0.0, 0.58, 1.0)),
            ScrollEasing::Snappy => Some((0.2, 0.0, 0.0, 1.0)),
            ScrollEasing::Gentle => Some((0.25, 0.1, 0.25, 1.0)),
            ScrollEasing::Silky => Some((0.22, 1.0, 0.36, 1.0)),
            ScrollEasing::Swift => Some((0.16, 1.0, 0.3, 1.0)),
            ScrollEasing::Soft => Some((0.4, 0.0, 0.2, 1.0)),
            ScrollEasing::Overshoot => Some((0.34, 1.40, 0.64, 1.0)),
        }
    }
}

/// 歌词效果设置页的功能分组（用于每组独立「恢复」）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectGroup {
    /// 逐字与动态：逐字模式 / 呼吸 / 间奏点
    Highlight,
    /// 景深与边缘：模糊 / 淡出 / 边缘羽化 / 视野外
    Depth,
    /// 光影：阴影 / 辉光
    Light,
    /// 缩放与浮动
    Transform,
    /// 空间：3D 歌词
    Space,
    /// 滚动动画
    Scroll,
}

impl EffectGroup {
    #[cfg(test)]
    pub const ALL: [EffectGroup; 6] = [
        EffectGroup::Highlight,
        EffectGroup::Depth,
        EffectGroup::Light,
        EffectGroup::Transform,
        EffectGroup::Space,
        EffectGroup::Scroll,
    ];
}

/// 歌词效果完整配置。默认值在保持既有外观的前提下尽量对齐 BetterLyrics。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricEffectConfig {
    // ---- 逐字 ----
    pub word_by_word_mode: WordByWordMode,

    // ---- 景深与边缘 ----
    pub blur_enabled: bool,
    /// 非当前行景深模糊强度 0~1
    pub blur_strength: f32,
    pub fade_out_enabled: bool,
    pub edge_feathering_enabled: bool,
    pub out_of_sight_enabled: bool,

    // ---- 阴影 ----
    pub shadow_enabled: bool,
    /// 阴影强度 0~32
    pub shadow_amount: u8,

    // ---- 呼吸 ----
    pub breathing_enabled: bool,
    /// 呼吸强度 0~200%
    pub breathing_intensity: u8,

    // ---- 间奏呼吸点 ----
    pub gap_dots_enabled: bool,
    /// 触发间奏点的最短间隔 2000~30000ms
    pub gap_dots_min_ms: u16,

    // ---- 辉光 ----
    pub glow_enabled: bool,
    /// HDR 增强辉光（SDR 下以更亮/更大的光晕模拟）
    pub hdr_glow_enabled: bool,
    pub glow_scope: EffectScope,
    /// 长音节判定阈值 0~1000ms
    pub glow_long_ms: u16,
    pub glow_auto: bool,
    /// 手动辉光强度 0~16
    pub glow_amount: u8,

    // ---- 缩放 ----
    pub scale_enabled: bool,
    /// 长音节判定阈值 0~1000ms
    pub scale_long_ms: u16,
    pub scale_auto: bool,
    /// 手动缩放比例 100~200%
    pub scale_amount: u16,

    // ---- 浮动动画 ----
    pub float_enabled: bool,
    pub float_auto: bool,
    /// 手动浮动幅度 0~16
    pub float_amount: u8,
    /// 一次浮动周期时长 0~2000ms
    pub float_duration_ms: u16,

    // ---- 3D 歌词 ----
    pub d3_enabled: bool,
    pub d3_auto: bool,
    pub d3_x_deg: i16,
    pub d3_y_deg: i16,
    pub d3_z_deg: i16,
    /// 透视深度 100~1000
    pub d3_depth: u16,

    // ---- 滚动缓动 ----
    pub scroll_easing: ScrollEasing,
    pub scroll_duration_ms: u16,
    pub scroll_top_duration_ms: u16,
    pub scroll_bottom_duration_ms: u16,
    pub scroll_top_delay_ms: u16,
    pub scroll_bottom_delay_ms: u16,
}

impl Default for LyricEffectConfig {
    fn default() -> Self {
        Self {
            word_by_word_mode: WordByWordMode::Auto,

            blur_enabled: false,
            blur_strength: 0.05,
            fade_out_enabled: true,
            edge_feathering_enabled: false,
            out_of_sight_enabled: true,

            // 默认参数与当前释放版「播放页 / 歌词设置」保持一致：只保留扫色 / 渐隐 /
            // 画面外淡出 / 间奏呼吸点，阴影、辉光、长音节缩放、景深模糊等默认关闭，
            // 新用户首次打开即为干净、低开销的播放页观感，可再按需逐项开启。
            shadow_enabled: false,
            shadow_amount: 20,

            breathing_enabled: false,
            breathing_intensity: 80,

            gap_dots_enabled: true,
            gap_dots_min_ms: 6000,

            glow_enabled: false,
            hdr_glow_enabled: false,
            glow_scope: EffectScope::LongDurationSyllable,
            glow_long_ms: 700,
            glow_auto: true,
            glow_amount: 8,

            scale_enabled: false,
            scale_long_ms: 700,
            scale_auto: true,
            scale_amount: 130,

            float_enabled: false,
            float_auto: true,
            float_amount: 8,
            float_duration_ms: 2000,

            d3_enabled: false,
            d3_auto: true,
            d3_x_deg: 16,
            d3_y_deg: 0,
            d3_z_deg: 0,
            d3_depth: 800,

            scroll_easing: ScrollEasing::Spring,
            scroll_duration_ms: 500,
            scroll_top_duration_ms: 500,
            scroll_bottom_duration_ms: 500,
            scroll_top_delay_ms: 0,
            scroll_bottom_delay_ms: 0,
        }
    }
}

impl LyricEffectConfig {
    /// 把指定分组恢复为默认值，其余分组保持不变。
    pub fn reset_group(&mut self, group: EffectGroup) {
        let d = Self::default();
        match group {
            EffectGroup::Highlight => {
                self.word_by_word_mode = d.word_by_word_mode;
                self.breathing_enabled = d.breathing_enabled;
                self.breathing_intensity = d.breathing_intensity;
                self.gap_dots_enabled = d.gap_dots_enabled;
                self.gap_dots_min_ms = d.gap_dots_min_ms;
            }
            EffectGroup::Depth => {
                self.blur_enabled = d.blur_enabled;
                self.blur_strength = d.blur_strength;
                self.fade_out_enabled = d.fade_out_enabled;
                self.edge_feathering_enabled = d.edge_feathering_enabled;
                self.out_of_sight_enabled = d.out_of_sight_enabled;
            }
            EffectGroup::Light => {
                self.shadow_enabled = d.shadow_enabled;
                self.shadow_amount = d.shadow_amount;
                self.glow_enabled = d.glow_enabled;
                self.hdr_glow_enabled = d.hdr_glow_enabled;
                self.glow_scope = d.glow_scope;
                self.glow_long_ms = d.glow_long_ms;
                self.glow_auto = d.glow_auto;
                self.glow_amount = d.glow_amount;
            }
            EffectGroup::Transform => {
                self.scale_enabled = d.scale_enabled;
                self.scale_long_ms = d.scale_long_ms;
                self.scale_auto = d.scale_auto;
                self.scale_amount = d.scale_amount;
                self.float_enabled = d.float_enabled;
                self.float_auto = d.float_auto;
                self.float_amount = d.float_amount;
                self.float_duration_ms = d.float_duration_ms;
            }
            EffectGroup::Space => {
                self.d3_enabled = d.d3_enabled;
                self.d3_auto = d.d3_auto;
                self.d3_x_deg = d.d3_x_deg;
                self.d3_y_deg = d.d3_y_deg;
                self.d3_z_deg = d.d3_z_deg;
                self.d3_depth = d.d3_depth;
            }
            EffectGroup::Scroll => {
                self.scroll_easing = d.scroll_easing;
                self.scroll_duration_ms = d.scroll_duration_ms;
                self.scroll_top_duration_ms = d.scroll_top_duration_ms;
                self.scroll_bottom_duration_ms = d.scroll_bottom_duration_ms;
                self.scroll_top_delay_ms = d.scroll_top_delay_ms;
                self.scroll_bottom_delay_ms = d.scroll_bottom_delay_ms;
            }
        }
    }

    pub fn group_is_default(&self, group: EffectGroup) -> bool {
        let mut probe = self.clone();
        probe.reset_group(group);
        probe == *self
    }
}

/// 缓动曲线求值：t 与返回值通常位于 0..1，Overshoot 在接近结尾处允许克制的过冲。
pub fn scroll_ease(kind: ScrollEasing, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if matches!(kind, ScrollEasing::Spring | ScrollEasing::Linear) || t <= 0.0 {
        return t;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let Some((x1, y1, x2, y2)) = kind.bezier() else {
        return t;
    };
    cubic_bezier(x1, y1, x2, y2, t)
}

/// 三次贝塞尔缓动：先用牛顿迭代求出 x(u)=t 的参数 u，失败时退回二分，再返回 y(u)。
/// 这样曲线是真正连续的 S 形或减速形，不会像分段幂函数那样出现速度突变。
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let coord = |u: f32, a1: f32, a2: f32| -> f32 {
        let v = 1.0 - u;
        3.0 * v * v * u * a1 + 3.0 * v * u * u * a2 + u * u * u
    };
    let sample_x = |u: f32| coord(u, x1, x2);
    let sample_dx = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * x1 + 6.0 * v * u * (x2 - x1) + 3.0 * u * u * (1.0 - x2)
    };
    let mut u = t;
    for _ in 0..8 {
        let err = sample_x(u) - t;
        if err.abs() < 1e-5 {
            break;
        }
        let d = sample_dx(u);
        if d.abs() < 1e-5 {
            break;
        }
        u -= err / d;
        if !(0.0..=1.0).contains(&u) {
            break;
        }
    }
    if !(0.0..=1.0).contains(&u) || (sample_x(u) - t).abs() > 1e-3 {
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..24 {
            let mid = (lo + hi) * 0.5;
            if sample_x(mid) < t {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        u = (lo + hi) * 0.5;
    }
    coord(u, y1, y2)
}
/// 当前行呼吸缩放倍率。`intensity` 0~200（%），最大 ±6%。
pub fn breath_scale(time_secs: f32, intensity: f32) -> f32 {
    let amp = (intensity.clamp(0.0, 200.0) / 100.0) * 0.03;
    if amp <= 0.0 {
        return 1.0;
    }
    1.0 + amp * (time_secs * std::f32::consts::TAU / 3.2).sin()
}

/// 非当前行的目标模糊强度：紧邻行轻虚、越远越糊，用 smoothstep 平滑过渡。
pub fn blur_at_distance(strength: f32, distance: f32) -> f32 {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.0 {
        return 0.0;
    }
    let x = (distance.max(0.0) / 3.0).min(1.0);
    let smooth = x * x * (3.0 - 2.0 * x);
    s * (0.10 + 0.90 * smooth)
}

/// 长音节缩放包络：`progress` 为当前音节内进度 0~1。
/// 返回 0~1 的缩放强度：在约 38% 处达到峰值（快速非线性变大），随后平滑回落，
/// 不在峰值停留；峰值位置由音节进度决定，因此动画节奏自动跟随当前字的时长。
pub fn scale_pulse(progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    if p <= 0.0 || p >= 1.0 {
        return 0.0;
    }
    let peak = (std::f32::consts::PI * p.powf(0.72)).sin().clamp(0.0, 1.0);
    peak.powf(1.25)
}

/// 浮动动画垂直偏移（像素）。`amp_px` 是幅度，`duration_ms` 是一个周期。
pub fn float_offset_px(time_secs: f32, line_index: usize, amp_px: f32, duration_ms: f32) -> f32 {
    if amp_px <= 0.0 || duration_ms <= 1.0 {
        return 0.0;
    }
    let phase = time_secs * 1000.0 / duration_ms * std::f32::consts::TAU + line_index as f32 * 0.7;
    phase.sin() * amp_px
}

/// 浮动幅度：自动档按到播放行的距离略增，手动档按 0~16 映射到像素。
pub fn float_amplitude_px(auto: bool, amount: f32, distance: f32) -> f32 {
    if auto {
        (3.0 + distance.min(3.0)) * 1.2
    } else {
        amount.clamp(0.0, 16.0) * 0.38
    }
}

/// 3D 透视投影：对相对播放行的二维偏移做 X/Y/Z 倾斜与深度透视，返回新的偏移。
/// 角度单位为度，`depth` 为 100~1000 的透视深度（越小透视越强）。
pub fn project_3d(dx: f32, dy: f32, x_deg: f32, y_deg: f32, z_deg: f32, depth: f32) -> (f32, f32) {
    let xr = x_deg.clamp(-90.0, 90.0).to_radians();
    let yr = y_deg.clamp(-90.0, 90.0).to_radians();
    let zr = z_deg.clamp(-90.0, 90.0).to_radians();
    let (sx, cx) = xr.sin_cos();
    let (sy, cy) = yr.sin_cos();
    let (sz, cz) = zr.sin_cos();
    // 绕 X 轴俯仰：纵向位移部分转入深度。
    let dy_pitch = dy * cx;
    let z_pitch = dy * sx;
    // 绕 Y 轴偏航：视觉上用纵向位移做轻微横向剪切，同时让横向/纵向位移都进入深度，
    // 这样竖排歌词（列间距在 X 方向）也能表现偏航透视。
    let dx1 = dx + dy * sy * 0.45;
    let z_yaw = z_pitch * cy - dy * sy * 0.35 - dx * sy * 0.6;
    // 绕 Z 轴翻滚：在屏幕平面内旋转（文字自身不做字形旋转）。
    let dx2 = dx1 * cz - dy_pitch * sz;
    let dy2 = dx1 * sz + dy_pitch * cz;
    let d = depth.clamp(100.0, 1000.0);
    let persp = (d / (d + z_yaw * 1.6)).clamp(0.55, 1.7);
    (dx2 * persp, dy2 * persp)
}

/// 当前音节的缩放倍率：`duration_ms` 是当前音节时长，`threshold_ms` 是长音节阈值。
pub fn scale_target(
    enabled: bool,
    auto: bool,
    amount_pct: f32,
    threshold_ms: f32,
    duration_ms: Option<f32>,
) -> f32 {
    if !enabled {
        return 1.0;
    }
    let Some(dur) = duration_ms else {
        return 1.0;
    };
    let threshold = threshold_ms.max(0.0);
    if threshold > 0.0 && dur + 0.5 < threshold {
        return 1.0;
    }
    if auto {
        let excess = ((dur - threshold) / 1000.0).clamp(0.0, 1.0);
        // 默认约 112%~130%，长拖音更明显。
        ((112.0 + 18.0 * excess) / 100.0).clamp(1.0, 1.5)
    } else {
        (amount_pct.clamp(100.0, 200.0) / 100.0).max(1.0)
    }
}

/// 当前行辉光强度（0~16）。返回 0 表示本帧不发光。
pub fn glow_effective_amount(
    enabled: bool,
    auto: bool,
    manual_amount: f32,
    scope: EffectScope,
    duration_ms: Option<f32>,
    threshold_ms: f32,
    line_progress: f32,
) -> f32 {
    if !enabled {
        return 0.0;
    }
    match scope {
        EffectScope::LongDurationSyllable => {
            let Some(dur) = duration_ms else {
                return 0.0;
            };
            let threshold = threshold_ms.max(0.0);
            if threshold > 0.0 && dur + 0.5 < threshold {
                return 0.0;
            }
            if auto {
                let excess = ((dur - threshold) / 1200.0).clamp(0.0, 1.0);
                5.0 + 7.0 * excess
            } else {
                manual_amount.clamp(0.0, 16.0)
            }
        }
        EffectScope::LineStartToCurrentChar => {
            if auto {
                5.0 + 6.0 * line_progress.clamp(0.0, 1.0)
            } else {
                manual_amount.clamp(0.0, 16.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_group_only_touches_its_own_fields() {
        let mut c = LyricEffectConfig::default();
        c.word_by_word_mode = WordByWordMode::Never;
        c.blur_enabled = true;
        c.blur_strength = 0.9;
        c.shadow_enabled = false;
        c.shadow_amount = 31;
        c.scale_enabled = true;
        c.scale_amount = 160;
        c.d3_enabled = true;
        c.d3_depth = 300;
        c.scroll_easing = ScrollEasing::Smooth;
        c.scroll_duration_ms = 800;
        let all_changed = c.clone();

        c.reset_group(EffectGroup::Depth);
        assert!(c.group_is_default(EffectGroup::Depth));
        assert!(!c.blur_enabled);
        assert!((c.blur_strength - LyricEffectConfig::default().blur_strength).abs() < 1e-6);
        // 其它分组不受影响
        assert_eq!(c.word_by_word_mode, WordByWordMode::Never);
        assert_eq!(c.shadow_amount, 31);
        assert_eq!(c.d3_depth, 300);

        let mut rest = all_changed;
        for g in EffectGroup::ALL {
            rest.reset_group(g);
            assert!(rest.group_is_default(g));
        }
        assert_eq!(rest, LyricEffectConfig::default());
    }

    #[test]
    fn scroll_easing_curves_are_smooth_and_bounded() {
        for kind in ScrollEasing::ALL {
            assert!((scroll_ease(kind, 0.0) - 0.0).abs() < 1e-5, "{kind:?} t=0");
            assert!((scroll_ease(kind, 1.0) - 1.0).abs() < 1e-5, "{kind:?} t=1");
            let mut prev = 0.0_f32;
            for step in 1..=20 {
                let y = scroll_ease(kind, step as f32 / 20.0);
                assert!(y.is_finite(), "{kind:?} 非有限值: {y}");
                if kind != ScrollEasing::Overshoot {
                    assert!(y + 1e-4 >= prev, "{kind:?} 曲线不单调: {prev} -> {y}");
                }
                prev = y;
            }
            // 除线性/微弹外，两端速度都应比中间慢或至少平滑过渡；
            // 微弹在后段允许克制的过冲（由下方 peak 断言约束）。
            let mid = scroll_ease(kind, 0.5);
            let upper = if kind == ScrollEasing::Overshoot {
                1.1
            } else {
                1.0
            };
            assert!(mid > 0.0 && mid < upper, "{kind:?} 中点越界: {mid}");
        }
        assert!((scroll_ease(ScrollEasing::Linear, 0.25) - 0.25).abs() < 1e-6);
        // 对称缓动在中点应为 0.5；减速型预设中点应高于 0.5（先快后慢）。
        assert!((scroll_ease(ScrollEasing::Smooth, 0.5) - 0.5).abs() < 1e-3);
        assert!(scroll_ease(ScrollEasing::Soft, 0.5) > 0.5);
        // 微弹应在后段出现克制的过冲，但不能失控。
        let peak = (1..=40)
            .map(|i| scroll_ease(ScrollEasing::Overshoot, i as f32 / 40.0))
            .fold(0.0_f32, f32::max);
        assert!(peak > 1.02 && peak < 1.2, "微弹过冲幅度异常: {peak}");
    }

    #[test]
    fn scale_pulse_is_a_short_skewed_bell() {
        assert_eq!(scale_pulse(0.0), 0.0);
        assert_eq!(scale_pulse(1.0), 0.0);
        let mut peak = 0.0_f32;
        let mut peak_t = 0.0_f32;
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let v = scale_pulse(t);
            assert!((0.0..=1.0).contains(&v), "缩放包络越界: {v}");
            if v > peak {
                peak = v;
                peak_t = t;
            }
        }
        assert!(peak > 0.995, "包络峰值应接近 1: {peak}");
        assert!(
            (0.30..0.48).contains(&peak_t),
            "峰值应在前中段快速到达: {peak_t}"
        );
        // 峰值之后应持续回落、不在顶部停留。
        assert!(scale_pulse(peak_t + 0.15) < 0.92);
        assert!(scale_pulse(peak_t + 0.35) < 0.55);
        assert!(scale_pulse(0.98) < 0.05);
    }

    #[test]
    fn breath_and_blur_are_bounded() {
        for t in [0.0_f32, 0.37, 1.2, 3.1] {
            let s = breath_scale(t, 80.0);
            assert!((0.97..=1.03).contains(&s), "呼吸缩放越界: {s}");
            let s2 = breath_scale(t, 200.0);
            assert!((0.94..=1.06).contains(&s2), "最大呼吸缩放越界: {s2}");
        }
        assert_eq!(breath_scale(1.0, 0.0), 1.0);
        assert_eq!(blur_at_distance(0.0, 2.0), 0.0);
        assert!(blur_at_distance(1.0, 2.0) > blur_at_distance(1.0, 0.5));
        assert!(blur_at_distance(1.0, 2.0) <= 1.0);
    }

    #[test]
    fn float_and_3d_transforms_are_stable() {
        for t in [0.0_f32, 0.4, 1.7, 9.9] {
            let y = float_offset_px(t, 2, 4.0, 450.0);
            assert!(y.abs() <= 4.001);
        }
        assert_eq!(float_offset_px(1.0, 0, 4.0, 0.0), 0.0);
        let (dx, dy) = project_3d(0.0, 10.0, 0.0, 0.0, 0.0, 800.0);
        assert_eq!((dx, dy), (0.0, 10.0));
        let (dx, dy) = project_3d(0.0, 100.0, 20.0, 0.0, 0.0, 800.0);
        assert!(dx.abs() + dy.abs() > 0.0);
        assert!(dx.is_finite() && dy.is_finite());
    }

    #[test]
    fn scale_and_glow_respect_threshold_and_auto() {
        assert_eq!(scale_target(false, true, 150.0, 700.0, Some(900.0)), 1.0);
        // 未达到长音节阈值：不缩放
        assert_eq!(scale_target(true, true, 150.0, 700.0, Some(300.0)), 1.0);
        let long = scale_target(true, true, 150.0, 700.0, Some(1200.0));
        assert!(long > 1.1 && long < 1.3, "自动长音节缩放: {long}");
        assert!((scale_target(true, false, 140.0, 0.0, Some(100.0)) - 1.4).abs() < 1e-6);

        assert_eq!(
            glow_effective_amount(
                true,
                true,
                8.0,
                EffectScope::LongDurationSyllable,
                Some(300.0),
                700.0,
                0.5
            ),
            0.0
        );
        let g = glow_effective_amount(
            true,
            true,
            8.0,
            EffectScope::LongDurationSyllable,
            Some(1200.0),
            700.0,
            0.5,
        );
        assert!(g > 0.0 && g <= 16.0);
        let line = glow_effective_amount(
            true,
            true,
            8.0,
            EffectScope::LineStartToCurrentChar,
            None,
            700.0,
            1.0,
        );
        assert!(line > 5.0);
        assert_eq!(
            glow_effective_amount(
                false,
                false,
                8.0,
                EffectScope::LineStartToCurrentChar,
                None,
                700.0,
                1.0
            ),
            0.0
        );
    }
}
