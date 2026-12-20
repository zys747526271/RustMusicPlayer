//! 底部浮动播放条。
//!
//! - 背景：播放中用当前封面的取色做缓慢漂移的极光，暂停时渐渐熄灭、继续播放再渐渐亮起。
//! - 左侧信息块：悬停封面显示向上箭头；平时显示当前歌词（LRC 会按行内进度逐字染色并跟随滚动），
//!   没有歌词时退化为歌名跑马灯。点击封面进入全屏播放页，封面同时飞成舞台大封面。
//! - 中部：喜欢 / 模式 / 上一曲 / 播放 / 下一曲，进度条与时间同排。
//! - 右侧：静音（紧贴音量条左边）/ 音量条 / 播放队列（队列是浮层，不再跳播放页，也没有设置按钮）。

use super::*;
use crate::widgets;

/// 播放栏三段布局，主页播放条与播放页底部控制栏共用。
///
/// 关键：播放圆与进度条以「整条栏的真实中心」为轴，而不是中段矩形的中心。
/// 左信息块宽 190~340、右工具块宽 66~216，两者并不等宽；用中段中心会让
/// 播放圆和进度条整体右移，看起来始终不居中。
pub(super) struct BarLayout {
    pub left: Rect,
    pub center: Rect,
    pub right: Rect,
    /// 播放圆 / 进度条共用的水平中心
    pub center_x: f32,
    /// 上一曲 / 下一曲相对中心的偏移
    pub side: f32,
    /// 喜欢按钮的 x（中段靠左）
    pub heart_x: f32,
    /// 窄窗口下放不下「喜欢 + 模式」时隐藏模式，避免两个图标叠在一起
    pub show_mode: bool,
    /// 进度条轨道宽度；两侧时间标签对称分布
    pub track_w: f32,
}

pub(super) fn bar_layout(rect: Rect) -> BarLayout {
    let inner_left = rect.left() + 14.0;
    let inner_right = rect.right() - 14.0;
    let width = (inner_right - inner_left).max(200.0);
    let left_w = (width * 0.30).clamp(190.0, 340.0);
    let right_w = if width > 800.0 {
        216.0
    } else if width > 580.0 {
        136.0
    } else {
        66.0
    };
    let left = Rect::from_min_size(pos2(inner_left, rect.top()), vec2(left_w, rect.height()));
    let right = Rect::from_min_size(
        pos2(inner_right - right_w, rect.top()),
        vec2(right_w, rect.height()),
    );

    let center_x = rect.center().x;
    let avail_left = left.right() + 12.0;
    let avail_right = right.left() - 12.0;
    // 中段左右可用半宽取较小的一侧，保证整套控件不与左右块重叠
    let half = (center_x - avail_left)
        .min(avail_right - center_x)
        .max(60.0);
    let center = Rect::from_min_max(
        pos2(center_x - half, rect.top()),
        pos2(center_x + half, rect.bottom()),
    );
    let side = 66.0_f32.min(half * 0.45).max(40.0);
    let mode_x = center_x - side - 44.0;
    let ideal_heart_x = mode_x - 42.0;
    // 模式与喜欢各占 38/34 宽，中间至少留 6px；窄窗口放不下就隐藏模式，
    // 并把喜欢贴到中段左端，而不是让两个图标重叠。
    let show_mode = ideal_heart_x >= avail_left + 20.0;
    let heart_x = if show_mode {
        ideal_heart_x
    } else {
        avail_left + 18.0
    };

    // 进度条 + 左右时间标签作为整体居中
    let label_w = 36.0 + 6.0;
    let track_w = (width * 0.32)
        .clamp(180.0, 400.0)
        .min((half * 2.0 - label_w * 2.0).max(60.0));

    BarLayout {
        left,
        center,
        right,
        center_x,
        side,
        heart_x,
        show_mode,
        track_w,
    }
}

