//! 左侧导航：音乐库 / 最近播放 / 我的喜欢 / 歌单 / 设置。
//!
//! - 歌单区独立滚动，底部「设置」固定在导航底部，歌单再多也不会把设置挤走；
//! - 歌单行支持悬停动效、拖动排序、右键（自定义图标 / 批量管理 / 删除）；
//! - 收起状态宽度 74px，只显示图标（悬停有说明），状态写入 config.toml。

use super::*;

/// 歌单行高
const ROW_H: f32 = 40.0;
/// 歌单行间距
const ROW_GAP: f32 = 2.0;
/// 行距（行 + 间距）
const ROW_STEP: f32 = ROW_H + ROW_GAP;
/// 顶部主功能项（首页 / 音乐库 / 最近播放 / 我的喜欢）行高与字号：
/// 这四项是导航主体，按用户反馈放大，区别于歌单与底部次级项。
const MAIN_ROW_H: f32 = 48.0;
const MAIN_LABEL_SIZE: f32 = 16.0;
const MAIN_ROW_STEP: f32 = MAIN_ROW_H + ROW_GAP;

/// 右键菜单里收集的动作，闭包结束后统一执行，避免与 UI 借用冲突。
enum NavAction {
    Open(usize),
    Rename(usize, String),
    SetIcon(usize, String),
    /// 进入「批量管理歌单」并用该行作为首个选中项
    BatchLists(usize),
    Delete(usize),
}

impl MusicApp {
    pub(super) fn draw_nav(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let collapsed = self.config.nav_collapsed;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, theme::RADIUS_CARD, p.nav);

        let pad = if collapsed { 11.0 } else { 12.0 };
        let width = rect.width() - pad * 2.0;
        let mut y = rect.top() + 10.0;

        // ---------------- 首页（UI-121）
        {
            let row = Rect::from_min_size(pos2(rect.left() + pad, y), vec2(width, MAIN_ROW_H));
            let selected = self.body_view() == View::Home;
            if self.nav_row(
                ui,
                row,
                Icon::Home,
                "首页",
                None,
                selected,
                collapsed,
                MAIN_LABEL_SIZE,
            ) {
                self.clear_search();
                self.view = View::Home;
                self.home_focus_search = false;
            }
            y += MAIN_ROW_STEP;
        }

        // ---------------- 主集合
        let items: [(Collection, Icon, &str, usize); 3] = [
            (Collection::All, Icon::Library, "音乐库", self.tracks.len()),
            (
                Collection::Recent,
                Icon::Clock,
                "最近播放",
                self.store.recent.len(),
            ),
            (
                Collection::Liked,
                Icon::Heart,
                "我的喜欢",
                self.store.likes.len(),
            ),
        ];
        for (collection, icon, label, count) in items {
            let row = Rect::from_min_size(pos2(rect.left() + pad, y), vec2(width, MAIN_ROW_H));
            let selected = self.body_view() == View::Library && self.collection == collection;
            if self.nav_row(
                ui,
                row,
                icon,
                label,
                Some(count),
                selected,
                collapsed,
                MAIN_LABEL_SIZE,
            ) {
                self.set_collection(collection);
            }
            y += MAIN_ROW_STEP;
        }

        // ---------------- 歌单标题
        y += 8.0;
        let section = Rect::from_min_size(pos2(rect.left() + pad, y), vec2(width, 26.0));
        self.draw_playlist_header(ui, section, collapsed);
        y = section.bottom() + 2.0;

        // 新建输入行
        if self.playlist_open && !collapsed {
            let row = Rect::from_min_size(pos2(rect.left() + pad, y), vec2(width, 38.0));
            if self.draw_new_playlist(ui, row) {
                y = row.bottom() + 4.0;
            }
        }

        // ---------------- 歌单区（独立滚动，底部留给统计 + 设置）
        let bottom_reserved = 64.0 + ROW_STEP + if collapsed { 4.0 } else { 18.0 };
        let list_top = y;
        let list_bottom = (rect.bottom() - bottom_reserved).max(list_top + ROW_STEP);
        let list_rect = Rect::from_min_max(
            pos2(rect.left() + pad, list_top),
            pos2(rect.left() + pad + width, list_bottom),
        );
        self.draw_playlist_list(ui, list_rect, collapsed);

