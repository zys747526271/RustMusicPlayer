//! 全屏播放页。
//!
//! 进入方式：点击播放条左侧小封面，页面从播放条位置放大铺满整窗（小封面同时飞成
//! 舞台大封面）；退出时点大封面或按 Esc，大封面沿原路缩回小封面。占满窗口后
//! 左侧导航与底部播放条左段都不再出现，中段/右段控件继续复用播放栏的同一套。
//! 歌曲信息与歌词作为一组从舞台底部垂直滑入 / 滑出，与页面展开严格同步，不做回弹。
//!
//! 布局：左侧大封面（四周是取自封面四边的呼吸光晕），右侧歌名 + 歌词。
//! 不再有「歌词 / 队列」切换——播放页本身就是歌词页，队列换成底部的小浮层。

use super::*;
use crate::widgets;

/// 曲目信息头（歌名 + 歌手）的绘制高度：标题 34 + 间距 2 + 副标题 20。
const INFO_HEADER_H: f32 = 56.0;
/// 信息头底边与封面顶边之间预留的美观间距。
const INFO_COVER_GAP: f32 = 16.0;

/// 宽屏下曲目信息头的顶边：让它的**底边**对齐封面顶边，并留出 INFO_COVER_GAP 间距。
/// 上方空间不足时钳到舞台顶部，避免信息头被裁切。
fn info_header_top(cover_top: f32, stage_top: f32) -> f32 {
    (cover_top - INFO_COVER_GAP - INFO_HEADER_H).max(stage_top + 4.0)
}

/// 当前播放行的垂直锚点：宽屏对齐专辑封面中心线，窄屏（封面在上、歌词在下）保持歌词区中心。
/// 结果钳制在歌词区内并上下各留一点余量，避免封面中心落在区外时当前行被裁剪。
/// 歌词视口：宽屏时严格夹在专辑封面的上下边内，让歌词不越出封面范围。
fn lyrics_body_rect(cover_rect: Rect, info_rect: Rect, wide: bool) -> Rect {
    if wide {
        Rect::from_min_max(
            pos2(info_rect.left(), cover_rect.top() + 2.0),
            pos2(info_rect.right(), cover_rect.bottom() - 2.0),
        )
    } else {
        Rect::from_min_max(
            pos2(info_rect.left(), info_rect.top() + 62.0),
            info_rect.max,
        )
    }
}

fn lyric_active_center_y(body: Rect, cover_center_y: Option<f32>) -> f32 {
    let target = cover_center_y.unwrap_or_else(|| body.center().y);
    let margin = (body.height() * 0.25).clamp(0.0, 24.0);
    let lo = body.top() + margin;
    let hi = body.bottom() - margin;
    if lo > hi {
        body.center().y
    } else {
        target.clamp(lo, hi)
    }
}

/// 歌词绘制裁剪区：静止歌词区随整组滑移后，与舞台取交集。
/// 拖动歌词时播放行会跑出这个区域，绘制必须裁剪到它，否则红色扫色会画到
/// 歌词区外（压住信息头标题、溢出封面底部）。所有歌词绘制共用此裁剪语义。
fn lyrics_visible_rect(rect: Rect, clip: Rect, slide_dy: f32) -> Rect {
    rect.translate(vec2(0.0, slide_dy)).intersect(clip)
}

/// 竖排布局：自动换行开启后每行歌词可能占 1..N 个竖列（长句向左侧续列）。
/// `centers[i]` 为第 i 行整块（含续列）的中心列坐标（单位：列宽）。
/// 把「行号 + 行间小数进度」映射为连续列坐标，供平滑滚动与列摆放使用；
/// 单列时 `centers[i] = i + 0.5`，结果等价于旧版 `pos + 0.5`。
fn line_pos_to_col(pos: f32, centers: &[f32]) -> f32 {
    let n = centers.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return centers[0] + pos;
    }
    if pos <= 0.0 {
        return centers[0] + pos;
    }
    let last = (n - 1) as f32;
    if pos >= last {
        return centers[n - 1] + (pos - last);
    }
    let i = (pos.floor() as usize).min(n - 2);
    let f = pos - i as f32;
    centers[i] + (centers[i + 1] - centers[i]) * f
}

/// [`line_pos_to_col`] 的逆映射：拖动歌词后把连续列坐标换回行号小数位置。
fn col_to_line_pos(col: f32, centers: &[f32]) -> f32 {
    let n = centers.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return col - centers[0];
    }
    if col <= centers[0] {
        return col - centers[0];
    }
    for i in 0..n - 1 {
        let (a, b) = (centers[i], centers[i + 1]);
        if col <= b {
            let span = b - a;
            return if span > 1e-4 {
                i as f32 + (col - a) / span
            } else {
                i as f32
            };
        }
    }
    (n - 1) as f32 + (col - centers[n - 1])
}

impl MusicApp {
    pub(super) fn draw_playing(&mut self, ui: &mut egui::Ui, full: Rect) {
        let p = self.p();
        let accent = self.accent();
        // 前后都放缓，避免早期版本「唰」一下铺满、收起时又猛地缩回。
        let t = theme::ease_in_out(self.zoom.clamp(0.0, 1.0));

        if self.zoom <= 0.0 {
            return;
        }
        let from = if self.zoom_from.is_positive() {
            self.zoom_from
        } else {
            Rect::from_center_size(full.center(), vec2(full.width() * 0.6, PLAYER_H))
        };
        let rect = lerp_rect(from, full, t);
        let painter = ui.painter().with_clip_rect(rect);

        // ---------------- 背景：极光 + 渐变
        self.ensure_bar_colors();
        let colors = self.theme_colors().map(|colors| colors.aurora).unwrap_or([
            accent,
            theme::mix(accent, Color32::WHITE, 0.35),
            theme::mix(accent, Color32::from_rgb(60, 90, 220), 0.5),
        ]);
        let page_base = if self.dark() {
            Color32::from_rgb(12, 13, 18)
        } else {
            Color32::from_rgb(244, 246, 250)
        };
        // 底色从播放条的 panel 平滑过渡到播放页底色，交接帧颜色完全连续；
        // 时钟与强度不再另算一套，展开时看到的就是同一团极光在长大。
        let base = theme::mix(p.panel, page_base, t);
        painter.rect_filled(rect, (1.0 - t) * theme::RADIUS_BAR, base);
        let aurora_intensity = self.aurora_intensity();
        if self.aurora_progress < 1.0 {
            theme::aurora_transition(
                &painter,
                rect,
                ((1.0 - t) * theme::RADIUS_BAR) as u8,
                base,
                &self.aurora_from,
                &self.aurora_to,
                self.clock,
                aurora_intensity,
                self.dark(),
                self.aurora_progress,
                self.aurora_dir,
            );
        } else {
            theme::aurora(
                &painter,
                rect,
                ((1.0 - t) * theme::RADIUS_BAR) as u8,
                base,
                &colors,
                self.clock,
                aurora_intensity,
                self.dark(),
            );
        }
        let Some(index) = self.current else {
            widgets::empty_state(
                ui,
                Icon::MusicNote,
                "还没有播放任何歌曲",
                "回到曲库，双击任意曲目即可开始播放",
                p,
                accent,
            );
            return;
        };

        // 舞台布局按「完全展开后的全屏」计算，得到稳定的目标落点。封面仍从播放条
        // 小图插值长大；歌曲信息与歌词整组从舞台底部滑入，布局本身不随动画抖动。
        let content = full.shrink(8.0);
        let safe = Rect::from_min_max(
            pos2(content.left() + 52.0, content.top() + TITLEBAR_H + 14.0),
            pos2(content.right() - 52.0, content.bottom() - 22.0),
        );
        // 底部控制区必须与主页播放条使用完全相同的矩形：从窗口内缩 GAP、高 PLAYER_H。
        // 不能再用 safe 内缩推导（左右各多缩 42px、顶部抬高 18px），那样切到播放页
        // 时进度条 / 音量 / 按钮会整体错位，产生明显视觉跳变。
        let bar = Rect::from_min_size(
            pos2(full.left() + GAP, full.bottom() - GAP - PLAYER_H),
            vec2(full.width() - GAP * 2.0, PLAYER_H),
        );
        let stage = Rect::from_min_max(safe.min, pos2(safe.right(), bar.top() - 8.0));

        // 播放条小封面的真实位置，与 draw_bar_info 中的封面矩形完全一致。
        // 舞台大封面从这里起飞、收起时缩回这里，交接帧的位置与尺寸都严丝合缝。
        let player_cover = Rect::from_center_size(
            pos2(bar.left() + 14.0 + 29.0, bar.center().y),
            Vec2::splat(56.0),
        );
        self.draw_stage(ui, stage, index, t, player_cover);
        // 底栏由 draw_playing_bar 在最外层统一绘制一次，
        // 不与主页播放条重复叠绘，避免按钮在展开/收起时闪烁或消失。

        // 不再叠加随 zoom 变化的压暗层：它在 t 跌破阈值时会突然消失，产生「刷新一下」
        // 的割裂感。展开/收起完全交给矩形插值与内容插值，全程颜色连续。
    }

