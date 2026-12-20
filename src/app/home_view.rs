//! 首页与推荐（UI-121）：今日推荐三卡 + 大家都在听 3 列网格。
//!
//! - 推荐数据来自 `store.recommend_cache`（自然日固定），这里只做 key→曲目映射与卡片渲染；
//! - 三卡布局：猜你喜欢为大卡，每日推荐 / 新歌推荐为小卡；
//! - 大家都在听：常听榜按 3 列网格展示，双击即播；
//! - 全局搜索框常驻顶部标题栏，输入结果在本页顶部给出（批次 3 会升级为独立结果页）。

use super::*;

impl MusicApp {
    pub(super) fn draw_home(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let accent = self.accent();
        let width = ui.available_width().max(320.0);

        // 首页只画推荐内容。搜索结果统一由独立 Search 页承载：
        // 即使搜索框仍有残留输入，点回首页也绝不能混入搜索结果列表。
        egui::ScrollArea::vertical()
            .id_salt("home_recommend")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(2.0);
                // 欢迎语
                ui.horizontal(|ui| {
                    ui.label(theme::heading("今日为你推荐", 18.0, p.text));
                    ui.add_space(8.0);
                    ui.label(theme::rich("每天都有新发现", 11.0, p.text_dim));
                });
                ui.add_space(10.0);

                let cache = self.store.recommend_cache.clone();
                self.draw_feature_cards(
                    ui,
                    width,
                    p,
                    accent,
                    &cache.guess_like,
                    &cache.daily,
                    &cache.new_songs,
                );
                ui.add_space(20.0);

                // 大家都在听：常听榜，3 列网格
                self.draw_most_played(ui, width, p, accent, &cache.most_played);
                ui.add_space(16.0);
            });
    }

    /// 今日推荐三卡：QQ 音乐式一行横排——猜你喜欢大卡（左）+ 每日推荐 / 新歌推荐正方形卡（右）。
    /// 右侧暂放两张方卡，后续扩展位留白；大卡宽度设上限，避免过宽显空。
    fn draw_feature_cards(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
        guess: &[String],
        daily: &[String],
        new_songs: &[String],
    ) {
        let gap = 12.0;
        let total_h = 196.0;
        // 右侧方卡边长 = 行高（正方形），两张并排；大卡占剩余宽度但设上限（约 2.7 倍行高）。
        let square = total_h;
        let max_big = total_h * 2.7;
        let big_w = (width - gap * 3.0 - square * 2.0).clamp(total_h * 1.6, max_big);
        let (row, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());

        // 大卡：猜你喜欢（时段问候 + 黑胶胶片 + 协调渐变 + 一键接力播放）
        let big = Rect::from_min_size(row.min, vec2(big_w, total_h));
        self.draw_guess_card(ui, big, guess, p, accent);

        // 右侧两张正方形卡（封面铺满 + 底部标题条）
        let daily_rect = Rect::from_min_size(
            pos2(row.min.x + big_w + gap, row.min.y),
            Vec2::splat(square),
        );
        self.draw_feature_card(
            ui,
            daily_rect,
            "每日推荐",
            "每天 20 首 · 试新",
            &daily,
            RecommendKind::Daily,
            p,
            accent,
            "card_daily",
        );
        let new_rect = Rect::from_min_size(
            pos2(row.min.x + big_w + gap * 2.0 + square, row.min.y),
            Vec2::splat(square),
        );
        self.draw_feature_card(
            ui,
            new_rect,
            "新歌推荐",
            "没听过 / 久未听的歌",
            &new_songs,
            RecommendKind::NewSongs,
            p,
            accent,
            "card_new",
        );
    }

    /// 猜你喜欢大卡：时段问候大标题 + 应景短句 + 黑胶胶片（推荐曲目封面）
    /// + 从封面主色生成的协调渐变背景 + 左下角一键播放（按算法滚动接力）。
    fn draw_guess_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        keys: &[String],
        p: Palette,
        accent: Color32,
    ) {
        use crate::greeting::{self, Period};

        // 时段问候：按本地时间取时段，按自然日选应景短句（一周不重样）
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let local = now as i64 + 8 * 3600; // 东八区本地秒；软件面向中文用户
        let hour = ((local / 3600) % 24) as u32;
        let period = Period::from_hour(hour);
        let title = period.title();
        let line = greeting::pick_line(period, local as u64);

        let indices = self.keys_to_indices(keys);
        let anchor = indices.first().copied();
        let response = ui
            .interact(rect, ui.scope_id().with("card_guess"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);

        // 背景渐变：从推荐曲目封面主色派生，和封面协调；无封面时回落强调色。
        let (top, bottom) = anchor
            .and_then(|index| self.tracks.get(index))
            .and_then(|track| {
                self.covers
                    .colors_for(&track.path, track.cover_bytes.as_deref())
                    .map(|colors| colors.colors)
            })
            .map(|colors| {
                let base = colors[0];
                (
                    theme::mix(base, Color32::WHITE, 0.42),
                    theme::mix(colors[2], theme::mix(base, accent, 0.25), 0.35),
                )
            })
            .unwrap_or((
                theme::mix(accent, Color32::WHITE, 0.55),
                theme::mix(accent, p.bg, 0.25),
            ));
        ui.painter().rect_filled(rect, theme::RADIUS_CARD, top);
        // 渐变必须贴合圆角轮廓，否则直角网格会盖掉先画的圆角底，出现「一张卡没圆角」。
        theme::horizontal_gradient_rounded(ui.painter(), rect, theme::RADIUS_CARD, top, bottom);
        ui.painter().rect_stroke(
            rect,
            theme::RADIUS_CARD,
            egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, 28)),
            egui::StrokeKind::Inside,
        );

        // 猜你想听大卡不再做悬停高亮：整卡覆盖一层白色会在重绘时闪一下，直接去掉。
        // 交互仍由左下角播放按钮 + 点卡片本体进入二级页承担。

        // 模块标签：卡内显式标注「猜你想听」（对照 QQ 音乐大卡的模块名）。
        let tag = Rect::from_min_size(
            pos2(rect.left() + 16.0, rect.top() + 12.0),
            vec2(rect.width() * 0.5, 18.0),
        );
        theme::text_in(
            ui.painter(),
            ui,
            tag,
            "猜你想听",
            12.0,
            Color32::from_rgb(90, 96, 112),
        );

        // 左侧文案：问候大标题 + 应景短句，深色文字保证浅色渐变上可读。
        let text_color = Color32::from_rgb(28, 30, 40);
        let sub_color = Color32::from_rgb(58, 62, 76);
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 16.0, rect.top() + 32.0),
                vec2(rect.width() * 0.5, 34.0),
            ),
            title,
            25.0,
            text_color,
        );
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 16.0, rect.top() + 68.0),
                vec2(rect.width() * 0.5, 46.0),
            ),
            line,
            12.5,
            sub_color,
        );

        // 左下角播放按钮：一键拉起猜你喜欢算法（5 首 + 滚动补位接力）。
        let btn = Rect::from_center_size(
            pos2(rect.left() + 38.0, rect.bottom() - 30.0),
            Vec2::splat(38.0),
        );
        let play = ui
            .interact(btn, ui.scope_id().with("guess_play"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("播放猜你喜欢（自动接力）");
        let btn_hover = play.hovered();
        ui.painter().circle_filled(
            btn.center(),
            19.0,
            if btn_hover {
                accent.gamma_multiply(0.85)
            } else {
                accent
            },
        );
        icons::paint(
            ui.painter(),
            Rect::from_center_size(btn.center(), Vec2::splat(16.0)),
            Icon::Play,
            Color32::WHITE,
        );
        if play.clicked() {
            self.start_guess_flow();
        }

        // 右侧黑胶胶片：外圈唱片 + 中心贴推荐曲目封面 + 中心孔。
        // 唱片与中心封面都放大，让专辑图在卡片里更醒目。
        let disc_r = rect.height() * 0.42;
        let disc_center = pos2(rect.right() - disc_r - 18.0, rect.center().y + 6.0);
        ui.painter()
            .circle_filled(disc_center, disc_r, Color32::from_rgb(24, 24, 28));
        for r in [0.82, 0.66, 0.5] {
            ui.painter().circle_stroke(
                disc_center,
                disc_r * r,
                egui::Stroke::new(1.0, theme::with_alpha(Color32::WHITE, 26)),
            );
        }
        if let Some(index) = anchor {
            let label_r = disc_r * 0.58;
            let label = Rect::from_center_size(disc_center, Vec2::splat(label_r * 2.0));
            self.draw_cover(ui, label, index, label_r as u8);
            ui.painter()
                .circle_filled(disc_center, 4.0, Color32::from_rgb(24, 24, 28));
        }

        // 点卡片本体（非播放按钮）：进入猜你喜欢独立二级页。
        if response.clicked() && !play.clicked() {
            self.open_recommend(RecommendKind::GuessLike);
        }
    }

    /// 正方形卡：封面铺满整卡 + 底部渐变标题条（QQ 音乐式）。
    /// 左下角常驻播放按钮（与猜你想听一致，不再悬停时才在中央闪现）：
    /// 点播放直接整份入队并播放，点卡片其余区域进入推荐二级页。
    fn draw_feature_card(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        title: &str,
        desc: &str,
        keys: &[String],
        kind: RecommendKind,
        p: Palette,
        accent: Color32,
        id: &str,
    ) {
        ui.painter().rect_filled(rect, theme::RADIUS_CARD, p.card);
        let indices = self.keys_to_indices(keys);
        let anchor = indices.first().copied();
        let response = ui
            .interact(rect, ui.scope_id().with(id), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let mut play_clicked = false;

        if let Some(index) = anchor {
            // 封面铺满整张方卡
            self.draw_cover(ui, rect, index, theme::RADIUS_CARD as u8);
        }

        // 底部渐变条：只圆下方两角。若用 0 圆角铺满到 rect.max，四个方角
        // 会盖掉封面已画好的下方圆角，看起来就是「下面圆角被阴影遮住」。
        let band_h = 52.0;
        let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - band_h), rect.max);
        let radius = theme::RADIUS_CARD as u8;
        let bottom_rounded = egui::CornerRadius {
            nw: 0,
            ne: 0,
            sw: radius,
            se: radius,
        };
        ui.painter()
            .rect_filled(band, bottom_rounded, theme::with_alpha(Color32::BLACK, 150));

        // 左下角常驻播放按钮：位置/样式与猜你想听大卡一致，不再悬停闪现。
        let btn = Rect::from_center_size(
            pos2(rect.left() + 34.0, rect.bottom() - 26.0),
            Vec2::splat(34.0),
        );
        let play = ui
            .interact(btn, ui.scope_id().with((id, "play")), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("播放「{title}」全部"));
        let btn_hover = play.hovered();
        ui.painter().circle_filled(
            btn.center(),
            17.0,
            if btn_hover {
                accent.gamma_multiply(0.85)
            } else {
                accent
            },
        );
        icons::paint(
            ui.painter(),
            Rect::from_center_size(btn.center(), Vec2::splat(14.0)),
            Icon::Play,
            Color32::WHITE,
        );
        if play.clicked() {
            play_clicked = true;
            // 直接把这份推荐整份入队并播放首曲
            let source = indices.clone();
            if !source.is_empty() {
                let first = source[0];
                self.play_queue = source.clone();
                self.queue_source = source;
                self.queue_scope = None;
                self.queue_removed.clear();
                self.play_cursor = 0;
                self.play_next_override = None;
                self.guess_flow = None;
                self.recalc_jump_weights();
                self.start_track(first);
            }
        }

        // 悬停不再加描边（原先强调色描边视觉突兀）；进入二级页仅由点击卡片本体承担。
        // 底部标题条：模块名 + 副标题，整体右移给左下角播放按钮让位。
        let text_x = rect.left() + 60.0;
        let text_w = (rect.width() - 68.0).max(30.0);
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(pos2(text_x, rect.bottom() - 44.0), vec2(text_w, 22.0)),
            title,
            16.0,
            Color32::WHITE,
        );
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(pos2(text_x, rect.bottom() - 20.0), vec2(text_w, 16.0)),
            desc,
            10.0,
            theme::with_alpha(Color32::WHITE, 190),
        );

        if response.clicked() && !play_clicked {
            self.open_recommend(kind);
        }
    }

    /// 大家都在听：常听榜，3 列网格，单击即用当前 9 首整体替换队列并从所点曲目播放。
    fn draw_most_played(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        p: Palette,
        accent: Color32,
        keys: &[String],
    ) {
        ui.horizontal(|ui| {
            let icon_rect = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover()).0;
            icons::paint(ui.painter(), icon_rect, Icon::Sparkle, accent);
            ui.add_space(4.0);
            ui.label(theme::bold_text("大家都在听", 17.0, p.text));
            ui.add_space(6.0);
            ui.label(theme::rich("按你的收听统计更新", 10.5, p.text_dim));
            // 刷新只作用于「大家都在听」：按统计在达标曲目里随机换一批，
            // 上方三张推荐卡仍按自然日更新，不受此处影响。
            ui.add_space(4.0);
            if widgets::icon_button(
                ui,
                Icon::Refresh,
                26.0,
                14.0,
                p.text_dim,
                p.card_hover,
                "随机刷新大家都在听（不影响上方推荐卡）",
            ) {
                self.refresh_most_played();
            }
        });
        ui.add_space(8.0);

        // 常听榜固定 9 首（3×3 铺满）；旧缓存若多存了首数也在此截断。
        let indices: Vec<usize> = self
            .keys_to_indices(keys)
            .into_iter()
            .take(crate::core::recommend::TOP_COUNT)
            .collect();
        if indices.is_empty() {
            ui.label(theme::rich(
                "还没有足够的收听数据，多听几首试试",
                11.0,
                p.text_dim,
            ));
            return;
        }
        let cols = 3usize;
        let gap = 12.0;
        let cell_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
        // 对标 QQ 音乐「猜你喜欢」歌曲条目：封面为正方形大图，几乎撑满行高；
        // 右侧歌名 / 歌手收紧为一组，与封面在同一水平中心线上。
        let row_h = 68.0;
        let cover_side = 60.0;
        let text_x = (row_h - cover_side) / 2.0 + cover_side + 10.0; // 封面右边 + 10px
        let rows = indices.len().div_ceil(cols);
        let (grid, _) =
            ui.allocate_exact_size(vec2(width, rows as f32 * (row_h + gap)), Sense::hover());
        for (slot, &index) in indices.iter().enumerate() {
            let r = slot / cols;
            let c = slot % cols;
            let cell = Rect::from_min_size(
                pos2(
                    grid.min.x + c as f32 * (cell_w + gap),
                    grid.min.y + r as f32 * (row_h + gap),
                ),
                vec2(cell_w, row_h),
            );
            // 整行可点（双击播放）+ 右键弹出与列表一致的曲目菜单。
            // 封面 / 歌手名 / 收藏 / 更多 是叠在行上的独立 interact 控件，
            // 它们的点击会被最上层捕获，不会误触这里的双击。
            let row_response = ui.interact(
                cell,
                ui.scope_id().with(("home_most", slot)),
                Sense::click(),
            );
            self.show_track_context_menu(row_response.clone(), index, p);

            // 封面：正方形，垂直居中于 cell；hover 加灰影 + 中央播放按钮，仅此处可点播放。
            let cover_top = cell.top() + (row_h - cover_side) / 2.0;
            let cover =
                Rect::from_min_size(pos2(cell.left() + 4.0, cover_top), Vec2::splat(cover_side));
            let cover_response = ui
                .interact(
                    cover,
                    ui.scope_id().with(("home_most_cover", slot)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            self.draw_cover(ui, cover, index, 8);
            // 与歌单列表完全一致的播放图标：hover 或当前曲常驻深色罩 + 白色
            // Play/Pause（按播放状态切换），不再用今日推荐那种彩色圆底 Play。
            let is_current = self.current == Some(index);
            let cover_hovered = ui.rect_contains_pointer(cover);
            if cover_hovered || is_current {
                let wash = if cover_hovered { 150 } else { 90 };
                ui.painter().rect_filled(
                    cover,
                    8.0,
                    theme::with_alpha(Color32::from_rgb(12, 14, 20), wash),
                );
                let paused = !(is_current && self.playing());
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(cover.center(), Vec2::splat(17.0)),
                    if paused { Icon::Play } else { Icon::Pause },
                    Color32::WHITE,
                );
            }
            if cover_response.clicked() {
                // 与歌单一致：当前曲点封面切播放/暂停，其它曲用这 9 首整份入队并从它开播。
                if is_current {
                    self.toggle_play();
                } else {
                    self.play_queue_from(&indices, index);
                }
            }
            // 整行双击也能播放（封面到更多按钮的整个范围）；封面单击已播，
            // 这里排除封面区域避免同一处双击重复入队。
            if !cover_hovered && row_response.double_clicked() {
                self.play_queue_from(&indices, index);
            }

            // 右侧操作按钮：收藏 / 更多都只在鼠标触碰该行时显示，移开即隐藏，
            // 不管收没收藏都不常驻。
            let more = Rect::from_center_size(
                pos2(cell.right() - 16.0, cell.center().y),
                Vec2::splat(26.0),
            );
            let heart = Rect::from_center_size(
                pos2(cell.right() - 46.0, cell.center().y),
                Vec2::splat(26.0),
            );
            let is_fav = self.is_favorite(index);
            // 喜欢 / 更多只在鼠标触碰该行时出现：已收藏也不常驻。
            // 必须用几何命中而非 row_response.hovered()：egui 中鼠标落在子交互控件
            // （收藏 / 更多 / 封面）上时，只有子控件算 hovered，整行会被排除，
            // 原先一移到按钮上整行 hover 变 false、按钮随即隐藏导致点不到。
            let row_hovered = ui.rect_contains_pointer(cell);
            let show_actions = row_hovered;
            if show_actions {
                if is_fav {
                    ui.painter().rect_filled(
                        heart,
                        theme::RADIUS_SM,
                        theme::with_alpha(p.card_hover, 210),
                    );
                }
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(heart.center(), Vec2::splat(15.0)),
                    if is_fav {
                        Icon::HeartFilled
                    } else {
                        Icon::Heart
                    },
                    if is_fav { accent } else { p.text_dim },
                );
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(more.center(), Vec2::splat(15.0)),
                    Icon::More,
                    p.text_dim,
                );
            }
            let heart_response = ui
                .interact(
                    heart,
                    ui.scope_id().with(("home_most_fav", slot)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(if is_fav { "取消喜欢" } else { "喜欢" });
            if show_actions && heart_response.clicked() {
                self.toggle_favorite(index);
            }
            let more_response = ui
                .interact(
                    more,
                    ui.scope_id().with(("home_most_more", slot)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("更多操作");
            if show_actions && more_response.clicked() {
                self.track_more_menu = Some((index, more.left_bottom()));
            }

            // 文字：歌名顶边与封面顶边齐平，歌手紧随其下；仅歌手名可点跳详情。
            let tx = cell.left() + text_x;
            let tw = (cell.width() - text_x - 60.0).max(30.0);
            let title_size = 15.0;
            let artist_size = 12.0;
            theme::text_in(
                ui.painter(),
                ui,
                Rect::from_min_size(pos2(tx, cover_top - 2.0), vec2(tw, title_size + 5.0)),
                &self.track_title(index),
                title_size,
                if self.current == Some(index) {
                    accent
                } else {
                    p.text
                },
            );
            let artist = self.track_artist(index);
            let artist_rect = Rect::from_min_size(
                pos2(tx, cover_top + title_size + 3.0),
                vec2(
                    tw.min(artist.chars().count() as f32 * (artist_size + 1.0)),
                    artist_size + 4.0,
                ),
            );
            theme::text_in(
                ui.painter(),
                ui,
                artist_rect,
                &artist,
                artist_size,
                p.text_dim,
            );
            let artist_response = ui
                .interact(
                    artist_rect,
                    ui.scope_id().with(("home_most_artist", slot)),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("查看歌手");
            if artist_response.clicked() {
                self.queue_detail(DetailKind::Artist, &artist);
            }
        }
    }
}