        // ---------------- 底部：统计 + 设置 + 版本
        let settings_row = Rect::from_min_size(
            pos2(rect.left() + pad, rect.bottom() - pad - ROW_H - 16.0),
            vec2(width, ROW_H),
        );
        let stats_row = Rect::from_min_size(
            pos2(rect.left() + pad, settings_row.top() - ROW_STEP),
            vec2(width, ROW_H),
        );
        let stats_selected = self.body_view() == View::Stats;
        if self.nav_row(
            ui,
            stats_row,
            Icon::Equalizer,
            "听歌统计",
            None,
            stats_selected,
            collapsed,
            12.8,
        ) {
            self.view = View::Stats;
        }
        let selected = self.body_view() == View::Settings;
        if self.nav_row(
            ui,
            settings_row,
            Icon::Settings,
            "设置",
            None,
            selected,
            collapsed,
            12.8,
        ) {
            self.view = View::Settings;
        }
        if !collapsed {
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + pad + 6.0, settings_row.bottom() + 2.0),
                    vec2(width - 12.0, 15.0),
                ),
                &format!("{VERSION} · {} 首", self.tracks.len()),
                9.8,
                p.text_dim,
            );
        }
        let _ = accent;
    }

    /// 「歌单」小标题 + 新建按钮
    fn draw_playlist_header(&mut self, ui: &mut egui::Ui, rect: Rect, collapsed: bool) {
        let p = self.p();
        let accent = self.accent();
        if collapsed {
            let hit = Rect::from_center_size(rect.center(), vec2(38.0, 26.0));
            let response = ui
                .interact(hit, Id::unique("nav_new_playlist"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("新建歌单");
            if response.hovered() {
                ui.painter()
                    .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hit.center(), Vec2::splat(16.0)),
                Icon::PlaylistAdd,
                if response.hovered() {
                    accent
                } else {
                    p.text_muted
                },
            );
            if response.clicked() {
                self.config.nav_collapsed = false;
                self.config.save();
                self.playlist_open = true;
                self.playlist_name.clear();
            }
            return;
        }

        if self.playlist_batch {
            // 批量管理歌单：全选 / 删除所选 / 退出
            let label = format!("已选 {}", self.playlist_selection.len());
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(rect.min, vec2(width_minus(rect, 96.0), rect.height())),
                &label,
                10.8,
                accent,
            );
            let total = self.store.playlists.len();
            let all = !self.playlist_selection.is_empty() && self.playlist_selection.len() == total;
            let icons = [
                (Icon::CheckSquare, "全选 / 取消全选", 0u8),
                (Icon::Trash, "删除所选歌单", 1),
                (Icon::Close, "退出批量管理", 2),
            ];
            for (glyph, tooltip, kind) in icons {
                let hit = Rect::from_center_size(
                    pos2(rect.right() - 13.0 - kind as f32 * 28.0, rect.center().y),
                    Vec2::splat(24.0),
                );
                let response = ui
                    .interact(hit, Id::unique(("nav_pl_batch_btn", kind)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(tooltip);
                if response.hovered() {
                    ui.painter()
                        .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
                }
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(hit.center(), Vec2::splat(14.0)),
                    if kind == 0 && all {
                        Icon::CheckSquare
                    } else {
                        glyph
                    },
                    if kind == 1 && !self.playlist_selection.is_empty() {
                        accent
                    } else {
                        p.text_muted
                    },
                );
                if response.clicked() {
                    match kind {
                        0 => {
                            if all {
                                self.playlist_selection.clear();
                            } else {
                                self.playlist_selection = (0..total).collect();
                            }
                        }
                        1 => {
                            if !self.playlist_selection.is_empty() {
                                let picked: Vec<usize> =
                                    self.playlist_selection.iter().copied().collect();
                                self.confirm = Some(Confirm::DeletePlaylists(picked));
                            }
                        }
                        _ => {
                            self.playlist_batch = false;
                            self.playlist_selection.clear();
                        }
                    }
                }
            }
            return;
        }

        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(rect.min, vec2(width_minus(rect, 34.0), rect.height())),
            "我的歌单",
            10.8,
            p.text_dim,
        );
        let hit = Rect::from_center_size(
            pos2(rect.right() - 13.0, rect.center().y),
            Vec2::splat(26.0),
        );
        let response = ui
            .interact(hit, Id::unique("nav_new_playlist"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("新建收藏歌单");
        if response.hovered() {
            ui.painter()
                .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
        }
        icons::paint(
            ui.painter(),
            Rect::from_center_size(hit.center(), Vec2::splat(15.0)),
            Icon::Plus,
            if response.hovered() {
                accent
            } else {
                p.text_muted
            },
        );
        if response.clicked() {
            self.playlist_open = !self.playlist_open;
            self.playlist_name.clear();
        }
    }

    /// 新建歌单输入行。返回是否仍在显示。
    fn draw_new_playlist(&mut self, ui: &mut egui::Ui, row: Rect) -> bool {
        let p = self.p();
        let accent = self.accent();
        let field_w = (row.width() - 40.0).max(80.0);
        let field = Rect::from_min_size(row.min, vec2(field_w, 32.0));
        ui.painter().rect_filled(field, theme::RADIUS_SM, p.card);
        ui.painter().rect_stroke(
            field,
            theme::RADIUS_SM,
            egui::Stroke::new(1.0, accent),
            egui::StrokeKind::Inside,
        );
        let mut buffer = std::mem::take(&mut self.playlist_name);
        let response = ui.put(
            field.shrink2(vec2(10.0, 0.0)),
            egui::TextEdit::singleline(&mut buffer)
                .frame(egui::Frame::NONE)
                .hint_text(theme::rich("歌单名称", 11.5, p.text_dim))
                .desired_width(field.width() - 20.0)
                .text_color(p.text)
                .align(egui::Align2::LEFT_CENTER),
        );
        self.playlist_name = buffer;
        if self.playlist_name.is_empty() && !response.has_focus() {
            response.request_focus();
        }
        let submitted = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let confirm = Rect::from_min_size(pos2(field.right() + 5.0, row.top()), vec2(32.0, 32.0));
        let confirm_response = ui
            .interact(confirm, Id::unique("nav_playlist_ok"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("创建");
        ui.painter().rect_filled(confirm, theme::RADIUS_SM, accent);
        icons::paint(
            ui.painter(),
            Rect::from_center_size(confirm.center(), Vec2::splat(15.0)),
            Icon::Check,
            Color32::WHITE,
        );
        if submitted || confirm_response.clicked() {
            self.create_playlist();
        }
        true
    }

    /// 歌单区：滚动 + 拖动排序 + 右键菜单
    fn draw_playlist_list(&mut self, ui: &mut egui::Ui, rect: Rect, collapsed: bool) {
        let p = self.p();
        let accent = self.accent();
        // 先快照，避免遍历时借用 self.store
        struct Row {
            index: usize,
            name: String,
            count: usize,
            icon: String,
            cover: Option<usize>,
        }
        let rows: Vec<Row> = self
            .store
            .playlists
            .iter()
            .enumerate()
            .map(|(index, list)| {
                // 列表按「新加入置顶」保存（add_to_playlist 插入头部），
                // 所以最新封面取 tracks.first()，不是 last()。
                let cover = latest_cover_index(&list.tracks, &self.tracks);
                Row {
                    index,
                    name: list.name.clone(),
                    count: list.tracks.len(),
                    icon: list.icon.clone(),
                    cover,
                }
            })
            .collect();

        if rows.is_empty() && !self.playlist_open && !collapsed {
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left() + 6.0, rect.top() + 4.0),
                    vec2(rect.width() - 12.0, 18.0),
                ),
                "点上方 + 新建收藏歌单",
                10.2,
                p.text_dim,
            );
            return;
        }

        let mut action: Option<NavAction> = None;
        let mut drag_result: Option<(usize, usize)> = None;
        let pointer_y = ui.ctx().pointer_latest_pos().map(|pos| pos.y);

        let _ = ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("scope_nav_playlists")
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("nav_playlists")
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = ROW_GAP;
                        ui.set_width(rect.width());
                        for row in &rows {
                            let (row_rect, response) = ui.allocate_exact_size(
                                vec2(rect.width(), ROW_H),
                                Sense::click_and_drag(),
                            );
                            let selected = self.collection == Collection::Playlist(row.index)
                                && self.body_view() == View::Library;
                            let hover_t = ui.ctx().animate_bool_with_time(
                                Id::unique(("nav_pl_hover", row.index)),
                                response.hovered(),
                                0.12,
                            );
                            let dragging = self.playlist_drag == Some(row.index);
                            // 拖动中的行「提起来」：上浮 + 投影 + 强调描边，交互结果一眼可见
                            let mut visual_rect = row_rect;
                            if dragging {
                                visual_rect = row_rect.translate(vec2(3.0, -3.0)).expand(1.0);
                                theme::soft_shadow(
                                    ui.painter(),
                                    visual_rect,
                                    theme::RADIUS_CTRL as u8,
                                    10.0,
                                    theme::with_alpha(p.shadow, if self.dark() { 150 } else { 72 }),
                                );
                                ui.painter().rect_filled(
                                    visual_rect,
                                    theme::RADIUS_CTRL,
                                    p.card_hover,
                                );
                                ui.painter().rect_stroke(
                                    visual_rect,
                                    theme::RADIUS_CTRL,
                                    egui::Stroke::new(1.2, accent),
                                    egui::StrokeKind::Outside,
                                );
                                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                            }
                            // 目标行的插入位置提示
                            let is_target = self.playlist_drag.is_some()
                                && self.playlist_drag != Some(row.index)
                                && pointer_y
                                    .map(|y| y > row_rect.top() && y < row_rect.bottom())
                                    .unwrap_or(false);
                            if is_target {
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        pos2(row_rect.left() + 4.0, row_rect.top() + 0.5),
                                        vec2(row_rect.width() - 8.0, 2.0),
                                    ),
                                    1.0,
                                    accent,
                                );
                            }

                            // 底色：选中 > 悬停（带动画）> 透明
                            if dragging {
                                // 提起态已经画过底色
                            } else if selected {
                                ui.painter().rect_filled(
                                    visual_rect,
                                    theme::RADIUS_CTRL,
                                    theme::with_opacity(accent, 0.14),
                                );
                                if !collapsed {
                                    ui.painter().rect_filled(
                                        Rect::from_center_size(
                                            pos2(visual_rect.left() + 1.0, visual_rect.center().y),
                                            vec2(3.0, 16.0),
                                        ),
                                        2.0,
                                        accent,
                                    );
                                }
                            } else if hover_t > 0.01 {
                                ui.painter().rect_filled(
                                    visual_rect,
                                    theme::RADIUS_CTRL,
                                    theme::with_alpha(p.text, (10.0 * hover_t) as u8),
                                );
                            }

                            let checked =
                                self.playlist_batch && self.playlist_selection.contains(&row.index);
                            let color = if checked || selected {
                                accent
                            } else if response.hovered() {
                                p.text
                            } else {
                                p.text_muted
                            };

                            if collapsed {
                                let icon_rect =
                                    Rect::from_center_size(visual_rect.center(), Vec2::splat(20.0));
                                self.draw_playlist_glyph(
                                    ui, icon_rect, &row.icon, row.cover, color, 7,
                                );
                                response.clone().on_hover_text(&row.name);
                            } else {
                                if self.playlist_batch {
                                    let box_rect = Rect::from_center_size(
                                        pos2(visual_rect.left() + 18.0, visual_rect.center().y),
                                        Vec2::splat(16.0),
                                    );
                                    ui.painter().rect_filled(
                                        box_rect,
                                        theme::RADIUS_SM,
                                        if checked { accent } else { p.card },
                                    );
                                    ui.painter().rect_stroke(
                                        box_rect,
                                        theme::RADIUS_SM,
                                        egui::Stroke::new(
                                            1.0,
                                            if checked { accent } else { p.text_dim },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    if checked {
                                        icons::paint(
                                            ui.painter(),
                                            box_rect.shrink(3.0),
                                            Icon::Check,
                                            Color32::WHITE,
                                        );
                                    }
                                } else {
                                    let icon_rect = Rect::from_center_size(
                                        pos2(visual_rect.left() + 18.0, visual_rect.center().y),
                                        Vec2::splat(20.0),
                                    );
                                    self.draw_playlist_glyph(
                                        ui, icon_rect, &row.icon, row.cover, color, 6,
                                    );
                                }
                                theme::text_in(
                                    ui.painter(),
                                    ui,
                                    Rect::from_min_size(
                                        pos2(
                                            visual_rect.left() + 34.0,
                                            visual_rect.center().y - 10.0,
                                        ),
                                        vec2((visual_rect.width() - 76.0).max(40.0), 20.0),
                                    ),
                                    &row.name,
                                    12.6,
                                    color,
                                );
                                if row.count > 0 {
                                    theme::text_right(
                                        ui.painter(),
                                        ui,
                                        Rect::from_min_size(
                                            pos2(
                                                visual_rect.right() - 36.0,
                                                visual_rect.center().y - 8.0,
                                            ),
                                            vec2(28.0, 16.0),
                                        ),
                                        &row.count.to_string(),
                                        10.2,
                                        if checked || selected {
                                            theme::with_alpha(accent, 200)
                                        } else {
                                            p.text_dim
                                        },
                                    );
                                }
                            }

                            response.clone().on_hover_cursor(CursorIcon::PointingHand);

                            // 拖动排序
                            if response.drag_started() && !self.playlist_batch {
                                self.playlist_drag = Some(row.index);
                            }
                            if let (Some(pointer_y), Some(from)) = (pointer_y, self.playlist_drag)
                                && !self.playlist_batch
                            {
                                let offset = pointer_y - row_rect.top();
                                if offset > 0.0 && offset < row_rect.height() && from != row.index {
                                    drag_result = Some((from, row.index));
                                }
                            }

                            // 右键
                            let menu_index = row.index;
                            response.context_menu(|ui| {
                                ui.set_min_width(160.0);
                                if ui.button("打开歌单").clicked() {
                                    action = Some(NavAction::Open(menu_index));
                                    ui.close();
                                }
                                if ui.button("重命名歌单").clicked() {
                                    action = Some(NavAction::Rename(menu_index, row.name.clone()));
                                    ui.close();
                                }
                                ui.menu_button("自定义图标", |ui| {
                                    if ui.button("🎵 使用列表最新封面").clicked() {
                                        action =
                                            Some(NavAction::SetIcon(menu_index, String::new()));
                                        ui.close();
                                    }
                                    ui.separator();
                                    for (key, label) in PLAYLIST_ICONS {
                                        if ui.button(label).clicked() {
                                            action = Some(NavAction::SetIcon(
                                                menu_index,
                                                key.to_string(),
                                            ));
                                            ui.close();
                                        }
                                    }
                                });
                                if ui.button("批量管理歌单").clicked() {
                                    action = Some(NavAction::BatchLists(menu_index));
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("删除歌单").clicked() {
                                    action = Some(NavAction::Delete(menu_index));
                                    ui.close();
                                }
                            });

                            if response.clicked() && !response.drag_started() {
                                if self.playlist_batch {
                                    if !self.playlist_selection.remove(&row.index) {
                                        self.playlist_selection.insert(row.index);
                                    }
                                } else {
                                    self.set_collection(Collection::Playlist(row.index));
                                }
                            }
                        }
                        ui.add_space(6.0);
                    });
            },
        );

        if let Some((from, to)) = drag_result
            && self.store.move_playlist(from, to)
        {
            self.playlist_drag = Some(to);
            self.store.save();
            if let Collection::Playlist(current) = self.collection
                && current == from
            {
                self.collection = Collection::Playlist(to);
            }
        }
        if ui.ctx().input(|i| i.pointer.any_released()) {
            self.playlist_drag = None;
        }

        match action {
            Some(NavAction::Open(index)) => self.set_collection(Collection::Playlist(index)),
            Some(NavAction::Rename(index, name)) => {
                self.playlist_rename = Some((index, name));
            }
            Some(NavAction::SetIcon(index, icon)) => {
                if let Some(list) = self.store.playlists.get_mut(index) {
                    list.icon = icon;
                    self.store.save();
                    self.notify("图标已更新");
                }
            }
            Some(NavAction::BatchLists(index)) => {
                self.playlist_batch = true;
                self.playlist_selection.clear();
                self.playlist_selection.insert(index);
                self.playlist_open = false;
                self.notify("已选 1 个歌单，点选更多后可批量删除");
            }
            Some(NavAction::Delete(index)) => {
                self.confirm = Some(Confirm::DeletePlaylist(index));
            }
            None => {}
        }
    }

    /// 列表图标：自定义图标优先，否则用列表最新一首的封面。
    fn draw_playlist_glyph(
        &mut self,
        ui: &egui::Ui,
        rect: Rect,
        icon: &str,
        cover: Option<usize>,
        color: Color32,
        radius: u8,
    ) {
        if icon.is_empty()
            && let Some(index) = cover
        {
            self.draw_cover(ui, rect, index, radius);
            return;
        }
        if let Some(glyph) = playlist_icon(icon) {
            icons::paint(ui.painter(), rect.shrink(2.0), glyph, color);
        } else if let Some(index) = cover {
            self.draw_cover(ui, rect, index, radius);
        } else {
            icons::paint(ui.painter(), rect.shrink(2.0), Icon::List, color);
        }
    }

    /// 导航行。返回是否点击。
    // 参数即为一行所需的全部语义（位置/图标/文案/计数/选中/折叠），打包成 struct 反而更绕。
    #[allow(clippy::too_many_arguments)]
    fn nav_row(
        &self,
        ui: &mut egui::Ui,
        rect: Rect,
        icon: Icon,
        label: &str,
        count: Option<usize>,
        selected: bool,
        collapsed: bool,
        label_size: f32,
    ) -> bool {
        let p = self.p();
        let accent = self.accent();
        let response = ui
            .interact(rect, Id::unique(("nav_row", label)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if collapsed {
            let _ = response.clone().on_hover_text(label);
        }
        let hover_t = ui.ctx().animate_bool_with_time(
            Id::unique(("nav_row_hover", label)),
            response.hovered(),
            0.12,
        );
        if selected {
            ui.painter()
                .rect_filled(rect, theme::RADIUS_CTRL, theme::with_opacity(accent, 0.14));
            if !collapsed {
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(rect.left() + 1.0, rect.center().y),
                        vec2(3.0, 16.0),
                    ),
                    2.0,
                    accent,
                );
            }
        } else if hover_t > 0.01 {
            ui.painter().rect_filled(
                rect,
                theme::RADIUS_CTRL,
                theme::with_alpha(p.text, (10.0 * hover_t) as u8),
            );
        }

        let color = if selected {
            accent
        } else if response.hovered() {
            p.text
        } else {
            p.text_muted
        };

        if collapsed {
            icons::paint(
                ui.painter(),
                Rect::from_center_size(rect.center(), Vec2::splat(19.0)),
                icon,
                color,
            );
            return response.clicked();
        }

        icons::paint(
            ui.painter(),
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(18.0)),
            icon,
            color,
        );
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 34.0, rect.center().y - 10.0),
                vec2((rect.width() - 78.0).max(40.0), 20.0),
            ),
            label,
            label_size,
            color,
        );
        if let Some(count) = count
            && count > 0
        {
            theme::text_right(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.right() - 36.0, rect.center().y - 8.0),
                    vec2(28.0, 16.0),
                ),
                &count.to_string(),
                10.2,
                if selected {
                    theme::with_alpha(accent, 200)
                } else {
                    p.text_dim
                },
            );
        }
        response.clicked()
    }

    /// 歌单重命名对话框。
    pub(super) fn draw_playlist_rename(&mut self, ctx: &egui::Context) {
        let Some((index, mut name)) = self.playlist_rename.take() else {
            return;
        };
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let width = 380.0_f32.min(screen.width() - 40.0);
        let mut save = false;
        let mut cancel = false;
        let anim = ctx.animate_bool_with_time(Id::unique("playlist_rename_anim"), true, 0.16);
        egui::Area::new(Id::unique("playlist_rename_dialog"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, (1.0 - anim) * 14.0))
            .show(ctx, |ui| {
                ui.set_opacity(anim.clamp(0.0, 1.0));
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 12],
                        blur: 28,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(20))
                    .show(ui, |ui| {
                        ui.set_width(width - 40.0);
                        ui.label(theme::heading("重命名歌单", 16.0, p.text));
                        ui.add_space(12.0);
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut name)
                                .hint_text("歌单名称")
                                .desired_width(ui.available_width())
                                .text_color(p.text)
                                .background_color(p.card_hover),
                        );
                        if !response.has_focus() {
                            response.request_focus();
                        }
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let apply_button =
                                    egui::Button::new(theme::rich("保存", 12.0, Color32::WHITE))
                                        .fill(accent)
                                        .corner_radius(theme::RADIUS_SM);
                                if ui.add(apply_button).clicked() {
                                    save = true;
                                }
                                if widgets::button(
                                    ui,
                                    "取消",
                                    widgets::ButtonKind::Ghost,
                                    p,
                                    accent,
                                ) {
                                    cancel = true;
                                }
                            });
                        });
                    });
            });
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            save = true;
        }
        if save {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                self.notify("歌单名称不能为空");
                self.playlist_rename = Some((index, name));
            } else {
                let name = trimmed.to_string();
                if let Some(list) = self.store.playlists.get_mut(index) {
                    list.name = name.clone();
                }
                self.store.save();
                self.notify(format!("歌单已重命名为「{name}」"));
            }
        } else if !cancel {
            self.playlist_rename = Some((index, name));
        }
    }

    fn create_playlist(&mut self) {
        let name = self.playlist_name.clone();
        let index = self.store.create_playlist(&name);
        self.store.save();
        let created = self.store.playlists[index].name.clone();
        self.playlist_open = false;
        self.playlist_name.clear();
        tracing::info!(name = %created, "新建收藏歌单");
        self.set_collection(Collection::Playlist(index));
        self.notify(format!("已创建歌单「{created}」"));
    }
}