    /// 舞台：左侧大封面 + 四周呼吸光晕，右侧曲目信息与歌词
    fn draw_stage(
        &mut self,
        ui: &mut egui::Ui,
        stage: Rect,
        index: usize,
        t: f32,
        from_cover: Rect,
    ) {
        let p = self.p();
        let accent = self.accent();
        // 信息与歌词整组沿垂直方向滑动，与页面矩形共用 t（ease_in_out(zoom)）：
        // 展开 / 收起都严格按同一进度直线滑动，不做越过终点的阻尼回弹。
        let slide = t;
        // QQ 音乐式布局：宽窗口左侧大封面 + 右侧「标题 / 歌词」竖排，
        // 两者作为一组在舞台内垂直居中；窄窗口退回上下排，保证缩放时都可用。
        let wide = stage.width() > stage.height() * 1.15;
        let (cover_rect, info_rect, info_top) = if wide {
            let cover = (stage.height() * 0.58)
                .min(stage.width() * 0.34)
                .clamp(180.0, 540.0)
                * (0.94 + 0.06 * t);

            // 封面沿用上一版的分组定位，位置保持不变。
            let stage_cx = stage.center().x;
            let mut col_w = (stage.width() * 0.33).clamp(300.0, 500.0);
            let gap = (stage.width() * 0.09).clamp(64.0, 150.0);
            let max_group = (stage.width() - 88.0).max(320.0);
            col_w = col_w.min((max_group - cover - gap).max(220.0));
            let group_w = cover + gap + col_w;
            let group_left = stage_cx - group_w / 2.0;
            let cover_rect = Rect::from_center_size(
                pos2(group_left + cover / 2.0, stage.center().y),
                Vec2::splat(cover),
            );

            // 中间空白区域本身在舞台内居中：歌词左边取封面右边关于舞台中心的
            // 镜像点，于是「封面右边 → 中心」与「中心 → 歌词左边」等宽。
            // 保底 gap 防止窄窗口把空白压没，右边界防止歌词列溢出舞台。
            let col_left = (stage_cx + (stage_cx - cover_rect.right()))
                .max(cover_rect.right() + gap)
                .min(stage.right() - col_w);

            // 右栏信息头（歌名 + 歌手）：底边对齐封面顶边并留出美观间距。
            // 歌词区仍从封面顶边略下开始，不随信息头一起上移。
            let header_top = info_header_top(cover_rect.top(), stage.top());
            let body_top = cover_rect.top() + 2.0;
            let info = Rect::from_min_max(
                pos2(col_left, body_top),
                pos2(col_left + col_w, stage.bottom() - 6.0),
            );
            (cover_rect, info, header_top)
        } else {
            let cover = (stage.width() * 0.5)
                .min(stage.height() * 0.42)
                .clamp(120.0, 320.0);
            let cover_rect = Rect::from_center_size(
                pos2(stage.center().x, stage.top() + cover * 0.6),
                Vec2::splat(cover),
            );
            let info = Rect::from_min_max(
                pos2(stage.left() + 14.0, cover_rect.bottom() + 18.0),
                pos2(stage.right() - 14.0, stage.bottom()),
            );
            let header_top = info.top();
            (cover_rect, info, header_top)
        };

        // 不再给封面加矩形投影：叠在极光上会显出一个「限制框」，整窗背景应连续。
        // 只保留从封面四边延伸出去、外缘完全透明的彩色光晕。

        // 封面飞行：舞台布局仍按目标位置算，歌词区不会跟着抖；
        // 只有封面与光晕从播放条小图插值放大，收起时沿原路缩回。
        let drawn_cover = lerp_rect(from_cover, cover_rect, t);
        // 关闭光圈时整圈光晕都不画（需求 7），只留下封面本身。
        if !self.glow_disabled() {
            if let Some(colors) = self.theme_colors() {
                // 不裁到 stage：光晕被 stage 边界切掉会在左上留下一块突兀的灰色矩形
                theme::edge_glow(
                    ui.painter(),
                    drawn_cover,
                    &colors.glow,
                    self.clock,
                    (0.55 + 0.45 * self.aurora).min(1.0),
                    self.dark(),
                    self.glow_pulse(),
                );
            } else {
                theme::radial_glow(
                    ui.painter(),
                    drawn_cover.center(),
                    drawn_cover.width() * (0.62 + 0.30 * self.glow_pulse().unwrap_or(0.5)),
                    if self.dark() {
                        accent
                    } else {
                        theme::mix(accent, Color32::BLACK, 0.25)
                    },
                );
            }
        }
        self.draw_stage_cover(ui, drawn_cover, index);
        // 封面只负责飞行，不承载收起点击；收起按钮与曲目信息留在底栏原位。

        if info_rect.width() < 140.0 || info_rect.height() < 60.0 {
            return;
        }
        let title = self.track_title(index);
        let artist = self.track_artist(index);
        let album = self.tracks[index].album.clone();

        // 歌词区几何按最终布局算好，当前行仍对齐封面中心线，动画只改整组位移。
        let body = lyrics_body_rect(cover_rect, info_rect, wide);
        let line_h = (body.height() / 8.2).clamp(34.0, 84.0);
        let cover_center = if wide {
            Some(cover_rect.center().y)
        } else {
            None
        };
        let active_y = lyric_active_center_y(body, cover_center);

        // 整组顶部（宽窄屏都是信息头）继续下移一行高就完全离开舞台。
        let group_top = info_top.min(body.top());
        let travel = stage.bottom() - group_top + line_h;
        let slide_dy = travel * (1.0 - slide);

        // 标题 / 歌手 / 专辑与歌词共用同一个位移，整块一起滑，不被拆散。
        let title_rect = Rect::from_min_size(
            pos2(info_rect.left(), info_top),
            vec2(info_rect.width(), 34.0),
        )
        .translate(vec2(0.0, slide_dy));
        let title_size = 25.0_f32;

        // 副标题的排版度量按最终字号 13.0 计算，展开完成后与旧版布局完全一致。
        let meta_top = info_top + 36.0;
        let meta_color = theme::with_alpha(self.on_media_muted(), 240);
        let artist_text = if artist.trim().is_empty() {
            "未知艺术家"
        } else {
            artist.as_str()
        };
        let album_text = if album.trim().is_empty() {
            "未知专辑"
        } else {
            album.as_str()
        };
        let artist_w =
            theme::single_line(ui, artist_text, crate::fonts::font(13.0, false), meta_color)
                .size()
                .x
                .min(info_rect.width());
        let sep = " · ";
        let sep_w = if album.trim().is_empty() {
            0.0
        } else {
            theme::single_line(ui, sep, crate::fonts::font(13.0, false), meta_color)
                .size()
                .x
        };
        let artist_rect = Rect::from_min_size(
            pos2(info_rect.left(), meta_top),
            vec2((artist_w + 6.0).min(info_rect.width()), 20.0),
        )
        .translate(vec2(0.0, slide_dy));
        let sep_rect = Rect::from_min_size(
            pos2(info_rect.left() + artist_w, meta_top),
            vec2(sep_w, 20.0),
        )
        .translate(vec2(0.0, slide_dy));
        let album_rect = Rect::from_min_size(
            pos2(info_rect.left() + artist_w + sep_w, meta_top),
            vec2((info_rect.width() - artist_w - sep_w).max(0.0), 20.0),
        )
        .translate(vec2(0.0, slide_dy));

        // 专辑封面设置：歌曲信息阴影与长标题跑马灯。
        let info_shadow = self.config.album_art.song_info_shadow.clamp(0.0, 100.0) / 100.0;
        let marquee_on = self.config.album_art.marquee_enabled;
        let marquee_speed = self.config.album_art.marquee_speed.clamp(10.0, 100.0);
        let title_color = self.on_media();
        let sh_pow = info_shadow.powf(0.65);
        // 深浅主题适配：深色底用纯黑投影让浅色文字浮起；浅色底文字是深墨色，
        // 纯黑叠影会糊成粗体，改用主题阴影色（冷灰蓝）低透明柔化。
        let (shadow_title, shadow_title_soft, shadow_meta, shadow_meta_soft, depth) =
            if self.dark() {
                (
                    Color32::from_rgba_unmultiplied(0, 0, 0, (sh_pow * 235.0) as u8),
                    Color32::from_rgba_unmultiplied(0, 0, 0, (sh_pow * 160.0) as u8),
                    Color32::from_rgba_unmultiplied(0, 0, 0, (sh_pow * 220.0) as u8),
                    Color32::from_rgba_unmultiplied(0, 0, 0, (sh_pow * 150.0) as u8),
                    1.0,
                )
            } else {
                let base = p.shadow;
                (
                    theme::with_alpha(base, (sh_pow * 128.0) as u8),
                    theme::with_alpha(base, (sh_pow * 86.0) as u8),
                    theme::with_alpha(base, (sh_pow * 116.0) as u8),
                    theme::with_alpha(base, (sh_pow * 78.0) as u8),
                    0.85,
                )
            };
        let scale = depth * (0.35 + 0.65 * info_shadow);
        let title_shadow_dy = (title_size * 0.14).max(1.8) * scale;
        let title_shadow_dx = (title_size * 0.07).max(0.9) * scale;
        let meta_shadow_dy = 1.9_f32 * scale;
        let meta_shadow_dx = 0.95_f32 * scale;
        // 标题超出可用宽度且开启自动滚动时，按单行完整宽度做循环跑马灯。
        let title_galley = if marquee_on {
            Some(theme::single_line(
                ui,
                &title,
                crate::fonts::font(title_size, true),
                title_color,
            ))
        } else {
            None
        };
        let title_scroll = title_galley.as_ref().and_then(|g| {
            (g.size().x > title_rect.width() + 1.0).then(|| {
                let gap = (title_rect.width() * 0.35).clamp(32.0, 72.0);
                let cycle = g.size().x + gap;
                let speed = 24.0 + marquee_speed * 0.7;
                (cycle, (self.clock * speed) % cycle)
            })
        });

        // 歌手 / 专辑整行超出可用宽度且开启自动滚动时，合并成一行跑马灯。
        let full_meta = if album.trim().is_empty() {
            artist_text.to_string()
        } else {
            format!("{artist_text}{sep}{album_text}")
        };
        let meta_galley = if marquee_on {
            let g = theme::single_line(
                ui,
                &full_meta,
                crate::fonts::font(13.0, false),
                meta_color,
            );
            (g.size().x > info_rect.width() + 1.0).then_some(g)
        } else {
            None
        };
        let meta_scroll = meta_galley.as_ref().map(|g| {
            let gap = (info_rect.width() * 0.35).clamp(24.0, 64.0);
            let cycle = g.size().x + gap;
            let speed = 24.0 + marquee_speed * 0.7;
            (cycle, (self.clock * speed) % cycle)
        });
        let meta_scrolling = meta_galley.is_some();

        // 收起末段内容已滑出舞台，不再接收点击。
        let interactive = slide > 0.85;
        // 点击只记录意图，scope 结束后再切换集合，避免绘制中重建列表。
        let mut detail_request: Option<(DetailKind, String)> = None;
        ui.scope(|ui| {
            ui.set_clip_rect(stage);
            if let (Some(galley), Some((cycle, offset))) = (meta_galley.as_ref(), meta_scroll) {
                let meta_strip = Rect::from_min_size(
                    pos2(info_rect.left(), meta_top),
                    vec2(info_rect.width(), 20.0),
                )
                .translate(vec2(0.0, slide_dy));
                let clip_painter = ui.painter().with_clip_rect(meta_strip.intersect(stage));
                let y = meta_strip.center().y - galley.size().y / 2.0 + 13.0 * 0.045;
                let x0 = meta_strip.left() - offset;
                if info_shadow > 0.01 {
                    let passes = [
                        (meta_shadow_dx, meta_shadow_dy, shadow_meta),
                        (meta_shadow_dx * 0.2, meta_shadow_dy * 0.6, shadow_meta_soft),
                        (
                            -meta_shadow_dx * 0.55,
                            meta_shadow_dy * 0.65,
                            shadow_meta_soft,
                        ),
                    ];
                    for (ox, oy, c) in passes {
                        clip_painter.galley(pos2(x0 + ox, y + oy), galley.clone(), c);
                        clip_painter.galley(
                            pos2(x0 + cycle + ox, y + oy),
                            galley.clone(),
                            c,
                        );
                    }
                }
                clip_painter.galley(pos2(x0, y), galley.clone(), meta_color);
                clip_painter.galley(pos2(x0 + cycle, y), galley.clone(), meta_color);
            }
            if let (Some(galley), Some((cycle, offset))) = (title_galley.as_ref(), title_scroll) {
                let clip_painter = ui.painter().with_clip_rect(title_rect.intersect(stage));
                let y = title_rect.center().y - galley.size().y / 2.0 + title_size * 0.045;
                let x0 = title_rect.left() - offset;
                if info_shadow > 0.01 {
                    let passes = [
                        (title_shadow_dx, title_shadow_dy, shadow_title),
                        (title_shadow_dx * 0.2, title_shadow_dy * 0.6, shadow_title_soft),
                        (
                            -title_shadow_dx * 0.55,
                            title_shadow_dy * 0.65,
                            shadow_title_soft,
                        ),
                    ];
                    for (ox, oy, c) in passes {
                        clip_painter.galley(
                            pos2(x0 + ox, y + oy),
                            galley.clone(),
                            c,
                        );
                        clip_painter.galley(
                            pos2(x0 + cycle + ox, y + oy),
                            galley.clone(),
                            c,
                        );
                    }
                }
                clip_painter.galley(pos2(x0, y), galley.clone(), title_color);
                clip_painter.galley(pos2(x0 + cycle, y), galley.clone(), title_color);
            } else {
                if info_shadow > 0.01 {
                    let passes = [
                        (title_shadow_dx, title_shadow_dy, shadow_title),
                        (title_shadow_dx * 0.2, title_shadow_dy * 0.6, shadow_title_soft),
                        (
                            -title_shadow_dx * 0.55,
                            title_shadow_dy * 0.65,
                            shadow_title_soft,
                        ),
                    ];
                    for (ox, oy, c) in passes {
                        theme::text_aligned(
                            ui.painter(),
                            ui,
                            title_rect.translate(vec2(ox, oy)),
                            &title,
                            title_size,
                            true,
                            c,
                            egui::Align2::LEFT_CENTER,
                        );
                    }
                }
                theme::text_aligned(
                    ui.painter(),
                    ui,
                    title_rect,
                    &title,
                    title_size,
                    true,
                    title_color,
                    egui::Align2::LEFT_CENTER,
                );
            }

            let artist_hover = interactive
                && ui
                    .interact(
                        artist_rect,
                        ui.scope_id().with(("playing_artist", index)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("查看该歌手的全部歌曲")
                    .hovered();
            if artist_hover {
                ui.painter()
                    .rect_filled(artist_rect, theme::RADIUS_SM, p.hover_wash());
            }
            if info_shadow > 0.01 && !meta_scrolling {
                for &(ox, oy, c) in &[
                    (meta_shadow_dx, meta_shadow_dy, shadow_meta),
                    (meta_shadow_dx * 0.2, meta_shadow_dy * 0.6, shadow_meta_soft),
                ] {
                    theme::text_in(
                        ui.painter(),
                        ui,
                        artist_rect
                            .shrink2(vec2(3.0, 0.0))
                            .translate(vec2(ox, oy)),
                        artist_text,
                        13.0,
                        c,
                    );
                }
            }
            if !meta_scrolling {
                theme::text_in(
                    ui.painter(),
                    ui,
                    artist_rect.shrink2(vec2(3.0, 0.0)),
                    artist_text,
                    13.0,
                    if artist_hover {
                        self.on_media()
                    } else {
                        meta_color
                    },
                );
            }
            if interactive
                && ui
                    .interact(
                        artist_rect,
                        ui.scope_id().with(("playing_artist_click", index)),
                        Sense::click(),
                    )
                    .clicked()
            {
                detail_request = Some((DetailKind::Artist, artist_text.to_string()));
            }

            if !album.trim().is_empty() {
                if info_shadow > 0.01 && !meta_scrolling {
                    for &(ox, oy, c) in &[
                        (meta_shadow_dx, meta_shadow_dy, shadow_meta),
                        (meta_shadow_dx * 0.2, meta_shadow_dy * 0.6, shadow_meta_soft),
                    ] {
                        theme::text_in(
                            ui.painter(),
                            ui,
                            sep_rect.translate(vec2(ox, oy)),
                            sep,
                            13.0,
                            c,
                        );
                    }
                }
                if !meta_scrolling {
                    theme::text_in(ui.painter(), ui, sep_rect, sep, 13.0, meta_color);
                }
                if album_rect.width() > 8.0 {
                    let album_hover = interactive
                        && ui
                            .interact(
                                album_rect,
                                ui.scope_id().with(("playing_album", index)),
                                Sense::click(),
                            )
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text("查看该专辑")
                            .hovered();
                    if album_hover {
                        ui.painter()
                            .rect_filled(album_rect, theme::RADIUS_SM, p.hover_wash());
                    }
                    if info_shadow > 0.01 && !meta_scrolling {
                        for &(ox, oy, c) in &[
                            (meta_shadow_dx, meta_shadow_dy, shadow_meta),
                            (meta_shadow_dx * 0.2, meta_shadow_dy * 0.6, shadow_meta_soft),
                        ] {
                            theme::text_in(
                                ui.painter(),
                                ui,
                                album_rect
                                    .shrink2(vec2(3.0, 0.0))
                                    .translate(vec2(ox, oy)),
                                album_text,
                                13.0,
                                c,
                            );
                        }
                    }
                    if !meta_scrolling {
                        theme::text_in(
                            ui.painter(),
                            ui,
                            album_rect.shrink2(vec2(3.0, 0.0)),
                            album_text,
                            13.0,
                            if album_hover {
                                self.on_media()
                            } else {
                                meta_color
                            },
                        );
                    }
                    if interactive
                        && ui
                            .interact(
                                album_rect,
                                ui.scope_id().with(("playing_album_click", index)),
                                Sense::click(),
                            )
                            .clicked()
                    {
                        detail_request = Some((DetailKind::Album, album_text.to_string()));
                    }
                }
            }
        });
        if let Some((kind, value)) = detail_request {
            self.queue_detail(kind, &value);
        }

        // 歌词区：宽屏严格限制在专辑封面的上下边之间，当前播放行落在封面正中；
        // 窄屏封面在上、歌词在下，仍占满歌词区剩余高度。几何已在前面算出。
        if body.height() > 60.0 {
            // 与歌曲信息共用 slide_dy，整组从舞台底部一起滑入 / 滑出。
            ui.scope(|ui| {
                ui.set_clip_rect(stage);
                self.draw_lyrics_page(ui, body, stage, index, active_y, slide_dy);
            });
        }
    }

    /// 播放页大封面：应用「专辑封面设置」里的圆角 / 投影 / 淡出遮罩 / 鼠标视差 /
    /// 切歌过渡（淡入淡出、滑动）。占位封面同样遵循这些效果。
    fn draw_stage_cover(&mut self, ui: &egui::Ui, rect: Rect, index: usize) {
        use crate::core::album_art::AlbumSwitch;
        if rect.width() <= 1.0 || rect.height() <= 1.0 {
            return;
        }
        let cfg = self.config.album_art.clone();

        // 鼠标视差：悬停封面时跟随指针做平滑 3D 倾斜，移出后回正。
        let target = if cfg.parallax_enabled {
            ui.input(|i| i.pointer.hover_pos())
                .filter(|p| rect.contains(*p))
                .map(|p| {
                    egui::vec2(
                        ((p.x - rect.center().x) / (rect.width() * 0.5)).clamp(-1.0, 1.0),
                        ((p.y - rect.center().y) / (rect.height() * 0.5)).clamp(-1.0, 1.0),
                    )
                })
                .unwrap_or(egui::Vec2::ZERO)
        } else {
            egui::Vec2::ZERO
        };
        let smooth = (1.0 - (-self.dt.max(0.0) * 10.0).exp()).clamp(0.0, 1.0);
        self.cover_tilt += (target - self.cover_tilt) * smooth;
        if self.cover_tilt.length_sq() < 1e-6 {
            self.cover_tilt = egui::Vec2::ZERO;
        }
        let strength = cfg.parallax_strength.clamp(0.0, 100.0) / 100.0;
        let tilt = (self.cover_tilt.length_sq() > 1e-6)
            .then_some((self.cover_tilt.x * strength, self.cover_tilt.y * strength));

        let short = rect.width().min(rect.height());
        let radius = short * cfg.corner_radius_pct.clamp(0.0, 100.0) / 200.0;

        // 封面投影：强度越高，扩散范围与浓度越大。
        if cfg.shadow_strength > 0.5 {
            let amount = cfg.shadow_strength.clamp(0.0, 100.0) / 100.0;
            let spread = short * (0.015 + 0.085 * amount);
            let alpha = (amount * 165.0).clamp(24.0, 190.0) as u8;
            theme::soft_shadow_f32(
                ui.painter(),
                rect,
                radius,
                spread,
                short * 0.02,
                theme::with_alpha(Color32::BLACK, alpha),
            );
        }

        let fade = cfg.fade_mask_enabled.then(|| cfg.fade_params());
        let p = theme::ease_in_out(self.cover_switch_t.clamp(0.0, 1.0));
        let from = self
            .cover_switch_from
            .filter(|_| self.cover_switch_t < 1.0 && cfg.switch_animation != AlbumSwitch::None);
        match (cfg.switch_animation, from) {
            (AlbumSwitch::Crossfade, Some(prev)) if prev != index => {
                // 旧封面淡出、新封面淡入，两层都沿用同一圆角 / 遮罩 / 视差。
                let painter = ui.painter().clone();
                self.draw_album_cover_styled(
                    ui, &painter, rect, prev, radius, 1.0 - p, fade, tilt,
                );
                self.draw_album_cover_styled(ui, &painter, rect, index, radius, p, fade, tilt);
            }
            (AlbumSwitch::Slide, Some(prev)) if prev != index => {
                // 旧封面留在原位，新封面从切歌方向滑入并裁剪在封面框内。
                let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                self.draw_album_cover_styled(
                    ui, &painter, rect, prev, radius, 1.0, fade, tilt,
                );
                let dir = if self.aurora_dir < 0 { -1.0 } else { 1.0 };
                let dx = dir * (1.0 - p) * rect.width();
                let incoming = rect.translate(egui::vec2(dx, 0.0));
                self.draw_album_cover_styled(ui, &painter, incoming, index, radius, 1.0, fade, tilt);
            }
            _ => {
                let painter = ui.painter().clone();
                self.draw_album_cover_styled(ui, &painter, rect, index, radius, 1.0, fade, tilt);
            }
        }
    }

    /// 按专辑封面设置绘制单张封面（纹理或渐变占位）。
    #[allow(clippy::too_many_arguments)]
    fn draw_album_cover_styled(
        &mut self,
        ui: &egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        index: usize,
        radius: f32,
        opacity: f32,
        fade: Option<[f32; 4]>,
        tilt: Option<(f32, f32)>,
    ) {
        let Some(track) = self.tracks.get(index) else {
            return;
        };
        let path = track.path.clone();
        let bytes = track.cover_bytes.as_deref();
        let max_side = rect.width().max(rect.height()) * ui.pixels_per_point();
        let texture = self.covers.get_or_load(ui.ctx(), &path, bytes, max_side);
        let texture_id = texture.as_ref().map(|t| t.id());
        let placeholder = if texture_id.is_none() {
            let title = self.track_title(index);
            let base = theme::cover_color(&title, self.accent);
            let shade = theme::mix(base, Color32::from_rgb(12, 14, 18), 0.35);
            let initial = title.chars().next().unwrap_or('♪').to_string();
            Some((base, shade, initial))
        } else {
            None
        };
        theme::paint_album_art(
            painter,
            rect,
            texture_id,
            radius,
            fade,
            tilt,
            opacity,
            placeholder.as_ref().map(|(a, b, _)| (*a, *b)),
        );
        if let Some((_, _, initial)) = placeholder {
            let mask = fade
                .map(|f| theme::album_fade_factor(0.5, 0.5, f))
                .unwrap_or(1.0);
            let alpha = opacity.clamp(0.0, 1.0) * mask;
            if alpha > 0.01 {
                let size = (rect.width() * 0.34).clamp(13.0, 92.0);
                theme::text_center(
                    painter,
                    ui,
                    rect,
                    &initial,
                    size,
                    theme::with_opacity(Color32::WHITE, 220.0 / 255.0 * alpha),
                );
            }
        }
    }

    /// 播放页歌词：当前行居中放大并逐字染色，上下渐隐。
    /// `rect`：歌词静止布局；`clip`：舞台裁剪区；`slide_dy`：整组垂直滑移量。
    /// `active_y`：当前播放行的垂直锚点（宽屏为专辑封面中心线）。
    fn draw_lyrics_page(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        clip: Rect,
        index: usize,
        active_y: f32,
        slide_dy: f32,
    ) {
        // 歌词完整样式（对齐 BetterLyrics LyricsStyleSettings）：颜色 / 字号 / 字重 /
        // 透明度 / 对齐 / 方向 / 布局 / 行距一次解析，绘制层只消费此结构。
        self.ensure_bar_colors();
        let seed = self
            .theme_colors()
            .map(|c| c.aurora[0])
            .unwrap_or_else(|| self.accent());
        let visual =
            theme::LyricVisual::resolve(&self.config, self.dark(), seed, self.sing_color());
        let on_media = self.on_media();
        let blur_others = visual.blur_others;
        let blur_strength = visual.blur_strength;

        // 右键歌词区域：弹出小菜单，可选「曲目匹配」或「播放页/歌词设置」。
        // 滑移后的歌词可视区：交互与绘制裁剪都跟整组一起走。
        let visible = lyrics_visible_rect(rect, clip, slide_dy);
        // 播放页全局右键（UI-123）：整页任意非浮层区域都可唤起右键菜单，
        // 不再局限于歌词可视区。队列等浮层盖在上方时由浮层自己的菜单处理。
        let menu_pos = ui.input(|i| {
            if i.pointer.secondary_clicked() {
                i.pointer
                    .interact_pos()
                    .filter(|pos| !self.pointer_in_overlay(*pos))
            } else {
                None
            }
        });
        if let Some(pos) = menu_pos {
            self.lyric_ctx_menu = Some(pos);
        }
        // 歌词区整体的悬停命中（让右键区域有反馈，但不抢逐行点击）
        let _lyrics_area = ui.interact(visible, Id::unique("lyrics_area_hit"), Sense::hover());

        if self.tracks[index].lyrics.is_empty() {
            let empty_min = rect.min + vec2(0.0, slide_dy);
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(empty_min, vec2(rect.width(), 26.0)),
                "这首歌还没有歌词",
                13.5,
                self.on_media(),
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(empty_min.x, empty_min.y + 28.0),
                    vec2(rect.width(), 20.0),
                ),
                "右键歌词 → 在线匹配 → 歌词，或把同名 .lrc 放到音频旁边",
                11.2,
                theme::with_alpha(self.on_media_muted(), 210),
            );
            return;
        }

        // 行高与字号跟随窗口：大窗口不再卡在 58px 行高 / 22px 字的上限。
        // 行距语义（对齐 BetterLyrics）：行高 = 字号 × (1 + 整体行距)，
        // 字号独立由 base_line_h 派生——行距 0 时行高刚好容纳字号，不会被裁；
        // 调行距只改行与行的间距，不改字大小。
        let base_line_h = (rect.height() / 8.2).clamp(34.0, 84.0);
        let focus_size = lyrics::view::font_size(base_line_h, 0.0, true, 1.0);
        let size_ref = if visual.dynamic_font {
            focus_size
        } else {
            visual.font_size
        };
        let fixed = visual.layout_mode == crate::core::lyric_style::LayoutMode::FixedRows;
        let mut line_h = if fixed {
            // 固定行：把歌词区等分成 N 个槽位，每行严格落在一个槽里，不随滚动漂移。
            rect.height() / visual.fixed_row_count.max(1) as f32
        } else {
            size_ref * (1.0 + visual.line_spacing)
        };
        // 保底：任何情况下行高不小于焦点字号，杜绝行距调最小时文字被裁。
        line_h = line_h.max(focus_size * 1.05);
        let vertical = visual.orientation == crate::core::lyric_style::LayoutOrientation::Vertical;
        let fixed_count = visual.fixed_row_count.max(1) as f32;
        // 列宽/列距：竖排时「整体行间距」对应句与句左右列距（固定行=等分列宽）；横排保留原命中宽度。
        let col_w = if vertical {
            if fixed {
                (rect.width() / fixed_count).max(1.0)
            } else {
                (size_ref * (1.0 + visual.line_spacing)).max(size_ref * 1.05)
            }
        } else {
            size_ref * 1.35
        };
        // 当前行锚点：连续模式用原有封面中心对齐；固定行模式按槽位与当前行位置计算。
        let center_y = if fixed {
            let count = visual.fixed_row_count.max(1) as f32;
            let slot = (visual.fixed_row_playing_position as f32).min(count);
            rect.top() + (slot - 0.5) / count * rect.height()
        } else {
            // 顶部位置百分比：50% 时等价于原封面中心对齐
            let pct = (visual.top_offset as f32 / 100.0 - 0.5) * 2.0; // 50%→0
            active_y + pct * rect.height() * 0.35
        };
        // 借用歌词而非整表克隆：每帧复制几百行（每行含 String 与逐字时间轴）
        // 是持续的堆分配开销。绘制期间不再改动 self，借用即可覆盖整段。
        let lines = &self.tracks[index].lyrics;
        // 固定行模式：把滚动位置锁到整数行，让歌词严格落在等分槽位里，不再平滑漂移。
        let pos = if fixed {
            self.lyric_pos.round()
        } else {
            self.lyric_pos
        };
        // ---- 竖排换行布局：自动换行开启时，一列放不下的长句拆成多列向左侧续排，
        // 字号与横排一致不再按句长压缩（仅关闭自动换行时才单列缩放适配）。
        let v_auto_wrap = vertical && visual.auto_wrap;
        let v_cell_h = (size_ref * (1.0 + visual.letter_spacing).max(0.7)).max(1.0);
        let v_chars_per_col = if v_auto_wrap {
            (((rect.height() - 12.0) / v_cell_h).floor() as usize).max(1)
        } else {
            usize::MAX
        };
        let mut v_cols: Vec<usize> = Vec::new();
        let mut v_centers: Vec<f32> = Vec::new();
        let mut v_anchor_x = rect.center().x;
        let mut v_ref_col = 0.0_f32;
        if vertical {
            v_cols.reserve(lines.len());
            v_centers.reserve(lines.len());
            let mut acc = 0usize;
            for line in lines.iter() {
                let n = line.text.chars().count().max(1);
                let cols = if v_auto_wrap {
                    (n + v_chars_per_col - 1) / v_chars_per_col
                } else {
                    1
                };
                v_cols.push(cols.max(1));
                v_centers.push(acc as f32 + cols as f32 / 2.0);
                acc += cols;
            }
            if fixed {
                // 竖排固定列：播放行整块落在第 N 列槽位中心，槽宽=列宽。
                let slot = (visual.fixed_row_playing_position.max(1) as f32).min(fixed_count);
                v_anchor_x = rect.left() + (slot - 0.5) / fixed_count * rect.width();
                let idx = (pos.round() as usize).min(lines.len().saturating_sub(1));
                v_ref_col = v_centers[idx];
            } else {
                // 竖排连续：播放行纵向位置（1~99%）控制当前列在歌词区水平方向的位置，50% 居中。
                let pct = (visual.top_offset as f32 / 100.0 - 0.5) * 2.0;
                v_anchor_x = rect.center().x + pct * rect.width() * 0.35;
                v_ref_col = line_pos_to_col(pos, &v_centers);
            }
        }
        // 竖排列坐标 → 屏幕 X：连续模式跟 v_col_pos 平滑滚动，固定列模式锁到槽位。
        let v_col_x = |c: f32| v_anchor_x + (v_ref_col - c) * col_w;
        // ---- 横排自动换行布局：长句拆成多行，每一行当作独立行按行高/行距排布，
        // 行距调小也不会相互遮盖；续行同样参与滚动位置映射。
        let h_auto_wrap = !vertical && visual.auto_wrap && !fixed;
        let mut h_rows: Vec<Vec<String>> = Vec::new();
        let mut h_centers: Vec<f32> = Vec::new();
        let mut h_row_pos = 0.0_f32;
        if h_auto_wrap {
            h_rows.reserve(lines.len());
            h_centers.reserve(lines.len());
            let mut acc = 0usize;
            let max_w = (rect.width() - 14.0).max(40.0);
            for line in lines.iter() {
                let rows = theme::wrap_lyric_rows(
                    ui,
                    &line.text,
                    size_ref,
                    visual.weight_index,
                    visual.letter_spacing,
                    max_w,
                );
                let r = rows.len().max(1);
                h_centers.push(acc as f32 + r as f32 / 2.0);
                acc += r;
                h_rows.push(rows);
            }
            h_row_pos = line_pos_to_col(pos, &h_centers);
        }
        // 裁剪到歌词可视区（已随整组滑移），而不是整个舞台：拖动歌词时播放行会被
        // 拖离可视区，若只裁剪到舞台，红色扫色仍会画在歌词区外——压住信息头标题
        // 或溢出到底部（用户实测 bug）。visible 已 translate(slide_dy)，滑入途中
        // 歌词仍在 visible 内，裁剪不会误伤滑入动画。
        let painter = ui.painter().with_clip_rect(visible);
        // 可见行范围：竖排或横排换行后行数不固定，统一遍历所有行再按位置剔除。
        let (first, last) = if vertical || h_auto_wrap {
            (0usize, lines.len())
        } else {
            let half_rows = (rect.height() / 2.0 / line_h).ceil() + 1.0;
            let first = ((pos - half_rows).floor().max(0.0)) as usize;
            let last = ((pos + half_rows).ceil() as usize + 1).min(lines.len());
            (first, last)
        };
        let mut seek: Option<Duration> = None;
        // 拖拽步距：横排按行高（纵向），竖排按列宽（横向）。
        let drag_step = if vertical { col_w } else { line_h };
        // 歌词拖拽预览：按下即冻结自动跟随，拖动按行距换算滚动位置；
        // 松手后由 advance_lyrics 在短暂停顿后恢复跟随当前播放行。
        let (press_origin, pointer_pos, primary_down, primary_released) = ui.input(|i| {
            (
                i.pointer.press_origin(),
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
            )
        });
        if let Some(origin) =
            press_origin.filter(|pos| visible.contains(*pos) && !self.pointer_in_overlay(*pos))
            && primary_down
            && !self.lyric_ctx_menu.is_some()
            && !self.lyric_drag_active
        {
            self.lyric_drag_active = true;
            self.lyric_drag_moved = false;
            self.lyric_drag_last_y = origin.y;
            self.lyric_drag_last_x = origin.x;
            self.lyric_drag_idle_at = None;
            self.lyric_previewing = true;
            self.lyric_rebounding = false;
        }
        if self.lyric_drag_active {
            if let Some(pos) = pointer_pos {
                let delta = if vertical {
                    pos.x - self.lyric_drag_last_x
                } else {
                    pos.y - self.lyric_drag_last_y
                };
                if delta.abs() > 0.5 {
                    // 内容跟手：横排向下拖回看更早歌词；竖排从右往左读，向左拖回看更早歌词。
                    if vertical && !v_centers.is_empty() {
                        // 竖排按连续列坐标拖动，自动换行后每行占多列也能准确跟手。
                        let c_min = v_centers[0];
                        let c_max = v_centers[v_centers.len() - 1];
                        let c = (line_pos_to_col(self.lyric_pos, &v_centers) + delta / col_w)
                            .clamp(c_min, c_max);
                        self.lyric_pos =
                            col_to_line_pos(c, &v_centers).clamp(0.0, (lines.len() - 1) as f32);
                    } else if h_auto_wrap && !h_centers.is_empty() {
                        // 横排自动换行后按「行槽」拖动：续行也占独立行高，跟手不跳。
                        let r_min = h_centers[0];
                        let r_max = h_centers[h_centers.len() - 1];
                        let r = (line_pos_to_col(self.lyric_pos, &h_centers)
                            - delta / line_h.max(1.0))
                        .clamp(r_min, r_max);
                        self.lyric_pos =
                            col_to_line_pos(r, &h_centers).clamp(0.0, (lines.len() - 1) as f32);
                    } else {
                        let signed = -delta;
                        self.lyric_pos = (self.lyric_pos + signed / drag_step)
                            .clamp(0.0, (lines.len() - 1) as f32);
                    }
                    self.lyric_drag_moved = true;
                }
                if vertical {
                    self.lyric_drag_last_x = pos.x;
                } else {
                    self.lyric_drag_last_y = pos.y;
                }
            }
            if !primary_down || primary_released {
                self.lyric_drag_active = false;
                self.lyric_drag_idle_at = Some(std::time::Instant::now());
            }
        }

        // 当前播放时刻（含歌词偏移），用于逐字时间轴命中判断
        let lyric_pos_secs = {
            let offset = self.active_lyric_offset();
            self.seek_secs.max(0.0) + offset
        };
        let now = Duration::from_secs_f32(lyric_pos_secs.max(0.0));
        // 当前行必须按真实时间取，不能用平滑的 lyric_pos：拖动进度时平滑值还在
        // 半路，会让「高亮行」与「扫色进度」错开一行，看起来像整行忽然变色。
        let active_line = lyrics::active_index(lines, now).unwrap_or(0);
        // 视觉焦点行 = 小数滚动位置取整：正中间那句永远最大最清晰。
        // 拖拽预览时 pos 跟着手指走，原来的播放句被拖离中心后自然缩小、虚化。
        let focus_line = pos.round() as usize;
        // 拖拽预览 / 停手冷却期：按 BetterLyrics 的鼠标滚动规则，关闭模糊与距离淡出，
        // 只保留中心行放大，所有行保持清晰，松手回弹后再恢复景深。
        let drag_preview = self.lyric_previewing;

        // 逐行命中检测：只用于 hover 手型与「点击该行跳转播放」，不绘制任何背景框。
        for (i, line) in lines.iter().enumerate().take(last).skip(first) {
            let distance = (i as f32 - pos).abs();
            let fade = (1.0 - distance / 3.4).clamp(0.0, 1.0);
            let hit = if vertical {
                // 竖排：整行（含自动换行的续列）作为一个可点击块，按列坐标定位。
                let cols = v_cols.get(i).copied().unwrap_or(1).max(1) as f32;
                let cx = v_col_x(v_centers[i]);
                let half = cols * col_w / 2.0;
                let edge = ((cx + half - visible.left()) / 76.0)
                    .min((visible.right() - (cx - half)) / 76.0)
                    .clamp(0.0, 1.0);
                if edge <= 0.05 || fade <= 0.05 {
                    continue;
                }
                Rect::from_min_max(
                    pos2(cx - half + 1.0, rect.top() + slide_dy),
                    pos2(cx + half - 1.0, rect.bottom() + slide_dy),
                )
                .intersect(visible)
            } else {
                // 横排自动换行时整块（含续行）按行槽定位，命中区域覆盖全部续行。
                let rows = if h_auto_wrap {
                    h_rows.get(i).map(|r| r.len()).unwrap_or(1).max(1) as f32
                } else {
                    1.0
                };
                let delta_rows = if h_auto_wrap {
                    h_centers[i] - h_row_pos
                } else {
                    i as f32 - pos
                };
                let cy = center_y
                    + delta_rows * line_h
                    + lyrics::view::stagger_lag(delta_rows.abs(), self.lyric_velocity, line_h)
                    + slide_dy;
                let cx = rect.center().x;
                let half_h = rows * line_h / 2.0;
                let edge = ((cy + half_h - visible.top()) / 76.0)
                    .min((visible.bottom() - (cy - half_h)) / 76.0)
                    .clamp(0.0, 1.0);
                if edge <= 0.05 || fade <= 0.05 {
                    continue;
                }
                Rect::from_center_size(
                    pos2(cx, cy),
                    vec2(rect.width() - 6.0, (rows * line_h - 6.0).max(line_h - 6.0)),
                )
                .intersect(visible)
            };
            if !hit.is_positive() {
                continue;
            }
            let response = ui.interact(hit, ui.scope_id().with(("lyric", i)), Sense::click());
            if response.hovered() {
                response.clone().on_hover_cursor(CursorIcon::PointingHand);
            }
            // 拖拽结束这一帧的 clicked 不算点歌；再次点击某一行才从该行播放。
            if response.clicked() && !self.lyric_drag_moved {
                seek = Some(line.time);
            }
        }

        for i in first..last {
            let delta = i as f32 - pos;
            let is_focus = i == focus_line;
            // 竖排：整行中心列坐标按「累计列 + 平滑列位置」计算（换行后一行可占多列）；
            // 横排：普通模式按行号，自动换行模式按「累计行槽」（续行也占独立行高）。
            let (cx, cy, out_of_view, edge) = if vertical {
                let cols = v_cols.get(i).copied().unwrap_or(1).max(1) as f32;
                let cx = v_col_x(v_centers[i]);
                let cy = rect.center().y + slide_dy;
                let half = cols * col_w / 2.0;
                let out = cx + half < visible.left() - col_w * 0.5
                    || cx - half > visible.right() + col_w * 0.5;
                let edge = ((cx + half - visible.left()) / 76.0)
                    .min((visible.right() - (cx - half)) / 76.0)
                    .clamp(0.0, 1.0);
                (cx, cy, out, edge)
            } else {
                let (rows, delta_rows) = if h_auto_wrap {
                    let r = h_rows.get(i).map(|v| v.len()).unwrap_or(1).max(1) as f32;
                    (r, h_centers[i] - h_row_pos)
                } else {
                    (1.0, delta)
                };
                let cy = center_y
                    + delta_rows * line_h
                    + lyrics::view::stagger_lag(delta_rows.abs(), self.lyric_velocity, line_h);
                let vy = cy + slide_dy;
                let half = rows * line_h / 2.0;
                let out = vy + half < visible.top() - line_h
                    || vy - half > visible.bottom() + line_h;
                let edge = ((vy + half - visible.top()) / 76.0)
                    .min((visible.bottom() - (vy - half)) / 76.0)
                    .clamp(0.0, 1.0);
                (rect.center().x, cy, out, edge)
            };
            if out_of_view {
                continue;
            }
            let distance = delta.abs();
            // QQ 音乐式渐隐：越远离中心越淡，未播放（下方）与已播放（上方）都渐隐。
            let fade = (1.0 - distance / 3.4).clamp(0.0, 1.0);
            // 视图模型：正中间那句明显更大更清晰，上下行按到中心的距离平滑缩小、
            // 变糊、变淡；拖拽时播放句离开中心也会跟着变小变虚。
            // 字号：动态字号沿用窗口派生，静态字号用设置的绝对像素（BetterLyrics 原文字号）。
            let base_size = if visual.dynamic_font {
                // 字号基准取未乘行距的 base_line_h：行距只拉开行距、不改字大小。
                lyrics::view::font_size(base_line_h, distance, is_focus, 1.0)
            } else if is_focus {
                visual.font_size
            } else {
                visual.font_size * 0.55
            };
            // 自动换行开启时与横排一致：不压缩字号，长句靠换行（竖排拆成左侧续列）；
            // 仅关闭自动换行时才做单列缩放适配，保证长句不溢出。
            let size = if vertical {
                if visual.auto_wrap {
                    base_size
                } else {
                    theme::vertical_lyric_fit_size(
                        ui,
                        &lines[i].text,
                        visual.weight_index,
                        visual.letter_spacing,
                        base_size,
                        rect.height() - 12.0,
                    )
                }
            } else if visual.auto_wrap {
                base_size
            } else {
                theme::fitted_size(
                    ui,
                    &lines[i].text,
                    base_size,
                    rect.width() - 14.0,
                    if is_focus { 0.62 } else { 0.52 },
                )
            };
            let frosted = blur_others && blur_strength > 0.0 && !is_focus && !drag_preview;
            let (view_alpha, view_blur) = if drag_preview {
                (edge, 0.0)
            } else {
                lyrics::view::visibility(distance, edge, blur_strength, is_focus)
            };
            let row_blur = if frosted && !drag_preview {
                view_blur
            } else {
                0.0
            };
            let alpha_float = if drag_preview {
                edge
            } else if frosted {
                view_alpha
            } else if is_focus {
                edge
            } else {
                edge * (0.30 + 0.70 * fade) * if blur_others { 0.62 } else { 1.0 }
            };
            let view_a = (alpha_float.clamp(0.0, 1.0) * 255.0) as u8;
            let base_color = if !drag_preview && !is_focus && blur_others && !frosted {
                theme::mix(visual.base, on_media, 0.35)
            } else {
                visual.base
            };
            // 左右交替（BetterLyrics LeftRight）：奇数行左、偶数行右，逐行交替，其余横排对齐原样传递。
            let line_align = if visual.alignment == crate::core::lyric_style::TextAlign::Justify {
                if i % 2 == 0 {
                    crate::core::lyric_style::TextAlign::Left
                } else {
                    crate::core::lyric_style::TextAlign::Right
                }
            } else {
                visual.alignment
            };
            // 竖排对齐方式：居中等直接传给绘制层；「上下交替」按行号解析成顶部 / 底部。
            let valign = match visual.vertical_alignment {
                crate::core::lyric_style::VerticalAlign::Alternate => {
                    if i % 2 == 0 {
                        crate::core::lyric_style::VerticalAlign::Top
                    } else {
                        crate::core::lyric_style::VerticalAlign::Bottom
                    }
                }
                other => other,
            };

            // 透明度：已播 / 未播档位乘到各自文字的 alpha 上。
            // 空间景深（view_a）叠加在其上，拖拽预览时保持清晰。
            let unplayed_a = |a: u8| ((a as f32 * visual.unplayed_opacity).clamp(0.0, 255.0)) as u8;
            let played_a = |a: u8| ((a as f32 * visual.played_opacity).clamp(0.0, 255.0)) as u8;

            // 正在播放的行无论是否处于视觉焦点、是否在拖拽预览，都保留逐字扫色；
            // 其余行统一用底色 + 未播透明度，焦点行给满 alpha。
            let (paint, progress_opt, draw_blur) = if i == active_line {
                let focus_a = if is_focus { 235 } else { view_a };
                let line_end = lines
                    .get(i + 1)
                    .map(|next| next.time)
                    .unwrap_or(lines[i].time + Duration::from_secs(6));
                let word = lyrics::word_progress(&lines[i], now, line_end);
                let progress = if let Some(progress) = word {
                    progress
                } else {
                    let span = line_end
                        .saturating_sub(lines[i].time)
                        .as_secs_f32()
                        .max(0.4);
                    (now.saturating_sub(lines[i].time).as_secs_f32() / span).clamp(0.0, 1.0)
                };
                let paint = theme::LyricPaint {
                    base: visual.unplayed,
                    active: visual.played,
                    stroke: if i <= active_line {
                        visual.played_stroke
                    } else {
                        visual.unplayed_stroke
                    },
                    base_alpha: unplayed_a(focus_a),
                    active_alpha: played_a(focus_a),
                    stroke_alpha: focus_a,
                };
                (paint, Some(progress), 0.0)
            } else {
                let a = if is_focus { 235 } else { view_a };
                let paint = theme::LyricPaint {
                    base: base_color,
                    active: base_color,
                    stroke: visual.unplayed_stroke,
                    base_alpha: unplayed_a(a),
                    active_alpha: unplayed_a(a),
                    // 非当前行描边随未播透明度一起淡出（浅色主题深色描边不会比字更抢眼）。
                    stroke_alpha: unplayed_a(a),
                };
                (paint, None, if is_focus { 0.0 } else { row_blur })
            };

            if vertical {
                // 竖排绘制：从右向左逐列排布（第 0 列在整行最右，自动换行的续列向左展开），
                // 每列顶端对齐；整行扫色进度按字符区间分摊到各列，跨列连续推进。
                let chars: Vec<char> = lines[i].text.chars().collect();
                let n_chars = chars.len();
                let cols = v_cols.get(i).copied().unwrap_or(1).max(1);
                // 多列时各列尽量均分字数（平衡换行），既不超列高，也避免末列只剩一两个字。
                let per_col = if v_auto_wrap {
                    (n_chars + cols - 1) / cols
                } else {
                    n_chars.max(1)
                };
                for k in 0..cols {
                    let c0 = (k * per_col).min(n_chars);
                    let c1 = ((k + 1) * per_col).min(n_chars);
                    if c0 >= c1 {
                        break;
                    }
                    let chunk: String = chars[c0..c1].iter().collect();
                    let cx_k = cx + ((cols as f32 - 1.0) / 2.0 - k as f32) * col_w;
                    let region_k = Rect::from_center_size(
                        pos2(cx_k, cy),
                        vec2(col_w - 4.0, rect.height() - 8.0),
                    );
                    let progress_k = progress_opt.map(|p| {
                        let len = (c1 - c0) as f32;
                        ((p * n_chars as f32 - c0 as f32) / len).clamp(0.0, 1.0)
                    });
                    theme::draw_lyric_line(
                        &painter,
                        ui,
                        region_k,
                        &chunk,
                        size,
                        visual.weight_index,
                        paint,
                        progress_k,
                        line_align,
                        valign,
                        true,
                        visual.stroke_width,
                        draw_blur,
                        visual.letter_spacing,
                        visual.auto_wrap,
                    );
                }
            } else if h_auto_wrap {
                // 横排自动换行：把拆出的每一行当作独立行，以 line_h（随整体行间距变化）为行距，
                // 整块围绕该句中心上下对称排布；扫色进度按字符区间分摊到各续行。
                let rows = &h_rows[i];
                let row_count = rows.len().max(1);
                let total_chars: usize = rows.iter().map(|r| r.chars().count()).sum::<usize>().max(1);
                let mut char_cursor = 0usize;
                for (r, row_text) in rows.iter().enumerate() {
                    let row_len = row_text.chars().count();
                    if row_len == 0 {
                        continue;
                    }
                    let row_y = cy + slide_dy
                        + (r as f32 - (row_count as f32 - 1.0) / 2.0) * line_h;
                    let region = Rect::from_center_size(
                        pos2(rect.center().x, row_y),
                        vec2(rect.width() - 10.0, line_h),
                    );
                    let progress_r = progress_opt.map(|p| {
                        let len = row_len.max(1) as f32;
                        ((p * total_chars as f32 - char_cursor as f32) / len).clamp(0.0, 1.0)
                    });
                    theme::draw_lyric_line(
                        &painter,
                        ui,
                        region,
                        row_text,
                        size,
                        visual.weight_index,
                        paint,
                        progress_r,
                        line_align,
                        valign,
                        false,
                        visual.stroke_width,
                        draw_blur,
                        visual.letter_spacing,
                        false,
                    );
                    char_cursor += row_len;
                }
            } else {
                // 横排（单行或固定行内由绘制层处理）：整行作为一条区域绘制。
                let region = Rect::from_center_size(
                    pos2(cx, cy + slide_dy),
                    vec2(rect.width() - 10.0, line_h),
                );
                theme::draw_lyric_line(
                    &painter,
                    ui,
                    region,
                    &lines[i].text,
                    size,
                    visual.weight_index,
                    paint,
                    progress_opt,
                    line_align,
                    valign,
                    false,
                    visual.stroke_width,
                    draw_blur,
                    visual.letter_spacing,
                    visual.auto_wrap,
                );
            }
        }

        if let Some(position) = seek {
            self.pending_seek = Some(position);
            self.seek_secs = position.as_secs_f32();
        }
    }
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Rect::from_min_max(
        pos2(mix(a.left(), b.left()), mix(a.top(), b.top())),
        pos2(mix(a.right(), b.right()), mix(a.bottom(), b.bottom())),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        INFO_COVER_GAP, INFO_HEADER_H, col_to_line_pos, info_header_top, lerp_rect,
        line_pos_to_col, lyric_active_center_y, lyrics_body_rect, lyrics_visible_rect,
    };
    use crate::egui::{Rect, pos2};

