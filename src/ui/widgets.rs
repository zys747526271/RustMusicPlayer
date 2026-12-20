//! 通用控件：全部用 egui 基础图元手绘，保持同一套圆角/留白/动效语言。

use crate::icons::{self, Icon};
use crate::theme::{self, Palette};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, FontId, Layout, Rect, Sense, Stroke, StrokeKind, Vec2,
    pos2, vec2,
};

/// 图标按钮：固定命中区 + 悬停底色，返回是否点击。
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    box_size: f32,
    icon_size: f32,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(box_size, box_size), Sense::click());
    let hovered = response.hovered();
    if hovered && hover_bg.a() > 0 {
        ui.painter()
            .rect_filled(rect, CornerRadius::same((box_size * 0.28) as u8), hover_bg);
    }
    let tint = if hovered {
        theme::mix(color, Color32::WHITE, 0.45)
    } else {
        color
    };
    icons::paint(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(icon_size)),
        icon,
        tint,
    );
    response.clone().on_hover_cursor(CursorIcon::PointingHand);
    if !tooltip.is_empty() {
        response.clone().on_hover_text(tooltip);
    }
    response.clicked()
}

/// 按钮风格
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    /// 强调色实心（每个页面最多一个）
    Primary,
    /// 深色描边
    Secondary,
    /// 纯文字
    Ghost,
}

/// 文字按钮，返回是否点击。
pub fn button(
    ui: &mut egui::Ui,
    label: &str,
    kind: ButtonKind,
    p: Palette,
    accent: Color32,
) -> bool {
    let font = FontId::proportional(12.5);
    let metrics = theme::elided(ui, label, font, p.text, 420.0);
    let width = metrics.size().x
        + if kind == ButtonKind::Ghost {
            16.0
        } else {
            30.0
        };
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let hovered = response.hovered();
    match kind {
        ButtonKind::Primary => {
            let bg = if hovered {
                theme::mix(accent, Color32::WHITE, 0.16)
            } else {
                accent
            };
            ui.painter().rect_filled(rect, theme::RADIUS, bg);
        }
        ButtonKind::Secondary => {
            ui.painter().rect_filled(
                rect,
                theme::RADIUS,
                if hovered {
                    theme::button_fill_hover(p, accent)
                } else {
                    theme::button_fill(p)
                },
            );
            ui.painter().rect_stroke(
                rect,
                theme::RADIUS,
                Stroke::new(1.0, p.hairline),
                StrokeKind::Inside,
            );
        }
        ButtonKind::Ghost => {
            // 常驻浅底（仿 Apple secondary 按钮），hover 时再深一档，
            // 让"看起来像按钮"的控件在明暗主题下都能一眼认出可点击。
            ui.painter().rect_filled(
                rect,
                theme::RADIUS,
                if hovered {
                    theme::button_fill_hover(p, accent)
                } else {
                    theme::button_fill(p)
                },
            );
        }
    }
    let color = match kind {
        ButtonKind::Primary => Color32::from_rgb(13, 15, 20),
        ButtonKind::Secondary => p.text,
        ButtonKind::Ghost => p.text,
    };
    theme::text_center(ui.painter(), ui, rect, label, 12.5, color);
    response.clone().on_hover_cursor(CursorIcon::PointingHand);
    response.clicked()
}

/// Apple 风格分段控件（segmented control）：一条浅灰轨道把 N 段框成整体，
/// 选中段浮起（浅色白底 / 深色高亮底）+ 单行居中文字，未选中段 hover 淡显。
///
/// 用于统一「播放页/歌词设置」「音效/均衡器」「曲目匹配」「全局设置」「听歌统计」
/// 等页面的顶部切换。宽度自动铺满可用宽度，返回新选中项索引。
pub fn segmented_apple(
    ui: &mut egui::Ui,
    id_salt: &str,
    labels: &[&str],
    selected: usize,
    p: Palette,
    accent: Color32,
) -> Option<usize> {
    segmented_apple_ex(ui, id_salt, labels, selected, p, accent, true, "")
}

