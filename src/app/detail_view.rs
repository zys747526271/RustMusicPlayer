//! 歌手 / 专辑独立详情页：大头像 / 大封面 + 元数据 + 曲目列表。
//!
//! 与乐库里「按名称筛选」不同，这里是独立视图（`View::Detail`）：
//! 顶部用该歌手 / 专辑的代表封面做头图，提供「播放全部 / 最新 / 最热」，
//! 下面是完整曲目表（复用乐库的 `draw_track_table`）。

use super::*;
use crate::widgets;

impl MusicApp {
    pub(super) fn draw_detail(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);
        let Some(detail) = self.detail.clone() else {
            // 理论不可达：没有 detail 时回到乐库。
            self.view = View::Library;
            return;
        };

        egui::ScrollArea::vertical()
            .id_salt("detail_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // 返回
                if ui
                    .add(egui::Button::new(theme::rich("‹ 返回", 12.0, accent)).frame(false))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.close_detail();
                    return;
                }
                ui.add_space(6.0);

                // 头图：歌手用圆形头像，专辑用方形封面
                let head_h = 150.0;
                let (head, _) = ui.allocate_exact_size(vec2(width, head_h), Sense::hover());
                ui.painter().rect_filled(head, theme::RADIUS_CARD, p.card);
                let cover_side = head_h - 30.0;
                let cover = Rect::from_min_size(
                    pos2(head.left() + 16.0, head.top() + 15.0),
                    Vec2::splat(cover_side),
                );
                let anchor = self.visible.first().copied();
                if let Some(index) = anchor {
                    self.draw_cover(ui, cover, index, 8);
                }

                let tx = cover.right() + 18.0;
                let tw = (head.right() - 18.0 - tx).max(60.0);
                ui.painter().text(
                    pos2(tx, head.top() + 30.0),
                    egui::Align2::LEFT_TOP,
                    detail.kind.label(),
                    egui::FontId::proportional(11.0),
                    p.text_dim,
                );
                theme::text_in(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(pos2(tx, head.top() + 48.0), vec2(tw, 34.0)),
                    &detail.name,
                    24.0,
                    p.text,
                );
                let total: Duration = self
                    .visible
                    .iter()
                    .filter_map(|&i| self.tracks.get(i))
                    .map(|t| t.duration)
                    .sum();
                ui.painter().text(
                    pos2(tx, head.top() + 88.0),
                    egui::Align2::LEFT_TOP,
                    format!("{} 首 · {}", self.visible.len(), human_duration(total)),
                    egui::FontId::proportional(11.5),
                    p.text_dim,
                );

                // 播放全部 + 最新/最热
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let play_btn =
                        widgets::button(ui, "播放全部", widgets::ButtonKind::Primary, p, accent);
                    if play_btn && let Some(&first) = self.visible.first() {
                        self.build_queue(Some(first));
                        self.start_track(first);
                    }
                    ui.add_space(10.0);
                    let selected = if self.detail_sort_hot { 1 } else { 0 };
                    if let Some(index) = widgets::segmented(
                        ui,
                        &[(Icon::Clock, "最新"), (Icon::Equalizer, "最热")],
                        selected,
                        52.0,
                        p,
                        accent,
                    ) {
                        self.detail_sort_hot = index == 1;
                        self.apply_detail_sort();
                    }
                });
                ui.add_space(12.0);

                if !self.visible.is_empty() {
                    self.draw_track_table(ui, width);
                }
            });
    }
}
