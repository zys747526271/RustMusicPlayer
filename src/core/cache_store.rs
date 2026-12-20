//! 统一缓存服务层：所有「有缓存用缓存、没有才在线匹配」的读取都从这里过。
//!
//! 统一顺序：**内存（调用方持有）→ 新功能目录 → 历史路径只读兼容 → 在线匹配**。
//! 写侧统一登记 [`Catalog`]，保证可读目录名与曲目路径一一对应。

use std::path::{Path, PathBuf};

use crate::cache_layout as layout;
use crate::lyrics::LyricLine;
use crate::online::{self, Query, Source};

/// 只读查询曲目的缓存身份名；未登记时按元数据推导。
pub fn identity_for(path: &Path, artist: &str, title: &str, duration_ms: u32) -> String {
    let catalog = layout::Catalog::load(&crate::cache::root());
    catalog.identity_for(path, artist, title, duration_ms)
}

/// 登记曲目并返回缓存身份名（同名冲突时追加短哈希）。
fn register(path: &Path, artist: &str, title: &str, album: &str, duration_ms: u32) -> String {
    let root = crate::cache::root();
    layout::ensure_layout(&root);
    let mut catalog = layout::Catalog::load(&root);
    let key = crate::artifacts::key(path);
    let id = catalog.resolve(path, artist, title, album, duration_ms, &key);
    catalog.save(&root);
    id
}

// ---------------------------------------------------------------- 歌词

/// 读歌词解析轴：新布局 → 历史语义名 → 历史哈希名。
pub fn get_lyrics(
    path: &Path,
    artist: &str,
    title: &str,
    duration_ms: u32,
) -> Option<Vec<LyricLine>> {
    let root = crate::cache::root();
    let fingerprint = crate::cache::lyric_source_fingerprint(path);
    let id = identity_for(path, artist, title, duration_ms);
    if let Some(lines) =
        crate::cache::read_parsed_at(&layout::parsed_path(&root, &id), &fingerprint)
    {
        return Some(lines);
    }
    let key = crate::artifacts::key(path);
    let secs = duration_ms / 1000;
    let name = crate::cache::lyric_cache_name(artist, title, secs, &key);
    crate::cache::read_lyric_cache_named(&root, &name, &fingerprint)
        .or_else(|| crate::cache::read_lyric_cache(&root, &key, &fingerprint))
}

/// 写歌词解析轴到新布局；调用方负责在缺失时先从音频 / sidecar 解析。
pub fn put_lyrics(
    path: &Path,
    artist: &str,
    title: &str,
    album: &str,
    duration_ms: u32,
    lines: &[LyricLine],
) {
    if lines.is_empty() {
        return;
    }
    let id = register(path, artist, title, album, duration_ms);
    let root = crate::cache::root();
    let fingerprint = crate::cache::lyric_source_fingerprint(path);
    crate::cache::write_parsed_at(&layout::parsed_path(&root, &id), &fingerprint, lines);
    // 原件带自有文件头，便于人工检查 / 迁移，不写回用户曲库。
    let mut body = format!(
        "[ti:{title}]\n[ar:{artist}]\n[al:{album}]\n[re:韵律Music]\n[ve:RustMusicPlayer {}]\n[by:{}]\n[length:{}]\n",
        env!("CARGO_PKG_VERSION"),
        env!("CARGO_PKG_REPOSITORY"),
        duration_ms / 1000
    );
    for line in lines {
        let ms = line.time.as_millis().min(u32::MAX as u128) as u32;
        body.push_str(&format!("[{}]", lrc_time(ms)));
        for (index, ch) in line.text.chars().enumerate() {
            let char_ms = line
                .char_times
                .get(index)
                .map(|time| time.as_millis().min(u32::MAX as u128) as u32)
                .unwrap_or(ms);
            body.push_str(&format!("<{}>{ch}", lrc_time(char_ms)));
        }
        body.push('\n');
    }
    let _ = crate::persist::write_atomic(&layout::source_lrc_path(&root, &id), &body);
}

fn lrc_time(ms: u32) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60000, (ms / 1000) % 60, ms % 1000)
}

// ---------------------------------------------------------------- 曲目信息 / 封面

/// 读曲目信息：新布局 `info/<曲目>/info.toml` → 历史 `artwork/<hash>/meta.toml`。
pub fn get_info(path: &Path) -> Option<crate::artifacts::Meta> {
    let catalog = layout::Catalog::load(&crate::cache::root());
    let path_key = path.to_string_lossy().into_owned();
    if let Some(entry) = catalog.tracks.get(&path_key) {
        let text =
            crate::persist::read_text(&layout::info_path(&crate::cache::root(), &entry.identity))?;
        if let Ok(meta) = toml::from_str(&text) {
            return Some(meta);
        }
    }
    crate::artifacts::read_meta(path)
}