impl MusicApp {
    /// 缓存当前封面的取色（切歌或换封面时刷新）。
    pub(super) fn ensure_bar_colors(&mut self) {
        // 稳态每帧都调用：先用引用比较，命中就不分配；只有切歌/换曲目时才克隆一次路径。
        let same = self
            .current
            .and_then(|index| self.tracks.get(index))
            .map(|track| &track.path)
            .is_some_and(|path| self.bar_colors_key.as_deref() == Some(path));
        if same {
            return;
        }
        let (path, bytes) = match self.current.and_then(|index| self.tracks.get(index)) {
            Some(track) => (track.path.clone(), track.cover_bytes.as_deref()),
            None => {
                self.bar_colors_key = None;
                self.bar_colors = None;
                return;
            }
        };
        self.bar_colors_key = Some(path.clone());
        self.bar_colors = self.covers.colors_for(&path, bytes);
    }

    pub(super) fn draw_player(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let rect = ui.max_rect();
        self.ensure_bar_colors();

        // ---------------- 背景：极光
        // 展开/收起期间底层完全让位：极光只由播放页在插值矩形上绘制那一套，
        // 任一时刻只有一团光，展开即「长大」、收起即「缩回」，不存在叠绘交接。
        if self.view == View::Playing || self.zoom > 0.0 {
            ui.painter().rect_filled(rect, theme::RADIUS_BAR, p.panel);
        } else {
            let colors = self.theme_colors().map(|colors| colors.aurora).unwrap_or([
                accent,
                theme::mix(accent, Color32::WHITE, 0.35),
                theme::mix(accent, Color32::from_rgb(60, 90, 220), 0.5),
            ]);
            if self.aurora_progress < 1.0 {
                theme::aurora_transition(
                    ui.painter(),
                    rect,
                    theme::RADIUS_BAR as u8,
                    p.panel,
                    &self.aurora_from,
                    &self.aurora_to,
                    self.clock,
                    self.aurora_intensity(),
                    self.dark(),
                    self.aurora_progress,
                    self.aurora_dir,
                );
            } else {
                theme::aurora(
                    ui.painter(),
                    rect,
                    theme::RADIUS_BAR as u8,
                    p.panel,
                    &colors,
                    self.clock,
                    self.aurora_intensity(),
                    self.dark(),
                );
            }
            if self.aurora < 0.02 {
                ui.painter().rect_filled(rect, theme::RADIUS_BAR, p.panel);
            }
        }
        // 顶部一丝高光，把播放条与背景分层（不是硬线）
        theme::vertical_gradient(
            ui.painter(),
            Rect::from_min_size(rect.min, vec2(rect.width(), 1.5)),
            theme::with_alpha(Color32::WHITE, if self.dark() { 12 } else { 60 }),
            Color32::TRANSPARENT,
        );

        let layout = bar_layout(rect);
        // 播放页展开/收起期间由 draw_playing_bar 统一绘制整条底栏，
        // 这里必须完全让位，否则同一位置会叠两套按钮、滑杆与曲目信息。
        if self.view != View::Playing && self.zoom <= 0.0 {
            self.draw_bar_info(ui, layout.left);
            self.draw_bar_transport(ui, &layout);
            self.draw_bar_tools(ui, layout.right);
        }
    }

    /// 播放页底栏：左段是留在原位的收起按钮与曲目信息（只有封面飞去舞台），
    /// 中段与右段直接复用主页播放条的同一套绘制函数。
    pub(super) fn draw_playing_bar(&mut self, ui: &mut egui::Ui, full: Rect) {
        let rect = Rect::from_min_size(
            pos2(full.left() + GAP, full.bottom() - GAP - PLAYER_H),
            vec2(full.width() - GAP * 2.0, PLAYER_H),
        );
        let layout = bar_layout(rect);
        let t = theme::ease_in_out(self.zoom.clamp(0.0, 1.0));
        self.draw_playing_bar_left(ui, &layout, t);
        self.draw_bar_transport(ui, &layout);
        self.draw_bar_tools(ui, layout.right);
    }

