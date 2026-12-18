//! 首页与推荐（UI-121）：顶部全局大搜索 + 每日推荐 / 猜你喜欢 / 听了又听 / 新歌推荐 / 音乐搭子占位。
//!
//! - 推荐数据来自 `store.recommend_cache`（自然日固定），这里只做 key→曲目映射与卡片渲染；
//! - 顶部大搜索复用检索核心（文本索引 + 歌词命中），双击走乐库「单曲注入并立即播放」语义；
//! - 音乐搭子按已确认决策仅占位，不做实体功能。

use super::*;

impl MusicApp {
    pub(super) fn draw_home(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);

        self.draw_home_search(ui, width, p, accent);
        ui.add_space(12.0);

        if !self.home_search.trim().is_empty() {
            self.draw_home_search_results(ui, width, p, accent);
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("home_recommend")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                let cache = self.store.recommend_cache.clone();
                self.draw_recommend_section(
                    ui,
                    width,
                    p,
                    accent,
                    Icon::Sparkle,
                    "每日推荐",
                    "每天 20 首 · 常听与冷门搭配，带你试新",
                    &cache.daily,
                );
                self.draw_recommend_section(
                    ui,
                    width,
                    p,
                    accent,
                    Icon::Heart,
                    "猜你喜欢",
                    "按你的口味画像推荐",
                    &cache.guess_like,
                );
                self.draw_recommend_section(
                    ui,
                    width,
                    p,
                    accent,
                    Icon::Repeat,
                    "听了又听",
                    "常听 80% + 陌生 20%",
                    &cache.also_listen,
                );
                self.draw_recommend_section(
                    ui,
                    width,
                    p,
                    accent,
                    Icon::Plus,
                    "新歌推荐",
                    "最近 30 天还没听过的曲目",
                    &cache.new_songs,
                );
                self.draw_music_friend_placeholder(ui, width, p, accent);
                ui.add_space(16.0);
            });
    }

    /// 顶部全局大搜索框。
    fn draw_home_search(&mut self, ui: &mut egui::Ui, width: f32, p: Palette, accent: Color32) {
        let height = 46.0;
        let (frame, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        ui.painter().rect_filled(frame, theme::RADIUS_CARD, p.card);
        let icon_rect = Rect::from_center_size(
            pos2(frame.left() + 22.0, frame.center().y),
            Vec2::splat(20.0),
        );
        icons::paint(ui.painter(), icon_rect, Icon::Search, accent);
        let clear_w = if self.home_search.is_empty() {
            0.0
        } else {
            32.0
        };
        let field = Rect::from_min_max(
            pos2(frame.left() + 42.0, frame.top()),
            pos2(frame.right() - 10.0 - clear_w, frame.bottom()),
        );
        let mut buffer = std::mem::take(&mut self.home_search);
        let response = ui.put(
            field.shrink2(vec2(0.0, 10.0)),
            egui::TextEdit::singleline(&mut buffer)
                .frame(egui::Frame::NONE)
                .hint_text(theme::rich(
                    "全局搜索：标题 / 歌手 / 拼音首字母 / 歌词",
                    14.0,
                    p.text_dim,
                ))
                .desired_width(field.width())
                .text_color(p.text)
                .font(egui::TextStyle::Heading)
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
        }
        if !self.home_search.is_empty() {
            let hit = Rect::from_center_size(
                pos2(frame.right() - 24.0, frame.center().y),
                Vec2::splat(24.0),
            );
            if ui
                .interact(hit, ui.scope_id().with("home_search_clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.home_search.clear();
                self.home_results.clear();
            } else {
                icons::paint(ui.painter(), hit, Icon::Close, p.text_dim);
            }
        }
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

    /// 一个横向推荐区块。
    fn draw_recommend_section(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
        icon: Icon,
        title: &str,
        desc: &str,
        keys: &[String],
    ) {
        let indices = self.keys_to_indices(keys);
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover()).0;
            icons::paint(ui.painter(), icon_rect, icon, accent);
            ui.add_space(4.0);
            ui.label(theme::bold_text(title, 16.0, p.text));
            ui.add_space(8.0);
            ui.label(theme::rich(desc, 10.5, p.text_dim));
        });
        ui.add_space(6.0);
        if indices.is_empty() {
            ui.label(theme::rich(
                "还没有可推荐的曲目，先导入一些音乐吧",
                11.0,
                p.text_dim,
            ));
            ui.add_space(18.0);
            return;
        }
        let card_w = 104.0;
        let gap = 12.0;
        let visible_cards = ((width + gap) / (card_w + gap)).floor() as usize;
        let visible_cards = visible_cards.clamp(2, 12).min(indices.len());
        let (row, _) = ui.allocate_exact_size(vec2(width, card_w + 46.0), Sense::hover());
        for (slot, &index) in indices.iter().take(visible_cards).enumerate() {
            let x = row.left() + slot as f32 * (card_w + gap);
            let rect = Rect::from_min_size(pos2(x, row.top()), vec2(card_w, card_w));
            let response = ui
                .interact(
                    rect,
                    ui.scope_id().with(("home_card", title, slot)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("双击播放：{}", self.track_title(index)));
            self.draw_cover(ui, rect, index, 8);
            if response.hovered() {
                ui.painter()
                    .rect_filled(rect, 8.0, theme::with_alpha(p.bg, 80));
                let playing = self.current == Some(index);
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
                    if playing { Icon::Pause } else { Icon::Play },
                    Color32::WHITE,
                );
            }
            if response.double_clicked() {
                self.play_single_immediate(index);
            }
            let name = self.track_title(index);
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(pos2(rect.left(), rect.bottom() + 6.0), vec2(card_w, 16.0)),
                &name,
                10.8,
                p.text,
            );
        }
        ui.add_space(18.0);
    }

    /// 音乐搭子：按要求仅占位。
    fn draw_music_friend_placeholder(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
    ) {
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover()).0;
            icons::paint(ui.painter(), icon_rect, Icon::Globe, accent);
            ui.add_space(4.0);
            ui.label(theme::bold_text("音乐搭子", 16.0, p.text));
        });
        ui.add_space(6.0);
        let rect = ui.allocate_exact_size(vec2(width, 60.0), Sense::hover()).0;
        ui.painter().rect_filled(rect, theme::RADIUS_CTRL, p.card);
        theme::text_center(
            ui.painter(),
            ui,
            rect,
            "即将上线 · 与好友一起听",
            12.0,
            p.text_dim,
        );
        ui.add_space(18.0);
    }
}