/// 写曲目信息到新布局，并登记曲目。
pub fn put_info(
    path: &Path,
    artist: &str,
    title: &str,
    album: &str,
    duration_ms: u32,
    meta: &crate::artifacts::Meta,
) {
    let id = register(path, artist, title, album, duration_ms);
    if let Ok(text) = toml::to_string_pretty(meta) {
        let target = layout::info_path(&crate::cache::root(), &id);
        let _ = crate::persist::write_atomic(&target, &text);
    }
}

/// 专辑图新布局路径；只有文件真实存在才返回，否则由上层走历史路径 / 在线匹配。
#[allow(dead_code)]
pub fn get_artwork_path(
    path: &Path,
    artist: &str,
    title: &str,
    duration_ms: u32,
    tier: u32,
) -> Option<PathBuf> {
    let id = identity_for(path, artist, title, duration_ms);
    let target = layout::cover_path(&crate::cache::root(), &id, tier);
    target.is_file().then_some(target)
}

/// 取色快照路径：已登记曲目写新布局 `artwork/<曲目>/colors.json`，否则回退历史路径。
pub fn colors_path_for(path: &Path) -> PathBuf {
    let root = crate::cache::root();
    let catalog = layout::Catalog::load(&root);
    catalog
        .tracks
        .get(&path.to_string_lossy().into_owned())
        .map(|entry| layout::colors_path(&root, &entry.identity))
        .unwrap_or_else(|| crate::cache::cover_color_path(&root, &crate::artifacts::key(path)))
}

/// 按曲目路径（不依赖元数据）查新布局封面，优先大档。
pub fn get_artwork_for(path: &Path, tier: u32) -> Option<PathBuf> {
    let catalog = layout::Catalog::load(&crate::cache::root());
    let entry = catalog.tracks.get(&path.to_string_lossy().into_owned())?;
    let target = layout::cover_path(&crate::cache::root(), &entry.identity, tier);
    target.is_file().then_some(target)
}

/// 写原始封面与新布局展示档。只写新布局，不再双写历史 `artwork/<hash>/`。
pub fn put_artwork(
    path: &Path,
    artist: &str,
    title: &str,
    album: &str,
    duration_ms: u32,
    bytes: &[u8],
) -> Result<PathBuf, String> {
    let id = register(path, artist, title, album, duration_ms);
    let root = crate::cache::root();
    let mut target = layout::original_cover_path(&root, &id);
    for candidate in [
        layout::original_cover_path(&root, &id),
        layout::cover_path(&root, &id, 640),
    ] {
        if let Some(parent) = candidate.parent() {
            std::fs::create_dir_all(parent).map_err(|reason| reason.to_string())?;
        }
        std::fs::write(&candidate, bytes).map_err(|reason| reason.to_string())?;
        target = candidate;
    }
    Ok(target)
}

/// 在线匹配的原始歌词直接写新布局 `lyrics/<曲目>/source.lrc`（带自有文件头），
/// 并同步解析轴，保证下次启动按新布局命中，不再依赖历史 `artwork/<hash>/lyrics.lrc`。
pub fn put_lyrics_source(
    path: &Path,
    text: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u32,
) -> Result<PathBuf, String> {
    let id = register(path, artist, title, album, duration_ms);
    let root = crate::cache::root();
    let target = layout::source_lrc_path(&root, &id);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|reason| reason.to_string())?;
    }
    let clean = |value: &str| -> String {
        value
            .chars()
            .map(|c| {
                if c == '\n' || c == '\r' || c == ']' || c == '[' {
                    ' '
                } else {
                    c
                }
            })
            .collect::<String>()
            .trim()
            .to_string()
    };
    let body = if text.contains("[re:韵律Music]") {
        text.to_string()
    } else {
        format!(
            "[ti:{}]\n[ar:{}]\n[al:{}]\n[re:韵律Music]\n[ve:RustMusicPlayer {}]\n[by:{}]\n[length:{}]\n{}",
            clean(title),
            clean(artist),
            clean(album),
            env!("CARGO_PKG_VERSION"),
            env!("CARGO_PKG_REPOSITORY"),
            duration_ms / 1000,
            text
        )
    };
    crate::persist::write_atomic(&target, &body).map_err(|reason| reason.to_string())?;
    let lines = crate::lyrics::parse_lrc(&body);
    if !lines.is_empty() {
        let fingerprint = crate::cache::lyric_source_fingerprint(path);
        crate::cache::write_parsed_at(&layout::parsed_path(&root, &id), &fingerprint, &lines);
    }
    Ok(target)
}

