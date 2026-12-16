//! 随机播放：按「播放热度」加权的随机队列，而不是真随机。
//!
//! 目标：常听的歌出现得更频繁，同一歌手 / 同一专辑的曲目在小范围内成簇，
//! 同时每隔一段路强制塞进一首没听过的冷门歌。队列生成后**按顺序播放**，
//! 所以「上一首 / 下一首」在随机模式下也是有确定顺序的，符合用户直觉。
//!
//! 权重模型：
//! `w = 0.6 + 2.4 * ln(1 + 播放次数)`（对数压缩，避免一首歌吃掉整个列表）
//! 系数：喜欢 ×1.45、从未播放 ×1.7（冷门因子）、最近刚听过 ×0.55。
//! 连续抽选时，与上一首同歌手 ×1.9、同专辑 ×2.3，形成「歌手 / 专辑成簇」。

use crate::library::Track;
use std::collections::BTreeMap;

/// 最近播放里「算刚听过」的窗口。
const RECENT_WINDOW: usize = 12;
/// 每隔多少首强制插一首冷门歌。
const COLD_EVERY: usize = 9;
/// 曲目过多时退化成一趟式加权洗牌，避免 O(n²) 卡住界面。
const SEQUENTIAL_LIMIT: usize = 1200;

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

fn base_weight(track: &Track, plays: &BTreeMap<String, u32>, likes: &[String]) -> f32 {
    let path = track.path.to_string_lossy();
    let count = plays.get(path.as_ref()).copied().unwrap_or(0) as f32;
    // 对数增长：听 1 次和听 100 次差距不会大到垄断
    let mut weight = 0.6 + 2.4 * (1.0 + count).ln();
    if likes.iter().any(|entry| entry == path.as_ref()) {
        weight *= 1.45;
    }
    if count == 0.0 {
        // 冷门因子：让没听过的歌保持存在感
        weight *= 1.7;
    }
    weight.max(0.12)
}

/// 生成随机播放队列。
///
/// - `indices`：参与随机的曲目集合（当前曲库或当前列表）；
/// - `current`：正在播放的曲目，尽量不放在队列首位；
/// - `seed`：随机种子（调用方用时间或计数生成）。
pub fn build(
    indices: &[usize],
    tracks: &[Track],
    plays: &BTreeMap<String, u32>,
    likes: &[String],
    recent: &[String],
    current: Option<usize>,
    seed: u64,
) -> Vec<usize> {
    if indices.is_empty() {
        return Vec::new();
    }
    let mut rng = Rng::new(seed);
    let mut queue = if indices.len() > SEQUENTIAL_LIMIT {
        one_pass(indices, tracks, plays, likes, &mut rng)
    } else {
        sequential(indices, tracks, plays, likes, recent, &mut rng)
    };

    // 正在播放的歌不放在队首，否则刚切随机模式会立刻重复
    if queue.len() > 1 && queue[0] == current.unwrap_or(usize::MAX) {
        queue.swap(0, 1);
    }
    queue
}

fn sequential(
    indices: &[usize],
    tracks: &[Track],
    plays: &BTreeMap<String, u32>,
    likes: &[String],
    recent: &[String],
    rng: &mut Rng,
) -> Vec<usize> {
    let mut pool: Vec<usize> = indices.to_vec();
    let mut weights: Vec<f32> = pool
        .iter()
        .map(|&index| {
            let mut weight = base_weight(&tracks[index], plays, likes);
            let path = tracks[index].path.to_string_lossy();
            if recent
                .iter()
                .take(RECENT_WINDOW)
                .any(|entry| entry == path.as_ref())
            {
                weight *= 0.55;
            }
            weight
        })
        .collect();
    let mut queue = Vec::with_capacity(pool.len());
    let mut last: Option<usize> = None;
    let cold_count = pool
        .iter()
        .filter(|&&index| {
            plays
                .get(tracks[index].path.to_string_lossy().as_ref())
                .copied()
                .unwrap_or(0)
                == 0
        })
        .count();

    while !pool.is_empty() {
        // 每隔几首插一首冷门歌，避免热门曲目把新歌挤没
        let force_cold = queue.len() % COLD_EVERY == COLD_EVERY - 1
            && cold_count > 0
            && queue.len() + 1 < indices.len();
        let pick = if force_cold {
            pool.iter()
                .position(|&index| {
                    plays
                        .get(tracks[index].path.to_string_lossy().as_ref())
                        .copied()
                        .unwrap_or(0)
                        == 0
                })
                .unwrap_or_else(|| weighted_pick(&weights, rng))
        } else {
            weighted_pick(&weights, rng)
        };
        let chosen = pool.remove(pick);
        weights.remove(pick);
        queue.push(chosen);

        // 与上一首同歌手 / 同专辑的曲目加权，形成小簇
        if let Some(previous) = last {
            let prev = &tracks[previous];
            for (slot, &index) in pool.iter().enumerate() {
                let candidate = &tracks[index];
                if !prev.artist.is_empty() && candidate.artist == prev.artist {
                    weights[slot] *= 1.9;
                }
                if !prev.album.is_empty() && candidate.album == prev.album {
                    weights[slot] *= 2.3;
                }
            }
        }
        last = Some(chosen);
    }
    queue
}

fn weighted_pick(weights: &[f32], rng: &mut Rng) -> usize {
    let total: f32 = weights.iter().sum();
    if total <= 0.0 {
        return (rng.next_f32() * weights.len() as f32) as usize % weights.len().max(1);
    }
    let mut point = rng.next_f32() * total;
    for (index, weight) in weights.iter().enumerate() {
        point -= *weight;
        if point <= 0.0 {
            return index;
        }
    }
    weights.len() - 1
}

