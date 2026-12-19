//! 列表排序：标题 / 艺术家 / 专辑，升降序，默认标题升序。
//!
//! 故意**不提供按时长排序**（需求明确要求）：时长只作为展示信息，
//! 排序维度只保留用户真正会用来找歌的三个维度。

use crate::library::Track;

/// 可排序的列。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Title,
    Artist,
    Album,
}

impl SortKey {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "title" => Some(Self::Title),
            "artist" => Some(Self::Artist),
            "album" => Some(Self::Album),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::Album => "album",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            // 列表列名统一叫「歌曲」，更符合点歌场景的直觉；排序 key 仍是 title，配置不变。
            Self::Title => "歌曲",
            Self::Artist => "艺术家",
            Self::Album => "专辑",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortDir {
    Asc,
    Desc,
}

impl SortDir {
    pub fn parse(value: &str) -> Self {
        if value == "desc" {
            Self::Desc
        } else {
            Self::Asc
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Asc => "asc",
            Self::Desc => "desc",
        }
    }
}

/// 一次排序状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub key: SortKey,
    pub dir: SortDir,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            key: SortKey::Title,
            dir: SortDir::Asc,
        }
    }
}

impl Sort {
    #[allow(dead_code)]
    pub fn new(key: SortKey, dir: SortDir) -> Self {
        Self { key, dir }
    }

    /// 点击同一列时切换方向，点击其它列时切到该列并回到升序（两态，UI 现用三态 cycle）。
    #[allow(dead_code)]
    pub fn toggled(self, key: SortKey) -> Self {
        if self.key == key {
            Self {
                key,
                dir: match self.dir {
                    SortDir::Asc => SortDir::Desc,
                    SortDir::Desc => SortDir::Asc,
                },
            }
        } else {
            Self {
                key,
                dir: SortDir::Asc,
            }
        }
    }

    /// 三态排序（UI-123）：升序 → 降序 → 自然序（None）→ 升序。
    /// 输入是当前列的排序状态，输出点击该列后的新状态；`None` 表示自然顺序。
    /// 纯函数，便于单测；UI 只负责把结果写回并触发重排。
    pub fn cycle_three_state(current: Option<Self>, key: SortKey) -> Option<Self> {
        match current {
            None => Some(Self {
                key,
                dir: SortDir::Asc,
            }),
            Some(sort) if sort.key != key => Some(Self {
                key,
                dir: SortDir::Asc,
            }),
            Some(sort) => match sort.dir {
                SortDir::Asc => Some(Self {
                    key,
                    dir: SortDir::Desc,
                }),
                SortDir::Desc => None,
            },
        }
    }

    /// 表头箭头提示文案：升序「↑」/ 降序「↓」/ 未激活空串（UI 现用自绘 Caret 图标）。
    #[allow(dead_code)]
    pub fn arrow(self, key: SortKey) -> &'static str {
        if self.key != key {
            return "";
        }
        match self.dir {
            SortDir::Asc => " ↑",
            SortDir::Desc => " ↓",
        }
    }

    /// 配置串：`title:asc`
    pub fn encode(self) -> String {
        format!("{}:{}", self.key.key(), self.dir.key())
    }

    pub fn decode(value: &str) -> Option<Self> {
        let (key, dir) = value.split_once(':')?;
        Some(Self {
            key: SortKey::parse(key)?,
            dir: SortDir::parse(dir),
        })
    }
}

/// 排序归一化键：中文按全拼（无声调），英文 / 数字按小写。
/// 这样「蒲公英」(pugongying) 排在「知我」(zhiwo) 之前，符合用户对「拼音升序」的预期，
/// 而不是 Unicode 码点序。拼音相同再用原字符串兜底，保证稳定。
fn normalized(value: &str) -> String {
    crate::search::pinyin_full(value.trim())
}

fn title_of(track: &Track) -> String {
    if track.title.trim().is_empty() {
        track
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    } else {
        track.title.clone()
    }
}

