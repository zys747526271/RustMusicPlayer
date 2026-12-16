//! 在线匹配独立窗口。
//!
//! 右键歌词区 / 曲目后弹出：顶部可切换「曲目信息 / 歌词」标签与曲目信息源，
//! 左侧是候选列表，右侧预览封面、标题 / 歌手 / 专辑与歌词正文，
//! 用户选中某条后点「应用所选」才写入，不会自动改动曲库。

use super::*;

impl MusicApp {
    /// 绘制在线匹配窗口（在浮层统一绘制阶段调用）。
    pub(super) fn draw_match_picker(&mut self, ctx: &egui::Context) {
        let Some(picker) = self.match_picker.as_ref() else {
            return;
        };
        if !picker.open {
            self.match_picker = None;
            return;
        }
        let p = self.p();
        let accent = self.accent();
        let index = picker.index;
        let tab = picker.tab;
        let source_idx = picker.source;
        // 当前源是否仍在搜索（缓存未命中时显示搜索中）
        let loading = picker.pending.contains(&(tab, source_idx));
        let status = picker.status.clone();
        let selected = picker.selected;
        let anim = theme::ease_in_out(picker.anim.clamp(0.0, 1.0));
        let count = picker.items.len();
        let title = self.track_title(index);
        let artist = self.track_artist(index);

        let screen = ctx.viewport_rect();
        // 候选列表 + 预览两栏刚好铺满，右侧不再留大片空白。
        let width = 580.0_f32.min(screen.width() - 48.0).max(460.0);
        let height = 500.0_f32.min(screen.height() - 120.0).max(360.0);
        let mut apply = false;
        let mut close = false;
        let mut switch_tab: Option<u8> = None;
        let mut switch_source: Option<usize> = None;
        let mut select: Option<usize> = None;
        let mut retry = false;
        let mut mark_pure = false;
        let mut forget = false;

        // 初次打开居中；egui 记住拖动后的位置（标题栏整行可拖动）。
        let initial = screen.center() - vec2(width / 2.0, height / 2.0);
        let area = egui::Area::new(Id::unique("match_picker"))
            .order(egui::Order::Foreground)
            .default_pos(initial + vec2(0.0, (1.0 - anim) * 12.0))
            .show(ctx, |ui| {
                ui.set_opacity(anim);
                ui.set_width(width);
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
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        ui.set_width(width - 36.0);
                        // ---------------- 标题行
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(theme::heading("在线匹配", 18.0, p.text));
                                ui.label(theme::rich(
                                    format!("{title} · {artist}"),
                                    11.0,
                                    p.text_dim,
                                ));
                            });
                            ui.add_space(ui.available_width().max(0.0) - 28.0);
                            let close_rect = Rect::from_center_size(
                                ui.cursor().min + vec2(14.0, 14.0),
                                Vec2::splat(28.0),
                            );
                            let response = ui
                                .interact(close_rect, Id::unique("match_close"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("关闭");
                            if response.hovered() {
                                ui.painter().rect_filled(
                                    close_rect,
                                    theme::RADIUS_SM,
                                    p.hover_wash(),
                                );
                            }
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(close_rect.center(), Vec2::splat(14.0)),
                                Icon::Close,
                                if response.hovered() {
                                    p.text
                                } else {
                                    p.text_muted
                                },
                            );
                            if response.clicked() {
                                close = true;
                            }
                        });
                        ui.add_space(10.0);

