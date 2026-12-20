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
        self.draw_cover(ui, drawn_cover, index, (10.0 + 6.0 * t) as u8);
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
        let title_size = 25.0;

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

        // 收起末段内容已滑出舞台，不再接收点击。
        let interactive = slide > 0.85;
        // 点击只记录意图，scope 结束后再切换集合，避免绘制中重建列表。
        let mut detail_request: Option<(DetailKind, String)> = None;
        ui.scope(|ui| {
            ui.set_clip_rect(stage);
            theme::text_aligned(
                ui.painter(),
                ui,
                title_rect,
                &title,
                title_size,
                true,
                self.on_media(),
                egui::Align2::LEFT_CENTER,
            );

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
                theme::text_in(ui.painter(), ui, sep_rect, sep, 13.0, meta_color);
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
        // 歌词颜色 / 字号 / 字重可在右键设置窗口调整，配置为空时用默认值。
        // 扫色走统一解析，与播放条完全一致（见 MusicApp::sing_color）。
        self.ensure_bar_colors();
        // 歌词样式共享 API（UI-124）：底色 / 扫色 / 字号 / 字重 / 模糊一次聚合，
        // 与播放条卡拉 OK 与设置窗口预览共用同一解析，所见即所得、两处完全一致。
        let style = theme::LyricStyle::from_config(&self.config, self.dark(), self.sing_color());
        let sing_color = style.sing_color;
        let custom_base = style.base_color;
        let on_media = self.on_media();
        let font_scale = style.font_scale;
        let lyric_bold = style.bold;
        let blur_others = style.blur_others;
        let blur_strength = style.blur_strength;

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

        // 行高与字号跟随窗口：大窗口不再卡在 58px 行高 / 22px 字的上限
        let line_h = (rect.height() / 8.2).clamp(34.0, 84.0);
        let center_y = active_y;
        let pos = self.lyric_pos;
        // 借用歌词而非整表克隆：每帧复制几百行（每行含 String 与逐字时间轴）
        // 是持续的堆分配开销。绘制期间不再改动 self，借用即可覆盖整段。
        let lines = &self.tracks[index].lyrics;
        // 裁剪到歌词可视区（已随整组滑移），而不是整个舞台：拖动歌词时播放行会被
        // 拖离可视区，若只裁剪到舞台，红色扫色仍会画在歌词区外——压住信息头标题
        // 或溢出到底部（用户实测 bug）。visible 已 translate(slide_dy)，滑入途中
        // 歌词仍在 visible 内，裁剪不会误伤滑入动画。
        let painter = ui.painter().with_clip_rect(visible);
        let half_rows = (rect.height() / 2.0 / line_h).ceil() + 1.0;
        let first = ((pos - half_rows).floor().max(0.0)) as usize;
        let last = ((pos + half_rows).ceil() as usize + 1).min(lines.len());
        let mut seek: Option<Duration> = None;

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
            self.lyric_drag_idle_at = None;
            self.lyric_previewing = true;
            self.lyric_rebounding = false;
        }
        if self.lyric_drag_active {
            if let Some(pos) = pointer_pos {
                let dy = pos.y - self.lyric_drag_last_y;
                if dy.abs() > 0.5 {
                    // 向下拖看到更早歌词，向上拖看到之后歌词。
                    self.lyric_pos =
                        (self.lyric_pos - dy / line_h).clamp(0.0, (lines.len() - 1) as f32);
                    self.lyric_drag_moved = true;
                }
                self.lyric_drag_last_y = pos.y;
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
            let delta = i as f32 - pos;
            let y = center_y
                + delta * line_h
                + lyrics::view::stagger_lag(delta.abs(), self.lyric_velocity, line_h)
                + slide_dy;
            let edge = ((y - visible.top()) / 76.0)
                .min((visible.bottom() - y) / 76.0)
                .clamp(0.0, 1.0);
            let distance = (i as f32 - pos).abs();
            let fade = (1.0 - distance / 3.4).clamp(0.0, 1.0);
            if edge <= 0.05 || fade <= 0.05 {
                continue;
            }
            let hit = Rect::from_center_size(
                pos2(rect.center().x, y),
                vec2(rect.width() - 6.0, line_h - 6.0),
            )
            .intersect(visible);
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
            let mut y = center_y
                + delta * line_h
                + lyrics::view::stagger_lag(delta.abs(), self.lyric_velocity, line_h);
            if y + slide_dy < visible.top() - line_h || y + slide_dy > visible.bottom() + line_h {
                continue;
            }
            let distance = delta.abs();
            // QQ 音乐式渐隐：越远离中心越淡，未播放（下方）与已播放（上方）都渐隐。
            let fade = (1.0 - distance / 3.4).clamp(0.0, 1.0);
            let is_focus = i == focus_line;
            // 靠近上下边缘的行淡出（比画一条遮罩矩形更干净，浅色主题也不会出现白块）
            let edge = ((y + slide_dy - visible.top()) / 76.0)
                .min((visible.bottom() - y - slide_dy) / 76.0)
                .clamp(0.0, 1.0);
            // 视图模型：正中间那句明显更大更清晰，上下行按到中心的距离平滑缩小、
            // 变糊、变淡；拖拽时播放句离开中心也会跟着变小变虚。
            let base_size = lyrics::view::font_size(line_h, distance, is_focus, font_scale);
            let size = theme::fitted_size(
                ui,
                &lines[i].text,
                base_size,
                rect.width() - 14.0,
                if is_focus { 0.62 } else { 0.52 },
            );
            let frosted = blur_others && blur_strength > 0.0 && !is_focus && !drag_preview;
            let (view_alpha, view_blur) = if drag_preview {
                (edge, 0.0)
            } else {
                lyrics::view::visibility(distance, edge, blur_strength, is_focus)
            };
            let row_blur = if frosted { view_blur } else { 0.0 };
            let alpha_float = if drag_preview {
                edge
            } else if frosted {
                view_alpha
            } else if is_focus {
                edge
            } else {
                edge * (0.30 + 0.70 * fade) * if blur_others { 0.62 } else { 1.0 }
            };
            let alpha = (alpha_float * 255.0).clamp(0.0, 255.0) as u8;
            let base_color = if !drag_preview && !is_focus && blur_others && !frosted {
                theme::mix(custom_base, on_media, 0.35)
            } else {
                custom_base
            };
            // 整组垂直滑移：静止布局算完后统一加位移，行内字号与颜色不再随动画变化。
            let region = Rect::from_center_size(
                pos2(rect.center().x, y + slide_dy),
                vec2(rect.width() - 10.0, line_h),
            );
            y = region.center().y;
            let color = theme::with_alpha(base_color, alpha);

            // 正在播放的行无论是否处于视觉焦点、是否在拖拽预览，都保留逐字扫色。
            // 拖拽只是把中心句移开，播放句的扫色进度不应随之消失；被拖离中心后
            // 它会自然变小变淡，但扫色始终跟随音频进度。
            if i == active_line {
                let base = if is_focus {
                    theme::with_alpha(custom_base, 235)
                } else {
                    color
                };
                let line_end = lines
                    .get(i + 1)
                    .map(|next| next.time)
                    .unwrap_or(lines[i].time + Duration::from_secs(6));
                let word = lyrics::word_progress(&lines[i], now, line_end);
                if let Some(progress) = word {
                    // 逐字扫色严格跟随时间轴，不叠加长音辉光/拖尾。
                    theme::karaoke_words(
                        &painter,
                        ui,
                        region,
                        &lines[i].text,
                        size,
                        base,
                        sing_color,
                        progress,
                        0.0,
                        true,
                        lyric_bold,
                    );
                } else {
                    let span = line_end
                        .saturating_sub(lines[i].time)
                        .as_secs_f32()
                        .max(0.4);
                    let sweep =
                        (now.saturating_sub(lines[i].time).as_secs_f32() / span).clamp(0.0, 1.0);
                    theme::karaoke(
                        &painter,
                        ui,
                        region,
                        &lines[i].text,
                        size,
                        base,
                        sing_color,
                        sweep,
                        0.0,
                        lyric_bold,
                    );
                }
            } else if is_focus {
                // 中心焦点行但不是正在播放的一句：完整清晰显示，不扫色。
                let base = theme::with_alpha(custom_base, 235);
                let galley = theme::single_line(
                    ui,
                    &lines[i].text,
                    crate::fonts::font(size, lyric_bold),
                    base,
                );
                let y0 = y - galley.size().y / 2.0 + size * 0.045;
                painter.galley(pos2(region.left(), y0), galley, base);
            } else {
                // 完整显示，不再用省略号截断；字号已在上面按可用宽度自适应缩小。
                if frosted {
                    let line_rect = Rect::from_center_size(
                        pos2(rect.center().x, y),
                        vec2(rect.width() - 6.0, line_h),
                    );
                    theme::frosted_line(
                        &painter,
                        ui,
                        line_rect,
                        &lines[i].text,
                        crate::fonts::font(size, false),
                        color,
                        row_blur,
                    );
                } else {
                    let galley = theme::single_line(
                        ui,
                        &lines[i].text,
                        crate::fonts::font(size, false),
                        color,
                    );
                    let y0 = y - galley.size().y / 2.0 + size * 0.045;
                    painter.galley(pos2(rect.left(), y0), galley, color);
                }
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
        INFO_COVER_GAP, INFO_HEADER_H, info_header_top, lerp_rect, lyric_active_center_y,
        lyrics_body_rect, lyrics_visible_rect,
    };
    use crate::egui::{Rect, pos2};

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
