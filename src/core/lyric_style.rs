//! 歌词样式配置（对齐 BetterLyrics 的 `LyricsStyleSettings`）。
//!
//! 这里把播放页歌词的外观参数收拢为一个可独立落盘的结构，字段与 BetterLyrics
//! 的歌词样式设置一一对应，便于「设置项 → 渲染」一一映射、所见即所得。
//! 所有字段都带 serde 默认值，旧配置缺少该表时自动补齐，不破坏已有用户配置。
//!
//! 说明：拼音 / 译文两类字段按用户要求「UI 照做但标注待接入」——数据模型保留，
//! 但当前歌词源（LRC）不含拼音/译文分层，渲染层暂不消费这几项。

use serde::{Deserialize, Serialize};

/// 文本对齐方式（对应 BetterLyrics `TextAlignmentType`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    /// 左右交替对齐（BetterLyrics `LeftRight`）：奇数行左、偶数行右，逐行交替。
    Justify,
}

impl TextAlign {
    pub fn label(self) -> &'static str {
        match self {
            TextAlign::Left => "左对齐",
            TextAlign::Center => "居中",
            TextAlign::Right => "右对齐",
            TextAlign::Justify => "左右交替",
        }
    }
    pub const ALL: [TextAlign; 4] = [
        TextAlign::Left,
        TextAlign::Center,
        TextAlign::Right,
        TextAlign::Justify,
    ];
}

/// 歌词排版方向（`LyricsLayoutOrientation`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LayoutOrientation {
    #[default]
    Horizontal,
    Vertical,
}

impl LayoutOrientation {
    pub fn label(self) -> &'static str {
        match self {
            LayoutOrientation::Horizontal => "横排",
            LayoutOrientation::Vertical => "竖排",
        }
    }
    pub const ALL: [LayoutOrientation; 2] =
        [LayoutOrientation::Horizontal, LayoutOrientation::Vertical];
}

/// 布局模式（`LyricsLayoutMode`）：连续流动 / 固定行槽位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LayoutMode {
    #[default]
    Continuous,
    FixedRows,
}

impl LayoutMode {
    pub fn label(self) -> &'static str {
        match self {
            LayoutMode::Continuous => "连续滚动",
            LayoutMode::FixedRows => "固定行",
        }
    }
    pub const ALL: [LayoutMode; 2] = [LayoutMode::Continuous, LayoutMode::FixedRows];
}

/// 字重 11 档（`LyricsFontWeight`），索引 0..10 对应 Thin..ExtraBlack。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontWeight {
    Thin,
    ExtraLight,
    Light,
    SemiLight,
    Normal,
    Medium,
    SemiBold,
    #[default]
    Bold,
    ExtraBold,
    Black,
    ExtraBlack,
}

impl FontWeight {
    pub const ALL: [FontWeight; 11] = [
        FontWeight::Thin,
        FontWeight::ExtraLight,
        FontWeight::Light,
        FontWeight::SemiLight,
        FontWeight::Normal,
        FontWeight::Medium,
        FontWeight::SemiBold,
        FontWeight::Bold,
        FontWeight::ExtraBold,
        FontWeight::Black,
        FontWeight::ExtraBlack,
    ];
    pub fn label(self) -> &'static str {
        match self {
            FontWeight::Thin => "极细",
            FontWeight::ExtraLight => "超细",
            FontWeight::Light => "细",
            FontWeight::SemiLight => "次细",
            FontWeight::Normal => "常规",
            FontWeight::Medium => "中等",
            FontWeight::SemiBold => "次粗",
            FontWeight::Bold => "粗",
            FontWeight::ExtraBold => "超粗",
            FontWeight::Black => "特粗",
            FontWeight::ExtraBlack => "极粗",
        }
    }
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|w| *w == self).unwrap_or(7)
    }
    /// 是否渲染为粗体：Normal(4) 及以上走粗体字族（与 BetterLyrics 默认 Bold 一致）。
    /// 渲染层通过 `font_for_weight` 按档位选族，本方法供外部判断使用。
    #[allow(dead_code)]
    pub fn is_bold(self) -> bool {
        self.index() >= 7
    }
}

