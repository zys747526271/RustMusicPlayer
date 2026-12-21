//! 视觉主题：配色、全局样式与基础绘制工具。
//!
//! 颜色、圆角、间距全部集中在此，UI 代码只引用语义化字段（`p.card` / `p.text_muted`），
//! 避免散落的魔法色值。强调色由用户切换，通过 `AccentTheme` 传递；
//! 明暗由 `ThemeMode` 决定（`auto` 按本地时钟实时切换），通过 `Palette` 传递。

use crate::fonts;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke, pos2, vec2};

/// 全局统一圆角：卡片、播放栏、预选框、搜索框、菜单、控件底色共用同一弧度。
/// 窗口圆角也以此为准（egui 绘制层精确匹配；系统 DWM 层只能取预设档，见 wnd.rs）。
pub const RADIUS: f32 = 16.0;
/// 内容卡片圆角（统一到 RADIUS）
pub const RADIUS_CARD: f32 = RADIUS;
/// 普通控件圆角（统一到 RADIUS）
pub const RADIUS_CTRL: f32 = RADIUS;
/// 小标签 / 图标底色圆角（统一到 RADIUS）
pub const RADIUS_SM: f32 = RADIUS;
/// 播放条圆角（统一到 RADIUS）
pub const RADIUS_BAR: f32 = RADIUS;

/// 强调色方案（UI-008）。索引与配置中的字符串一一对应。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentTheme {
    /// 珊瑚红（默认）
    Red,
    /// 深海蓝
    Blue,
    /// 青竹绿
    Green,
    /// 紫罗兰
    Purple,
    /// 琥珀橙（UI-124）
    Orange,
    /// 青碧色（UI-124）
    Cyan,
}

impl AccentTheme {
    pub const ALL: [AccentTheme; 6] = [
        AccentTheme::Red,
        AccentTheme::Blue,
        AccentTheme::Green,
        AccentTheme::Purple,
        AccentTheme::Orange,
        AccentTheme::Cyan,
    ];

    pub fn parse(value: &str) -> Self {
        match value {
            "blue" => Self::Blue,
            "green" => Self::Green,
            "purple" => Self::Purple,
            "orange" => Self::Orange,
            "cyan" => Self::Cyan,
            _ => Self::Red,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Purple => "purple",
            Self::Orange => "orange",
            Self::Cyan => "cyan",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Red => "珊瑚红",
            Self::Blue => "深海蓝",
            Self::Green => "青竹绿",
            Self::Purple => "紫罗兰",
            Self::Orange => "琥珀橙",
            Self::Cyan => "青碧色",
        }
    }

    /// 主强调色
    pub fn accent(self) -> Color32 {
        match self {
            Self::Red => Color32::from_rgb(255, 93, 110),
            Self::Blue => Color32::from_rgb(76, 159, 255),
            Self::Green => Color32::from_rgb(52, 201, 160),
            Self::Purple => Color32::from_rgb(169, 139, 255),
            Self::Orange => Color32::from_rgb(255, 159, 67),
            Self::Cyan => Color32::from_rgb(56, 210, 224),
        }
    }

    /// 强调色的半透明版本（选中行背景、光晕）
    pub fn accent_alpha(self, alpha: u8) -> Color32 {
        let c = self.accent();
        Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
    }
}

/// 明暗主题设置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    /// 按本地时间自动：19:00 ~ 06:59 为夜间
    Auto,
    Light,
    Dark,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [ThemeMode::Auto, ThemeMode::Light, ThemeMode::Dark];

    pub fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "auto" => Self::Auto,
            _ => Self::Dark,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "跟随时间",
            Self::Light => "白天",
            Self::Dark => "夜晚",
        }
    }
}

/// 纯函数：给定本地小时，判断是否应使用深色（19 点到次日 7 点）。
pub fn is_dark_hour(hour: u32) -> bool {
    !(7..19).contains(&hour)
}

/// 解析当前应使用的明暗。`auto` 每次调用都读取本地时间，
/// 因此跨过昼夜分界那几分钟内界面会实时切换。
pub fn resolve_dark(mode: ThemeMode) -> bool {
    match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::Auto => {
            use chrono::Timelike;
            // 调试构建允许用 MP_FAKE_HOUR 指定小时，便于验证跨昼夜自动切换
            #[cfg(debug_assertions)]
            if let Ok(raw) = std::env::var("MP_FAKE_HOUR")
                && let Ok(hour) = raw.parse::<u32>()
            {
                return is_dark_hour(hour % 24);
            }
            is_dark_hour(chrono::Local::now().hour())
        }
    }
}

/// 中性色板（不随强调色变化）。字段按用途命名，明暗两套结构完全一致。
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    /// 是否深色（决定叠色方向）
    pub dark: bool,
    /// 最底层背景（窗口/内容区）
    pub bg: Color32,
    /// 内容区背景（略深于侧栏，让卡片浮起）
    pub content: Color32,
    /// 左侧导航
    pub nav: Color32,
    /// 底部播放条
    pub panel: Color32,
    /// 卡片/悬浮控件底
    pub card: Color32,
    pub card_hover: Color32,
    pub card_active: Color32,
    /// 滑杆轨道
    pub track: Color32,
    /// 分隔线（需要极克制地使用时才用；优先用层级而不是线）
    pub divider: Color32,
    /// 极淡描边：浅色下替代硬边，透出一点点结构
    pub hairline: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    pub text_dim: Color32,
    /// 投影底色
    pub shadow: Color32,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Color32::from_rgb(11, 12, 16),
            content: Color32::from_rgb(17, 19, 24),
            nav: Color32::from_rgb(14, 15, 20),
            panel: Color32::from_rgb(21, 23, 29),
            card: Color32::from_rgb(26, 29, 36),
            card_hover: Color32::from_rgb(34, 38, 47),
            card_active: Color32::from_rgb(43, 48, 59),
            track: Color32::from_rgb(52, 57, 69),
            divider: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
            hairline: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            text: Color32::from_rgb(238, 240, 245),
            text_muted: Color32::from_rgb(152, 158, 172),
            text_dim: Color32::from_rgb(104, 110, 124),
            shadow: Color32::from_rgb(0, 0, 0),
        }
    }

    /// 浅色：整体往中性灰白靠，卡片与背景只差一点点，
    /// 靠圆角与柔和投影分层，而不是靠深色描边（那样会显得很突兀）。
    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Color32::from_rgb(240, 242, 247),
            content: Color32::from_rgb(252, 253, 255),
            nav: Color32::from_rgb(247, 248, 252),
            panel: Color32::from_rgb(253, 254, 255),
            card: Color32::from_rgb(244, 246, 251),
            card_hover: Color32::from_rgb(237, 240, 247),
            card_active: Color32::from_rgb(228, 233, 242),
            track: Color32::from_rgb(213, 218, 229),
            divider: Color32::from_rgba_unmultiplied(24, 30, 46, 10),
            hairline: Color32::from_rgba_unmultiplied(24, 30, 46, 12),
            text: Color32::from_rgb(28, 31, 39),
            text_muted: Color32::from_rgb(104, 111, 128),
            text_dim: Color32::from_rgb(146, 153, 168),
            shadow: Color32::from_rgb(88, 96, 116),
        }
    }

    /// 明暗之间插值（切换主题时做 0.25s 过渡，避免闪白/闪黑）。
    pub fn lerp(a: Self, b: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let f = |x: Color32, y: Color32| mix(x, y, t);
        Self {
            dark: if t > 0.5 { b.dark } else { a.dark },
            bg: f(a.bg, b.bg),
            content: f(a.content, b.content),
            nav: f(a.nav, b.nav),
            panel: f(a.panel, b.panel),
            card: f(a.card, b.card),
            card_hover: f(a.card_hover, b.card_hover),
            card_active: f(a.card_active, b.card_active),
            track: f(a.track, b.track),
            divider: f(a.divider, b.divider),
            hairline: f(a.hairline, b.hairline),
            text: f(a.text, b.text),
            text_muted: f(a.text_muted, b.text_muted),
            text_dim: f(a.text_dim, b.text_dim),
            shadow: f(a.shadow, b.shadow),
        }
    }

    /// 悬停时覆盖的极淡叠色（用于列表行、导航项）
    pub fn hover_wash(&self) -> Color32 {
        if self.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 12)
        } else {
            Color32::from_rgba_unmultiplied(15, 20, 35, 10)
        }
    }

    /// 选中但非激活的叠色
    pub fn select_wash(&self) -> Color32 {
        if self.dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 20)
        } else {
            Color32::from_rgba_unmultiplied(15, 20, 35, 16)
        }
    }
}

/// 按窗口尺寸自适应 UI 缩放（字体与布局一起放大/缩小），由设置项控制。
///
/// 关闭时把 zoom 复位为 1.0，界面字体与布局保持固定尺寸，不再随窗口变化。
/// 开启时用「当前逻辑尺寸 × 当前 zoom」还原出 zoom=1 时的窗口尺寸，避免缩放后再按缩小了的
/// 逻辑尺寸反算导致来回抖动。基准为 1240×800，限制在 0.82~1.65 之间。
pub fn apply_viewport_scale(ctx: &egui::Context, enabled: bool) {
    if !enabled {
        if (ctx.zoom_factor() - 1.0).abs() > 0.001 {
            ctx.set_zoom_factor(1.0);
        }
        return;
    }
    let zoom = ctx.zoom_factor().max(0.01);
    let rect = ctx.viewport_rect();
    let base_w = rect.width() * zoom;
    let base_h = rect.height() * zoom;
    if base_w < 200.0 || base_h < 160.0 {
        return;
    }
    let scale = (base_w / 1240.0).min(base_h / 800.0).clamp(0.82, 1.65);
    // 稳态下目标缩放不变，避免每帧写入缩放值触发样式失效。
    if (zoom - scale).abs() > 0.001 {
        ctx.set_zoom_factor(scale);
    }
}

/// 应用全局样式。每帧调用，保证强调色与明暗切换即时生效。
pub fn apply_global_style(ctx: &egui::Context, accent: AccentTheme, p: Palette) {
    let a = accent.accent();

    let mut visuals = if p.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = p.dark;
    visuals.panel_fill = p.nav;
    visuals.window_fill = p.card;
    visuals.extreme_bg_color = p.bg;
    visuals.faint_bg_color = p.card;
    visuals.text_edit_bg_color = Some(p.card);
    visuals.weak_text_color = Some(p.text_muted);
    visuals.hyperlink_color = a;
    visuals.selection.bg_fill = accent.accent_alpha(if p.dark { 90 } else { 60 });
    visuals.selection.stroke = Stroke::new(1.0, a);
    visuals.warn_fg_color = Color32::from_rgb(255, 178, 92);
    visuals.error_fg_color = Color32::from_rgb(240, 90, 105);
    visuals.window_corner_radius = egui::CornerRadius::same(RADIUS as u8);
    visuals.menu_corner_radius = egui::CornerRadius::same(RADIUS as u8);

    let widget = |bg: Color32, fg: Color32, radius: u8| egui::style::WidgetVisuals {
        bg_fill: bg,
        weak_bg_fill: bg,
        bg_stroke: Stroke::NONE,
        corner_radius: egui::CornerRadius::same(radius),
        fg_stroke: Stroke::new(1.0, fg),
        expansion: 0.0,
    };
    visuals.widgets.noninteractive = widget(p.card, p.text_muted, RADIUS as u8);
    // 原生 ui.button 走 weak_bg_fill：给它一个常驻浅底色（仿 Apple 的 secondary 按钮），
    // 明暗主题都由 Palette 派生，避免浅色下按钮底色≈白卡片而"看不出是按钮"。
    // bg_fill 仍用原值，供 checkbox / slider 等需要实底的控件使用。
    visuals.widgets.inactive = egui::style::WidgetVisuals {
        weak_bg_fill: button_fill(p),
        bg_fill: p.card,
        ..widget(p.card, p.text, RADIUS as u8)
    };
    visuals.widgets.hovered = egui::style::WidgetVisuals {
        weak_bg_fill: button_fill_hover(p, a),
        bg_fill: p.card_hover,
        ..widget(p.card_hover, p.text, RADIUS as u8)
    };
    visuals.widgets.active = egui::style::WidgetVisuals {
        weak_bg_fill: button_fill_active(p, a),
        bg_fill: p.card_active,
        ..widget(p.card_active, a, RADIUS as u8)
    };
    visuals.widgets.open = widget(p.card_active, p.text, RADIUS as u8);

    let theme = if p.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    let mut style = (*ctx.style_of(theme)).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.interact_size = egui::vec2(30.0, 28.0);
    style.spacing.slider_width = 150.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.animation_time = 0.14;
    style.text_styles = [
        (egui::TextStyle::Heading, fonts::font(19.0, true)),
        (egui::TextStyle::Body, fonts::font(13.0, false)),
        (egui::TextStyle::Button, fonts::font(12.5, false)),
        (egui::TextStyle::Small, fonts::font(11.0, false)),
        (egui::TextStyle::Monospace, egui::FontId::monospace(12.0)),
    ]
    .into();
    ctx.set_style_of(theme, style);
    // 两套样式都换成同一份，避免系统主题变化时回退到默认配色
    if p.dark {
        ctx.set_style_of(egui::Theme::Light, ctx.style_of(egui::Theme::Dark));
    } else {
        ctx.set_style_of(egui::Theme::Dark, ctx.style_of(egui::Theme::Light));
    }
}

/// 普通文本
pub fn rich(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text).size(size).color(color)
}

/// 粗体文本（标题、表头、当前曲目名）
pub fn bold_text(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    egui::RichText::new(text)
        .size(size)
        .family(fonts::family(true))
        .color(color)
}

/// 加粗标题文本（历史命名，内部走真正的粗体字族）
pub fn heading(text: impl Into<String>, size: f32, color: Color32) -> egui::RichText {
    bold_text(text, size, color)
}

pub fn mix(base: Color32, target: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (base.r() as f32 + (target.r() as f32 - base.r() as f32) * t) as u8,
        (base.g() as f32 + (target.g() as f32 - base.g() as f32) * t) as u8,
        (base.b() as f32 + (target.b() as f32 - base.b() as f32) * t) as u8,
        (base.a() as f32 + (target.a() as f32 - base.a() as f32) * t) as u8,
    )
}

/// 按钮的常驻浅底色（仿 Apple 的 secondary button：柔和、有一点点分层但不过分）。
///
/// 浅色主题下比卡片略深、靠近 `card_active`，让按钮从近白的卡片里浮出来；
/// 深色主题下比卡片略亮、靠近 `track`，同样能看出是一枚可点击的控件。
/// 明暗两套都由传入的 `Palette` 决定，随主题切换自动适配。
pub fn button_fill(p: Palette) -> Color32 {
    // 取卡片与激活态之间的中间灰：比卡片深一档、比选中态浅一档，
    // 既能让按钮从近白的卡片里浮出来，又不会和分段控件的选中色撞色。
    mix(p.card, p.card_active, 0.55)
}

/// 按钮 hover 态底色：到 `card_active`，再往强调色方向偏一点点。
pub fn button_fill_hover(p: Palette, accent: Color32) -> Color32 {
    mix(
        mix(p.card, p.card_active, 0.85),
        accent,
        if p.dark { 0.10 } else { 0.08 },
    )
}

/// 按钮按下态底色：比 hover 更深一档。
pub fn button_fill_active(p: Palette, accent: Color32) -> Color32 {
    mix(p.card_active, accent, if p.dark { 0.18 } else { 0.14 })
}

/// 解析 `#rrggbb` / `rrggbb` 为颜色；无效时返回 None。
pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#').trim_start_matches("0x");
    // 先验证全 ASCII 再切片：6 字节但含多字节字符时 &s[0..2] 会越界 panic。
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

/// 颜色转 `#rrggbb` 字符串（配置/调色盘用）。
pub fn to_hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

/// RGB -> HSL，返回 [h(0..1), s(0..1), l(0..1)]。
fn rgb_to_hsl(c: Color32) -> [f32; 3] {
    let r = c.r() as f32 / 255.0;
    let g = c.g() as f32 / 255.0;
    let b = c.b() as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < f32::EPSILON {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) / 6.0
    } else if (max - g).abs() < f32::EPSILON {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    [h, s, l]
}

