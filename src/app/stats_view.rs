//! 听歌统计页（UI-118）：今日 / 累计次数与时长、歌手雷达、常听榜，
//! 以及歌曲 / 歌手 / 专辑 / 自建歌单四个维度。数据源只有 history 事件，
//! 喜欢 / 最近播放作为浏览集合不参与统计。

use super::settings_view::card_heading;
use super::*;
use crate::stats::{self, DimStat, StatLabel};
use eframe::egui::{self, Align, Color32, Layout, Rect, Sense, Vec2, pos2, vec2};

impl MusicApp {
    /// 统计页维度 Tab
    const STATS_TABS: [&'static str; 5] = ["概览", "歌曲", "歌手", "专辑", "歌单"];

    pub(super) fn draw_stats(&mut self, ui: &mut egui::Ui) {
        let p = self.p();
        let width = ui.available_width().max(320.0);

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                    icons::paint(
                        ui.painter(),
                        Rect::from_center_size(icon_rect.center(), Vec2::splat(20.0)),
                        Icon::Equalizer,
                        self.accent(),
                    );
                    ui.label(theme::heading("听歌统计", 23.0, p.text));
                });
                ui.add_space(3.0);
                ui.label(theme::rich(
                    "只统计有效收听：长曲听满一半、短曲播放即计；喜欢与最近播放不计入",
                    11.4,
                    p.text_dim,
                ));
            });
        });
        ui.add_space(14.0);

        // 维度切换
        if self.stats_tab >= Self::STATS_TABS.len() {
            self.stats_tab = 0;
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (index, label) in Self::STATS_TABS.iter().enumerate() {
                let selected = self.stats_tab == index;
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
                    self.stats_tab = index;
                }
            }
        });
        ui.add_space(12.0);

        // 计算报表（history 有限，按帧聚合成本可忽略）
        let report = self.build_stats_report();

        ui.allocate_ui_with_layout(
            vec2(width, ui.available_height()),
            Layout::top_down(Align::Min),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("stats_sections")
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.stats_tab {
                        0 => self.draw_stats_overview(ui, width, &report),
                        1 => self.draw_stats_dim(ui, width, &report.songs, "歌曲"),
                        2 => self.draw_stats_dim(ui, width, &report.artists, "歌手"),
                        3 => self.draw_stats_dim(ui, width, &report.albums, "专辑"),
                        _ => self.draw_stats_dim(ui, width, &report.playlists, "歌单"),
                    });
            },
        );
    }

    /// 从 store 的 history 与曲库标签聚合统计报表；一维度一文件落盘，当日命中即复用。
    fn build_stats_report(&self) -> stats::StatsReport {
        let today = crate::store::today_key();
        let keys: Vec<String> = self
            .tracks
            .iter()
            .map(|track| track.path.to_string_lossy().into_owned())
            .collect();
        let fingerprint = crate::cache::library_fingerprint(&keys);
        let root = crate::cache::root();
        let dim = |name: &str| {
            crate::cache_store::get_stats_dim::<Vec<stats::DimStat>>(name, &today, &fingerprint)
        };
        use crate::cache_layout as layout;
        let overview = crate::cache_store::get_stats_dim::<stats::StatsReport>(
            layout::STATS_DIMS[0],
            &today,
            &fingerprint,
        );
        if let (Some(report), Some(songs), Some(artists), Some(albums), Some(playlists)) = (
            overview,
            dim("songs"),
            dim("artists"),
            dim("albums"),
            dim("playlists"),
        ) {
            return stats::StatsReport {
                today_count: report.today_count,
                today_listened: report.today_listened,
                total_count: report.total_count,
                total_listened: report.total_listened,
                top_songs: report.top_songs,
                songs,
                artists,
                albums,
                playlists,
            };
        }

        let now = Store::now_secs();
        let from = crate::heat::window_start(now);
        let stats = stats::collect_stats(&self.store.history, from);
        let labels: Vec<StatLabel> = self
            .tracks
            .iter()
            .map(|track| StatLabel {
                key: track.path.to_string_lossy().into_owned(),
                artist: track.artist.clone(),
                album: track.album.clone(),
            })
            .collect();
        let playlist_refs: Vec<(String, Vec<String>)> = self
            .store
            .playlists
            .iter()
            .map(|list| (list.name.clone(), list.tracks.clone()))
            .collect();
        // 今日起点：本地自然日 00:00
        let today_start = local_today_start(now);
        let report = stats::build(
            &stats,
            &labels,
            &playlist_refs,
            today_start,
            &self.store.history,
            10,
        );
        crate::cache::write_dated(
            &crate::cache_layout::stats_path(&root, "overview"),
            &today,
            &fingerprint,
            &report,
        );
        let dims = [
            (layout::STATS_DIMS[1], report.songs.clone()),
            (layout::STATS_DIMS[2], report.artists.clone()),
            (layout::STATS_DIMS[3], report.albums.clone()),
            (layout::STATS_DIMS[4], report.playlists.clone()),
        ];
        for (name, rows) in dims {
            crate::cache::write_dated(
                &crate::cache_layout::stats_path(&root, name),
                &today,
                &fingerprint,
                &rows,
            );
        }
        report
    }

    /// 概览：四张指标卡 + 歌手雷达 + 常听 Top10
    fn draw_stats_overview(&mut self, ui: &mut egui::Ui, width: f32, report: &stats::StatsReport) {
        let p = self.p();
        let accent = self.accent();
        let gap = 10.0;
        let cell = (width - gap * 3.0) / 4.0;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            self.stat_card(
                ui,
                cell,
                "今日次数",
                &report.today_count.to_string(),
                "首",
                accent,
                p,
            );
            self.stat_card(
                ui,
                cell,
                "今日时长",
                &format_duration(report.today_listened),
                "",
                accent,
                p,
            );
            self.stat_card(
                ui,
                cell,
                "累计次数",
                &report.total_count.to_string(),
                "首",
                accent,
                p,
            );
            self.stat_card(
                ui,
                cell,
                "累计时长",
                &format_duration(report.total_listened),
                "",
                accent,
                p,
            );
        });
        ui.add_space(14.0);

        // 歌手雷达 + 常听 Top10 并排
        let half = (width - gap) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            widgets::card(ui, p, half, |ui| {
                card_heading(
                    ui,
                    p,
                    "歌手雷达",
                    "近 30 天最常听的歌手，越靠外播放次数越多",
                );
                ui.add_space(6.0);
                let radar = stats::radar(&report.artists, 6);
                draw_radar(ui, half - 28.0, &radar, accent, p);
            });
            widgets::card(ui, p, half, |ui| {
                card_heading(ui, p, "常听 Top 10", "近 30 天播放次数最多的歌曲");
                ui.add_space(6.0);
                draw_rank_list(ui, half - 28.0, &report.top_songs, accent, p);
            });
        });
        ui.add_space(14.0);

        // 歌单时长统计开关
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                "统计口径",
                "歌单维度默认统计播放次数与时长；关闭后只统计次数",
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(theme::rich("统计歌单时长", 11.6, p.text));
                if widgets::switch(ui, self.config.stats_playlist_duration, p, accent) {
                    self.config.stats_playlist_duration = !self.config.stats_playlist_duration;
                    self.config.save();
                }
            });
        });
    }

    fn stat_card(
        &self,
        ui: &mut egui::Ui,
        width: f32,
        label: &str,
        value: &str,
        unit: &str,
        accent: Color32,
        p: theme::Palette,
    ) {
        let height = 84.0;
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        ui.painter().rect_filled(rect, theme::RADIUS_CARD, p.card);
        ui.painter().rect_stroke(
            rect,
            theme::RADIUS_CARD,
            egui::Stroke::new(1.0, theme::with_opacity(accent, 0.18)),
            egui::StrokeKind::Inside,
        );
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 14.0, rect.top() + 12.0),
                vec2(rect.width() - 24.0, 18.0),
            ),
            label,
            11.0,
            p.text_dim,
        );
        let shown = if unit.is_empty() {
            value.to_string()
        } else {
            format!("{value} {unit}")
        };
        theme::text_in_bold(
            ui.painter(),
            ui,
            Rect::from_min_size(
                pos2(rect.left() + 14.0, rect.top() + 36.0),
                vec2(rect.width() - 24.0, 32.0),
            ),
            &shown,
            22.0,
            accent,
        );
    }

    /// 单维度列表：歌单维度遵守「统计歌单时长」开关
    fn draw_stats_dim(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        items: &[DimStat],
        dimension: &str,
    ) {
        let p = self.p();
        let accent = self.accent();
        widgets::card(ui, p, width, |ui| {
            card_heading(
                ui,
                p,
                dimension,
                "按近 30 天有效收听聚合，喜欢与最近播放不计入",
            );
            ui.add_space(6.0);
            if items.is_empty() {
                ui.label(theme::rich(
                    "还没有统计记录，先听几首歌吧",
                    11.4,
                    p.text_dim,
                ));
                return;
            }
            let show_duration = dimension != "歌单" || self.config.stats_playlist_duration;
            let row_h = 30.0;
            for (index, item) in items.iter().enumerate() {
                let row = ui
                    .allocate_exact_size(vec2(width - 28.0, row_h), Sense::hover())
                    .0;
                if index % 2 == 0 {
                    ui.painter()
                        .rect_filled(row, theme::RADIUS_SM, theme::with_opacity(p.bg, 0.6));
                }
                let name_rect = Rect::from_min_size(
                    pos2(row.left() + 8.0, row.top()),
                    vec2(row.width() * 0.5, row_h),
                );
                let count_rect = Rect::from_min_size(
                    pos2(row.left() + row.width() * 0.52, row.top()),
                    vec2(row.width() * 0.18, row_h),
                );
                let time_rect = Rect::from_min_size(
                    pos2(row.left() + row.width() * 0.72, row.top()),
                    vec2(row.width() * 0.26, row_h),
                );
                theme::text_in(
                    ui.painter(),
                    ui,
                    name_rect,
                    &format!("{}. {}", index + 1, item.name),
                    11.4,
                    if index < 3 { accent } else { p.text },
                );
                theme::text_in(
                    ui.painter(),
                    ui,
                    count_rect,
                    &format!("{} 次", item.count),
                    11.0,
                    p.text_dim,
                );
                if show_duration {
                    theme::text_in(
                        ui.painter(),
                        ui,
                        time_rect,
                        &format_duration(item.listened),
                        11.0,
                        p.text_dim,
                    );
                }
            }
        });
    }
}