/// 可禁用的 Apple 分段控件：`enabled=false` 时整体置灰、不可点击，悬停显示 `disabled_tip`。
/// 用于「竖排时对齐方式不生效」这类需要保留结构但暂不可选的控件。
#[allow(clippy::too_many_arguments)]
pub fn segmented_apple_ex(
    ui: &mut egui::Ui,
    id_salt: &str,
    labels: &[&str],
    selected: usize,
    p: Palette,
    accent: Color32,
    enabled: bool,
    disabled_tip: &str,
) -> Option<usize> {
    if labels.is_empty() {
        return None;
    }
    // 严格使用可用宽度：不再用 180px 兜底反向撑大父容器（设置窗体曾被滑条/分段撑宽）。
    let seg_w = ui.available_width().max(120.0);
    let seg_h = 36.0;
    let (seg_rect, _) = ui.allocate_exact_size(vec2(seg_w, seg_h), Sense::hover());
    // 轨道：与按钮同款的浅灰底，明暗主题自动适配；禁用时整体减淡。
    let track = if enabled {
        theme::button_fill(p)
    } else {
        theme::with_alpha(theme::button_fill(p), 110)
    };
    ui.painter().rect_filled(seg_rect, theme::RADIUS, track);
    let pad = 3.0;
    let count = labels.len() as f32;
    let cell_w = (seg_w - pad * 2.0) / count;
    let mut changed = None;
    for (i, label) in labels.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(
                seg_rect.left() + pad + cell_w * i as f32,
                seg_rect.top() + pad,
            ),
            vec2(cell_w, seg_h - pad * 2.0),
        );
        let response = ui
            .interact(
                cell,
                ui.scope_id().with(("seg_apple", id_salt, i)),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
        let response = if enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else if !disabled_tip.is_empty() {
            response.on_hover_text(disabled_tip)
        } else {
            response
        };
        let active = selected == i;
        if active {
            let raised = if p.dark {
                p.card_active
            } else {
                Color32::WHITE
            };
            let raised = if enabled {
                raised
            } else {
                theme::with_alpha(raised, 90)
            };
            ui.painter().rect_filled(cell, theme::RADIUS - 4.0, raised);
            ui.painter().rect_stroke(
                cell,
                theme::RADIUS - 4.0,
                Stroke::new(0.5, p.hairline),
                StrokeKind::Inside,
            );
        } else if enabled && response.hovered() {
            ui.painter()
                .rect_filled(cell, theme::RADIUS - 4.0, p.hover_wash());
        }
        let color = if !enabled {
            theme::with_alpha(p.text_dim, 170)
        } else if active {
            accent
        } else {
            p.text_muted
        };
        // 段格太窄时（窄屏 + 多段）标签字号自适应收缩，不溢出段格。
        let label_size = theme::fitted_size(ui, label, 12.0, cell_w - 6.0, 0.7);
        theme::text_center(ui.painter(), ui, cell, label, label_size, color);
        if enabled && response.clicked() {
            changed = Some(i);
        }
    }
    changed
}