    #[test]
    fn vertical_column_mapping_matches_single_column_and_wraps() {
        // 单列：centers[i] = i + 0.5，映射结果等价于旧版 pos + 0.5
        let single = [0.5_f32, 1.5, 2.5];
        assert!((line_pos_to_col(0.0, &single) - 0.5).abs() < 1e-6);
        assert!((line_pos_to_col(1.25, &single) - 1.75).abs() < 1e-6);
        // 多列：第 1 行占 2 列 → centers = [0.5, 2.0, 3.0]
        let wrapped = [0.5_f32, 2.0, 3.0];
        assert!((line_pos_to_col(0.0, &wrapped) - 0.5).abs() < 1e-6);
        assert!((line_pos_to_col(1.0, &wrapped) - 2.0).abs() < 1e-6);
        assert!((line_pos_to_col(2.0, &wrapped) - 3.0).abs() < 1e-6);
        // 行 0→1 之间有 1.5 列间距，中点落在 1.25；行 1→2 之间只有 1 列，中点 2.5
        assert!((line_pos_to_col(0.5, &wrapped) - 1.25).abs() < 1e-6);
        assert!((line_pos_to_col(1.5, &wrapped) - 2.5).abs() < 1e-6);
        // 逆映射应与正映射互逆
        for pos in [0.0_f32, 0.3, 1.0, 1.7, 2.0] {
            let col = line_pos_to_col(pos, &wrapped);
            let back = col_to_line_pos(col, &wrapped);
            assert!((back - pos).abs() < 1e-4, "pos={pos} 往返不一致：{back}");
        }
    }

