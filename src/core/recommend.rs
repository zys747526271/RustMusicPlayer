//! 推荐编排层：把 `heat` 的通用算法组装成各个首页功能模块。
//!
//! 每日推荐 / 猜你喜欢 / 听了又听共用一份口味画像与热度排序，
//! 只按配方（`Recipe`）改变熟悉度配比；新歌推荐取近 30 天未听过的曲目。
//! 纯计算，不碰 UI / IO，缓存与装配在调用方完成。

use std::collections::BTreeMap;

use super::heat::{self, Recipe, TrackFact, TrackStats};

/// 每日推荐条数
pub const DAILY_COUNT: usize = 20;
/// 常听榜条数
pub const TOP_COUNT: usize = 10;

/// 单曲的内容标签（路径 / 歌手 / 专辑），从 Track 提取后传入，避免本层依赖库扫描。
#[derive(Clone, Debug)]
pub struct TrackLabel {
    pub key: String,
    pub artist: String,
    pub album: String,
}

/// 把标签与近 30 天统计装配成算法输入；无统计的曲目以零值参与（会被判为冷门 / 新歌）。
pub fn assemble_facts(
    labels: &[TrackLabel],
    stats: &BTreeMap<String, TrackStats>,
) -> Vec<TrackFact> {
    labels
        .iter()
        .map(|label| TrackFact {
            key: label.key.clone(),
            artist: label.artist.clone(),
            album: label.album.clone(),
            stats: stats.get(&label.key).cloned().unwrap_or_default(),
        })
        .collect()
}

/// 一次完整的推荐计算上下文：共享的热度排序。
/// 各功能复用同一上下文，避免每个入口重复算画像与分值。
pub struct RankContext {
    pub ranked: heat::Ranked,
}

/// 构建共享上下文（口味画像只用于生成本次排序，不对外保留）。
pub fn build_context(facts: &[TrackFact]) -> RankContext {
    let profile = heat::build_taste(facts);
    let ranked = heat::rank(facts, &profile);
    RankContext { ranked }
}

/// 每日推荐：常听 1/3 + 冷门 2/3，20 首，引导试新。
pub fn daily(ctx: &RankContext) -> Vec<String> {
    heat::select(Recipe::Daily, &ctx.ranked, DAILY_COUNT)
}

/// 猜你喜欢：常听 1/2 + 冷门 1/2。
pub fn guess_like(ctx: &RankContext, count: usize) -> Vec<String> {
    heat::select(Recipe::GuessLike, &ctx.ranked, count)
}

/// 听了又听：常听 80% + 陌生 20%。
pub fn also_listen(ctx: &RankContext, count: usize) -> Vec<String> {
    heat::select(Recipe::AlsoListen, &ctx.ranked, count)
}

/// 常听榜 Top 10。
pub fn most_played(ctx: &RankContext) -> Vec<String> {
    heat::top_ranked(&ctx.ranked, TOP_COUNT)
}

/// 新歌推荐：近 30 天没有有效收听记录的曲目，按 key 稳定排序取前 count 首。
pub fn new_songs(facts: &[TrackFact], count: usize) -> Vec<String> {
    let mut fresh: Vec<String> = facts
        .iter()
        .filter(|fact| fact.stats.count == 0)
        .map(|fact| fact.key.clone())
        .collect();
    fresh.sort();
    fresh.truncate(count);
    fresh
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels_and_stats() -> (Vec<TrackLabel>, BTreeMap<String, TrackStats>) {
        let mut labels = Vec::new();
        let mut stats = BTreeMap::new();
        for i in 0..30 {
            let key = format!("track{i:02}.flac");
            labels.push(TrackLabel {
                key: key.clone(),
                artist: if i < 10 { "周杰伦" } else { "其他" }.to_string(),
                album: format!("专辑{}", i / 5),
            });
            if i < 10 {
                stats.insert(
                    key,
                    TrackStats {
                        count: 30 - i as u32,
                        listened: (3000 - i * 100) as f32,
                        last_play: 1_700_000_000 + i as i64,
                    },
                );
            }
        }
        (labels, stats)
    }

    #[test]
    fn functions_share_one_context_and_return_stable_lists() {
        let (labels, stats) = labels_and_stats();
        let facts = assemble_facts(&labels, &stats);
        let ctx = build_context(&facts);
        let a = daily(&ctx);
        let b = daily(&ctx);
        assert_eq!(a, b, "同一上下文的每日推荐必须可复现（自然日固定）");
        assert_eq!(a.len(), DAILY_COUNT);
        assert_eq!(most_played(&ctx).len(), TOP_COUNT);
        assert_eq!(guess_like(&ctx, 12).len(), 12);
        assert_eq!(also_listen(&ctx, 12).len(), 12);
    }

    #[test]
    fn new_songs_are_never_played_tracks() {
        let (labels, stats) = labels_and_stats();
        let facts = assemble_facts(&labels, &stats);
        let fresh = new_songs(&facts, 8);
        assert_eq!(fresh.len(), 8);
        assert!(fresh.iter().all(|key| !stats.contains_key(key)));
        assert!(
            fresh.windows(2).all(|pair| pair[0] <= pair[1]),
            "新歌列表按 key 稳定排序"
        );
    }

    #[test]
    fn daily_leads_more_cold_than_guess_like() {
        let (labels, stats) = labels_and_stats();
        let facts = assemble_facts(&labels, &stats);
        let ctx = build_context(&facts);
        let familiar: Vec<&String> = stats.keys().collect();
        let daily_familiar = daily(&ctx)
            .iter()
            .filter(|key| familiar.contains(key))
            .count();
        let guess_familiar = guess_like(&ctx, DAILY_COUNT)
            .iter()
            .filter(|key| familiar.contains(key))
            .count();
        assert!(
            guess_familiar >= daily_familiar,
            "猜你喜欢应比每日推荐更偏常听：guess={guess_familiar} daily={daily_familiar}"
        );
    }
}
