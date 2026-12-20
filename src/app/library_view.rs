//! 曲库页：集合标题、搜索、批量选择、列表 / 网格两种呈现方式。
//!
//! 交互约定（REQ-001 UI-025~UI-031）：
//! - 单击选中，双击播放（不再单击即播）；
//! - 点表头按 标题 / 艺术家 / 专辑 排序，再点一次切换升降序，不提供按时长排序；
//! - 行右键：喜欢、加入歌单（悬停展开子面板）、在线匹配、移除；
//! - 批量模式：行首变勾选框，顶部出现批量操作条。

use super::*;
use crate::sort::SortKey;
use crate::widgets;

impl MusicApp {
    pub(super) fn draw_library(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);

        // ---------------- 标题行
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    if self.detail.is_some() {
                        let back = ui
                            .add(
                                egui::Button::new(theme::rich("‹ 返回", 11.5, accent)).frame(false),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("返回之前的歌单");
                        if back.clicked() {
                            self.close_detail();
                        }
                    }
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                    icons::paint(
                        ui.painter(),
                        Rect::from_center_size(icon_rect.center(), Vec2::splat(20.0)),
                        self.collection_icon(),
                        accent,
                    );
                    ui.label(theme::heading(self.collection_title(), 23.0, p.text));
                });
                ui.add_space(3.0);
                let subtitle = if self.visible.is_empty() {
                    "还没有曲目".to_string()
                } else {
                    format!("{} 首", self.visible.len())
                };
                ui.label(theme::rich(subtitle, 11.6, p.text_dim));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // 曲库管理三件套（文件夹 / 导入 / 重扫）只在音乐库页出现；
                // 最近播放 / 我的喜欢 / 自建歌单等集合页不显示这些整库级操作。
                let show_library_tools =
                    self.collection == Collection::All && self.detail.is_none();
                if show_library_tools {
                    if widgets::icon_button(
                        ui,
                        Icon::Folder,
                        32.0,
                        17.0,
                        p.text_muted,
                        p.card_hover,
                        "打开音乐文件夹",
                    ) {
                        self.open_music_folder();
                    }
                    ui.add_space(2.0);
                    if widgets::icon_button(
                        ui,
                        Icon::Import,
                        32.0,
                        17.0,
                        if self.import_open {
                            accent
                        } else {
                            p.text_muted
                        },
                        p.card_hover,
                        "导入音乐",
                    ) {
                        self.import_open = !self.import_open;
                        self.import_path = String::new();
                    }
                    ui.add_space(2.0);
                }
                let selected = if self.view_mode == ViewMode::List {
                    0
                } else {
                    1
                };
                if let Some(index) = widgets::segmented(
                    ui,
                    &[(Icon::List, "列表"), (Icon::Grid, "卡片")],
                    selected,
                    62.0,
                    p,
                    accent,
                ) {
                    self.set_view_mode(if index == 0 {
                        ViewMode::List
                    } else {
                        ViewMode::Grid
                    });
                }
                if show_library_tools {
                    ui.add_space(2.0);
                    if widgets::icon_button(
                        ui,
                        Icon::Refresh,
                        32.0,
                        17.0,
                        p.text_muted,
                        p.card_hover,
                        "重新扫描曲库",
                    ) {
                        self.rescan();
                    }
                }
                // 歌手/专辑详情页：最新（添加顺序）/ 最热（收听次数）切换（UI-122）
                if self.detail.is_some() {
                    ui.add_space(2.0);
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
                }
            });
        });

        ui.add_space(14.0);
        self.draw_search(ui, width);
        ui.add_space(10.0);

        if self.import_open {
            self.draw_import_panel(ui, width);
            ui.add_space(10.0);
        }
        if self.select_mode {
            self.draw_selection_bar(ui, width);
            ui.add_space(8.0);
        }

        if self.visible.is_empty() {
            let (icon, title, hint) = if !self.search.trim().is_empty() {
                (Icon::Search, "没有匹配的曲目", "换个关键词，或清空搜索框")
            } else {
                match self.collection {
                    Collection::All => (
                        Icon::MusicNote,
                        "曲库空空如也",
                        "点右上角导入音乐，或把音频文件拖进窗口",
                    ),
                    Collection::Recent => {
                        (Icon::Clock, "还没有播放记录", "播放任意曲目后会出现在这里")
                    }
                    Collection::Liked => (
                        Icon::Heart,
                        "还没有喜欢的歌曲",
                        "悬停曲目行，点右侧心形即可喜欢",
                    ),
                    Collection::Playlist(_) => (
                        Icon::PlaylistAdd,
                        "这个歌单还是空的",
                        "在曲库中右键曲目，选择加入此歌单",
                    ),
                }
            };
            widgets::empty_state(ui, icon, title, hint, p, accent);
            return;
        }

        match self.view_mode {
            ViewMode::List => self.draw_track_table(ui, width),
            ViewMode::Grid => self.draw_album_grid(ui, width),
        }
    }

    fn draw_search(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let height = 38.0;
        // 局部搜索框只占内容区的一部分，不再拉满整行（避免空旷的长条）。
        let search_w = width.min(360.0);
        let (frame, _) = ui.allocate_exact_size(vec2(search_w, height), Sense::hover());
        ui.painter().rect_filled(frame, theme::RADIUS_CTRL, p.card);
        let icon_rect = Rect::from_center_size(
            pos2(frame.left() + 18.0, frame.center().y),
            Vec2::splat(18.0),
        );
        icons::paint(ui.painter(), icon_rect, Icon::Search, p.text_dim);
        let clear_w = if self.search.is_empty() { 0.0 } else { 28.0 };
        let field = Rect::from_min_max(
            pos2(frame.left() + 34.0, frame.top()),
            pos2(frame.right() - 10.0 - clear_w, frame.bottom()),
        );
        // 先保存旧值再 take：直接拿 take 后的 self.search（此时已是空串）比较，
        // 退格清空时 buffer 与它相等，changed=false，导致列表一直停在筛选态。
        let previous = self.search.clone();
        let mut buffer = std::mem::take(&mut self.search);
        let response = ui.put(
            field.shrink2(vec2(0.0, 8.0)),
            egui::TextEdit::singleline(&mut buffer)
                .frame(egui::Frame::NONE)
                .hint_text(theme::rich(
                    "搜索标题 / 歌手 / 拼音首字母",
                    12.8,
                    p.text_dim,
                ))
                .desired_width(field.width())
                .text_color(p.text)
                .align(egui::Align2::LEFT_CENTER),
        );
        let changed = buffer != previous;
        self.search = buffer;
        if self.focus_search {
            response.request_focus();
            self.focus_search = false;
        }
        if changed {
            self.rebuild_visible();
        }
        if response.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter))
            && !self.visible.is_empty()
        {
            let first = self.visible[0];
            self.play_index_with(first, true);
        }
        if !self.search.is_empty() {
            let hit = Rect::from_center_size(
                pos2(frame.right() - 22.0, frame.center().y),
                Vec2::splat(22.0),
            );
            let clear = ui
                .interact(hit, Id::unique("search_clear"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("清除搜索");
            if clear.hovered() {
                ui.painter()
                    .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(hit.center(), Vec2::splat(12.0)),
                Icon::Close,
                p.text_muted,
            );
            if clear.clicked() {
                self.search.clear();
                self.rebuild_visible();
            }
        }
    }

    /// 批量操作条
    fn draw_selection_bar(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        let height = 40.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        ui.painter()
            .rect_filled(rect, theme::RADIUS_CTRL, theme::with_opacity(accent, 0.12));
        let label = format!("已选 {} 首", self.selection.len());
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 14.0, rect.center().y - 10.0),
                vec2(120.0, 20.0),
            ),
            &label,
            12.2,
            accent,
        );
        let actions: [(&str, Icon); 3] = [
            ("全选", Icon::CheckSquare),
            ("加入歌单", Icon::PlaylistAdd),
            ("删除", Icon::Trash),
        ];
        let mut clicked: Option<usize> = None;
        let mut right = rect.right() - 8.0;
        for (index, (text, icon)) in actions.iter().enumerate().rev() {
            let text_w = 14.0 + 4.0 + text.chars().count() as f32 * 12.0;
            let hit = Rect::from_min_size(
                pos2(right - text_w - 12.0, rect.center().y - 14.0),
                vec2(text_w + 12.0, 28.0),
            );
            right = hit.left() - 4.0;
            let response = ui
                .interact(hit, Id::unique(("sel_action", index)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.hovered() {
                ui.painter()
                    .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
            }
            let color = p.text;
            icons::paint(
                ui.painter(),
                Rect::from_center_size(pos2(hit.left() + 16.0, hit.center().y), Vec2::splat(15.0)),
                *icon,
                color,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(hit.left() + 28.0, hit.center().y - 9.0),
                    vec2(hit.width() - 30.0, 18.0),
                ),
                text,
                11.6,
                color,
            );
            if response.clicked() {
                clicked = Some(index);
            }
        }
        // 退出按钮
        let exit = Rect::from_center_size(
            pos2(rect.left() + 96.0 + 16.0, rect.center().y),
            Vec2::splat(24.0),
        );
        let exit_response = ui
            .interact(exit, Id::unique("sel_exit"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("退出批量选择 (Esc)");
        icons::paint(
            ui.painter(),
            Rect::from_center_size(exit.center(), Vec2::splat(13.0)),
            Icon::Close,
            if exit_response.hovered() {
                p.text
            } else {
                p.text_dim
            },
        );

        match clicked {
            Some(0) => {
                if self.selection.len() == self.visible.len() {
                    self.selection.clear();
                } else {
                    self.selection = self.visible.iter().copied().collect();
                }
            }
            Some(1) => self.open_playlist_picker_for_selection(),
            Some(2) => {
                let indices: Vec<usize> = self.selection.iter().copied().collect();
                self.request_delete(indices);
            }
            _ => {}
        }
        if exit_response.clicked() {
            self.select_mode = false;
            self.selection.clear();
        }
    }

    /// 批量「加入歌单」：把所有歌单按钮排在一条弹层里。
    fn open_playlist_picker_for_selection(&mut self) {
        if self.store.playlists.is_empty() {
            self.notify("先在左侧新建一个歌单");
            return;
        }
        // 追加到一个临时列表里最简单直接：批量加入第一个列表并不合理，这里逐个问
        // 用一个小浮层列出全部列表，点哪个就批量加入哪个。
        self.batch_playlist_picker = true;
    }

    /// 导入面板：路径输入 + 拖拽提示 + 打开文件夹
    fn draw_import_panel(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        egui::Frame::new()
            .fill(p.card)
            .corner_radius(theme::RADIUS_CTRL)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.horizontal(|ui| {
                    ui.label(theme::rich("导入音乐", 12.6, p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(theme::rich(
                            format!(
                                "{} · {}",
                                self.import_mode().label(),
                                self.config.music_dir.display()
                            ),
                            10.0,
                            p.text_dim,
                        ));
                    });
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let field_w = (ui.available_width() - 210.0).max(120.0);
                    egui::Frame::new()
                        .fill(p.bg)
                        .corner_radius(theme::RADIUS_SM)
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut self.import_path)
                                    .frame(egui::Frame::NONE)
                                    .hint_text(theme::rich(
                                        "粘贴音频文件或文件夹路径，或直接把文件拖进窗口",
                                        11.4,
                                        p.text_dim,
                                    ))
                                    .desired_width(field_w)
                                    .text_color(p.text)
                                    .align(egui::Align2::LEFT_CENTER),
                            );
                            if self.import_path.is_empty() {
                                response.request_focus();
                            }
                            let go = response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if go {
                                let path = PathBuf::from(self.import_path.trim());
                                if path.exists() {
                                    self.import_paths(&[path]);
                                    self.import_open = false;
                                } else {
                                    self.notify("路径不存在");
                                }
                            }
                        });
                    ui.add_space(6.0);
                    if widgets::button(ui, "导入", widgets::ButtonKind::Primary, p, accent) {
                        let path = PathBuf::from(self.import_path.trim());
                        if path.exists() {
                            self.import_paths(&[path]);
                            self.import_open = false;
                        } else {
                            self.notify("先填写有效的文件或文件夹路径");
                        }
                    }
                    if widgets::button(ui, "打开文件夹", widgets::ButtonKind::Secondary, p, accent)
                    {
                        self.open_music_folder();
                    }
                });
                ui.add_space(6.0);
                ui.label(theme::rich(
                    "复制：按「艺术家 - 专辑」建文件夹，音频 / 歌词 / 封面一起放进去；链接：只登记原路径，同步数据存到应用目录",
                    10.2,
                    p.text_dim,
                ));
            });
    }

    /// 表头：最近播放只读（固定按播放时间倒序），其它集合可点击排序
    fn draw_table_header(&mut self, ui: &mut egui::Ui, cols: &Columns, width: f32) {
        let p = self.p();
        let accent = self.accent();
        let height = 26.0;
        let (header, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let sort = self.sort;
        let sortable = self.collection.sortable();

        for (key, x, limit) in [
            (SortKey::Title, cols.title_l, cols.artist_l - cols.title_l),
            (SortKey::Artist, cols.artist_l, cols.album_l - cols.artist_l),
            (
                SortKey::Album,
                cols.album_l,
                cols.heart_x - 30.0 - cols.album_l,
            ),
        ] {
            let label_w = 46.0_f32.min(limit.max(30.0));
            let label_rect = Rect::from_min_size(
                pos2(header.left() + x, header.center().y - 9.0),
                vec2(label_w, 18.0),
            );
            if !sortable {
                // 最近播放的固定时间顺序本身就是排序依据，表头不再提供点击排序与箭头。
                theme::text_in(ui.painter(), ui, label_rect, key.label(), 10.8, p.text_dim);
                continue;
            }
            let hit = Rect::from_min_size(
                pos2(header.left() + x - 6.0, header.top()),
                vec2(label_w + 20.0, height),
            );
            let response = ui
                .interact(hit, Id::unique(("sort", key.key())), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("点击排序：升序 → 降序 → 自然序");
            let active = sort.is_some_and(|sort| sort.key == key);
            let color = if active {
                accent
            } else if response.hovered() {
                p.text
            } else {
                p.text_dim
            };
            theme::text_in(ui.painter(), ui, label_rect, key.label(), 10.8, color);
            if active {
                let ascending = sort.unwrap().dir == crate::sort::SortDir::Asc;
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(header.left() + x + label_w + 6.0, header.center().y),
                        Vec2::splat(12.0),
                    ),
                    if ascending {
                        Icon::CaretUp
                    } else {
                        Icon::CaretDown
                    },
                    accent,
                );
            } else if response.hovered() {
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(header.left() + x + label_w + 6.0, header.center().y),
                        Vec2::splat(11.0),
                    ),
                    Icon::Sort,
                    p.text_dim,
                );
            }
            if response.clicked() {
                self.apply_sort_key(key);
            }
        }

        // 时长：只展示，不参与排序
        theme::text_right(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(header.left() + cols.dur_r - 34.0, header.center().y - 9.0),
                vec2(34.0, 18.0),
            ),
            "时长",
            10.8,
            p.text_dim,
        );
    }

    pub(super) fn draw_track_table(&mut self, ui: &mut egui::Ui, width: f32) {
        let cols = Columns::for_width(width);
        self.draw_table_header(ui, &cols, width);
        ui.add_space(2.0);

        let total = self.visible.len();
        // 快照行 -> 曲目映射：某些交互（喜欢 / 列表变更）会在绘制中途重建 visible，
        // 继续用新的 visible 配旧的行号会越界。绘制只读这份快照，下一帧再反映新顺序。
        let rows = self.visible.clone();
        let mode = crate::paging::ListMode::parse(&self.config.list_mode);
        if mode == crate::paging::ListMode::Paged {
            let page_size = crate::paging::page_size_for_height(
                ui.available_height(),
                ROW_HEIGHT,
                self.config.page_size,
            );
            let view = crate::paging::page_view(total, page_size, self.page_index);
            self.page_index = view.page;
            ui.spacing_mut().item_spacing.y = 0.0;
            let table_top = ui.cursor().top();
            for offset in view.start..view.end {
                let Some(&index) = rows.get(offset) else {
                    continue;
                };
                self.draw_track_row(ui, offset, index, &cols, width);
            }
            // 框选（UI-123）：批量模式下 Alt+左键拖拽画选区，松开选中经过的行。
            self.handle_marquee(ui, table_top, &rows);
            ui.add_space(8.0);
            self.draw_pagination_bar(ui, width, view);
        } else {
            egui::ScrollArea::vertical()
                .id_salt("track_table")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, total, |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in range {
                        let Some(&index) = rows.get(row) else {
                            continue;
                        };
                        self.draw_track_row(ui, row, index, &cols, width);
                    }
                });
        }
    }

    /// 框选（UI-123）：批量模式下 Alt + 左键拖拽画矩形，松开后选中覆盖的行。
    /// 用 `marquee::selected_rows` 做纯几何判定；普通点击不受影响。
    fn handle_marquee(&mut self, ui: &mut egui::Ui, table_top: f32, rows: &[usize]) {
        let alt = ui.input(|i| i.modifiers.alt);
        if !self.select_mode || !alt {
            self.marquee = None;
            return;
        }
        let (down, released, pos) = ui.input(|i| {
            (
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        let Some(pos) = pos else {
            self.marquee = None;
            return;
        };
        if down {
            match self.marquee {
                Some((start, _)) => self.marquee = Some((start, pos)),
                None => self.marquee = Some((pos, pos)),
            }
        }
        if let Some((start, end)) = self.marquee {
            let rect = Rect::from_two_pos(start, end);
            ui.painter()
                .rect_filled(rect, 2.0, theme::with_alpha(self.accent(), 48));
            ui.painter().rect_stroke(
                rect,
                2.0,
                egui::Stroke::new(1.0, self.accent()),
                egui::StrokeKind::Inside,
            );
            if released {
                let picked = crate::marquee::selected_rows(table_top, ROW_HEIGHT, start.y, end.y);
                for row in picked {
                    if let Some(&index) = rows.get(row) {
                        self.selection.insert(index);
                    }
                }
                self.marquee = None;
            }
        }
        if released {
            self.marquee = None;
        }
    }

    /// 分页控件：上一页 / 第 X/Y 页 / 下一页，页码即使只有一页也显示（UI-120）。
    fn draw_pagination_bar(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        view: crate::paging::PageView,
    ) {
        let p = self.p();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
        ui.painter().rect_filled(rect, theme::RADIUS_CTRL, p.card);
        let cy = rect.center().y;
        // 上一页按钮
        let prev_rect = Rect::from_center_size(pos2(rect.left() + 24.0, cy), Vec2::splat(24.0));
        let prev = ui
            .interact(prev_rect, ui.scope_id().with("page_prev"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("上一页");
        icons::paint(
            ui.painter(),
            prev_rect.shrink(4.0),
            Icon::ChevronLeft,
            if view.page > 0 { p.text } else { p.text_muted },
        );
        if prev.clicked() && self.page_index > 0 {
            self.page_index -= 1;
        }
        // 页码居中
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_center_size(rect.center(), vec2(120.0, 22.0)),
            &format!("第 {} / {} 页", view.page + 1, view.pages),
            11.4,
            p.text,
        );
        // 下一页按钮
        let next_rect = Rect::from_center_size(pos2(rect.right() - 24.0, cy), Vec2::splat(24.0));
        let next = ui
            .interact(next_rect, ui.scope_id().with("page_next"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("下一页");
        icons::paint(
            ui.painter(),
            next_rect.shrink(4.0),
            Icon::ChevronRight,
            if view.page + 1 < view.pages {
                p.text
            } else {
                p.text_muted
            },
        );
        if next.clicked() && self.page_index + 1 < view.pages {
            self.page_index += 1;
        }
    }

    fn draw_track_row(
        &mut self,
        ui: &mut egui::Ui,
        row: usize,
        index: usize,
        cols: &Columns,
        width: f32,
    ) {
        let p = self.p();
        let accent = self.accent();
        let (full, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
        let rect = Rect::from_min_size(full.min, vec2(width, ROW_BODY));
        // 播放态归属发起播放的列表：同一首歌在别的列表里只是普通曲目
        let is_current = self.is_current_in_scope(index);
        let is_selected = self.selected == Some(index);
        let checked = self.selection.contains(&index);
        // 用指针位置判断，而不是 response.hovered()：行内还有心形等更小的控件
        let hovered = ui.rect_contains_pointer(rect);

        let background = if checked && self.select_mode {
            theme::with_opacity(accent, 0.16)
        } else if is_current {
            theme::with_opacity(accent, 0.10)
        } else if hovered {
            p.hover_wash()
        } else if is_selected {
            p.select_wash()
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, theme::RADIUS_CTRL, background);
        if is_current {
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(rect.left() + 2.0, rect.center().y), vec2(3.0, 18.0)),
                2.0,
                accent,
            );
        }
        response.clone().on_hover_cursor(CursorIcon::PointingHand);

        let cy = rect.center().y;

        // 序号 / 勾选：播放按钮已收进封面，这里只保留序号与批量勾选
        let slot = Rect::from_center_size(pos2(rect.left() + cols.num_x, cy), vec2(26.0, 26.0));
        let slot_response = ui
            .interact(slot, ui.scope_id().with(("slot", index)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if self.select_mode {
            icons::paint(
                ui.painter(),
                Rect::from_center_size(slot.center(), Vec2::splat(17.0)),
                if checked {
                    Icon::CheckSquare
                } else {
                    Icon::Square
                },
                if checked { accent } else { p.text_dim },
            );
        } else {
            theme::text_center(
                ui.painter(),
                ui,
                Rect::from_min_size(pos2(slot.left(), cy - 9.0), vec2(slot.width(), 18.0)),
                &(row + 1).to_string(),
                11.0,
                if is_current { accent } else { p.text_dim },
            );
        }

        // 封面缩略图：悬停 / 播放中叠播放按钮，单击它就能播放或暂停
        let thumb = Rect::from_min_size(
            pos2(rect.left() + cols.cover_l, cy - 19.0),
            Vec2::splat(38.0),
        );
        self.draw_cover(ui, thumb, index, 7);
        let thumb_hovered = ui.rect_contains_pointer(thumb);
        if thumb_hovered || is_current {
            let wash = if thumb_hovered { 150 } else { 90 };
            ui.painter().rect_filled(
                thumb,
                7.0,
                theme::with_alpha(Color32::from_rgb(12, 14, 20), wash),
            );
            let paused = !(is_current && self.playing());
            icons::paint(
                ui.painter(),
                Rect::from_center_size(thumb.center(), Vec2::splat(17.0)),
                if paused { Icon::Play } else { Icon::Pause },
                Color32::WHITE,
            );
        }
        let thumb_response = ui
            .interact(
                thumb,
                ui.scope_id().with(("thumb_play", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if is_current && self.playing() {
                "暂停"
            } else {
                "播放"
            });

        // 标题（当前曲目用粗体 + 强调色）
        let title_rect = Rect::from_min_size(
            pos2(rect.left() + cols.title_l, cy - 11.0),
            vec2((cols.artist_l - cols.title_l - 16.0).max(40.0), 22.0),
        );
        let title = self.track_title(index);
        let title_color = if is_current { accent } else { p.text };
        if is_current {
            theme::text_in_bold(ui.painter(), ui, title_rect, &title, 13.2, title_color);
        } else {
            theme::text_in(ui.painter(), ui, title_rect, &title, 13.2, title_color);
        }
        if self.tracks[index].linked {
            icons::paint(
                ui.painter(),
                Rect::from_min_size(pos2(title_rect.right() + 2.0, cy - 6.0), Vec2::splat(12.0)),
                Icon::Link,
                p.text_dim,
            );
        }

        let artist_rect = Rect::from_min_size(
            pos2(rect.left() + cols.artist_l, cy - 9.0),
            vec2((cols.album_l - cols.artist_l - 16.0).max(40.0), 18.0),
        );
        let artist = self.track_artist(index);
        let artist_link = ui
            .interact(
                artist_rect,
                ui.scope_id().with(("artist_link", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("查看该歌手的全部歌曲");
        if artist_link.hovered() {
            ui.painter()
                .rect_filled(artist_rect, theme::RADIUS_SM, p.hover_wash());
        }
        theme::text_in(
            ui.painter(),
            ui,
            artist_rect,
            &artist,
            12.0,
            if artist_link.hovered() {
                p.text
            } else {
                p.text_muted
            },
        );
        let mut open_detail: Option<TrackDetail> = None;
        if artist_link.clicked() {
            open_detail = Some(TrackDetail {
                kind: DetailKind::Artist,
                name: artist.clone(),
            });
        }

        let album_rect = Rect::from_min_size(
            pos2(rect.left() + cols.album_l, cy - 9.0),
            vec2((cols.heart_x - 36.0 - cols.album_l).max(40.0), 18.0),
        );
        // 搜索态且曲目命中歌词时，用「命中歌词句」替换专辑列，命中字符按主题主色高亮，
        // tooltip 带出命中句及后两句上下文（对应 UI-114）。
        if let Some(&hit) = self.lyric_hit_map.get(&index) {
            let lines = &self.tracks[index].lyrics;
            if let Some(line) = lines.get(hit.line) {
                let tip = lines
                    .iter()
                    .skip(hit.line)
                    .take(3)
                    .map(|l| l.text.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.painter().rect_filled(
                    album_rect,
                    theme::RADIUS_SM,
                    theme::with_opacity(accent, 0.08),
                );
                ui.interact(
                    album_rect,
                    ui.scope_id().with(("lyric_hit", index)),
                    Sense::hover(),
                )
                .on_hover_text(format!("歌词命中：\n{tip}"));
                theme::text_highlighted(
                    ui.painter(),
                    ui,
                    album_rect.shrink2(vec2(4.0, 0.0)),
                    &line.text,
                    11.2,
                    p.text_muted,
                    accent,
                    hit.start,
                    hit.end,
                );
            }
        } else {
            let album = self.tracks[index].album.clone();
            let album_label = if album.is_empty() {
                "未知专辑"
            } else {
                album.as_str()
            };
            let album_link = ui
                .interact(
                    album_rect,
                    ui.scope_id().with(("album_link", index)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("查看该专辑");
            if album_link.hovered() {
                ui.painter()
                    .rect_filled(album_rect, theme::RADIUS_SM, p.hover_wash());
            }
            theme::text_in(
                ui.painter(),
                ui,
                album_rect,
                album_label,
                11.6,
                if album_link.hovered() {
                    p.text
                } else {
                    p.text_dim
                },
            );
            if album_link.clicked() {
                open_detail = Some(TrackDetail {
                    kind: DetailKind::Album,
                    name: album_label.to_string(),
                });
            }
        }

        theme::text_right(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + cols.dur_r - 34.0, cy - 8.0),
                vec2(34.0, 18.0),
            ),
            &format_time(self.tracks[index].duration),
            11.4,
            p.text_dim,
        );

        // 喜欢
        let is_fav = self.is_favorite(index);
        let heart = Rect::from_center_size(pos2(rect.left() + cols.heart_x, cy), Vec2::splat(24.0));
        let heart_response = ui
            .interact(heart, ui.scope_id().with(("fav", index)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if is_fav { "取消喜欢" } else { "喜欢" });
        if is_fav || hovered {
            if heart_response.hovered() {
                ui.painter()
                    .rect_filled(heart, theme::RADIUS_SM, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(heart.center(), Vec2::splat(15.0)),
                if is_fav {
                    Icon::HeartFilled
                } else {
                    Icon::Heart
                },
                if is_fav { accent } else { p.text_dim },
            );
        }
        if heart_response.clicked() {
            self.toggle_favorite(index);
        }

        // ---------------- 右键菜单
        let playlists: Vec<(usize, String, usize)> = self
            .store
            .playlists
            .iter()
            .enumerate()
            .map(|(i, list)| (i, list.name.clone(), list.tracks.len()))
            .collect();
        let mut add_to: Option<usize> = None;
        let mut flip_like = false;
        let mut play_next_here = false;
        let mut open_match_picker = false;
        let mut clear_lyrics_here = false;
        let mut remove_here = false;
        let mut new_playlist = false;
        let mut edit_meta_here = false;
        let mut view_artist = false;
        let mut view_album = false;
        let in_playlist = matches!(self.collection, Collection::Playlist(_));
        response.context_menu(|ui| {
            ui.set_min_width(190.0);
            if ui.button("播放").clicked() {
                self.play_index_with(index, true);
                ui.close();
            }
            if ui.button("下一首播放").clicked() {
                play_next_here = true;
                ui.close();
            }
            if ui
                .button(if is_fav {
                    "取消喜欢"
                } else {
                    "加入我的喜欢"
                })
                .clicked()
            {
                flip_like = true;
                ui.close();
            }
            if ui.button("查看歌手").clicked() {
                view_artist = true;
                ui.close();
            }
            if ui.button("查看专辑").clicked() {
                view_album = true;
                ui.close();
            }
            if ui.button("编辑歌曲信息…").clicked() {
                edit_meta_here = true;
                ui.close();
            }
            ui.separator();

            // 「加入歌单」：悬停展开子面板，歌单多时内部可滚动
            ui.menu_button("加入歌单", |ui| {
                ui.set_min_width(170.0);
                if ui.button("＋ 新建歌单并加入").clicked() {
                    new_playlist = true;
                    ui.close();
                }
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("context_playlists")
                    .max_height(260.0)
                    .show(ui, |ui| {
                        if playlists.is_empty() {
                            ui.label(theme::rich("还没有歌单", 10.5, p.text_dim));
                        }
                        for (playlist, name, count) in &playlists {
                            let label = format!("{name}   ({count})");
                            if ui.button(label).clicked() {
                                add_to = Some(*playlist);
                                ui.close();
                            }
                        }
                    });
            });

            if ui.button("在线匹配…").clicked() {
                open_match_picker = true;
                ui.close();
            }
            if ui.button("清除此歌歌词").clicked() {
                clear_lyrics_here = true;
                ui.close();
            }
            ui.separator();
            if in_playlist {
                if ui.button("从此歌单移除").clicked() {
                    remove_here = true;
                    ui.close();
                }
            } else if !self.select_mode && ui.button("从曲库移除").clicked() {
                remove_here = true;
                ui.close();
            }
            if self.select_mode {
                let count = self.selection.len().max(1);
                if ui.button(format!("删除选中的 {count} 首")).clicked() {
                    remove_here = true;
                    ui.close();
                }
            }
        });

        if let Some(detail) = open_detail {
            self.queue_detail(detail.kind, &detail.name);
            return;
        }
        if view_artist {
            let name = self.track_artist(index);
            self.queue_detail(DetailKind::Artist, &name);
            return;
        }
        if view_album {
            let name = self.tracks[index].album.clone();
            self.queue_detail(DetailKind::Album, &name);
            return;
        }
        if edit_meta_here {
            self.open_meta_edit(index);
            return;
        }

        // ---------------- 点击语义：封面按钮单击播放/暂停，其余区域双击才播放
        if thumb_response.clicked() {
            if self.select_mode {
                self.toggle_selection(index);
            } else if is_current {
                self.toggle_play();
            } else {
                self.play_index_with(index, true);
            }
        } else if slot_response.clicked() {
            if self.select_mode || ui.input(|i| i.modifiers.ctrl || i.modifiers.shift) {
                self.toggle_selection(index);
            } else {
                self.selection.clear();
                self.selected = Some(index);
            }
        } else if !thumb_hovered && response.double_clicked() {
            if self.select_mode {
                self.toggle_selection(index);
            } else {
                self.play_index_with(index, true);
            }
        } else if !thumb_hovered && response.clicked() {
            if self.select_mode || ui.input(|i| i.modifiers.ctrl) {
                self.toggle_selection(index);
            } else {
                self.selection.clear();
                self.selected = Some(index);
            }
        }
        if flip_like {
            self.toggle_favorite(index);
        }
        if play_next_here {
            self.play_next(index);
        }
        if let Some(playlist) = add_to {
            self.add_to_playlist(index, playlist);
        }
        if new_playlist {
            self.create_playlist_from_track(index);
        }
        if open_match_picker {
            self.open_match_picker(index);
        }
        if clear_lyrics_here {
            self.clear_track_lyrics(index);
        }
        if remove_here {
            let indices: Vec<usize> = if self.select_mode && !self.selection.is_empty() {
                self.selection.iter().copied().collect()
            } else {
                vec![index]
            };
            self.request_delete(indices);
        }
    }

    /// 曲目菜单项（纯绘制）：右键菜单与「更多」浮层共用，返回用户选中的动作。
    /// 只读 self，不执行任何动作，动作由 `apply_track_menu_action` 统一执行。
    pub(super) fn track_menu_items(
        &self,
        ui: &mut egui::Ui,
        index: usize,
        p: Palette,
    ) -> Option<TrackMenuAction> {
        let playlists: Vec<(usize, String, usize)> = self
            .store
            .playlists
            .iter()
            .enumerate()
            .map(|(i, list)| (i, list.name.clone(), list.tracks.len()))
            .collect();
        let is_fav = self.is_favorite(index);
        let in_playlist = matches!(self.collection, Collection::Playlist(_));
        let select_mode = self.select_mode;
        let mut action: Option<TrackMenuAction> = None;
        ui.set_min_width(190.0);
        if ui.button("播放").clicked() {
            action = Some(TrackMenuAction::Play);
            ui.close();
        }
        if ui.button("下一首播放").clicked() {
            action = Some(TrackMenuAction::PlayNext);
            ui.close();
        }
        if ui
            .button(if is_fav {
                "取消喜欢"
            } else {
                "加入我的喜欢"
            })
            .clicked()
        {
            action = Some(TrackMenuAction::ToggleFav);
            ui.close();
        }
        if ui.button("查看歌手").clicked() {
            action = Some(TrackMenuAction::ViewArtist);
            ui.close();
        }
        if ui.button("查看专辑").clicked() {
            action = Some(TrackMenuAction::ViewAlbum);
            ui.close();
        }
        if ui.button("编辑歌曲信息…").clicked() {
            action = Some(TrackMenuAction::EditMeta);
            ui.close();
        }
        ui.separator();
        ui.menu_button("加入歌单", |ui| {
            ui.set_min_width(170.0);
            if ui.button("＋ 新建歌单并加入").clicked() {
                action = Some(TrackMenuAction::NewPlaylist);
                ui.close();
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt("context_playlists")
                .max_height(260.0)
                .show(ui, |ui| {
                    if playlists.is_empty() {
                        ui.label(theme::rich("还没有歌单", 10.5, p.text_dim));
                    }
                    for (playlist, name, count) in &playlists {
                        let label = format!("{name}   ({count})");
                        if ui.button(label).clicked() {
                            action = Some(TrackMenuAction::AddTo(*playlist));
                            ui.close();
                        }
                    }
                });
        });
        if ui.button("在线匹配…").clicked() {
            action = Some(TrackMenuAction::Match);
            ui.close();
        }
        if ui.button("清除此歌歌词").clicked() {
            action = Some(TrackMenuAction::ClearLyrics);
            ui.close();
        }
        ui.separator();
        if in_playlist {
            if ui.button("从此歌单移除").clicked() {
                action = Some(TrackMenuAction::Remove);
                ui.close();
            }
        } else if !select_mode && ui.button("从曲库移除").clicked() {
            action = Some(TrackMenuAction::Remove);
            ui.close();
        }
        if select_mode {
            let count = self.selection.len().max(1);
            if ui.button(format!("删除选中的 {count} 首")).clicked() {
                action = Some(TrackMenuAction::Remove);
                ui.close();
            }
        }
        action
    }

    /// 执行曲目菜单动作（列表行 / 首页 / 搜索页共用）。
    pub(super) fn apply_track_menu_action(&mut self, index: usize, action: TrackMenuAction) {
        match action {
            TrackMenuAction::Play => self.play_index_with(index, true),
            TrackMenuAction::PlayNext => self.play_next(index),
            TrackMenuAction::ToggleFav => self.toggle_favorite(index),
            TrackMenuAction::ViewArtist => {
                let name = self.track_artist(index);
                self.queue_detail(DetailKind::Artist, &name);
            }
            TrackMenuAction::ViewAlbum => {
                let name = self.tracks[index].album.clone();
                self.queue_detail(DetailKind::Album, &name);
            }
            TrackMenuAction::EditMeta => self.open_meta_edit(index),
            TrackMenuAction::AddTo(playlist) => self.add_to_playlist(index, playlist),
            TrackMenuAction::NewPlaylist => self.create_playlist_from_track(index),
            TrackMenuAction::Match => self.open_match_picker(index),
            TrackMenuAction::ClearLyrics => self.clear_track_lyrics(index),
            TrackMenuAction::Remove => {
                let indices: Vec<usize> = if self.select_mode && !self.selection.is_empty() {
                    self.selection.iter().copied().collect()
                } else {
                    vec![index]
                };
                self.request_delete(indices);
            }
        }
    }

    /// 右键菜单包装：在 `response` 上弹出，选中动作后执行。
    pub(super) fn show_track_context_menu(
        &mut self,
        response: egui::Response,
        index: usize,
        p: Palette,
    ) {
        let action = {
            let mut picked = None;
            response.context_menu(|ui| {
                if let Some(action) = self.track_menu_items(ui, index, p) {
                    picked = Some(action);
                    ui.close();
                }
            });
            picked
        };
        if let Some(action) = action {
            self.apply_track_menu_action(index, action);
        }
    }

    fn toggle_selection(&mut self, index: usize) {
        if !self.select_mode {
            self.select_mode = true;
        }
        if !self.selection.remove(&index) {
            self.selection.insert(index);
        }
    }

    /// 右键「新建歌单并加入」：建完立即加入
    fn create_playlist_from_track(&mut self, index: usize) {
        let index_of_list = self.store.create_playlist("新建歌单");
        self.store.save();
        self.add_to_playlist(index, index_of_list);
    }

    /// 批量「加入歌单」浮层
    pub(super) fn draw_batch_playlist_picker(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let accent = self.accent();
        let playlists: Vec<(usize, String, usize)> = self
            .store
            .playlists
            .iter()
            .enumerate()
            .map(|(index, list)| (index, list.name.clone(), list.tracks.len()))
            .collect();
        let selected: Vec<usize> = self.selection.iter().copied().collect();
        let mut chosen: Option<usize> = None;
        let mut create = false;
        let mut close = false;

        egui::Area::new(Id::unique("batch_playlist_picker"))
            .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -30.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.content)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.hairline))
                    .inner_margin(egui::Margin::same(18))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 12],
                        blur: 30,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 150 } else { 60 }),
                    })
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            ui.label(theme::bold_text(
                                format!("加入歌单（{} 首）", selected.len()),
                                14.0,
                                p.text,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let hit = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                                icons::paint(
                                    ui.painter(),
                                    Rect::from_center_size(hit.0.center(), Vec2::splat(13.0)),
                                    Icon::Close,
                                    p.text_muted,
                                );
                                if hit.1.clicked() {
                                    close = true;
                                }
                            });
                        });
                        ui.add_space(10.0);
                        if widgets::button(
                            ui,
                            "＋ 新建歌单并加入",
                            widgets::ButtonKind::Secondary,
                            p,
                            accent,
                        ) {
                            create = true;
                        }
                        ui.add_space(6.0);
                        egui::ScrollArea::vertical()
                            .id_salt("batch_playlists")
                            .max_height(300.0)
                            .show(ui, |ui| {
                                if playlists.is_empty() {
                                    ui.label(theme::rich("还没有歌单", 11.0, p.text_dim));
                                }
                                for (index, name, count) in &playlists {
                                    let hit = ui.add_sized(
                                        vec2(ui.available_width(), 32.0),
                                        egui::Button::new(theme::rich(
                                            format!("{name}    ({count})"),
                                            12.0,
                                            p.text,
                                        ))
                                        .fill(p.card)
                                        .corner_radius(theme::RADIUS_SM),
                                    );
                                    if hit.clicked() {
                                        chosen = Some(*index);
                                    }
                                }
                            });
                    });
            });

        if close {
            self.batch_playlist_picker = false;
        }
        if create {
            let index = self.store.create_playlist("新建歌单");
            self.store.save();
            chosen = Some(index);
        }
        if let Some(list) = chosen {
            let mut added = 0;
            let mut new_paths = Vec::new();
            for index in &selected {
                let Some(path) = self
                    .tracks
                    .get(*index)
                    .map(|track| track.path.to_string_lossy().into_owned())
                else {
                    continue;
                };
                if let Some(playlist) = self.store.playlists.get(list)
                    && !playlist.tracks.iter().any(|entry| entry == &path)
                    && !new_paths.iter().any(|entry| entry == &path)
                {
                    new_paths.push(path);
                }
            }
            // 新加入的曲目置顶，保持选中顺序：最后加的在最顶。
            if let Some(playlist) = self.store.playlists.get_mut(list) {
                for path in new_paths {
                    playlist.tracks.insert(0, path);
                    added += 1;
                }
            }
            self.store.save();
            let name = self
                .store
                .playlists
                .get(list)
                .map(|list| list.name.clone())
                .unwrap_or_default();
            self.batch_playlist_picker = false;
            self.select_mode = false;
            self.selection.clear();
            self.notify(format!("已把 {added} 首加入「{name}」"));
        }
    }

    fn draw_album_grid(&mut self, ui: &mut egui::Ui, width: f32) {
        let gap = 18.0;
        let cols = (((width + gap) / 176.0).floor() as usize).clamp(2, 7);
        let card_w = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
        let card_h = card_w + 48.0;
        let total_cards = self.grid.len();
        let mode = crate::paging::ListMode::parse(&self.config.list_mode);

        if mode == crate::paging::ListMode::Paged {
            // 网格分页以「卡片」为单位，页大小按可用高度自适应后向下对齐到整行。
            let raw = crate::paging::page_size_for_height(
                ui.available_height(),
                card_h + gap,
                self.config.page_size,
            );
            let per_page = raw.max(cols) / cols * cols;
            let view = crate::paging::page_view(total_cards, per_page, self.page_index);
            self.page_index = view.page;
            let rows_per_page = per_page / cols;
            let first_row = view.page * rows_per_page;
            let page_rows = (view.end - view.start).div_ceil(cols);
            ui.spacing_mut().item_spacing.y = 0.0;
            for local_row in 0..page_rows {
                let (row_rect, _) =
                    ui.allocate_exact_size(vec2(width, card_h + gap), Sense::hover());
                for col in 0..cols {
                    let slot = (first_row + local_row) * cols + col;
                    if slot >= view.end {
                        break;
                    }
                    let rect = Rect::from_min_size(
                        pos2(
                            row_rect.left() + col as f32 * (card_w + gap),
                            row_rect.top(),
                        ),
                        vec2(card_w, card_h),
                    );
                    self.draw_album_card(ui, rect, slot, card_w);
                }
            }
            ui.add_space(8.0);
            self.draw_pagination_bar(ui, width, view);
        } else {
            let total_rows = total_cards.div_ceil(cols);
            egui::ScrollArea::vertical()
                .id_salt("album_grid")
                .auto_shrink([false, false])
                .show_rows(ui, card_h + gap, total_rows, |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in range {
                        let (row_rect, _) =
                            ui.allocate_exact_size(vec2(width, card_h + gap), Sense::hover());
                        for col in 0..cols {
                            let slot = row * cols + col;
                            if slot >= self.grid.len() {
                                break;
                            }
                            let rect = Rect::from_min_size(
                                pos2(
                                    row_rect.left() + col as f32 * (card_w + gap),
                                    row_rect.top(),
                                ),
                                vec2(card_w, card_h),
                            );
                            self.draw_album_card(ui, rect, slot, card_w);
                        }
                    }
                });
        }
    }

    fn draw_album_card(&mut self, ui: &mut egui::Ui, rect: Rect, slot: usize, card_w: f32) {
        let p = self.p();
        let accent = self.accent();
        let group = self.grid[slot].clone();
        let cover_rect = Rect::from_min_size(rect.min, Vec2::splat(card_w));
        let response = ui
            .interact(
                cover_rect,
                ui.scope_id().with(("album", slot)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);

        let hover_t = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("album_hover", slot)),
            response.hovered(),
            0.12,
        );
        if hover_t > 0.01 {
            theme::soft_shadow(
                ui.painter(),
                cover_rect,
                (1.0 + 9.0 * hover_t) as u8,
                10.0,
                theme::with_alpha(p.shadow, (40.0 * hover_t) as u8),
            );
        }
        self.draw_cover(ui, cover_rect, group.cover, 10);
        let album_playing = group.tracks.iter().any(|&i| self.is_current_in_scope(i));
        if hover_t > 0.01 {
            ui.painter().rect_filled(
                cover_rect,
                10.0,
                theme::with_alpha(p.bg, (110.0 * hover_t) as u8),
            );
            let radius = 16.0 + 6.0 * hover_t;
            ui.painter().circle_filled(
                cover_rect.center(),
                radius,
                theme::with_alpha(accent, (230.0 * hover_t) as u8),
            );
            icons::paint(
                ui.painter(),
                Rect::from_center_size(cover_rect.center(), Vec2::splat(18.0)),
                if album_playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                theme::with_alpha(Color32::WHITE, (255.0 * hover_t) as u8),
            );
        }

        let album_title_rect = Rect::from_min_size(
            pos2(rect.left(), rect.top() + card_w + 10.0),
            vec2(card_w, 18.0),
        );
        let album_link = ui
            .interact(
                album_title_rect,
                ui.scope_id().with(("album_grid_title", slot)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("查看专辑");
        theme::text_in(
            ui.painter(),
            ui,
            album_title_rect,
            &group.album,
            12.6,
            if album_playing || album_link.hovered() {
                accent
            } else {
                p.text
            },
        );
        let artist_text = if group.artist.is_empty() {
            "未知艺术家".to_string()
        } else {
            format!("{} · {} 首", group.artist, group.tracks.len())
        };
        let artist_line_rect = Rect::from_min_size(
            pos2(rect.left(), rect.top() + card_w + 30.0),
            vec2(card_w, 16.0),
        );
        let artist_link = ui
            .interact(
                artist_line_rect,
                ui.scope_id().with(("album_grid_artist", slot)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("查看歌手");
        theme::text_in(
            ui.painter(),
            ui,
            artist_line_rect,
            &artist_text,
            11.0,
            if artist_link.hovered() {
                p.text
            } else {
                p.text_dim
            },
        );
        if album_link.clicked() {
            self.queue_detail(DetailKind::Album, &group.album);
            return;
        }
        if artist_link.clicked() {
            self.queue_detail(DetailKind::Artist, &group.artist);
            return;
        }

        if response.clicked() {
            // 网格视图整块就是专辑图：单击播放按钮即播放 / 暂停
            if let Some(&first) = group.tracks.first() {
                if album_playing {
                    self.toggle_play();
                } else {
                    self.play_index_with(first, true);
                }
            }
        }
    }
    /// 曲目信息编辑对话框（标题 / 歌手 / 专辑）：写入应用内 meta.toml 覆盖。
    pub(super) fn draw_meta_edit(&mut self, ctx: &egui::Context) {
        let Some(mut edit) = self.edit_meta.take() else {
            return;
        };
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let width = 420.0_f32.min(screen.width() - 40.0);
        let mut save = false;
        let mut cancel = false;
        let anim = ctx.animate_bool_with_time(Id::unique("meta_edit_anim"), true, 0.16);
        let area = egui::Area::new(Id::unique("meta_edit_dialog"))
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
                        ui.label(theme::heading("编辑歌曲信息", 16.0, p.text));
                        ui.add_space(2.0);
                        ui.label(theme::rich(
                            "修改只写入应用内 meta.toml 覆盖显示，不改动音频文件本身",
                            10.6,
                            p.text_dim,
                        ));
                        ui.add_space(12.0);
                        for (label, value) in [
                            ("标题", &mut edit.title),
                            ("歌手", &mut edit.artist),
                            ("专辑", &mut edit.album),
                        ] {
                            ui.horizontal(|ui| {
                                theme::text_in(
                                    ui.painter(),
                                    ui,
                                    Rect::from_min_size(ui.cursor().min, vec2(46.0, 26.0)),
                                    label,
                                    11.4,
                                    p.text_muted,
                                );
                                ui.add_space(46.0);
                                ui.add(
                                    egui::TextEdit::singleline(value)
                                        .hint_text("留空表示不修改")
                                        .desired_width(ui.available_width().max(60.0))
                                        .text_color(p.text)
                                        .background_color(p.card_hover),
                                );
                            });
                            ui.add_space(6.0);
                        }
                        ui.add_space(4.0);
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
        let _ = area;
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            save = true;
        }
        if save {
            self.edit_meta = Some(edit);
            self.save_meta_edit();
        } else if !cancel {
            self.edit_meta = Some(edit);
        }
    }
}