/// 字体颜色模式（`LyricsFontColorType`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FontColorType {
    /// 自适应彩色：跟随封面/主题取色
    AdaptiveColored,
    /// 自适应灰度：跟随主题的明度灰阶
    #[default]
    AdaptiveGrayed,
    /// 自定义颜色
    Custom,
}

impl FontColorType {
    pub const ALL: [FontColorType; 3] = [
        FontColorType::AdaptiveColored,
        FontColorType::AdaptiveGrayed,
        FontColorType::Custom,
    ];
    pub fn label(self) -> &'static str {
        match self {
            FontColorType::AdaptiveColored => "自适应彩色",
            FontColorType::AdaptiveGrayed => "自适应灰度",
            FontColorType::Custom => "自定义",
        }
    }
}

/// 歌词层类型：原文（Primary）/ 译文（Secondary）/ 拼音（Tertiary）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LyricLayer {
    /// 原文歌词
    #[default]
    Primary,
    /// 译文歌词（待接入：LRC 无译文分层）
    Secondary,
    /// 拼音歌词（待接入：LRC 无拼音分层）
    Tertiary,
}

impl LyricLayer {
    pub fn label(self) -> &'static str {
        match self {
            LyricLayer::Primary => "原文",
            LyricLayer::Secondary => "译文（待接入）",
            LyricLayer::Tertiary => "拼音（待接入）",
        }
    }
}

/// 歌词样式完整配置。默认值严格对齐 BetterLyrics `LyricsStyleSettings`。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricStyleConfig {
    // ---- 字号 ----
    /// 动态字号（跟随窗口缩放），开启时下面三档字号控件禁用
    pub dynamic_font_size: bool,
    /// 拼音字号 12~256（待接入）
    pub phonetic_font_size: u16,
    /// 原文字号 12~256
    pub original_font_size: u16,
    /// 译文字号 12~256（待接入）
    pub translated_font_size: u16,

    // ---- 透明度 ----
    /// 拼音透明度 0~100（待接入）
    pub phonetic_opacity: u8,
    /// 已播原文透明度 0~100
    pub played_opacity: u8,
    /// 未播原文透明度 0~100
    pub unplayed_opacity: u8,
    /// 译文透明度 0~100（待接入）
    pub translated_opacity: u8,

    // ---- 对齐与方向 ----
    pub alignment: TextAlign,
    /// 使用歌词内嵌的时间戳对齐（BetterLyrics `UseInternalLyricsAlignment`）
    pub use_internal_alignment: bool,
    pub orientation: LayoutOrientation,
    /// 层绘制顺序：数组内从先绘制（底）到后绘制（顶）
    pub layer_order: [LyricLayer; 3],
    /// 自动换行
    pub auto_wrap: bool,

    // ---- 布局模式 ----
    pub layout_mode: LayoutMode,
    /// 当前行顶部位置百分比 1~99（连续模式）
    pub playing_line_top_offset: u8,
    /// 固定行数 1~10
    pub fixed_row_count: u8,
    /// 有辅助内容时的固定行数 1~10（待接入）
    pub fixed_row_count_with_aux: u8,
    /// 播放行所在槽位（1-based）
    pub fixed_row_playing_position: u8,
    /// 固定行拼音比例 20~100%（待接入）
    pub fixed_row_phonetic_ratio: u8,
    /// 固定行译文比例 20~100%（待接入）
    pub fixed_row_translation_ratio: u8,

    // ---- 行距 ----
    /// 整体行距倍率 0~2x
    pub line_overall_spacing: f32,
    /// 行内间距倍率 -0.1~2x
    pub line_inner_spacing: f32,

    // ---- 字体 ----
    /// CJK 字体（字体名，空表示默认）
    pub cjk_font_family: String,
    /// 西文字体（字体名，空表示默认）
    pub western_font_family: String,
    pub font_weight: FontWeight,
    /// 描边宽度 0~10
    pub font_stroke_width: u8,

    // ---- 字体颜色：5 组 × (模式 + 自定义色) ----
    /// 背景字（非当前行）颜色
    pub bg_color_type: FontColorType,
    pub custom_bg_color: String,
    /// 当前行已播（扫色）
    pub played_fg_color_type: FontColorType,
    pub custom_played_fg_color: String,
    /// 当前行未播
    pub unplayed_fg_color_type: FontColorType,
    pub custom_unplayed_fg_color: String,
    /// 已播描边
    pub played_stroke_color_type: FontColorType,
    pub custom_played_stroke_color: String,
    /// 未播描边
    pub unplayed_stroke_color_type: FontColorType,
    pub custom_unplayed_stroke_color: String,
}

