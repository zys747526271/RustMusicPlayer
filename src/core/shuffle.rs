//! 随机播放：队列始终保持来源列表的自然顺序，切曲时按热度加权跳转。
//!
//! 设计要点：
//! - 不再生成一整条洗牌队列。「上一首 / 下一首」沿自然队列走，队列浮层显示的
//!   顺序与列表一致，用户不会看到顺序被莫名其妙打乱。
//! - 随机模式的差异只体现在「向前切曲」：按热度加权跳到队列里的某一首。
//! - 热度分层：常听（有播放记录）与冷门（未听过）各占约一半的抽样权重，
//!   避免一直循环神曲，也保证新歌有出场机会。
//! - 明令禁止连续播同一首：跳转结果排除当前曲。
//! - 权重表由调用方缓存，每播若干首才重算一次，避免每首都 O(n) 扫描曲库。

use crate::library::Track;
use std::collections::{BTreeMap, HashSet};

/// 简单的 xorshift64*，足够做播放随机，且不引入额外依赖。
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// [0,1)
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32
    }
}

/// 为每首歌算热度分：有播放记录的为常听（对数压缩到 (0,1]），未听过为 0。
fn heat_of(path: &str, plays: &BTreeMap<String, u32>) -> f32 {
    let count = plays.get(path).copied().unwrap_or(0) as f32;
    if count == 0.0 {
        0.0
    } else {
        (1.0 + count.ln()).max(0.0)
    }
}

/// 构建与 `queue` 等长的跳转权重表。常听组与冷门组各分到 0.5 的总概率：
/// 常听组内按热度分加权，冷门组内均等。这样"一半常听、一半冷门"。
pub fn jump_weights(
    queue: &[usize],
    tracks: &[Track],
    plays: &BTreeMap<String, u32>,
) -> Vec<f32> {
    if queue.is_empty() {
        return Vec::new();
    }
    let heats: Vec<f32> = queue
        .iter()
        .map(|&index| heat_of(&tracks[index].path.to_string_lossy(), plays))
        .collect();
    let hot_sum: f32 = heats.iter().sum();
    let hot_count = heats.iter().filter(|&&heat| heat > 0.0).count();
    let cold_count = queue.len() - hot_count;

    // 常听组单首 0.5/hot_sum；冷门组单首 0.5/cold_count。
    // 乘放大常数（1000）让权重落在易读区间，轮盘赌只看相对比例。
    let scale = 1000.0;
    heats
        .iter()
        .map(|&heat| {
            if heat > 0.0 && hot_sum > 0.0 {
                0.5 * heat / hot_sum * scale
            } else if cold_count > 0 {
                0.5 / cold_count as f32 * scale
            } else {
                scale
            }
        })
        .collect()
}

/// 用缓存的权重表从队列里挑下一首的下标（队列内位置）。
///
/// - 排除 `current`（避免连续播同一首）与 `removed`；
/// - 若只剩一个候选则直接返回它（无法避免重复时至少能保证继续播放）；
/// - `seed` 由调用方提供，配合内部 RNG 做加权轮盘赌。
pub fn weighted_jump(
    queue: &[usize],
    weights: &[f32],
    current: Option<usize>,
    removed: &HashSet<usize>,
    seed: u64,
) -> Option<usize> {
    if queue.is_empty() {
        return None;
    }
    let mut rng = Rng::new(seed);
    let candidates: Vec<usize> = (0..queue.len())
        .filter(|&position| {
            Some(queue[position]) != current && !removed.contains(&queue[position])
        })
        .collect();
    if candidates.is_empty() {
        // 没有任何其它候选：退回当前曲（单曲队列 / 全部被移除）
        return current.and_then(|index| queue.iter().position(|&item| item == index));
    }
    if candidates.len() == 1 {
        return Some(candidates[0]);
    }
    let total: f32 = candidates
        .iter()
        .map(|&position| weights.get(position).copied().unwrap_or(1.0).max(1e-3))
        .sum();
    let mut point = rng.next_f32() * total;
    for &position in &candidates {
        let weight = weights.get(position).copied().unwrap_or(1.0).max(1e-3);
        point -= weight;
        if point <= 0.0 {
            return Some(position);
        }
    }
    candidates.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn track(id: usize) -> Track {
        Track {
            path: PathBuf::from(format!("t{id}.flac")),
            title: format!("曲目{id}"),
            artist: "甲".to_string(),
            album: "专辑".to_string(),
            duration: Duration::from_secs(1),
            lyrics: Vec::new(),
            cover_bytes: None,
            linked: false,
        }
    }

    fn fixture(count: usize) -> Vec<Track> {
        (0..count).map(track).collect()
    }

    #[test]
    fn jump_weights_split_hot_and_cold_half() {
        let tracks = fixture(20);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let mut plays = BTreeMap::new();
        for i in 0..10 {
            plays.insert(format!("t{i}.flac"), 20);
        }
        let weights = jump_weights(&indices, &tracks, &plays);
        let hot: f32 = weights[..10].iter().sum();
        let cold: f32 = weights[10..].iter().sum();
        assert!(
            (hot - cold).abs() < 1e-3,
            "常听组与冷门组应各占一半权重：hot={hot}, cold={cold}"
        );
    }

    #[test]
    fn weighted_jump_skips_current_and_removed() {
        let queue = [3usize, 1, 4, 1, 5, 9];
        let weights = vec![1.0; queue.len()];
        let removed: HashSet<usize> = HashSet::from([5]);
        for seed in 0..32u64 {
            let pick = weighted_jump(&queue, &weights, Some(4), &removed, seed).unwrap();
            assert_ne!(queue[pick], 4, "不能连播当前曲");
            assert_ne!(queue[pick], 5, "不能选已移除项");
        }
    }

    #[test]
    fn weighted_jump_prefers_hot_over_cold() {
        let tracks = fixture(50);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let mut plays = BTreeMap::new();
        for i in 0..10 {
            plays.insert(format!("t{i}.flac"), 30);
        }
        let weights = jump_weights(&indices, &tracks, &plays);
        let hot_hits = (0..400u64)
            .filter(|&seed| {
                let pick = weighted_jump(&indices, &weights, None, &HashSet::new(), seed).unwrap();
                pick < 10
            })
            .count();
        assert!(
            (0.3..=0.7).contains(&(hot_hits as f32 / 400.0)),
            "常听组命中率应显著高于其占比，实际 {hot_hits}/400"
        );
    }

    #[test]
    fn weighted_jump_single_candidate_is_safe() {
        let queue = [7usize];
        let weights = vec![1.0];
        assert_eq!(
            weighted_jump(&queue, &weights, Some(7), &HashSet::new(), 1),
            Some(0),
            "单曲队列无法避开当前曲，仍应返回它"
        );
        assert_eq!(weighted_jump(&[], &[], None, &HashSet::new(), 1), None);
        let all_removed: HashSet<usize> = HashSet::from([7, 8]);
        assert_eq!(
            weighted_jump(&[7, 8], &[1.0, 1.0], Some(7), &all_removed, 1),
            Some(0)
        );
    }
}
