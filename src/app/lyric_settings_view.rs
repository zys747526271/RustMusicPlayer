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

/// 预设配色：(名称, 底色 #rrggbb, 扫色 #rrggbb 或 "auto")
const PRESETS: &[(&str, &str, &str)] = &[
    ("自动", "#8a8f9c", "auto"),
    ("经典红", "#8a8f9c", "#f62c4e"),
    ("霓虹青", "#7d8a99", "#22d3ee"),
    ("暮光紫", "#807a92", "#a855f7"),
    ("极光蓝", "#7b8794", "#3b82f6"),
    ("暖阳橙", "#908579", "#fb923c"),
];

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
        let blur = self.config.lyric_blur_others;
        let blur_strength = self.config.lyric_blur_strength;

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
                        if let Some(i) =
                            widgets::segmented_apple(ui, &TABS, tab as usize, p, accent)
                        {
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

                        // ---------------- 固定底部按钮行（Frame 内，随卡片一起）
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
        }

        // 统一回写配置并保存（无论是否关闭，实时生效）。
        // 字号/加粗/虚化字段原样带回，不因撤除控件而改动。
        self.lyric_settings_tab = tab;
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

    // ---------------------------------------------------------------- 子卡片 0：专辑封面设置
    fn draw_tab_album_art(&mut self, ui: &mut egui::Ui, p: Palette, accent: Color32) {
        ui.label(theme::heading("专辑封面设置", 14.0, p.text));
        ui.label(theme::rich(
            "管理播放页封面区的圆角、阴影、切歌动画与视差。对应 BetterLyrics 的 AlbumArtAreaStyleSettings / EffectSettings。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);
        self.plan_group(
            ui,
            "封面样式",
            &[
                "封面圆角（约 12%）",
                "封面阴影强度",
                "歌曲信息阴影",
                "封面与信息的圆角联动",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "封面效果",
            &[
                "歌曲信息自动滚动",
                "切歌滑入动画",
                "淡出渐变（四方向）",
                "鼠标视差",
            ],
            p,
            accent,
        );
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
        let _ = (dark, aurora_seed);
        ui.label(theme::heading("歌词样式设置", 14.0, p.text));
        ui.label(theme::rich(
            "配色已生效；字号 / 加粗 / 虚化按 BetterLyrics 方案重做中。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);

        // 预览：当前行逐字扫色（固定字号，不依赖已撤除的字号设置）。
        let preview_rect =
            Rect::from_min_size(ui.cursor().min, vec2(ui.available_width().max(120.0), 46.0));
        ui.allocate_rect(preview_rect, Sense::hover());
        ui.painter()
            .rect_filled(preview_rect, theme::RADIUS, p.card_hover);
        let font = crate::fonts::font(17.0, true);
        let text = "让每个字都跟着旋律发光";
        let chars: Vec<char> = text.chars().collect();
        let split = (chars.len() as f32 * 0.55) as usize;
        let mut job = egui::text::LayoutJob::default();
        for (i, ch) in chars.iter().enumerate() {
            job.append(
                &ch.to_string(),
                0.0,
                egui::TextFormat {
                    font_id: font.clone(),
                    color: if i < split {
                        resolve_sing(sing)
                    } else {
                        resolve_base(base)
                    },
                    ..Default::default()
                },
            );
        }
        let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
        let galley_x = preview_rect.center().x - galley.size().x / 2.0;
        ui.painter().galley(
            pos2(galley_x, preview_rect.center().y - galley.size().y / 2.0),
            galley,
            Color32::WHITE,
        );
        ui.add_space(10.0);

        // 颜色设置：底色 / 扫色，各带调色盘。
        ui.label(theme::rich("配色", 12.0, p.text));
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.label(theme::rich("底色", 11.0, p.text_dim));
            let c = resolve_base(base);
            let mut rgb = [c.r(), c.g(), c.b()];
            if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                *base = theme::to_hex(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            }
        });
        ui.horizontal(|ui| {
            ui.label(theme::rich("扫色", 11.0, p.text_dim));
            let auto = sing.trim().eq_ignore_ascii_case("auto");
            let c = resolve_sing(sing);
            let mut rgb = [c.r(), c.g(), c.b()];
            if egui::color_picker::color_edit_button_srgb(ui, &mut rgb).changed() {
                *sing = theme::to_hex(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            }
            if auto {
                ui.label(theme::rich("自动", 10.5, accent));
            }
        });
        ui.add_space(6.0);

        // 预设配色（两列色块，每块显示底色+扫色）。
        ui.label(theme::rich("预设配色", 11.0, p.text_dim));
        for pair in PRESETS.chunks(2) {
            ui.horizontal(|ui| {
                for (name, b, s) in pair {
                    let btn_w = (ui.available_width() - 8.0) / 2.0;
                    let rect = ui
                        .allocate_exact_size(vec2(btn_w.max(110.0), 30.0), Sense::click())
                        .0;
                    let response =
                        ui.interact(rect, Id::unique(("lyric_preset", *name)), Sense::click());
                    let active = base == b && sing == s;
                    ui.painter().rect_filled(
                        rect,
                        theme::RADIUS,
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
                            theme::RADIUS,
                            egui::Stroke::new(1.5, accent),
                            egui::StrokeKind::Inside,
                        );
                    }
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
                        *base = (*b).to_string();
                        *sing = (*s).to_string();
                    }
                }
            });
        }
        ui.add_space(10.0);

        self.plan_group(
            ui,
            "字号与字重（规划中）",
            &[
                "拼音 / 原文 / 译文三档独立字号",
                "动态字号",
                "字重 11 档",
                "CJK / 西文字体分离",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "透明度与对齐（规划中）",
            &[
                "拼音 / 已播 / 未播 / 译文四档透明度",
                "左 / 中 / 右对齐、横排 / 竖排",
                "层顺序（原文 / 译文 / 拼音）",
                "行距（整体 / 内部）",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "颜色方案（规划中）",
            &[
                "背景字 / 已播 / 未播 / 描边各一组",
                "自适应彩色 / 自适应灰度 / 自定义",
                "当前行位置（50%）",
                "固定行布局",
            ],
            p,
            accent,
        );
    }

    // ---------------------------------------------------------------- 子卡片 2：歌词效果设置
    fn draw_tab_lyric_effect(&mut self, ui: &mut egui::Ui, p: Palette, accent: Color32) {
        ui.label(theme::heading("歌词效果设置", 14.0, p.text));
        ui.label(theme::rich(
            "对应 BetterLyrics 的 LyricsEffectSettings。逐字扫色基础已具备，其余效果待接入。",
            10.5,
            p.text_dim,
        ));
        ui.add_space(10.0);
        self.plan_group(
            ui,
            "逐字与动态",
            &[
                "逐字扫色模式（自动 / 从不 / 总是）",
                "长音节范围与自动强度",
                "呼吸效果 / 停顿圆点",
                "缩放（长音节放大）",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "光影",
            &[
                "模糊 / 渐隐 / 边缘羽化 / 出视野",
                "发光（含 HDR）",
                "阴影",
                "浮动动画",
            ],
            p,
            accent,
        );
        self.plan_group(
            ui,
            "滚动与高级",
            &[
                "滚动缓动（Spring / 各类 Easing）",
                "上下 duration / delay",
                "扇形歌词",
                "3D 歌词（X/Y/Z 角度与深度）",
            ],
            p,
            accent,
        );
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
        let full_w = ui.available_width().max(200.0);
        ui.allocate_ui(vec2(full_w, 0.0), |ui| {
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
        });
        ui.add_space(8.0);
    }
}