/// 手绘歌手雷达：正 n 边形网格 + 数据多边形。
fn draw_radar(
    ui: &mut egui::Ui,
    size: f32,
    data: &[(String, f32)],
    accent: Color32,
    p: theme::Palette,
) {
    let side = size.max(120.0);
    let (rect, _) = ui.allocate_exact_size(vec2(side, side + 40.0), Sense::hover());
    let center = pos2(rect.center().x, rect.top() + side / 2.0);
    let radius = side / 2.0 - 20.0;
    let painter = ui.painter();
    let n = data.len();
    if n < 3 {
        theme::text_in(
            painter,
            ui,
            Rect::from_center_size(center, vec2(side, 40.0)),
            "听歌数据不足，暂时画不出雷达",
            10.6,
            p.text_dim,
        );
        return;
    }
    let point = |i: usize, r: f32| -> Pos2 {
        let angle = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / n as f32;
        pos2(center.x + angle.cos() * r, center.y + angle.sin() * r)
    };
    // 网格：三层
    for ring in 1..=3 {
        let r = radius * ring as f32 / 3.0;
        let pts: Vec<Pos2> = (0..n).map(|i| point(i, r)).collect();
        painter.add(egui::Shape::closed_line(
            pts,
            egui::Stroke::new(0.8, theme::with_opacity(p.text_dim, 0.35)),
        ));
    }
    for i in 0..n {
        painter.line_segment(
            [center, point(i, radius)],
            egui::Stroke::new(0.8, theme::with_opacity(p.text_dim, 0.35)),
        );
    }
    // 数据多边形
    let data_pts: Vec<Pos2> = data
        .iter()
        .enumerate()
        .map(|(i, (_, value))| point(i, radius * value.clamp(0.0, 1.0)))
        .collect();
    painter.add(egui::Shape::closed_line(
        data_pts.clone(),
        egui::Stroke::new(1.6, accent),
    ));
    for pt in data_pts {
        painter.circle_filled(pt, 2.5, accent);
    }
    // 轴标签（取歌手名前 4 字，底部横排避免重叠）
    for (i, (name, _)) in data.iter().enumerate() {
        let label: String = name.chars().take(4).collect();
        let lp = point(i, radius + 12.0);
        theme::text_in(
            painter,
            ui,
            Rect::from_center_size(lp, vec2(56.0, 16.0)),
            &label,
            9.0,
            p.text_dim,
        );
    }
}

