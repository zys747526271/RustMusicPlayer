//! 设置页：音乐库、外观、播放、歌词、在线匹配、关于。
//! 均衡器面板已移到播放页入口，仍复用本模块的 `draw_eq_panel`。
//!
//! 卡片统一宽度（由调用方传入，内部用固定宽度子 Ui 承载），
//! 标题用粗体字族，说明用次要色，控件之间保持 8~12px 的节奏。

use super::*;
use crate::effects::{BANDS, Preset};
use crate::widgets;

impl MusicApp {
    pub(super) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        let p = self.p();

        ui.add_space(2.0);
        ui.label(theme::heading("设置", 23.0, p.text));
        ui.add_space(3.0);
        ui.label(theme::rich(
            "改动即时生效：偏好写入 data/config.toml，收藏与歌单写入 data/library.toml",
            11.4,
            p.text_dim,
        ));
        ui.add_space(14.0);

        let width = ui.max_rect().width().min(820.0);
        // 分类导航：一次只呈现一类设置，避免一整页七张卡片把人淹没。
        // 分类状态只在内存里，退出设置再回来仍是上次那一类。
        const TABS: [&str; 8] = [
            "音乐库",
            "外观与动效",
            "播放与队列",
            "快捷键",
            "歌词",
            "在线匹配",
            "存储与缓存",
            "关于",
        ];
        if self.settings_tab >= TABS.len() {
            self.settings_tab = 0;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (index, label) in TABS.iter().enumerate() {
                let selected = self.settings_tab == index;
                if widgets::button(
                    ui,
                    label,
                    if selected {
                        widgets::ButtonKind::Primary
                    } else {
                        widgets::ButtonKind::Ghost
                    },
                    p,
                    self.accent(),
                ) {
                    self.settings_tab = index;
                }
            }
        });
        ui.add_space(12.0);
        ui.allocate_ui_with_layout(
            vec2(width, ui.available_height()),
            Layout::top_down(Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("settings_sections")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        match self.settings_tab {
                            0 => self.section_library(ui, width),
                            1 => self.section_appearance(ui, width),
                            2 => self.section_playback(ui, width),
                            3 => self.section_keymap(ui, width),
                            4 => self.section_lyric(ui, width),
                            5 => self.section_online(ui, width),
                            6 => self.section_cache(ui, width),
                            _ => self.section_about(ui, width),
                        }
                        ui.add_space(20.0);
                    });
            },
        );
    }

    // ---------------------------------------------------------------- 音效设置
    // 设置页的音效卡片已按要求移除（播放页常驻 EQ 面板仍是音效入口），保留备用。
    #[allow(dead_code)]
    fn section_effect(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        let stages = crate::effects::EffectChain::<rodio::source::SineWave>::stages(&self.eq);
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "音效链",
                "解码 → 均衡 → 低音 → 混响 → 立体声展宽 → 输出；每一级参数归零时自动直通，不额外消耗 CPU",
            );
            ui.add_space(12.0);
            for (id, active) in stages {
                ui.horizontal(|ui| {
                    let dot = Rect::from_center_size(
                        pos2(ui.cursor().min.x + 6.0, ui.cursor().min.y + 9.0),
                        Vec2::splat(7.0),
                    );
                    ui.painter().circle_filled(
                        dot.center(),
                        3.5,
                        if active { accent } else { p.text_dim },
                    );
                    ui.add_space(18.0);
                    ui.label(theme::rich(
                        id.label(),
                        11.8,
                        if active { p.text } else { p.text_muted },
                    ));
                });
                ui.label(theme::rich(
                    format!("  ·  {}", id.description()),
                    10.0,
                    p.text_dim,
                ));
            }
            ui.add_space(10.0);
            ui.label(theme::rich(
                "下面的参数即时生效，写在 data/config.toml；下方就是播放页同一个均衡器面板。",
                10.2,
                p.text_dim,
            ));
        });
        ui.add_space(14.0);
        self.draw_eq_panel(ui, width);
    }

    // ---------------------------------------------------------------- 歌词设置

    fn section_lyric(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "歌词",
                "正中间那句最大最清晰并逐字扫色，上下行随距离缩小、虚化、渐隐；拖拽歌词可预览前后句，点击任意行跳转到对应时间",
            );
            ui.add_space(12.0);
            ui.label(theme::rich(
                "单曲歌词偏移在播放页右键歌词 →「歌词偏移」里调整，只作用于当前曲目。逐字扫色需要增强 LRC。",
                10.6,
                p.text_dim,
            ));
            ui.add_space(10.0);
            if widgets::button(
                ui,
                "打开歌词样式设置",
                widgets::ButtonKind::Secondary,
                p,
                accent,
            ) {
                self.lyric_settings_open = true;
                self.lyric_settings_guard = true;
            }
            ui.add_space(8.0);
            if widgets::button(
                ui,
                "重置所有歌曲的歌词偏移",
                widgets::ButtonKind::Ghost,
                p,
                accent,
            ) {
                self.reset_all_lyric_offsets();
                self.notify("已清空所有歌曲的单独歌词偏移");
            }
        });
    }

    // ---------------------------------------------------------------- 音乐库

    fn section_library(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "音乐库",
                "默认曲库为应用根目录下的 music 文件夹（安装程序/首次启动自动创建）；递归扫描 3 层，支持 mp3 / flac / ogg / wav / m4a",
            );
            ui.add_space(12.0);
            egui::Frame::new()
                .fill(p.bg)
                .corner_radius(theme::RADIUS_SM)
                .inner_margin(egui::Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dir_edit)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .text_color(p.text)
                            .align(egui::Align2::LEFT_CENTER),
                    );
                });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if widgets::button(
                    ui,
                    "应用并重新扫描",
                    widgets::ButtonKind::Primary,
                    p,
                    accent,
                ) {
                    let dir = PathBuf::from(self.dir_edit.trim());
                    if dir.is_dir() {
                        self.config.music_dir = dir.clone();
                        self.config.save();
                        crate::artifacts::set_library_root(&dir);
                        self.rescan();
                        tracing::info!(dir = %dir.display(), "设置页切换音乐目录");
                    } else {
                        self.notify("目录不存在，请检查路径");
                    }
                }
                if widgets::button(ui, "打开文件夹", widgets::ButtonKind::Secondary, p, accent)
                {
                    self.open_music_folder();
                }
                if widgets::button(
                    ui,
                    if self.import_open {
                        "收起导入"
                    } else {
                        "导入音乐"
                    },
                    widgets::ButtonKind::Secondary,
                    p,
                    accent,
                ) {
                    self.import_open = !self.import_open;
                    self.import_path.clear();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(theme::rich(
                        format!(
                            "当前 {} 首 · {}",
                            self.tracks.len(),
                            human_duration(self.tracks.iter().map(|track| track.duration).sum())
                        ),
                        10.8,
                        p.text_dim,
                    ));
                });
            });

            ui.add_space(14.0);
            ui.label(theme::rich("导入方式", 11.6, p.text_muted));
            ui.add_space(6.0);
            let gap = 8.0;
            let cell = ((width - 40.0 - gap) / 2.0).max(120.0);
            ui.horizontal(|ui| {
                for mode in [ImportMode::Copy, ImportMode::Link] {
                    let selected = self.import_mode() == mode;
                    let (rect, response) = ui.allocate_exact_size(vec2(cell, 54.0), Sense::click());
                    let bg = if selected {
                        theme::with_opacity(accent, 0.14)
                    } else if response.hovered() {
                        p.card_hover
                    } else {
                        p.card
                    };
                    ui.painter().rect_filled(rect, theme::RADIUS_CTRL, bg);
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            theme::RADIUS_CTRL,
                            egui::Stroke::new(1.2, accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let title = mode.label();
                    let desc = match mode {
                        ImportMode::Copy => "复制进 music，按「艺术家 - 专辑」建文件夹",
                        ImportMode::Link => "不复制，直接引用原来的文件路径",
                    };
                    theme::text_in_bold(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.left() + 12.0, rect.top() + 10.0),
                            vec2(rect.width() - 20.0, 18.0),
                        ),
                        title,
                        12.2,
                        if selected { accent } else { p.text },
                    );
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.left() + 12.0, rect.top() + 29.0),
                            vec2(rect.width() - 20.0, 16.0),
                        ),
                        desc,
                        10.2,
                        p.text_dim,
                    );
                    response.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if response.clicked() {
                        self.set_import_mode(mode);
                    }
                }
            });
            ui.add_space(8.0);
            ui.label(theme::rich(
                "不管哪种方式，在线同步的封面 / 歌词 / 信息都不会写进你原来的音乐文件夹：曲库内的歌跟随专辑文件夹，链接的歌统一存在 data/artwork",
                10.2,
                p.text_dim,
            ));

            if self.import_open {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    egui::Frame::new()
                        .fill(p.bg)
                        .corner_radius(theme::RADIUS_SM)
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.import_path)
                                    .frame(egui::Frame::NONE)
                                    .hint_text(theme::rich(
                                        "音频文件或文件夹路径（也可直接把文件拖进窗口）",
                                        11.2,
                                        p.text_dim,
                                    ))
                                    .desired_width((width - 220.0).max(140.0))
                                    .text_color(p.text)
                                    .align(egui::Align2::LEFT_CENTER),
                            );
                        });
                    ui.add_space(6.0);
                    if widgets::button(ui, "导入", widgets::ButtonKind::Secondary, p, accent) {
                        let path = PathBuf::from(self.import_path.trim());
                        if path.exists() {
                            self.import_paths(&[path]);
                            self.import_open = false;
                        } else {
                            self.notify("先填写有效路径");
                        }
                    }
                });
            }

            // 列表加载方式（UI-116）：无限滚动 / 分页，分页页大小可固定或自适应
            ui.add_space(14.0);
            ui.label(theme::rich("列表加载方式", 11.6, p.text_muted));
            ui.add_space(6.0);
            let mode = crate::paging::ListMode::parse(&self.config.list_mode);
            let selected = if mode == crate::paging::ListMode::Infinite {
                0
            } else {
                1
            };
            if let Some(index) = widgets::segmented(
                ui,
                &[(Icon::List, "无限滚动"), (Icon::Grid, "分页显示")],
                selected,
                120.0,
                p,
                accent,
            ) {
                self.config.list_mode =
                    crate::paging::ListMode::from_index(index).key().to_string();
                self.page_index = 0;
                self.config.save();
            }
            if mode == crate::paging::ListMode::Paged {
                ui.add_space(8.0);
                ui.label(theme::rich("每页条数", 11.2, p.text_dim));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    for (value, text) in [(0usize, "自适应"), (20, "20"), (25, "25"), (30, "30")]
                    {
                        let is_on = self.config.page_size == value;
                        if widgets::button(
                            ui,
                            text,
                            if is_on {
                                widgets::ButtonKind::Primary
                            } else {
                                widgets::ButtonKind::Ghost
                            },
                            p,
                            accent,
                        ) {
                            self.config.page_size = value;
                            self.page_index = 0;
                            self.config.save();
                        }
                    }
                });
                ui.add_space(4.0);
                ui.label(theme::rich(
                    "自适应会按窗口高度在 20~30 首之间自动选择每页条数",
                    10.0,
                    p.text_dim,
                ));
            }
        });
    }

    // ---------------------------------------------------------------- 外观

    fn section_appearance(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "外观",
                "跟随时间会在 19:00 变暗、07:00 变亮，跨过时间点无需重启即生效",
            );
            ui.add_space(12.0);
            let gap = 8.0;
            let cell = ((width - 40.0 - gap * 2.0) / 3.0).max(90.0);
            ui.horizontal(|ui| {
                for mode in ThemeMode::ALL {
                    let selected = self.theme_mode == mode;
                    let (rect, response) = ui.allocate_exact_size(vec2(cell, 66.0), Sense::click());
                    let bg = if selected {
                        theme::with_opacity(accent, 0.14)
                    } else if response.hovered() {
                        p.card_hover
                    } else {
                        p.card
                    };
                    ui.painter().rect_filled(rect, theme::RADIUS_CTRL, bg);
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            theme::RADIUS_CTRL,
                            egui::Stroke::new(1.2, accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let icon = match mode {
                        ThemeMode::Auto => Icon::Clock,
                        ThemeMode::Light => Icon::Sun,
                        ThemeMode::Dark => Icon::Moon,
                    };
                    icons::paint(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(rect.center().x, rect.top() + 24.0),
                            Vec2::splat(20.0),
                        ),
                        icon,
                        if selected { accent } else { p.text_muted },
                    );
                    theme::text_center(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            pos2(rect.left(), rect.bottom() - 26.0),
                            vec2(rect.width(), 18.0),
                        ),
                        mode.label(),
                        11.4,
                        if selected { p.text } else { p.text_muted },
                    );
                    response.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if response.clicked() {
                        self.set_theme(mode);
                    }
                }
            });
            ui.add_space(12.0);
            let scaled = self.config.scale_with_window;
            if switch_row(
                ui,
                "按窗口比例缩放字体",
                "开启后字号与布局随窗口大小等比变化；关闭则始终使用固定字号",
                scaled,
                p,
                accent,
            ) {
                self.config.scale_with_window = !scaled;
                self.config.save();
            }
            ui.add_space(12.0);
            ui.label(theme::rich("强调色", 11.6, p.text_muted));
            ui.add_space(6.0);
            // 6 色强调色（UI-124）：3 列换行网格，窗口再窄也能完整显示。
            let cols = 3usize;
            let gap = 10.0;
            let swatch = ((width - 24.0 - gap * (cols - 1) as f32) / cols as f32).max(78.0);
            let grid_top = ui.cursor().top();
            for (slot, option) in AccentTheme::ALL.iter().enumerate() {
                let col = slot % cols;
                let row = slot / cols;
                let x = ui.min_rect().left() + col as f32 * (swatch + gap);
                let y = grid_top + row as f32 * 50.0;
                let rect = Rect::from_min_size(pos2(x, y), vec2(swatch, 44.0));
                let selected = self.accent == *option;
                let response = ui
                    .interact(rect, ui.scope_id().with(("accent", slot)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let color = option.accent();
                ui.painter().rect_filled(
                    rect,
                    theme::RADIUS_CTRL,
                    if selected {
                        theme::with_opacity(color, 0.16)
                    } else if response.hovered() {
                        p.card_hover
                    } else {
                        p.card
                    },
                );
                if selected {
                    ui.painter().rect_stroke(
                        rect,
                        theme::RADIUS_CTRL,
                        egui::Stroke::new(1.4, color),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter()
                    .circle_filled(pos2(rect.left() + 20.0, rect.center().y), 7.0, color);
                theme::text_in(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(
                        pos2(rect.left() + 34.0, rect.center().y - 9.0),
                        vec2(rect.width() - 42.0, 18.0),
                    ),
                    option.label(),
                    11.4,
                    if selected { p.text } else { p.text_muted },
                );
                if response.clicked() {
                    self.set_accent(*option);
                }
            }
            // 为两行网格预留纵向空间
            ui.allocate_exact_size(vec2(width - 24.0, 100.0), Sense::hover());

            // 自定义背景图（UI-124）
            ui.separator();
            ui.add_space(8.0);
            ui.label(theme::rich("自定义背景图", 11.6, p.text_muted));
            ui.add_space(4.0);
            let has_bg = !self.config.background_image.trim().is_empty();
            ui.add(
                egui::TextEdit::singleline(&mut self.bg_path_edit)
                    .frame(egui::Frame::NONE)
                    .hint_text(theme::rich(
                        "背景图文件路径（png / jpg / webp），留空用默认极光",
                        10.4,
                        p.text_dim,
                    ))
                    .desired_width(f32::INFINITY)
                    .text_color(p.text)
                    .align(egui::Align2::LEFT_CENTER),
            );
            ui.horizontal(|ui| {
                if widgets::button(ui, "应用", widgets::ButtonKind::Secondary, p, accent) {
                    let path = self.bg_path_edit.trim();
                    if path.is_empty() || PathBuf::from(path).is_file() {
                        self.config.background_image = path.to_string();
                        self.config.save();
                        self.notify(if path.is_empty() {
                            "已恢复默认背景"
                        } else {
                            "背景图已更新"
                        });
                    } else {
                        self.notify("图片文件不存在，请检查路径");
                    }
                }
                if has_bg && widgets::button(ui, "移除", widgets::ButtonKind::Ghost, p, accent) {
                    self.bg_path_edit.clear();
                    self.config.background_image.clear();
                    self.config.save();
                    self.notify("已移除背景图");
                }
            });
            let opacity = self.config.background_opacity;
            if let Some(v) = widgets::slider_row(
                ui,
                opacity,
                0.05,
                1.0,
                (width - 40.0).max(160.0),
                p,
                accent,
                false,
            ) {
                self.config.background_opacity = v;
                self.request_config_save();
            }
            ui.label(theme::rich(
                format!("背景图透明度 {}%", (opacity * 100.0).round() as i32),
                9.8,
                p.text_dim,
            ));
        });
        ui.add_space(14.0);

        // 背景极光：独立卡片，选框切换 正常 / 减弱 / 完全关闭。
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "背景极光",
                "播放页与播放条背后的流光；关闭可彻底不绘制极光，减弱则降低亮度与流速省电",
            );
            ui.add_space(12.0);
            let mode = self.aurora_mode();
            let (mode_label, mode_desc) = match mode {
                "off" => ("完全关闭", "整片极光都不绘制，只留纯色背景，最省 GPU"),
                "reduced" => ("减弱", "降低极光亮度与流动速度，减少低配设备渲染压力"),
                _ => ("正常", "极光随播放渐亮、暂停渐灭，保留完整流动感"),
            };
            let options: [(&str, &str); 3] = [
                ("正常", "完整亮度与流速，观感最佳"),
                ("减弱", "亮度与流速降低，省电省 GPU"),
                ("完全关闭", "整片极光都不画，只留纯色背景"),
            ];
            if let Some(index) =
                option_picker(ui, "极光模式", mode_label, mode_desc, &options, p, accent)
            {
                let chosen = match index {
                    0 => "normal",
                    1 => "reduced",
                    _ => "off",
                };
                self.config.aurora_mode = chosen.to_string();
                self.config.reduce_aurora = false;
                self.config.save();
                self.notify(format!("背景极光：{}", options[index].0));
            }
        });
        ui.add_space(14.0);

        // 封面呼吸光圈：独立卡片，选框切换 正常 / 关闭 / RMS / FFT。
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "封面呼吸光圈",
                "专辑封面背后那圈彩色光晕的呼吸方式；点开选框可看每种效果与性能说明",
            );
            ui.add_space(12.0);
            use crate::media::analysis::GlowDriver;
            let current = GlowDriver::parse(&self.config.glow_driver);
            // 显示顺序与驱动值绑定，避免标签与 GlowDriver::ALL 下标错位。
            let drivers = [
                GlowDriver::Normal,
                GlowDriver::Off,
                GlowDriver::Rms,
                GlowDriver::Fft,
            ];
            let options: [(&str, &str); 4] =
                std::array::from_fn(|i| (drivers[i].label(), drivers[i].description()));
            if let Some(index) = option_picker(
                ui,
                "光圈驱动",
                current.label(),
                current.description(),
                &options,
                p,
                accent,
            ) {
                let driver = drivers[index];
                self.set_glow_driver(driver);
                self.notify(format!("光圈：{}", driver.label()));
            }
        });
    }

    // ---------------------------------------------------------------- 播放

    fn section_playback(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "播放",
                "列表循环 / 单曲循环 / 顺序播放（播完队尾即停）/ 随机播放（按热度加权跳转）",
            );
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                for mode in [
                    LoopMode::List,
                    LoopMode::One,
                    LoopMode::Sequential,
                    LoopMode::Shuffle,
                ] {
                    let selected = self.mode == mode;
                    let (rect, response) = ui.allocate_exact_size(vec2(96.0, 34.0), Sense::click());
                    let bg = if selected {
                        theme::with_opacity(accent, 0.14)
                    } else if response.hovered() {
                        p.card_hover
                    } else {
                        p.card
                    };
                    ui.painter().rect_filled(rect, theme::RADIUS_CTRL, bg);
                    if selected {
                        ui.painter().rect_stroke(
                            rect,
                            theme::RADIUS_CTRL,
                            egui::Stroke::new(1.2, accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    widgets::icon_label(
                        ui,
                        rect,
                        mode.icon(),
                        mode.label(),
                        if selected { accent } else { p.text_muted },
                    );
                    response.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if response.clicked() {
                        self.set_mode(mode);
                    }
                }
            });

            ui.add_space(12.0);
            ui.label(theme::rich(
                "随机播放：队列保持列表顺序，按热度加权跳转；常听与冷门各占一半，且不连续重复同一首。",
                11.2,
                p.text_dim,
            ));
            ui.add_space(8.0);
            let mut fade = self.config.fade_playback;
            if switch_row(
                ui,
                "播放 / 暂停淡入淡出",
                "暂停时短淡出、继续播放与切歌时短淡入，减少爆音与突兀停顿",
                fade,
                p,
                accent,
            ) {
                fade = !fade;
                self.config.fade_playback = fade;
                if !fade {
                    self.fade_gain = 1.0;
                    self.fade_target = 1.0;
                    if self.pause_pending {
                        self.pause_pending = false;
                        if let Some(engine) = self.audio.as_mut() {
                            engine.pause();
                        }
                        self.persist_position();
                    }
                    self.apply_output_gain();
                }
                self.config.save();
                self.notify(if fade {
                    "已开启播放淡入淡出"
                } else {
                    "已关闭播放淡入淡出"
                });
            }
            ui.add_space(12.0);
            let mut resume = self.config.resume;
            if switch_row(
                ui,
                "启动时恢复上次播放",
                "记住上次的曲目与进度，启动后停在原处（不自动出声）",
                resume,
                p,
                accent,
            ) {
                resume = !resume;
                self.config.resume = resume;
                self.config.save();
            }
            let collapsed = self.config.nav_collapsed;
            if switch_row(
                ui,
                "收起左侧栏",
                "收起后只显示图标，状态随下次启动保留",
                collapsed,
                p,
                accent,
            ) {
                self.toggle_nav();
            }
        });
    }

    // ---------------------------------------------------------------- 快捷键

    /// 快捷键卡片：应用内作用域，不注册全局热键，改完即时生效。
    fn section_keymap(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "快捷键",
                "点击右侧按键后直接按下新组合键；只在本应用内生效，不会与系统全局快捷键冲突",
            );
            ui.add_space(10.0);
            for action in crate::keymap::Action::ALL {
                let binding = crate::keymap::binding_for(&self.config.keymap, action);
                let binding_display = binding.display();
                let rebinding = self.rebinding == Some(action);
                ui.horizontal(|ui| {
                    let text_w = (ui.available_width() - 150.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(text_w, 32.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.add_space(4.0);
                            ui.label(theme::rich(action.label(), 11.8, p.text));
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = if rebinding {
                            "按下按键… (Esc 取消)"
                        } else {
                            binding_display.as_str()
                        };
                        let btn = widgets::button(
                            ui,
                            label,
                            if rebinding {
                                widgets::ButtonKind::Primary
                            } else {
                                widgets::ButtonKind::Secondary
                            },
                            p,
                            accent,
                        );
                        if btn {
                            self.rebinding = Some(action);
                            self.notify(format!("为「{}」按下新组合键…", action.label()));
                        }
                    });
                });
                ui.add_space(3.0);
            }
            ui.add_space(6.0);
            if widgets::button(ui, "恢复默认快捷键", widgets::ButtonKind::Ghost, p, accent) {
                self.config.keymap = crate::keymap::default_bindings();
                self.rebinding = None;
                self.config.save();
                self.notify("快捷键已恢复默认");
            }
        });
    }

    // ---------------------------------------------------------------- 音效

    /// 播放页的均衡器浮层：右上角关闭，点外部或 Esc 也能收起。
    pub(super) fn draw_eq_popup(&mut self, ctx: &egui::Context) {
        let p = self.p();
        let screen = ctx.viewport_rect();
        let width = 560.0_f32.min(screen.width() - 40.0);
        let anim = ctx.animate_bool_with_time(Id::unique("eq_popup_anim"), true, 0.18);
        // 贴近播放栏：浮层下沿停在播放栏上方，右边缘与窗口留 26px；展开时轻微上滑淡入
        let area = egui::Area::new(Id::unique("eq_popup"))
            .order(egui::Order::Foreground)
            .anchor(
                egui::Align2::RIGHT_BOTTOM,
                vec2(-26.0, -(PLAYER_H + 12.0) + (1.0 - anim) * 14.0),
            )
            .show(ctx, |ui| {
                ui.set_opacity(anim.clamp(0.0, 1.0));
                ui.set_width(width);
                self.draw_eq_panel(ui, width);
                // 关闭按钮浮在卡片内部右上角：不再单独占一行跑到窗口外面去。
                let close = Rect::from_center_size(
                    pos2(ui.min_rect().right() - 20.0, ui.min_rect().top() + 20.0),
                    Vec2::splat(24.0),
                );
                let response = ui
                    .interact(close, Id::unique("eq_close"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("关闭均衡器");
                if response.hovered() {
                    ui.painter()
                        .rect_filled(close, theme::RADIUS_SM, p.hover_wash());
                }
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(close.center(), Vec2::splat(14.0)),
                    Icon::Close,
                    if response.hovered() {
                        p.text
                    } else {
                        p.text_muted
                    },
                );
                if response.clicked() {
                    self.eq_open = false;
                }
            });
        self.eq_rect = Some(area.response.rect);
    }

    pub(super) fn draw_eq_panel(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "音效与均衡器",
                "音效（DSP 预设）与均衡器（十段）互斥，切换自动关闭另一侧；实时生效，不改动音频文件",
            );
            ui.add_space(10.0);

            // 双 Tab：音效 / 均衡器，二者互斥。
            let tab_w = (width - 42.0) / 2.0;
            ui.horizontal(|ui| {
                for (label, is_eq) in [("音效", false), ("均衡器", true)] {
                    let selected = self.eq_tab_eq == is_eq;
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(tab_w, 30.0), Sense::click());
                    let bg = if selected {
                        theme::with_opacity(accent, 0.15)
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
                        12.0,
                        if selected { accent } else { p.text_muted },
                    );
                    response.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if response.clicked() {
                        self.set_eq_tab(is_eq);
                    }
                }
            });
            ui.add_space(12.0);

            if !self.eq_tab_eq {
                // ---------- 音效 Tab：DSP 预设（非拉 EQ），附效果说明 ----------
                let active_fx = self.eq.fx;
                let cols = 3;
                let gap = 8.0;
                let cell_w = (width - 40.0 - gap * (cols as f32 - 1.0)) / cols as f32;
                for row in FxPreset::ALL.chunks(cols) {
                    ui.horizontal(|ui| {
                        for preset in row {
                            let selected = self.eq.dsp_mode == DspMode::Fx
                                && active_fx == *preset
                                && preset != &FxPreset::OFF;
                            let is_off = preset == &FxPreset::OFF;
                            let shown_off = self.eq.dsp_mode != DspMode::Fx && is_off;
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(cell_w, 34.0), Sense::click());
                            let bg = if selected || shown_off {
                                theme::with_opacity(accent, 0.15)
                            } else if response.hovered() {
                                p.card_hover
                            } else {
                                p.card
                            };
                            ui.painter().rect_filled(rect, theme::RADIUS_SM, bg);
                            if selected || shown_off {
                                ui.painter().rect_stroke(
                                    rect,
                                    theme::RADIUS_SM,
                                    egui::Stroke::new(1.0, accent),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            theme::text_center(
                                ui.painter(),
                                ui,
                                rect,
                                preset.label,
                                11.0,
                                if selected || shown_off {
                                    accent
                                } else {
                                    p.text
                                },
                            );
                            response.clone().on_hover_cursor(CursorIcon::PointingHand);
                            if response.clicked() {
                                self.set_fx_preset(*preset);
                            }
                        }
                    });
                    ui.add_space(gap);
                }

                // 当前预设说明：让用户知道这个音效到底做了什么。
                ui.add_space(6.0);
                let desc = if self.eq.dsp_mode == DspMode::Fx {
                    active_fx.description
                } else {
                    FxPreset::OFF.description
                };
                ui.label(theme::rich(desc, 10.4, p.text_dim));

                ui.add_space(10.0);
                let mut auto_gain = self.eq.auto_gain;
                if switch_row(
                    ui,
                    "自动增益补偿",
                    "按净增益反向补偿前置增益，叠加音效后也不削波、不爆音",
                    auto_gain,
                    p,
                    accent,
                ) {
                    auto_gain = !auto_gain;
                    self.eq.auto_gain = auto_gain;
                    self.eq.version += 1;
                    self.push_eq();
                }
                ui.add_space(6.0);
                ui.label(theme::rich(
                    "导入自定义预设：把 Equalizer APO 的 .apo 文件拖入窗口即可（自动映射为十段曲线）",
                    10.0,
                    p.text_dim,
                ));
                return;
            }

            // ---------- 均衡器 Tab：十段 EQ + 附加音效 + 防爆音 ----------
            let mut enabled = self.eq.enabled;
            if switch_row(
                ui,
                "启用均衡器",
                "关闭后所有频段直通，效果等同原声",
                enabled,
                p,
                accent,
            ) {
                enabled = !enabled;
                if enabled {
                    self.eq.switch_to_eq();
                } else {
                    self.eq.switch_off();
                    self.eq_tab_eq = true;
                }
                self.push_eq();
            }

            ui.add_space(12.0);
            let active = self.eq.preset;
            let preset_cols = 6;
            let preset_gap = 6.0;
            let preset_w =
                (width - 40.0 - preset_gap * (preset_cols as f32 - 1.0)) / preset_cols as f32;
            for row in Preset::ALL.chunks(preset_cols) {
                ui.horizontal(|ui| {
                    for preset in row {
                        let selected =
                            active == *preset && self.eq.enabled && self.eq.dsp_mode == DspMode::Eq;
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(preset_w, 28.0), Sense::click());
                        let bg = if selected {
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
                            preset.label(),
                            11.0,
                            if selected { accent } else { p.text_muted },
                        );
                        response.clone().on_hover_cursor(CursorIcon::PointingHand);
                        if response.clicked() {
                            self.set_eq_preset(*preset);
                        }
                    }
                });
                ui.add_space(preset_gap);
            }

            ui.add_space(14.0);
            // 十段滑杆：两列排布，标签 + 数值
            let column_w = (width - 40.0 - 18.0) / 2.0;
            let mut changed = false;
            for row in 0..5 {
                ui.horizontal(|ui| {
                    for column in 0..2 {
                        let band = row + column * 5;
                        let gain = self.eq.gains[band];
                        let label = if BANDS[band] >= 1000.0 {
                            format!("{:.0}k", BANDS[band] / 1000.0)
                        } else {
                            format!("{:.0}", BANDS[band])
                        };
                        let block = ui.allocate_ui_with_layout(
                            vec2(column_w, 26.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                theme::text_in(
                                    ui.painter(),
                                    ui,
                                    Rect::from_min_size(ui.cursor().min, vec2(34.0, 20.0)),
                                    &label,
                                    10.2,
                                    p.text_dim,
                                );
                                ui.add_space(34.0);
                                let slider_w = (column_w - 86.0).max(60.0);
                                let value = widgets::slider_row(
                                    ui, gain, -12.0, 12.0, slider_w, p, accent, true,
                                );
                                theme::text_in(
                                    ui.painter(),
                                    ui,
                                    Rect::from_min_size(ui.cursor().min, vec2(46.0, 20.0)),
                                    &format!("{gain:+.1}"),
                                    10.0,
                                    if gain.abs() > 0.1 { accent } else { p.text_dim },
                                );
                                ui.add_space(46.0);
                                value
                            },
                        );
                        if let Some(value) = block.inner {
                            self.eq.set_band(band, value);
                            changed = true;
                        }
                    }
                });
                ui.add_space(2.0);
            }
            if changed {
                if let Some(engine) = self.audio.as_mut() {
                    engine.set_eq(&self.eq);
                }
                if ui.ctx().input(|i| i.pointer.any_released()) {
                    self.push_eq();
                }
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::rich("前置增益", 10.4, p.text_dim));
                let gain = self.eq.preamp;
                if let Some(value) =
                    widgets::slider_row(ui, gain, -12.0, 12.0, 180.0, p, accent, true)
                {
                    self.eq.set_preamp(value);
                    if let Some(engine) = self.audio.as_mut() {
                        engine.set_eq(&self.eq);
                    }
                    if ui.ctx().input(|i| i.pointer.any_released()) {
                        self.push_eq();
                    }
                }
                ui.label(theme::rich(
                    format!("{:+.1} dB", self.eq.preamp),
                    10.2,
                    p.text_dim,
                ));
                ui.add_space(8.0);
                if widgets::button(ui, "重置", widgets::ButtonKind::Ghost, p, accent) {
                    self.eq.gains = [0.0; 10];
                    self.eq.preamp = 0.0;
                    self.eq.bass_boost = 0.0;
                    self.eq.reverb = 0.0;
                    self.eq.stereo_width = 0.0;
                    self.eq.preset = Preset::Flat;
                    self.eq.version += 1;
                    self.push_eq();
                    self.notify("均衡器已重置为原声");
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(theme::rich("附加音效", 11.0, p.text_muted));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(theme::rich("低音增强", 10.4, p.text_dim));
                let boost = self.eq.bass_boost;
                if let Some(value) =
                    widgets::slider_row(ui, boost, 0.0, 12.0, 180.0, p, accent, true)
                {
                    self.eq.set_bass_boost(value);
                    if let Some(engine) = self.audio.as_mut() {
                        engine.set_eq(&self.eq);
                    }
                    if ui.ctx().input(|i| i.pointer.any_released()) {
                        self.push_eq();
                    }
                }
                ui.label(theme::rich(
                    format!("{:+.1} dB", self.eq.bass_boost),
                    10.2,
                    p.text_dim,
                ));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(theme::rich("混响    ", 10.4, p.text_dim));
                let mix = self.eq.reverb;
                if let Some(value) = widgets::slider_row(ui, mix, 0.0, 1.0, 180.0, p, accent, true)
                {
                    self.eq.set_reverb(value);
                    if let Some(engine) = self.audio.as_mut() {
                        engine.set_eq(&self.eq);
                    }
                    if ui.ctx().input(|i| i.pointer.any_released()) {
                        self.push_eq();
                    }
                }
                ui.label(theme::rich(
                    format!("{:.0}%", self.eq.reverb * 100.0),
                    10.2,
                    p.text_dim,
                ));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(theme::rich("声场展宽", 10.4, p.text_dim));
                let width = self.eq.stereo_width;
                if let Some(value) =
                    widgets::slider_row(ui, width, 0.0, 1.0, 180.0, p, accent, true)
                {
                    self.eq.set_stereo_width(value);
                    if let Some(engine) = self.audio.as_mut() {
                        engine.set_eq(&self.eq);
                    }
                    if ui.ctx().input(|i| i.pointer.any_released()) {
                        self.push_eq();
                    }
                }
                ui.label(theme::rich(
                    format!("{:.0}%", self.eq.stereo_width * 100.0),
                    10.2,
                    p.text_dim,
                ));
            });
            ui.add_space(8.0);
            let mut auto_gain = self.eq.auto_gain;
            if switch_row(
                ui,
                "自动增益补偿",
                "按净增益反向补偿前置增益，配合软限幅防止放大后削波爆音",
                auto_gain,
                p,
                accent,
            ) {
                auto_gain = !auto_gain;
                self.eq.auto_gain = auto_gain;
                self.eq.version += 1;
                self.push_eq();
            }
        });
    }

    // ---------------------------------------------------------------- 在线匹配

    fn section_online(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "在线匹配",
                "整库匹配：选一个来源，逐首补全封面与带时间轴的歌词；只写应用自己的存储，不改音频标签",
            );
            ui.add_space(10.0);
            let mut online = self.config.online;
            if switch_row(
                ui,
                "允许联网",
                "关闭后所有匹配按钮都不会发起网络请求",
                online,
                p,
                accent,
            ) {
                online = !online;
                self.config.online = online;
                self.config.save();
            }

            ui.add_space(12.0);
            let busy = self.online.is_some();
            ui.horizontal(|ui| {
                let enabled = self.config.online && !busy;
                if !enabled {
                    ui.add_enabled_ui(false, |ui| {
                        let _ = widgets::button(
                            ui,
                            "一键整库匹配",
                            widgets::ButtonKind::Secondary,
                            p,
                            accent,
                        );
                    });
                } else if widgets::button(
                    ui,
                    "一键整库匹配",
                    widgets::ButtonKind::Secondary,
                    p,
                    accent,
                ) {
                    self.match_source_picker = true;
                    self.match_source_guard = true;
                }
                if busy && widgets::button(ui, "中止", widgets::ButtonKind::Ghost, p, accent) {
                    self.cancel_batch();
                }
            });

            ui.add_space(10.0);
            let status = self
                .online_status
                .clone()
                .unwrap_or_else(|| "就绪".to_string());
            ui.label(theme::rich(status, 10.8, p.text_dim));
            ui.add_space(8.0);
            let (cached_lyrics, mappings) = crate::online::cache_summary();
            ui.add_space(8.0);
            ui.label(theme::rich(
                format!(
                    "持久缓存：{cached_lyrics} 条歌词 / {mappings} 条人工映射（匹配窗口里可标记纯音乐或清除记忆）"
                ),
                10.2,
                p.text_dim,
            ));
            if widgets::button(ui, "清空匹配缓存", widgets::ButtonKind::Ghost, p, accent) {
                crate::online::clear_cache();
                self.notify("匹配缓存与人工映射已清空");
            }
            ui.add_space(8.0);
            ui.label(theme::rich(
                "提示：整库匹配会自动跳过已配好封面和歌词的曲目；右键任意曲目可单独匹配",
                10.2,
                p.text_dim,
            ));
        });
    }

    // ---------------------------------------------------------------- 存储与缓存（UI-117 / 批次 5）

    /// 缓存页：真实占用、容量上限、分类明细、打开/改目录、LRU 与一键清理。
    fn section_cache(&mut self, ui: &mut egui::Ui, width: f32) {
        use crate::cache::{self, CacheKind};
        let p = self.p();
        let accent = self.accent();

        // ---- 先收集数据，避免绘制闭包里与 self 的可变借用冲突 ----
        let derived = cache::root();
        let legacy_data = paths::data_dir();
        let artwork = legacy_data.join("artwork");
        let match_cache = legacy_data.join("match_cache.toml");

        let mut rows = cache::merge_usage(&[
            cache::scan_disk(&artwork, &match_cache),
            cache::scan_derived(&derived),
        ]);

        let now = Store::now_secs();
        let stale_cutoff = crate::heat::window_start(now);
        let stale_recent = self
            .store
            .recent
            .iter()
            .filter(|entry| {
                let exists = std::path::Path::new(entry.as_str()).is_file();
                let old = self
                    .store
                    .history
                    .get(entry.as_str())
                    .and_then(|events| events.last())
                    .is_some_and(|event| event.at < stale_cutoff);
                !exists || old
            })
            .count();
        let dead_links = self
            .store
            .linked
            .iter()
            .filter(|entry| !std::path::Path::new(entry.as_str()).is_file())
            .count();
        let override_count = self.store.overrides.len();
        for row in &mut rows {
            match row.kind {
                CacheKind::StaleRecent => row.files = stale_recent,
                CacheKind::InvalidData => row.files = dead_links,
                CacheKind::Metadata => row.files += override_count,
                _ => {}
            }
        }

        let total_bytes: u64 = rows
            .iter()
            .filter(|row| row.kind.on_disk())
            .map(|row| row.bytes)
            .sum();
        let limit_bytes = self.config.cache_limit_mb.saturating_mul(1024 * 1024);
        let over_limit = total_bytes > limit_bytes;
        let ratio = if limit_bytes == 0 {
            0.0
        } else {
            total_bytes as f32 / limit_bytes as f32
        };
        let derived_bytes = cache::derived_bytes(&derived);

        // ---- 卡片 1：缓存目录 + 容量概览 ----
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "缓存目录与容量",
                "派生缓存（歌词解析 / 三档封面 / 推荐 / 随机权重）可单独改目录；历史 data 里的封面、歌词与资料不迁移",
            );
            ui.add_space(12.0);

            // 当前派生缓存根
            ui.label(theme::rich("当前缓存目录", 11.2, p.text_muted));
            egui::Frame::new()
                .fill(p.bg)
                .corner_radius(theme::RADIUS_SM)
                .inner_margin(egui::Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.label(theme::rich(
                        derived.to_string_lossy().into_owned(),
                        10.4,
                        p.text,
                    ));
                });
            ui.add_space(8.0);

            // 目录编辑 + 应用 / 打开
            let mut dir_edit = self.cache_dir_edit.clone();
            egui::Frame::new()
                .fill(p.bg)
                .corner_radius(theme::RADIUS_SM)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut dir_edit)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .hint_text("留空 = 应用内 data/cache")
                            .text_color(p.text),
                    );
                });
            self.cache_dir_edit = dir_edit;
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, "应用新目录", widgets::ButtonKind::Primary, p, accent) {
                    self.apply_cache_dir();
                }
                if widgets::button(ui, "打开目录", widgets::ButtonKind::Secondary, p, accent) {
                    self.open_folder(&derived);
                }
                ui.label(theme::rich(
                    "改目录不影响历史 data，新缓存写入新目录",
                    9.6,
                    p.text_dim,
                ));
            });
            ui.add_space(12.0);

            // 容量概览：占用条 + 上限输入
            ui.horizontal(|ui| {
                ui.label(theme::bold_text("总占用", 12.0, p.text));
                ui.label(theme::rich(
                    format!(
                        "{} / {}（派生缓存 {}）",
                        cache::human_bytes(total_bytes),
                        cache::human_bytes(limit_bytes),
                        cache::human_bytes(derived_bytes)
                    ),
                    10.6,
                    p.text_dim,
                ));
            });
            ui.add_space(6.0);
            let bar = ui
                .allocate_exact_size(vec2(width - 24.0, 10.0), Sense::hover())
                .0;
            ui.painter().rect_filled(bar, 5.0, p.card_active);
            let fill = ratio.clamp(0.0, 1.0);
            if fill > 0.0 {
                let color = if over_limit {
                    Color32::from_rgb(230, 90, 90)
                } else {
                    accent
                };
                ui.painter().rect_filled(
                    Rect::from_min_size(bar.min, vec2(bar.width() * fill, bar.height())),
                    5.0,
                    color,
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(theme::rich("容量上限（MB）", 10.6, p.text_muted));
                let mut limit_edit = self.cache_limit_edit.clone();
                ui.add(
                    egui::TextEdit::singleline(&mut limit_edit)
                        .desired_width(70.0)
                        .text_color(p.text),
                );
                self.cache_limit_edit = limit_edit;
                if widgets::button(ui, "应用", widgets::ButtonKind::Ghost, p, accent) {
                    self.apply_cache_limit();
                }
                if over_limit {
                    ui.label(
                        theme::rich("已超限，建议按类别 LRU 清理", 10.0, p.text_dim)
                            .color(Color32::from_rgb(230, 90, 90)),
                    );
                }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let lru_confirm = self.cache_lru_confirm;
                if widgets::button(
                    ui,
                    if lru_confirm {
                        "确认按 LRU 清理?"
                    } else {
                        "超限自动清理"
                    },
                    if lru_confirm {
                        widgets::ButtonKind::Primary
                    } else {
                        widgets::ButtonKind::Secondary
                    },
                    p,
                    accent,
                ) {
                    if lru_confirm {
                        self.execute_cache_lru();
                        self.cache_lru_confirm = false;
                    } else if over_limit {
                        self.cache_lru_confirm = true;
                    } else {
                        self.notify("未超过容量上限，无需清理");
                    }
                }
                let clear_confirm = self.cache_clear_all_confirm;
                if widgets::button(
                    ui,
                    if clear_confirm {
                        "确认清空全部?"
                    } else {
                        "一键清空缓存"
                    },
                    if clear_confirm {
                        widgets::ButtonKind::Primary
                    } else {
                        widgets::ButtonKind::Ghost
                    },
                    p,
                    accent,
                ) {
                    if clear_confirm {
                        self.execute_cache_clear_all();
                        self.cache_clear_all_confirm = false;
                    } else {
                        self.cache_clear_all_confirm = true;
                    }
                }
            });
        });
        ui.add_space(12.0);

        // ---- 卡片 2：分类明细 ----
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "缓存明细",
                "逐类查看占用与影响；清理只删可重建的缓存，不影响曲库与原始音乐文件",
            );
            ui.add_space(12.0);

            for row in &rows {
                let kind = row.kind;
                let confirming = self.cache_confirm == Some(kind);
                let row_h = 66.0;
                let (rect, _) = ui.allocate_exact_size(vec2(width - 24.0, row_h), Sense::hover());
                ui.painter()
                    .rect_filled(rect, theme::RADIUS_CTRL, p.card_active);
                let text_w = rect.width() - 108.0;

                theme::text_in_bold(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.top() + 7.0),
                        vec2(text_w, 18.0),
                    ),
                    kind.label(),
                    12.0,
                    p.text,
                );
                theme::text_in(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.top() + 25.0),
                        vec2(text_w, 15.0),
                    ),
                    kind.description(),
                    9.4,
                    p.text_dim,
                );
                let size_text = if row.bytes > 0 {
                    format!(
                        "{} · {} 项 · {}",
                        kind.impact(),
                        row.files,
                        cache::human_bytes(row.bytes)
                    )
                } else {
                    format!("{} · {} 项", kind.impact(), row.files)
                };
                theme::text_in(
                    ui.painter(),
                    ui,
                    Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.top() + 43.0),
                        vec2(text_w, 16.0),
                    ),
                    &size_text,
                    9.0,
                    p.text_muted,
                );

                // 占比条：磁盘类缓存按总量显示各自占比
                if row.bytes > 0 && total_bytes > 0 {
                    let share = row.bytes as f32 / total_bytes as f32;
                    let mini = Rect::from_min_size(
                        pos2(rect.left() + 12.0, rect.bottom() - 4.0),
                        vec2((rect.width() - 24.0) * share, 2.0),
                    );
                    ui.painter().rect_filled(mini, 1.0, accent);
                }

                let btn_rect = Rect::from_center_size(
                    pos2(rect.right() - 52.0, rect.center().y),
                    vec2(84.0, 28.0),
                );
                let btn = ui
                    .interact(
                        btn_rect,
                        ui.scope_id().with(("cache_clean", kind as usize)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                ui.painter().rect_filled(
                    btn_rect,
                    theme::RADIUS_CTRL,
                    if confirming {
                        theme::with_opacity(accent, 0.22)
                    } else {
                        p.card
                    },
                );
                if confirming {
                    ui.painter().rect_stroke(
                        btn_rect,
                        theme::RADIUS_CTRL,
                        egui::Stroke::new(1.0, accent),
                        egui::StrokeKind::Inside,
                    );
                }
                theme::text_in(
                    ui.painter(),
                    ui,
                    btn_rect,
                    if confirming {
                        "确认清理?"
                    } else {
                        "清理"
                    },
                    10.8,
                    if confirming || row.files == 0 {
                        accent
                    } else {
                        p.text
                    },
                );
                if btn.clicked() {
                    if confirming {
                        self.execute_cache_clean(kind);
                        self.cache_confirm = None;
                    } else if row.files > 0 {
                        self.cache_confirm = Some(kind);
                    }
                }
            }
        });
    }

    /// 应用缓存目录：只改配置并指向新位置，不迁移历史 data。
    fn apply_cache_dir(&mut self) {
        use crate::cache;
        let raw = self.cache_dir_edit.trim().to_string();
        let root = if raw.is_empty() {
            crate::paths::default_cache_dir()
        } else {
            let path = std::path::PathBuf::from(&raw);
            if path.is_absolute() {
                path
            } else {
                crate::paths::app_root().join(path)
            }
        };
        if std::fs::create_dir_all(&root).is_err() {
            self.notify("无法创建缓存目录，请检查路径与权限");
            return;
        }
        self.config.cache_dir = raw;
        self.config.save();
        cache::set_root(&root);
        self.covers = crate::cover::CoverCache::new();
        self.notify(format!("缓存目录已改为 {}", root.display()));
        tracing::info!(dir = %root.display(), "切换派生缓存目录");
    }

    /// 应用容量上限（MB）。
    fn apply_cache_limit(&mut self) {
        let mb = self
            .cache_limit_edit
            .trim()
            .parse::<u64>()
            .unwrap_or(self.config.cache_limit_mb);
        if mb == 0 {
            self.notify("容量上限至少为 1 MB");
            self.cache_limit_edit = self.config.cache_limit_mb.to_string();
            return;
        }
        self.config.cache_limit_mb = mb;
        self.config.save();
        self.cache_limit_edit = mb.to_string();
        self.notify(format!("缓存上限已设为 {mb} MB"));
    }

    /// 超限后按类别 LRU 淘汰最旧的派生缓存。
    fn execute_cache_lru(&mut self) {
        use crate::cache;
        let root = cache::root();
        let limit = self.config.cache_limit_mb.saturating_mul(1024 * 1024);
        let (count, bytes) = cache::enforce_limit(&root, limit);
        self.notify(format!(
            "按类别 LRU 清理：{count} 项，回收 {}",
            cache::human_bytes(bytes)
        ));
        tracing::info!(count, bytes, "派生缓存按类别 LRU 清理完成");
    }

    /// 一键清空全部缓存（历史 + 派生），保留目录骨架与曲库资料。
    fn execute_cache_clear_all(&mut self) {
        use crate::cache;
        let derived = cache::root();
        let legacy_data = paths::data_dir();
        let artwork = legacy_data.join("artwork");
        let match_cache = legacy_data.join("match_cache.toml");

        let (n1, b1) = cache::clear_derived(&derived);
        let (n2, b2) = cache::clean_cover_art(&artwork, &derived);
        let (n3, b3) = cache::clean_matched_lyrics(&artwork, &match_cache, &derived);
        let (n4, b4) = cache::clean_metadata_files(&artwork);
        let count = n1 + n2 + n3 + n4;
        let bytes = b1 + b2 + b3 + b4;

        let now = Store::now_secs();
        let cutoff = crate::heat::window_start(now);
        self.store.recent.retain(|entry| {
            let exists = std::path::Path::new(entry.as_str()).is_file();
            let old = self
                .store
                .history
                .get(entry.as_str())
                .and_then(|events| events.last())
                .is_some_and(|event| event.at < cutoff);
            exists && !old
        });
        let _ = self.store.prune_dead_links();
        self.store.overrides.clear();
        self.store.recommend_cache.day.clear();
        self.store.save();

        online::clear_cache();
        self.covers = crate::cover::CoverCache::new();
        self.jump_weights.clear();
        self.jump_since_recalc = 0;
        self.notify(format!(
            "已清空全部缓存：{count} 项，回收 {}",
            cache::human_bytes(bytes)
        ));
        tracing::info!(count, bytes, "一键清空缓存完成");
    }

    /// 执行一类缓存清理，完成后落盘资料并提示回收量。
    fn execute_cache_clean(&mut self, kind: crate::cache::CacheKind) {
        use crate::cache;
        let legacy_data = paths::data_dir();
        let artwork = legacy_data.join("artwork");
        let match_cache = legacy_data.join("match_cache.toml");
        let derived = cache::root();
        let (count, bytes): (usize, u64) = match kind {
            cache::CacheKind::StaleRecent => {
                let now = Store::now_secs();
                let cutoff = crate::heat::window_start(now);
                let before = self.store.recent.len();
                self.store.recent.retain(|entry| {
                    let exists = std::path::Path::new(entry.as_str()).is_file();
                    let old = self
                        .store
                        .history
                        .get(entry.as_str())
                        .and_then(|events| events.last())
                        .is_some_and(|event| event.at < cutoff);
                    exists && !old
                });
                (before - self.store.recent.len(), 0)
            }
            cache::CacheKind::Metadata => {
                let (n, b) = cache::clean_metadata_files(&artwork);
                let overrides = self.store.overrides.len();
                self.store.overrides.clear();
                (n + overrides, b)
            }
            cache::CacheKind::CoverArt => {
                let (n, b) = cache::clean_cover_art(&artwork, &derived);
                self.covers = crate::cover::CoverCache::new();
                (n, b)
            }
            cache::CacheKind::MatchedLyrics => {
                let (n, b) = cache::clean_matched_lyrics(&artwork, &match_cache, &derived);
                online::clear_cache();
                (n, b)
            }
            cache::CacheKind::InvalidData => {
                let dead = self.store.prune_dead_links();
                let orphans = cache::prune_empty_dirs(&artwork);
                (dead + orphans, 0)
            }
            cache::CacheKind::Recommend => {
                let (n, b) = cache::clean_snapshot(&cache::recommend_path(&derived));
                self.store.recommend_cache.day.clear();
                (n + 1, b)
            }
            cache::CacheKind::ShuffleWeights => {
                let (n, b) = cache::clean_snapshot(&cache::shuffle_path(&derived));
                self.jump_weights.clear();
                self.jump_since_recalc = 0;
                (n, b)
            }
        };
        self.store.save();
        let reclaimed = if bytes > 0 {
            format!("，回收 {}", cache::human_bytes(bytes))
        } else {
            String::new()
        };
        self.notify(format!("已清理{}：{count} 项{reclaimed}", kind.label()));
        tracing::info!(kind = kind.label(), count, bytes, "缓存清理完成");
    }

    fn section_about(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(ui, p, "关于", "");
            ui.add_space(10.0);
            ui.label(theme::rich(
                format!("{APP_TITLE} · 本地音乐播放器 {VERSION}"),
                13.0,
                p.text,
            ));
            ui.label(theme::rich(
                "Rust · egui/eframe · rodio · lofty · 图标与动效全部自绘；内置 Noto Sans SC（SIL OFL 1.1）",
                11.0,
                p.text_muted,
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.hyperlink_to(
                    theme::rich("GitHub 仓库", 11.0, accent).underline(),
                    "https://github.com/zys747526271/RustMusicPlayer",
                );
                ui.label(theme::rich("· MIT OR Apache-2.0 开源", 10.2, p.text_dim));
            });
            ui.add_space(12.0);

            // 目录项改为「打开文件夹」动作按钮（UI-125）
            ui.label(theme::rich("目录", 11.6, p.text_muted));
            ui.add_space(4.0);
            for (label, dir) in [
                ("数据目录", paths::data_dir()),
                ("同步资产", paths::artwork_dir()),
                ("日志目录", logging_dir()),
            ] {
                ui.horizontal(|ui| {
                    let text_w = (ui.available_width() - 96.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(text_w, 26.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.label(theme::rich(label, 10.8, p.text));
                            ui.label(theme::rich(dir.display().to_string(), 9.4, p.text_dim));
                        },
                    );
                    if widgets::button(ui, "打开", widgets::ButtonKind::Ghost, p, accent) {
                        self.open_folder(&dir);
                    }
                });
                ui.add_space(3.0);
            }
        });
    }
}

