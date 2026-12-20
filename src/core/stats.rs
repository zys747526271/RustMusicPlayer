//! 收听统计聚合（UI-118）。
//!
//! 数据源只有 `history`（有效收听事件）与曲库标签，**不含喜欢 / 最近播放集合**——
//! 那两个是浏览集合，不是统计维度，天然排除。按歌曲 / 歌手 / 专辑 / 歌单
//! 四个维度聚合次数与时长，并给出常听 Top10、歌手雷达归一化值。
//! 纯计算，不依赖 UI / IO，可在单测里用合成事件验证。

use std::collections::BTreeMap;

use super::heat::TrackStats;
use super::store::PlayEvent;

/// 单个统计维度条目
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DimStat {
    pub name: String,
    pub count: u32,
    pub listened: f64,
}

/// 完整统计报表
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct StatsReport {
    /// 今日有效次数
    pub today_count: u32,
    /// 今日有效时长（秒）
    pub today_listened: f64,
    /// 累计有效次数（历史窗口内）
    pub total_count: u64,
    /// 累计有效时长（秒）
    pub total_listened: f64,
    /// 常听歌曲 Top10（按次数）
    pub top_songs: Vec<DimStat>,
    /// 全量歌曲维度（按次数降序，供歌曲维度页）
    pub songs: Vec<DimStat>,
    /// 歌手维度（按次数降序）
    pub artists: Vec<DimStat>,
    /// 专辑维度
    pub albums: Vec<DimStat>,
    /// 自建歌单维度；每首歌可属于多个歌单，分别计入
    pub playlists: Vec<DimStat>,
}

/// 曲目统计所需的内容标签（不依赖完整 Track）
#[derive(Clone, Debug)]
pub struct StatLabel {
    pub key: String,
    pub artist: String,
    pub album: String,
}

/// 聚合后的单曲窗口统计（键为曲目路径）
pub type StatMap = BTreeMap<String, TrackStats>;

/// 从收听事件构建窗口内的单曲统计。
pub fn collect_stats(history: &BTreeMap<String, Vec<PlayEvent>>, from: i64) -> StatMap {
    let mut out = StatMap::new();
    for (key, events) in history {
        let mut stats = TrackStats::default();
        for event in events.iter().filter(|event| event.at >= from) {
            stats.absorb(event.listened, event.at);
        }
        if stats.count > 0 {
            out.insert(key.clone(), stats);
        }
    }
    out
}

/// 今日起点（本地时间戳，Unix 秒）：由调用方用 chrono 计算后传入，保持本层纯计算。
/// `today_start` 之后的事件计入「今日」。
pub fn build(
    stats: &BTreeMap<String, TrackStats>,
    labels: &[StatLabel],
    playlists: &[(String, Vec<String>)],
    today_start: i64,
    events: &BTreeMap<String, Vec<PlayEvent>>,
    top_n: usize,
) -> StatsReport {
    let mut report = StatsReport::default();
    for stat in stats.values() {
        report.total_count += stat.count as u64;
        report.total_listened += stat.listened as f64;
    }
    // 今日：直接扫事件，避免重复计入窗口统计里已经聚合过的记录。
    for events in events.values() {
        for event in events.iter().filter(|event| event.at >= today_start) {
            report.today_count = report.today_count.saturating_add(1);
            report.today_listened += event.listened as f64;
        }
    }

    let mut songs: Vec<DimStat> = stats
        .iter()
        .map(|(key, stat)| DimStat {
            name: key.clone(),
            count: stat.count,
            listened: stat.listened as f64,
        })
        .collect();
    sort_stats(&mut songs);
    report.top_songs = songs.iter().take(top_n).cloned().collect();
    report.songs = songs;

    let mut artist_map: BTreeMap<String, DimStat> = BTreeMap::new();
    let mut album_map: BTreeMap<String, DimStat> = BTreeMap::new();
    for label in labels {
        let Some(stat) = stats.get(&label.key) else {
            continue;
        };
        accum(&mut artist_map, &label.artist, stat);
        let album = if label.album.is_empty() {
            "未知专辑"
        } else {
            &label.album
        };
        accum(&mut album_map, album, stat);
    }
    report.artists = flatten(artist_map);
    report.albums = flatten(album_map);

    // 歌单维度：按歌单内曲目（可在 stats 中找到的）聚合。喜欢/最近不在 playlists 内，天然排除。
    let mut playlist_vec: Vec<DimStat> = Vec::new();
    for (name, keys) in playlists {
        let mut stat = DimStat {
            name: name.clone(),
            count: 0,
            listened: 0.0,
        };
        for key in keys {
            if let Some(track_stat) = stats.get(key) {
                stat.count = stat.count.saturating_add(track_stat.count);
                stat.listened += track_stat.listened as f64;
            }
        }
        if stat.count > 0 {
            playlist_vec.push(stat);
        }
    }
    sort_stats(&mut playlist_vec);
    report.playlists = playlist_vec;

    report
}