/// 常听榜：名次 + 歌曲名 + 次数
fn draw_rank_list(
    ui: &mut egui::Ui,
    width: f32,
    items: &[DimStat],
    accent: Color32,
    p: theme::Palette,
) {
    if items.is_empty() {
        ui.label(theme::rich("还没有统计记录", 11.4, p.text_dim));
        return;
    }
    let row_h = 28.0;
    for (index, item) in items.iter().enumerate() {
        let row = ui.allocate_exact_size(vec2(width, row_h), Sense::hover()).0;
        theme::text_in_bold(
            ui.painter(),
            ui,
            Rect::from_min_size(row.min, vec2(22.0, row_h)),
            &(index + 1).to_string(),
            11.0,
            if index < 3 { accent } else { p.text_dim },
        );
        let name_rect = Rect::from_min_size(
            pos2(row.left() + 26.0, row.top()),
            vec2(row.width() - 90.0, row_h),
        );
        let file_name = std::path::Path::new(&item.name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&item.name);
        theme::text_in(ui.painter(), ui, name_rect, file_name, 11.0, p.text);
        theme::text_in(
            ui.painter(),
            ui,
            Rect::from_min_size(pos2(row.right() - 58.0, row.top()), vec2(58.0, row_h)),
            &format!("{} 次", item.count),
            10.6,
            p.text_dim,
        );
    }
}

/// 本地自然日 00:00 的 Unix 秒；解析失败时回落到 now（今日为空）。
fn local_today_start(now: i64) -> i64 {
    use chrono::Local;
    Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|naive| naive.and_local_timezone(Local).single())
        .map(|dt| dt.timestamp())
        .unwrap_or(now)
}

/// 秒数格式化为「X 小时 Y 分」或「X 分 Y 秒」。
fn format_duration(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    let hours = secs / 3600;
    let mins = (secs % 3600) / 60;
    if hours > 0 {
        format!("{hours}小时{mins}分")
    } else {
        let remainder = secs % 60;
        format!("{mins}分{remainder}秒")
    }
}