/// 判断新布局是否已有该曲目的解析歌词（用于「是否已匹配」判定）。
pub fn has_cached_lyrics(path: &Path, artist: &str, title: &str, duration_ms: u32) -> bool {
    let root = crate::cache::root();
    let id = identity_for(path, artist, title, duration_ms);
    layout::source_lrc_path(&root, &id).is_file() || layout::parsed_path(&root, &id).is_file()
}

/// 判断新布局是否已有该曲目的封面。
pub fn has_cached_artwork(path: &Path) -> bool {
    get_artwork_for(path, 640).is_some() || get_artwork_for(path, 240).is_some()
}

/// 删除曲目在新布局下的全部缓存（info/lyrics/artwork/search）并从目录索引移除。
pub fn remove_track(path: &Path) {
    let root = crate::cache::root();
    let mut catalog = layout::Catalog::load(&root);
    let path_key = path.to_string_lossy().into_owned();
    if let Some(entry) = catalog.tracks.remove(&path_key) {
        for dir in [
            layout::info_dir(&root, &entry.identity),
            layout::lyrics_dir(&root, &entry.identity),
            layout::art_dir(&root, &entry.identity),
            layout::search_dir(&root, &entry.identity),
        ] {
            let _ = std::fs::remove_dir_all(dir);
        }
        catalog.save(&root);
    }
}

// ---------------------------------------------------------------- 匹配记忆

#[allow(dead_code)]
pub fn get_match_memory(query: &Query, source: Source) -> Option<online::LyricRecord> {
    online::cached_lyric(query, source)
}

#[allow(dead_code)]
pub fn get_mapping(query: &Query) -> Option<online::MappingRecord> {
    online::cached_mapping(query)
}

// ---------------------------------------------------------------- 派生快照

#[allow(dead_code)]
pub fn get_factors(
    path: &Path,
    artist: &str,
    title: &str,
    duration_ms: u32,
    today: &str,
    fingerprint: &str,
) -> Option<crate::cache::FactorSnapshot> {
    let id = identity_for(path, artist, title, duration_ms);
    crate::cache::read_dated(
        &layout::factors_path(&crate::cache::root(), &id),
        today,
        fingerprint,
    )
}

#[allow(dead_code)]
pub fn get_ranking(
    today: &str,
    fingerprint: &str,
) -> Option<(crate::heat::TasteProfile, crate::heat::Ranked)> {
    let root = crate::cache::root();
    crate::cache::read_dated(&layout::ranking_path(&root, "taste"), today, fingerprint).zip(
        crate::cache::read_dated(&layout::ranking_path(&root, "ranked"), today, fingerprint),
    )
}

pub fn get_stats_dim<T: serde::de::DeserializeOwned>(
    dim: &str,
    today: &str,
    fingerprint: &str,
) -> Option<T> {
    crate::cache::read_dated(
        &layout::stats_path(&crate::cache::root(), dim),
        today,
        fingerprint,
    )
}

pub fn get_recommend_card<T: serde::de::DeserializeOwned>(card: &str, today: &str) -> Option<T> {
    crate::cache::read_card(&layout::recom_path(&crate::cache::root(), card), today)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lyrics_source_lands_in_new_layout_only() {
        let path = Path::new("D:/music/不凡2024.mp3");
        let text = "[00:01.00]不凡\n[00:03.00]2024";
        put_lyrics_source(path, text, "不凡2024", "王铮亮", "专辑", 252_000).unwrap();
        assert!(has_cached_lyrics(path, "王铮亮", "不凡2024", 252_000));
        let id = identity_for(path, "王铮亮", "不凡2024", 252_000);
        let source = layout::source_lrc_path(&crate::cache::root(), &id);
        let body = std::fs::read_to_string(&source).unwrap();
        assert!(body.contains("[re:韵律Music]"));
        assert!(body.contains("[length:252]"));
        assert!(body.contains(text));
        // 原文与解析轴都落在新布局，历史 artwork 目录不应有写入。
        let legacy = crate::artifacts::dir(path).join("lyrics.lrc");
        assert!(!legacy.exists(), "历史资产目录不应再被写入");
    }

    #[test]
    fn identity_is_stable_before_and_after_registration() {
        let path = Path::new("D:/music/稻香.mp3");
        let before = identity_for(path, "周杰伦", "稻香", 223_000);
        assert!(before.starts_with("周杰伦 - 稻香"));
        let lines = vec![crate::lyrics::LyricLine {
            time: std::time::Duration::from_millis(1000),
            text: "稻香".to_string(),
            char_times: Vec::new(),
        }];
        put_lyrics(path, "周杰伦", "稻香", "魔杰座", 223_000, &lines);
        let after = identity_for(path, "周杰伦", "稻香", 223_000);
        assert_eq!(before, after);
        assert!(get_lyrics(path, "周杰伦", "稻香", 223_000).is_some());
    }
}