    /// 播放页左段：收起按钮 + 曲目信息固定在底栏原位，不随封面起飞。
    /// 透明度跟随展开进度：封面起飞时淡入，收起落位时淡出并交给主页播放条。
    fn draw_playing_bar_left(&mut self, ui: &mut egui::Ui, layout: &BarLayout, t: f32) {
        let p = self.p();
        let alpha = (t * 255.0).clamp(0.0, 255.0) as u8;
        let left_rect = layout.left;
        let cy = left_rect.center().y;
        let collapse = Rect::from_center_size(pos2(left_rect.left() + 29.0, cy), Vec2::splat(56.0));
        let response = ui
            .interact(collapse, Id::unique("page_collapse"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("收起播放页 (Esc)");
        if response.hovered() {
            ui.painter()
                .rect_filled(collapse, theme::RADIUS_CTRL, p.hover_wash());
        }
        icons::paint_weighted(
            ui.painter(),
            Rect::from_center_size(collapse.center(), Vec2::splat(32.0)),
            Icon::ChevronDown,
            theme::with_alpha(
                if response.hovered() {
                    p.text
                } else {
                    p.text_muted
                },
                alpha,
            ),
            1.15,
        );
        if response.clicked() {
            self.close_playing();
        }

        let Some(index) = self.current else {
            return;
        };
        let text_left = collapse.right() + 12.0;
        let text_w = (left_rect.right() - text_left - 8.0).max(40.0);
        let title_rect = Rect::from_min_size(pos2(text_left, cy - 20.0), vec2(text_w, 20.0));
        let artist_rect = Rect::from_min_size(pos2(text_left, cy + 1.0), vec2(text_w, 18.0));
        let title = self.track_title(index);
        let artist = self.track_artist(index);
        self.draw_info_text(
            ui,
            title_rect,
            &title,
            13.2,
            true,
            theme::with_alpha(p.text, alpha),
            alpha,
            true,
            false,
        );
        self.draw_info_text(
            ui,
            artist_rect,
            &artist,
            11.4,
            false,
            theme::with_alpha(p.text_muted, alpha),
            alpha,
            false,
            false,
        );
    }

    /// 播放条 / 播放页底栏的歌曲信息单行文字：应用「歌曲信息阴影」，
    /// `allow_scroll` 为 true 时在开启「长标题自动滚动」且文字溢出时循环滚动。
    #[allow(clippy::too_many_arguments)]
    fn draw_info_text(
        &self,
        ui: &egui::Ui,
        rect: Rect,
        text: &str,
        size: f32,
        bold: bool,
        color: Color32,
        alpha: u8,
        allow_scroll: bool,
        with_shadow: bool,
    ) {
        let cfg = &self.config.album_art;
        let sh = if with_shadow {
            cfg.song_info_shadow.clamp(0.0, 100.0) / 100.0
        } else {
            0.0
        };
        let fade_a = alpha as f32 / 255.0;
        let sh_pow = sh.powf(0.65);
        // 主题适配：深色底用高浓度纯黑投影；浅色底文字本身已是深墨色，纯黑叠影会糊成粗体，
        // 改用主题阴影色（冷灰蓝）+ 较低透明度与更小偏移，保持干净的柔和层次。
        let (shadow_strong, shadow_soft, depth) = if self.dark() {
            (
                Color32::from_rgba_unmultiplied(0, 0, 0, (sh_pow * 235.0 * fade_a) as u8),
                Color32::from_rgba_unmultiplied(0, 0, 0, (sh_pow * 165.0 * fade_a) as u8),
                1.0,
            )
        } else {
            let base = self.p().shadow;
            (
                theme::with_alpha(base, (sh_pow * 128.0 * fade_a) as u8),
                theme::with_alpha(base, (sh_pow * 86.0 * fade_a) as u8),
                0.85,
            )
        };
        let scale = depth * (0.35 + 0.65 * sh);
        let dy = (size * 0.14).max(1.4) * scale;
        let dx = (size * 0.07).max(0.7) * scale;
        if allow_scroll && cfg.marquee_enabled {
            let galley = theme::single_line(ui, text, crate::fonts::font(size, bold), color);
            if galley.size().x > rect.width() + 1.0 {
                let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                let gap = (rect.width() * 0.4).clamp(24.0, 64.0);
                let cycle = galley.size().x + gap;
                let speed = 24.0 + cfg.marquee_speed.clamp(10.0, 100.0) * 0.7;
                let offset = (self.clock * speed) % cycle;
                let y = rect.center().y - galley.size().y / 2.0 + size * 0.045;
                let x0 = rect.left() - offset;
                if sh > 0.01 && alpha > 0 {
                    for &(px, py, c) in &[
                        (x0 + dx, y + dy, shadow_strong),
                        (x0 + cycle + dx, y + dy, shadow_strong),
                        (x0 + dx * 0.2, y + dy * 0.6, shadow_soft),
                        (x0 + cycle + dx * 0.2, y + dy * 0.6, shadow_soft),
                        (x0 - dx * 0.55, y + dy * 0.65, shadow_soft),
                        (x0 + cycle - dx * 0.55, y + dy * 0.65, shadow_soft),
                    ] {
                        painter.galley(pos2(px, py), galley.clone(), c);
                    }
                }
                painter.galley(pos2(x0, y), galley.clone(), color);
                painter.galley(pos2(x0 + cycle, y), galley.clone(), color);
                return;
            }
        }
        if sh > 0.01 && alpha > 0 {
            // 多层柔化投影：主投影向右下偏移，再叠一层更近更淡的过渡，暗色背景上也有轮廓层次。
            for &(ox, oy, c) in &[
                (dx, dy, shadow_strong),
                (dx * 0.2, dy * 0.6, shadow_soft),
                (-dx * 0.55, dy * 0.65, shadow_soft),
            ] {
                theme::text_aligned(
                    ui.painter(),
                    ui,
                    rect.translate(vec2(ox, oy)),
                    text,
                    size,
                    bold,
                    c,
                    egui::Align2::LEFT_CENTER,
                );
            }
        }
        theme::text_aligned(
            ui.painter(),
            ui,
            rect,
            text,
            size,
            bold,
            color,
            egui::Align2::LEFT_CENTER,
        );
    }

    fn draw_bar_info(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.p();
        let cy = rect.center().y;

        let Some(index) = self.current else {
            let cover = Rect::from_center_size(pos2(rect.left() + 29.0, cy), Vec2::splat(56.0));
            ui.painter()
                .rect_filled(cover, theme::RADIUS_CTRL, p.card_hover);
            icons::paint(
                ui.painter(),
                Rect::from_center_size(cover.center(), Vec2::splat(32.0)),
                Icon::MusicNote,
                p.text_dim,
            );
            theme::text_in_bold(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(cover.right() + 12.0, cy - 18.0),
                    vec2(rect.width() - 100.0, 18.0),
                ),
                "未在播放",
                12.6,
                p.text_muted,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(cover.right() + 12.0, cy + 2.0),
                    vec2(rect.width() - 100.0, 16.0),
                ),
                "双击歌单中的曲目开始",
                10.8,
                p.text_dim,
            );
            return;
        };

        let cover = Rect::from_center_size(pos2(rect.left() + 29.0, cy), Vec2::splat(56.0));
        // 只有专辑封面响应「打开播放页」：歌名/歌手既不整块选中，也不抢点击
        let cover_response = ui
            .interact(cover, Id::unique("bar_info"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("打开播放页");
        if cover_response.clicked() {
            self.open_playing();
        }
        self.draw_cover(ui, cover, index, 10);
        if cover_response.hovered() {
            // 悬停时提示「点开会展开播放页」，而不是播放/暂停（播放键在中间区）
            ui.painter()
                .rect_filled(cover, 10.0, theme::with_alpha(p.bg, 92));
            icons::paint(
                ui.painter(),
                Rect::from_center_size(cover.center(), Vec2::splat(26.0)),
                Icon::ChevronUp,
                p.text,
            );
        }

        let text_left = cover.right() + 12.0;
        let text_w = (rect.right() - text_left - 8.0).max(40.0);
        let title = self.track_title(index);
        let artist = self.track_artist(index);

        // 平时：优先显示当前歌词（逐字跟随），没有歌词则显示歌名
        if self.playing()
            && let Some((line, progress)) = self.current_lyric()
            && !line.trim().is_empty()
        {
            let region = Rect::from_min_size(pos2(text_left, cy - 21.0), vec2(text_w, 21.0));
            let text_w_px = theme::single_line(ui, &line, FontId::proportional(13.4), p.text_muted)
                .size()
                .x;
            let max_scroll = (text_w_px - region.width()).max(0.0);
            let offset = if max_scroll > 0.0 {
                (progress * text_w_px - region.width() * 0.62).clamp(0.0, max_scroll)
            } else {
                0.0
            };
            // 与播放页复用同一套 KTV 逐字扫字：播放栏和播放页的扫色规则完全一致，
            // 少维护一套 karaoke 调用；长歌词用 offset 做跑马灯跟随（clip 仍是 region）。
            theme::karaoke_words(
                ui.painter(),
                ui,
                region,
                &line,
                13.4,
                p.text_muted,
                self.sing_color(),
                progress,
                offset,
                true,
                false,
            );
            let sub = format!("{title} · {artist}");
            self.draw_info_text(
                ui,
                Rect::from_min_size(pos2(text_left, cy + 2.0), vec2(text_w, 16.0)),
                &sub,
                10.6,
                false,
                p.text_dim,
                255,
                true,
                false,
            );
            return;
        }

        let title_region = Rect::from_min_size(pos2(text_left, cy - 20.0), vec2(text_w, 20.0));
        self.draw_info_text(
            ui, title_region, &title, 13.2, true, p.text, 255, true, false,
        );
        self.draw_info_text(
            ui,
            Rect::from_min_size(pos2(text_left, cy + 1.0), vec2(text_w, 18.0)),
            &artist,
            11.4,
            false,
            p.text_muted,
            255,
            false,
            false,
        );
    }

    /// 主页播放条与播放页底栏共用的传输控件（播放 / 上下曲 / 模式 / 喜欢 / 进度）。
    /// 任何一帧只由其中一处调用，避免两套控件叠绘造成按钮闪动。
    pub(super) fn draw_bar_transport(&mut self, ui: &mut egui::Ui, layout: &BarLayout) {
        let p = self.p();
        let accent = self.accent();
        let playing = self.playing();
        let rect = layout.center;
        let center_x = layout.center_x;
        let control_y = rect.top() + 32.0;

        let play_rect = Rect::from_center_size(pos2(center_x, control_y), Vec2::splat(50.0));
        let play_response = ui
            .interact(play_rect, Id::unique("bar_play"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let play_bg = if play_response.hovered() {
            theme::mix(accent, Color32::WHITE, 0.16)
        } else {
            accent
        };
        ui.painter()
            .circle_filled(play_rect.center(), 25.0, play_bg);
        icons::paint_weighted(
            ui.painter(),
            Rect::from_center_size(play_rect.center(), Vec2::splat(32.0)),
            if playing { Icon::Pause } else { Icon::Play },
            Color32::WHITE,
            1.15,
        );
        play_response.clone().on_hover_text(if playing {
            "暂停 (空格)"
        } else {
            "播放 (空格)"
        });
        if play_response.clicked() {
            self.toggle_play();
        }

        let side = layout.side;
        for (offset, icon, tooltip, delta) in [
            (-side, Icon::Prev, "上一曲 (Ctrl+P)", -1isize),
            (side, Icon::Next, "下一曲 (Ctrl+N)", 1isize),
        ] {
            let hit = Rect::from_center_size(pos2(center_x + offset, control_y), Vec2::splat(44.0));
            let response = ui
                .interact(hit, Id::unique(("bar_skip", offset as i32)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(tooltip);
            if response.hovered() {
                ui.painter()
                    .circle_filled(hit.center(), 20.0, p.hover_wash());
            }
            icons::paint_weighted(
                ui.painter(),
                Rect::from_center_size(hit.center(), Vec2::splat(30.0)),
                icon,
                if response.hovered() {
                    p.text
                } else {
                    p.text_muted
                },
                1.1,
            );
            if response.clicked() {
                self.request_skip(delta);
            }
        }

        if layout.show_mode {
            let mode = self.mode;
            // 播放模式图标保持统一颜色，不随模式切换点亮。
            let mode_response = ui
                .interact(
                    Rect::from_center_size(
                        pos2(center_x - side - 44.0, control_y),
                        Vec2::splat(38.0),
                    ),
                    Id::unique("bar_mode"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(mode.label());
            if mode_response.hovered() {
                ui.painter()
                    .rect_filled(mode_response.rect, theme::RADIUS_SM, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(mode_response.rect.center(), Vec2::splat(26.0)),
                mode.icon(),
                if mode_response.hovered() {
                    p.text
                } else {
                    p.text_muted
                },
            );
            if mode_response.clicked() {
                self.cycle_mode();
            }
        }

        // 喜欢：中段传输区左端（歌名信息块右侧的空白处）
        if let Some(index) = self.current {
            let liked = self.is_favorite(index);
            let heart = Rect::from_center_size(pos2(layout.heart_x, control_y), Vec2::splat(34.0));
            let response = ui
                .interact(heart, Id::unique("bar_heart"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if liked { "取消喜欢" } else { "喜欢" });
            if response.hovered() {
                ui.painter()
                    .rect_filled(heart, theme::RADIUS_SM, p.hover_wash());
            }
            icons::paint(
                ui.painter(),
                Rect::from_center_size(heart.center(), Vec2::splat(26.0)),
                if liked {
                    Icon::HeartFilled
                } else {
                    Icon::Heart
                },
                if liked { accent } else { p.text_dim },
            );
            if response.clicked() {
                self.toggle_favorite(index);
            }
        }

        // 进度条与时间同一行（没有载入曲目时不画，避免出现一条空轨道）
        if self.current.is_none() {
            return;
        }
        let bar_y = rect.top() + 70.0;
        let time_w = 36.0;
        let label_gap = 6.0;
        let slider_left = center_x - layout.track_w / 2.0;
        let slider_right = center_x + layout.track_w / 2.0;
        if slider_right - slider_left > 60.0 {
            theme::text_right(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(slider_left - label_gap - time_w, bar_y - 8.0),
                    vec2(time_w, 16.0),
                ),
                &format_time(Duration::from_secs_f32(self.seek_secs)),
                10.6,
                p.text_dim,
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(slider_right + label_gap, bar_y - 8.0),
                    vec2(time_w, 16.0),
                ),
                &format_time(self.current_duration()),
                10.6,
                p.text_dim,
            );
            let slider_rect = Rect::from_min_max(
                pos2(slider_left, bar_y - 9.0),
                pos2(slider_right, bar_y + 9.0),
            );
            let duration = self.current_duration().as_secs_f32().max(1.0);
            if let Some(feedback) = widgets::slider_at_feedback(
                ui,
                Id::unique("bar_seek"),
                slider_rect,
                self.seek_secs,
                0.0,
                duration,
                p,
                accent,
                false,
            ) {
                // 拖动中只更新显示位置；松手才真正 seek，避免每帧 try_seek 让音频抽搐。
                self.seek_secs = feedback.value;
                self.seek_dragging = !feedback.released;
                if feedback.released {
                    self.pending_seek = Some(Duration::from_secs_f32(feedback.value));
                }
            }
        }
    }

    /// 主页播放条与播放页底栏共用的右侧工具（队列 / 均衡器 / 静音 / 音量）。
    pub(super) fn draw_bar_tools(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = self.p();
        let accent = self.accent();
        let cy = rect.center().y;

        // 播放队列（浮层，最右）
        let queue = Rect::from_center_size(pos2(rect.right() - 14.0, cy), Vec2::splat(40.0));
        let queue_response = ui
            .interact(queue, Id::unique("bar_queue"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("播放队列 (Ctrl+Q)");
        if queue_response.hovered() || self.queue_open {
            ui.painter()
                .rect_filled(queue, theme::RADIUS_SM, p.hover_wash());
        }
        icons::paint_weighted(
            ui.painter(),
            Rect::from_center_size(queue.center(), Vec2::splat(28.0)),
            Icon::Queue,
            if self.queue_open {
                accent
            } else if queue_response.hovered() {
                p.text
            } else {
                p.text_muted
            },
            1.05,
        );
        if queue_response.clicked() {
            self.queue_open = !self.queue_open;
            self.queue_toggle_guard = true;
        }

        // 音效：音量条与队列之间，复用同一套浮层（音效预设 + 均衡器双 Tab）。
        // 图标右下角用 Off/On 角标表示当前是否真的有音效在生效；开启才点亮。
        let eq = Rect::from_center_size(pos2(rect.right() - 66.0, cy), Vec2::splat(36.0));
        let eq_response = ui
            .interact(eq, Id::unique("bar_eq"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("音效");
        if eq_response.hovered() || self.eq_open {
            ui.painter()
                .rect_filled(eq, theme::RADIUS_SM, p.hover_wash());
        }
        let fx_on = self.eq.dsp_mode != DspMode::Off;
        icons::paint(
            ui.painter(),
            Rect::from_center_size(eq.center(), Vec2::splat(26.0)),
            Icon::Equalizer,
            if fx_on {
                accent
            } else if eq_response.hovered() {
                p.text
            } else {
                p.text_muted
            },
        );
        ui.painter().text(
            pos2(eq.right() - 1.0, eq.bottom() - 1.0),
            egui::Align2::RIGHT_BOTTOM,
            if fx_on { "On" } else { "Off" },
            FontId::proportional(8.0),
            if fx_on { accent } else { p.text_dim },
        );
        if eq_response.clicked() {
            self.eq_open = !self.eq_open;
            self.eq_toggle_guard = true;
        }

        // 音量图标（单击弹音量浮层，双击静音）：放在音量条左侧，紧贴（UI-123）
        let volume_icon = Rect::from_center_size(pos2(rect.left() + 13.0, cy), Vec2::splat(32.0));
        let icon = if self.is_muted() {
            Icon::Mute
        } else if self.volume < 0.5 {
            Icon::VolumeLow
        } else {
            Icon::Volume
        };
        let volume_response = ui
            .interact(volume_icon, Id::unique("bar_mute"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("点击调音量 · 双击静音");
        icons::paint(
            ui.painter(),
            Rect::from_center_size(volume_icon.center(), Vec2::splat(27.0)),
            icon,
            if self.is_muted() {
                accent
            } else if volume_response.hovered() {
                p.text
            } else {
                p.text_muted
            },
        );
        if volume_response.double_clicked() {
            self.toggle_mute();
        } else if volume_response.clicked() {
            let popup_open = self.volume_popup.is_some();
            self.volume_popup = if popup_open {
                None
            } else {
                Some(volume_icon.center())
            };
        }

        // 音量滑杆：紧贴静音图标右侧，给均衡器按钮留出空间，最多 94 宽
        let slider_left = volume_icon.right() - 2.0;
        let slider_right = eq.left() - 6.0;
        if slider_right - slider_left > 44.0 {
            let slider_rect = Rect::from_min_max(
                pos2(slider_left, cy - 9.0),
                pos2((slider_left + 94.0).min(slider_right), cy + 9.0),
            );
            let volume = self.volume;
            if let Some(value) = widgets::slider_at(
                ui,
                Id::unique("bar_volume"),
                slider_rect,
                volume,
                0.0,
                1.0,
                p,
                accent,
                false,
            ) {
                self.set_volume(value);
            }
        }
    }
}
