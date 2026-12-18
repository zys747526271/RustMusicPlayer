//! 自绘标题栏与窗口缩放热区。
//!
//! 去掉系统标题栏后由应用自己提供：
//! - 左侧：应用标记（点击回音乐库）+ 当前页标题；播放页时改为「收起」箭头。
//! - 中间：空白区可拖动窗口，双击最大化/还原。
//! - 右侧：最小化 / 最大化 / 关闭，关闭按钮悬停变红（与 Windows 一致）。
//! - 窗口四边与四角 5~9px 热区触发系统缩放（无边框窗口需要自己提供）。

use super::*;
use eframe::egui::{ResizeDirection, ViewportCommand};

impl MusicApp {
    pub(super) fn draw_titlebar(&mut self, ui: &mut egui::Ui, full: Rect) {
        let ctx = ui.ctx().clone();
        let p = self.p();
        let accent = self.accent();
        let playing = self.view == View::Playing;
        let bar = Rect::from_min_size(full.min, vec2(full.width(), TITLEBAR_H));

        if !playing {
            // 标题栏比背景略亮一点点，和内容卡片形成层次（无描边）
            ui.painter().rect_filled(bar, 0.0, p.bg);
        } else {
            // 播放页：整窗同一张极光，标题栏不再铺半透明条，避免横向割裂
        }

        let buttons_w = 44.0 * 3.0;
        // 顶部常驻全局搜索框（短），占据标题区中段；拖动区从其右侧开始，互不抢交互。
        // 左侧为前进/后退预留 68px，避免与全局导航按钮重叠。
        let search_left = bar.left() + 218.0;
        let search_w = 220.0;
        let drag_rect = Rect::from_min_max(
            pos2(search_left + search_w + 8.0, bar.top()),
            pos2(bar.right() - buttons_w, bar.bottom()),
        );
        let drag = ui.interact(
            drag_rect,
            Id::unique("titlebar_drag"),
            Sense::click_and_drag(),
        );
        if drag.drag_started() {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        }
        if drag.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
        }

