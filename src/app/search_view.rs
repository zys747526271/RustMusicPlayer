//! 全局搜索独立结果页：歌曲 / 专辑 / 歌手 / 歌单 四个 Tab 分面。
//!
//! - 数据来自首页检索缓存（`home_results`）与曲库聚合，不落盘、不额外 IO；
//! - 专辑 / 歌手 Tab 按字段聚合去重，点击进入对应独立详情页；
//! - 歌单 Tab 列出包含命中曲目的歌单；
//! - 页内搜索框与顶部全局搜索框并存，互不干扰。

use super::*;

impl MusicApp {
    pub(super) fn draw_search_page(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);

        ui.horizontal(|ui| {
            ui.label(theme::heading("搜索结果", 21.0, p.text));
            ui.add_space(8.0);
            ui.label(theme::rich(
                format!("“{}”", self.home_search),
                12.0,
                p.text_dim,
            ));
        });
        ui.add_space(8.0);

        // Tab 分面
        let tabs = ["歌曲", "专辑", "歌手", "歌单"];
        if self.search_tab >= tabs.len() {
            self.search_tab = 0;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (i, label) in tabs.iter().enumerate() {
                if widgets::button(
                    ui,
                    label,
                    if self.search_tab == i {
                        widgets::ButtonKind::Primary
                    } else {
                        widgets::ButtonKind::Ghost
                    },
                    p,
                    accent,
                ) {
                    self.search_tab = i;
                }
            }
        });
        ui.add_space(10.0);

        if self.home_search.trim().is_empty() {
            widgets::empty_state(
                ui,
                Icon::Search,
                "输入关键词开始搜索",
                "顶部搜索框输入歌曲 / 歌手 / 歌词",
                p,
                accent,
            );
            return;
        }

        match self.search_tab {
            0 => self.draw_search_songs(ui, width, p, accent),
            1 => self.draw_search_albums(ui, width, p, accent),
            2 => self.draw_search_artists(ui, width, p, accent),
            _ => self.draw_search_playlists(ui, width, p, accent),
        }
    }

    /// 字段是否匹配当前搜索词（拼音 / 首字母 / 原文，复用核心检索）。
    fn field_matches(&self, field: &str) -> bool {
        let terms = search_terms(&self.home_search);
        if terms.is_empty() {
            return false;
        }
        let doc = search::SearchDocument::new(field, "", "");
        doc.matches(&terms)
    }

    /// 歌曲 Tab：命中曲目列表，显示歌词命中摘要，双击播放，歌手/专辑可点进详情。
    fn draw_search_songs(&mut self, ui: &mut egui::Ui, width: f32, p: Palette, accent: Color32) {
        ui.label(theme::rich(
            format!("找到 {} 首", self.home_results.len()),
            12.0,
            p.text_dim,
        ));
        ui.add_space(6.0);
        let results = self.home_results.clone();
        let terms = search_terms(&self.home_search);
        // 搜索意图判定：元数据命中说明是在找歌名 / 歌手 / 专辑，不联想歌词；
        // 只有歌词命中且元数据没命中（或长句带虚词）时，才在歌曲下方显示「词：…」。
        let query = self.home_search.trim().to_lowercase();
        let mut metadata_exact = false;
        let mut lyric_hits = 0usize;
        for &index in &results {
            if let Some(track) = self.tracks.get(index) {
                if [&track.title, &track.artist, &track.album]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&query))
                {
                    metadata_exact = true;
                }
            }
            if search::lyric_match(&self.tracks[index].lyrics, &terms).is_some() {
                lyric_hits += 1;
            }
        }
        let show_lyric = search::is_lyric_intent(&self.home_search, metadata_exact, lyric_hits);
        let row_h = 54.0;
        if results.is_empty() {
            widgets::empty_state(
                ui,
                Icon::Search,
                "没有匹配的曲目",
                "换个关键词试试",
                p,
                accent,
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("search_songs")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, results.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in range {
                    let Some(&index) = results.get(row) else {
                        continue;
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, row_h), Sense::click());
                    if response.hovered() {
                        ui.painter()
                            .rect_filled(rect, theme::RADIUS_SM, p.card_hover);
                    }
                    let cover =
                        Rect::from_min_size(rect.min + vec2(4.0, 5.0), Vec2::splat(row_h - 10.0));
                    self.draw_cover(ui, cover, index, 6);

                    let tx = rect.left() + row_h + 4.0;
                    let tw = (rect.width() - row_h - 12.0).max(40.0);
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(pos2(tx, rect.top() + 5.0), vec2(tw, 18.0)),
                        &self.track_title(index),
                        12.8,
                        if self.current == Some(index) {
                            accent
                        } else {
                            p.text
                        },
                    );
                    // 副行：歌手 · 专辑（可点进详情）+ 歌词命中摘要
                    let artist = self.track_artist(index);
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
                    let mut sub = format!("{artist} · {album}");
                    if show_lyric
                        && let Some(hit) = search::lyric_match(&self.tracks[index].lyrics, &terms)
                        && let Some(text) = self.tracks[index].lyrics.get(hit.line)
                    {
                        let lyric: String = text
                            .text
                            .chars()
                            .skip(hit.start)
                            .take(hit.end - hit.start)
                            .collect();
                        let preview = if lyric.is_empty() {
                            text.text.clone()
                        } else {
                            lyric
                        };
                        sub = format!("{sub}  ·  词：{preview}");
                    }
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(pos2(tx, rect.top() + 25.0), vec2(tw, 15.0)),
                        &sub,
                        10.2,
                        p.text_dim,
                    );

                    // 歌手 / 专辑名命中区：点击进详情页
                    let artist_rect = Rect::from_min_size(
                        pos2(tx, rect.top() + 23.0),
                        vec2(artist.chars().count() as f32 * 11.0, 18.0),
                    );
                    if ui
                        .interact(
                            artist_rect,
                            ui.scope_id().with(("s_artist", row)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.queue_detail(DetailKind::Artist, &artist);
                    }
                    response.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if response.double_clicked() {
                        self.play_single_immediate(index);
                    }
                }
            });
    }

    /// 专辑 Tab：按专辑聚合，卡片网格，点击进入专辑详情。
    fn draw_search_albums(&mut self, ui: &mut egui::Ui, width: f32, p: Palette, accent: Color32) {
        let mut groups: Vec<(String, String, usize)> = Vec::new(); // album, artist, anchor
        for t in &self.tracks {
            let album = if t.album.trim().is_empty() {
                "未知专辑"
            } else {
                t.album.as_str()
            };
            if !self.field_matches(album) {
                continue;
            }
            if let Some(g) = groups.iter_mut().find(|g| g.0 == album) {
                g.2 += 1;
            } else {
                groups.push((album.to_string(), t.artist.clone(), 1));
            }
        }
        if groups.is_empty() {
            widgets::empty_state(ui, Icon::Tag, "没有匹配的专辑", "换个关键词试试", p, accent);
            return;
        }
        self.draw_entity_grid(ui, width, groups.len(), p, accent, |app, ui, rect, i| {
            let (album, artist, count) = &groups[i];
            let anchor = app.tracks.iter().position(|t| {
                let a = if t.album.trim().is_empty() {
                    "未知专辑"
                } else {
                    t.album.as_str()
                };
                a == album
            });
            if let Some(index) = anchor {
                app.draw_cover(ui, rect, index, 8);
            }
            let name = if rect.width() < 12.0 { 10.0 } else { 11.0 };
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left(), rect.bottom() + 4.0),
                    vec2(rect.width(), 16.0),
                ),
                album,
                name,
                p.text,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left(), rect.bottom() + 20.0),
                    vec2(rect.width(), 14.0),
                ),
                &format!("{artist} · {count} 首"),
                9.5,
                p.text_dim,
            );
            if ui
                .interact(rect, ui.scope_id().with(("s_album", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                app.queue_detail(DetailKind::Album, album);
            }
        });
    }

    /// 歌手 Tab：按歌手聚合，头像网格，点击进入歌手详情。
    fn draw_search_artists(&mut self, ui: &mut egui::Ui, width: f32, p: Palette, accent: Color32) {
        let mut groups: Vec<(String, usize)> = Vec::new(); // artist, count
        for t in &self.tracks {
            let artist = if t.artist.trim().is_empty() {
                "未知艺术家"
            } else {
                t.artist.as_str()
            };
            if !self.field_matches(artist) {
                continue;
            }
            if let Some(g) = groups.iter_mut().find(|g| g.0 == artist) {
                g.1 += 1;
            } else {
                groups.push((artist.to_string(), 1));
            }
        }
        if groups.is_empty() {
            widgets::empty_state(
                ui,
                Icon::MusicNote,
                "没有匹配的歌手",
                "换个关键词试试",
                p,
                accent,
            );
            return;
        }
        self.draw_entity_grid(ui, width, groups.len(), p, accent, |app, ui, rect, i| {
            let (artist, count) = &groups[i];
            let anchor = app.tracks.iter().position(|t| {
                let a = if t.artist.trim().is_empty() {
                    "未知艺术家"
                } else {
                    t.artist.as_str()
                };
                a == artist
            });
            if let Some(index) = anchor {
                app.draw_cover(ui, rect, index, 8);
            }
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left(), rect.bottom() + 4.0),
                    vec2(rect.width(), 16.0),
                ),
                artist,
                11.0,
                p.text,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left(), rect.bottom() + 20.0),
                    vec2(rect.width(), 14.0),
                ),
                &format!("单曲 {count}"),
                9.5,
                p.text_dim,
            );
            if ui
                .interact(
                    rect,
                    ui.scope_id().with(("s_artist_card", i)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                app.queue_detail(DetailKind::Artist, artist);
            }
        });
    }

    /// 歌单 Tab：列出包含命中曲目的歌单。
    fn draw_search_playlists(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
    ) {
        let hits: HashSet<String> = self
            .home_results
            .iter()
            .filter_map(|&i| self.tracks.get(i))
            .map(|t| t.path.to_string_lossy().into_owned())
            .collect();
        let lists: Vec<(usize, String, usize)> = self
            .store
            .playlists
            .iter()
            .enumerate()
            .map(|(i, l)| {
                (
                    i,
                    l.name.clone(),
                    l.tracks.iter().filter(|p| hits.contains(*p)).count(),
                )
            })
            .filter(|(_, _, n)| *n > 0)
            .collect();
        if lists.is_empty() {
            widgets::empty_state(
                ui,
                Icon::List,
                "没有歌单包含这些曲目",
                "换个关键词试试",
                p,
                accent,
            );
            return;
        }
        let row_h = 50.0;
        egui::ScrollArea::vertical()
            .id_salt("search_lists")
            .auto_shrink([false, false])
            .show_rows(ui, row_h, lists.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in range {
                    let (idx, name, count) = &lists[row];
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(width, row_h), Sense::click());
                    if response.hovered() {
                        ui.painter()
                            .rect_filled(rect, theme::RADIUS_SM, p.card_hover);
                    }
                    let icon = Rect::from_center_size(
                        pos2(rect.left() + 24.0, rect.center().y),
                        Vec2::splat(24.0),
                    );
                    icons::paint(ui.painter(), icon, Icon::List, accent);
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.left() + 46.0, rect.center().y - 10.0),
                            vec2(rect.width() - 140.0, 20.0),
                        ),
                        name,
                        12.8,
                        p.text,
                    );
                    theme::text_right(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.right() - 90.0, rect.center().y - 8.0),
                            vec2(80.0, 16.0),
                        ),
                        &format!("含 {count} 首命中"),
                        10.2,
                        p.text_dim,
                    );
                    if response.double_clicked() {
                        self.set_collection(Collection::Playlist(*idx));
                        self.view = View::Library;
                    }
                }
            });
    }

    /// 通用实体卡片网格：每个格子为正方封面 + 底部两行文字。
    fn draw_entity_grid<F>(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        count: usize,
        _p: Palette,
        accent: Color32,
        mut paint: F,
    ) where
        F: FnMut(&mut MusicApp, &mut egui::Ui, Rect, usize),
    {
        let cols = ((width + 12.0) / (112.0 + 12.0)).floor().max(2.0) as usize;
        let cell = 112.0;
        let gap = 12.0;
        let rows = count.div_ceil(cols);
        let (grid, _) = ui.allocate_exact_size(
            vec2(width, rows as f32 * (cell + 40.0 + gap)),
            Sense::hover(),
        );
        for i in 0..count {
            let r = i / cols;
            let c = i % cols;
            let rect = Rect::from_min_size(
                pos2(
                    grid.min.x + c as f32 * (cell + gap),
                    grid.min.y + r as f32 * (cell + 40.0 + gap),
                ),
                Vec2::splat(cell),
            );
            paint(self, ui, rect, i);
        }
        let _ = accent;
    }
}