    #[test]
    fn cover_flight_start_and_end_match_both_covers() {
        // t=0 必须正好是播放条小封面，t=1 必须正好是舞台大封面，
        // 这样展开起飞与收起落位都不会出现尺寸或位置跳变。
        let small = Rect::from_center_size(pos2(43.0, 700.0), crate::egui::vec2(56.0, 56.0));
        let large = Rect::from_center_size(pos2(300.0, 300.0), crate::egui::vec2(400.0, 400.0));
        assert_eq!(lerp_rect(small, large, 0.0), small);
        assert_eq!(lerp_rect(small, large, 1.0), large);
        let mid = lerp_rect(small, large, 0.5);
        assert!(mid.width() > small.width() && mid.width() < large.width());
    }

    #[test]
    fn info_header_bottom_aligns_cover_top_with_gap() {
        let cover_top = 300.0;
        let top = info_header_top(cover_top, 40.0);
        // 信息头顶边 = 封面顶边 - 间距 - 块高
        assert!((top - (cover_top - INFO_COVER_GAP - INFO_HEADER_H)).abs() < 0.001);
        // 块底边 = 封面顶边 - 间距，即底边对齐封面顶边并留有间距
        let bottom = top + INFO_HEADER_H;
        assert!((bottom - (cover_top - INFO_COVER_GAP)).abs() < 0.001);
        assert!((cover_top - bottom - INFO_COVER_GAP).abs() < 0.001);
    }