        // ---- 左侧：全局前进 / 后退（非播放页）
        if !playing {
            for (index, (enabled, icon, tooltip)) in [
                (!self.nav_back.is_empty(), Icon::ChevronLeft, "后退 (Alt+←)"),
                (
                    !self.nav_forward.is_empty(),
                    Icon::ChevronRight,
                    "前进 (Alt+→)",
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let center = pos2(bar.left() + 74.0 + index as f32 * 30.0, bar.center().y);
                let hit = Rect::from_center_size(center, Vec2::splat(28.0));
                let response = ui
                    .interact(hit, Id::unique(("nav_hist", index)), Sense::click())
                    .on_hover_cursor(if enabled {
                        CursorIcon::PointingHand
                    } else {
                        CursorIcon::Default
                    })
                    .on_hover_text(tooltip);
                if enabled && response.hovered() {
                    ui.painter().rect_filled(hit, 6.0, p.hover_wash());
                }
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(16.0)),
                    icon,
                    if enabled {
                        p.text
                    } else {
                        theme::mix(p.text_muted, p.bg, 0.35)
                    },
                );
                if enabled && response.clicked() {
                    if index == 0 {
                        self.nav_go_back();
                    } else {
                        self.nav_go_forward();
                    }
                }
            }
        }

        // ---- 左侧
        let mut x = bar.left() + 14.0;
        if playing {
            let hit = Rect::from_center_size(pos2(x + 15.0, bar.center().y), Vec2::splat(30.0));
            let response = ui
                .interact(hit, Id::unique("titlebar_back"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("回到音乐库 (Esc)");
            if response.hovered() {
                ui.painter().rect_filled(hit, 8.0, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hit.center(), Vec2::splat(17.0)),
                Icon::ChevronDown,
                p.text,
            );
            if response.clicked() {
                self.close_playing();
            }
            x += 42.0;
        } else {
            let mark = Rect::from_center_size(pos2(x + 13.0, bar.center().y), Vec2::splat(26.0));
            let response = ui
                .interact(mark, Id::unique("titlebar_mark"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("回到音乐库");
            let top = theme::mix(accent, Color32::WHITE, 0.18);
            ui.painter().rect_filled(mark, 8.0, accent);
            theme::vertical_gradient(ui.painter(), mark, top, accent);
            icons::paint(
                ui.painter(),
                Rect::from_center_size(mark.center(), Vec2::splat(15.0)),
                Icon::MusicNote,
                Color32::WHITE,
            );
            if response.clicked() {
                self.set_collection(Collection::All);
            }
            x += 40.0;
        }

        let title = if playing { "正在播放" } else { APP_TITLE };
        // 非播放页时标题放到导航按钮之后，避免与前进/后退重叠。
        let title_x = if playing { x } else { bar.left() + 122.0 };
        ui.painter().text(
            pos2(title_x, bar.center().y),
            egui::Align2::LEFT_CENTER,
            title,
            FontId::proportional(12.6),
            if playing { p.text } else { p.text_muted },
        );

        // ---- 顶部常驻全局搜索框（非播放页）：短输入框，输入即切到首页展示结果
        if !playing {
            self.draw_global_search(ui, search_left, search_w, bar, p, accent);
        }

        // ---- 右侧：收起侧栏 + 窗口按钮
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut right = bar.right();
        for (index, (icon, tooltip)) in [
            (Icon::Close, "关闭"),
            (
                if maximized {
                    Icon::Restore
                } else {
                    Icon::Maximize
                },
                "最大化",
            ),
            (Icon::Minimize, "最小化"),
        ]
        .into_iter()
        .enumerate()
        {
            let hit = Rect::from_min_size(pos2(right - 44.0, bar.top() + 6.0), vec2(40.0, 30.0));
            right -= 44.0;
            let response = ui
                .interact(hit, Id::unique(("window_btn", index)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tooltip);
            let is_close = index == 0;
            if response.hovered() {
                let bg = if is_close {
                    Color32::from_rgb(196, 43, 28)
                } else {
                    if p.dark {
                        p.card_hover
                    } else {
                        Color32::from_rgba_unmultiplied(15, 20, 35, 18)
                    }
                };
                ui.painter().rect_filled(hit, 7.0, bg);
            }
            let color = if response.hovered() && is_close {
                Color32::WHITE
            } else if response.hovered() {
                p.text
            } else {
                theme::mix(p.text_muted, p.text, 0.35)
            };
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hit.center(), Vec2::splat(15.0)),
                icon,
                color,
            );
            if response.clicked() {
                match index {
                    0 => ctx.send_viewport_cmd(ViewportCommand::Close),
                    1 => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                    _ => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                }
            }
        }

        // 收起侧栏：放在窗口按钮左侧
        if !playing {
            let hit = Rect::from_min_size(pos2(right - 40.0, bar.top() + 6.0), vec2(38.0, 30.0));
            let response = ui
                .interact(hit, Id::unique("titlebar_collapse"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if self.config.nav_collapsed {
                    "展开侧栏"
                } else {
                    "收起侧栏"
                });
            if response.hovered() {
                ui.painter().rect_filled(hit, 7.0, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hit.center(), Vec2::splat(15.0)),
                Icon::Sidebar,
                if response.hovered() {
                    p.text
                } else {
                    p.text_muted
                },
            );
            if response.clicked() {
                self.toggle_nav();
            }
        }
    }

    /// 顶部常驻全局搜索框：短输入，复用首页检索；有输入时切到首页展示结果。
    fn draw_global_search(
        &mut self,
        ui: &mut egui::Ui,
        left: f32,
        width: f32,
        bar: Rect,
        p: Palette,
        accent: Color32,
    ) {
        let h = 27.0;
        let frame = Rect::from_min_size(pos2(left, bar.center().y - h / 2.0), vec2(width, h));
        ui.painter().rect_filled(frame, h / 2.0, p.card);
        ui.painter().rect_stroke(
            frame,
            h / 2.0,
            egui::Stroke::new(1.0, p.divider),
            egui::StrokeKind::Inside,
        );
        let icon = Rect::from_center_size(
            pos2(frame.left() + 16.0, frame.center().y),
            Vec2::splat(14.0),
        );
        icons::paint(ui.painter(), icon, Icon::Search, p.text_dim);

        let clear_w = if self.home_search.is_empty() {
            0.0
        } else {
            20.0
        };
        let field = Rect::from_min_max(
            pos2(frame.left() + 28.0, frame.top()),
            pos2(frame.right() - 6.0 - clear_w, frame.bottom()),
        );
        let mut buffer = std::mem::take(&mut self.home_search);
        let response = ui.put(
            field,
            egui::TextEdit::singleline(&mut buffer)
                .frame(egui::Frame::NONE)
                .hint_text(theme::rich("搜索歌曲 / 歌手 / 歌词", 11.0, p.text_dim))
                .desired_width(field.width())
                .text_color(p.text)
                .align(egui::Align2::LEFT_CENTER),
        );
        let changed = buffer != self.home_search;
        self.home_search = buffer;
        if self.home_focus_search {
            response.request_focus();
            self.home_focus_search = false;
        }
        if changed {
            self.rebuild_home_results();
            // 搜索时进入独立结果页；清空时若正在结果页则退回首页。
            if !self.home_search.trim().is_empty() {
                self.view = View::Search;
                self.zoom_target = 0.0;
            } else if self.view == View::Search {
                self.view = View::Home;
            }
        }
        if !self.home_search.is_empty() {
            let hit = Rect::from_center_size(
                pos2(frame.right() - 14.0, frame.center().y),
                Vec2::splat(16.0),
            );
            if ui
                .interact(hit, ui.scope_id().with("top_search_clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.home_search.clear();
                self.home_results.clear();
                // 点 × 清空不经过 TextEdit 的 changed 分支，这里要显式退回首页，
                // 否则会停在空结果的搜索页。
                if self.view == View::Search {
                    self.view = View::Home;
                }
            } else {
                icons::paint(ui.painter(), hit, Icon::Close, p.text_dim);
            }
        }
        let _ = accent;
    }

    /// 无边框窗口的缩放热区。放在最后绘制，保证位于最上层。
    pub(super) fn draw_window_edges(&self, ctx: &egui::Context, full: Rect) {
        const EDGE: f32 = 5.0;
        const CORNER: f32 = 9.0;
        let zones: [(Rect, ResizeDirection, egui::CursorIcon); 8] = [
            (
                Rect::from_min_max(full.left_top(), pos2(full.right(), full.top() + EDGE)),
                ResizeDirection::North,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(pos2(full.left(), full.bottom() - EDGE), full.right_bottom()),
                ResizeDirection::South,
                egui::CursorIcon::ResizeVertical,
            ),
            (
                Rect::from_min_max(full.left_top(), pos2(full.left() + EDGE, full.bottom())),
                ResizeDirection::West,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                Rect::from_min_max(pos2(full.right() - EDGE, full.top()), full.right_bottom()),
                ResizeDirection::East,
                egui::CursorIcon::ResizeHorizontal,
            ),
            (
                Rect::from_min_size(full.min, Vec2::splat(CORNER)),
                ResizeDirection::NorthWest,
                egui::CursorIcon::ResizeNwSe,
            ),
            (
                Rect::from_min_size(pos2(full.right() - CORNER, full.top()), Vec2::splat(CORNER)),
                ResizeDirection::NorthEast,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                Rect::from_min_size(
                    pos2(full.left(), full.bottom() - CORNER),
                    Vec2::splat(CORNER),
                ),
                ResizeDirection::SouthWest,
                egui::CursorIcon::ResizeNeSw,
            ),
            (
                Rect::from_min_size(
                    pos2(full.right() - CORNER, full.bottom() - CORNER),
                    Vec2::splat(CORNER),
                ),
                ResizeDirection::SouthEast,
                egui::CursorIcon::ResizeNwSe,
            ),
        ];
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        egui::Area::new(Id::unique("window_edges"))
            .order(egui::Order::Foreground)
            .fixed_pos(full.min)
            .show(ctx, |ui| {
                for (index, (rect, direction, cursor)) in zones.into_iter().enumerate() {
                    let response = ui
                        .interact(rect, Id::unique(("edge", index)), Sense::click_and_drag())
                        .on_hover_cursor(cursor);
                    if response.drag_started() && !maximized {
                        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
                    }
                }
            });
    }
}