fn accum(map: &mut BTreeMap<String, DimStat>, name: &str, stat: &TrackStats) {
    if name.is_empty() {
        return;
    }
    let entry = map.entry(name.to_string()).or_insert_with(|| DimStat {
        name: name.to_string(),
        count: 0,
        listened: 0.0,
    });
    entry.count = entry.count.saturating_add(stat.count);
    entry.listened += stat.listened as f64;
}

fn flatten(map: BTreeMap<String, DimStat>) -> Vec<DimStat> {
    let mut out: Vec<DimStat> = map.into_values().collect();
    sort_stats(&mut out);
    out
}

/// 排序：次数降序 → 时长降序 → 名称升序，保证结果稳定可复现。
pub fn sort_stats(items: &mut [DimStat]) {
    items.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.listened.total_cmp(&a.listened))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// 歌手雷达：取前 `n` 个歌手，次数归一化到 0..1（最多者 = 1）。
pub fn radar(stats: &[DimStat], n: usize) -> Vec<(String, f32)> {
    let top: Vec<&DimStat> = stats.iter().take(n).collect();
    let max = top.iter().map(|stat| stat.count).max().unwrap_or(0);
    top.into_iter()
        .map(|stat| {
            let value = if max == 0 {
                0.0
            } else {
                stat.count as f32 / max as f32
            };
            (stat.name.clone(), value)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: i64, listened: f32) -> PlayEvent {
        PlayEvent { at, listened }
    }

    #[test]
    fn collect_stats_filters_window_and_merges() {
        let mut history = BTreeMap::new();
        history.insert(
            "a".to_string(),
            vec![event(90, 60.0), event(100, 40.0), event(10, 5.0)],
        );
        let stats = collect_stats(&history, 50);
        let entry = stats.get("a").unwrap();
        assert_eq!(entry.count, 2);
        assert_eq!(entry.listened, 100.0);
        assert_eq!(entry.last_play, 100);
    }

    #[test]
    fn build_aggregates_all_dimensions_and_excludes_collections() {
        let mut stats = StatMap::new();
        stats.insert(
            "a".into(),
            TrackStats {
                count: 3,
                listened: 300.0,
                last_play: 100,
            },
        );
        stats.insert(
            "b".into(),
            TrackStats {
                count: 1,
                listened: 60.0,
                last_play: 90,
            },
        );
        let labels = vec![
            StatLabel {
                key: "a".into(),
                artist: "周杰伦".into(),
                album: "叶惠美".into(),
            },
            StatLabel {
                key: "b".into(),
                artist: "周杰伦".into(),
                album: "七里香".into(),
            },
        ];
        let playlists = vec![("通勤".to_string(), vec!["a".to_string(), "b".to_string()])];
        let mut events = BTreeMap::new();
        events.insert(
            "a".into(),
            vec![event(100, 100.0), event(80, 100.0), event(20, 100.0)],
        );
        events.insert("b".into(), vec![event(90, 60.0)]);
        let r = build(&stats, &labels, &playlists, 90, &events, 10);
        assert_eq!(r.total_count, 4);
        assert_eq!(r.total_listened, 360.0);
        // 今日起点 90：事件 a@100、b@90 计入，a@80/a@20 不计
        assert_eq!(r.today_count, 2);
        assert_eq!(r.today_listened, 160.0);
        assert_eq!(r.top_songs[0].name, "a");
        // 同一歌手两条合并
        assert_eq!(r.artists.len(), 1);
        assert_eq!(r.artists[0].name, "周杰伦");
        assert_eq!(r.artists[0].count, 4);
        assert_eq!(r.albums.len(), 2);
        assert_eq!(r.playlists.len(), 1);
        assert_eq!(r.playlists[0].name, "通勤");
        assert_eq!(r.playlists[0].count, 4);
    }

    #[test]
    fn radar_normalizes_to_max_one() {
        let stats = vec![
            DimStat {
                name: "A".into(),
                count: 10,
                listened: 0.0,
            },
            DimStat {
                name: "B".into(),
                count: 5,
                listened: 0.0,
            },
            DimStat {
                name: "C".into(),
                count: 0,
                listened: 0.0,
            },
        ];
        let r = radar(&stats, 3);
        assert_eq!(r[0], ("A".to_string(), 1.0));
        assert!((r[1].1 - 0.5).abs() < f32::EPSILON);
        assert_eq!(r[2].1, 0.0);
        assert_eq!(radar(&[], 6).len(), 0);
    }

    #[test]
    fn sort_is_stable_on_count_then_name() {
        let mut items = vec![
            DimStat {
                name: "b".into(),
                count: 2,
                listened: 10.0,
            },
            DimStat {
                name: "a".into(),
                count: 2,
                listened: 10.0,
            },
            DimStat {
                name: "c".into(),
                count: 3,
                listened: 1.0,
            },
        ];
        sort_stats(&mut items);
        assert_eq!(items[0].name, "c", "次数优先");
        assert_eq!(items[1].name, "a", "次数时长相同按名称");
    }
}