/// 按当前排序规则就地重排下标列表。
pub fn sort_indices(tracks: &[Track], indices: &mut [usize], sort: Sort) {
    indices.sort_by(|a, b| {
        let (ta, tb) = (&tracks[*a], &tracks[*b]);
        let primary = match sort.key {
            SortKey::Title => normalized(&title_of(ta)).cmp(&normalized(&title_of(tb))),
            SortKey::Artist => normalized(&ta.artist).cmp(&normalized(&tb.artist)),
            SortKey::Album => normalized(&ta.album).cmp(&normalized(&tb.album)),
        };
        // 次级排序保证结果稳定可预期：始终用标题 + 艺术家兜底
        let ordered = primary
            .then_with(|| normalized(&title_of(ta)).cmp(&normalized(&title_of(tb))))
            .then_with(|| normalized(&ta.artist).cmp(&normalized(&tb.artist)));
        match sort.dir {
            SortDir::Asc => ordered,
            SortDir::Desc => ordered.reverse(),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn track(title: &str, artist: &str, album: &str) -> Track {
        Track {
            path: PathBuf::from(format!("{title}.flac")),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration: Duration::from_secs(1),
            lyrics: Vec::new(),
            cover_bytes: None,
            linked: false,
        }
    }

    fn sample() -> Vec<Track> {
        vec![
            track("C", "甲", "二"),
            track("a", "丙", "一"),
            track("B", "乙", "三"),
        ]
    }

    #[test]
    fn default_is_title_ascending() {
        let tracks = sample();
        let mut indices: Vec<usize> = (0..tracks.len()).collect();
        sort_indices(&tracks, &mut indices, Sort::default());
        let titles: Vec<&str> = indices.iter().map(|&i| tracks[i].title.as_str()).collect();
        assert_eq!(titles, ["a", "B", "C"], "大小写不敏感，按标题升序");
    }

    #[test]
    fn chinese_titles_sort_by_pinyin_not_codepoint() {
        // 用户反馈「知我不该排在蒲公英的约定前」：码点序里「知」(U+77E5) <「蒲」(U+84B2)，
        // 会给出错误顺序；拼音序 pugongying < zhiwo 才是正确结果。
        let tracks = vec![track("知我", "甲", "一"), track("蒲公英的约定", "乙", "二")];
        let mut indices: Vec<usize> = (0..tracks.len()).collect();
        sort_indices(&tracks, &mut indices, Sort::default());
        let titles: Vec<&str> = indices.iter().map(|&i| tracks[i].title.as_str()).collect();
        assert_eq!(titles, ["蒲公英的约定", "知我"], "中文标题按拼音升序");
    }

    #[test]
    fn clicking_same_column_flips_direction() {
        let sort = Sort::default();
        assert_eq!(sort.toggled(SortKey::Title).dir, SortDir::Desc);
        assert_eq!(
            sort.toggled(SortKey::Title).toggled(SortKey::Title).dir,
            SortDir::Asc
        );
        let other = sort.toggled(SortKey::Artist);
        assert_eq!(other.key, SortKey::Artist);
        assert_eq!(other.dir, SortDir::Asc, "切列时回到升序");
    }

    #[test]
    fn artist_and_album_sorting() {
        let tracks = sample();
        let mut indices: Vec<usize> = (0..tracks.len()).collect();
        sort_indices(
            &tracks,
            &mut indices,
            Sort::new(SortKey::Artist, SortDir::Asc),
        );
        let artists: Vec<&str> = indices.iter().map(|&i| tracks[i].artist.as_str()).collect();
        assert_eq!(artists, ["丙", "甲", "乙"], "拼音升序：bing < jia < yi");

        sort_indices(
            &tracks,
            &mut indices,
            Sort::new(SortKey::Album, SortDir::Desc),
        );
        let albums: Vec<&str> = indices.iter().map(|&i| tracks[i].album.as_str()).collect();
        assert_eq!(albums, ["一", "三", "二"], "拼音降序：yi > san > er");
    }

    #[test]
    fn encode_decode_round_trip() {
        let sort = Sort::new(SortKey::Album, SortDir::Desc);
        assert_eq!(Sort::decode(&sort.encode()), Some(sort));
        assert!(Sort::decode("duration:asc").is_none(), "不支持按时长排序");
    }

    #[test]
    fn three_state_cycle_asc_desc_natural() {
        let key = SortKey::Title;
        let asc = Sort::cycle_three_state(None, key).unwrap();
        assert_eq!(asc.dir, SortDir::Asc);
        let desc = Sort::cycle_three_state(Some(asc), key).unwrap();
        assert_eq!(desc.dir, SortDir::Desc);
        // 第三次回到自然序
        assert_eq!(Sort::cycle_three_state(Some(desc), key), None);
        // 换列时从目标列升序重新开始
        let other = Sort::cycle_three_state(Some(desc), SortKey::Artist).unwrap();
        assert_eq!(other.key, SortKey::Artist);
        assert_eq!(other.dir, SortDir::Asc);
    }

    #[test]
    fn arrow_reflects_active_column_only() {
        let sort = Sort::new(SortKey::Album, SortDir::Desc);
        assert_eq!(sort.arrow(SortKey::Album), " ↓");
        assert_eq!(sort.arrow(SortKey::Title), "");
    }
}