/// 分段控件（列表/网格、歌词/队列）。返回新选中项。
pub fn segmented(
    ui: &mut egui::Ui,
    items: &[(Icon, &str)],
    selected: usize,
    item_width: f32,
    p: Palette,
    accent: Color32,
) -> Option<usize> {
    let height = 30.0;
    let total = item_width * items.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(total, height), Sense::hover());
    ui.painter().rect_filled(rect, theme::RADIUS, p.card);
    let mut clicked = None;
    for (i, (icon, label)) in items.iter().enumerate() {
        let cell = Rect::from_min_size(
            pos2(rect.left() + item_width * i as f32, rect.top()),
            vec2(item_width, height),
        );
        let response = ui
            .interact(cell, ui.scope_id().with(("seg", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let active = i == selected;
        if active {
            ui.painter().rect_filled(
                cell.shrink(3.0),
                theme::RADIUS,
                if p.card_active == p.card {
                    theme::with_opacity(accent, 0.18)
                } else {
                    p.card_active
                },
            );
        } else if response.hovered() {
            ui.painter()
                .rect_filled(cell.shrink(3.0), theme::RADIUS, p.hover_wash());
        }
        let color = if active { accent } else { p.text_muted };
        let icon_size = 14.0;
        if label.is_empty() {
            icons::paint(
                ui.painter(),
                Rect::from_center_size(cell.center(), Vec2::splat(icon_size)),
                *icon,
                color,
            );
        } else {
            let text_galley = theme::elided(ui, label, FontId::proportional(12.0), color, 80.0);
            let text_w = text_galley.size().x;
            let content_w = icon_size + 6.0 + text_w;
            let start = cell.center().x - content_w / 2.0;
            icons::paint(
                ui.painter(),
                Rect::from_center_size(
                    pos2(start + icon_size / 2.0, cell.center().y),
                    Vec2::splat(icon_size),
                ),
                *icon,
                color,
            );
            let y = cell.center().y - text_galley.size().y / 2.0;
            ui.painter()
                .galley(pos2(start + icon_size + 6.0, y), text_galley, color);
        }
        if response.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// 按流式布局放置的滑块（内部分配固定宽高）
// 数值范围、配色与交互标志均为独立入参，调用点清晰度优先。
#[allow(clippy::too_many_arguments)]
pub fn slider_row(
    ui: &mut egui::Ui,
    value: f32,
    min: f32,
    max: f32,
    width: f32,
    p: Palette,
    accent: Color32,
    always_handle: bool,
) -> Option<f32> {
    // 每个滑杆用 Ui 的自动 ID：同一作用域内多个 slider_row（例如十段均衡器）
    // 若都取 scope_id().with("slider_row") 会撞 ID，egui 会在界面画红色冲突框。
    let id = ui.next_auto_id();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    slider_at(ui, id, rect, value, min, max, p, accent, always_handle)
}

/// 滑块交互结果：`value` 是当前值，`released` 表示这一帧松手（点击或拖动结束）。
///
/// 拖动中 `released == false`，调用方只更新显示、不要执行 seek / 落盘等重操作。
#[derive(Clone, Copy, Debug)]
pub struct SliderFeedback {
    pub value: f32,
    pub released: bool,
}

/// 在指定矩形内绘制滑块（用于播放条这种绝对定位的布局）。
#[allow(clippy::too_many_arguments)]
pub fn slider_at_feedback(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    value: f32,
    min: f32,
    max: f32,
    p: Palette,
    accent: Color32,
    always_handle: bool,
) -> Option<SliderFeedback> {
    let response = ui
        .interact(rect, id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let ratio = if (max - min).abs() < f32::EPSILON {
        0.0
    } else {
        ((value - min) / (max - min)).clamp(0.0, 1.0)
    };
    let active = response.hovered() || response.dragged();
    let bar_h = if active { 4.0 } else { 3.0 };
    let y = rect.center().y;
    let radius = bar_h / 2.0;
    let painter = ui.painter();
    painter.rect_filled(
        Rect::from_min_max(
            pos2(rect.left(), y - bar_h / 2.0),
            pos2(rect.right(), y + bar_h / 2.0),
        ),
        radius,
        p.track,
    );
    let fill_right = rect.left() + rect.width() * ratio;
    if ratio > 0.0 {
        painter.rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), y - bar_h / 2.0),
                pos2(fill_right, y + bar_h / 2.0),
            ),
            radius,
            accent,
        );
    }
    if active || always_handle {
        painter.circle_filled(pos2(fill_right, y), 6.0, Color32::WHITE);
        painter.circle_stroke(
            pos2(fill_right, y),
            6.0,
            Stroke::new(1.0, theme::with_alpha(accent, 120)),
        );
    }
    // drag_stopped 的那一帧 clicked/dragged 都为 false，必须单独纳入守卫，
    // 否则松手位置不会被提交，拖动就永远无法真正 seek。
    if response.clicked() || response.dragged() || response.drag_stopped() {
        // 指针可能在拖动中移出滑块矩形，此时沿用传入的 value，松手仍能提交。
        let value = response
            .interact_pointer_pos()
            .map(|pos| {
                let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                min + t * (max - min)
            })
            .unwrap_or(value);
        let released = response.drag_stopped() || response.clicked();
        return Some(SliderFeedback { value, released });
    }
    None
}

/// 只关心数值的调用方（音量 / EQ / 歌词偏移）沿用旧接口。
#[allow(clippy::too_many_arguments)]
pub fn slider_at(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    value: f32,
    min: f32,
    max: f32,
    p: Palette,
    accent: Color32,
    always_handle: bool,
) -> Option<f32> {
    slider_at_feedback(ui, id, rect, value, min, max, p, accent, always_handle)
        .map(|feedback| feedback.value)
}

/// 圆角卡片容器。宽度固定为 `width`（内容列宽 = width - 40），
/// 用固定宽度的子 Ui 承载内容，避免卡片被内容反向撑开或缩窄。
pub fn card(ui: &mut egui::Ui, p: Palette, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    let inner = (width - 40.0).max(200.0);
    egui::Frame::new()
        .fill(p.card)
        .corner_radius(theme::RADIUS)
        .stroke(Stroke::new(1.0, p.divider))
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                vec2(inner, 0.0),
                Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(inner);
                    add(ui);
                },
            );
        });
}