/// HSL -> RGB（h/s/l 均在 0..1）。
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> Color32 {
    let h = h.rem_euclid(1.0);
    if s <= f32::EPSILON {
        let v = (l.clamp(0.0, 1.0) * 255.0) as u8;
        return Color32::from_rgb(v, v, v);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f32| {
        let t = if t < 0.0 {
            t + 1.0
        } else if t > 1.0 {
            t - 1.0
        } else {
            t
        };
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v.clamp(0.0, 1.0) * 255.0) as u8
    };
    Color32::from_rgb(channel(h + 1.0 / 3.0), channel(h), channel(h - 1.0 / 3.0))
}

/// 自动扫色：以封面极光主色的色相为基础，生成相对底色明显得多的高饱和颜色。
/// `dark` 为深色主题——深色背景提亮，浅色背景压暗，保证与歌词底色有足够对比。
pub fn auto_sing_color(seed: Color32, dark: bool) -> Color32 {
    let [h, s, _] = rgb_to_hsl(seed);
    // 极光色可能偏灰（s 很低），强行拉到鲜明区间；色相保留以呼应背景。
    let sat = s.clamp(0.0, 1.0).max(0.68) * 0.34 + 0.62; // 0.62 ~ 0.96
    let light = if dark { 0.60 } else { 0.44 };
    hsl_to_rgb(h, sat.min(0.96), light)
}

/// 自动歌词底色：浅色主题用深墨色，深色主题用浅灰白。
/// 浅灰底色在浅色主题的浅色封面背景上几乎看不清，必须按主题取反。
pub fn auto_base_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(205, 211, 224)
    } else {
        Color32::from_rgb(50, 56, 70)
    }
}

/// 把任意歌词底色投影到当前主题下可读的明度区间，保留色相与克制的饱和度。
/// 浅色主题压暗到 L<=0.26，深色主题提亮到 L>=0.80；已是可读明度则保持原样。
pub fn readable_base_color(base: Color32, dark: bool) -> Color32 {
    let [h, s, l] = rgb_to_hsl(base);
    let l = if dark { l.max(0.80) } else { l.min(0.26) };
    hsl_to_rgb(h, s.min(0.30), l)
}

/// 解析歌词底色配置：空 / "auto" → 主题自适应默认；具体色值 → 投影到可读明度。
pub fn resolve_lyric_base(s: &str, dark: bool) -> Color32 {
    let s = s.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("auto") {
        return auto_base_color(dark);
    }
    match parse_hex(s) {
        Some(c) => readable_base_color(c, dark),
        None => auto_base_color(dark),
    }
}

/// 用不透明度系数生成颜色（factor ∈ [0,1]）。
pub fn with_opacity(color: Color32, factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (255.0 * factor.clamp(0.0, 1.0)) as u8,
    )
}

/// 用绝对 alpha 值替换颜色透明度。
pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    // Color32 内部按预乘 alpha 存储，直接取 r()/g()/b() 会拿到预乘后的分量；
    // 先还原成非预乘 RGB 再改透明度，半透明颜色也不会被二次预乘变暗偏色。
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// 歌词样式共享 API（UI-124，历史结构）：早期播放条/播放页共用的精简样式。
/// 播放页已迁移到 [`LyricVisual`]；此结构保留供旧调用方与预览兼容。
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct LyricStyle {
    /// 未唱到的字颜色
    pub base_color: Color32,
    /// 唱到的字颜色（由调用方传入 sing_color，避免循环依赖取色）
    pub sing_color: Color32,
    /// 字号倍率（已钳制到 0.7~1.6）
    pub font_scale: f32,
    /// 当前行是否加粗（历史字段，播放页改用 LyricVisual.weight_index）
    #[allow(dead_code)]
    pub bold: bool,
    /// 非当前行是否模糊
    pub blur_others: bool,
    /// 模糊强度（0~1）
    pub blur_strength: f32,
}

#[allow(dead_code)]
impl LyricStyle {
    /// 从配置聚合样式；`sing_color` 由调用方按当前曲目取色后传入。
    pub fn from_config(config: &crate::config::Config, dark: bool, sing_color: Color32) -> Self {
        Self {
            base_color: resolve_lyric_base(&config.lyric_base_color, dark),
            sing_color,
            font_scale: config.lyric_font_scale.clamp(0.7, 1.6),
            bold: config.lyric_bold,
            blur_others: config.lyric_blur_others,
            blur_strength: config.lyric_blur_strength.clamp(0.0, 1.0),
        }
    }
}

/// 播放页歌词的完整解析样式（对齐 BetterLyrics `LyricsStyleSettings`）。
///
/// 由 [`LyricVisual::resolve`] 从配置 + 主题 + 封面取色一次性解析出所有绘制参数，
/// 绘制层只消费此结构，所见即所得。颜色三模式（自适应彩色 / 自适应灰度 / 自定义）
/// 在此统一解析：
/// - 自适应彩色：以封面极光主色为种子派生
/// - 自适应灰度：跟随主题的明度灰阶（`auto_base_color`）
/// - 自定义：解析配置里的 `#rrggbb`
#[derive(Clone, Debug)]
pub struct LyricVisual {
    /// 非当前行 / 未播底色
    pub base: Color32,
    /// 当前行已播（扫色）
    pub played: Color32,
    /// 当前行未播
    pub unplayed: Color32,
    /// 已播描边色
    pub played_stroke: Color32,
    /// 未播描边色
    pub unplayed_stroke: Color32,
    /// 描边宽度（0~10）
    pub stroke_width: u8,
    /// 字重索引（0~10）
    pub weight_index: usize,
    /// 原文字号（12~256）；动态字号开启时作为基准，关闭时作为绝对像素
    pub font_size: f32,
    /// 动态字号：跟随窗口缩放
    pub dynamic_font: bool,
    /// 已播透明度（0~1）
    pub played_opacity: f32,
    /// 未播透明度（0~1）
    pub unplayed_opacity: f32,
    /// 对齐方式
    pub alignment: crate::core::lyric_style::TextAlign,
    /// 竖排上下对齐方式（顶部 / 居中 / 底部 / 上下交替）
    pub vertical_alignment: crate::core::lyric_style::VerticalAlign,
    /// 排版方向
    pub orientation: crate::core::lyric_style::LayoutOrientation,
    /// 布局模式
    pub layout_mode: crate::core::lyric_style::LayoutMode,
    /// 整体行距倍率（0~2）：只改变行与行之间的距离，不改变字号。
    pub line_spacing: f32,
    /// 行内间距（字间距，points）：BetterLyrics `lineInnerSpacing` 对应 egui 的 extra_letter_spacing。
    pub letter_spacing: f32,
    /// 自动换行：长歌词按歌词区宽度折成多行（横排）；关闭时单行缩放适配。
    pub auto_wrap: bool,
    /// 当前行顶部位置百分比（1~99）
    pub top_offset: u8,
    /// 固定行数
    pub fixed_row_count: u8,
    /// 播放行槽位（1-based）
    pub fixed_row_playing_position: u8,
    /// 歌词效果完整配置（逐字 / 景深 / 光影 / 动效 / 3D / 滚动）
    pub effect: crate::core::lyric_effect::LyricEffectConfig,
    /// 歌词阴影颜色（深色主题纯黑、浅色主题冷灰蓝，避免脏边）
    pub shadow_color: Color32,
    /// 歌词辉光颜色（跟随当前扫色）
    pub glow_color: Color32,
}

impl LyricVisual {
    /// 解析一组字体颜色：三模式 → 具体颜色。
    pub fn resolve_color(
        kind: crate::core::lyric_style::FontColorType,
        custom: &str,
        seed: Color32,
        dark: bool,
        default_auto: Color32,
    ) -> Color32 {
        use crate::core::lyric_style::FontColorType as T;
        match kind {
            T::AdaptiveColored => auto_sing_color(seed, dark),
            T::AdaptiveGrayed => {
                // 灰度：跟随主题的自动底色（已经是明度安全的灰阶）
                let _ = default_auto;
                auto_base_color(dark)
            }
            T::Custom => parse_hex(custom).unwrap_or_else(|| auto_base_color(dark)),
        }
    }

    /// 从配置解析完整视觉样式；`seed` 为当前曲目封面极光主色，`legacy_sing` 为旧字段解析出的扫色。
    pub fn resolve(
        cfg: &crate::config::Config,
        dark: bool,
        seed: Color32,
        legacy_sing: Color32,
    ) -> Self {
        let s = &cfg.lyric_style;
        let auto_gray = auto_base_color(dark);
        let resolve = |kind, custom| Self::resolve_color(kind, custom, seed, dark, auto_gray);
        // 描边色单独解析：BetterLyrics 的描边是主题自适应的柔和轮廓——
        // 深色主题用白色把字从暗背景托起，浅色主题用冷墨灰描边避免白边糊在浅底上。
        // 自定义 / 彩色仍按原语义。
        let resolve_stroke = |kind, custom| match kind {
            crate::core::lyric_style::FontColorType::AdaptiveGrayed => {
                if dark {
                    Color32::from_white_alpha(255)
                } else {
                    Color32::from_rgb(70, 78, 96)
                }
            }
            _ => resolve(kind, custom),
        };

        // 配色融合：新配置组为权威；旧字段仅在「新组仍是默认自定义白」时被视作
        // 旧版用户的选择（兼容历史预设）。这样新 UI 里改颜色/模式后立即生效，
        // 老用户升级后若没动过设置，仍能保留原有的底色/扫色。
        let legacy_sing_raw = cfg.lyric_sing_color.trim();
        let legacy_base_raw = cfg.lyric_base_color.trim();
        let sing_is_legacy_custom = !legacy_sing_raw.is_empty()
            && !legacy_sing_raw.eq_ignore_ascii_case("auto")
            && s.custom_played_fg_color.eq_ignore_ascii_case("#ffffff");
        let base_is_legacy_custom = !legacy_base_raw.is_empty()
            && !legacy_base_raw.eq_ignore_ascii_case("auto")
            && s.custom_bg_color.eq_ignore_ascii_case("#ffffff");

        let played = if sing_is_legacy_custom {
            parse_hex(legacy_sing_raw).unwrap_or(legacy_sing)
        } else {
            resolve(s.played_fg_color_type, &s.custom_played_fg_color)
        };

        let base = if base_is_legacy_custom {
            resolve_lyric_base(legacy_base_raw, dark)
        } else {
            resolve(s.bg_color_type, &s.custom_bg_color)
        };

        let effect = cfg.lyric_effect.clone();
        Self {
            base,
            played,
            unplayed: resolve(s.unplayed_fg_color_type, &s.custom_unplayed_fg_color),
            played_stroke: resolve_stroke(
                s.played_stroke_color_type,
                &s.custom_played_stroke_color,
            ),
            unplayed_stroke: resolve_stroke(
                s.unplayed_stroke_color_type,
                &s.custom_unplayed_stroke_color,
            ),
            stroke_width: s.font_stroke_width,
            weight_index: s.font_weight.index(),
            font_size: s.original_font_size as f32,
            dynamic_font: s.dynamic_font_size,
            played_opacity: s.played_opacity as f32 / 100.0,
            unplayed_opacity: s.unplayed_opacity as f32 / 100.0,
            alignment: s.alignment,
            vertical_alignment: s.vertical_alignment,
            orientation: s.orientation,
            layout_mode: s.layout_mode,
            line_spacing: s.line_overall_spacing.clamp(0.0, 2.0),
            // 行内间距：配置范围 -0.1~2.0，映射到 egui 字间距(points)，0 时不加间距。
            letter_spacing: s.line_inner_spacing,
            auto_wrap: s.auto_wrap,
            top_offset: s.playing_line_top_offset.clamp(1, 99),
            fixed_row_count: s.fixed_row_count.clamp(1, 10),
            fixed_row_playing_position: s.fixed_row_playing_position.clamp(1, 10),
            shadow_color: if dark {
                Color32::from_rgb(0, 0, 0)
            } else {
                Color32::from_rgb(70, 78, 96)
            },
            glow_color: played,
            effect,
        }
    }
}

/// 由标题生成稳定的占位封面色（带主题倾向）。
pub fn cover_color(title: &str, accent: AccentTheme) -> Color32 {
    let hash = title.bytes().fold(0u32, |value, byte| {
        value.wrapping_mul(31).wrapping_add(byte as u32)
    });
    let base = accent.accent();
    let r = (base.r() as u16 + (hash % 70) as u16) / 2;
    let g = (base.g() as u16 + ((hash >> 5) % 70) as u16) / 2;
    let b = (base.b() as u16 + ((hash >> 10) % 70) as u16) / 2;
    Color32::from_rgb(r as u8, g as u8, b as u8)
}

/// 垂直渐变填充（用网格顶点色实现，无外部依赖）。
pub fn vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// 水平渐变填充（跑马灯两端渐隐）。
#[allow(dead_code)]
pub fn horizontal_gradient(painter: &egui::Painter, rect: Rect, left: Color32, right: Color32) {
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.left_top(), left);
    mesh.colored_vertex(rect.right_top(), right);
    mesh.colored_vertex(rect.left_bottom(), left);
    mesh.colored_vertex(rect.right_bottom(), right);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    painter.add(egui::Shape::mesh(mesh));
}

