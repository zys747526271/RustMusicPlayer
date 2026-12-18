//! 播放队列浮层：从播放条 / 播放页的队列图标弹出的小面板。
//!
//! 设计要点（REQ-001 UI-032~UI-036）：
//! - 不是全屏页面，就是一个方便操作的小窗口，点外部或再点图标收起；
//! - 双击播放、右键移除、批量勾选、右上角清空；
//! - 随机模式下显示的就是真正的随机队列，顺序即实际播放顺序。

use super::*;

impl MusicApp {
    /// 当前显示用的队列（随机模式是随机队列，否则是当前列表）。
    fn queue_items(&self) -> Vec<usize> {
        self.playback_order()
            .into_iter()
            .filter(|index| !self.queue_removed.contains(index))
            .collect()
    }

    pub(super) fn draw_queue_popup(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let width = 392.0_f32.min(screen.width() - 40.0);
        let top_limit = screen.top() + TITLEBAR_H + 8.0;
        // 浮层底边：主界面停在播放条上方；播放页停在底部操作栏上方，
        // 这样队列不会盖住喜欢 / 音量 / 均衡器 / 队列这些按钮。
        let bottom_limit = if self.view == View::Playing {
            screen.bottom() - 22.0 - PAGE_CONTROLS_H + 2.0 - 12.0
        } else {
            (self.player_rect.top() - 10.0).max(top_limit + 160.0)
        };
        let height = 480.0_f32.min(bottom_limit - top_limit);
        let anim = ctx.animate_bool_with_time(Id::unique("queue_popup_anim"), true, 0.18);
        let slide = (1.0 - anim) * 14.0;
        let pos = if self.view == View::Playing {
            pos2(screen.right() - width - 26.0, bottom_limit - height + slide)
        } else {
            pos2(
                (self.player_rect.right() - width - 6.0).max(screen.left() + 12.0),
                bottom_limit - height + slide,
            )
        };

        // 标题栏按钮的即时动作
        let mut close = false;
        let mut clear = false;
        let mut toggle_select = false;
        let mut select_all = false;
        // 行内动作
        let mut play: Option<usize> = None;
        let mut remove: Option<usize> = None;
        let mut remove_selected = false;
        let mut toggle_row: Option<usize> = None;

        let items = self.queue_items();
        let current = self.current;
        let select_mode = self.queue_select;
        let selection: BTreeSet<usize> = self.queue_selection.clone();

        let popup = egui::Area::new(Id::unique("queue_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                ui.set_opacity(anim.clamp(0.0, 1.0));
                ui.set_width(width);
                egui::Frame::new()
                    .fill(p.content)
                    .corner_radius(theme::RADIUS_CARD)
                    .stroke(egui::Stroke::new(1.0, p.hairline))
                    .inner_margin(egui::Margin::same(0))
                    .shadow(egui::epaint::Shadow {
                        offset: [0, 10],
                        blur: 28,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 150 } else { 60 }),
                    })
                    .show(ui, |ui| {
                        ui.set_width(width);
                        // ---------------- 头部
                        let head = Rect::from_min_size(ui.max_rect().min, vec2(width, 56.0));
                        let _ = ui.allocate_exact_size(vec2(width, 56.0), Sense::hover());
                        theme::text_in_bold(
                            ui.painter(),
                            ui,
                            Rect::from_min_size(
                                pos2(head.left() + 18.0, head.top() + 12.0),
                                vec2(180.0, 22.0),
                            ),
                            "播放队列",
                            15.0,
                            p.text,
                        );
                        let mode_hint = match self.mode {
                            LoopMode::Shuffle => format!("随机 · {} 首", items.len()),
                            LoopMode::One => format!("单曲循环 · {} 首", items.len()),
                            LoopMode::Sequential => format!("顺序播放 · {} 首", items.len()),
                            LoopMode::List => format!("列表循环 · {} 首", items.len()),
                        };
                        theme::text_in(
                            ui.painter(),
                            ui,
                            Rect::from_min_size(
                                pos2(head.left() + 18.0, head.top() + 32.0),
                                vec2(200.0, 16.0),
                            ),
                            &mode_hint,
                            10.6,
                            p.text_dim,
                        );

                        let mut right = head.right() - 12.0;
                        for (icon, tooltip, kind) in [
                            (Icon::Close, "关闭", 0u8),
                            (Icon::Trash, "清空队列", 1),
                            (
                                if select_mode {
                                    Icon::CheckSquare
                                } else {
                                    Icon::More
                                },
                                "批量选择",
                                2,
                            ),
                        ] {
                            let hit = Rect::from_center_size(
                                pos2(right - 13.0, head.center().y),
                                Vec2::splat(28.0),
                            );
                            right = hit.left() - 2.0;
                            let response = ui
                                .interact(hit, Id::unique(("queue_head", kind)), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(tooltip);
                            if response.hovered() {
                                ui.painter()
                                    .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
                            }
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(hit.center(), Vec2::splat(16.0)),
                                icon,
                                if kind == 2 && select_mode {
                                    accent
                                } else if response.hovered() {
                                    p.text
                                } else {
                                    p.text_muted
                                },
                            );
                            if response.clicked() {
                                match kind {
                                    0 => close = true,
                                    1 => clear = true,
                                    _ => toggle_select = true,
                                }
                            }
                        }

                        // 分隔（极淡）
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                pos2(head.left() + 14.0, head.bottom() - 1.0),
                                vec2(width - 28.0, 1.0),
                            ),
                            0.5,
                            p.hairline,
                        );

                        // 批量条
                        if select_mode {
                            let bar = Rect::from_min_size(
                                pos2(head.left(), head.bottom()),
                                vec2(width, 34.0),
                            );
                            let _ = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
                            let label = format!("已选 {} 首", selection.len());
                            theme::text_in(
                                ui.painter(),
                                ui,
                                Rect::from_min_size(
                                    pos2(bar.left() + 18.0, bar.center().y - 9.0),
                                    vec2(140.0, 18.0),
                                ),
                                &label,
                                11.2,
                                accent,
                            );
                            let hit = Rect::from_min_size(
                                pos2(bar.right() - 108.0, bar.center().y - 12.0),
                                vec2(48.0, 24.0),
                            );
                            let all = ui
                                .interact(hit, Id::unique("queue_all"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if all.hovered() {
                                ui.painter()
                                    .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
                            }
                            theme::text_center(
                                ui.painter(),
                                ui,
                                hit,
                                "全选",
                                11.2,
                                if all.hovered() { p.text } else { p.text_muted },
                            );
                            if all.clicked() {
                                select_all = true;
                            }
                            let hit = Rect::from_min_size(
                                pos2(bar.right() - 56.0, bar.center().y - 12.0),
                                vec2(44.0, 24.0),
                            );
                            let del = ui
                                .interact(hit, Id::unique("queue_del_sel"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if del.hovered() {
                                ui.painter()
                                    .rect_filled(hit, theme::RADIUS_SM, p.hover_wash());
                            }
                            theme::text_center(
                                ui.painter(),
                                ui,
                                hit,
                                "移除",
                                11.2,
                                if del.hovered() { p.text } else { p.text_muted },
                            );
                            if del.clicked() {
                                remove_selected = true;
                            }
                        }

                        // ---------------- 列表
                        let list_top = if select_mode {
                            head.bottom() + 34.0
                        } else {
                            head.bottom()
                        };
                        let list_height = (pos.y + height - list_top - 10.0).max(80.0);
                        let list_rect = Rect::from_min_size(
                            pos2(head.left(), list_top),
                            vec2(width, list_height),
                        );
                        let _ = ui.scope_builder(
                            egui::UiBuilder::new()
                                .id_salt("scope_queue_list")
                                .max_rect(list_rect)
                                .layout(Layout::top_down(Align::Min)),
                            |ui| {
                                egui::ScrollArea::vertical()
                                    .id_salt("queue_list")
                                    .auto_shrink([false, false])
                                    .show_rows(ui, 46.0, items.len(), |ui, range| {
                                        ui.spacing_mut().item_spacing.y = 0.0;
                                        for row in range {
                                            let index = items[row];
                                            let (full, response) = ui.allocate_exact_size(
                                                vec2(width - 12.0, 46.0),
                                                Sense::click(),
                                            );
                                            let row_rect = Rect::from_min_size(
                                                pos2(full.left() + 6.0, full.top()),
                                                vec2(full.width() - 8.0, 44.0),
                                            );
                                            let is_current = current == Some(index);
                                            let checked = selection.contains(&index);
                                            if is_current {
                                                ui.painter().rect_filled(
                                                    row_rect,
                                                    theme::RADIUS_CTRL,
                                                    theme::with_opacity(accent, 0.12),
                                                );
                                            } else if ui.rect_contains_pointer(row_rect) {
                                                ui.painter().rect_filled(
                                                    row_rect,
                                                    theme::RADIUS_CTRL,
                                                    p.hover_wash(),
                                                );
                                            }

                                            let cy = row_rect.center().y;
                                            if select_mode {
                                                icons::paint(
                                                    ui.painter(),
                                                    Rect::from_center_size(
                                                        pos2(row_rect.left() + 16.0, cy),
                                                        Vec2::splat(16.0),
                                                    ),
                                                    if checked {
                                                        Icon::CheckSquare
                                                    } else {
                                                        Icon::Square
                                                    },
                                                    if checked { accent } else { p.text_dim },
                                                );
                                            } else if is_current {
                                                self.draw_equalizer(
                                                    ui,
                                                    pos2(row_rect.left() + 16.0, cy),
                                                    13.0,
                                                );
                                            } else {
                                                theme::text_center(
                                                    ui.painter(),
                                                    ui,
                                                    Rect::from_min_size(
                                                        pos2(row_rect.left() + 6.0, cy - 8.0),
                                                        vec2(20.0, 16.0),
                                                    ),
                                                    &(row + 1).to_string(),
                                                    10.2,
                                                    p.text_dim,
                                                );
                                            }

                                            let cover = Rect::from_center_size(
                                                pos2(row_rect.left() + 48.0, cy),
                                                Vec2::splat(32.0),
                                            );
                                            self.draw_cover(ui, cover, index, 6);

                                            let title = self.track_title(index);
                                            let artist = self.track_artist(index);
                                            let text_left = row_rect.left() + 70.0;
                                            let text_w = (row_rect.width() - 130.0).max(60.0);
                                            if is_current {
                                                theme::text_in_bold(
                                                    ui.painter(),
                                                    ui,
                                                    Rect::from_min_size(
                                                        pos2(text_left, cy - 17.0),
                                                        vec2(text_w, 17.0),
                                                    ),
                                                    &title,
                                                    12.2,
                                                    accent,
                                                );
                                            } else {
                                                theme::text_in(
                                                    ui.painter(),
                                                    ui,
                                                    Rect::from_min_size(
                                                        pos2(text_left, cy - 17.0),
                                                        vec2(text_w, 17.0),
                                                    ),
                                                    &title,
                                                    12.2,
                                                    p.text,
                                                );
                                            }
                                            theme::text_in(
                                                ui.painter(),
                                                ui,
                                                Rect::from_min_size(
                                                    pos2(text_left, cy + 1.0),
                                                    vec2(text_w, 15.0),
                                                ),
                                                &artist,
                                                10.4,
                                                p.text_muted,
                                            );
                                            theme::text_right(
                                                ui.painter(),
                                                ui,
                                                Rect::from_min_size(
                                                    pos2(row_rect.right() - 48.0, cy - 8.0),
                                                    vec2(42.0, 16.0),
                                                ),
                                                &format_time(self.tracks[index].duration),
                                                10.2,
                                                p.text_dim,
                                            );

                                            response
                                                .clone()
                                                .on_hover_cursor(CursorIcon::PointingHand);
                                            let menu_index = index;
                                            response.context_menu(|ui| {
                                                ui.set_min_width(150.0);
                                                if ui.button("播放").clicked() {
                                                    play = Some(menu_index);
                                                    ui.close();
                                                }
                                                if ui.button("从队列移除").clicked() {
                                                    remove = Some(menu_index);
                                                    ui.close();
                                                }
                                                if select_mode
                                                    && !selection.is_empty()
                                                    && ui
                                                        .button(format!(
                                                            "移除选中的 {} 首",
                                                            selection.len()
                                                        ))
                                                        .clicked()
                                                {
                                                    remove_selected = true;
                                                    ui.close();
                                                }
                                            });

                                            if response.double_clicked() {
                                                play = Some(index);
                                            } else if response.clicked() {
                                                if select_mode {
                                                    toggle_row = Some(index);
                                                } else {
                                                    self.selected = Some(index);
                                                }
                                            }
                                        }
                                    });
                            },
                        );
                    });
            });
        // 记下实际浮层区域，供下一帧判断「点外部关闭」
        self.queue_rect = Some(popup.response.rect);

        // ---------------- 动作执行
        if close {
            self.queue_open = false;
        }
        if toggle_select {
            self.queue_select = !self.queue_select;
            self.queue_selection.clear();
        }
        if select_all {
            if self.queue_selection.len() == items.len() {
                self.queue_selection.clear();
            } else {
                self.queue_selection = items.iter().copied().collect();
            }
        }
        if let Some(index) = toggle_row
            && !self.queue_selection.remove(&index)
        {
            self.queue_selection.insert(index);
        }
        if let Some(index) = play {
            // 队列里双击 / 右键播放：直接播放这一首，保持当前队列顺序不变
            self.play_index_in_queue(index);
            self.queue_select = false;
            self.queue_selection.clear();
        }
        if let Some(index) = remove {
            self.remove_from_queue(&[index]);
        }
        if remove_selected {
            let picked: Vec<usize> = self.queue_selection.iter().copied().collect();
            self.remove_from_queue(&picked);
            self.queue_selection.clear();
        }
        if clear {
            self.clear_queue();
        }
    }