impl Default for LyricStyleConfig {
    fn default() -> Self {
        Self {
            dynamic_font_size: true,
            phonetic_font_size: 12,
            original_font_size: 24,
            translated_font_size: 12,
            phonetic_opacity: 60,
            played_opacity: 100,
            unplayed_opacity: 30,
            translated_opacity: 60,
            alignment: TextAlign::Left,
            use_internal_alignment: true,
            orientation: LayoutOrientation::Horizontal,
            layer_order: [
                LyricLayer::Tertiary,
                LyricLayer::Primary,
                LyricLayer::Secondary,
            ],
            auto_wrap: true,
            layout_mode: LayoutMode::Continuous,
            playing_line_top_offset: 50,
            fixed_row_count: 5,
            fixed_row_count_with_aux: 1,
            fixed_row_playing_position: 3,
            fixed_row_phonetic_ratio: 55,
            fixed_row_translation_ratio: 70,
            line_overall_spacing: 0.5,
            line_inner_spacing: 0.1,
            cjk_font_family: String::new(),
            western_font_family: String::new(),
            font_weight: FontWeight::Bold,
            font_stroke_width: 0,
            bg_color_type: FontColorType::AdaptiveGrayed,
            custom_bg_color: "#ffffff".to_string(),
            // 默认走自适应彩色，保持「自动扫色跟随封面」的既有体验
            // （BetterLyrics 默认 AdaptiveGrayed，但其灰度调色板本身就是彩色派生的）。
            played_fg_color_type: FontColorType::AdaptiveColored,
            custom_played_fg_color: "#ffffff".to_string(),
            unplayed_fg_color_type: FontColorType::AdaptiveGrayed,
            custom_unplayed_fg_color: "#ffffff".to_string(),
            played_stroke_color_type: FontColorType::AdaptiveGrayed,
            custom_played_stroke_color: "#ffffff".to_string(),
            unplayed_stroke_color_type: FontColorType::AdaptiveGrayed,
            custom_unplayed_stroke_color: "#ffffff".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_betterlyrics() {
        let c = LyricStyleConfig::default();
        assert!(c.dynamic_font_size);
        assert_eq!(c.original_font_size, 24);
        assert_eq!(c.played_opacity, 100);
        assert_eq!(c.unplayed_opacity, 30);
        assert_eq!(c.alignment, TextAlign::Left);
        assert_eq!(c.layout_mode, LayoutMode::Continuous);
        assert_eq!(c.playing_line_top_offset, 50);
        assert_eq!(c.font_weight, FontWeight::Bold);
        assert_eq!(c.font_weight.index(), 7);
        assert!(c.font_weight.is_bold());
    }

    #[test]
    fn serde_roundtrip() {
        let mut c = LyricStyleConfig::default();
        c.original_font_size = 36;
        c.alignment = TextAlign::Center;
        c.font_weight = FontWeight::Thin;
        c.custom_played_fg_color = "#ff0000".to_string();
        let s = toml::to_string_pretty(&c).unwrap();
        let back: LyricStyleConfig = toml::from_str(&s).unwrap();
        assert_eq!(back.original_font_size, 36);
        assert_eq!(back.alignment, TextAlign::Center);
        assert_eq!(back.font_weight, FontWeight::Thin);
        assert_eq!(back.custom_played_fg_color, "#ff0000");
    }

    #[test]
    fn serde_missing_fields_use_defaults() {
        // 只有部分字段的旧表，其余字段应自动取默认值
        let s = "original_font_size = 40\nalignment = \"Center\"\n";
        let c: LyricStyleConfig = toml::from_str(s).unwrap();
        assert_eq!(c.original_font_size, 40);
        assert_eq!(c.alignment, TextAlign::Center);
        assert_eq!(c.unplayed_opacity, 30);
        assert_eq!(c.font_weight, FontWeight::Bold);
    }
}
