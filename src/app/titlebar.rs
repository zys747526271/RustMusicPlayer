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
        // 标题栏分两组：
        //   左组 = 应用标记 + 应用名（紧贴图标），占据侧栏宽度以内；
        //   右组 = 后退 / 前进 / 全局搜索框，整体起点与主内容区左边缘对齐。
        // 这样左上品牌与右侧「导航 + 搜索」各有明确归属，不再交错。
        // 侧栏折叠时右组不能压到品牌区，故设 140px 下限。
        let content_left = if playing {
            bar.left() + 130.0
        } else {
            (bar.left() + GAP + self.nav_width() + GAP * 0.6).max(bar.left() + 140.0)
        };
        // 后退 / 前进各占 30px 命中区，紧跟搜索框左侧。
        let nav_btn_w = 30.0;
        let search_left = content_left + nav_btn_w * 2.0 + 4.0;
        let search_w = 232.0;
        // 可拖拽空白有两段：左组与主内容区之间、搜索框右侧到窗口按钮。
        // 两段都响应拖拽 / 双击最大化，避免改版后中间出现「拖不动」的死区。
        let drag_rects: Vec<Rect> = if playing {
            vec![Rect::from_min_max(
                pos2(content_left, bar.top()),
                pos2(bar.right() - buttons_w, bar.bottom()),
            )]
        } else {
            vec![
                Rect::from_min_max(
                    pos2(bar.left() + 116.0, bar.top()),
                    pos2(content_left - 8.0, bar.bottom()),
                ),
                Rect::from_min_max(
                    pos2(search_left + search_w + 8.0, bar.top()),
                    pos2(bar.right() - buttons_w, bar.bottom()),
                ),
            ]
        };
        for (drag_index, drag_rect) in drag_rects.into_iter().enumerate() {
            let drag = ui.interact(
                drag_rect,
                Id::unique(("titlebar_drag", drag_index)),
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
                let center = pos2(
                    content_left + 14.0 + index as f32 * nav_btn_w,
                    bar.center().y,
                );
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
                    ui.painter().rect_filled(hit, theme::RADIUS, p.hover_wash());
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
                ui.painter().rect_filled(hit, theme::RADIUS, p.hover_wash());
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
            ui.painter().rect_filled(mark, theme::RADIUS, accent);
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
        // 应用名紧跟图标（图标右边缘 x-14+26 = x+12，留 8px 间距）。
        let title_x = x + 4.0;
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
                ui.painter().rect_filled(hit, theme::RADIUS, bg);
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
                ui.painter().rect_filled(hit, theme::RADIUS, p.hover_wash());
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

    /// 顶部常驻全局搜索框：输入为草稿，回车 / 点右侧放大镜才提交搜索。
    /// 对齐 QQ 音乐交互——放大镜在框内右侧且可点击，避免边输入边跳页。
    fn draw_global_search(
        &mut self,
        ui: &mut egui::Ui,
        left: f32,
        width: f32,
        bar: Rect,
        p: Palette,
        accent: Color32,
    ) {
        let h = 28.0;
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

        // 右侧：放大镜（提交，始终可点）+ 有输入时的清空 ×
        let submit_hit = Rect::from_center_size(
            pos2(frame.right() - 16.0, frame.center().y),
            Vec2::splat(18.0),
        );
        let has_draft = !self.home_search_draft.is_empty();
        let field = Rect::from_min_max(
            pos2(frame.left() + 28.0, frame.top()),
            pos2(
                frame.right() - 24.0 - if has_draft { 18.0 } else { 0.0 },
                frame.bottom(),
            ),
        );
        // 必须在 TextEdit::singleline 之前读取 Enter：singleline 内部会 consume 回车键，
        // 放到 put 之后就永远读不到，导致「回车搜索」失效。
        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut buffer = std::mem::take(&mut self.home_search_draft);
        let response = ui.put(
            field,
            egui::TextEdit::singleline(&mut buffer)
                .frame(egui::Frame::NONE)
                .hint_text(theme::rich("搜索歌曲 / 歌手 / 歌词", 11.0, p.text_dim))
                .desired_width(field.width())
                .text_color(p.text)
                .align(egui::Align2::LEFT_CENTER),
        );
        self.home_search_draft = buffer;
        if self.home_focus_search {
            response.request_focus();
            self.home_focus_search = false;
        }
        // 回车提交：egui 的 singleline TextEdit 把 Enter 设为 return_key，
        // 按下时会主动 surrender_focus，所以这一帧 has_focus() 已为 false，
        // 必须用 lost_focus() 判断（egui 官方文档的回车提交写法）。
        // enter_pressed 在 put 之前已读取，避免被 TextEdit 内部消费。
        if enter_pressed && response.lost_focus() {
            self.commit_search();
        } else if ui
            .interact(
                submit_hit,
                ui.scope_id().with("top_search_submit"),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("搜索 (回车)")
            .clicked()
        {
            self.commit_search();
        } else {
            icons::paint(ui.painter(), submit_hit, Icon::Search, accent);
        }

        if has_draft {
            let hit = Rect::from_center_size(
                pos2(frame.right() - 34.0, frame.center().y),
                Vec2::splat(16.0),
            );
            if ui
                .interact(hit, ui.scope_id().with("top_search_clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("清空搜索")
                .clicked()
            {
                self.clear_search();
            } else {
                icons::paint(ui.painter(), hit, Icon::Close, p.text_dim);
            }
        }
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
