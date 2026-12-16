//! 全屏播放页。
//!
//! 进入方式：点击播放条左侧小封面，页面从播放条位置放大铺满整窗（小封面同时飞成
//! 舞台大封面）；退出时点大封面或按 Esc，大封面沿原路缩回小封面。占满窗口后
//! 左侧导航与底部播放条左段都不再出现，中段/右段控件继续复用播放栏的同一套。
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

        // 舞台布局按「完全展开后的全屏」计算，得到稳定的目标落点。动画期间封面、
        // 信息头、每一行歌词都从播放栏锚点插值到这些落点，全程连续绘制；不再因为
        // 动画早期矩形过小而整块 return，消除内容突然出现 / 消失的割裂感。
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
        // 信息头与歌词的飞入/飞出锚点：播放时是播放栏歌词行，暂停时是歌曲信息行，
        // 与需求里「收拢成当前行 / 收拢到歌曲信息」完全对应。
        let info_anchor = if self.bar_lyric_rect.is_positive() {
            self.bar_lyric_rect
        } else {
            player_cover
        };
        self.draw_stage(ui, stage, index, t, player_cover, info_anchor);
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
        info_anchor: Rect,
    ) {
        let p = self.p();
        let accent = self.accent();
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

        // 歌词区几何要先算出来：播放态的锚点是当前播放行，需要 active_y。
        let body = lyrics_body_rect(cover_rect, info_rect, wide);
        let line_h = (body.height() / 8.2).clamp(34.0, 84.0);
        let cover_center = if wide {
            Some(cover_rect.center().y)
        } else {
            None
        };
        let active_y = lyric_active_center_y(body, cover_center);

        // 锚点取决于播放状态：播放中=当前播放行，暂停=歌曲信息行。二者在播放栏的
        // 起点都是 info_anchor，在播放页的终点分别是 active_y 处的行 / 信息头标题。
        let anchor_final = if self.playing() {
            Rect::from_center_size(
                pos2(body.center().x, active_y),
                vec2(body.width() - 10.0, line_h),
            )
        } else {
            Rect::from_min_size(
                pos2(info_rect.left(), info_top),
                vec2(info_rect.width(), 34.0),
            )
        };
        let motion = FlightMotion {
            t,
            spread: lyric_spread(t),
            anchor_from: info_anchor,
            anchor_final,
            line_h,
        };

        // 歌曲信息整块（标题 / 歌手 / 专辑）作为一体收放：两者的锚点不同——
        // 暂停时信息头本身就是锚点（progress 返回 t，自己带头飞）；播放时它是
        // 相对「当前播放行」的其它内容，按距离错峰收放。标题/歌手/专辑用同一进度，
        // 不被拆散。字号与透明度随进度插值，全程连续。
        let title_final = Rect::from_min_size(
            pos2(info_rect.left(), info_top),
            vec2(info_rect.width(), 34.0),
        );
        let header_p = motion.progress_for(title_final);
        let title_rect = motion.place_with(title_final, header_p);
        // 从播放栏的字号平滑长到播放页的大标题。
        let title_size = 13.2 + (25.0 - 13.2) * header_p;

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
        let artist_final = Rect::from_min_size(
            pos2(info_rect.left(), meta_top),
            vec2((artist_w + 6.0).min(info_rect.width()), 20.0),
        );
        let sep_final = Rect::from_min_size(
            pos2(info_rect.left() + artist_w, meta_top),
            vec2(sep_w, 20.0),
        );
        let album_final = Rect::from_min_size(
            pos2(info_rect.left() + artist_w + sep_w, meta_top),
            vec2((info_rect.width() - artist_w - sep_w).max(0.0), 20.0),
        );

        // 收起末段（t 很小）不接收点击，避免信息叠在锚点时被误触。
        let interactive = t > 0.85;
        // 点击只记录意图，scope 结束后再切换集合，避免绘制中重建列表。
        let mut detail_request: Option<(DetailKind, String)> = None;
        ui.scope(|ui| {
            ui.set_opacity(header_p);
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

            let artist_rect = motion.place_with(artist_final, header_p);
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
                let sep_rect = motion.place_with(sep_final, header_p);
                theme::text_in(ui.painter(), ui, sep_rect, sep, 13.0, meta_color);
                let album_rect = motion.place_with(album_final, header_p);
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
            // 每行歌词按 FlightMotion 相对锚点错峰收放：暂停时从歌曲信息往下滑出，
            // 播放时相对当前行展开；收起先收拢到锚点再贴着它飞回，终点严格对齐。
            ui.scope(|ui| {
                ui.set_opacity(motion.t.max(0.04));
                self.draw_lyrics_page(ui, body, index, active_y, &motion);
            });
        }
    }

    /// 播放页歌词：当前行居中放大并逐字染色，上下渐隐。
    /// `active_y`：当前播放行的垂直锚点（宽屏为专辑封面中心线）。
    /// `motion`：飞入/飞回的统一锚点收放参数。
    fn draw_lyrics_page(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        index: usize,
        active_y: f32,
        motion: &FlightMotion,
    ) {
        // 歌词颜色 / 字号 / 字重可在右键设置窗口调整，配置为空时用默认值。
        // 扫色走统一解析，与播放条完全一致（见 MusicApp::sing_color）。
        self.ensure_bar_colors();
        let sing_color = self.sing_color();
        // 底色按主题解析：浅色主题自动用深墨字，深色主题用浅灰字，避免浅灰底糊在浅背景上。
        // 空配置走 auto；与设置窗口预览共用同一解析，所见即所得。
        // 底色恒有值（空配置走 auto），不再是 Option；下面两处直接取用即可。
        let custom_base = theme::resolve_lyric_base(&self.config.lyric_base_color, self.dark());
        let on_media = self.on_media();
        let font_scale = self.config.lyric_font_scale.clamp(0.7, 1.6);
        let lyric_bold = self.config.lyric_bold;
        let blur_others = self.config.lyric_blur_others;
        let blur_strength = self.config.lyric_blur_strength.clamp(0.0, 1.0);

        // 右键歌词区域：弹出小菜单，可选「曲目匹配」或「歌词样式设置」。
        // 直接检测右键按下位置，避免被后续逐行 interact 抢走 context_menu。
        // 队列等浮层盖在歌词上方时，右键由浮层自己的菜单处理，不再误开歌词菜单。
        let menu_pos = ui.input(|i| {
            if i.pointer.secondary_clicked() {
                i.pointer
                    .interact_pos()
                    .filter(|pos| rect.contains(*pos) && !self.pointer_in_overlay(*pos))
            } else {
                None
            }
        });
        if let Some(pos) = menu_pos {
            self.lyric_ctx_menu = Some(pos);
        }
        // 歌词区整体的悬停命中（让右键区域有反馈，但不抢逐行点击）
        let _lyrics_area = ui.interact(rect, Id::unique("lyrics_area_hit"), Sense::hover());

        if self.tracks[index].lyrics.is_empty() {
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(rect.min, vec2(rect.width(), 26.0)),
                "这首歌还没有歌词",
                13.5,
                self.on_media(),
            );
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(
                    pos2(rect.left(), rect.top() + 28.0),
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
        let painter = ui.painter().with_clip_rect(rect);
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
            press_origin.filter(|pos| rect.contains(*pos) && !self.pointer_in_overlay(*pos))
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
                + lyrics::view::stagger_lag(delta.abs(), self.lyric_velocity, line_h);
            let edge = ((y - rect.top()) / 76.0)
                .min((rect.bottom() - y) / 76.0)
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
            .intersect(rect);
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
            if y < rect.top() - line_h || y > rect.bottom() + line_h {
                continue;
            }
            let distance = delta.abs();
            // QQ 音乐式渐隐：越远离中心越淡，未播放（下方）与已播放（上方）都渐隐。
            let fade = (1.0 - distance / 3.4).clamp(0.0, 1.0);
            let is_focus = i == focus_line;
            // 靠近上下边缘的行淡出（比画一条遮罩矩形更干净，浅色主题也不会出现白块）
            let edge = ((y - rect.top()) / 76.0)
                .min((rect.bottom() - y) / 76.0)
                .clamp(0.0, 1.0);
            // 视图模型：正中间那句明显更大更清晰，上下行按到中心的距离平滑缩小、
            // 变糊、变淡；拖拽时播放句离开中心也会跟着变小变虚。
            let base_size = lyrics::view::font_size(line_h, distance, is_focus, font_scale);
            let mut size = theme::fitted_size(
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
            // 相对锚点的收放：每行的最终矩形先按静止布局算好，再交给 motion 放到
            // 动画中的位置。锚点自身（暂停=歌曲信息行、播放=当前行）走主进度 t；
            // 其余行按到锚点的距离错峰——展开缓启动、收起提前收拢。目标尺寸也随
            // 进度从播放栏行插值，字号与透明度同步渐变，实现「没显示的内容逐渐显示」。
            let final_region =
                Rect::from_center_size(pos2(rect.center().x, y), vec2(rect.width() - 10.0, line_h));
            let p = motion.progress_for(final_region);
            let region = motion.place_with(final_region, p);
            y = region.center().y;
            size = 13.4 + (size - 13.4) * p;
            // 距离锚点越远的行展开越慢：透明度乘进度，收起时先淡出、展开时后淡入。
            let color = theme::with_alpha(base_color, (alpha as f32 * p).clamp(0.0, 255.0) as u8);

            // 正在播放的行无论是否处于视觉焦点、是否在拖拽预览，都保留逐字扫色。
            // 拖拽只是把中心句移开，播放句的扫色进度不应随之消失；被拖离中心后
            // 它会自然变小变淡，但扫色始终跟随音频进度。
            if i == active_line {
                let base = if is_focus {
                    theme::with_alpha(custom_base, (235.0 * p).clamp(0.0, 255.0) as u8)
                } else {
                    color
                };
                let line_end = lines
                    .get(i + 1)
                    .map(|next| next.time)
                    .unwrap_or(lines[i].time + Duration::from_secs(6));
                let word = lyrics::word_progress(&lines[i], now, line_end);
                if let Some(progress) = word {
                    // 长音（>=0.3s）按剩余时长给扫光头部加柔和拖尾。
                    let glow = lyrics::word_span(&lines[i], now, line_end)
                        .map(|(_, start, end)| {
                            let duration = end.saturating_sub(start).as_secs_f32();
                            ((duration - 0.30) / 1.20).clamp(0.0, 1.0)
                        })
                        .unwrap_or(0.0);
                    theme::karaoke_words_ex(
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
                        glow,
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
                let base = theme::with_alpha(custom_base, (235.0 * p).clamp(0.0, 255.0) as u8);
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

/// 歌词相对锚点的展开基准：始终 ≤ 主进度 t，两端严格锚定 0 / 1。
///
/// - 展开时主进度递增，展开度落后于锚点飞行 → 缓启动；
/// - 收起时主进度递减，展开度更早归零 → 歌词提前收拢到锚点，再贴着锚点飞回。
///
/// 两个方向共用同一条曲线，天然保证「飞入到位歌词到位、飞回到位歌词归位」。
fn lyric_spread(t: f32) -> f32 {
    t.clamp(0.0, 1.0).powi(2)
}

/// 单行相对锚点的展开度：按到锚点的距离错峰，距离越远开始展开越晚，
/// 但 s=1 时恒为 1、s=0 时恒为 0，保证所有行最终都完全显示 / 收拢。
fn line_spread(spread: f32, distance: f32) -> f32 {
    let s = spread.clamp(0.0, 1.0);
    let delay = (distance * 0.16).clamp(0.0, 0.6);
    ((s - delay) / (1.0 - delay)).clamp(0.0, 1.0)
}

/// 飞入 / 飞回的统一动画参数。
///
/// 锚点元素（播放时=当前行，暂停时=歌曲信息）按主进度 `t` 从播放栏飞到最终位置；
/// 其它内容相对锚点的偏移按 `spread` 展开 / 收拢。于是收起时歌词先收拢到锚点、
/// 再贴着锚点一起飞回，展开时缓启动后从锚点滑出，且所有元素终点严格对齐。
struct FlightMotion {
    /// 主进度（锚点飞行用），0=播放栏、1=播放页落位。
    t: f32,
    /// 歌词展开基准（= lyric_spread(t)，始终 ≤ t）。
    spread: f32,
    /// 锚点在播放栏的起点矩形（= 播放栏歌词行 / 歌曲信息行）。
    anchor_from: Rect,
    /// 锚点在播放页的最终矩形（计算相对偏移的基准）。
    anchor_final: Rect,
    /// 当前行高，用于把相对位移换算成行距错峰。
    line_h: f32,
}

impl FlightMotion {
    /// 锚点自身的当前矩形（按主进度从播放栏飞到最终位置）。
    fn anchor_now(&self) -> Rect {
        lerp_rect(self.anchor_from, self.anchor_final, self.t)
    }

    /// 某元素相对锚点的展开进度（按距离错峰）。
    /// 锚点元素自身（距离 < 0.5 行）直接用主进度 t，保证它按飞行时钟到位；
    /// 其余元素按 spread 错峰，距离越远展开越慢、收拢越早。
    fn progress_for(&self, final_rect: Rect) -> f32 {
        let offset = final_rect.center() - self.anchor_final.center();
        let distance = offset.length() / self.line_h.max(1.0);
        if distance < 0.5 {
            self.t
        } else {
            line_spread(self.spread, distance)
        }
    }

    /// 把某元素的最终矩形放到动画中的当前位置：从正在飞行的锚点出发，
    /// 按展开进度走向最终偏移，尺寸同步从播放栏行插值到最终尺寸。
    /// p=0 贴合锚点（收成一行），p=1 落到最终位置与尺寸。
    /// 把元素放到动画中的位置，进度按其到锚点的距离错峰得出。
    /// 歌曲信息（标题/歌手/专辑）作为一体用同一进度，保证整块一起飞、不被拆散。
    fn place_with(&self, final_rect: Rect, p: f32) -> Rect {
        let offset = final_rect.center() - self.anchor_final.center();
        let center = self.anchor_now().center() + offset * p;
        let size = vec2(
            self.anchor_from.width() + (final_rect.width() - self.anchor_from.width()) * p,
            self.anchor_from.height() + (final_rect.height() - self.anchor_from.height()) * p,
        );
        Rect::from_center_size(center, size)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FlightMotion, INFO_COVER_GAP, INFO_HEADER_H, info_header_top, lerp_rect, line_spread,
        lyric_active_center_y, lyric_spread, lyrics_body_rect,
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
    fn lyric_spread_is_bounded_lags_main_progress_and_anchors_endpoints() {
        // 两端严格锚定：飞入到位=1、飞回到位=0，保证内容/歌词同时到位。
        assert_eq!(lyric_spread(0.0), 0.0);
        assert_eq!(lyric_spread(1.0), 1.0);
        assert_eq!(lyric_spread(-1.0), 0.0);
        assert_eq!(lyric_spread(2.0), 1.0);
        // 全程落后于主进度：展开时缓启动、收起时提前收拢。
        for s in [0.1_f32, 0.25, 0.5, 0.75, 0.9] {
            assert!(lyric_spread(s) < s, "展开度应落后于主进度，s={s}");
            assert!(lyric_spread(s) > 0.0 || s <= 0.0);
        }
    }

    #[test]
    fn line_spread_fades_by_distance_but_keeps_endpoints() {
        // 终点恒为 1 / 起点恒为 0：所有行最终都完全显示 / 完全收拢。
        for distance in [0.0_f32, 1.0, 3.0, 8.0, 40.0] {
            assert_eq!(line_spread(1.0, distance), 1.0);
            assert_eq!(line_spread(0.0, distance), 0.0);
        }
        // 同一进度下离锚点越远展开越慢。
        let mid = 0.5;
        let near = line_spread(mid, 0.0);
        let far = line_spread(mid, 3.0);
        let farther = line_spread(mid, 6.0);
        assert!(near > far && far > farther, "距离越远展开应越慢");
    }

    #[test]
    fn flight_motion_places_anchor_by_main_progress_and_rows_by_spread() {
        let from = Rect::from_center_size(pos2(40.0, 700.0), crate::egui::vec2(120.0, 20.0));
        let anchor_final =
            Rect::from_center_size(pos2(600.0, 300.0), crate::egui::vec2(300.0, 34.0));
        let line_h = 50.0;
        let mid_t = 0.4;
        let motion = FlightMotion {
            t: mid_t,
            spread: lyric_spread(mid_t),
            anchor_from: from,
            anchor_final,
            line_h,
        };
        // 锚点自身按主进度：中点正好在 from→final 的中途。
        let anchor_now = motion.anchor_now();
        assert!((anchor_now.center().x - (40.0 + 560.0 * mid_t)).abs() < 0.001);
        // t=0 全部贴合播放栏锚点，t=1 全部落到最终位置。
        let row_final = Rect::from_center_size(pos2(600.0, 450.0), crate::egui::vec2(300.0, 50.0));
        let start = FlightMotion {
            t: 0.0,
            spread: 0.0,
            anchor_from: from,
            anchor_final,
            line_h,
        };
        assert!((start.place_with(row_final, 0.0).center().x - from.center().x).abs() < 0.001);
        let end = FlightMotion {
            t: 1.0,
            spread: 1.0,
            anchor_from: from,
            anchor_final,
            line_h,
        };
        assert!((end.place_with(row_final, 1.0).center().y - row_final.center().y).abs() < 0.001);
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
