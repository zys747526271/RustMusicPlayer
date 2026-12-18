//! 首页与推荐（UI-121）：今日推荐三卡 + 大家都在听 3 列网格。
//!
//! - 推荐数据来自 `store.recommend_cache`（自然日固定），这里只做 key→曲目映射与卡片渲染；
//! - 三卡布局：猜你喜欢为大卡，每日推荐 / 新歌推荐为小卡；
//! - 大家都在听：常听榜按 3 列网格展示，双击即播；
//! - 全局搜索框常驻顶部标题栏，输入结果在本页顶部给出（批次 3 会升级为独立结果页）。

use super::*;

impl MusicApp {
    pub(super) fn draw_home(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);

        // 标题栏搜索框有输入时，本页顶部给出结果（批次 3 升级为独立结果页）。
        if !self.home_search.trim().is_empty() {
            self.draw_home_search_results(ui, width, p, accent);
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("home_recommend")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                // 欢迎语
                ui.horizontal(|ui| {
                    ui.label(theme::heading("今日为你推荐", 18.0, p.text));
                    ui.add_space(8.0);
                    ui.label(theme::rich("每天都有新发现", 11.0, p.text_dim));
                });
                ui.add_space(10.0);

                let cache = self.store.recommend_cache.clone();
                self.draw_feature_cards(
                    ui,
                    width,
                    p,
                    accent,
                    &cache.guess_like,
                    &cache.daily,
                    &cache.new_songs,
                );
                ui.add_space(20.0);

                // 大家都在听：常听榜，3 列网格
                self.draw_most_played(ui, width, p, accent, &cache.most_played);
                ui.add_space(16.0);
            });
    }

    /// 搜索结果：紧凑列表，双击单曲立即播放。
    fn draw_home_search_results(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
    ) {
        ui.label(theme::rich(
            format!("找到 {} 首", self.home_results.len()),
            12.0,
            p.text_dim,
        ));
        ui.add_space(6.0);
        let results = self.home_results.clone();
        let row_h = 46.0;
        let total = results.len();
        if total == 0 {
            ui.label(theme::rich("没有匹配的曲目", 12.0, p.text_dim));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("home_search_results")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, total, |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in range {
                    let Some(&index) = results.get(row) else {
                        continue;
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, row_h), Sense::click());
                    let hovered = response.hovered();
                    if hovered {
                        ui.painter()
                            .rect_filled(rect, theme::RADIUS_SM, p.card_hover);
                    }
                    let cover = Rect::from_min_size(rect.min + vec2(4.0, 3.0), Vec2::splat(40.0));
                    self.draw_cover(ui, cover, index, 6);
                    let title = self.track_title(index);
                    let album = self
                        .tracks
                        .get(index)
                        .map(|t| {
                            if t.album.trim().is_empty() {
                                "未知专辑"
                            } else {
                                t.album.as_str()
                            }
                        })
                        .unwrap_or("未知专辑");
                    let sub = format!("{} · {}", self.track_artist(index), album);
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.left() + 54.0, rect.top() + 6.0),
                            vec2(width - 120.0, 18.0),
                        ),
                        &title,
                        12.5,
                        if self.current == Some(index) {
                            accent
                        } else {
                            p.text
                        },
                    );
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.left() + 54.0, rect.top() + 25.0),
                            vec2(width - 120.0, 15.0),
                        ),
                        &sub,
                        10.2,
                        p.text_dim,
                    );
                    response.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if response.double_clicked() {
                        self.play_single_immediate(index);
                    }
                }
            });
    }

    /// 今日推荐三卡：猜你喜欢为大卡（左），每日推荐 / 新歌推荐为两张小卡（右）。
    /// 结构参考主流音乐首页：大卡铺满左半，右侧两张小卡上下排列。
    fn draw_feature_cards(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
        guess: &[String],
        daily: &[String],
        new_songs: &[String],
    ) {
        let gap = 12.0;
        let big_w = (width - gap) * 0.56;
        let small_w = width - gap - big_w;
        let total_h = 196.0;
        let (row, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());

        // 大卡：猜你喜欢
        let big = Rect::from_min_size(row.min, vec2(big_w, total_h));
        self.draw_feature_card(
            ui,
            big,
            "猜你喜欢",
            "按你的口味为你推荐",
            guess,
            true,
            p,
            accent,
            "card_guess",
        );

        // 右侧两张小卡
        let small_h = (total_h - gap) / 2.0;
        let top = Rect::from_min_size(
            pos2(row.min.x + big_w + gap, row.min.y),
            vec2(small_w, small_h),
        );
        self.draw_feature_card(
            ui,
            top,
            "每日推荐",
            "每天 20 首 · 试新",
            &daily,
            false,
            p,
            accent,
            "card_daily",
        );
        let bottom = Rect::from_min_size(
            pos2(row.min.x + big_w + gap, row.min.y + small_h + gap),
            vec2(small_w, small_h),
        );
        self.draw_feature_card(
            ui,
            bottom,
            "新歌推荐",
            "最近没听过的曲目",
            &new_songs,
            false,
            p,
            accent,
            "card_new",
        );
    }

    /// 单张推荐卡：大卡用大封面铺底+底部渐变标题，小卡用左侧封面+右侧标题。
    fn draw_feature_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        title: &str,
        desc: &str,
        keys: &[String],
        big: bool,
        p: Palette,
        accent: Color32,
        id: &str,
    ) {
        ui.painter().rect_filled(rect, theme::RADIUS_CARD, p.card);
        let indices = self.keys_to_indices(keys);
        let anchor = indices.first().copied();
        let response = ui
            .interact(rect, ui.scope_id().with(id), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("双击播放「{title}」"));
        if response.hovered() {
            ui.painter().rect_stroke(
                rect,
                theme::RADIUS_CARD,
                egui::Stroke::new(1.0, accent),
                egui::StrokeKind::Inside,
            );
        }

        if let Some(index) = anchor {
            if big {
                // 大卡：封面铺满整张，底部叠一层渐变承载标题
                self.draw_cover(ui, rect, index, theme::RADIUS_CARD as u8);
                let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 58.0), rect.max);
                ui.painter()
                    .rect_filled(band, 0.0, theme::with_alpha(Color32::BLACK, 150));
            } else {
                let cover = Rect::from_min_size(
                    rect.min + vec2(8.0, 8.0),
                    Vec2::splat(rect.height() - 16.0),
                );
                self.draw_cover(ui, cover, index, 8);
            }
        }

        let text_color = if big { Color32::WHITE } else { p.text };
        let sub_color = if big {
            theme::with_alpha(Color32::WHITE, 210)
        } else {
            p.text_dim
        };
        if big {
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + 14.0, rect.bottom() - 48.0),
                    vec2(rect.width() - 28.0, 24.0),
                ),
                title,
                20.0,
                text_color,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + 14.0, rect.bottom() - 24.0),
                    vec2(rect.width() - 28.0, 18.0),
                ),
                desc,
                11.0,
                sub_color,
            );
        } else {
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + rect.height() + 4.0, rect.center().y - 12.0),
                    vec2(rect.width() - rect.height() - 12.0, 20.0),
                ),
                title,
                15.0,
                text_color,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + rect.height() + 4.0, rect.center().y + 8.0),
                    vec2(rect.width() - rect.height() - 12.0, 16.0),
                ),
                desc,
                10.0,
                sub_color,
            );
        }

        if response.double_clicked()
            && let Some(index) = anchor
        {
            self.play_single_immediate(index);
        }
    }

    /// 大家都在听：常听榜，3 列网格，双击即播。
    fn draw_most_played(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
        keys: &[String],
    ) {
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover()).0;
            icons::paint(ui.painter(), icon_rect, Icon::Sparkle, accent);
            ui.add_space(4.0);
            ui.label(theme::bold_text("大家都在听", 17.0, p.text));
        });
        ui.add_space(8.0);

        let indices = self.keys_to_indices(keys);
        if indices.is_empty() {
            ui.label(theme::rich(
                "还没有足够的收听数据，多听几首试试",
                11.0,
                p.text_dim,
            ));
            return;
        }
        let cols = 3usize;
        let gap = 12.0;
        let cell_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
        let row_h = 58.0;
        let rows = indices.len().div_ceil(cols);
        let (grid, _) =
            ui.allocate_exact_size(vec2(width, rows as f32 * (row_h + gap)), Sense::hover());
        for (slot, &index) in indices.iter().enumerate() {
            let r = slot / cols;
            let c = slot % cols;
            let cell = Rect::from_min_size(
                pos2(
                    grid.min.x + c as f32 * (cell_w + gap),
                    grid.min.y + r as f32 * (row_h + gap),
                ),
                vec2(cell_w, row_h),
            );
            let response = ui
                .interact(
                    cell,
                    ui.scope_id().with(("home_most", slot)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter()
                    .rect_filled(cell, theme::RADIUS_CTRL, p.card_hover);
            }
            let cover = Rect::from_min_size(cell.min + vec2(4.0, 5.0), Vec2::splat(row_h - 10.0));
            self.draw_cover(ui, cover, index, 6);
            let tx = cell.left() + row_h + 2.0;
            let tw = (cell.width() - row_h - 10.0).max(30.0);
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(pos2(tx, cell.center().y - 11.0), vec2(tw, 20.0)),
                &self.track_title(index),
                12.5,
                if self.current == Some(index) {
                    accent
                } else {
                    p.text
                },
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(pos2(tx, cell.center().y + 9.0), vec2(tw, 16.0)),
                &self.track_artist(index),
                10.2,
                p.text_dim,
            );
            if response.double_clicked() {
                self.play_single_immediate(index);
            }
        }
    }
}
