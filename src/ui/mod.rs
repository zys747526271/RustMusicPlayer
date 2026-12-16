//! UI 基础设施层：主题配色、图标绘制、字体、通用控件与窗口辅助。
//!
//! 只提供「可复用的绘制能力」，具体页面在 `app` 层组合。

pub(crate) mod fonts;
pub(crate) mod icons;
pub(crate) mod theme;
pub(crate) mod widgets;
pub(crate) mod wnd;
