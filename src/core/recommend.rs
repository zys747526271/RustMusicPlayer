//! 推荐编排层：把 `heat` 的通用算法组装成各个首页功能模块。
//!
//! 每日推荐 / 猜你喜欢 / 听了又听共用一份口味画像与热度排序，
//! 只按配方（`Recipe`）改变熟悉度配比；新歌推荐取近 30 天未听过的曲目。
//! 纯计算，不碰 UI / IO，缓存与装配在调用方完成。

use std::collections::BTreeMap;

use super::heat::{self, Recipe, TrackFact, TrackStats};

/// 每日推荐条数
pub const DAILY_COUNT: usize = 20;
/// 常听榜条数（首页 3×3 网格，正好铺满）
pub const TOP_COUNT: usize = 9;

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
/// `now` 为当前 Unix 秒，驱动 30 天新近度衰减。
pub fn build_context(facts: &[TrackFact], now: i64) -> RankContext {
    let profile = heat::build_taste(facts);
    let ranked = heat::rank(facts, &profile, now);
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

/// 沉默阈值：超过 14 天没听、但累计听过（count>0）的曲目算「久未听的老歌」。
const STALE_SECS: i64 = 14 * 24 * 3600;
/// 新歌推荐里「没怎么听过」的占比（其余为「听过但久未听」）
const NEW_RATIO: f32 = 0.7;

/// 新歌推荐（QQ 音乐式配方）：没怎么听过的歌 7 成 + 以前听过但超过 14 天没听的沉默老歌 3 成。
/// - 新歌组：`count == 0`，从没产生过有效收听；
/// - 沉默老歌组：`count > 0 && now - last_play > 14 天`；
/// 两组都按 key 稳定排序（自然日可复现），组内不足时用另一组补齐。
pub fn new_songs(facts: &[TrackFact], count: usize, now: i64) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let mut fresh: Vec<String> = facts
        .iter()
        .filter(|fact| fact.stats.count == 0)
        .map(|fact| fact.key.clone())
        .collect();
    fresh.sort();
    let mut stale: Vec<String> = facts
        .iter()
        .filter(|fact| {
            fact.stats.count > 0
                && fact.stats.last_play > 0
                && (now - fact.stats.last_play) > STALE_SECS
        })
        .map(|fact| fact.key.clone())
        .collect();
    stale.sort();

    let fresh_want = (count as f32 * NEW_RATIO).round() as usize;
    let mut out = Vec::with_capacity(count.min(fresh.len() + stale.len()));
    let (mut fi, mut si) = (0usize, 0usize);
    while out.len() < count && (fi < fresh.len() || si < stale.len()) {
        let take_fresh =
            fi < fresh.len() && (out.len() - si.min(stale.len()) < fresh_want || si >= stale.len());
        if take_fresh {
            out.push(fresh[fi].clone());
            fi += 1;
        } else if si < stale.len() {
            out.push(stale[si].clone());
            si += 1;
        } else if fi < fresh.len() {
            out.push(fresh[fi].clone());
            fi += 1;
        } else {
            break;
        }
    }
    out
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
        let now = 1_700_000_000 + 100;
        let ctx = build_context(&facts, now);
        let a = daily(&ctx);
        let b = daily(&ctx);
        assert_eq!(a, b, "同一上下文的每日推荐必须可复现（自然日固定）");
        assert_eq!(a.len(), DAILY_COUNT);
        assert_eq!(most_played(&ctx).len(), TOP_COUNT);
        assert_eq!(guess_like(&ctx, 12).len(), 12);
        assert_eq!(also_listen(&ctx, 12).len(), 12);
    }

    #[test]
    fn new_songs_mix_fresh_and_stale_at_seven_three() {
        let (labels, stats) = labels_and_stats();
        let facts = assemble_facts(&labels, &stats);
        let now = 1_700_000_000 + 100;
        // 10 首听过（last_play≈now，非沉默），20 首从没听过 → 10 首里 7 新 + 3 沉默
        // 但当前 stats 里的 10 首都是"最近听过"，沉默组为空，故全由新歌补齐。
        let fresh = new_songs(&facts, 10, now);
        assert_eq!(fresh.len(), 10);
        assert!(fresh.iter().all(|key| !stats.contains_key(key)));

        // 构造沉默老歌：听过但 30 天前
        let mut with_stale = facts.clone();
        for fact in with_stale.iter_mut().take(3) {
            fact.stats.last_play = now - 20 * 24 * 3600;
        }
        let mixed = new_songs(&with_stale, 10, now);
        assert_eq!(mixed.len(), 10);
        let stale_keys: Vec<&String> = with_stale.iter().take(3).map(|fact| &fact.key).collect();
        let stale_in = mixed.iter().filter(|key| stale_keys.contains(key)).count();
        assert_eq!(stale_in, 3, "7:3 配方应有 3 首沉默老歌：{mixed:?}");
    }

    #[test]
    fn daily_and_guess_like_are_both_half_familiar() {
        let (labels, stats) = labels_and_stats();
        let facts = assemble_facts(&labels, &stats);
        let ctx = build_context(&facts, 1_700_000_000 + 100);
        let familiar: Vec<&String> = stats.keys().collect();
        let daily_familiar = daily(&ctx)
            .iter()
            .filter(|key| familiar.contains(key))
            .count();
        let guess_familiar = guess_like(&ctx, DAILY_COUNT)
            .iter()
            .filter(|key| familiar.contains(key))
            .count();
        assert_eq!(daily_familiar, DAILY_COUNT / 2, "每日推荐新歌/老歌对半");
        assert_eq!(guess_familiar, DAILY_COUNT / 2, "猜你喜欢仍是常听对半");
    }
}
