//! 推荐列表独立二级页：猜你喜欢 / 每日推荐 / 新歌推荐。
//!
//! - 从首页三卡进入（`View::Recommend`），用一张头图承载标题与说明；
//! - 「播放全部」直接把整份推荐列表加入队列并播放，不经单曲注入语义；
//! - 曲目表复用乐库的 `draw_track_table`，双击 / 右键行为与乐库一致。

use super::*;
use crate::widgets;

impl MusicApp {
    pub(super) fn draw_recommend_page(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);
        let kind = self.recommend_kind;

        egui::ScrollArea::vertical()
            .id_salt("recommend_page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // 返回
                if ui
                    .add(egui::Button::new(theme::rich("‹ 返回", 12.0, accent)).frame(false))
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.close_recommend();
                    return;
                }
                ui.add_space(6.0);

                // 头图：左侧用推荐列表首曲封面，右侧标题 / 说明 / 曲目数
                let head_h = 150.0;
                let (head, _) = ui.allocate_exact_size(vec2(width, head_h), Sense::hover());
                ui.painter().rect_filled(head, theme::RADIUS_CARD, p.card);
                let cover_side = head_h - 30.0;
                let cover = Rect::from_min_size(
                    pos2(head.left() + 16.0, head.top() + 15.0),
                    Vec2::splat(cover_side),
                );
                // 取色做一条协调的渐变底，和首页卡片呼应
                if let Some(&index) = self.visible.first() {
                    if let Some(track) = self.tracks.get(index) {
                        if let Some(colors) = self
                            .covers
                            .colors_for(&track.path, track.cover_bytes.as_deref())
                        {
                            let top = theme::mix(colors.colors[0], Color32::WHITE, 0.4);
                            let bottom = theme::mix(colors.colors[2], p.card, 0.55);
                            theme::horizontal_gradient_rounded(
                                ui.painter(),
                                head,
                                theme::RADIUS_CARD,
                                top,
                                bottom,
                            );
                        }
                    }
                    self.draw_cover(ui, cover, index, 8);
                }

                let tx = cover.right() + 18.0;
                let tw = (head.right() - 18.0 - tx).max(60.0);
                ui.painter().text(
                    pos2(tx, head.top() + 30.0),
                    egui::Align2::LEFT_TOP,
                    "推荐歌单",
                    egui::FontId::proportional(11.0),
                    p.text_dim,
                );
                theme::text_in(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(pos2(tx, head.top() + 48.0), vec2(tw, 34.0)),
                    kind.title(),
                    24.0,
                    p.text,
                );
                theme::text_in(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(pos2(tx, head.top() + 86.0), vec2(tw, 22.0)),
                    kind.desc(),
                    11.0,
                    p.text_dim,
                );
                ui.painter().text(
                    pos2(tx, head.bottom() - 24.0),
                    egui::Align2::LEFT_TOP,
                    format!("共 {} 首", self.visible.len()),
                    egui::FontId::proportional(11.0),
                    p.text_dim,
                );

                // 播放全部 + 猜你喜欢时提示自动接力
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if widgets::button(ui, "▶ 播放全部", widgets::ButtonKind::Primary, p, accent)
                    {
                        self.play_recommend_all();
                    }
                    ui.add_space(10.0);
                    if kind == RecommendKind::GuessLike {
                        ui.label(theme::rich("播完会自动按算法续上 5 首", 10.5, p.text_dim));
                    }
                });
                ui.add_space(12.0);

                if !self.visible.is_empty() {
                    self.draw_track_table(ui, width);
                }
            });
    }
}