                        // ---------------- 标签 / 源切换
                        ui.horizontal(|ui| {
                            for (id, label) in [(0u8, "曲目信息 / 封面"), (1u8, "歌词")] {
                                let active = tab == id;
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(128.0, 30.0), Sense::click());
                                let bg = if active {
                                    theme::with_opacity(accent, 0.16)
                                } else if response.hovered() {
                                    p.card_hover
                                } else {
                                    p.card
                                };
                                ui.painter().rect_filled(rect, theme::RADIUS_SM, bg);
                                theme::text_center(
                                    ui.painter(),
                                    ui,
                                    rect,
                                    label,
                                    11.5,
                                    if active { accent } else { p.text_muted },
                                );
                                if response.clicked() && !active {
                                    switch_tab = Some(id);
                                }
                            }
                        });
                        ui.add_space(5.0);
                        // 源切换：曲目信息 / 歌词各自一组源，两个标签都能换源。
                        ui.horizontal(|ui| {
                            ui.label(theme::rich("来源", 10.0, p.text_dim));
                            ui.add_space(4.0);
                            for (i, source) in online::Source::for_tab(tab).iter().enumerate() {
                                let rect =
                                    ui.allocate_exact_size(vec2(76.0, 26.0), Sense::click()).0;
                                let response = ui.interact(
                                    rect,
                                    Id::unique(("match_source", i)),
                                    Sense::click(),
                                );
                                let bg = if i == source_idx {
                                    theme::with_opacity(accent, 0.16)
                                } else if response.hovered() {
                                    p.card_hover
                                } else {
                                    p.card
                                };
                                ui.painter().rect_filled(rect, theme::RADIUS_SM, bg);
                                theme::text_center(
                                    ui.painter(),
                                    ui,
                                    rect,
                                    source.label(),
                                    10.5,
                                    if i == source_idx {
                                        accent
                                    } else {
                                        p.text_muted
                                    },
                                );
                                // 首次开窗不自动搜索：点击任意源（含默认源）才按需拉取。
                                if response.clicked() {
                                    switch_source = Some(i);
                                }
                            }
                        });
                        ui.add_space(8.0);
                        ui.label(theme::rich(&status, 10.8, p.text_dim));
                        ui.add_space(6.0);

                        // ---------------- 候选列表 + 预览
                        let list_w = 270.0_f32.min(width * 0.42);
                        let preview_w = width - 36.0 - list_w - 14.0;
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(list_w, height - 240.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(list_w);
                                    egui::ScrollArea::vertical()
                                        .id_salt("match_items")
                                        .max_height(height - 240.0)
                                        .show(ui, |ui| {
                                            if count == 0 && !loading {
                                                ui.label(theme::rich(
                                                    "没有匹配结果",
                                                    11.5,
                                                    p.text_dim,
                                                ));
                                            }
                                            for i in 0..count {
                                                let item =
                                                    &self.match_picker.as_ref().unwrap().items[i];
                                                let rect = ui
                                                    .allocate_exact_size(
                                                        vec2(list_w - 6.0, 58.0),
                                                        Sense::click(),
                                                    )
                                                    .0;
                                                let response = ui.interact(
                                                    rect,
                                                    Id::unique(("match_item", i)),
                                                    Sense::click(),
                                                );
                                                let is_sel = i == selected;
                                                let bg = if is_sel {
                                                    theme::with_opacity(accent, 0.14)
                                                } else if response.hovered() {
                                                    p.card_hover
                                                } else {
                                                    Color32::TRANSPARENT
                                                };
                                                ui.painter().rect_filled(
                                                    rect,
                                                    theme::RADIUS_SM,
                                                    bg,
                                                );
                                                if is_sel {
                                                    ui.painter().rect_stroke(
                                                        rect,
                                                        theme::RADIUS_SM,
                                                        egui::Stroke::new(1.5, accent),
                                                        egui::StrokeKind::Inside,
                                                    );
                                                }
                                                let text_x = rect.left() + 8.0;
                                                theme::text_in_bold(
                                                    ui.painter(),
                                                    ui,
                                                    Rect::from_min_size(
                                                        pos2(text_x, rect.top() + 4.0),
                                                        vec2(rect.width() - 16.0, 20.0),
                                                    ),
                                                    &item.title,
                                                    12.0,
                                                    if is_sel { accent } else { p.text },
                                                );
                                                let subtitle = item.subtitle();
                                                theme::text_in(
                                                    ui.painter(),
                                                    ui,
                                                    Rect::from_min_size(
                                                        pos2(text_x, rect.top() + 25.0),
                                                        vec2(rect.width() - 16.0, 16.0),
                                                    ),
                                                    &subtitle,
                                                    10.2,
                                                    p.text_muted,
                                                );
                                                if response.clicked() {
                                                    select = Some(i);
                                                }
                                            }
                                        });
                                },
                            );

                            ui.add_space(14.0);

                            ui.allocate_ui_with_layout(
                                vec2(preview_w, height - 240.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(preview_w);
                                    let item = self
                                        .match_picker
                                        .as_ref()
                                        .and_then(|picker| picker.items.get(picker.selected))
                                        .cloned();
                                    if let Some(item) = item {
                                        let mut info_x = 0.0_f32;
                                        if tab == 0 {
                                            let side = 116.0_f32.min(preview_w * 0.4);
                                            let cover_rect = Rect::from_min_size(
                                                ui.cursor().min,
                                                Vec2::splat(side),
                                            );
                                            let texture = item.cover.as_ref().and_then(|bytes| {
                                                // 缓存 key 必须随封面内容变化：旧版只用来源 + 选中序号，
                                                // 换歌或换源后相同序号会命中上一首的纹理，显示错误封面。
                                                // 用封面 URL 的哈希 + 来源，保证同一张图可复用、不同图不串。
                                                use std::hash::{Hash, Hasher};
                                                let mut hasher =
                                                    std::collections::hash_map::DefaultHasher::new(
                                                    );
                                                item.cover_url.hash(&mut hasher);
                                                let fake_path = PathBuf::from(format!(
                                                    "match://{}/{:x}",
                                                    item.source.label(),
                                                    hasher.finish()
                                                ));
                                                self.covers.get_or_load(
                                                    ui.ctx(),
                                                    &fake_path,
                                                    Some(bytes),
                                                )
                                            });
                                            if let Some(texture) = texture {
                                                egui::Image::new(&texture)
                                                    .corner_radius(theme::RADIUS_SM)
                                                    .paint_at(ui, cover_rect);
                                            } else {
                                                ui.painter().rect_filled(
                                                    cover_rect,
                                                    theme::RADIUS_SM,
                                                    p.card_hover,
                                                );
                                                let hint = if item.cover_url.is_empty() {
                                                    "无封面"
                                                } else {
                                                    "封面加载中…"
                                                };
                                                theme::text_center(
                                                    ui.painter(),
                                                    ui,
                                                    cover_rect,
                                                    hint,
                                                    10.5,
                                                    p.text_dim,
                                                );
                                            }
                                            ui.allocate_rect(cover_rect, Sense::hover());
                                            info_x = side + 12.0;
                                        }
                                        let info_top = ui.min_rect().top();
                                        let info_left = ui.min_rect().left() + info_x;
                                        let info_w = preview_w - info_x;
                                        theme::text_in_bold(
                                            ui.painter(),
                                            ui,
                                            Rect::from_min_size(
                                                pos2(info_left, info_top),
                                                vec2(info_w, 22.0),
                                            ),
                                            &item.title,
                                            14.0,
                                            p.text,
                                        );
                                        let mut info_rows = vec![
                                            format!("歌手：{}", item.artist),
                                            format!("专辑：{}", item.album),
                                            format!("来源：{}", item.source.label()),
                                        ];
                                        if tab == 1 {
                                            info_rows.push(format!(
                                                "歌词类型：{}",
                                                item.lyric_kind_label()
                                            ));
                                        }
                                        for (row, label) in info_rows.iter().enumerate() {
                                            theme::text_in(
                                                ui.painter(),
                                                ui,
                                                Rect::from_min_size(
                                                    pos2(
                                                        info_left,
                                                        info_top + 24.0 + row as f32 * 20.0,
                                                    ),
                                                    vec2(info_w, 18.0),
                                                ),
                                                label,
                                                11.0,
                                                p.text_muted,
                                            );
                                        }

                                        if tab == 1 && !item.text.is_empty() {
                                            ui.add_space(92.0);
                                            // 预览里不显示逐字时间戳标签；应用后仍使用原文解析 KTV。
                                            let plain =
                                                crate::lyrics::strip_inline_tags(&item.text);
                                            let preview: String = plain
                                                .lines()
                                                .take(14)
                                                .collect::<Vec<_>>()
                                                .join("\n");
                                            egui::ScrollArea::vertical()
                                                .id_salt("match_lyric_preview")
                                                .max_height((height - 340.0).max(80.0))
                                                .show(ui, |ui| {
                                                    ui.label(theme::rich(&preview, 11.0, p.text));
                                                });
                                        }
                                    } else {
                                        ui.label(theme::rich(
                                            if loading {
                                                "搜索中…"
                                            } else {
                                                "选择一条匹配结果预览"
                                            },
                                            11.5,
                                            p.text_dim,
                                        ));
                                    }
                                },
                            );
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("重试当前源").clicked() {
                                retry = true;
                            }
                            if ui.button("纯音乐").clicked() {
                                mark_pure = true;
                            }
                            if ui.button("清除记忆").clicked() {
                                forget = true;
                            }
                            ui.add_space(ui.available_width().max(0.0) - 168.0);
                            if ui.button("取消").clicked() {
                                close = true;
                            }
                            let apply_button =
                                egui::Button::new(theme::rich("应用所选", 12.0, Color32::WHITE))
                                    .fill(accent)
                                    .corner_radius(theme::RADIUS_SM);
                            if ui.add(apply_button).clicked() {
                                apply = true;
                            }
                        });
                    });
            });
        if let Some(picker) = self.match_picker.as_mut() {
            picker.rect = Some(area.response.rect);
        }

        if close {
            if let Some(picker) = self.match_picker.as_mut() {
                // 关闭即停止搜索：置取消标志，后台线程在下一个检查点退出。
                picker.cancel.store(true, Ordering::Relaxed);
            }
            self.match_picker = None;
            return;
        }
        if retry {
            self.retry_match_source();
        }
        if mark_pure {
            self.mark_match_pure_music();
        }
        if forget {
            self.forget_match_mapping();
        }
        if let Some(tab) = switch_tab {
            self.switch_match_tab(tab);
        }
        if let Some(source) = switch_source {
            let tab = self.match_picker.as_ref().map(|p| p.tab).unwrap_or(0);
            self.switch_match_view(tab, source);
        }
        if let Some(index) = select
            && let Some(picker) = self.match_picker.as_mut()
        {
            picker.selected = index;
        }
        if apply {
            self.apply_match_item();
        }
    }
}
