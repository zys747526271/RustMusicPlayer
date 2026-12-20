//! 推荐热度算法（多因子、可复用）。
//!
//! 这里只做纯计算：输入统计特征与用户口味画像，输出分值、排序、分层选曲。
//! 随机跳转（`shuffle`）、首页推荐、统计卡片（常听榜）共用这一套，
//! 避免每个功能各写一份热度算法。所有函数都不依赖 UI / IO，可独立单测。

use std::collections::HashMap;

/// 统计窗口：近 30 天（秒）
pub const WINDOW_SECS: i64 = 30 * 24 * 3600;
/// 长曲阈值（秒）：超过该时长才要求听满一半才计数
pub const SCROBBLE_MIN_SECS: f32 = 30.0;
/// 长曲计入所需的最低收听比例
pub const SCROBBLE_HALF: f32 = 0.5;

/// 一次收听是否计入「播放次数 + 累计时长」。
///
/// - 曲长 < 30 秒：播放即计（这类音频极罕见，不做听满要求）；
/// - 曲长 ≥ 30 秒：听满一半才计，切歌试听前奏不计次也不计时。
pub fn is_valid_scrobble(track_secs: f32, listened_secs: f32) -> bool {
    if !track_secs.is_finite() || track_secs <= 0.0 {
        return false;
    }
    if !listened_secs.is_finite() || listened_secs <= 0.0 {
        return false;
    }
    if track_secs < SCROBBLE_MIN_SECS {
        return true;
    }
    listened_secs >= track_secs * SCROBBLE_HALF
}

/// 单曲在统计窗口内的聚合特征
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackStats {
    /// 有效播放次数（已过滤短播放）
    pub count: u32,
    /// 有效累计收听秒数
    pub listened: f32,
    /// 最近一次有效收听的 Unix 时间戳（秒）
    pub last_play: i64,
}

impl TrackStats {
    /// 合并一次有效收听事件。
    pub fn absorb(&mut self, listened: f32, at: i64) {
        self.count = self.count.saturating_add(1);
        self.listened += listened.max(0.0);
        self.last_play = self.last_play.max(at);
    }
}

/// 参与热度计算的单曲事实（路径 + 内容标签 + 统计特征）
#[derive(Clone, Debug)]
pub struct TrackFact {
    pub key: String,
    pub artist: String,
    pub album: String,
    pub stats: TrackStats,
}

/// 用户口味画像：从近 30 天热门曲目聚合出的歌手 / 专辑权重。
/// 「类型」维度当前以专辑近似（`Track` 暂无独立 genre 字段），预留扩展位。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct TasteProfile {
    #[serde(default)]
    pub artists: HashMap<String, f32>,
    #[serde(default)]
    pub albums: HashMap<String, f32>,
}

/// 从一批曲目事实构建口味画像：权重 = 该标签下所有曲目的有效次数之和。
pub fn build_taste(facts: &[TrackFact]) -> TasteProfile {
    let mut profile = TasteProfile::default();
    for fact in facts {
        let weight = fact.stats.count as f32;
        if weight <= 0.0 {
            continue;
        }
        if !fact.artist.is_empty() {
            *profile.artists.entry(fact.artist.clone()).or_insert(0.0) += weight;
        }
        if !fact.album.is_empty() {
            *profile.albums.entry(fact.album.clone()).or_insert(0.0) += weight;
        }
    }
    profile
}

/// 单曲与用户口味的内容亲和度（0..1）。
/// 歌手 / 专辑命中按画像内最大权重归一化，两者取较大者：
/// 同一歌手的冷门曲也会得到认可，避免只推完全相同的专辑。
pub fn affinity_of(profile: &TasteProfile, fact: &TrackFact) -> f32 {
    let artist_max = profile.artists.values().copied().fold(0.0_f32, f32::max);
    let album_max = profile.albums.values().copied().fold(0.0_f32, f32::max);
    let artist = artist_max
        .max(0.0)
        .gt(&0.0)
        .then(|| profile.artists.get(&fact.artist).copied().unwrap_or(0.0) / artist_max)
        .unwrap_or(0.0);
    let album = album_max
        .max(0.0)
        .gt(&0.0)
        .then(|| profile.albums.get(&fact.album).copied().unwrap_or(0.0) / album_max)
        .unwrap_or(0.0);
    artist.max(album).clamp(0.0, 1.0)
}

/// 热度权重：次数 / 时长 / 内容亲和 / 新近度。
/// 次数与时长都做对数压缩，防止一首循环播放的歌长期霸榜。
const W_COUNT: f32 = 0.40;
const W_LISTENED: f32 = 0.30;
const W_AFFINITY: f32 = 0.15;
/// 新近度权重（30 天滚动窗口内线性衰减，越近越高）
const W_RECENCY: f32 = 0.15;