/// 大规模曲库：Efraimidis–Spirakis 加权洗牌，一趟完成（无亲和聚类）。
fn one_pass(
    indices: &[usize],
    tracks: &[Track],
    plays: &BTreeMap<String, u32>,
    likes: &[String],
    rng: &mut Rng,
) -> Vec<usize> {
    let mut keyed: Vec<(f32, usize)> = indices
        .iter()
        .map(|&index| {
            let weight = base_weight(&tracks[index], plays, likes);
            let u = rng.next_f32().max(1e-6);
            (u.powf(1.0 / weight), index)
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    keyed.into_iter().map(|(_, index)| index).collect()
}

/// 真随机模式的抽取：每次从现有播放队列中随机选一首，避开当前曲目与已移除项。
/// `seed` 由调用方提供（通常是下一个伪随机种子），保持可复现测试。
pub fn true_random_pick<F: Fn(usize) -> bool>(
    queue: &[usize],
    current: Option<usize>,
    removed: F,
    seed: u64,
) -> Option<usize> {
    let count = queue
        .iter()
        .copied()
        .filter(|&index| Some(index) != current && !removed(index))
        .count();
    if count == 0 {
        return None;
    }
    let target = (seed as usize) % count;
    queue
        .iter()
        .copied()
        .filter(|&index| Some(index) != current && !removed(index))
        .nth(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn track(id: usize, artist: &str, album: &str) -> Track {
        Track {
            path: PathBuf::from(format!("t{id}.flac")),
            title: format!("曲目{id}"),
            artist: artist.to_string(),
            album: album.to_string(),
            duration: Duration::from_secs(1),
            lyrics: Vec::new(),
            cover_bytes: None,
            linked: false,
        }
    }

    fn fixture(count: usize) -> Vec<Track> {
        (0..count)
            .map(|i| track(i, if i % 2 == 0 { "甲" } else { "乙" }, "专辑"))
            .collect()
    }

    #[test]
    fn queue_is_a_permutation() {
        let tracks = fixture(30);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let plays = BTreeMap::new();
        let queue = build(&indices, &tracks, &plays, &[], &[], None, 7);
        let mut sorted = queue.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, indices, "每首歌出现且只出现一次");
    }

    #[test]
    fn heat_track_comes_early() {
        let tracks = fixture(20);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let mut plays = BTreeMap::new();
        plays.insert("t3.flac".to_string(), 80u32);
        let mut positions = Vec::new();
        for seed in 0..24 {
            let queue = build(&indices, &tracks, &plays, &[], &[], None, seed);
            positions.push(queue.iter().position(|&i| i == 3).unwrap());
        }
        let average = positions.iter().sum::<usize>() as f32 / positions.len() as f32;
        assert!(
            average < 4.0,
            "高热度曲目应稳定靠前，实际平均第 {average} 位"
        );
    }

    #[test]
    fn cold_tracks_are_injected() {
        let tracks = fixture(40);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let mut plays = BTreeMap::new();
        // 只让前 35 首有播放记录，最后 5 首是冷门歌
        for i in 0..35 {
            plays.insert(format!("t{i}.flac"), 10);
        }
        let queue = build(&indices, &tracks, &plays, &[], &[], None, 3);
        let cold_positions: Vec<usize> = queue
            .iter()
            .enumerate()
            .filter(|&(_, &index)| index >= 35)
            .map(|(position, _)| position)
            .collect();
        assert!(
            cold_positions.iter().any(|&position| position < 20),
            "冷门歌应被主动插进前半段：{cold_positions:?}"
        );
    }

    #[test]
    fn same_artist_tends_to_cluster() {
        let tracks = fixture(24);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let plays = BTreeMap::new();
        let queue = build(&indices, &tracks, &plays, &[], &[], None, 11);
        let adjacent_same_artist = queue
            .windows(2)
            .filter(|pair| tracks[pair[0]].artist == tracks[pair[1]].artist)
            .count();
        assert!(
            adjacent_same_artist >= 6,
            "同歌手相邻次数应明显高于随机（实际 {adjacent_same_artist}）"
        );
    }

    #[test]
    fn current_track_is_not_first() {
        let tracks = fixture(8);
        let indices: Vec<usize> = (0..tracks.len()).collect();
        let plays = BTreeMap::new();
        for seed in 0..12 {
            let queue = build(&indices, &tracks, &plays, &[], &[], Some(2), seed);
            assert_ne!(queue.first(), Some(&2), "队列首位不应是当前曲目");
        }
    }

    #[test]
    fn empty_input_is_safe() {
        assert!(build(&[], &[], &BTreeMap::new(), &[], &[], None, 1).is_empty());
    }
    #[test]
    fn true_random_pick_skips_current_and_removed() {
        let queue = [3usize, 1, 4, 1, 5];
        for seed in 0..16u64 {
            let pick = true_random_pick(&queue, Some(4), |index| index == 5, seed).unwrap();
            assert_ne!(pick, 4);
            assert_ne!(pick, 5);
        }
        assert_eq!(true_random_pick(&[7], Some(7), |_| false, 3), None);
        assert_eq!(true_random_pick(&[], None, |_| false, 3), None);
        // 不同 seed 能覆盖到所有候选项，不是永远取第一个
        let picks: std::collections::HashSet<usize> = (0..12u64)
            .map(|seed| true_random_pick(&[1, 2, 3, 4], Some(1), |_| false, seed).unwrap())
            .collect();
        assert_eq!(picks, std::collections::HashSet::from([2, 3, 4]));
    }
}