fn width_minus(rect: Rect, amount: f32) -> f32 {
    (rect.width() - amount).max(20.0)
}

/// 列表图标用最新加入曲目的封面：列表内部顺序是新增置顶，
/// 因此从头部开始找第一个仍在曲库里的路径。
fn latest_cover_index(playlist_tracks: &[String], tracks: &[Track]) -> Option<usize> {
    playlist_tracks.iter().find_map(|path| {
        tracks
            .iter()
            .position(|track| track.path.to_string_lossy() == path.as_str())
    })
}

#[cfg(test)]
mod tests {
    use super::latest_cover_index;
    use crate::library::Track;
    use std::path::PathBuf;
    use std::time::Duration;

    fn track(name: &str) -> Track {
        Track {
            path: PathBuf::from(name),
            title: name.to_string(),
            artist: String::new(),
            album: String::new(),
            duration: Duration::from_secs(1),
            lyrics: Vec::new(),
            cover_bytes: None,
            linked: false,
        }
    }

    #[test]
    fn playlist_icon_uses_newest_added_track() {
        let tracks = vec![track("old.mp3"), track("new.mp3")];
        let playlist = vec!["new.mp3".to_string(), "old.mp3".to_string()];
        assert_eq!(latest_cover_index(&playlist, &tracks), Some(1));
    }

    #[test]
    fn playlist_icon_skips_missing_tracks() {
        let tracks = vec![track("old.mp3")];
        let playlist = vec!["gone.mp3".to_string(), "old.mp3".to_string()];
        assert_eq!(latest_cover_index(&playlist, &tracks), Some(0));
    }
}