/// 空状态：圆形图标 + 主文案 + 次文案
pub fn empty_state(
    ui: &mut egui::Ui,
    icon: Icon,
    title: &str,
    hint: &str,
    p: Palette,
    accent: Color32,
) {
    let rect = ui.available_rect_before_wrap();
    let center = pos2(
        rect.center().x,
        rect.top() + (rect.height() * 0.38).max(90.0),
    );
    ui.painter()
        .circle_filled(center, 38.0, theme::with_opacity(accent, 0.10));
    icons::paint(
        ui.painter(),
        Rect::from_center_size(center, Vec2::splat(30.0)),
        icon,
        theme::with_opacity(accent, 0.85),
    );
    let title_galley = theme::elided(ui, title, FontId::proportional(13.5), p.text_muted, 360.0);
    ui.painter().galley(
        pos2(center.x - title_galley.size().x / 2.0, center.y + 52.0),
        title_galley,
        p.text_muted,
    );
    if !hint.is_empty() {
        let hint_galley = theme::elided(ui, hint, FontId::proportional(11.5), p.text_dim, 360.0);
        ui.painter().galley(
            pos2(center.x - hint_galley.size().x / 2.0, center.y + 74.0),
            hint_galley,
            p.text_dim,
        );
    }
    // 占位，避免后续布局与空状态重叠
    ui.allocate_space(vec2(rect.width(), rect.height() - 8.0));
}

/// 居中对齐的图标 + 文本行（用于播放条按钮等）
pub fn icon_label(ui: &egui::Ui, rect: Rect, icon: Icon, label: &str, color: Color32) {
    let galley = theme::elided(ui, label, FontId::proportional(12.0), color, 120.0);
    let content_w = 16.0 + 6.0 + galley.size().x;
    let start = rect.center().x - content_w / 2.0;
    icons::paint(
        ui.painter(),
        Rect::from_center_size(pos2(start + 8.0, rect.center().y), Vec2::splat(16.0)),
        icon,
        color,
    );
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(start + 22.0, y), galley, color);
}

/// 开关（38×21 胶囊 + 圆点）。返回是否被点击切换。
pub fn switch(ui: &mut egui::Ui, value: bool, p: Palette, accent: Color32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 21.0), Sense::click());
    let radius = 10.5;
    let bg = if value {
        accent
    } else if p.dark {
        p.card_active
    } else {
        p.track
    };
    ui.painter().rect_filled(rect, radius, bg);
    let knob_x = if value {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    ui.painter()
        .circle_filled(pos2(knob_x, rect.center().y), 8.0, Color32::WHITE);
    response.clone().on_hover_cursor(CursorIcon::PointingHand);
    response.clicked()
}