/// 带圆角的水平渐变填充：渐变本身严格贴合圆角轮廓。
/// 用于推荐大卡这类「渐变即卡片底色」的场景——若用 [`horizontal_gradient`]
/// 直接铺矩形，四个直角会盖掉先画的圆角底，导致一张卡没有圆角。
///
/// 实现：以矩形中心为扇心，沿圆角矩形轮廓按每角 4 段采样生成轮廓顶点，
/// 顶点色按 x 在 left→right 间线性插值，再用三角扇填充。
pub fn horizontal_gradient_rounded(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    left: Color32,
    right: Color32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let center = rect.center();
    let mut mesh = egui::epaint::Mesh::default();
    // 扇心（色取中点）
    mesh.colored_vertex(center, mix(left, right, 0.5));
    let color_at = |x: f32| -> Color32 {
        let t = if rect.width() > 0.0 {
            ((x - rect.left()) / rect.width()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        mix(left, right, t)
    };
    // 圆角矩形轮廓：每个角以中心为圆心按 0→90° 采样 5 个点。
    // 顺序：右上 → 右下 → 左下 → 左上（顺时针）。
    let corners = [
        (rect.right() - r, rect.top() + r, -90.0_f32, 0.0_f32),
        (rect.right() - r, rect.bottom() - r, 0.0, 90.0),
        (rect.left() + r, rect.bottom() - r, 90.0, 180.0),
        (rect.left() + r, rect.top() + r, 180.0, 270.0),
    ];
    const SEG: usize = 5;
    let mut rim: Vec<(egui::Pos2, Color32)> = Vec::with_capacity(corners.len() * SEG);
    for (cx, cy, a0, a1) in corners {
        for s in 0..SEG {
            let a = (a0 + (a1 - a0) * (s as f32 / (SEG - 1) as f32)).to_radians();
            let pt = pos2(cx + r * a.cos(), cy + r * a.sin());
            rim.push((pt, color_at(pt.x)));
        }
    }
    let n = rim.len();
    for (pt, color) in rim {
        mesh.colored_vertex(pt, color);
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 带圆角的垂直渐变填充：渐变本身严格贴合圆角轮廓。
/// 占位封面必须用它而不是 [`vertical_gradient`]——后者用直角网格铺满矩形，
/// 会盖掉先画好的圆角底，让「无封面」的占位图变成方块，与有封面的圆角不一致。
/// 实现与 [`horizontal_gradient_rounded`] 相同，只是顶点色按 y 在 top→bottom 间插值。
pub fn vertical_gradient_rounded(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    top: Color32,
    bottom: Color32,
) {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let center = rect.center();
    let mut mesh = egui::epaint::Mesh::default();
    // 扇心（色取垂直中点）
    mesh.colored_vertex(center, mix(top, bottom, 0.5));
    let color_at = |y: f32| -> Color32 {
        let t = if rect.height() > 0.0 {
            ((y - rect.top()) / rect.height()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        mix(top, bottom, t)
    };
    // 圆角矩形轮廓：每个角以圆心按 0→90° 采样 5 个点，顺时针。
    let corners = [
        (rect.right() - r, rect.top() + r, -90.0_f32, 0.0_f32),
        (rect.right() - r, rect.bottom() - r, 0.0, 90.0),
        (rect.left() + r, rect.bottom() - r, 90.0, 180.0),
        (rect.left() + r, rect.top() + r, 180.0, 270.0),
    ];
    const SEG: usize = 5;
    let mut rim: Vec<(egui::Pos2, Color32)> = Vec::with_capacity(corners.len() * SEG);
    for (cx, cy, a0, a1) in corners {
        for s in 0..SEG {
            let a = (a0 + (a1 - a0) * (s as f32 / (SEG - 1) as f32)).to_radians();
            let pt = pos2(cx + r * a.cos(), cy + r * a.sin());
            rim.push((pt, color_at(pt.y)));
        }
    }
    let n = rim.len();
    for (pt, color) in rim {
        mesh.colored_vertex(pt, color);
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 方向性淡出遮罩的可见度（0=完全透明，1=完全清晰）。
/// `fade = [start_x, start_y, end_x, end_y]`，坐标均为 0..1 的封面归一化坐标；
/// 从起点（不透明）沿直线过渡到终点（透明），起点之前保持清晰、终点之后完全透明。
pub fn album_fade_factor(u: f32, v: f32, fade: [f32; 4]) -> f32 {
    let (dx, dy) = (fade[2] - fade[0], fade[3] - fade[1]);
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return 1.0;
    }
    let t = ((u - fade[0]) * dx + (v - fade[1]) * dy) / len2;
    (1.0 - t).clamp(0.0, 1.0)
}

/// 支持任意浮点圆角的柔和投影（供播放页封面使用）。
/// 与 [`soft_shadow`] 的区别：圆角不再受 `u8` 限制，可按封面尺寸算出大圆角。
pub fn soft_shadow_f32(
    painter: &egui::Painter,
    rect: Rect,
    radius: f32,
    spread: f32,
    offset_y: f32,
    color: Color32,
) {
    if spread <= 0.1 || color.a() == 0 {
        return;
    }
    const LAYERS: usize = 12;
    let peak = color.a() as f32;
    for i in (0..LAYERS).rev() {
        let t = i as f32 / (LAYERS - 1) as f32;
        let grow = spread * t;
        // 越外层越淡，叠加后边缘自然过渡
        let alpha = (peak * (1.0 - t) * 0.30) as u8;
        if alpha == 0 {
            continue;
        }
        let layer = rect
            .expand(grow)
            .translate(vec2(0.0, offset_y * (1.0 - t * 0.35)));
        fill_rounded_rect(
            painter,
            layer,
            (radius + grow).min(layer.width().min(layer.height()) * 0.5),
            with_alpha(color, alpha),
        );
    }
}

/// 用三角扇填充任意浮点圆角的矩形（不受 egui `CornerRadius` 的 u8 上限限制）。
fn fill_rounded_rect(painter: &egui::Painter, rect: Rect, radius: f32, color: Color32) {
    let w = rect.width();
    let h = rect.height();
    if w <= 0.5 || h <= 0.5 {
        return;
    }
    let r = radius.clamp(0.0, w.min(h) * 0.5);
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(rect.center(), color);
    let rim = rounded_rect_outline(w, h, r);
    let n = rim.len();
    for &(lx, ly) in &rim {
        mesh.colored_vertex(pos2(rect.left() + lx, rect.top() + ly), color);
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i as u32, 1 + ((i + 1) % n) as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 每个圆角的采样段数：按弧长自适应，大圆角也能保持平滑（避免 24 边形感）。
fn corner_segments(radius: f32) -> usize {
    ((radius * std::f32::consts::FRAC_PI_2 / 2.5).ceil() as usize).clamp(8, 64)
}

/// 圆角矩形轮廓采样（局部坐标，顺时针）。
fn rounded_rect_outline_seg(w: f32, h: f32, r: f32, seg: usize) -> Vec<(f32, f32)> {
    let corners = [
        (r, r, std::f32::consts::PI),
        (w - r, r, 1.5 * std::f32::consts::PI),
        (w - r, h - r, 0.0),
        (r, h - r, 0.5 * std::f32::consts::PI),
    ];
    let mut out = Vec::with_capacity(corners.len() * seg);
    for (cx, cy, a0) in corners {
        for s in 0..seg {
            let a = a0 + 0.5 * std::f32::consts::PI * (s as f32 / (seg - 1) as f32);
            out.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    out
}

fn rounded_rect_outline(w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let seg = corner_segments(r);
    rounded_rect_outline_seg(w, h, r, seg)
}

/// 播放页封面专用绘制：同时承载自定义圆角、投影由调用方另画、淡出遮罩、3D 视差与整体透明度。
///
/// - `texture = Some(id)` 绘制封面纹理；`None` 时用 `placeholder` 的上下渐变色占位。
/// - `radius`：封面局部像素圆角（0 方图，短边一半为圆）。
/// - `fade`：`Some([sx, sy, ex, ey])` 启用方向性透明渐变（归一化坐标）。
/// - `tilt`：`Some((nx, ny))`，取值 -1..1 的鼠标归一化位置，按小角度 3D 旋转 + 透视投影。
/// - `opacity`：整体不透明度 0..1（切歌淡入淡出用）。
#[allow(clippy::too_many_arguments)]
pub fn paint_album_art(
    painter: &egui::Painter,
    rect: Rect,
    texture: Option<egui::TextureId>,
    radius: f32,
    fade: Option<[f32; 4]>,
    tilt: Option<(f32, f32)>,
    opacity: f32,
    placeholder: Option<(Color32, Color32)>,
) {
    let w = rect.width();
    let h = rect.height();
    let opacity = opacity.clamp(0.0, 1.0);
    if w <= 0.5 || h <= 0.5 || opacity <= 0.003 {
        return;
    }
    let hw = w * 0.5;
    let hh = h * 0.5;
    let r = radius.clamp(0.0, w.min(h) * 0.5);
    let fade_on = fade.filter(|f| {
        let (dx, dy) = (f[2] - f[0], f[3] - f[1]);
        dx * dx + dy * dy > 1e-6
    });

    let tilt = tilt.and_then(|(tx, ty)| {
        let tx = tx.clamp(-1.0, 1.0);
        let ty = ty.clamp(-1.0, 1.0);
        if tx.abs() > 0.002 || ty.abs() > 0.002 {
            Some((tx, ty))
        } else {
            None
        }
    });
    let project = |lx: f32, ly: f32| -> Pos2 {
        let Some((tx, ty)) = tilt else {
            return pos2(rect.left() + lx, rect.top() + ly);
        };
        let nx = (lx - hw) / hw;
        let ny = (ly - hh) / hh;
        const MAX_ANGLE: f32 = 0.20;
        let ay = tx * MAX_ANGLE;
        let ax = -ty * MAX_ANGLE;
        let (sy, cy) = ay.sin_cos();
        let (sx, cx) = ax.sin_cos();
        let x1 = nx * cy;
        let z1 = -nx * sy;
        let y2 = ny * cx - z1 * sx;
        let z2 = ny * sx + z1 * cx;
        let scale = 1.0 / (1.0 + z2 * 0.32);
        pos2(
            rect.center().x + x1 * hw * scale,
            rect.center().y + y2 * hh * scale,
        )
    };

    let uv_at = |lx: f32, ly: f32| -> (f32, f32) { (lx / w, ly / h) };
    let alpha_at = |lx: f32, ly: f32, base: f32| -> f32 {
        let (u, v) = uv_at(lx, ly);
        let mask = fade_on.map(|f| album_fade_factor(u, v, f)).unwrap_or(1.0);
        (base * mask).clamp(0.0, 1.0)
    };

    let mut mesh = egui::epaint::Mesh::with_texture(texture.unwrap_or_default());
    let color_for = |lx: f32, ly: f32| -> Color32 {
        let a = alpha_at(lx, ly, opacity);
        if texture.is_some() {
            Color32::from_white_alpha((a * 255.0).round() as u8)
        } else {
            let (top, bottom) = placeholder.unwrap_or((
                Color32::from_rgb(120, 124, 136),
                Color32::from_rgb(60, 64, 74),
            ));
            let base = mix(top, bottom, (ly / h).clamp(0.0, 1.0));
            with_alpha(base, (a * 255.0).round() as u8)
        }
    };

    // 扇心（0 号顶点）
    let c_local = (hw, hh);
    let (cu, cv) = uv_at(c_local.0, c_local.1);
    mesh.vertices.push(egui::epaint::Vertex {
        pos: project(c_local.0, c_local.1),
        uv: Pos2::new(cu, cv),
        color: color_for(c_local.0, c_local.1),
    });
    let seg = corner_segments(r);
    let rim = rounded_rect_outline_seg(w, h, r, seg);
    let n = rim.len();
    for &(lx, ly) in &rim {
        let (u, v) = uv_at(lx, ly);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: project(lx, ly),
            uv: Pos2::new(u, v),
            color: color_for(lx, ly),
        });
    }
    // 外圈 1px 透明羽化环：网格三角形本身没有抗锯齿，靠顶点 alpha 渐变把边缘磨平。
    const FEATHER: f32 = 0.9;
    let outer = rounded_rect_outline_seg(w + 2.0 * FEATHER, h + 2.0 * FEATHER, r + FEATHER, seg);
    let outer_zero = if texture.is_some() {
        Color32::TRANSPARENT
    } else {
        let (top, _) = placeholder.unwrap_or((
            Color32::from_rgb(120, 124, 136),
            Color32::from_rgb(60, 64, 74),
        ));
        with_alpha(top, 0)
    };
    for &(lx, ly) in &outer {
        let ox = lx - FEATHER;
        let oy = ly - FEATHER;
        let (u, v) = uv_at(ox, oy);
        mesh.vertices.push(egui::epaint::Vertex {
            pos: project(ox, oy),
            uv: Pos2::new(u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)),
            color: outer_zero,
        });
    }
    for i in 0..n {
        let cur = 1 + i as u32;
        let next = 1 + ((i + 1) % n) as u32;
        mesh.add_triangle(0, cur, next);
        let out_cur = 1 + n as u32 + i as u32;
        let out_next = 1 + n as u32 + ((i + 1) % n) as u32;
        mesh.add_triangle(cur, out_cur, next);
        mesh.add_triangle(next, out_cur, out_next);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 平滑的径向渐变（三角扇 + 顶点色插值）。
/// 单位圆方向表（cos, sin），按段数缓存。极光与光晕每帧都要建网格，
/// 角度是固定的，预计算后省掉每帧几百次 sin/cos 调用。
fn unit_circle(segments: usize) -> &'static [(f32, f32)] {
    use std::sync::OnceLock;
    static CACHE_28: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    static CACHE_80: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    let table: &[(f32, f32)] = match segments {
        28 => CACHE_28.get_or_init(|| build_unit_circle(28)),
        80 => CACHE_80.get_or_init(|| build_unit_circle(80)),
        // 非预置段数走一次性构建（当前调用点只有 28 / 80）。
        _ => Box::leak(build_unit_circle(segments).into_boxed_slice()),
    };
    table
}

fn build_unit_circle(segments: usize) -> Vec<(f32, f32)> {
    (0..segments)
        .map(|i| {
            let angle = i as f32 / segments as f32 * std::f32::consts::TAU;
            angle.sin_cos()
        })
        .collect()
}

///
/// 早期用几十层半透明同心圆叠加，浅色主题下会因逐图元抖动出现明显颗粒感；
/// 改成顶点色插值后只有两圈顶点，渐变连续、开销更低。
pub fn radial_fill(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32) {
    if radius <= 0.5 || color.a() == 0 {
        return;
    }
    const SEGMENTS: usize = 28;
    let circle = unit_circle(SEGMENTS);
    let mut mesh = egui::epaint::Mesh::default();
    mesh.colored_vertex(center, color);
    let mid_alpha = with_alpha(color, (color.a() as f32 * 0.45) as u8);
    for &(cos, sin) in circle {
        mesh.colored_vertex(center + egui::vec2(cos, sin) * radius * 0.45, mid_alpha);
    }
    let clear = with_alpha(color, 0);
    for &(cos, sin) in circle {
        mesh.colored_vertex(center + egui::vec2(cos, sin) * radius, clear);
    }
    for i in 0..SEGMENTS {
        let next = ((i + 1) % SEGMENTS) as u32;
        let cur = i as u32;
        mesh.add_triangle(0, 1 + cur, 1 + next);
        let inner_cur = 1 + cur;
        let inner_next = 1 + next;
        let outer_cur = 1 + SEGMENTS as u32 + cur;
        let outer_next = 1 + SEGMENTS as u32 + next;
        mesh.add_triangle(inner_cur, outer_cur, inner_next);
        mesh.add_triangle(inner_next, outer_cur, outer_next);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 柔和径向光晕：取平滑径向渐变，外缘完全透明。
pub fn radial_glow(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: Color32) {
    radial_fill(painter, center, radius, color);
}

/// 柔和投影：由外向内叠加多层半透明圆角矩形。
pub fn soft_shadow(painter: &egui::Painter, rect: Rect, corner: u8, spread: f32, color: Color32) {
    const LAYERS: usize = 9;
    // 尊重调用方传入的 alpha（原来写死 46，导致「极淡投影」怎么调都还是一层灰）
    let peak = (color.a() as f32).min(46.0);
    for i in (0..LAYERS).rev() {
        let t = i as f32 / LAYERS as f32;
        let grow = spread * t;
        let alpha = (peak * (1.0 - t)) as u8;
        painter.rect_filled(
            rect.expand(grow)
                .translate(egui::vec2(0.0, 5.0 * (1.0 - t * 0.4))),
            egui::CornerRadius::same((corner as f32 + grow).min(255.0) as u8),
            with_alpha(color, alpha),
        );
    }
}

/// 缓入缓出：切歌极光横向滑行时用，起落都不显突兀。
pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// 横向切换的入场距离（相对区域宽度）。小于 1 让光团在区域边缘内缓缓聚拢，
/// 而不是整屏横扫。
pub const AURORA_TRAVEL_RATIO: f32 = 0.92;

/// 横向切换时两层极光的位移。direction > 0 为下一曲（旧左出、新右进），
/// direction < 0 为上一曲（旧右出、新左进）。返回 (旧层偏移, 新层偏移)。
pub fn slide_offsets(progress: f32, direction: i8, width: f32) -> (f32, f32) {
    let p = ease_in_out(progress);
    let travel = width * AURORA_TRAVEL_RATIO;
    if direction < 0 {
        (travel * p, -travel * (1.0 - p))
    } else {
        (-travel * p, travel * (1.0 - p))
    }
}

/// 极光光团本体：`offset` / `scale` 让整层光团平移或缩放，`alpha_scale` 控制淡入淡出。
// 绘制基元：painter/rect 定位，其余为独立视觉参数；打包成结构体会让两层过渡调用更绕。
#[allow(clippy::too_many_arguments)]
fn aurora_blobs_shifted(
    clip: &egui::Painter,
    rect: Rect,
    colors: &[Color32],
    t: f32,
    intensity: f32,
    dark: bool,
    alpha_scale: f32,
    offset: egui::Vec2,
    scale: f32,
) {
    if colors.is_empty() || alpha_scale <= 0.001 {
        return;
    }
    let count = colors.len();
    let boost = (if dark { 74.0 } else { 58.0 }) * intensity * alpha_scale;
    for (i, color) in colors.iter().enumerate() {
        // CPU 流体近似：两层低频正弦做 domain warp，比单层圆周漂移更像
        // BetterLyrics 的缓慢流体；速度压低，避免切歌后整片光快速跑动。
        let speed = 0.09 + i as f32 * 0.035;
        let phase = t * speed + i as f32 * 2.1;
        let warp =
            0.085 * (phase * 0.37 + i as f32).sin() + 0.055 * (phase * 0.19 + i as f32 * 0.7).cos();
        let sway = 0.30 + 0.10 * (i % 3) as f32;
        let cx = rect.left()
            + rect.width()
                * (0.5 + sway * (phase * 0.62).sin() * (0.55 + 0.45 * (phase * 0.26).cos()) + warp);
        let cy = rect.center().y
            + rect.height()
                * (0.34 * (phase * 0.86 + i as f32).cos()
                    + 0.07 * (phase * 0.23 + i as f32 * 1.3).sin());
        let breath = 0.88 + 0.14 * (t * 0.34 + i as f32 * 1.7).sin();
        let radius = rect.height() * (1.05 + 0.22 * i as f32) * breath * scale;
        radial_fill(
            clip,
            pos2(cx, cy) + offset,
            radius * 1.5,
            with_alpha(*color, boost.min(255.0) as u8),
        );
        let next = colors[(i + 1) % count];
        let mixed = mix(*color, next, 0.5);
        radial_fill(
            clip,
            pos2(
                rect.left() + rect.width() * (0.5 + 0.22 * (phase * 0.5).cos() - warp * 0.6),
                rect.center().y + rect.height() * 0.14 * (phase * 1.1).sin(),
            ) + offset,
            radius * 0.95,
            with_alpha(mixed, (boost * 0.55) as u8),
        );
        // 第三层低频混合光斑让颜色过渡更连续，仍只做一次径向填充。
        radial_fill(
            clip,
            pos2(
                rect.left() + rect.width() * (0.5 + 0.18 * (phase * 0.31).sin() + warp * 0.5),
                rect.center().y - rect.height() * 0.20 * (phase * 0.41 + i as f32).cos(),
            ) + offset,
            radius * 0.72,
            with_alpha(mix(mixed, *color, 0.35), (boost * 0.28) as u8),
        );
    }
}

/// 极光顶/底的柔纱，压暗或提亮以保证前景文字对比度。
fn aurora_veil(clip: &egui::Painter, rect: Rect, dark: bool) {
    let (top, bottom) = if dark {
        (
            Color32::from_rgba_unmultiplied(0, 0, 0, 26),
            Color32::from_rgba_unmultiplied(0, 0, 0, 8),
        )
    } else {
        (
            // 浅色下别用太厚的白纱盖住彩色极光
            Color32::from_rgba_unmultiplied(255, 255, 255, 16),
            Color32::from_rgba_unmultiplied(255, 255, 255, 6),
        )
    };
    vertical_gradient(clip, rect, top, bottom);
}

/// 极光：以封面提取的颜色做缓慢漂移的多层模糊光团。
///
/// `t` 为累计秒数，`intensity` 0~1 控制整体亮度（暂停时渐隐）。
/// 颜色之间按序插值，避免出现「只有一团红」的单色块。
// 绘制基元：painter/rect 定位，其余为视觉参数，逐项传入比配置结构更直观。
#[allow(clippy::too_many_arguments)]
pub fn aurora(
    painter: &egui::Painter,
    rect: Rect,
    corner: u8,
    base: Color32,
    colors: &[Color32],
    t: f32,
    intensity: f32,
    dark: bool,
) {
    if rect.width() < 4.0 || rect.height() < 4.0 || colors.is_empty() {
        return;
    }
    let clip = painter.with_clip_rect(rect);
    clip.rect_filled(rect, corner, base);
    let intensity = intensity.clamp(0.0, 1.0);
    if intensity <= 0.002 {
        return;
    }
    aurora_blobs_shifted(
        &clip,
        rect,
        colors,
        t,
        intensity,
        dark,
        1.0,
        egui::Vec2::ZERO,
        1.0,
    );
    aurora_veil(&clip, rect, dark);
}

/// 切歌极光过渡：`progress` 0→1 时旧配色平滑横移退出，新配色从另一侧滑入。
/// 四面汇聚入口已删除，切歌只保留这一套横移与淡入淡出。
// 绘制基元：painter/rect 定位，其余为过渡参数，逐项传入比配置结构更直观。
#[allow(clippy::too_many_arguments)]
pub fn aurora_transition(
    painter: &egui::Painter,
    rect: Rect,
    corner: u8,
    base: Color32,
    from: &[Color32],
    to: &[Color32],
    t: f32,
    intensity: f32,
    dark: bool,
    progress: f32,
    direction: i8,
) {
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let clip = painter.with_clip_rect(rect);
    clip.rect_filled(rect, corner, base);
    let intensity = intensity.clamp(0.0, 1.0);
    if intensity <= 0.002 {
        return;
    }
    let p = progress.clamp(0.0, 1.0);
    let (old_offset, new_offset) = slide_offsets(p, direction, rect.width());
    aurora_blobs_shifted(
        &clip,
        rect,
        from,
        t,
        intensity,
        dark,
        1.0 - ease_in_out(p),
        egui::vec2(old_offset, 0.0),
        1.0,
    );
    aurora_blobs_shifted(
        &clip,
        rect,
        to,
        t,
        intensity,
        dark,
        ease_in_out(p),
        egui::vec2(new_offset, 0.0),
        1.0,
    );
    aurora_veil(&clip, rect, dark);
}

/// 封面背后的一整圈连续光晕。
///
/// 用单个环形 mesh 做顶点色插值：四边代表色按角度平滑过渡，内缘藏于封面之下、
/// 外缘 alpha 归零，因此看到的是完整的一圈光，而不是几团圆形光斑拼在一起。
pub fn edge_glow(
    painter: &egui::Painter,
    cover: Rect,
    colors: &[Color32; 4],
    t: f32,
    intensity: f32,
    dark: bool,
    audio_pulse: Option<f32>,
) {
    if !cover.is_positive() {
        return;
    }
    let intensity = intensity.clamp(0.0, 1.0);
    // 呼吸曲线：正常模式用更慢的时间正弦（约 20s 一个周期），并做一次
    // smoothstep 让波峰波谷停留更久，观感优雅不急促；音频模式用 UI 层已平滑的脉冲。
    let breathe = match audio_pulse {
        Some(pulse) => pulse.clamp(0.0, 1.0),
        None => {
            let raw = 0.5 + 0.5 * (t * 0.31).sin();
            raw * raw * (3.0 - 2.0 * raw)
        }
    };
    // 幅度明显：外扩从 0.52 到 0.92 倍封面宽，亮度也随之起伏。
    let reach = cover.width() * (0.52 + 0.40 * breathe) * (0.70 + 0.30 * intensity);
    let alpha =
        ((if dark { 172.0 } else { 190.0 }) * intensity * (0.60 + 0.40 * breathe)).min(255.0) as u8;
    if alpha < 2 {
        return;
    }

    const SEGMENTS: usize = 80;
    let center = cover.center();
    let hw = cover.width() * 0.5;
    let hh = cover.height() * 0.5;
    // 环的半径与 alpha：正常呼吸保留贴边高亮环；RMS/FFT 只保留随音频起伏的
    // 外扩光环，不再叠一层恒定亮度的普通光圈。
    let rings = if audio_pulse.is_some() {
        [
            (hw * 0.94, hh * 0.94, 0.0),
            (hw + reach * 0.05, hh + reach * 0.05, 0.42),
            (hw + reach * 0.16, hh + reach * 0.16, 0.86),
            (hw + reach * 0.58, hh + reach * 0.58, 0.38),
            (hw + reach, hh + reach, 0.0),
        ]
    } else {
        [
            (hw * 0.94, hh * 0.94, 0.0),
            (hw + 2.0, hh + 2.0, 0.92),
            (hw + 18.0, hh + 18.0, 0.72),
            (hw + reach * 0.52, hh + reach * 0.52, 0.30),
            (hw + reach, hh + reach, 0.0),
        ]
    };
    // 角度：0=右，PI/2=下，PI=左，3PI/2=上；与四边色顺序 上右下左 对应
    let color_at = |angle: f32| -> Color32 {
        let quarter = angle.rem_euclid(std::f32::consts::TAU) / (std::f32::consts::PI * 0.5);
        let index = quarter as usize % 4;
        let frac = quarter.fract();
        let (from, to) = match index {
            0 => (colors[1], colors[2]),
            1 => (colors[2], colors[3]),
            2 => (colors[3], colors[0]),
            _ => (colors[0], colors[1]),
        };
        // 浅色背景上直接画原色容易和极光融成一片，稍微压暗让彩色圈真的看得见
        let color = mix(from, to, frac);
        if dark {
            color
        } else {
            mix(color, Color32::from_rgb(18, 16, 22), 0.16)
        }
    };

    // 方向与颜色只取决于段号，与圈半径无关：5 圈共用同一份，
    // 把 sin/cos 与 color_at 各从 400 次降到 80 次。
    let circle = unit_circle(SEGMENTS);
    let directions: Vec<(f32, f32, Color32)> = (0..SEGMENTS)
        .map(|i| {
            let (cos, sin) = circle[i];
            let angle = i as f32 / SEGMENTS as f32 * std::f32::consts::TAU;
            (cos, sin, color_at(angle))
        })
        .collect();
    let mut mesh = egui::epaint::Mesh::default();
    for (rx, ry, a) in rings {
        for &(cos, sin, color) in &directions {
            mesh.colored_vertex(
                center + egui::vec2(cos * rx, sin * ry),
                with_alpha(color, (alpha as f32 * a) as u8),
            );
        }
    }
    for ring in 0..rings.len() - 1 {
        for i in 0..SEGMENTS {
            let next = (i + 1) % SEGMENTS;
            let a = (ring * SEGMENTS + i) as u32;
            let b = (ring * SEGMENTS + next) as u32;
            let c = ((ring + 1) * SEGMENTS + i) as u32;
            let d = ((ring + 1) * SEGMENTS + next) as u32;
            mesh.add_triangle(a, c, b);
            mesh.add_triangle(b, c, d);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// 单行省略文本的排版结果（超出宽度截断为 …）。
pub fn elided(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let format = egui::TextFormat {
        font_id: font,
        color,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

/// 把单行文字缩放进给定宽度：先测量原字号的实际宽度，超宽时按比例缩小，
/// 让长句能完整显示而不是被 `…` 截断。返回实际可用的字号。
pub fn fitted_size(ui: &egui::Ui, text: &str, size: f32, max_width: f32, min_ratio: f32) -> f32 {
    if text.is_empty() || max_width <= 8.0 {
        return size;
    }
    // 测宽与最终字号都吸附到整数像素：连续浮点字号会让 egui 每行 shaping 缓存
    // 每帧失效、中文字形反复栅格化填满图集进而整体重建，造成歌词滚动掉帧。
    let size = size.round();
    let galley = single_line(ui, text, FontId::proportional(size), Color32::WHITE);
    let width = galley.size().x;
    if width <= max_width {
        return size;
    }
    (size * (max_width / width))
        .max(size * min_ratio)
        .max(8.0)
        .round()
}

/// 不换行、不省略的排版结果（跑马灯 / 卡拉 OK 逐字染色用）。
pub fn single_line(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let format = egui::TextFormat {
        font_id: font,
        color,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
    job.wrap = egui::text::TextWrapping::no_max_width();
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

/// 在给定矩形内绘制单行文本。
///
/// 垂直方向统一按「行盒居中」计算，调用方只要传入整行高度的矩形，
/// 不同字号与字重的基线就会自动对齐（这是之前各页面文字上下错位的根因）。
// 绘制基元：字体/颜色/对齐方式都是相互独立的表现参数。
#[allow(clippy::too_many_arguments)]
pub fn text_aligned(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    bold: bool,
    color: Color32,
    align: egui::Align2,
) {
    let galley = elided(ui, text, fonts::font(size, bold), color, rect.width());
    let x = match align.x() {
        egui::Align::Min => rect.left(),
        egui::Align::Center => rect.center().x - galley.size().x / 2.0,
        egui::Align::Max => rect.right() - galley.size().x,
    };
    // 光学居中：用行盒中心，再按字号修正半个降部高度，避免中文看起来偏低
    let y = rect.center().y - galley.size().y / 2.0 + size * 0.045;
    painter.galley(pos2(x, y), galley, color);
}

/// 在给定矩形内绘制单行文本，把 `[start,end)` 字符范围用 `mark` 颜色高亮（其余用 `color`）。
/// 用于搜索结果里歌词 / 标题的命中片段着色；超出宽度同样省略。
pub fn text_highlighted(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
    mark: Color32,
    start: usize,
    end: usize,
) {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    if n == 0 || start >= end || start >= n {
        text_in(painter, ui, rect, text, size, color);
        return;
    }
    let end = end.min(n);
    let font = fonts::font(size, false);
    let plain = egui::TextFormat {
        font_id: font.clone(),
        color,
        ..Default::default()
    };
    let marked = egui::TextFormat {
        font_id: font,
        color: mark,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &chars[..start].iter().collect::<String>(),
        0.0,
        plain.clone(),
    );
    job.append(&chars[start..end].iter().collect::<String>(), 0.0, marked);
    job.append(&chars[end..].iter().collect::<String>(), 0.0, plain);
    job.wrap = egui::text::TextWrapping {
        max_width: rect.width().max(8.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
    let x = rect.left();
    let y = rect.center().y - galley.size().y / 2.0 + size * 0.045;
    painter.galley(pos2(x, y), galley, color);
}

/// 在给定矩形内左对齐、垂直居中绘制省略文本。
pub fn text_in(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
) {
    text_aligned(
        painter,
        ui,
        rect,
        text,
        size,
        false,
        color,
        egui::Align2::LEFT_CENTER,
    );
}

/// 粗体版 `text_in`。
pub fn text_in_bold(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
) {
    text_aligned(
        painter,
        ui,
        rect,
        text,
        size,
        true,
        color,
        egui::Align2::LEFT_CENTER,
    );
}

/// 右对齐的省略文本。
pub fn text_right(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
) {
    text_aligned(
        painter,
        ui,
        rect,
        text,
        size,
        false,
        color,
        egui::Align2::RIGHT_CENTER,
    );
}

/// 居中省略文本。
pub fn text_center(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
) {
    text_aligned(
        painter,
        ui,
        rect,
        text,
        size,
        false,
        color,
        egui::Align2::CENTER_CENTER,
    );
}

/// 跑马灯文本：内容超宽时按 `offset` 左移，两端做渐隐。
/// 返回文本实际宽度，供调用方推进偏移量。
#[allow(dead_code)]
pub fn marquee(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
    offset: f32,
) -> f32 {
    let galley = single_line(ui, text, FontId::proportional(size), color);
    let width = galley.size().x;
    let clip = painter.with_clip_rect(rect);
    let y = rect.center().y - galley.size().y / 2.0;
    clip.galley(pos2(rect.left() - offset, y), galley.clone(), color);
    // 两端渐隐，避免文字被硬切
    let fade = 14.0_f32.min(rect.width() * 0.2);
    let solid = color;
    let clear = with_alpha(color, 0);
    horizontal_gradient(
        &clip,
        Rect::from_min_size(rect.min, egui::vec2(fade, rect.height())),
        solid,
        clear,
    );
    horizontal_gradient(
        &clip,
        Rect::from_min_size(
            pos2(rect.right() - fade, rect.top()),
            egui::vec2(fade, rect.height()),
        ),
        clear,
        solid,
    );
    width
}

/// 生成近似高斯模糊的偏移采样点：(dx, dy, 权重)。
/// 用 5×5 均匀网格按高斯核加权，半径随 strength 增长，权重归一化（和为 1）。
/// 相比方向环采样，网格更均匀、叠加后边缘更柔和，重影感更弱。
/// 纯函数，便于对确定性与边界做单测。
/// 预归一化的 5×5 高斯核，索引 = (iy+2)*5 + (ix+2)。
/// 采样步长与 sigma 都等于 radius/2，比值恒定，所以归一化权重与模糊强度无关，
/// 可以编译期固定，省掉每帧对每个虚化行重复计算 25 次指数函数。
const KERNEL_5: [f32; 25] = [
    0.002969, 0.013307, 0.021938, 0.013307, 0.002969, //
    0.013307, 0.059635, 0.098319, 0.059635, 0.013307, //
    0.021938, 0.098319, 0.162104, 0.098319, 0.021938, //
    0.013307, 0.059635, 0.098319, 0.059635, 0.013307, //
    0.002969, 0.013307, 0.021938, 0.013307, 0.002969, //
];

/// 3×3 轻量核，用于已明显淡出的远行：覆盖半径与 5×5 相当，但绘制次数从 25 降到 9。
const KERNEL_3: [f32; 9] = [
    0.075116, 0.123840, 0.075116, //
    0.123840, 0.204176, 0.123840, //
    0.075116, 0.123840, 0.075116, //
];

/// 按核展开采样点。step 为相邻采样的像素间距。
fn samples_from(kernel: &[f32], side: i32, step: f32) -> Vec<(f32, f32, f32)> {
    let half = (side - 1) / 2;
    let mut out = Vec::with_capacity(kernel.len());
    for (i, &weight) in kernel.iter().enumerate() {
        if weight <= 0.0 {
            continue;
        }
        let ix = (i as i32 % side) - half;
        let iy = (i as i32 / side) - half;
        out.push((ix as f32 * step, iy as f32 * step, weight));
    }
    out
}

/// 2D 高斯卷积的确定性螺旋采样云：把偏移采样视为高斯核卷积的离散近似。
/// `sigma` 为高斯标准差（像素），采样半径按 2D 高斯分布铺满至约 2.5σ，
/// 所有采样权重相同（各占 1/N）。固定采样数与权重，让模糊强度连续变化时
/// 只改变分布半径，不产生采样核切换造成的跳变/重影。
fn gaussian_spiral(sigma: f32, n: usize) -> Vec<(f32, f32, f32)> {
    let n = n.max(1);
    let w = 1.0 / n as f32;
    let mut out = Vec::with_capacity(n);
    if sigma <= 0.01 {
        out.push((0.0, 0.0, 1.0));
        return out;
    }
    // 截断到 2.5σ：q = 1 - exp(-r²/(2σ²))，q_max = 1 - exp(-3.125) ≈ 0.956。
    const Q_MIN: f32 = 0.004;
    const Q_MAX: f32 = 0.956;
    let golden = 2.399_963_2_f32;
    for k in 0..n {
        let t = (k as f32 + 0.5) / n as f32;
        let q = Q_MIN + (Q_MAX - Q_MIN) * t;
        let r = sigma * (-2.0 * (1.0 - q).ln()).sqrt();
        let ang = k as f32 * golden + 0.55;
        out.push((ang.cos() * r, ang.sin() * r, w));
    }
    out
}

/// 连续景深模糊采样：随时间连续增大高斯 σ 的采样云，不再在 3×3 / 5×5 核之间跳变。
/// 0 强度退化为单个中心点；任意强度下权重和为 1。
pub fn blur_samples(strength: f32) -> Vec<(f32, f32, f32)> {
    let s = strength.clamp(0.0, 1.0);
    if s <= 0.0 {
        return vec![(0.0, 0.0, 1.0)];
    }
    const MAX_SIGMA: f32 = 8.5;
    gaussian_spiral(s * MAX_SIGMA, 40)
}

/// 多层叠加时保持整体不透明度不失真的单层 alpha：N 层各 alpha_i 叠加后
/// 总覆盖率 = 1 - Π(1 - alpha_i)，令 alpha_i = 1 - (1 - base)^weight_i 可还原 base。
fn layer_alpha(a: u8, weight: f32) -> u8 {
    if a == 0 || weight <= 0.0 {
        return 0;
    }
    let base = (a as f32 / 255.0).clamp(0.0, 1.0);
    let layer = 1.0 - (1.0 - base).powf(weight);
    (layer * 255.0).round().clamp(0.0, 255.0) as u8
}

/// 距离驱动的虚化样式：返回该行应使用的 (模糊强度, 透明度系数)。
///
/// - `distance`：与当前播放行的行距（0=当前行，1=紧邻，越大越远）。
/// - `strength`：用户设定的最大虚化强度 [0,1]。
///
/// 近处轻虚、清晰度高；越远模糊越强、透明度越低，到视野尽头 alpha→0，
/// 歌词自然淡出并融入背景，形成「从近到远逐渐虚化」的景深。
/// 纯函数，便于对渐变方向与边界做单测。
/// 保留给重做中的「歌词效果」景深虚化使用；当前设置窗口撤掉了虚化控件，生产路径暂无调用方。
#[allow(dead_code)]
pub fn depth_blur_style(distance: f32, strength: f32) -> (f32, f32) {
    let s = strength.clamp(0.0, 1.0);
    let depth = (distance.max(0.0) / 3.2).clamp(0.0, 1.0);
    // 紧邻行也带一点底虚（0.12 倍），最远处达到用户设定满强度。
    let blur = s * (0.12 + 0.88 * depth);
    // 远处透明度平滑降到 0，直至与背景融为一体。淡化只由距离决定——
    // 这是景深的固有表现；调用方仅在强度>0（虚化开启）时才使用本函数。
    let alpha = (1.0 - depth.powf(1.35)).clamp(0.0, 1.0);
    (blur, alpha)
}

/// 虚化歌词行：整行文字按高斯偏移多次半透明叠加，形成景深虚化。
/// 不绘制任何底板——文字随传入 color 的透明度自然融入背景，不出现矩形框。
/// strength=0 时退化为普通单行文字。
/// 播放页已改用 [`draw_lyric_line`] 内置的虚化分支；此函数保留供外部复用。
#[allow(dead_code)]
pub fn frosted_line(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    font: FontId,
    color: Color32,
    strength: f32,
) {
    // 整行已经淡到看不见时直接跳过：远处行按景深曲线 alpha 趋近 0，
    // 过去仍要叠 25 次不可见文字，是纯浪费。
    if color.a() < 4 {
        return;
    }
    if strength <= 0.0 {
        let galley = single_line(ui, text, font, color);
        let y = rect.center().y - galley.size().y / 2.0 + rect.height() * 0.02;
        painter.galley(pos2(rect.left(), y), galley, color);
        return;
    }
    let galley = single_line(ui, text, font, Color32::PLACEHOLDER);
    let text_y = rect.center().y - galley.size().y / 2.0 + rect.height() * 0.02;
    // 半径大、透明度低的远行改用 3×3 轻量核：绘制次数从 25 降到 9，
    // 近处仍然清晰的行保留 5×5 保证虚化细腻。
    let s = strength.clamp(0.0, 1.0);
    let radius = 1.0 + s * 6.0;
    let samples = if color.a() < 90 {
        samples_from(&KERNEL_3, 3, radius)
    } else {
        samples_from(&KERNEL_5, 5, radius * 0.5)
    };
    for (dx, dy, weight) in samples {
        let alpha = (color.a() as f32 * weight).clamp(0.0, 255.0) as u8;
        if alpha == 0 {
            continue;
        }
        painter.galley(
            pos2(rect.left() + dx, text_y + dy),
            galley.clone(),
            with_alpha(color, alpha),
        );
    }
}

/// 播放页歌词绘制参数（颜色 + 分层透明度），由调用方按视图淡出系数计算好 alpha。
#[derive(Clone, Copy, Debug)]
pub struct LyricPaint {
    /// 未播 / 底色（RGB，alpha 由 base_alpha 决定）
    pub base: Color32,
    /// 已播扫色（RGB）
    pub active: Color32,
    /// 描边色（RGB）
    pub stroke: Color32,
    pub base_alpha: u8,
    pub active_alpha: u8,
    pub stroke_alpha: u8,
}

/// 歌词阴影参数：`amount` 对应设置 0~32。
#[derive(Clone, Copy, Debug)]
pub struct LyricShadowSpec {
    pub amount: f32,
    pub color: Color32,
}

/// 辉光覆盖范围（以当前绘制文本的字符进度归一化到 0~1）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LyricGlowRange {
    /// 整段文字
    Whole,
    /// 行首到当前扫色进度
    UpToProgress,
    /// 指定片段（长音节）：`(起, 止)`
    Fraction(f32, f32),
}

/// 歌词辉光参数：`amount` 对应设置 0~16。
#[derive(Clone, Copy, Debug)]
pub struct LyricGlowSpec {
    pub amount: f32,
    pub color: Color32,
    /// HDR 增强：更亮的核心与更大一圈光晕（SDR 环境模拟）
    pub hdr: bool,
    pub range: LyricGlowRange,
}

/// 单行歌词的额外视觉效果（阴影 / 辉光）以及整行绕屏幕枢轴旋转（扇形歌词）。
#[derive(Clone, Copy, Debug, Default)]
pub struct LyricLineFx {
    pub shadow: Option<LyricShadowSpec>,
    pub glow: Option<LyricGlowSpec>,
    /// 屏幕平面内的旋转角（弧度，顺时针为正）；0 表示不旋转。
    pub rotation: f32,
    /// 旋转枢轴（屏幕坐标）。旋转时按对齐锚点作为各行共同的扇形轴心。
    pub pivot: egui::Pos2,
}

/// 11 档字重里，7 档（Bold）之后内嵌字体已到最粗，靠"假粗"多次半像素叠加
/// 继续加粗，让 8/9/10 档在视觉上逐级变粗（BetterLyrics 的 ExtraBold/Black/ExtraBlack）。
/// 0~3 档走系统细体族，4~6 常规族，7~10 粗体族 + 叠加。
fn fake_bold_passes(weight_index: usize) -> &'static [(f32, f32)] {
    match weight_index {
        8 => &[(0.0, 0.0), (0.4, 0.0), (-0.4, 0.0)],
        9 => &[
            (0.0, 0.0),
            (0.5, 0.0),
            (-0.5, 0.0),
            (0.0, 0.45),
            (0.0, -0.45),
        ],
        10 => &[
            (0.0, 0.0),
            (0.55, 0.0),
            (-0.55, 0.0),
            (0.0, 0.5),
            (0.0, -0.5),
            (0.38, 0.38),
            (-0.38, -0.38),
        ],
        _ => &[(0.0, 0.0)],
    }
}

/// 描边：沿圆周密集采样，半径 = 描边宽度的一半（向外扩半宽）。
/// 24 点 + 两圈（内外各半宽）保证字形的凹角与抗锯齿边缘也被均匀覆盖，
/// 不会出现 BetterLyrics 对照图里那种断续毛刺。
fn stroke_offsets(stroke_width: u8) -> Vec<(f32, f32)> {
    if stroke_width == 0 {
        return Vec::new();
    }
    let w = stroke_width as f32;
    let mut out = Vec::with_capacity(48);
    const N: usize = 24;
    for ring in [0.35, 0.7] {
        let r = w * ring;
        for i in 0..N {
            let a = std::f32::consts::TAU * i as f32 / N as f32;
            out.push((a.cos() * r, a.sin() * r));
        }
    }
    out
}

/// 构造歌词 galley：支持自动换行与行内字间距。
/// `wrap_width` 为 Some 时按该宽度折行（每行从 x=0 开始，整体由调用方对齐）。
fn lyric_galley(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    letter_spacing: f32,
    wrap_width: Option<f32>,
) -> std::sync::Arc<egui::Galley> {
    let format = egui::TextFormat {
        font_id: font,
        color: Color32::PLACEHOLDER,
        extra_letter_spacing: letter_spacing,
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::single_section(text.to_owned(), format);
    job.wrap = match wrap_width {
        Some(w) => egui::text::TextWrapping {
            max_width: w.max(24.0),
            break_anywhere: true,
            ..Default::default()
        },
        None => egui::text::TextWrapping::no_max_width(),
    };
    ui.ctx().fonts_mut(|f| f.layout_job(job))
}

/// 竖排整句的字号适配：按真实字形盒高计算在 `avail_h` 内从上到下完整放下的最大字号。
/// 与 [`draw_lyric_line`] 竖排分支共用同一套字格高度规则，保证顶端对齐后不溢出、不重叠。
pub fn vertical_lyric_fit_size(
    _ui: &egui::Ui,
    text: &str,
    _weight_index: usize,
    letter_spacing: f32,
    base_size: f32,
    avail_h: f32,
) -> f32 {
    let n = text.chars().count().max(1) as f32;
    if base_size <= 0.0 {
        return base_size;
    }
    // 竖排「行内间距」= 每个字上下的字格倍率：默认 0.1 → 1.1×字号，0 → 紧贴，2.0 → 3×字号。
    let cell_ratio = (1.0 + letter_spacing).max(0.7);
    let fit = avail_h.max(1.0) / (n * cell_ratio);
    base_size.min(fit).max(8.0).round()
}

/// 长歌词自动换行：按真实字形宽度把一句拆成多行/多段（每段当作独立行排版）。
/// 采用均衡分行：先按最大宽度确定行数，再让每行宽度尽量接近平均值，避免末行只剩一两个字。
/// `max_width` 为可用宽度；放得下时原样返回一行。
pub fn wrap_lyric_rows(
    ui: &egui::Ui,
    text: &str,
    size: f32,
    weight_index: usize,
    letter_spacing: f32,
    max_width: f32,
) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    let font = crate::fonts::font_for_weight(size, weight_index);
    let letter_points = letter_spacing * size * 0.12;
    let galley = lyric_galley(ui, text, font, letter_points, None);
    let glyphs = galley
        .rows
        .first()
        .map(|r| r.glyphs.as_slice())
        .unwrap_or(&[]);
    let widths: Vec<f32> = if glyphs.len() == chars.len() {
        glyphs.iter().map(|g| g.advance_width.max(0.0)).collect()
    } else {
        vec![size.max(1.0); chars.len()]
    };
    let max_w = max_width.max(size.max(1.0) * 2.0);
    let total: f32 = widths.iter().sum();
    if total <= max_w {
        return vec![text.to_string()];
    }
    let row_count = (total / max_w).ceil().max(2.0) as usize;
    let target = (total / row_count as f32).min(max_w);
    let mut rows = Vec::with_capacity(row_count);
    let mut cur = String::new();
    let mut cur_w = 0.0_f32;
    for (ch, w) in chars.iter().zip(widths.iter()) {
        // 行数已够时余下字符全部并入最后一行，避免多切出空行/单字行。
        let last_row = rows.len() + 1 >= row_count;
        if !cur.is_empty() && !last_row && cur_w + *w > target {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0.0;
        }
        cur.push(*ch);
        cur_w += *w;
    }
    if !cur.is_empty() || rows.is_empty() {
        rows.push(cur);
    }
    rows
}

/// 阴影采样：3×3 高斯核按量展开，叠加在字形下方。
fn shadow_samples(amount: f32) -> Vec<(f32, f32, f32)> {
    let a = amount.clamp(0.0, 32.0);
    let step = (0.55 + a * 0.10).max(0.55);
    samples_from(&KERNEL_3, 3, step)
        .into_iter()
        .map(|(dx, dy, w)| (dx, dy + a * 0.14, w))
        .collect()
}

/// 辉光采样：用高斯螺旋采样云模拟「字形边缘向外扩散」的柔和光晕。
/// 不再叠加中心实心拷贝，只叠加带高斯衰减的外扩拷贝；每个拷贝权重很低，
/// 边缘附近覆盖率高、越往外覆盖越少，形成从字边到周围的连续过渡而非硬边光块。
fn glow_samples(amount: f32, hdr: bool) -> Vec<(f32, f32, f32)> {
    let a = amount.clamp(0.0, 16.0);
    let base_sigma = 0.85 + a * 0.38;
    let sigma = base_sigma * if hdr { 1.35 } else { 1.0 };
    gaussian_spiral(sigma, if hdr { 64 } else { 48 })
}

fn glow_base_alpha(active_alpha: f32, amount: f32, hdr: bool) -> f32 {
    let boost = if hdr { 1.35 } else { 1.0 };
    (active_alpha * (0.12 + 0.024 * amount.clamp(0.0, 16.0)) * boost).clamp(0.0, 235.0)
}

fn glow_color_for(glow: &LyricGlowSpec) -> Color32 {
    if glow.hdr {
        mix(glow.color, Color32::WHITE, 0.35)
    } else {
        glow.color
    }
}

/// 把 galley 放到未旋转的 `origin`，再绕 `rot`（角度, 屏幕枢轴）旋转后绘制。
/// 这样描边 / 阴影 / 辉光的采样偏移也会随整行一起旋转。
fn galley_with_rot(
    clip: &egui::Painter,
    origin: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    color: Color32,
    rot: Option<(f32, egui::Pos2)>,
) {
    match rot.filter(|(a, _)| a.abs() > 1e-4) {
        Some((angle, pivot)) => {
            let r = egui::emath::Rot2::from_angle(angle);
            let pos = pivot + r * (origin - pivot);
            let shape = egui::epaint::TextShape::new(pos, galley.clone(), color).with_angle(angle);
            clip.add(egui::Shape::Text(shape));
        }
        None => {
            clip.galley(origin, galley.clone(), color);
        }
    }
}

/// 单字 / 一段文字以 `center` 为中心绘制，并绕自身中心旋转 `angle`。
fn galley_centered(
    clip: &egui::Painter,
    center: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    color: Color32,
    angle: f32,
) {
    if angle.abs() < 1e-4 {
        let pos = egui::pos2(
            center.x - galley.size().x / 2.0,
            center.y - galley.size().y / 2.0,
        );
        clip.galley(pos, galley.clone(), color);
    } else {
        let half = galley.size() * 0.5;
        let pos = center - egui::emath::Rot2::from_angle(angle) * half;
        let shape = egui::epaint::TextShape::new(pos, galley.clone(), color).with_angle(angle);
        clip.add(egui::Shape::Text(shape));
    }
}

/// 同 [`galley_centered`]，但额外以 `center` 为轴心缩放 `scale`（长音节拖音放大）。
/// 缩放直接作用于已缓存的字形网格（`TextShape::transform`），不切换字号，
/// 因此动画逐帧平滑且不会把连续字号写满字体图集。
fn galley_centered_scaled(
    clip: &egui::Painter,
    center: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    color: Color32,
    angle: f32,
    scale: f32,
) {
    if (scale - 1.0).abs() < 1e-3 {
        galley_centered(clip, center, galley, color, angle);
        return;
    }
    let half = galley.size() * 0.5;
    let pos = if angle.abs() < 1e-4 {
        center - half
    } else {
        center - egui::emath::Rot2::from_angle(angle) * half
    };
    let mut shape = egui::epaint::TextShape::new(pos, galley.clone(), color).with_angle(angle);
    shape.transform(egui::emath::TSTransform::new(
        center.to_vec2() * (1.0 - scale),
        scale,
    ));
    clip.add(egui::Shape::Text(shape));
}

/// 在指定裁剪矩形内绘制辉光（字形回退色由调用方提供的 active_alpha 决定强度）。
fn paint_glow_galley(
    clip: &egui::Painter,
    origin: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    glow: &LyricGlowSpec,
    active_alpha: f32,
    restrict: Option<Rect>,
    rot: Option<(f32, egui::Pos2)>,
) {
    if glow.amount <= 0.0 || active_alpha <= 1.0 {
        return;
    }
    let amount = glow.amount.clamp(0.0, 16.0);
    let color = glow_color_for(glow);
    let base_a = glow_base_alpha(active_alpha, amount, glow.hdr);
    if base_a <= 0.5 {
        return;
    }
    let painter = match restrict {
        Some(r) => clip.with_clip_rect(r.intersect(clip.clip_rect())),
        None => clip.clone(),
    };
    for (dx, dy, w) in glow_samples(amount, glow.hdr) {
        let a = (base_a * w).round().clamp(0.0, 255.0) as u8;
        if a == 0 {
            continue;
        }
        galley_with_rot(
            &painter,
            origin + vec2(dx, dy),
            galley,
            with_alpha(color, a),
            rot,
        );
    }
}

/// 单独绘制阴影层（竖排逐字与模糊分支需要先整体铺阴影，避免后一字压住前一字）。
fn paint_shadow_only(
    clip: &egui::Painter,
    origin: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    paint: LyricPaint,
    sh: Option<LyricShadowSpec>,
    rot: Option<(f32, egui::Pos2)>,
) {
    let Some(sh) = sh.filter(|s| s.amount > 0.0) else {
        return;
    };
    let base_a = (paint
        .base_alpha
        .max(paint.active_alpha)
        .max(paint.stroke_alpha) as f32
        * (0.45 + 0.012 * sh.amount).min(0.92))
    .clamp(0.0, 255.0);
    if base_a <= 0.5 {
        return;
    }
    for (dx, dy, w) in shadow_samples(sh.amount) {
        let a = (base_a * w).round().clamp(0.0, 255.0) as u8;
        if a == 0 {
            continue;
        }
        galley_with_rot(
            clip,
            origin + vec2(dx, dy),
            galley,
            with_alpha(sh.color, a),
            rot,
        );
    }
}

/// 景深虚化行：用连续高斯采样云同时虚化阴影与文字，避免高模糊时残留一圈
/// 清晰的硬阴影；阴影与文字同核叠加，过渡自然。`blur` 0~1，0 时退化为清晰绘制。
fn paint_blurred_galley(
    clip: &egui::Painter,
    origin: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    text_color: Color32,
    text_alpha: u8,
    shadow: Option<LyricShadowSpec>,
    blur: f32,
    rot: Option<(f32, egui::Pos2)>,
) {
    let samples = blur_samples(blur);
    if let Some(sh) = shadow.filter(|s| s.amount > 0.0) {
        let base_a = ((text_alpha as f32) * (0.45 + 0.012 * sh.amount).min(0.92))
            .clamp(0.0, 255.0)
            .round() as u8;
        if base_a > 0 {
            let sdy = sh.amount * 0.14;
            for (dx, dy, w) in &samples {
                let a = layer_alpha(base_a, *w);
                if a == 0 {
                    continue;
                }
                galley_with_rot(
                    clip,
                    origin + vec2(*dx, *dy + sdy),
                    galley,
                    with_alpha(sh.color, a),
                    rot,
                );
            }
        }
    }
    for (dx, dy, w) in &samples {
        let a = layer_alpha(text_alpha, *w);
        if a == 0 {
            continue;
        }
        galley_with_rot(
            clip,
            origin + vec2(*dx, *dy),
            galley,
            with_alpha(text_color, a),
            rot,
        );
    }
}

/// 绘制一个 galley 的阴影 + 描边 + 辉光 + 底色 + 逐字扫色（支持多行折行）。
#[allow(clippy::too_many_arguments)]
fn paint_lyric_galley(
    clip: &egui::Painter,
    origin: egui::Pos2,
    galley: &std::sync::Arc<egui::Galley>,
    paint: LyricPaint,
    progress: Option<f32>,
    weight_index: usize,
    stroke_width: u8,
    fx: &LyricLineFx,
) {
    let passes = fake_bold_passes(weight_index);
    let strokes = stroke_offsets(stroke_width);
    let rot = Some((fx.rotation, fx.pivot)).filter(|(a, _)| a.abs() > 1e-4);

    // 阴影：先画在最底层，颜色随深浅主题在调用方解析。
    paint_shadow_only(clip, origin, galley, paint, fx.shadow, rot);

    // 辉光：绘在文字下面，仅覆盖已唱片段（长音节时为当前音节区间）。
    if let Some(glow) = fx.glow.filter(|g| g.amount > 0.0) {
        let total: usize = galley.rows.iter().map(|r| r.glyphs.len()).sum();
        if total > 0 {
            let (f0, f1) = match glow.range {
                LyricGlowRange::Whole => (0.0_f32, 1.0_f32),
                LyricGlowRange::UpToProgress => (0.0, progress.unwrap_or(1.0).clamp(0.0, 1.0)),
                LyricGlowRange::Fraction(a, b) => (a.clamp(0.0, 1.0), b.clamp(0.0, 1.0)),
            };
            if f1 > f0 {
                let start_t = f0 * total as f32;
                let end_t = f1 * total as f32;
                let mut consumed = 0usize;
                let mut row_y = 0.0f32;
                for row in &galley.rows {
                    let n = row.glyphs.len();
                    let row_h = row.size.y;
                    if n > 0 {
                        let local_start = (start_t - consumed as f32).clamp(0.0, n as f32);
                        let local_end = (end_t - consumed as f32).clamp(0.0, n as f32);
                        if local_end > local_start {
                            let idx_f = local_end.floor() as usize;
                            let frac = local_end - idx_f as f32;
                            let start_x = if local_start <= 0.0 {
                                0.0
                            } else {
                                let idx = (local_start.floor() as usize).min(n - 1);
                                let g = &row.glyphs[idx];
                                g.pos.x + g.advance_width * (local_start - idx as f32)
                            };
                            // 右边界按当前字内真实进度插值（与扫色一致），
                            // 不再 round 到整字，辉光随唱到的位置逐字平滑扫过。
                            let end_x = if local_end >= n as f32 {
                                row.size.x
                            } else {
                                let g = &row.glyphs[idx_f.min(n - 1)];
                                g.pos.x + g.advance_width * frac.clamp(0.0, 1.0)
                            };
                            let pad = 2.0
                                + glow.amount.clamp(0.0, 16.0) * (if glow.hdr { 1.3 } else { 0.9 });
                            // 水平方向不加 pad，避免光晕渗到左/右相邻的未唱字上。
                            let restrict = Rect::from_min_max(
                                pos2(origin.x + start_x, origin.y + row_y - pad),
                                pos2(origin.x + end_x, origin.y + row_y + row_h + pad),
                            );
                            paint_glow_galley(
                                clip,
                                origin,
                                galley,
                                &glow,
                                paint.active_alpha as f32,
                                Some(restrict),
                                rot,
                            );
                        }
                    }
                    consumed += n;
                    row_y += row_h;
                }
            }
        }
    }

    // 描边：整行所有字一起描（24 点圆周采样），再画底字覆盖内部 → 只留外轮廓。
    if !strokes.is_empty() {
        for (dx, dy) in &strokes {
            galley_with_rot(
                clip,
                origin + vec2(*dx, *dy),
                galley,
                with_alpha(paint.stroke, paint.stroke_alpha),
                rot,
            );
        }
    }
    for (dx, dy) in passes {
        galley_with_rot(
            clip,
            origin + vec2(*dx, *dy),
            galley,
            with_alpha(paint.base, paint.base_alpha),
            rot,
        );
    }

    // 扫色：按「已播字数 + 当前字内进度」求像素级填充边界，字内平滑推进，
    // 而不是整字 floor() 跳变（后者会让逐字扫色看起来一卡一卡）。
    if let Some(progress) = progress {
        let total: usize = galley.rows.iter().map(|r| r.glyphs.len()).sum();
        if total == 0 {
            return;
        }
        let filled_f = progress.clamp(0.0, 1.0) * total as f32;
        let filled = filled_f.floor() as usize;
        let frac = filled_f - filled as f32;
        let mut consumed = 0usize;
        let mut row_y = 0.0f32;
        for row in &galley.rows {
            let n = row.glyphs.len();
            let row_h = row.size.y;
            let local = filled.saturating_sub(consumed).min(n);
            if n > 0 {
                // 本行是否包含「正在唱的那个字」：整字已填数落在本行且仍有小数进度。
                let has_current = consumed + local == filled && frac > 0.0 && filled < total;
                let end_x = if local >= n {
                    row.size.x
                } else {
                    let g = &row.glyphs[local];
                    let partial = if has_current { frac } else { 0.0 };
                    g.pos.x + g.advance_width * partial
                };
                if end_x > 0.0 {
                    // 描边向外扩约 0.7×宽度：左缘 / 首行上缘 / 整行已播的右缘
                    // 都留余量，扫色不再把描边切掉一半；部分填充的右缘是扫光边界，保持锐利。
                    let pad = stroke_width as f32 * 0.7 + 0.6;
                    let right = if local >= n {
                        origin.x + end_x + pad
                    } else {
                        origin.x + end_x
                    };
                    let top = origin.y + row_y - if row_y <= 0.0 { pad } else { 0.0 };
                    let bottom = origin.y + row_y + row_h;
                    let row_clip = clip.with_clip_rect(Rect::from_min_max(
                        pos2(origin.x - pad, top),
                        pos2(right, bottom),
                    ));
                    for (dx, dy) in passes {
                        galley_with_rot(
                            &row_clip,
                            origin + vec2(*dx, *dy),
                            galley,
                            with_alpha(paint.active, paint.active_alpha),
                            rot,
                        );
                    }
                }
            }
            consumed += n;
            row_y += row_h;
        }
    }
}

/// 一段文本中第 `i` 个字被辉光覆盖的比例 `(起, 止)`（0~1 为字内左右/上下进度）。
fn glow_char_range(
    range: LyricGlowRange,
    progress: Option<f32>,
    i: usize,
    n: usize,
) -> Option<(f32, f32)> {
    match range {
        LyricGlowRange::Whole => Some((0.0, 1.0)),
        LyricGlowRange::UpToProgress => {
            let f = progress.unwrap_or(1.0).clamp(0.0, 1.0) * n as f32;
            let hi = (f - i as f32).clamp(0.0, 1.0);
            (hi > 0.0).then_some((0.0, hi))
        }
        LyricGlowRange::Fraction(a, b) => {
            let start = a.clamp(0.0, 1.0) * n as f32;
            let end = b.clamp(0.0, 1.0) * n as f32;
            let lo = (start - i as f32).clamp(0.0, 1.0);
            let hi = (end - i as f32).clamp(0.0, 1.0);
            (hi > lo + 1e-4).then_some((lo, hi))
        }
    }
}

/// 逐字渲染当前行（横排）：支持每个字独立缩放（只在拖音字上放大，其它字位置保持稳定）、
/// 辉光随扫色逐字平滑扫过、以及扇形整行旋转。非当前行仍走整行 galley 的快速路径。
#[allow(clippy::too_many_arguments)]
fn draw_lyric_horizontal_per_char(
    clip: &egui::Painter,
    ui: &egui::Ui,
    region: Rect,
    chars: &[char],
    size: f32,
    weight_index: usize,
    paint: LyricPaint,
    progress: Option<f32>,
    align: crate::core::lyric_style::TextAlign,
    stroke_width: u8,
    letter_points: f32,
    auto_wrap: bool,
    fx: &LyricLineFx,
    glyph_scales: Option<&[f32]>,
) {
    use crate::core::lyric_style::TextAlign as A;
    let n = chars.len();
    if n == 0 {
        return;
    }
    let base_font = crate::fonts::font_for_weight(size, weight_index);
    let base_galleys: Vec<std::sync::Arc<egui::Galley>> = chars
        .iter()
        .map(|ch| single_line(ui, &ch.to_string(), base_font.clone(), Color32::PLACEHOLDER))
        .collect();
    let base_widths: Vec<f32> = base_galleys.iter().map(|g| g.size().x).collect();
    let max_w = (region.width() - 4.0).max(size * 2.0);
    let mut rows: Vec<(usize, usize)> = Vec::new();
    if auto_wrap {
        let mut start = 0usize;
        let mut w = 0.0_f32;
        for i in 0..n {
            let cw = base_widths[i] + if i > start { letter_points } else { 0.0 };
            if i > start && w + cw > max_w {
                rows.push((start, i));
                start = i;
                w = base_widths[i];
            } else {
                w += cw;
            }
        }
        rows.push((start, n));
    } else {
        rows.push((0, n));
    }
    let row_h = size * 1.28;
    let block_h = row_h * rows.len() as f32;
    let block_top = region.center().y - block_h / 2.0 + size * 0.045;
    let rot = (fx.rotation.abs() > 1e-4).then_some((fx.rotation, fx.pivot));
    let map_center = |c: egui::Pos2| -> egui::Pos2 {
        match rot {
            Some((angle, pivot)) => pivot + egui::emath::Rot2::from_angle(angle) * (c - pivot),
            None => c,
        }
    };
    let draw_galley = |painter: &egui::Painter,
                       center: egui::Pos2,
                       galley: &std::sync::Arc<egui::Galley>,
                       color: Color32,
                       scale: f32| {
        galley_centered_scaled(painter, map_center(center), galley, color, fx.rotation, scale);
    };
    let passes = fake_bold_passes(weight_index);
    let strokes = stroke_offsets(stroke_width);
    let active_paint = LyricPaint {
        base: paint.active,
        active: paint.active,
        stroke: paint.stroke,
        base_alpha: paint.active_alpha,
        active_alpha: paint.active_alpha,
        stroke_alpha: paint.stroke_alpha,
    };
    // 辉光采样只在行首算一次，逐字复用，避免每个字重复分配采样云。
    let glow_cache: Option<(LyricGlowSpec, Vec<(f32, f32, f32)>, f32, Color32)> =
        fx.glow.filter(|g| g.amount > 0.0).map(|g| {
            (
                g,
                glow_samples(g.amount, g.hdr),
                glow_base_alpha(paint.active_alpha as f32, g.amount, g.hdr),
                glow_color_for(&g),
            )
        });

    for (row_idx, (r0, r1)) in rows.iter().enumerate() {
        let row_y = block_top + row_idx as f32 * row_h + row_h * 0.5;
        let row_w = base_widths[*r0..*r1].iter().sum::<f32>()
            + letter_points * r1.saturating_sub(*r0 + 1) as f32;
        let mut x = match align {
            A::Left => region.left(),
            A::Center => region.center().x - row_w / 2.0,
            A::Right | A::Justify => region.right() - row_w,
        };
        let mut slots: Vec<(egui::Pos2, std::sync::Arc<egui::Galley>, f32)> =
            Vec::with_capacity(r1 - r0);
        for i in *r0..*r1 {
            // 缩放只记录倍率，字形始终复用 base_galleys 的固定字号缓存。
            let s = glyph_scales
                .and_then(|v| v.get(i))
                .copied()
                .unwrap_or(1.0)
                .clamp(0.5, 2.0);
            let center = egui::pos2(x + base_widths[i] / 2.0, row_y);
            slots.push((center, base_galleys[i].clone(), s));
            x += base_widths[i] + letter_points;
        }

        // 阴影：整段先铺在底层，避免后一个字的阴影盖住前一个字的边缘。
        if let Some(sh) = fx.shadow.filter(|s| s.amount > 0.0) {
            let base_a = (paint
                .base_alpha
                .max(paint.active_alpha)
                .max(paint.stroke_alpha) as f32
                * (0.45 + 0.012 * sh.amount).min(0.92))
            .clamp(0.0, 255.0);
            if base_a > 0.5 {
                for (dx, dy, w) in shadow_samples(sh.amount) {
                    let a = (base_a * w).round().clamp(0.0, 255.0) as u8;
                    if a == 0 {
                        continue;
                    }
                    for (center, g, sc) in &slots {
                        draw_galley(
                            clip,
                            *center + vec2(dx, dy),
                            g,
                            with_alpha(sh.color, a),
                            *sc,
                        );
                    }
                }
            }
        }
        // 描边 + 未唱底色。
        for (dx, dy) in &strokes {
            for (center, g, sc) in &slots {
                draw_galley(
                    clip,
                    *center + vec2(*dx, *dy),
                    g,
                    with_alpha(paint.stroke, paint.stroke_alpha),
                    *sc,
                );
            }
        }
        for (dx, dy) in passes {
            for (center, g, sc) in &slots {
                draw_galley(
                    clip,
                    *center + vec2(*dx, *dy),
                    g,
                    with_alpha(paint.base, paint.base_alpha),
                    *sc,
                );
            }
        }

        let Some(progress) = progress else { continue };
        let filled_f = progress.clamp(0.0, 1.0) * n as f32;
        for (local_idx, (center, g, sc)) in slots.iter().enumerate() {
            let i = *r0 + local_idx;
            let fill_frac = (filled_f - i as f32).clamp(0.0, 1.0);
            if fill_frac <= 0.0 {
                continue;
            }
            let sc = *sc;
            let gsize = g.size() * sc;
            let screen_center = map_center(*center);
            let pad = stroke_width as f32 * 0.7 + 0.6;

            // 辉光：只作用于目标字，按字内进度裁剪，逐字平滑扫过；
            // 每个字单独绘制，不会像整行裁剪那样渗到左侧半个字上。
            // 高斯螺旋采样云让光晕从字边向外连续衰减。
            if let Some((glow, samples, base_a, color)) = &glow_cache {
                if *base_a > 0.5
                    && let Some((lo, hi)) = glow_char_range(glow.range, Some(progress), i, n)
                {
                    let amount = glow.amount.clamp(0.0, 16.0);
                    let pad_y = 2.0 + amount * (if glow.hdr { 1.3 } else { 0.9 });
                    let rect = if rot.is_none() {
                        let x0 = screen_center.x - gsize.x / 2.0;
                        let y0 = screen_center.y - gsize.y / 2.0;
                        Rect::from_min_max(
                            pos2(x0 + gsize.x * lo, y0 - pad_y),
                            pos2(x0 + gsize.x * hi, y0 + gsize.y + pad_y),
                        )
                    } else {
                        let (s, c) = fx.rotation.abs().sin_cos();
                        let hw = (gsize.x * c + gsize.y * s) * 0.5;
                        let hh = (gsize.x * s + gsize.y * c) * 0.5;
                        Rect::from_min_max(
                            pos2(
                                screen_center.x - hw + 2.0 * hw * lo,
                                screen_center.y - hh - pad_y,
                            ),
                            pos2(
                                screen_center.x - hw + 2.0 * hw * hi,
                                screen_center.y + hh + pad_y,
                            ),
                        )
                    };
                    let gp = clip.with_clip_rect(rect.intersect(clip.clip_rect()));
                    for &(dx, dy, w) in samples {
                        let a = (*base_a * w).round().clamp(0.0, 255.0) as u8;
                        if a == 0 {
                            continue;
                        }
                        draw_galley(&gp, *center + vec2(dx, dy), g, with_alpha(*color, a), sc);
                    }
                }
            }

            let color_stroke = with_alpha(active_paint.stroke, active_paint.stroke_alpha);
            let color_fill = with_alpha(active_paint.base, active_paint.base_alpha);
            if fill_frac >= 0.999 {
                for (dx, dy) in &strokes {
                    draw_galley(clip, *center + vec2(*dx, *dy), g, color_stroke, sc);
                }
                for (dx, dy) in passes {
                    draw_galley(clip, *center + vec2(*dx, *dy), g, color_fill, sc);
                }
            } else {
                let row_clip = if rot.is_none() {
                    let x0 = screen_center.x - gsize.x / 2.0;
                    let y0 = screen_center.y - gsize.y / 2.0;
                    clip.with_clip_rect(
                        Rect::from_min_max(
                            pos2(x0 - pad, y0 - pad),
                            pos2(x0 + gsize.x * fill_frac, y0 + gsize.y + pad),
                        )
                        .intersect(clip.clip_rect()),
                    )
                } else {
                    let (s, c) = fx.rotation.abs().sin_cos();
                    let hw = (gsize.x * c + gsize.y * s) * 0.5;
                    let hh = (gsize.x * s + gsize.y * c) * 0.5;
                    clip.with_clip_rect(
                        Rect::from_min_max(
                            pos2(screen_center.x - hw - pad, screen_center.y - hh - pad),
                            pos2(
                                screen_center.x - hw + 2.0 * hw * fill_frac,
                                screen_center.y + hh + pad,
                            ),
                        )
                        .intersect(clip.clip_rect()),
                    )
                };
                for (dx, dy) in &strokes {
                    draw_galley(&row_clip, *center + vec2(*dx, *dy), g, color_stroke, sc);
                }
                for (dx, dy) in passes {
                    draw_galley(&row_clip, *center + vec2(*dx, *dy), g, color_fill, sc);
                }
            }
        }
    }
}

/// 播放页歌词单行绘制（支持 11 档字重、描边、对齐、横排/竖排、自动换行、逐字扫色、
/// 阴影、辉光、整行扇形旋转与景深模糊）。
///
/// `progress`：Some 表示逐字扫色（0~1），None 表示普通单行。
/// `glyph_scales`：Some 时每个字按对应倍率独立缩放（长音节拖音缩放）。
/// 横排用真实字形宽度求扫光边界（中英混排不错位）；竖排逐字自上而下排列。
#[allow(clippy::too_many_arguments)]
pub fn draw_lyric_line(
    painter: &egui::Painter,
    ui: &egui::Ui,
    region: Rect,
    text: &str,
    size: f32,
    weight_index: usize,
    paint: LyricPaint,
    progress: Option<f32>,
    align: crate::core::lyric_style::TextAlign,
    valign: crate::core::lyric_style::VerticalAlign,
    vertical: bool,
    stroke_width: u8,
    blur: f32,
    letter_spacing: f32,
    auto_wrap: bool,
    fx: &LyricLineFx,
    glyph_scales: Option<&[f32]>,
) {
    use crate::core::lyric_style::TextAlign as A;
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return;
    }
    let font = crate::fonts::font_for_weight(size, weight_index);
    let letter_points = letter_spacing * size * 0.12;
    let rot = (fx.rotation.abs() > 1e-4).then_some((fx.rotation, fx.pivot));
    // 扇形旋转后文字会超出未旋转的 region（尤其上下倾斜时），若仍按 region 裁剪
    // 会把句首/句尾切掉；旋转场景交给调用方已经设好的可视区裁剪，保证整句完整。
    let clip = if rot.is_some() {
        painter.clone()
    } else {
        painter.with_clip_rect(region)
    };

    // 非当前行的景深虚化：仅对普通行（无扫色）生效，按高斯核多次半透明叠加。
    // 保留既有 5×5 / 3×3 高斯采样实现，并补齐竖排与扇形旋转支持。
    // 连续高斯卷积虚化：固定 40 个高斯分布采样点随强度连续扩大 σ，
    // 每层用 layer_alpha 归一，叠回后总不透明度与原字一致，边缘平滑扩散无断层。
    if blur > 0.0 && progress.is_none() && !vertical {
        if paint.base_alpha < 4 {
            return;
        }
        let galley = lyric_galley(ui, text, font.clone(), letter_points, None);
        let gw = galley.size().x;
        let x = match align {
            A::Left => region.left(),
            A::Center => region.center().x - gw / 2.0,
            A::Right | A::Justify => region.right() - gw,
        };
        let text_y = region.center().y - galley.size().y / 2.0 + size * 0.045;
        paint_blurred_galley(
            &clip,
            pos2(x, text_y),
            &galley,
            paint.base,
            paint.base_alpha,
            fx.shadow,
            blur,
            rot,
        );
        return;
    }

    if vertical {
        // 竖排：按竖排对齐逐字自上而下排成一列；列在 region 内水平居中。
        // 字距随「行内间距」倍率微调，默认 0.1 时接近字高的 1.1 倍（对齐 BetterLyrics）。
        let n = chars.len();
        let glyphs: Vec<std::sync::Arc<egui::Galley>> = chars
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                let scale = glyph_scales.and_then(|v| v.get(i)).copied().unwrap_or(1.0);
                // 竖排长音节缩放沿用独立字号路径，量化到 0.05 档以限制字体图集字号种类。
                let scale = ((scale.clamp(0.5, 2.0) * 20.0).round() / 20.0).max(0.05);
                let f = if (scale - 1.0).abs() < 0.002 {
                    font.clone()
                } else {
                    crate::fonts::font_for_weight(size * scale, weight_index)
                };
                single_line(ui, &ch.to_string(), f, Color32::PLACEHOLDER)
            })
            .collect();
        let nominal_h = size * (1.0 + letter_spacing).max(0.7);
        let cell_h = nominal_h;
        let total_h = cell_h * n as f32;
        // 竖排对齐：调用方已把「上下交替」按行号解析成顶部 / 底部，这里只处理三种位置。
        let start_y = match valign {
            crate::core::lyric_style::VerticalAlign::Top
            | crate::core::lyric_style::VerticalAlign::Alternate => region.top(),
            crate::core::lyric_style::VerticalAlign::Center => region.center().y - total_h / 2.0,
            crate::core::lyric_style::VerticalAlign::Bottom => region.bottom() - total_h,
        };
        let cx = region.center().x;
        let origin_of = |g: &egui::Galley, i: usize| {
            pos2(
                cx - g.size().x / 2.0,
                start_y + i as f32 * cell_h + (cell_h - g.size().y) / 2.0,
            )
        };
        if blur > 0.0 && progress.is_none() {
            // 阴影与文字共用同一高斯采样云一起虚化，不残留清晰的硬阴影轮廓。
            // 模糊行不再叠加描边（避免多次采样乘出毛刺）。
            for (i, g) in glyphs.iter().enumerate() {
                paint_blurred_galley(
                    &clip,
                    origin_of(g, i),
                    g,
                    paint.base,
                    paint.base_alpha,
                    fx.shadow,
                    blur,
                    rot,
                );
            }
            return;
        }
        // 阴影整列一次铺在最底层，避免后一字的阴影盖住前一字。
        for (i, g) in glyphs.iter().enumerate() {
            paint_shadow_only(&clip, origin_of(g, i), g, paint, fx.shadow, rot);
        }
        // 辉光：竖排逐字按当前进度 / 长音节区间在文字下方先铺光晕；
        // 当前字按字内进度裁剪，逐字平滑推进（不再 round 到整字跳变）。
        if let Some(glow) = fx.glow.filter(|g| g.amount > 0.0) {
            let samples = glow_samples(glow.amount, glow.hdr);
            let base_a = glow_base_alpha(paint.active_alpha as f32, glow.amount, glow.hdr);
            let color = glow_color_for(&glow);
            for (i, g) in glyphs.iter().enumerate() {
                let Some((lo, hi)) = glow_char_range(glow.range, progress, i, n) else {
                    continue;
                };
                let origin = origin_of(g, i);
                let gsize = g.size();
                let restrict = if lo <= 0.001 && hi >= 0.999 {
                    None
                } else if rot.is_some() {
                    None
                } else {
                    let pad_x = 2.0 + glow.amount.clamp(0.0, 16.0) * 0.6;
                    let pad_y =
                        2.0 + glow.amount.clamp(0.0, 16.0) * (if glow.hdr { 1.3 } else { 0.9 });
                    Some(Rect::from_min_max(
                        pos2(origin.x - pad_x, origin.y + gsize.y * lo - pad_y),
                        pos2(origin.x + gsize.x + pad_x, origin.y + gsize.y * hi + pad_y),
                    ))
                };
                let gp = match restrict {
                    Some(r) => clip.with_clip_rect(r.intersect(clip.clip_rect())),
                    None => clip.clone(),
                };
                for &(dx, dy, w) in &samples {
                    let a = (base_a * w).round().clamp(0.0, 255.0) as u8;
                    if a == 0 {
                        continue;
                    }
                    galley_with_rot(&gp, origin + vec2(dx, dy), g, with_alpha(color, a), rot);
                }
            }
        }
        let mut core_fx = LyricLineFx::default();
        core_fx.rotation = fx.rotation;
        core_fx.pivot = fx.pivot;
        // 第一遍：整列未播底色（含描边）一次画完。
        for (i, g) in glyphs.iter().enumerate() {
            paint_lyric_galley(
                &clip,
                origin_of(g, i),
                g,
                paint,
                None,
                weight_index,
                stroke_width,
                &core_fx,
            );
        }
        if let Some(progress) = progress {
            // 第二遍：已唱整字 + 当前字按字内进度自上而下裁剪，字内平滑推进。
            let filled_f = progress.clamp(0.0, 1.0) * n as f32;
            let full = (filled_f.floor() as usize).min(n);
            let frac = (filled_f - full as f32).clamp(0.0, 1.0);
            let active_paint = LyricPaint {
                base: paint.active,
                active: paint.active,
                stroke: paint.stroke,
                base_alpha: paint.active_alpha,
                active_alpha: paint.active_alpha,
                stroke_alpha: paint.stroke_alpha,
            };
            let pad = stroke_width as f32 * 0.7 + 0.6;
            for i in 0..full {
                let g = &glyphs[i];
                paint_lyric_galley(
                    &clip,
                    origin_of(g, i),
                    g,
                    active_paint,
                    None,
                    weight_index,
                    stroke_width,
                    &core_fx,
                );
            }
            if full < n && frac > 0.0 {
                let g = &glyphs[full];
                let origin = origin_of(g, full);
                let bottom = origin.y + g.size().y * frac;
                let row_clip = clip.with_clip_rect(Rect::from_min_max(
                    pos2(origin.x - pad, origin.y - pad),
                    pos2(origin.x + g.size().x + pad, bottom),
                ));
                paint_lyric_galley(
                    &row_clip,
                    origin,
                    g,
                    active_paint,
                    None,
                    weight_index,
                    stroke_width,
                    &core_fx,
                );
            }
        }
        return;
    }

    // 当前行带辉光 / 单字缩放（或需要旋转着扫色）时逐字渲染：
    // 这样辉光能按字内进度平滑扫过、缩放只影响拖音字，且不会串到邻居字上。
    if glyph_scales.is_some() || fx.glow.is_some() || (rot.is_some() && progress.is_some()) {
        draw_lyric_horizontal_per_char(
            &clip,
            ui,
            region,
            &chars,
            size,
            weight_index,
            paint,
            progress,
            align,
            stroke_width,
            letter_points,
            auto_wrap,
            fx,
            glyph_scales,
        );
        return;
    }

    // 横排：整行 galley（可折行），用 PLACEHOLDER 生成以便 base / active 分别作回退色。
    // 行内间距按字号缩放：设置里的倍率(0.1~2.0)映射到 points，大小字都可见。
    let galley = lyric_galley(
        ui,
        text,
        font,
        letter_points,
        if auto_wrap {
            Some(region.width() - 4.0)
        } else {
            None
        },
    );
    let gw = galley.size().x;
    let gh = galley.size().y;
    let x = match align {
        A::Left => region.left(),
        A::Center => region.center().x - gw / 2.0,
        // 左右交替由调用方按行号解析成左/右再传入；直接传 Justify 时兜底右贴边。
        A::Right | A::Justify => region.right() - gw,
    };
    let y = region.center().y - gh / 2.0 + size * 0.045;
    paint_lyric_galley(
        &clip,
        pos2(x, y),
        &galley,
        paint,
        progress,
        weight_index,
        stroke_width,
        fx,
    );
}
/// 卡拉 OK 整行染色：播放页已改用 [`draw_lyric_line`]；此函数保留供预览/外部复用。
#[allow(dead_code)]
#[allow(clippy::too_many_arguments)]
pub fn karaoke(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    base: Color32,
    active: Color32,
    progress: f32,
    offset: f32,
    bold: bool,
) {
    // egui 0.38 的 painter.galley(pos, galley, color) 里 color 是「回退色」：
    // 只有 galley 中用 PLACEHOLDER 着色的字形才会被替换成它，已烤死的颜色优先。
    // 所以这里必须用 PLACEHOLDER 生成字形，base / active 才能在两次绘制中分别生效，
    // 否则当前行会一直显示字形里烤死的颜色（白色或灰色），看不到红色扫色。
    let galley = single_line(
        ui,
        text,
        crate::fonts::font(size, bold),
        Color32::PLACEHOLDER,
    );
    let width = galley.size().x;
    let y = rect.center().y - galley.size().y / 2.0;
    let origin = pos2(rect.left() - offset, y);
    let clip = painter.with_clip_rect(rect);
    clip.galley(origin, galley.clone(), base);

    let filled = (width * progress.clamp(0.0, 1.0)).max(0.0);
    if filled > 0.5 {
        let head = (origin.x + filled).min(rect.right());
        let active_clip = clip.with_clip_rect(Rect::from_min_max(
            pos2(rect.left(), rect.top()),
            pos2(head, rect.bottom()),
        ));
        active_clip.galley(origin, galley, active);
    }
}

/// 逐字 KTV：按每个字符的进度分别染色（已唱=强调色，未唱=底色），
/// 当前唱到的字符按播放进度精确扫色（硬边界，不叠加渐变拖尾）。没有逐字轴时不要调用本函数。
#[allow(clippy::too_many_arguments)]
pub fn karaoke_words(
    painter: &egui::Painter,
    ui: &egui::Ui,
    rect: Rect,
    text: &str,
    size: f32,
    base: Color32,
    active: Color32,
    progress: f32,
    offset: f32,
    left_align: bool,
    bold: bool,
) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return;
    }
    // 统一用 PLACEHOLDER 生成字形，绘制时分别传 base / active 作为回退色，
    // 这样同一份字形可以画两遍：底色全行 + 强调色裁剪头部。
    let galley = single_line(
        ui,
        text,
        crate::fonts::font(size, bold),
        Color32::PLACEHOLDER,
    );
    // offset 用于播放栏跑马灯：文字整体左移，但 clip 仍是 rect，溢出部分被裁掉。
    let x = if left_align {
        rect.left() - offset
    } else {
        rect.center().x - galley.size().x / 2.0 - offset
    };
    let y = rect.center().y - galley.size().y / 2.0 + size * 0.045;
    let clip = painter.with_clip_rect(rect);
    clip.galley(pos2(x, y), galley.clone(), base);

    // 按真实字形宽度求每个字的右边界；不做均匀切分，避免中英混排时刷色错位。
    let glyphs = galley
        .rows
        .first()
        .map(|row| row.glyphs.as_slice())
        .unwrap_or_default();
    let mut ends: Vec<f32> = glyphs
        .iter()
        .map(|glyph| glyph.pos.x + glyph.advance_width)
        .collect();
    if ends.len() != chars.len() {
        let width = galley.size().x / chars.len() as f32;
        ends = (1..=chars.len()).map(|i| width * i as f32).collect();
    }
    let filled = progress.clamp(0.0, 1.0) * chars.len() as f32;
    let full = (filled.floor() as usize).min(chars.len());
    let partial = filled - full as f32;
    let fill_x = if full >= chars.len() {
        galley.size().x
    } else {
        let left = if full == 0 { 0.0 } else { ends[full - 1] };
        left + (ends[full] - left) * partial.clamp(0.0, 1.0)
    };
    let head = (x + fill_x).min(rect.right());
    if head <= rect.left() {
        return;
    }

    // 已唱部分用强调色精确填充到扫光头部，不再叠加半透明辉光/拖尾，
    // 保证扫色边界与时间轴严格一致。
    let active_clip = clip.with_clip_rect(Rect::from_min_max(
        pos2(rect.left(), rect.top()),
        pos2(head, rect.bottom()),
    ));
    active_clip.galley(pos2(x, y), galley, active);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_fit_keeps_column_inside_height() {
        let ctx = egui::Context::default();
        let avail = 300.0_f32;
        let text = "一二三四五六七八九十";
        let mut cases = Vec::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for base in [18.0_f32, 40.0, 80.0] {
                let s = vertical_lyric_fit_size(ui, text, 4, 0.1, base, avail);
                cases.push((base, s));
            }
        });
        // 测试里不上传纹理，显式清空避免 epaint 在 Drop 时 panic
        output.textures_delta.clear();
        for (base, s) in cases {
            assert!(s <= base && s >= 8.0, "字号应落在 [8, base] 内");
            let cell = s * (1.0_f32 + 0.1).max(0.7);
            assert!(
                cell * text.chars().count() as f32 <= avail + 0.5,
                "竖排整列高度溢出：cell={cell} base={base} size={s}"
            );
        }
    }

    #[test]
    fn wrap_helper_splits_and_preserves_text() {
        let ctx = egui::Context::default();
        let text = "千万次落墨只写下这一场注定";
        let mut rows_out = Vec::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            rows_out = wrap_lyric_rows(ui, text, 40.0, 4, 0.1, 220.0);
            // 宽度足够时不拆分
            let one = wrap_lyric_rows(ui, "短句", 40.0, 4, 0.1, 220.0);
            assert_eq!(one.len(), 1);
        });
        output.textures_delta.clear();
        assert!(rows_out.len() >= 2, "长句应拆成多行，实际 {:?}", rows_out);
        assert_eq!(rows_out.concat(), text, "拆行不得丢字或改字");
    }

    #[test]
    fn hex_color_round_trip() {
        assert_eq!(parse_hex("#ff4d6d"), Some(Color32::from_rgb(255, 77, 109)));
        assert_eq!(parse_hex("8a8f9c"), Some(Color32::from_rgb(138, 143, 156)));
        assert_eq!(parse_hex("nope"), None);
        assert_eq!(parse_hex("#123"), None);
        // 恰好 6 字节但含多字节字符：旧实现 &s[0..2] 落在汉字中间会 panic。
        assert_eq!(parse_hex("红abc"), None);
        let c = Color32::from_rgb(12, 34, 56);
        assert_eq!(parse_hex(&to_hex(c)), Some(c));
    }

    #[test]
    fn accent_round_trip() {
        for a in AccentTheme::ALL {
            assert_eq!(AccentTheme::parse(a.key()), a);
        }
        assert_eq!(AccentTheme::parse("unknown"), AccentTheme::Red);
    }

    #[test]
    fn accent_alpha_preserves_rgb() {
        let a = AccentTheme::Red;
        let faded = a.accent_alpha(120);
        let base = a.accent();
        // Color32 内部为预乘存储，取回非预乘值后 RGB 应保持不变（允许 1~2 的取整误差）
        let [r, g, b, alpha] = faded.to_srgba_unmultiplied();
        assert!((r as i16 - base.r() as i16).abs() <= 2, "red 通道应保持");
        assert!((g as i16 - base.g() as i16).abs() <= 2, "green 通道应保持");
        assert!((b as i16 - base.b() as i16).abs() <= 2, "blue 通道应保持");
        assert_eq!(alpha, 120);
    }

    #[test]
    fn mix_endpoints() {
        assert_eq!(mix(Color32::BLACK, Color32::WHITE, 0.0), Color32::BLACK);
        assert_eq!(mix(Color32::BLACK, Color32::WHITE, 1.0), Color32::WHITE);
    }

    #[test]
    fn auto_sing_color_is_vivid_and_distinct() {
        // 低饱和灰种子也应派生出高饱和、且与一个中性底色明显不同的醒目扫色。
        let seed = Color32::from_rgb(120, 118, 121);
        let dark_sing = auto_sing_color(seed, true);
        let [_, s, l] = rgb_to_hsl(dark_sing);
        assert!(s >= 0.60, "自动扫色应有较高饱和度，实际 {s:.2}");
        assert!(l >= 0.55, "深色主题下自动扫色应偏亮，实际 {l:.2}");
        let base = Color32::from_rgb(138, 143, 156);
        let dist = (dark_sing.r() as i16 - base.r() as i16).abs()
            + (dark_sing.g() as i16 - base.g() as i16).abs()
            + (dark_sing.b() as i16 - base.b() as i16).abs();
        assert!(dist > 90, "扫色应与底色明显不同，实际通道差和 {dist}");
        // 浅色主题下应压暗以保证对比。
        let light_sing = auto_sing_color(seed, false);
        let [_, _, ll] = rgb_to_hsl(light_sing);
        assert!(ll < 0.55, "浅色主题下自动扫色应偏暗，实际 {ll:.2}");
    }

    #[test]
    fn lyric_base_is_readable_in_both_themes() {
        // 浅色主题：浅灰预设底色必须压成深色墨字，否则在浅色封面背景上看不清。
        let light_base = resolve_lyric_base("#8a8f9c", false);
        let [_, _, light_l] = rgb_to_hsl(light_base);
        assert!(light_l <= 0.27, "浅色主题底色应压暗，实际亮度 {light_l:.2}");
        // 深色主题：浅灰底色提亮到清晰区间。
        let dark_base = resolve_lyric_base("#8a8f9c", true);
        let [_, _, dark_l] = rgb_to_hsl(dark_base);
        assert!(dark_l >= 0.79, "深色主题底色应提亮，实际亮度 {dark_l:.2}");
        // 空配置 / auto 走主题自适应默认值，两主题对比明显。
        let auto_light = resolve_lyric_base("auto", false);
        let auto_dark = resolve_lyric_base("auto", true);
        assert!(
            auto_light.r() < auto_dark.r(),
            "自动底色浅色主题应比深色主题暗"
        );
        // 已是深色/浅色的值不应被反向处理。
        let keep_dark = resolve_lyric_base("#20242e", false);
        let [_, _, keep_l] = rgb_to_hsl(keep_dark);
        assert!(keep_l <= 0.27, "本就够暗的底色应保持，实际 {keep_l:.2}");
    }

    #[test]
    fn blur_samples_are_normalized_and_monotonic() {
        // 任意强度下权重和都应为 1（保证叠加后整体透明度不失真）。
        for strength in [0.0, 0.3, 0.7, 1.0, 2.0, -1.0] {
            let samples = blur_samples(strength);
            let sum: f32 = samples.iter().map(|s| s.2).sum();
            assert!(
                (sum - 1.0).abs() < 0.001,
                "强度 {strength} 权重和应归一，实际 {sum}"
            );
            assert!(!samples.is_empty(), "任何强度都至少要有一个采样点");
        }
        // 0 强度退化为单个中心点：无偏移、全权重。
        let zero = blur_samples(0.0);
        assert_eq!(zero.len(), 1);
        assert_eq!(zero[0], (0.0, 0.0, 1.0));
        // 强度越大，采样点的最大偏移半径越大（越虚）。
        let max_offset = |s: f32| {
            blur_samples(s)
                .iter()
                .map(|(dx, dy, _)| (dx * dx + dy * dy).sqrt())
                .fold(0.0_f32, f32::max)
        };
        assert!(max_offset(1.0) > max_offset(0.2), "满强度应有更大模糊半径");
    }

    #[test]
    fn cached_kernels_are_normalized() {
        let sum5: f32 = KERNEL_5.iter().sum();
        let sum3: f32 = KERNEL_3.iter().sum();
        assert!((sum5 - 1.0).abs() < 0.0005, "5x5 核应归一：{sum5}");
        assert!((sum3 - 1.0).abs() < 0.0005, "3x3 核应归一：{sum3}");
        // 轻量核覆盖半径不小于 full 核，保证远行虚化范围不变小。
        let full = samples_from(&KERNEL_5, 5, 3.5);
        let lite = samples_from(&KERNEL_3, 3, 7.0);
        let reach = |s: &[(f32, f32, f32)]| {
            s.iter()
                .map(|(dx, dy, _)| (dx * dx + dy * dy).sqrt())
                .fold(0.0_f32, f32::max)
        };
        assert!(reach(&lite) >= reach(&full) - 0.01);
    }

    #[test]
    fn depth_blur_increases_with_distance_and_fades_out() {
        // 近处轻虚、清晰；越远越糊、越淡，到视野尽头彻底融入背景。
        let (b0, a0) = super::depth_blur_style(0.0, 1.0);
        let (b1, a1) = super::depth_blur_style(1.0, 1.0);
        let (b2, a2) = super::depth_blur_style(2.0, 1.0);
        let (b3, a3) = super::depth_blur_style(3.2, 1.0);
        assert!(b1 > b0 && b2 > b1 && b3 >= b2, "模糊应随距离单调增强");
        assert!(a0 > a1 && a1 > a2 && a2 > a3, "透明度应随距离单调降低");
        assert!(a3 <= 0.001, "视野尽头 alpha 应趋近 0（融入背景）");
        // 强度为 0 时任何距离都不产生模糊（调用方此时不会启用本函数）。
        let (bz, _) = super::depth_blur_style(3.0, 0.0);
        assert_eq!(bz, 0.0);
    }

    #[test]
    fn dark_hour_boundaries() {
        // 19:00 起算夜间，07:00 回到白天
        assert!(is_dark_hour(6), "06:59 仍是夜间");
        assert!(!is_dark_hour(7), "07:00 起为白天");
        assert!(!is_dark_hour(12));
        assert!(!is_dark_hour(18));
        assert!(is_dark_hour(19));
        assert!(is_dark_hour(23));
        assert!(is_dark_hour(0));
    }

    #[test]
    fn theme_mode_round_trip() {
        for mode in ThemeMode::ALL {
            assert_eq!(ThemeMode::parse(mode.key()), mode);
        }
        assert_eq!(ThemeMode::parse("nope"), ThemeMode::Dark);
        assert!(!resolve_dark(ThemeMode::Light));
        assert!(resolve_dark(ThemeMode::Dark));
    }

    #[test]
    fn palette_lerp_endpoints() {
        let d = Palette::dark();
        let l = Palette::light();
        let at0 = Palette::lerp(d, l, 0.0);
        assert_eq!(at0.bg.r(), d.bg.r());
        let at1 = Palette::lerp(d, l, 1.0);
        assert!(at1.bg.r() >= l.bg.r().saturating_sub(1));
        assert!(at1.dark == l.dark);
    }

    #[test]
    fn viewport_scale_disabled_resets_zoom() {
        let ctx = egui::Context::default();
        ctx.set_zoom_factor(1.4);
        apply_viewport_scale(&ctx, false);
        assert!((ctx.zoom_factor() - 1.0).abs() < 0.001);
    }

    #[test]
    fn aurora_easing_is_bounded_and_monotonic() {
        let ease = ease_in_out as fn(f32) -> f32;
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert_eq!(ease(-1.0), 0.0);
        assert_eq!(ease(2.0), 1.0);
        assert!(ease(0.25) < ease(0.5));
        assert!(ease(0.5) < ease(0.75));
    }

    #[test]
    fn aurora_slide_directions_are_mirrored() {
        let travel = 100.0 * AURORA_TRAVEL_RATIO;
        let (old, new) = slide_offsets(0.0, 1, 100.0);
        assert!(old.abs() < 0.001);
        assert!((new - travel).abs() < 0.001, "下一曲应从右侧入场");
        let (old, new) = slide_offsets(1.0, 1, 100.0);
        assert!((old + travel).abs() < 0.001, "下一曲旧光团应左移出场");
        assert!(new.abs() < 0.001);
        let (old, new) = slide_offsets(0.0, -1, 100.0);
        assert!(old.abs() < 0.001);
        assert!((new + travel).abs() < 0.001, "上一曲应从左侧入场");
        let (old, new) = slide_offsets(1.0, -1, 100.0);
        assert!((old - travel).abs() < 0.001, "上一曲旧光团应右移出场");
        assert!(new.abs() < 0.001);
    }
}