/// 新近度因子（0..1）：最近听过接近 1，30 天前的为 0，从未听过（last_play=0）为 0。
/// `now` 为当前 Unix 秒。线性衰减，简单可复现。
pub fn recency_of(last_play: i64, now: i64) -> f32 {
    if last_play <= 0 || now <= last_play {
        return if last_play > 0 && now <= last_play {
            1.0
        } else {
            0.0
        };
    }
    let age = (now - last_play) as f32;
    (1.0 - age / WINDOW_SECS as f32).clamp(0.0, 1.0)
}

/// 计算单曲热度分（0..1）。
///
/// `max_count` / `max_listened` 由同批次候选的峰值给出，用于组内归一化；
/// `affinity` 是 [`affinity_of`] 的内容修正因子；
/// `recency` 是 [`recency_of`] 的新近度衰减，让近期听过的曲目在时间维度上占优。
pub fn heat_score(
    stats: &TrackStats,
    max_count: u32,
    max_listened: f32,
    affinity: f32,
    recency: f32,
) -> f32 {
    let count = if max_count == 0 {
        0.0
    } else {
        (1.0 + stats.count as f32).ln() / (1.0 + max_count as f32).ln()
    };
    let listened = if max_listened <= 0.0 {
        0.0
    } else {
        (1.0 + stats.listened.max(0.0)).ln() / (1.0 + max_listened).ln()
    };
    let score = W_COUNT * count
        + W_LISTENED * listened
        + W_AFFINITY * affinity.clamp(0.0, 1.0)
        + W_RECENCY * recency.clamp(0.0, 1.0);
    score.clamp(0.0, 1.0)
}

/// 推荐配方：不同功能对「熟悉 / 陌生」的配比不同。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipe {
    /// 每日推荐：新歌 / 老歌对半（常听 1/2、冷门 1/2），引导试新
    Daily,
    /// 猜你喜欢：偏利用，常听 1/2、冷门 1/2
    GuessLike,
    /// 听了又听：强熟悉，常听 80%、陌生 20%
    AlsoListen,
}

impl Recipe {
    /// 常听组在结果中的占比
    pub fn familiar_ratio(self) -> f32 {
        match self {
            Self::Daily => 0.5,
            Self::GuessLike => 0.5,
            Self::AlsoListen => 0.8,
        }
    }

    /// 常听组在候选中的切分点（按热度排序后的 fraction）。
    /// 每日推荐与输出配比一致取 0.5，候选池和输出两端都对新歌/老歌对半。
    pub fn familiar_cut(self) -> f32 {
        match self {
            Self::Daily | Self::GuessLike => 0.5,
            Self::AlsoListen => 0.5,
        }
    }
}

/// 按热度降序排列的候选项（键 + 分值）
pub type Ranked = Vec<(String, f32)>;