    /// 从队列里移除：直接从唯一队列删除，并把游标对齐到当前曲目。
    fn remove_from_queue(&mut self, targets: &[usize]) {
        if targets.is_empty() {
            return;
        }
        let current = self.current;
        let removed_current = current.is_some_and(|index| targets.contains(&index));
        self.play_queue.retain(|index| !targets.contains(index));
        self.play_cursor = self
            .play_queue
            .iter()
            .position(|&index| Some(index) == current)
            .unwrap_or(0)
            .min(self.play_queue.len().saturating_sub(1));
        for index in targets {
            self.queue_removed.insert(*index);
        }
        // 移除正在播放的曲目：立即停音并清空当前曲目，不能让音频继续在后台播放。
        if removed_current {
            self.stop_playback();
            self.notify(format!(
                "已移除正在播放的歌曲，播放已停止（共移除 {} 首）",
                targets.len()
            ));
        } else {
            self.notify(format!("已从队列移除 {} 首", targets.len()));
        }
    }

    /// 清空队列：队列与当前曲目一起清空，并停止音频。
    fn clear_queue(&mut self) {
        self.stop_playback();
        self.play_queue.clear();
        self.play_cursor = 0;
        self.queue_scope = None;
        self.queue_source.clear();
        self.queue_removed = (0..self.tracks.len()).collect();
        self.queue_selection.clear();
        self.queue_select = false;
        self.notify("队列已清空，播放已停止");
    }
}