/// 设置卡片小标题
pub(super) fn card_heading(ui: &mut egui::Ui, p: Palette, title: &str, desc: &str) {
    ui.label(theme::bold_text(title, 13.5, p.text));
    if !desc.is_empty() {
        ui.add_space(2.0);
        ui.label(theme::rich(desc, 10.9, p.text_dim));
    }
}

/// 开关行：左侧标题与说明，右侧开关。返回是否点击。
fn switch_row(
    ui: &mut egui::Ui,
    title: &str,
    desc: &str,
    value: bool,
    p: Palette,
    accent: Color32,
) -> bool {
    let mut toggled = false;
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - 58.0).max(120.0);
        ui.allocate_ui_with_layout(vec2(text_w, 38.0), Layout::top_down(Align::Min), |ui| {
            ui.add_space(1.0);
            ui.label(theme::rich(title, 12.3, p.text));
            if !desc.is_empty() {
                ui.label(theme::rich(desc, 10.4, p.text_dim));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::switch(ui, value, p, accent) {
                toggled = true;
            }
        });
    });
    ui.add_space(4.0);
    toggled
}

/// 弹出式选框：左侧标题 + 当前值，点击当前值弹出选项（每项带说明），返回选中序号。
/// 用于「封面光圈」「背景极光」这类多选项，点开像右键菜单，不占用整页高度。
fn option_picker(
    ui: &mut egui::Ui,
    title: &str,
    current_label: &str,
    current_desc: &str,
    options: &[(&str, &str)],
    p: Palette,
    accent: Color32,
) -> Option<usize> {
    let mut picked = None;
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - 176.0).max(120.0);
        ui.allocate_ui_with_layout(vec2(text_w, 40.0), Layout::top_down(Align::Min), |ui| {
            ui.add_space(1.0);
            ui.label(theme::rich(title, 12.3, p.text));
            ui.label(theme::rich(current_desc, 10.4, p.text_dim));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // 用 egui 原生 menu_button：点击即弹出选项菜单，点外部自动关闭。
            // 每项两行（标题 + 说明），选中项高亮，点选后回传序号。
            let response = ui.menu_button(current_label, |ui| {
                ui.set_min_width(248.0);
                for (index, (opt_label, opt_desc)) in options.iter().enumerate() {
                    let selected = opt_label == &current_label;
                    let (rect, rsp) = ui.allocate_exact_size(
                        vec2(ui.available_width().max(180.0), 44.0),
                        Sense::click(),
                    );
                    ui.painter().rect_filled(
                        rect,
                        theme::RADIUS_SM,
                        if selected {
                            theme::with_opacity(accent, 0.14)
                        } else if rsp.hovered() {
                            p.card_hover
                        } else {
                            Color32::TRANSPARENT
                        },
                    );
                    ui.painter().circle_filled(
                        pos2(rect.left() + 13.0, rect.top() + 15.0),
                        4.0,
                        if selected { accent } else { p.text_dim },
                    );
                    theme::text_in_bold(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            rect.min + vec2(24.0, 3.0),
                            vec2(rect.width() - 30.0, 18.0),
                        ),
                        opt_label,
                        11.6,
                        if selected { accent } else { p.text },
                    );
                    theme::text_in(
                        ui.painter(),
                        ui,
                        Rect::from_min_size(
                            rect.min + vec2(24.0, 22.0),
                            vec2(rect.width() - 30.0, 18.0),
                        ),
                        opt_desc,
                        9.6,
                        p.text_dim,
                    );
                    rsp.clone().on_hover_cursor(CursorIcon::PointingHand);
                    if rsp.clicked() {
                        picked = Some(index);
                        ui.close();
                    }
                }
            });
            response
                .response
                .clone()
                .on_hover_cursor(CursorIcon::PointingHand);
        });
    });
    ui.add_space(6.0);
    picked
}