/// 生成排序后的候选列表。分值相同时按 key 排，保证按自然日固定的推荐可复现。
/// `now` 为当前 Unix 秒，用于 30 天新近度衰减。
pub fn rank(facts: &[TrackFact], profile: &TasteProfile, now: i64) -> Ranked {
    let max_count = facts.iter().map(|fact| fact.stats.count).max().unwrap_or(0);
    let max_listened = facts
        .iter()
        .map(|fact| fact.stats.listened)
        .fold(0.0_f32, f32::max);
    let mut scored: Ranked = facts
        .iter()
        .map(|fact| {
            let affinity = affinity_of(profile, fact);
            let recency = recency_of(fact.stats.last_play, now);
            let score = heat_score(&fact.stats, max_count, max_listened, affinity, recency);
            (fact.key.clone(), score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    scored
}

/// 从排序候选中按配方分层抽取 `want` 首。
///
/// 常听组 = 前 `familiar_cut` 段，冷门组 = 其余。两组各自按热度顺序取，
/// 不足时从另一组补齐，保证结果数量尽量满足 `want`。
pub fn select(recipe: Recipe, ranked: &Ranked, want: usize) -> Vec<String> {
    if want == 0 || ranked.is_empty() {
        return Vec::new();
    }
    let cut = (ranked.len() as f32 * recipe.familiar_cut()).round() as usize;
    let cut = cut.clamp(1, ranked.len());
    let (familiar, cold) = ranked.split_at(cut);
    let familiar_want = (want as f32 * recipe.familiar_ratio()).round() as usize;
    let mut out = Vec::with_capacity(want.min(ranked.len()));
    let mut fi = 0;
    let mut ci = 0;
    while out.len() < want.min(ranked.len()) {
        let take_familiar = fi < familiar.len()
            && (out.len() - ci.min(cold.len()) < familiar_want || ci >= cold.len());
        if take_familiar {
            out.push(familiar[fi].0.clone());
            fi += 1;
        } else if ci < cold.len() {
            out.push(cold[ci].0.clone());
            ci += 1;
        } else {
            // 两组都取完就停：不用低分曲目凑满 want，宁可少给。
            break;
        }
    }
    out
}

/// 常听榜 Top N（按热度分降序，过滤掉低于分数线的曲目）。
/// 达标曲目不足 n 首时返回实际数量，不拿没数据的曲目凑数。
pub fn top_ranked(ranked: &Ranked, n: usize, min_score: f32) -> Vec<String> {
    ranked
        .iter()
        .filter(|(_, score)| *score >= min_score)
        .take(n)
        .map(|(key, _)| key.clone())
        .collect()
}

/// 常听榜随机刷新：在达标候选里按热度加权抽 n 首，同一 seed 结果可复现。
/// 只在「热度前 pool 倍」的候选里抽，保证随机不脱离用户口味。
pub fn top_ranked_random(ranked: &Ranked, n: usize, min_score: f32, seed: u64) -> Vec<String> {
    let qualified: Vec<&(String, f32)> = ranked
        .iter()
        .filter(|(_, score)| *score >= min_score)
        .take(n.saturating_mul(3).max(n))
        .collect();
    if qualified.is_empty() {
        return Vec::new();
    }
    // 以 heat 分做权重，用 seed 驱动的 LCG 做无偏加权抽样（不放回）。
    let total: f32 = qualified.iter().map(|(_, score)| *score).sum();
    let mut state = seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut remaining: Vec<&(String, f32)> = qualified;
    let mut left = total;
    let mut out = Vec::with_capacity(n.min(remaining.len()));
    while out.len() < n && !remaining.is_empty() {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let threshold = ((state >> 11) as f64 / (1u64 << 53) as f64) as f32 * left;
        let mut acc = 0.0f32;
        let mut picked = remaining.len() - 1;
        for (i, (_, score)) in remaining.iter().enumerate() {
            acc += *score;
            if acc > threshold {
                picked = i;
                break;
            }
        }
        let (key, score) = remaining.remove(picked);
        out.push(key.clone());
        left -= score;
    }
    out
}

/// 过滤出统计窗口内的事件索引边界（事件按时间升序存储）。
pub fn window_start(now: i64) -> i64 {
    now.saturating_sub(WINDOW_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(key: &str, artist: &str, album: &str, count: u32, listened: f32) -> TrackFact {
        TrackFact {
            key: key.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            stats: TrackStats {
                count,
                listened,
                last_play: 1_700_000_000,
            },
        }
    }

    #[test]
    fn scrobble_rule_matches_industry_standard() {
        // 短曲播放即计
        assert!(is_valid_scrobble(20.0, 0.5));
        assert!(is_valid_scrobble(20.0, 20.0));
        // 长曲听满一半才计
        assert!(!is_valid_scrobble(200.0, 60.0));
        assert!(is_valid_scrobble(200.0, 100.0));
        assert!(is_valid_scrobble(200.0, 150.0));
        // 非法输入不计
        assert!(!is_valid_scrobble(0.0, 10.0));
        assert!(!is_valid_scrobble(200.0, -1.0));
        assert!(!is_valid_scrobble(f32::NAN, 10.0));
    }

    #[test]
    fn heat_prefers_count_and_listened_but_is_log_compressed() {
        let cold = fact("cold", "A", "X", 1, 60.0);
        let hot = fact("hot", "B", "Y", 100, 6000.0);
        let profile = build_taste(&[cold.clone(), hot.clone()]);
        let ranked = rank(&[cold, hot], &profile, 1_700_100_000);
        assert_eq!(ranked[0].0, "hot");
        // 分值归一化到 0..1
        assert!(ranked.iter().all(|(_, score)| (0.0..=1.0).contains(score)));
    }

    #[test]
    fn recency_decays_over_thirty_day_window() {
        let now = 1_700_000_000;
        assert_eq!(recency_of(0, now), 0.0, "从未听过无新近度");
        assert_eq!(recency_of(now, now), 1.0, "刚听过满分");
        assert_eq!(recency_of(now - WINDOW_SECS, now), 0.0, "30 天前归零");
        let mid = recency_of(now - WINDOW_SECS / 2, now);
        assert!((mid - 0.5).abs() < 0.01, "15 天前约半分：{mid}");
        assert!(recency_of(now - WINDOW_SECS - 10, now) == 0.0, "超窗不为负");
    }

    #[test]
    fn recent_track_gets_recency_bonus() {
        let now = 1_700_000_000;
        let mut recent = fact("recent", "A", "X", 5, 500.0);
        let mut stale = fact("stale", "B", "Y", 5, 500.0);
        recent.stats.last_play = now - 3600; // 1 小时前
        stale.stats.last_play = now - WINDOW_SECS; // 30 天前
        let profile = build_taste(&[recent.clone(), stale.clone()]);
        let ranked = rank(&[recent, stale], &profile, now);
        assert_eq!(ranked[0].0, "recent", "同等统计下新近听过的应排前");
    }

    #[test]
    fn affinity_rewards_familiar_artist_and_album() {
        let listener = fact("a", "周杰伦", "叶惠美", 10, 1000.0);
        let profile = build_taste(&[listener]);
        let same_artist = fact("b", "周杰伦", "七里香", 0, 0.0);
        let same_album = fact("c", "其他", "叶惠美", 0, 0.0);
        let stranger = fact("d", "孙燕姿", "遇见", 0, 0.0);
        assert!(affinity_of(&profile, &same_artist) > 0.0);
        assert!(affinity_of(&profile, &same_album) > 0.0);
        assert_eq!(affinity_of(&profile, &stranger), 0.0);
    }

    #[test]
    fn recipe_ratios_match_confirmed_spec() {
        assert!(
            (Recipe::Daily.familiar_ratio() - 0.5).abs() < f32::EPSILON,
            "每日推荐改为新歌/老歌对半"
        );
        assert!((Recipe::GuessLike.familiar_ratio() - 0.5).abs() < f32::EPSILON);
        assert!((Recipe::AlsoListen.familiar_ratio() - 0.8).abs() < f32::EPSILON);
    }

    #[test]
    fn select_respects_familiar_ratio_and_fills_shortfall() {
        let ranked: Ranked = (0..12)
            .map(|i| (format!("t{i}"), 1.0 - i as f32 * 0.05))
            .collect();
        // 12 首，前 6 首常听（cut=0.5）；每日推荐 6 首 → 新歌/老歌对半，常听 3、冷门 3
        let daily = select(Recipe::Daily, &ranked, 6);
        assert_eq!(daily.len(), 6);
        assert_eq!(
            daily
                .iter()
                .filter(|k| ranked[..6].iter().any(|(r, _)| r == *k))
                .count(),
            3,
            "每日推荐新歌/老歌对半"
        );
        // 常听组不够时从冷门补齐
        let also = select(Recipe::AlsoListen, &ranked, 10);
        assert_eq!(also.len(), 10);
    }

    #[test]
    fn top_ranked_takes_head() {
        let ranked: Ranked = vec![("a".into(), 0.9), ("b".into(), 0.8), ("c".into(), 0.7)];
        assert_eq!(top_ranked(&ranked, 2, 0.0), vec!["a", "b"]);
        assert_eq!(
            top_ranked(&ranked, 3, 0.8),
            vec!["a", "b"],
            "低于分数线的不凑数"
        );
    }

    #[test]
    fn select_does_not_pad_with_unqualified_tracks() {
        let ranked: Ranked = vec![("a".into(), 0.9), ("b".into(), 0.1)];
        // 常听组 / 冷门组各 1 首；want=10 时两组取完即停，不循环填充。
        assert_eq!(select(Recipe::Daily, &ranked, 10).len(), 2);
    }

    #[test]
    fn random_top_is_reproducible_and_stays_within_qualified_pool() {
        let ranked: Ranked = (0..20)
            .map(|i| (format!("t{i:02}"), 1.0 - i as f32 * 0.04))
            .collect();
        let a = top_ranked_random(&ranked, 9, 0.5, 42);
        let b = top_ranked_random(&ranked, 9, 0.5, 42);
        assert_eq!(a, b, "同 seed 必须可复现");
        assert_eq!(a.len(), 9);
        let c = top_ranked_random(&ranked, 9, 0.5, 43);
        assert_ne!(a, c, "不同 seed 应该刷新出不同结果");
        let pool: Vec<&String> = ranked.iter().take(27).map(|(key, _)| key).collect();
        assert!(a.iter().all(|key| pool.contains(&key)));
    }

    #[test]
    fn window_start_is_thirty_days() {
        assert_eq!(window_start(1_000_000) + WINDOW_SECS, 1_000_000);
    }
}
