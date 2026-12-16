//! 歌词样式设置窗口。
//!
//! 右键播放页歌词 → 弹出小菜单 → 选「歌词样式设置」打开：可调整底色（未唱到的字）、
//! 扫色（唱到的字）、字号倍率、当前行加粗、非当前行模糊。内置几组高级配色预设
//! （含「自动」：按当前封面极光主色派生更醒目的扫色），也提供调色盘自定义颜色。
//! 设置即时写入配置并持久化。窗口可拖动；标题栏与底部按钮固定，只有中间滚动。

use super::*;

/// 预设配色：(名称, 底色 #rrggbb, 扫色 #rrggbb 或 "auto")
const PRESETS: &[(&str, &str, &str)] = &[
    ("自动", "#8a8f9c", "auto"),
    ("经典红", "#8a8f9c", "#f62c4e"),
    ("霓虹青", "#7d8a99", "#22d3ee"),
    ("暮光紫", "#807a92", "#a855f7"),
    ("极光蓝", "#7b8794", "#3b82f6"),
    ("暖阳橙", "#908579", "#fb923c"),
];

impl MusicApp {
    /// 绘制歌词样式设置窗口（在浮层统一绘制阶段调用）。
    pub(super) fn draw_lyric_settings(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let accent = self.accent();
        let screen = ctx.viewport_rect();
        let width = 424.0_f32.min(screen.width() - 48.0).max(320.0);
        // 内容较多时滚动区封顶在紧凑高度，窗口整体不会拉到接近全屏；
        // 内容少时按实际高度收缩（见下方 auto_shrink），不留底部空白。
        let scroll_h = 300.0_f32.min(screen.height() - 140.0).max(180.0);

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
        // 底色统一按主题投影到可读明度：浅色主题用深墨字，深色主题用浅灰字。
        // 预设里的浅灰色值只作为色相参考，直接照搬会在浅色背景上看不清。
        let resolve_base = |s: &str| -> Color32 { theme::resolve_lyric_base(s, dark) };

        let mut close = false;
        let mut reset = false;

        // 临时值：窗口内的控件先写到这些变量，帧末统一回写配置并保存
        let mut base = self.config.lyric_base_color.clone();
        let mut sing = self.config.lyric_sing_color.clone();
        let mut scale = self.config.lyric_font_scale;
        let mut bold = self.config.lyric_bold;
        let mut blur = self.config.lyric_blur_others;
        let mut blur_strength = self.config.lyric_blur_strength;

        // 初次打开居中；egui 记住拖动后的位置，之后都在用户拖到的地方打开。
        let initial = screen.center() - vec2(width / 2.0, 210.0);
        let area = egui::Area::new(Id::unique("lyric_settings"))
            .order(egui::Order::Foreground)
            .default_pos(initial)
            .show(ctx, |ui| {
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
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);

                        // ---------------- 固定标题栏（Grip 提示可拖动）
                        // 之前 Grip 图标画在 cursor+9、标题紧跟 add_space(10)，两者在 x≈10~16 重叠。
                        // 现在给图标分配固定 20px 列，标题从该列之后开始，彻底分开。
                        ui.horizontal(|ui| {
                            let grip = ui.allocate_exact_size(vec2(20.0, 28.0), Sense::hover()).0;
                            icons::paint(
                                ui.painter(),
                                Rect::from_center_size(grip.center(), Vec2::splat(14.0)),
                                Icon::Grip,
                                p.text_dim,
                            );
                            ui.add_space(6.0);
                            ui.label(theme::heading("歌词样式", 18.0, p.text));
                            ui.add_space(ui.available_width().max(0.0) - 34.0);
                            let close_rect = Rect::from_center_size(
                                ui.cursor().min + vec2(14.0, 14.0),
                                Vec2::splat(28.0),
                            );
                            let response = ui
                                .interact(close_rect, Id::unique("lyric_set_close"), Sense::click())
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
                        ui.add_space(2.0);
                        ui.separator();

                        // ---------------- 中间可滚动区
                        egui::ScrollArea::vertical()
                            .id_salt("lyric_settings_body")
                            .max_height(scroll_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                // 预览：当前行（清晰扫色）+ 紧邻行（距离虚化），紧凑两行。
                                let preview_rect = Rect::from_min_size(
                                    ui.cursor().min,
                                    vec2(ui.available_width().max(120.0), 56.0),
                                );
                                ui.allocate_rect(preview_rect, Sense::hover());
                                ui.painter().rect_filled(
                                    preview_rect,
                                    theme::RADIUS_SM,
                                    p.card_hover,
                                );
                                let base_color = resolve_base(&base);
                                let sing_color = resolve_sing(&sing);
                                let pv_size = 17.0 * scale;
                                let font = crate::fonts::font(pv_size, bold);
                                let text = "让每个字都跟着旋律发光";
                                let chars: Vec<char> = text.chars().collect();
                                let split = (chars.len() as f32 * 0.55) as usize;
                                // 第一行：当前行——清晰、逐字扫色过渡，体现配色/字号/加粗。
                                let mut job = egui::text::LayoutJob::default();
                                for (i, ch) in chars.iter().enumerate() {
                                    job.append(
                                        &ch.to_string(),
                                        0.0,
                                        egui::TextFormat {
                                            font_id: font.clone(),
                                            color: if i < split { sing_color } else { base_color },
                                            ..Default::default()
                                        },
                                    );
                                }
                                let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
                                let galley_x = preview_rect.center().x - galley.size().x / 2.0;
                                ui.painter().galley(
                                    pos2(galley_x, preview_rect.top() + 4.0),
                                    galley,
                                    Color32::WHITE,
                                );
                                // 第二行：紧邻行的距离虚化演示，随强度从近到远渐变。
                                let other_rect = Rect::from_min_size(
                                    pos2(preview_rect.left(), preview_rect.top() + 30.0),
                                    vec2(preview_rect.width(), 24.0),
                                );
                                let other_color = theme::with_alpha(base_color, 190);
                                if blur && blur_strength > 0.0 {
                                    let (pv_blur, pv_alpha) =
                                        theme::depth_blur_style(1.6, blur_strength);
                                    let c = theme::with_alpha(base_color, (190.0 * pv_alpha) as u8);
                                    theme::frosted_line(
                                        ui.painter(),
                                        ui,
                                        other_rect,
                                        text,
                                        crate::fonts::font(pv_size, false),
                                        c,
                                        pv_blur,
                                    );
                                } else {
                                    let g = theme::single_line(
                                        ui,
                                        text,
                                        crate::fonts::font(pv_size, false),
                                        other_color,
                                    );
                                    ui.painter().galley(
                                        pos2(
                                            other_rect.left(),
                                            other_rect.center().y - g.size().y / 2.0,
                                        ),
                                        g,
                                        other_color,
                                    );
                                }
                                ui.add_space(8.0);

                                // 颜色设置：底色 / 扫色，各带调色盘
                                ui.label(theme::rich("颜色", 12.0, p.text));
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.label(theme::rich("底色", 11.0, p.text_dim));
                                    let c = resolve_base(&base);
                                    let mut rgb = [c.r(), c.g(), c.b()];
                                    if egui::color_picker::color_edit_button_srgb(ui, &mut rgb)
                                        .changed()
                                    {
                                        base = theme::to_hex(Color32::from_rgb(
                                            rgb[0], rgb[1], rgb[2],
                                        ));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.label(theme::rich("扫色", 11.0, p.text_dim));
                                    let auto = sing.trim().eq_ignore_ascii_case("auto");
                                    let c = resolve_sing(&sing);
                                    let mut rgb = [c.r(), c.g(), c.b()];
                                    if egui::color_picker::color_edit_button_srgb(ui, &mut rgb)
                                        .changed()
                                    {
                                        sing = theme::to_hex(Color32::from_rgb(
                                            rgb[0], rgb[1], rgb[2],
                                        ));
                                    }
                                    if auto {
                                        ui.label(theme::rich("自动", 10.5, accent));
                                    }
                                });
                                ui.add_space(6.0);

                                // 预设配色（两列色块，每块显示底色+扫色）
                                ui.label(theme::rich("预设配色", 11.0, p.text_dim));
                                for pair in PRESETS.chunks(2) {
                                    ui.horizontal(|ui| {
                                        for (name, b, s) in pair {
                                            let btn_w = (ui.available_width() - 8.0) / 2.0;
                                            let rect = ui
                                                .allocate_exact_size(
                                                    vec2(btn_w.max(90.0), 30.0),
                                                    Sense::click(),
                                                )
                                                .0;
                                            let response = ui.interact(
                                                rect,
                                                Id::unique(("lyric_preset", *name)),
                                                Sense::click(),
                                            );
                                            let active = &base == b && &sing == s;
                                            ui.painter().rect_filled(
                                                rect,
                                                theme::RADIUS_SM,
                                                if active {
                                                    theme::with_opacity(accent, 0.16)
                                                } else if response.hovered() {
                                                    p.card_hover
                                                } else {
                                                    p.card
                                                },
                                            );
                                            if active {
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    theme::RADIUS_SM,
                                                    egui::Stroke::new(1.5, accent),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                            // 左侧小色块：底色 + 扫色双色
                                            let sw = 22.0;
                                            let bs = Rect::from_min_size(
                                                pos2(rect.left() + 6.0, rect.center().y - 7.0),
                                                vec2(sw, 14.0),
                                            );
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(bs.min, vec2(sw / 2.0, 14.0)),
                                                0,
                                                resolve_base(b),
                                            );
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(
                                                    pos2(bs.left() + sw / 2.0, bs.top()),
                                                    vec2(sw / 2.0, 14.0),
                                                ),
                                                0,
                                                resolve_sing(s),
                                            );
                                            theme::text_in(
                                                ui.painter(),
                                                ui,
                                                Rect::from_min_size(
                                                    pos2(rect.left() + 34.0, rect.top()),
                                                    vec2(rect.width() - 40.0, rect.height()),
                                                ),
                                                name,
                                                11.0,
                                                if active { accent } else { p.text },
                                            );
                                            if response.clicked() {
                                                base = (*b).to_string();
                                                sing = (*s).to_string();
                                            }
                                        }
                                    });
                                }
                                ui.add_space(6.0);

                                // 排版：字号 + 当前行加粗（独占一行，避免与滑块挤在一起）
                                ui.label(theme::rich("排版", 12.0, p.text));
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.label(theme::rich("字号", 11.0, p.text_dim));
                                    ui.add_sized(
                                        vec2(140.0, 20.0),
                                        egui::Slider::new(&mut scale, 0.7..=1.6).show_value(false),
                                    );
                                    ui.label(theme::rich(format!("{:.2}x", scale), 11.0, p.text));
                                });
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut bold, "当前行加粗");
                                });
                                ui.add_space(6.0);

                                // 虚化：开关 + 可调模糊程度（关闭时滑块禁用，仍可见当前值）
                                ui.label(theme::rich("虚化非当前行", 12.0, p.text));
                                ui.add_space(2.0);
                                ui.checkbox(&mut blur, "开启整行毛玻璃模糊");
                                ui.horizontal(|ui| {
                                    ui.label(theme::rich("模糊程度", 11.0, p.text_dim));
                                    // egui 0.38 的 Slider 无 disabled；关闭虚化时把值交给临时变量，
                                    // 交互仍显示当前强度，但不写回配置。
                                    let mut shown = blur_strength;
                                    ui.add_sized(
                                        vec2(140.0, 20.0),
                                        egui::Slider::new(&mut shown, 0.0..=1.0).show_value(false),
                                    );
                                    if blur {
                                        blur_strength = shown;
                                    }
                                    ui.label(theme::rich(
                                        format!("{:.0}%", blur_strength * 100.0),
                                        11.0,
                                        if blur { p.text } else { p.text_dim },
                                    ));
                                });
                            });

                        // ---------------- 固定底部按钮行
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("恢复默认").clicked() {
                                reset = true;
                            }
                            ui.add_space(ui.available_width().max(0.0) - 60.0);
                            if ui.button("完成").clicked() {
                                close = true;
                            }
                        });
                    });
            });
        self.lyric_settings_rect = Some(area.response.rect);
        let _ = area;

        if reset {
            base.clear();
            sing.clear();
            scale = 1.0;
            bold = true;
            blur = false;
            blur_strength = 0.5;
        }

        // 统一回写配置并保存（无论是否关闭，实时生效）
        self.config.lyric_base_color = base;
        self.config.lyric_sing_color = sing;
        self.config.lyric_font_scale = scale;
        self.config.lyric_bold = bold;
        self.config.lyric_blur_others = blur;
        self.config.lyric_blur_strength = blur_strength;
        self.config.save();

        if close {
            self.lyric_settings_open = false;
            self.lyric_settings_rect = None;
        }
    }
}
