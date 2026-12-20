//! 播放页 / 歌词设置窗口。
//!
//! 右键播放页 →「播放页/歌词设置」打开（设置页「歌词」卡片也可打开）。
//! 窗口顶部是五张可切换的子卡片：专辑封面设置 / 歌词样式设置 / 歌词效果设置 /
//! 叠层设置 / 视觉风格设置，对应 BetterLyrics 歌词窗口管理的分区规划。
//!
//! 当前阶段：配色（底色 / 扫色 / 预设）已落在「歌词样式」卡片并真实生效；
//! 其余四张卡片按 BetterLyrics 对应分区列出规划骨架，标注「待接入」，不放可交互的假开关。
//! 旧版的字号 / 加粗 / 虚化控件已撤除（配置字段保留兼容，绘制层继续读，避免破坏现有歌词显示）。

use super::*;

/// 五个子卡片短名（按钮上只显示名称，不带"设置"二字）。
/// 索引与 `MusicApp::lyric_settings_tab` 一一对应。
const TABS: [&str; 5] = ["专辑封面", "歌词样式", "歌词效果", "叠层", "视觉风格"];

impl MusicApp {
    /// 绘制播放页/歌词设置窗口（在浮层统一绘制阶段调用）。
    pub(super) fn draw_lyric_settings(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        // 加宽以容纳五张子卡片导航；窄屏向下收缩但不小于 340。
        let width = 560.0_f32.min(screen.width() - 48.0).max(340.0);
        let scroll_h = 360.0_f32.min(screen.height() - 180.0).max(200.0);

        // 自动配色用的极光主色种子（当前曲目封面主色）。
        self.ensure_bar_colors();
        let aurora_seed = self.theme_colors().map(|c| c.aurora[0]).unwrap_or(accent);
        let dark = self.dark();
        let resolve_sing = |s: &str| -> Color32 {
            if s.trim().eq_ignore_ascii_case("auto") {
                theme::auto_sing_color(aurora_seed, dark)
            } else {
                theme::parse_hex(s).unwrap_or_else(|| Color32::from_rgb(246, 44, 78))
            }
        };
        // 底色统一按主题投影到可读明度。
        let resolve_base = |s: &str| -> Color32 { theme::resolve_lyric_base(s, dark) };

        let mut close = false;
        let mut reset = false;
        let mut tab = self.lyric_settings_tab;

        // 临时值：控件先写到这些变量，帧末统一回写配置并保存。
        let mut base = self.config.lyric_base_color.clone();
        let mut sing = self.config.lyric_sing_color.clone();
        // 旧字段保留兼容：绘制层仍在读，这里原样带回，不因打开窗口而被清空。
        let scale = self.config.lyric_font_scale;
        let bold = self.config.lyric_bold;

        let initial = screen.center() - vec2(width / 2.0, 260.0);
        let area = egui::Area::new(Id::unique("lyric_settings"))
            .order(egui::Order::Foreground)
            .default_pos(initial)
            .show(ctx, |ui| {
                ui.set_width(width);
                egui::Frame::new()
                    .fill(p.card)
                    .corner_radius(theme::RADIUS)
                    .stroke(egui::Stroke::new(1.0, p.divider))
                    .shadow(egui::Shadow {
                        offset: [0, 12],
                        blur: 28,
                        spread: 0,
                        color: theme::with_alpha(p.shadow, if self.dark() { 120 } else { 40 }),
                    })
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);

                        // ---------------- 固定标题栏（Grip 提示可拖动）
                        ui.horizontal(|ui| {
                            let grip = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::hover()).0;
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(grip.center(), Vec2::splat(14.0)),
                                Icon::Grip,
                                p.text_dim,
                            );
                            ui.add_space(6.0);
                            ui.label(theme::heading("播放页 / 歌词设置", 18.0, p.text));
                            // 与其他浮层一致：只留一个关闭按钮位（28px），否则按钮会偏左。
                            ui.add_space(ui.available_width().max(0.0) - 28.0);
                            let close_rect = Rect::from_center_size(
                                ui.cursor().min + vec2(14.0, 14.0),
                                Vec2::splat(28.0),
                            );
                            let response = ui
                                .interact(close_rect, Id::unique("lyric_set_close"), Sense::click())
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text("关闭");
                            if response.hovered() {
                                ui.painter()
                                    .rect_filled(close_rect, theme::RADIUS, p.hover_wash());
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
                        ui.add_space(2.0);
                        ui.separator();

                        // ---------------- 子卡片导航（Apple 分段控件，公共实现）
                        ui.add_space(8.0);
                        if let Some(i) = widgets::segmented_apple(
                            ui,
                            "lyric_tabs",
                            &TABS,
                            tab as usize,
                            p,
                            accent,
                        ) {
                            tab = i as u8;
                        }
                        ui.add_space(10.0);

                        // ---------------- 中间可滚动内容区
                        egui::ScrollArea::vertical()
                            .id_salt("lyric_settings_body")
                            .max_height(scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| match tab {
                                0 => self.draw_tab_album_art(ui, p, accent),
                                1 => self.draw_tab_lyric_style(
                                    ui,
                                    p,
                                    accent,
                                    dark,
                                    aurora_seed,
                                    &resolve_base,
                                    &resolve_sing,
                                    &mut base,
                                    &mut sing,
                                ),
                                2 => self.draw_tab_lyric_effect(ui, p, accent),
                                3 => self.draw_tab_overlay(ui, p, accent),
                                4 => self.draw_tab_visual_style(ui, p, accent),
                                _ => {}
                            });

                        // ---------------- 固定底部按钮行（Apple 浅底按钮，Frame 内）
                        ui.separator();
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if widgets::button(
                                ui,
                                "恢复默认",
                                widgets::ButtonKind::Secondary,
                                p,
                                accent,
                            ) && tab <= 2
                            {
                                reset = true;
                            }
                            ui.add_space(ui.available_width().max(0.0) - 62.0);
                            if widgets::button(ui, "完成", widgets::ButtonKind::Ghost, p, accent)
                            {
                                close = true;
                            }
                        });
                    });
            });
        self.lyric_settings_rect = Some(area.response.rect);
        let _ = area;

        if reset {
            // 只恢复当前所在页面的设置，其他页面的配置保持不变。
            match tab {
                0 => {
                    self.config.album_art = crate::core::album_art::AlbumArtConfig::default();
                    self.cover_switch_from = None;
                    self.cover_switch_t = 1.0;
                    self.cover_tilt = egui::Vec2::ZERO;
                }
                1 => {
                    base.clear();
                    sing.clear();
                    self.config.lyric_style = crate::core::lyric_style::LyricStyleConfig::default();
                }
                2 => {
                    let defaults = crate::core::lyric_effect::LyricEffectConfig::default();
                    self.config.lyric_blur_others = defaults.blur_enabled;
                    self.config.lyric_blur_strength = defaults.blur_strength;
                    self.config.lyric_effect = defaults;
                }
                _ => {}
            }
        }

        // 统一回写配置（无论是否关闭，实时生效）。
        // 字号/加粗/虚化字段原样带回，不因撤除控件而改动。
        self.lyric_settings_tab = tab;
        // 歌词样式的变化已在 draw_tab_lyric_style 回写时打脏标记，这里只比较底色 / 扫色。
        let changed = self.config.lyric_base_color != base || self.config.lyric_sing_color != sing;
        self.config.lyric_base_color = base;
        self.config.lyric_sing_color = sing;
        self.config.lyric_font_scale = scale;
        self.config.lyric_bold = bold;
        // 不再每帧写盘：有改动才打脏标记，主循环停手 500ms 后统一落盘。
        if changed || reset || close {
            self.config_dirty_at = Some(std::time::Instant::now());
        }

        if close {
            self.lyric_settings_open = false;
            self.lyric_settings_rect = None;
        }
    }

    // ---------------------------------------------------------------- 歌词样式控件辅助（Apple 分组风格）

    /// BetterLyrics 风格折叠分组：标题行（左侧语义图标 + 名称 + 右侧当前值摘要 + 恢复按钮 + 展开箭头）
    /// 与展开内容合并为**一张连续卡片**（上圆角标题 + 下圆角内容），不再出现
    /// 「标题一条、内容另一条且宽度不一致」的碎裂布局。点击标题行展开/收起。
    ///
    /// `reset_enabled` 为 true 时在标题行右侧显示可点击的「恢复」按钮，
    /// 点击只重置本分组参数（返回值 true），不影响其它分组；已在默认值时按钮置灰。
    #[allow(clippy::too_many_arguments)]
    fn style_group(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        accent: Color32,
        key: &str,
        icon: Icon,
        title: &str,
        summary: &str,
        default_open: bool,
        reset_enabled: bool,
        add: impl FnOnce(&mut egui::Ui),
    ) -> bool {
        let state_id = ui.scope_id().with(("fold_state", key));
        let open = ui
            .data(|d| d.get_temp::<bool>(state_id))
            .unwrap_or(default_open);
        let row_h = 44.0;
        let full_w = ui.available_width();
        let (row, _) = ui.allocate_exact_size(vec2(full_w, row_h), Sense::hover());
        let resp = ui
            .interact(row, ui.scope_id().with(("fold", key)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hovered = resp.hovered();
        // 标题行：展开时只圆上角，与下方内容连成一张卡片。
        let radius = if open {
            egui::CornerRadius {
                nw: theme::RADIUS as u8,
                ne: theme::RADIUS as u8,
                sw: 0,
                se: 0,
            }
        } else {
            egui::CornerRadius::same(theme::RADIUS as u8)
        };
        ui.painter()
            .rect_filled(row, radius, if hovered { p.card_hover } else { p.card });
        ui.painter().rect_stroke(
            row,
            radius,
            egui::Stroke::new(1.0, p.divider),
            egui::StrokeKind::Inside,
        );
        // 左侧语义图标：淡强调色圆角底 + 线性图标。
        let chip = Rect::from_center_size(row.left_center() + vec2(22.0, 0.0), Vec2::splat(26.0));
        ui.painter()
            .rect_filled(chip, 7.0, theme::with_alpha(accent, 26));
        icons::paint(
            ui.painter(),
            Rect::from_center_size(chip.center(), Vec2::splat(15.0)),
            icon,
            accent,
        );
        // 右侧摘要：先量宽再右对齐，长摘要在标题与摘要之间自动省略，不再截成「已播 1…」。
        // 标题行自右向左依次为：折叠箭头（chev_w）→ 恢复按钮（reset_w）→ 当前值摘要 → 标题。
        let chev_w = 30.0;
        let reset_w = 42.0;
        let reset_gap = 4.0;
        let title_x = row.left() + 42.0;
        let max_summary_w = (full_w * 0.52)
            .min(row.width() - 42.0 - chev_w - reset_w - reset_gap - 6.0 - 60.0)
            .max(40.0);
        let summary_galley = if summary.is_empty() {
            None
        } else {
            Some(theme::elided(
                ui,
                summary,
                egui::FontId::proportional(10.5),
                p.text_dim,
                max_summary_w,
            ))
        };
        let summary_w = summary_galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
        let title_w =
            (row.width() - 42.0 - chev_w - reset_w - reset_gap - summary_w - 14.0).max(40.0);
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(pos2(title_x, row.min.y), vec2(title_w, row_h)),
            title,
            12.5,
            p.text,
        );
        // 恢复按钮：标题行内的小胶囊，右边缘紧贴折叠箭头左侧；不占用展开内容区的布局。
        let reset_rect = Rect::from_center_size(
            pos2(
                row.right() - chev_w - reset_gap - reset_w / 2.0,
                row.center().y,
            ),
            vec2(reset_w, 22.0),
        );
        let reset_resp = ui.interact(
            reset_rect,
            ui.scope_id().with(("group_reset", key)),
            if reset_enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let reset_hover = reset_enabled && reset_resp.hovered();
        let reset_fill = if !reset_enabled {
            theme::with_alpha(p.text_muted, 8)
        } else if reset_hover {
            theme::with_alpha(accent, 34)
        } else {
            theme::with_alpha(p.text_muted, 20)
        };
        ui.painter()
            .rect_filled(reset_rect, reset_rect.height() / 2.0, reset_fill);
        let reset_fg = if !reset_enabled {
            theme::with_alpha(p.text_dim, 130)
        } else if reset_hover {
            accent
        } else {
            p.text_muted
        };
        theme::text_center(ui.painter(), ui, reset_rect, "恢复", 10.5, reset_fg);
        let reset_resp = reset_resp.on_hover_text(if reset_enabled {
            format!("恢复「{}」的默认参数", title)
        } else {
            "已是默认参数".to_string()
        });
        if reset_enabled {
            reset_resp.clone().on_hover_cursor(CursorIcon::PointingHand);
        }
        let reset_clicked = reset_enabled && reset_resp.clicked();

        if let Some(g) = summary_galley {
            // 摘要右边界让出恢复按钮的位置，避免与其重叠。
            let x = reset_rect.left() - 6.0 - g.size().x;
            let y = row.center().y - g.size().y / 2.0;
            ui.painter().galley(pos2(x, y), g, p.text_dim);
        }
        let chev = Rect::from_center_size(row.right_center() - vec2(16.0, 0.0), Vec2::splat(16.0));
        icons::paint(
            ui.painter(),
            chev,
            if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            },
            p.text_muted,
        );
        if resp.clicked() && !reset_clicked {
            ui.data_mut(|d| d.insert_temp(state_id, !open));
        }
        if open {
            // 内容区：与标题同宽、只圆下角，内部控件统一用这一固定列宽，
            // 滑条 / 分段控件不再各自撑出不同宽度。
            egui::Frame::new()
                .fill(p.card_hover)
                .corner_radius(egui::CornerRadius {
                    nw: 0,
                    ne: 0,
                    sw: theme::RADIUS as u8,
                    se: theme::RADIUS as u8,
                })
                .stroke(egui::Stroke::new(1.0, p.divider))
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(full_w - 28.0);
                    add(ui);
                });
        }
        ui.add_space(8.0);
        reset_clicked
    }

    /// 分组内细分隔线（首尾不画，交由卡片边距留白）。
    fn style_sep(&self, ui: &mut egui::Ui, p: Palette, first: bool) {
        if !first {
            ui.add_space(5.0);
            ui.painter().line_segment(
                [
                    ui.cursor().min,
                    ui.cursor().min + vec2(ui.available_width(), 0.0),
                ],
                egui::Stroke::new(0.5, p.hairline),
            );
            ui.add_space(5.0);
        }
    }

    /// 一行开关：左侧标签 + 右侧 Apple 胶囊开关；`enabled=false` 时置灰不可点。
    fn style_toggle(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        label: &str,
        value: &mut bool,
        hint: &str,
        enabled: bool,
    ) {
        let h = 30.0;
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width().max(160.0), h), Sense::hover());
        let sw_w = 38.0;
        let sw_h = 22.0;
        let sw = Rect::from_center_size(
            pos2(rect.right() - sw_w / 2.0, rect.center().y),
            vec2(sw_w, sw_h),
        );
        let resp = if enabled {
            ui.interact(
                sw,
                ui.scope_id().with(("lyric_toggle", label)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
        } else {
            ui.interact(
                sw,
                ui.scope_id().with(("lyric_toggle", label)),
                Sense::hover(),
            )
        };
        let text_c = if enabled { p.text } else { p.text_dim };
        let label_text = if hint.is_empty() {
            label.to_string()
        } else {
            format!("{}  {}", label, hint)
        };
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(rect.min, vec2(rect.width() - 52.0, rect.height())),
            &label_text,
            11.5,
            text_c,
        );
        let track = if !enabled {
            theme::with_opacity(p.text_muted, 0.18)
        } else if *value {
            theme::with_opacity(self.accent(), 0.9)
        } else {
            theme::with_opacity(p.text_muted, 0.28)
        };
        ui.painter().rect_filled(sw, sw_h / 2.0, track);
        let knob_x = if *value && enabled {
            sw.right() - sw_h / 2.0
        } else {
            sw.left() + sw_h / 2.0
        };
        ui.painter().circle_filled(
            pos2(knob_x, sw.center().y),
            sw_h / 2.0 - 3.0,
            if enabled { Color32::WHITE } else { p.text_dim },
        );
        if enabled && resp.clicked() {
            *value = !*value;
        }
    }

    /// Apple 滑块：标签 + 右对齐数值在上一行，下一行是细轨道 + 白色圆头。
    fn style_slider(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        label: &str,
        value: &mut f32,
        min: f32,
        max: f32,
        step: f32,
        suffix: &str,
    ) {
        // 标签行：定宽两栏（左标签 / 右数值），不再用 add_space(available) 把行撑宽，
        // 保证所有滑条轨道长度一致、也不会反向撑大设置窗口。
        let label_rect = ui
            .allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover())
            .0;
        theme::text_in(ui.painter(), ui, label_rect, label, 11.5, p.text);
        let value_text = if step >= 1.0 {
            format!("{:.0}{}", *value, suffix)
        } else {
            format!("{:.1}{}", *value, suffix)
        };
        theme::text_right(
            ui.painter(),
            ui,
            label_rect,
            &value_text,
            11.0,
            p.text_muted,
        );
        let track_h = 18.0;
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width().max(80.0), track_h),
            Sense::hover(),
        );
        let y = rect.center().y;
        let resp = ui.interact(
            rect.expand2(vec2(0.0, 3.0)),
            ui.scope_id().with(("style_slider", label)),
            Sense::click_and_drag(),
        );
        let ratio = if (max - min).abs() < f32::EPSILON {
            0.0
        } else {
            ((*value - min) / (max - min)).clamp(0.0, 1.0)
        };
        let active = resp.hovered() || resp.dragged();
        let bar_h = if active { 5.0 } else { 4.0 };
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), y - bar_h / 2.0),
                pos2(rect.right(), y + bar_h / 2.0),
            ),
            bar_h / 2.0,
            p.track,
        );
        let knob_x = rect.left() + rect.width() * ratio;
        if ratio > 0.0 {
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(rect.left(), y - bar_h / 2.0),
                    pos2(knob_x, y + bar_h / 2.0),
                ),
                bar_h / 2.0,
                self.accent(),
            );
        }
        ui.painter()
            .circle_filled(pos2(knob_x, y), 7.0, Color32::WHITE);
        ui.painter().circle_stroke(
            pos2(knob_x, y),
            7.0,
            egui::Stroke::new(
                1.0,
                theme::with_alpha(self.accent(), if active { 180 } else { 100 }),
            ),
        );
        if resp.clicked() || resp.dragged() || resp.drag_stopped() {
            if let Some(ptr) = resp.interact_pointer_pos() {
                let t = ((ptr.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                let raw = min + t * (max - min);
                *value = if step > 0.0 {
                    ((raw / step).round() * step).clamp(min, max)
                } else {
                    raw
                };
            }
        }
        ui.add_space(4.0);
    }

    /// 与 style_slider 相同，但数值位显示自定义文本（如字重档位名）。
    fn style_slider_named(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        label: &str,
        value: &mut f32,
        min: f32,
        max: f32,
        step: f32,
        shown: &str,
    ) {
        let label_rect = ui
            .allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover())
            .0;
        theme::text_in(ui.painter(), ui, label_rect, label, 11.5, p.text);
        theme::text_right(ui.painter(), ui, label_rect, shown, 11.0, self.accent());
        let track_h = 18.0;
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width().max(80.0), track_h),
            Sense::hover(),
        );
        let y = rect.center().y;
        let resp = ui.interact(
            rect.expand2(vec2(0.0, 3.0)),
            ui.scope_id().with(("style_slider_named", label)),
            Sense::click_and_drag(),
        );
        let ratio = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        let active = resp.hovered() || resp.dragged();
        let bar_h = if active { 5.0 } else { 4.0 };
        ui.painter().rect_filled(
            Rect::from_min_max(
                pos2(rect.left(), y - bar_h / 2.0),
                pos2(rect.right(), y + bar_h / 2.0),
            ),
            bar_h / 2.0,
            p.track,
        );
        let knob_x = rect.left() + rect.width() * ratio;
        if ratio > 0.0 {
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(rect.left(), y - bar_h / 2.0),
                    pos2(knob_x, y + bar_h / 2.0),
                ),
                bar_h / 2.0,
                self.accent(),
            );
        }
        ui.painter()
            .circle_filled(pos2(knob_x, y), 7.0, Color32::WHITE);
        ui.painter().circle_stroke(
            pos2(knob_x, y),
            7.0,
            egui::Stroke::new(
                1.0,
                theme::with_alpha(self.accent(), if active { 180 } else { 100 }),
            ),
        );
        if resp.clicked() || resp.dragged() || resp.drag_stopped() {
            if let Some(ptr) = resp.interact_pointer_pos() {
                let t = ((ptr.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                let raw = min + t * (max - min);
                *value = if step > 0.0 {
                    ((raw / step).round() * step).clamp(min, max)
                } else {
                    raw
                };
            }
        }
        ui.add_space(4.0);
    }

    /// 一行枚举选择：标签 + 公共分段控件（单行居中）。`enabled=false` 时置灰不可选，
    /// 悬停提示 `disabled_tip`。
    #[allow(clippy::too_many_arguments)]
    fn style_enum<T: Copy + PartialEq>(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        accent: Color32,
        label: &str,
        options: &[T],
        labels: &[&str],
        current: &mut T,
        enabled: bool,
        disabled_tip: &str,
    ) {
        ui.label(theme::rich(
            label,
            11.5,
            if enabled { p.text } else { p.text_dim },
        ));
        let selected = options.iter().position(|o| *o == *current).unwrap_or(0);
        if let Some(i) = widgets::segmented_apple_ex(
            ui,
            label,
            labels,
            selected,
            p,
            accent,
            enabled,
            disabled_tip,
        ) {
            *current = options[i];
        }
        ui.add_space(2.0);
    }

    /// 多选项的分段网格（用于滚动缓动等选项较多的枚举）：胶囊按钮按 `cols` 列换行，
    /// 选中态与分段控件保持一致（强调色底 + 描边 + 文字）。
    #[allow(clippy::too_many_arguments)]
    fn style_enum_flow<T: Copy + PartialEq>(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        accent: Color32,
        label: &str,
        options: &[T],
        labels: &[&str],
        current: &mut T,
        cols: usize,
    ) {
        ui.label(theme::rich(label, 11.5, p.text));
        let cols = cols.max(1);
        let gap = 6.0;
        let full = ui.available_width().max(120.0);
        let w = ((full - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(24.0);
        let mut picked: Option<T> = None;
        for (row_idx, row) in options.chunks(cols).enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (idx, opt) in row.iter().enumerate() {
                    let text = labels.get(row_idx * cols + idx).copied().unwrap_or("");
                    let selected = *current == *opt;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
                    let hovered = resp.hovered();
                    let fill = if selected {
                        theme::with_alpha(accent, 34)
                    } else if hovered {
                        p.card_hover
                    } else {
                        p.card
                    };
                    ui.painter().rect_filled(rect, 8.0, fill);
                    ui.painter().rect_stroke(
                        rect,
                        8.0,
                        egui::Stroke::new(
                            1.0,
                            if selected {
                                theme::with_alpha(accent, 190)
                            } else {
                                p.divider
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    theme::text_center(
                        ui.painter(),
                        ui,
                        rect,
                        text,
                        10.5,
                        if selected { accent } else { p.text_muted },
                    );
                    if hovered {
                        resp.clone().on_hover_cursor(CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        picked = Some(*opt);
                    }
                }
            });
        }
        if let Some(v) = picked {
            *current = v;
        }
        ui.add_space(4.0);
    }

    /// 一组字体颜色：标签行（含生效色圆点）+ 三模式分段；自定义时展开 Apple 色板编辑器。
    fn style_color_row(
        &self,
        ui: &mut egui::Ui,
        p: Palette,
        accent: Color32,
        dark: bool,
        seed: Color32,
        label: &str,
        kind: &mut crate::core::lyric_style::FontColorType,
        custom: &mut String,
    ) {
        use crate::core::lyric_style::FontColorType as T;
        let effective = theme::LyricVisual::resolve_color(
            *kind,
            custom,
            seed,
            dark,
            theme::auto_base_color(dark),
        );
        // 标签行：左侧名称，右侧生效色圆点（点击展开自定义色板）；定宽行内绘制，不撑宽。
        let label_rect = ui
            .allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover())
            .0;
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(
                label_rect.min,
                vec2(label_rect.width() - 26.0, label_rect.height()),
            ),
            label,
            11.5,
            p.text,
        );
        let dot = Rect::from_center_size(
            pos2(label_rect.right() - 9.0, label_rect.center().y),
            Vec2::splat(18.0),
        );
        let resp = ui
            .interact(
                dot,
                ui.scope_id().with(("color_dot", label)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("自定义颜色");
        ui.painter().circle_filled(dot.center(), 8.0, effective);
        ui.painter()
            .circle_stroke(dot.center(), 8.0, egui::Stroke::new(1.0, p.divider));
        if resp.clicked() {
            *custom = theme::to_hex(effective);
            *kind = T::Custom;
        }
        let opts = T::ALL;
        let labels: Vec<&str> = opts.iter().map(|t| t.label()).collect();
        let selected = opts.iter().position(|o| *o == *kind).unwrap_or(0);
        if let Some(i) = widgets::segmented_apple(ui, label, &labels, selected, p, accent) {
            *kind = opts[i];
        }
        if *kind == T::Custom {
            self.apple_color_editor(ui, p, label, custom);
        }
        ui.add_space(3.0);
    }

    /// 内联 Apple 色板：12 个预设色块 + RGB 三个滑块，点击即改、无需系统弹窗。
    fn apple_color_editor(&self, ui: &mut egui::Ui, p: Palette, key: &str, custom: &mut String) {
        const SWATCHES: [&str; 12] = [
            "#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#00c7be", "#30b0c7", "#007aff", "#5856d6",
            "#af52de", "#ff2d55", "#8a8f9c", "#ffffff",
        ];
        let mut base = theme::parse_hex(custom).unwrap_or(Color32::WHITE);
        let full = ui.available_width();
        ui.add_space(4.0);
        egui::Frame::new()
            .fill(p.card)
            .corner_radius(theme::RADIUS_SM)
            .stroke(egui::Stroke::new(0.5, p.divider))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(full - 20.0);
                let sw = 24.0;
                let gap = 6.0;
                let per_row = ((full - 20.0) / (sw + gap)).max(4.0) as usize;
                let mut picked: Option<Color32> = None;
                for row in SWATCHES.chunks(per_row) {
                    ui.horizontal(|ui| {
                        for hex in row {
                            let c = theme::parse_hex(hex).unwrap_or(Color32::WHITE);
                            let (r, resp) = ui.allocate_exact_size(vec2(sw, sw), Sense::click());
                            ui.painter().rect_filled(r, 6.0, c);
                            ui.painter().rect_stroke(
                                r,
                                6.0,
                                egui::Stroke::new(1.0, p.hairline),
                                egui::StrokeKind::Inside,
                            );
                            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
                            if resp.clicked() {
                                picked = Some(c);
                            }
                        }
                    });
                }
                // 本帧点了色块：直接用色块值，跳过滑块回写，避免被覆盖。
                if let Some(c) = picked {
                    *custom = theme::to_hex(c);
                    return;
                }
                ui.add_space(4.0);
                let mut rf = base.r() as f32;
                self.style_slider(ui, p, "红", &mut rf, 0.0, 255.0, 1.0, "");
                let mut gf = base.g() as f32;
                self.style_slider(ui, p, "绿", &mut gf, 0.0, 255.0, 1.0, "");
                let mut bf = base.b() as f32;
                self.style_slider(ui, p, "蓝", &mut bf, 0.0, 255.0, 1.0, "");
                let next = Color32::from_rgb(rf as u8, gf as u8, bf as u8);
                if next != base {
                    base = next;
                    *custom = theme::to_hex(base);
                }
                let _ = key;
            });
    }

    // ---------------------------------------------------------------- 子卡片 0：专辑封面设置
    fn draw_tab_album_art(&mut self, ui: &mut egui::Ui, p: Palette, accent: Color32) {
        use crate::core::album_art::{AlbumArtGroup as G, AlbumSwitch, FadeDirection};
        // 工作副本：控件写入这里，帧末比较后统一回写配置（实时生效）。
        let mut cfg = self.config.album_art.clone();

        ui.label(theme::heading("专辑封面设置", 14.0, p.text));
        ui.label(theme::rich(
            "管理播放页封面区的圆角、阴影、切歌动画、遮罩与视差；改动实时生效。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);

        // ---------------- 分组一：封面样式（圆角 / 投影 / 列表联动）
        let style_summary = format!(
            "圆角 {:.0}% · 阴影 {:.0}%{}",
            cfg.corner_radius_pct,
            cfg.shadow_strength,
            if cfg.sync_list_covers {
                " · 列表联动"
            } else {
                ""
            }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "album_style",
            Icon::Grid,
            "封面样式",
            &style_summary,
            true,
            !cfg.group_is_default(G::Style),
            |ui| {
                let mut radius = cfg.corner_radius_pct;
                self.style_slider(ui, p, "封面圆角", &mut radius, 0.0, 100.0, 1.0, "%");
                cfg.corner_radius_pct = radius;
                self.style_sep(ui, p, false);
                let mut shadow = cfg.shadow_strength;
                self.style_slider(ui, p, "封面阴影", &mut shadow, 0.0, 100.0, 1.0, "%");
                cfg.shadow_strength = shadow;
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "列表封面联动",
                    &mut cfg.sync_list_covers,
                    "歌单 / 搜索 / 播放条的小封面沿用该圆角",
                    true,
                );
            },
        ) {
            cfg.reset_group(G::Style);
        }

        // ---------------- 分组二：封面动效（切歌过渡 / 视差 / 淡出遮罩）
        let effect_summary = format!(
            "{} · 视差 {} · 遮罩 {}",
            cfg.switch_animation.label(),
            if cfg.parallax_enabled { "开" } else { "关" },
            if cfg.fade_mask_enabled { "开" } else { "关" }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "album_effect",
            Icon::Sparkle,
            "封面动效",
            &effect_summary,
            true,
            !cfg.group_is_default(G::Effect),
            |ui| {
                let switch_labels: Vec<&str> = AlbumSwitch::ALL.iter().map(|s| s.label()).collect();
                let mut switch = cfg.switch_animation;
                self.style_enum(
                    ui,
                    p,
                    accent,
                    "切歌动画",
                    &AlbumSwitch::ALL,
                    &switch_labels,
                    &mut switch,
                    true,
                    "",
                );
                cfg.switch_animation = switch;

                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "鼠标视差",
                    &mut cfg.parallax_enabled,
                    "悬停封面时跟随指针做 3D 倾斜",
                    true,
                );
                if cfg.parallax_enabled {
                    let mut strength = cfg.parallax_strength;
                    self.style_slider(ui, p, "视差强度", &mut strength, 0.0, 100.0, 1.0, "%");
                    cfg.parallax_strength = strength;
                }

                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "淡出遮罩",
                    &mut cfg.fade_mask_enabled,
                    "封面沿指定方向逐渐透明",
                    true,
                );
                if cfg.fade_mask_enabled {
                    let dir_labels: Vec<&str> =
                        FadeDirection::ALL.iter().map(|d| d.label()).collect();
                    let current = cfg.fade_direction();
                    let mut dir = current;
                    self.style_enum(
                        ui,
                        p,
                        accent,
                        "淡出方向",
                        &FadeDirection::ALL,
                        &dir_labels,
                        &mut dir,
                        true,
                        "",
                    );
                    if dir != current {
                        cfg.apply_fade_direction(dir);
                    }
                    let mut v = cfg.fade_start_x;
                    self.style_slider(ui, p, "起点 X", &mut v, 0.0, 100.0, 1.0, "%");
                    cfg.fade_start_x = v;
                    let mut v = cfg.fade_start_y;
                    self.style_slider(ui, p, "起点 Y", &mut v, 0.0, 100.0, 1.0, "%");
                    cfg.fade_start_y = v;
                    let mut v = cfg.fade_end_x;
                    self.style_slider(ui, p, "终点 X", &mut v, 0.0, 100.0, 1.0, "%");
                    cfg.fade_end_x = v;
                    let mut v = cfg.fade_end_y;
                    self.style_slider(ui, p, "终点 Y", &mut v, 0.0, 100.0, 1.0, "%");
                    cfg.fade_end_y = v;
                }
            },
        ) {
            cfg.reset_group(G::Effect);
        }

        // ---------------- 分组三：歌曲信息（阴影 / 长标题自动滚动）
        let info_summary = format!(
            "阴影 {:.0}% · 滚动 {}",
            cfg.song_info_shadow,
            if cfg.marquee_enabled { "开" } else { "关" }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "album_song_info",
            Icon::MusicNote,
            "歌曲信息",
            &info_summary,
            true,
            !cfg.group_is_default(G::SongInfo),
            |ui| {
                let mut shadow = cfg.song_info_shadow;
                self.style_slider(ui, p, "歌曲信息阴影", &mut shadow, 0.0, 100.0, 1.0, "%");
                cfg.song_info_shadow = shadow;
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "长标题自动滚动",
                    &mut cfg.marquee_enabled,
                    "标题超出信息栏宽度时循环滚动",
                    true,
                );
                if cfg.marquee_enabled {
                    let mut speed = cfg.marquee_speed;
                    self.style_slider(ui, p, "滚动速度", &mut speed, 10.0, 100.0, 1.0, "");
                    cfg.marquee_speed = speed;
                }
            },
        ) {
            cfg.reset_group(G::SongInfo);
        }

        // 帧末回写：有变化才覆盖配置并打脏标记，主循环停手 500ms 后落盘。
        if cfg != self.config.album_art {
            self.config.album_art = cfg;
            self.config_dirty_at = Some(std::time::Instant::now());
        }
    }

    // ---------------------------------------------------------------- 子卡片 1：歌词样式设置
    #[allow(clippy::too_many_arguments)]
    fn draw_tab_lyric_style(
        &mut self,
        ui: &mut egui::Ui,
        p: Palette,
        accent: Color32,
        dark: bool,
        aurora_seed: Color32,
        resolve_base: &dyn Fn(&str) -> Color32,
        resolve_sing: &dyn Fn(&str) -> Color32,
        base: &mut String,
        sing: &mut String,
    ) {
        use crate::core::lyric_style::{
            FontColorType as FCT, FontWeight, LayoutMode, LayoutOrientation, StyleGroup, TextAlign,
            VerticalAlign,
        };
        // 工作副本：控件 writes 到这里，帧末统一回写并保存（实时生效）。
        let mut st = self.config.lyric_style.clone();

        ui.label(theme::heading("歌词样式设置", 14.0, p.text));
        ui.label(theme::rich(
            "逐项对应 BetterLyrics；点分组标题展开细项，改动实时生效。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(8.0);

        // ---------------- 实时预览：逐字扫色 + 当前字号 / 字重 / 对齐 / 透明度
        let preview_rect =
            Rect::from_min_size(ui.cursor().min, vec2(ui.available_width().max(120.0), 46.0));
        ui.allocate_rect(preview_rect, Sense::hover());
        ui.painter()
            .rect_filled(preview_rect, theme::RADIUS, p.card_hover);
        {
            let text = "让每个字都跟着旋律发光";
            let chars: Vec<char> = text.chars().collect();
            let split = (chars.len() as f32 * 0.55) as usize;
            let wanted = if st.dynamic_font_size {
                17.0
            } else {
                (st.original_font_size as f32 * 0.7).clamp(12.0, 30.0)
            };
            // 按预览可用宽度自适应：字再大也完整显示，不被卡片裁掉。
            let size = theme::fitted_size(ui, text, wanted, preview_rect.width() - 16.0, 0.4);
            let font = crate::fonts::font_for_weight(size, st.font_weight.index());
            let mut job = egui::text::LayoutJob::default();
            for (i, ch) in chars.iter().enumerate() {
                let c = if i < split {
                    theme::with_opacity(resolve_sing(sing), st.played_opacity as f32 / 100.0)
                } else {
                    theme::with_opacity(resolve_base(base), st.unplayed_opacity as f32 / 100.0)
                };
                job.append(
                    &ch.to_string(),
                    st.line_inner_spacing,
                    egui::TextFormat {
                        font_id: font.clone(),
                        color: c,
                        ..Default::default()
                    },
                );
            }
            let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
            let x = match st.alignment {
                // 左右交替：预览单行按交替的第一行（左）显示。
                TextAlign::Left | TextAlign::Justify => preview_rect.left() + 8.0,
                TextAlign::Center => preview_rect.center().x - galley.size().x / 2.0,
                TextAlign::Right => preview_rect.right() - galley.size().x - 8.0,
            };
            ui.painter().galley(
                pos2(x, preview_rect.center().y - galley.size().y / 2.0),
                galley,
                Color32::WHITE,
            );
        }
        ui.add_space(8.0);

        // ---------------- 字号（原文字号始终可调，动态字号仅作"跟随窗口"开关）
        let font_summary = if st.dynamic_font_size {
            "动态".to_string()
        } else {
            format!("{}px", st.original_font_size)
        };
        if self.style_group(
            ui,
            p,
            accent,
            "font_size",
            Icon::Lyrics,
            "字号",
            &font_summary,
            true,
            !st.group_is_default(StyleGroup::FontSize),
            |ui| {
                self.style_toggle(
                    ui,
                    p,
                    "动态字号",
                    &mut st.dynamic_font_size,
                    "跟随窗口缩放；关闭后用下方原文字号",
                    true,
                );
                self.style_sep(ui, p, false);
                let mut v = st.original_font_size as f32;
                self.style_slider(ui, p, "原文字号", &mut v, 12.0, 72.0, 1.0, "px");
                st.original_font_size = v as u16;
            },
        ) {
            st.reset_group(StyleGroup::FontSize);
        }

        // ---------------- 透明度
        if self.style_group(
            ui,
            p,
            accent,
            "opacity",
            Icon::Eye,
            "字体不透明度",
            &format!(
                "已播 {}% / 未播 {}%",
                st.played_opacity, st.unplayed_opacity
            ),
            false,
            !st.group_is_default(StyleGroup::Opacity),
            |ui| {
                let mut v = st.played_opacity as f32;
                self.style_slider(ui, p, "原文（已播放）", &mut v, 0.0, 100.0, 1.0, "%");
                st.played_opacity = v as u8;
                self.style_sep(ui, p, false);
                let mut v = st.unplayed_opacity as f32;
                self.style_slider(ui, p, "原文（未播放）", &mut v, 0.0, 100.0, 1.0, "%");
                st.unplayed_opacity = v as u8;
            },
        ) {
            st.reset_group(StyleGroup::Opacity);
        }

        // ---------------- 对齐与排版方向
        if self.style_group(
            ui,
            p,
            accent,
            "layout",
            Icon::Sort,
            "对齐与排版",
            &if st.orientation == LayoutOrientation::Vertical {
                format!(
                    "{} / {}",
                    st.vertical_alignment.label(),
                    st.orientation.label()
                )
            } else {
                format!("{} / {}", st.alignment.label(), st.orientation.label())
            },
            false,
            !st.group_is_default(StyleGroup::Layout),
            |ui| {
                // 对齐方式随排版方向自动切换：横排为左/中/右/左右交替，竖排为顶/中/底/上下交替。
                if st.orientation == LayoutOrientation::Vertical {
                    let align_labels: Vec<&str> =
                        VerticalAlign::ALL.iter().map(|a| a.label()).collect();
                    self.style_enum(
                        ui,
                        p,
                        accent,
                        "对齐方式",
                        &VerticalAlign::ALL,
                        &align_labels,
                        &mut st.vertical_alignment,
                        true,
                        "",
                    );
                } else {
                    let align_labels: Vec<&str> =
                        TextAlign::ALL.iter().map(|a| a.label()).collect();
                    self.style_enum(
                        ui,
                        p,
                        accent,
                        "对齐方式",
                        &TextAlign::ALL,
                        &align_labels,
                        &mut st.alignment,
                        true,
                        "",
                    );
                }
                self.style_sep(ui, p, false);
                // 当前歌词源（LRC）不含逐行对齐信息，此开关暂无数据可用 → 明确标注待接入并禁用。
                self.style_toggle(
                    ui,
                    p,
                    "使用歌词内嵌对齐",
                    &mut st.use_internal_alignment,
                    "（待接入：LRC 无内嵌对齐）",
                    false,
                );
                self.style_sep(ui, p, false);
                let orient_labels: Vec<&str> =
                    LayoutOrientation::ALL.iter().map(|o| o.label()).collect();
                let prev_orient = st.orientation;
                self.style_enum(
                    ui,
                    p,
                    accent,
                    "排版方向",
                    &LayoutOrientation::ALL,
                    &orient_labels,
                    &mut st.orientation,
                    true,
                    "",
                );
                // 切换排版方向时对齐方式自动切换到对应语义并保留原选择的相对位置：
                // 左→顶部、居中→居中、右→底部、左右交替→上下交替，反之亦然。
                if st.orientation != prev_orient {
                    match st.orientation {
                        LayoutOrientation::Vertical => {
                            st.vertical_alignment = match st.alignment {
                                TextAlign::Left => VerticalAlign::Top,
                                TextAlign::Center => VerticalAlign::Center,
                                TextAlign::Right => VerticalAlign::Bottom,
                                TextAlign::Justify => VerticalAlign::Alternate,
                            };
                        }
                        LayoutOrientation::Horizontal => {
                            st.alignment = match st.vertical_alignment {
                                VerticalAlign::Top => TextAlign::Left,
                                VerticalAlign::Center => TextAlign::Center,
                                VerticalAlign::Bottom => TextAlign::Right,
                                VerticalAlign::Alternate => TextAlign::Justify,
                            };
                        }
                    }
                }
                self.style_sep(ui, p, false);
                self.style_toggle(ui, p, "自动换行", &mut st.auto_wrap, "长歌词折行显示", true);
            },
        ) {
            st.reset_group(StyleGroup::Layout);
        }

        // ---------------- 布局模式（竖排时「行」对应竖列：固定行数=纵线/列数）
        let layout_vertical = st.orientation == LayoutOrientation::Vertical;
        let mode_summary = if st.layout_mode == LayoutMode::Continuous {
            if layout_vertical {
                format!("连续 / 纵向 {}%", st.playing_line_top_offset)
            } else {
                format!("连续 / 位置 {}%", st.playing_line_top_offset)
            }
        } else if layout_vertical {
            format!("固定 {} 列", st.fixed_row_count)
        } else {
            format!("固定 {} 行", st.fixed_row_count)
        };
        if self.style_group(
            ui,
            p,
            accent,
            "layout_mode",
            Icon::List,
            "排版方式",
            &mode_summary,
            false,
            !st.group_is_default(StyleGroup::LayoutMode),
            |ui| {
                let mode_labels: Vec<&str> = LayoutMode::ALL.iter().map(|m| m.label()).collect();
                self.style_enum(
                    ui,
                    p,
                    accent,
                    "模式",
                    &LayoutMode::ALL,
                    &mode_labels,
                    &mut st.layout_mode,
                    true,
                    "",
                );
                self.style_sep(ui, p, false);
                let vertical_l = st.orientation == LayoutOrientation::Vertical;
                if st.layout_mode == LayoutMode::Continuous {
                    let mut v = st.playing_line_top_offset as f32;
                    self.style_slider(
                        ui,
                        p,
                        if vertical_l {
                            "播放行纵向位置"
                        } else {
                            "播放行垂直位置"
                        },
                        &mut v,
                        1.0,
                        99.0,
                        1.0,
                        "%",
                    );
                    st.playing_line_top_offset = v as u8;
                } else {
                    let mut v = st.fixed_row_count as f32;
                    self.style_slider(
                        ui,
                        p,
                        if vertical_l {
                            "固定列数"
                        } else {
                            "固定行数"
                        },
                        &mut v,
                        1.0,
                        10.0,
                        1.0,
                        if vertical_l { "列" } else { "行" },
                    );
                    st.fixed_row_count = v as u8;
                    self.style_sep(ui, p, false);
                    let mut v = st.fixed_row_playing_position as f32;
                    self.style_slider(
                        ui,
                        p,
                        if vertical_l {
                            "播放行所在列"
                        } else {
                            "播放行所在行"
                        },
                        &mut v,
                        1.0,
                        st.fixed_row_count.max(1) as f32,
                        1.0,
                        "",
                    );
                    st.fixed_row_playing_position = v as u8;
                }
            },
        ) {
            st.reset_group(StyleGroup::LayoutMode);
        }

        // ---------------- 行距与字符间距（竖排：整体=句与句左右列距，行内=每个字上下字距）
        let spacing_vertical = st.orientation == LayoutOrientation::Vertical;
        if self.style_group(
            ui,
            p,
            accent,
            "spacing",
            Icon::Equalizer,
            "行间距",
            &if spacing_vertical {
                format!(
                    "列距 {:.1}x / 字距 {:.1}x",
                    st.line_overall_spacing, st.line_inner_spacing
                )
            } else {
                format!(
                    "整体 {:.1}x / 行内 {:.1}x",
                    st.line_overall_spacing, st.line_inner_spacing
                )
            },
            false,
            !st.group_is_default(StyleGroup::Spacing),
            |ui| {
                let vertical_s = st.orientation == LayoutOrientation::Vertical;
                let mut v = st.line_overall_spacing;
                self.style_slider(
                    ui,
                    p,
                    if vertical_s {
                        "整体列间距（每句左右）"
                    } else {
                        "整体行间距"
                    },
                    &mut v,
                    0.0,
                    2.0,
                    0.1,
                    "x",
                );
                st.line_overall_spacing = v;
                self.style_sep(ui, p, false);
                let mut v = st.line_inner_spacing;
                self.style_slider(
                    ui,
                    p,
                    if vertical_s {
                        "字间距（每字上下）"
                    } else {
                        "行内间距（字间距）"
                    },
                    &mut v,
                    -0.1,
                    2.0,
                    0.1,
                    "x",
                );
                st.line_inner_spacing = v;
            },
        ) {
            st.reset_group(StyleGroup::Spacing);
        }

        // ---------------- 字体
        if self.style_group(
            ui,
            p,
            accent,
            "font",
            Icon::Sparkle,
            "字体与描边",
            &format!(
                "{} / 描边 {}px",
                st.font_weight.label(),
                st.font_stroke_width
            ),
            false,
            !st.group_is_default(StyleGroup::Font),
            |ui| {
                // 字重 11 档：用档位名作为数值显示，拖动真实切换 0~10。
                let mut v = st.font_weight.index() as f32;
                let name = FontWeight::ALL[(v as usize).clamp(0, 10)]
                    .label()
                    .to_string();
                self.style_slider_named(ui, p, "字重（11 档）", &mut v, 0.0, 10.0, 1.0, &name);
                st.font_weight = FontWeight::ALL[(v as usize).clamp(0, 10)];
                self.style_sep(ui, p, false);
                let mut v = st.font_stroke_width as f32;
                self.style_slider(ui, p, "歌词描边宽度", &mut v, 0.0, 10.0, 1.0, "px");
                st.font_stroke_width = v as u8;
            },
        ) {
            st.reset_group(StyleGroup::Font);
        }

        // ---------------- 字体颜色：5 组 × 3 模式（统一布局，移除预设配色）
        // 旧「底色 / 扫色」字段若残留非默认值，渲染层兼容逻辑会覆盖新配色组，
        // 因此这里也把旧字段视为「可恢复」，点恢复时一并清掉。
        let colors_legacy_dirty = !base.trim().is_empty()
            || (!sing.trim().is_empty() && !sing.trim().eq_ignore_ascii_case("auto"));
        if self.style_group(
            ui,
            p,
            accent,
            "colors",
            Icon::Palette,
            "字体颜色",
            "5 组配色",
            false,
            !st.group_is_default(StyleGroup::Colors) || colors_legacy_dirty,
            |ui| {
                // 背景字（非当前行）：与旧「底色」字段联动
                self.style_color_row(
                    ui,
                    p,
                    accent,
                    dark,
                    aurora_seed,
                    "背景字（非当前行）",
                    &mut st.bg_color_type,
                    &mut st.custom_bg_color,
                );
                if st.bg_color_type == FCT::Custom {
                    *base = st.custom_bg_color.clone();
                }
                self.style_sep(ui, p, false);
                // 当前行已播（扫色）：与旧「扫色」字段联动
                self.style_color_row(
                    ui,
                    p,
                    accent,
                    dark,
                    aurora_seed,
                    "当前行已播（扫色）",
                    &mut st.played_fg_color_type,
                    &mut st.custom_played_fg_color,
                );
                if st.played_fg_color_type == FCT::Custom {
                    *sing = st.custom_played_fg_color.clone();
                } else if st.played_fg_color_type == FCT::AdaptiveColored {
                    *sing = "auto".to_string();
                }
                self.style_sep(ui, p, false);
                self.style_color_row(
                    ui,
                    p,
                    accent,
                    dark,
                    aurora_seed,
                    "当前行未播",
                    &mut st.unplayed_fg_color_type,
                    &mut st.custom_unplayed_fg_color,
                );
                self.style_sep(ui, p, false);
                self.style_color_row(
                    ui,
                    p,
                    accent,
                    dark,
                    aurora_seed,
                    "已播描边",
                    &mut st.played_stroke_color_type,
                    &mut st.custom_played_stroke_color,
                );
                self.style_sep(ui, p, false);
                self.style_color_row(
                    ui,
                    p,
                    accent,
                    dark,
                    aurora_seed,
                    "未播描边",
                    &mut st.unplayed_stroke_color_type,
                    &mut st.custom_unplayed_stroke_color,
                );
            },
        ) {
            st.reset_group(StyleGroup::Colors);
            // 旧「底色 / 扫色」兼容字段同步回到默认语义，避免残留的旧色值覆盖新配色组。
            base.clear();
            *sing = "auto".to_string();
        }

        // ---------------- 歌词层顺序
        if self.style_group(
            ui,
            p,
            accent,
            "layers",
            Icon::Queue,
            "歌词层顺序",
            "原文 / 译文 / 拼音",
            false,
            !st.group_is_default(StyleGroup::LayerOrder),
            |ui| {
                ui.label(theme::rich(
                    "从上到下决定绘制先后；译文 / 拼音需歌词源分层后生效。",
                    10.0,
                    p.text_dim,
                ));
                ui.add_space(3.0);
                for (i, layer) in st.layer_order.iter().enumerate() {
                    ui.label(theme::rich(
                        format!("{}. {}", i + 1, layer.label()),
                        11.0,
                        p.text,
                    ));
                }
            },
        ) {
            st.reset_group(StyleGroup::LayerOrder);
        }

        ui.label(theme::rich(
            "说明：拼音 / 译文 / 内嵌对齐需要歌词文件提供对应分层或标记；当前 LRC 仅含原文与逐字时间轴，相关项暂不生效。",
            10.0,
            p.text_dim,
        ));
        ui.add_space(6.0);

        // 帧末回写：设置窗口持续实时生效；有改动才打脏标记，主循环延迟落盘。
        if self.config.lyric_style != st {
            self.config.lyric_style = st;
            self.config_dirty_at = Some(std::time::Instant::now());
        }
    }
    // ---------------------------------------------------------------- 子卡片 2：歌词效果设置
    fn draw_tab_lyric_effect(&mut self, ui: &mut egui::Ui, p: Palette, accent: Color32) {
        use crate::core::lyric_effect::{
            EffectGroup as EG, EffectScope, ScrollEasing, WordByWordMode,
        };
        // 工作副本：控件写入这里，帧末比较后统一回写配置（实时生效）。
        let mut fx = self.config.lyric_effect.clone();

        ui.label(theme::heading("歌词效果设置", 14.0, p.text));
        ui.label(theme::rich(
            "逐项对应 BetterLyrics 的 LyricsEffectSettings；全部实时生效。原有模糊经评估效果可用，已保留并补齐竖排支持。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);

        // ---------------- 逐字与动态
        let hl_summary = format!(
            "{} · 呼吸{} · 间奏点{}",
            fx.word_by_word_mode.label(),
            if fx.breathing_enabled { "开" } else { "关" },
            if fx.gap_dots_enabled { "开" } else { "关" }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "fx_highlight",
            Icon::Sparkle,
            "逐字与动态",
            &hl_summary,
            true,
            !fx.group_is_default(EG::Highlight),
            |ui| {
                let labels: Vec<&str> = WordByWordMode::ALL.iter().map(|m| m.label()).collect();
                self.style_enum(
                    ui,
                    p,
                    accent,
                    "逐字高亮模式",
                    &WordByWordMode::ALL,
                    &labels,
                    &mut fx.word_by_word_mode,
                    true,
                    "",
                );
                ui.label(theme::rich(
                    "自动：有逐字时间轴时逐字扫色，否则整行匀速扫色；从不：当前行直接整行高亮。",
                    10.0,
                    p.text_dim,
                ));
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "呼吸效果",
                    &mut fx.breathing_enabled,
                    "当前行随节奏轻微放大缩小",
                    true,
                );
                if fx.breathing_enabled {
                    let mut v = fx.breathing_intensity as f32;
                    self.style_slider(ui, p, "呼吸强度", &mut v, 0.0, 200.0, 5.0, "%");
                    fx.breathing_intensity = v.round().clamp(0.0, 200.0) as u8;
                }
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "间奏呼吸点",
                    &mut fx.gap_dots_enabled,
                    "长间奏时作为独立一行显示三点呼吸动画（横排 / 竖排均生效）",
                    true,
                );
                if fx.gap_dots_enabled {
                    let mut v = fx.gap_dots_min_ms as f32;
                    self.style_slider(ui, p, "最短间奏时长", &mut v, 2000.0, 30000.0, 500.0, "ms");
                    fx.gap_dots_min_ms = v.round().clamp(2000.0, 30000.0) as u16;
                }
            },
        ) {
            fx.reset_group(EG::Highlight);
        }

        // ---------------- 景深与边缘
        let depth_summary = format!(
            "模糊{} · 淡出{} · 羽化{}",
            if fx.blur_enabled { "开" } else { "关" },
            if fx.fade_out_enabled { "开" } else { "关" },
            if fx.edge_feathering_enabled {
                "开"
            } else {
                "关"
            }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "fx_depth",
            Icon::Eye,
            "景深与边缘",
            &depth_summary,
            false,
            !fx.group_is_default(EG::Depth),
            |ui| {
                self.style_toggle(
                    ui,
                    p,
                    "模糊效果",
                    &mut fx.blur_enabled,
                    "非当前行按距离高斯虚化（横排 / 竖排均生效）",
                    true,
                );
                if fx.blur_enabled {
                    let mut v = fx.blur_strength * 100.0;
                    self.style_slider(ui, p, "模糊强度", &mut v, 0.0, 100.0, 1.0, "%");
                    fx.blur_strength = (v / 100.0).clamp(0.0, 1.0);
                }
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "淡出",
                    &mut fx.fade_out_enabled,
                    "歌词区上下边缘逐渐透明",
                    true,
                );
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "边缘羽化",
                    &mut fx.edge_feathering_enabled,
                    "歌词区上下边缘平滑虚化并渐隐，与背景自然融合",
                    true,
                );
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "视野外",
                    &mut fx.out_of_sight_enabled,
                    "远离播放行的歌词逐渐隐入背景",
                    true,
                );
            },
        ) {
            fx.reset_group(EG::Depth);
        }

        // ---------------- 光影
        let light_summary = format!(
            "阴影 {} · 辉光 {}",
            fx.shadow_amount,
            if fx.glow_enabled {
                if fx.glow_auto {
                    "自动".to_string()
                } else {
                    format!("{}", fx.glow_amount)
                }
            } else {
                "关".to_string()
            }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "fx_light",
            Icon::Sun,
            "光影",
            &light_summary,
            false,
            !fx.group_is_default(EG::Light),
            |ui| {
                self.style_toggle(
                    ui,
                    p,
                    "阴影",
                    &mut fx.shadow_enabled,
                    "柔化投影，深色主题纯黑 / 浅色主题冷灰蓝",
                    true,
                );
                if fx.shadow_enabled {
                    let mut v = fx.shadow_amount as f32;
                    self.style_slider(ui, p, "阴影强度", &mut v, 0.0, 32.0, 1.0, "");
                    fx.shadow_amount = v.round().clamp(0.0, 32.0) as u8;
                }
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "辉光",
                    &mut fx.glow_enabled,
                    "当前播放文字向外发出柔和光晕",
                    true,
                );
                if fx.glow_enabled {
                    self.style_toggle(
                        ui,
                        p,
                        "HDR 辉光",
                        &mut fx.hdr_glow_enabled,
                        "SDR 下以更亮核心与更大光晕模拟",
                        true,
                    );
                    self.style_sep(ui, p, false);
                    let labels: Vec<&str> = EffectScope::ALL.iter().map(|s| s.label()).collect();
                    self.style_enum(
                        ui,
                        p,
                        accent,
                        "辉光范围",
                        &EffectScope::ALL,
                        &labels,
                        &mut fx.glow_scope,
                        true,
                        "",
                    );
                    if fx.glow_scope == EffectScope::LongDurationSyllable {
                        let mut v = fx.glow_long_ms as f32;
                        self.style_slider(ui, p, "长音节判定阈值", &mut v, 0.0, 1000.0, 50.0, "ms");
                        fx.glow_long_ms = v.round().clamp(0.0, 1000.0) as u16;
                    }
                    self.style_sep(ui, p, false);
                    self.style_toggle(
                        ui,
                        p,
                        "自动强度",
                        &mut fx.glow_auto,
                        "按时长 / 进度自动计算辉光强度",
                        true,
                    );
                    if !fx.glow_auto {
                        let mut v = fx.glow_amount as f32;
                        self.style_slider(ui, p, "辉光强度", &mut v, 0.0, 16.0, 1.0, "");
                        fx.glow_amount = v.round().clamp(0.0, 16.0) as u8;
                    }
                }
            },
        ) {
            fx.reset_group(EG::Light);
        }

        // ---------------- 缩放与浮动
        let transform_summary = format!(
            "缩放{} · 浮动{}",
            if fx.scale_enabled {
                if fx.scale_auto {
                    "自动".to_string()
                } else {
                    format!("{}%", fx.scale_amount)
                }
            } else {
                "关".to_string()
            },
            if fx.float_enabled { "开" } else { "关" }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "fx_transform",
            Icon::Equalizer,
            "缩放与浮动",
            &transform_summary,
            false,
            !fx.group_is_default(EG::Transform),
            |ui| {
                self.style_toggle(
                    ui,
                    p,
                    "长音节缩放",
                    &mut fx.scale_enabled,
                    "当前长音节随拖音放大",
                    true,
                );
                if fx.scale_enabled {
                    let mut v = fx.scale_long_ms as f32;
                    self.style_slider(ui, p, "长音节判定阈值", &mut v, 0.0, 1000.0, 50.0, "ms");
                    fx.scale_long_ms = v.round().clamp(0.0, 1000.0) as u16;
                    self.style_toggle(
                        ui,
                        p,
                        "自动缩放倍率",
                        &mut fx.scale_auto,
                        "根据音节时长自动计算（约 112%~130%）",
                        true,
                    );
                    if !fx.scale_auto {
                        let mut v = fx.scale_amount as f32;
                        self.style_slider(ui, p, "缩放比例", &mut v, 100.0, 200.0, 1.0, "%");
                        fx.scale_amount = v.round().clamp(100.0, 200.0) as u16;
                    }
                }
                self.style_sep(ui, p, false);
                self.style_toggle(
                    ui,
                    p,
                    "浮动动画",
                    &mut fx.float_enabled,
                    "歌词在滚动或静止时轻微上下浮动",
                    true,
                );
                if fx.float_enabled {
                    self.style_toggle(
                        ui,
                        p,
                        "自动幅度",
                        &mut fx.float_auto,
                        "按到播放行的距离自动计算浮动幅度",
                        true,
                    );
                    if !fx.float_auto {
                        let mut v = fx.float_amount as f32;
                        self.style_slider(ui, p, "浮动幅度", &mut v, 0.0, 16.0, 1.0, "");
                        fx.float_amount = v.round().clamp(0.0, 16.0) as u8;
                    }
                    let mut v = fx.float_duration_ms as f32;
                    self.style_slider(ui, p, "浮动周期", &mut v, 0.0, 2000.0, 50.0, "ms");
                    fx.float_duration_ms = v.round().clamp(0.0, 2000.0) as u16;
                }
            },
        ) {
            fx.reset_group(EG::Transform);
        }

        // ---------------- 3D 歌词
        let space_summary = format!(
            "3D{}",
            if fx.d3_enabled {
                if fx.d3_auto { "自动" } else { "手动" }.to_string()
            } else {
                "关".to_string()
            }
        );
        if self.style_group(
            ui,
            p,
            accent,
            "fx_space",
            Icon::Palette,
            "3D 歌词",
            &space_summary,
            false,
            !fx.group_is_default(EG::Space),
            |ui| {
                self.style_toggle(
                    ui,
                    p,
                    "3D 歌词",
                    &mut fx.d3_enabled,
                    "歌词在三维空间倾斜，带来纵深感",
                    true,
                );
                if fx.d3_enabled {
                    self.style_toggle(
                        ui,
                        p,
                        "自动 3D",
                        &mut fx.d3_auto,
                        "角度随时间缓慢摆动，并叠加滚动速度",
                        true,
                    );
                    if !fx.d3_auto {
                        let mut v = fx.d3_x_deg as f32;
                        self.style_slider(ui, p, "X 轴俯仰", &mut v, -60.0, 60.0, 1.0, "°");
                        fx.d3_x_deg = v.round().clamp(-60.0, 60.0) as i16;
                        let mut v = fx.d3_y_deg as f32;
                        self.style_slider(ui, p, "Y 轴偏航", &mut v, -60.0, 60.0, 1.0, "°");
                        fx.d3_y_deg = v.round().clamp(-60.0, 60.0) as i16;
                        let mut v = fx.d3_z_deg as f32;
                        self.style_slider(ui, p, "Z 轴翻滚", &mut v, -60.0, 60.0, 1.0, "°");
                        fx.d3_z_deg = v.round().clamp(-60.0, 60.0) as i16;
                    }
                    let mut v = fx.d3_depth as f32;
                    self.style_slider(ui, p, "透视深度", &mut v, 100.0, 1000.0, 10.0, "");
                    fx.d3_depth = v.round().clamp(100.0, 1000.0) as u16;
                }
            },
        ) {
            fx.reset_group(EG::Space);
        }

        // ---------------- 滚动动画
        let scroll_summary = if fx.scroll_easing == ScrollEasing::Spring {
            "弹簧（Apple Music）".to_string()
        } else {
            format!("{} · {}ms", fx.scroll_easing.label(), fx.scroll_duration_ms)
        };
        if self.style_group(
            ui,
            p,
            accent,
            "fx_scroll",
            Icon::List,
            "滚动动画",
            &scroll_summary,
            false,
            !fx.group_is_default(EG::Scroll),
            |ui| {
                let labels: Vec<&str> = ScrollEasing::ALL.iter().map(|e| e.label()).collect();
                self.style_enum_flow(
                    ui,
                    p,
                    accent,
                    "缓动曲线",
                    &ScrollEasing::ALL,
                    &labels,
                    &mut fx.scroll_easing,
                    3,
                );
                let spring = fx.scroll_easing == ScrollEasing::Spring;
                if spring {
                    ui.label(theme::rich(
                        "弹簧模式沿用 Apple Music 的物理阻尼滚动；选择其它曲线后可调整下方时长与延迟。",
                        10.0,
                        p.text_dim,
                    ));
                } else {
                    ui.label(theme::rich(
                        "除弹簧/线性外均为重新调校的 Apple 风格连续贝塞尔曲线，升降速平滑自然，各自自带合适的缓入缓出方向。",
                        10.0,
                        p.text_dim,
                    ));
                    self.style_sep(ui, p, false);
                    let mut v = fx.scroll_duration_ms as f32;
                    self.style_slider(ui, p, "普通滚动时长", &mut v, 0.0, 1000.0, 10.0, "ms");
                    fx.scroll_duration_ms = v.round().clamp(0.0, 1000.0) as u16;
                    let mut v = fx.scroll_top_duration_ms as f32;
                    self.style_slider(ui, p, "滚动到顶部时长", &mut v, 0.0, 2000.0, 10.0, "ms");
                    fx.scroll_top_duration_ms = v.round().clamp(0.0, 2000.0) as u16;
                    let mut v = fx.scroll_bottom_duration_ms as f32;
                    self.style_slider(
                        ui,
                        p,
                        "滚动到底部时长",
                        &mut v,
                        0.0,
                        2000.0,
                        10.0,
                        "ms",
                    );
                    fx.scroll_bottom_duration_ms = v.round().clamp(0.0,2000.0) as u16;
                    self.style_sep(ui, p, false);
                    let mut v = fx.scroll_top_delay_ms as f32;
                    self.style_slider(ui, p, "到顶部延迟", &mut v, 0.0, 1000.0, 10.0, "ms");
                    fx.scroll_top_delay_ms = v.round().clamp(0.0, 1000.0) as u16;
                    let mut v = fx.scroll_bottom_delay_ms as f32;
                    self.style_slider(ui, p, "到底部延迟", &mut v, 0.0, 1000.0, 10.0, "ms");
                    fx.scroll_bottom_delay_ms = v.round().clamp(0.0, 1000.0) as u16;
                }
            },
        ) {
            fx.reset_group(EG::Scroll);
        }

        // 帧末回写：实时生效；同步旧的模糊字段以兼容旧版本配置。
        if fx != self.config.lyric_effect {
            self.config.lyric_blur_others = fx.blur_enabled;
            self.config.lyric_blur_strength = fx.blur_strength;
            self.config.lyric_effect = fx;
            self.config_dirty_at = Some(std::time::Instant::now());
        }
    }

    // ---------------------------------------------------------------- 子卡片 3：叠层设置
    fn draw_tab_overlay(&mut self, ui: &mut egui::Ui, p: Palette, accent: Color32) {
        ui.label(theme::heading("叠层设置", 14.0, p.text));
        ui.label(theme::rich(
            "对应 BetterLyrics 的 LyricsBackgroundSettings。核心是多层可排序叠层，当前为框架预览。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);
        self.plan_group(
            ui,
            "层顺序（可拖拽排序）",
            &[
                "纯色 / 桌面壁纸 / 封面叠层",
                "流体 / 频谱 / 雪花 / 雾 / 雨滴",
                "语义特效 / 歌词 / 专辑图",
                "歌曲信息",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "频谱叠层",
            &[
                "曲线 / 柱状切换",
                "数量（默认 32）",
                "灵敏度 / 延迟",
                "透明度 / 呼吸 / 视差",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "氛围叠层",
            &[
                "雪花：速度 / 大小 / 密度",
                "雾：浓度 / 流速",
                "雨滴：速度 / 光角 / 阴影",
                "流体：速度 / 光波（着色器，需渲染管线升级）",
            ],
            p,
            accent,
        );
    }

    // ---------------------------------------------------------------- 子卡片 4：视觉风格设置
    fn draw_tab_visual_style(&mut self, ui: &mut egui::Ui, p: Palette, accent: Color32) {
        ui.label(theme::heading("视觉风格设置", 14.0, p.text));
        ui.label(theme::rich(
            "对应 BetterLyrics 的 VisualStyleSettings。属像素级后处理，需自定义着色器，当前仅作规划。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);
        self.plan_group(
            ui,
            "复古 / 胶片",
            &[
                "像素化",
                "调色板量化（含 dithering）",
                "扫描线",
                "胶片颗粒 / 灰尘 / 门抖",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "镜头 / 显示器",
            &[
                "色差（径向）",
                "VHS 抖动",
                "CRT 曲率 / 磷光遮罩",
                "屏幕闪烁 / 暗角",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "调色",
            &["亮度 / 对比度 / 饱和度", "色温", "Bloom", "圆角"],
            p,
            accent,
        );
    }

    // ---------------------------------------------------------------- 规划骨架卡片
    /// 一张"规划中"的分组：标题 + 若干条目，条目左侧一个小圆点，整体弱化显示表示待接入。
    fn plan_group(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        items: &[&str],
        p: Palette,
        accent: Color32,
    ) {
        ui.label(theme::rich(title, 11.5, p.text));
        ui.add_space(2.0);
        let full_w = ui.available_width();
        egui::Frame::new()
            .fill(p.card_hover)
            .corner_radius(theme::RADIUS)
            .stroke(egui::Stroke::new(1.0, p.divider))
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(full_w - 20.0);
                for item in items {
                    ui.horizontal(|ui| {
                        let dot = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover()).0;
                        ui.painter().circle_filled(
                            dot.center(),
                            2.0,
                            theme::with_alpha(accent, 180),
                        );
                        ui.label(theme::rich(*item, 11.0, p.text_dim));
                    });
                }
            });
        ui.add_space(8.0);
    }
}