    #[test]
    fn info_header_clamps_to_stage_top() {
        // 封面顶边离舞台上沿过近时，信息头不越过舞台上沿
        let top = info_header_top(50.0, 40.0);
        assert!(top >= 44.0, "信息头顶边不应越过舞台上沿，实际 {top}");
    }

    #[test]
    fn lyric_active_line_aligns_cover_center() {
        let body = Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 600.0));
        let cover_center = 250.0;
        let y = lyric_active_center_y(body, Some(cover_center));
        assert!(
            (y - cover_center).abs() < 0.001,
            "当前行应对齐封面中心线，实际 {y}"
        );
    }

    #[test]
    fn lyric_active_line_falls_back_to_body_center_when_narrow() {
        // 窄屏无封面中心锚点，退回歌词区中心
        let body = Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 600.0));
        let y = lyric_active_center_y(body, None);
        assert!(
            (y - body.center().y).abs() < 0.001,
            "窄屏应保持歌词区中心，实际 {y}"
        );
    }

    #[test]
    fn lyric_active_line_clamps_inside_body() {
        let body = Rect::from_min_max(pos2(0.0, 100.0), pos2(400.0, 180.0));
        // 封面中心落在歌词区上方很多，仍被钳制在区内（含 margin）
        let y = lyric_active_center_y(body, Some(-500.0));
        assert!(y >= body.top(), "当前行不得越出歌词区顶部，实际 {y}");
        assert!(y <= body.bottom(), "当前行不得越出歌词区底部，实际 {y}");
    }

    #[test]
    fn lyrics_visible_clip_bounds_scrolled_out_playback_line() {
        // 拖动歌词时播放行会跑出静止歌词区；绘制必须裁剪到 visible，
        // 否则红色扫色会越界压住标题/溢出封面。这里验证裁剪区：
        // 1) 静止时严格等于歌词区（在封面内）；
        // 2) 滑移后随整组移动，仍不越过舞台 clip；
        // 3) 跑出 visible 的行中心，确实落在裁剪区之外（应被裁掉）。
        let stage = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 700.0));
        let body = Rect::from_min_max(pos2(560.0, 130.0), pos2(960.0, 530.0));

        let still = lyrics_visible_rect(body, stage, 0.0);
        assert_eq!(still, body, "静止时裁剪区应等于歌词静止区");

        let shifted = lyrics_visible_rect(body, stage, 180.0);
        assert!(
            shifted.top() >= stage.top() && shifted.bottom() <= stage.bottom(),
            "滑移后裁剪区不得越过舞台"
        );

        // 假设播放行被拖到歌词区下边界之外（如截图里溢出到底部的红色行）。
        let row_center = body.bottom() + 20.0;
        assert!(
            row_center > still.top() && row_center > still.bottom(),
            "越界播放行中心必须落在裁剪区外，才能被 painter 裁掉"
        );
    }

    #[test]
    fn lyrics_viewport_stays_inside_cover_in_wide_layout() {
        let cover = Rect::from_min_max(pos2(100.0, 120.0), pos2(500.0, 520.0));
        let info = Rect::from_min_max(pos2(560.0, 200.0), pos2(900.0, 620.0));
        let body = lyrics_body_rect(cover, info, true);
        assert!(body.top() >= cover.top(), "歌词上边不得越过封面上边");
        assert!(body.bottom() <= cover.bottom(), "歌词下边不得越过封面下边");
        let active = lyric_active_center_y(body, Some(cover.center().y));
        assert!(
            (active - cover.center().y).abs() < 0.001,
            "当前播放行应落在封面正中，实际 {active}"
        );
    }
}
