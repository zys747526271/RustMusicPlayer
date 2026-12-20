//! 媒体资产存储：同步得到的封面 / 歌词 / 专辑信息落到哪里。
//!
//! 规则（对应需求「获取后不写进歌曲文件，只缓存到本地」）：
//! - 封面 / 歌词 / 专辑信息一律写到应用内 `data/artwork/<key>/`，
//!   绝不在用户音乐目录里生成同名 lrc / cover，也不改写音频标签；
//! - 读取侧仍兼容历史遗留：内嵌标签、曲库同目录的 cover.jpg / 同名 .lrc 照常识别，
//!   只是不再新增写入。
//!
//! `key` 是曲目绝对路径的稳定哈希（FNV-1a 64），不含中文与空格。

use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use crate::paths;

/// 当前曲库根目录，用于判断一首歌是否「在曲库内」。
static LIBRARY_ROOT: OnceLock<RwLock<PathBuf>> = OnceLock::new();

fn root_slot() -> &'static RwLock<PathBuf> {
    LIBRARY_ROOT.get_or_init(|| RwLock::new(paths::default_music_dir()))
}

/// 应用启动 / 切换曲库目录时调用。
pub fn set_library_root(dir: &Path) {
    if let Ok(mut slot) = root_slot().write() {
        *slot = dir.to_path_buf();
    }
}

pub fn library_root() -> PathBuf {
    root_slot()
        .read()
        .map(|slot| slot.clone())
        .unwrap_or_else(|_| paths::default_music_dir())
}

/// 曲目路径 → 稳定 key（FNV-1a 64，Windows 下不区分大小写）。
pub fn key(path: &Path) -> String {
    let text = path.to_string_lossy();
    let normalized = if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    };
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    format!("{hash:016x}")
}

/// 曲目对应的应用内资产目录。
pub fn dir(path: &Path) -> PathBuf {
    paths::data_dir().join("artwork").join(key(path))
}

/// 曲目是否在本曲库目录内。
pub fn in_library(path: &Path) -> bool {
    path.starts_with(library_root())
}

fn ensure_dir(path: &Path) -> Option<PathBuf> {
    let dir = dir(path);
    if let Err(reason) = std::fs::create_dir_all(&dir) {
        tracing::warn!(dir = %dir.display(), error = %reason, "创建资产目录失败");
        return None;
    }
    let _ = std::fs::write(dir.join("source.txt"), path.to_string_lossy().as_bytes());
    Some(dir)
}

fn stem_of(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 读取封面字节。
///
/// 曲库已扁平化：所有歌曲在同一目录，公共 `cover.jpg` 会造成串封面，
/// 因此优先读「单曲专属」的 `<stem>.cover.jpg`，只有老目录（仍按专辑分文件夹）
/// 才退回到公共 cover.jpg。
pub fn read_cover(path: &Path) -> Option<Vec<u8>> {
    // 内嵌封面优先：文件自带封面，换机器也不丢。
    // 旧版本可能把 WebP 字节嵌进标签，解码不了就当作没有，避免挡住后续合法封面。
    if let Some(bytes) = crate::embed::read_embedded_cover(path)
        && cover_format_supported(&bytes)
    {
        return Some(bytes);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if in_library(path)
        && let Some(parent) = path.parent()
    {
        let stem = stem_of(path);
        if !stem.is_empty() {
            for ext in ["jpg", "png", "webp"] {
                candidates.push(parent.join(format!("{stem}.cover.{ext}")));
            }
        }
        for name in ["cover.jpg", "cover.png", "folder.jpg", "folder.png"] {
            candidates.push(parent.join(name));
        }
    }
    let dir = dir(path);
    for name in ["cover.jpg", "cover.png", "cover.webp"] {
        candidates.push(dir.join(name));
    }
    for candidate in candidates {
        if let Ok(bytes) = std::fs::read(&candidate)
            && !bytes.is_empty()
            && cover_format_supported(&bytes)
        {
            return Some(bytes);
        }
    }
    None
}

/// 只接受界面与嵌入链路都能解码的 JPEG / PNG（按文件头判断）。
///
/// 历史版本曾把 WebP 字节写进 `.cover.jpg`（下载时内容协商得到 WebP），
/// 读取与写入都必须拦住，否则旧缓存会一直被当成「已有封面」而反复解码失败。
pub fn cover_format_supported(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF]) || bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// 写入封面，返回实际写入路径。
///
/// 历史 `data/artwork/<key>/cover.jpg` 写入口；新布局已统一走 `cache_store::put_artwork`，
/// 此函数仅保留给旧路径兼容与测试使用，不再被业务链路调用。
#[allow(dead_code)]
pub fn write_cover(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    if !cover_format_supported(bytes) {
        return Err("封面格式不受支持（仅支持 JPEG / PNG）".to_string());
    }
    let dir = ensure_dir(path).ok_or_else(|| "无法创建资产目录".to_string())?;
    for name in ["cover.png", "cover.webp"] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let target = dir.join("cover.jpg");
    std::fs::write(&target, bytes).map_err(|reason| reason.to_string())?;
    Ok(target)
}

/// 读取歌词文本。优先内嵌标签，其次外置文件。
pub fn read_lyrics(path: &Path) -> Option<String> {
    if let Some(text) = crate::embed::read_embedded_lyrics(path) {
        return Some(text);
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if in_library(path) {
        candidates.push(path.with_extension("lrc"));
    }
    candidates.push(dir(path).join("lyrics.lrc"));
    for candidate in candidates {
        if let Some(text) = crate::text::read_file(&candidate)
            && !text.trim().is_empty()
        {
            return Some(text);
        }
    }
    None
}

/// 写入歌词：一律落到应用内缓存 `data/artwork/<key>/lyrics.lrc`。
///
/// 不再往用户音乐目录写同名 `.lrc`（对应需求「获取后不写进歌曲文件，只缓存到本地」）。
/// 读取侧 `read_lyrics` 仍优先内嵌标签、再到应用内缓存，历史同名 lrc 作为兼容回落保留。
/// 写歌词原件，附本项目自己的 LRC 文件头（不是 BetterLyrics）。
/// 已有自有文件头时不重复添加，避免多次应用候选人造成头部堆叠。
#[allow(dead_code)]
pub fn write_lyrics(path: &Path, text: &str) -> Result<PathBuf, String> {
    let title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("未知曲目");
    let artist = path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .unwrap_or("未知艺术家");
    write_lyrics_with_meta(path, text, title, artist, "", 0)
}

/// 带元数据的写歌词：文件头写标题 / 歌手 / 专辑 / 项目信息 / 时长。
pub fn write_lyrics_with_meta(
    path: &Path,
    text: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_secs: u32,
) -> Result<PathBuf, String> {
    let dir = ensure_dir(path).ok_or_else(|| "无法创建资产目录".to_string())?;
    let target = dir.join("lyrics.lrc");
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
            duration_secs,
            text
        )
    };
    std::fs::write(&target, body).map_err(|reason| reason.to_string())?;
    Ok(target)
}

/// 清除一首歌的所有歌词：内嵌标签 + 外置 `.lrc` + 应用内存储。
///
/// 用于修复早期 sidecar 误匹配导致的「每首歌都嵌了同一份歌词」：
/// 清掉后用户可以重新导入（同名歌词会正确匹配）或重新在线匹配。
pub fn clear_lyrics(path: &Path) -> Result<(), String> {
    let _ = crate::embed::embed_assets(path, Some(""), None);
    let external = [
        Some(path.with_extension("lrc")),
        in_library(path).then(|| dir(path).join("lyrics.lrc")),
    ];
    for candidate in external.into_iter().flatten() {
        if candidate.is_file() {
            let _ = std::fs::remove_file(&candidate);
        }
    }
    Ok(())
}

/// 记录音频入库前的源文件 MD5。
///
/// 嵌入歌词 / 封面会改变文件字节，导致再次导入同一首歌时 MD5 不再相等。
/// 把「原始 MD5」放在应用内资产目录（不污染曲库），去重时以它为准。
pub fn write_source_hash(path: &Path, hash: &str) {
    // 去重基准属用户资料，放 data/index（不进可清理缓存），按曲目 key 命名。
    let target = paths::data_dir()
        .join("index")
        .join(format!("{}.md5", key(path)));
    let _ = crate::persist::write_atomic(&target, hash);
}

pub fn read_source_hash(path: &Path) -> Option<String> {
    let target = paths::data_dir()
        .join("index")
        .join(format!("{}.md5", key(path)));
    let text = std::fs::read_to_string(&target)
        .ok()
        .or_else(|| std::fs::read_to_string(dir(path).join("source.md5")).ok())?;
    let hash = text.trim();
    if hash.len() == 32 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hash.to_ascii_lowercase())
    } else {
        None
    }
}

/// 曲目信息（在线匹配得到的标题 / 艺术家 / 专辑 / 来源）。
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Meta {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// 数据来源（iTunes / 酷我 / 网易云…）
    pub source: String,
    /// 匹配时间（秒，Unix）
    pub at: u64,
}

/// 写入曲目信息（永远写应用内存储，不动音频目录）。
///
/// 用 toml crate 序列化：标题含换行 / 引号 / 反斜杠时会被正确转义，
/// 旧版手写 `title = "..."` 的解析坑（换行把字段截断）不再出现。
#[allow(dead_code)]
pub fn write_meta(path: &Path, meta: &Meta) -> Result<PathBuf, String> {
    let dir = ensure_dir(path).ok_or_else(|| "无法创建资产目录".to_string())?;
    let target = dir.join("meta.toml");
    let body = toml::to_string_pretty(meta).map_err(|reason| reason.to_string())?;
    std::fs::write(&target, body).map_err(|reason| reason.to_string())?;
    Ok(target)
}

/// 读取曲目信息。优先用 TOML 解析；旧格式若有无法解析的残留则退回逐行读取。
pub fn read_meta(path: &Path) -> Option<Meta> {
    let text = std::fs::read_to_string(dir(path).join("meta.toml")).ok()?;
    if let Ok(meta) = toml::from_str::<Meta>(&text) {
        return Some(meta);
    }
    // 兼容极老的手写文件：逐行取 key=value，去掉两侧引号。
    let mut meta = Meta::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').to_string();
        match key.trim() {
            "title" => meta.title = value,
            "artist" => meta.artist = value,
            "album" => meta.album = value,
            "source" => meta.source = value,
            "at" => meta.at = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    Some(meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_round_trips_newlines_and_quotes() {
        // 只验证 toml 序列化往返：不碰全局 library root，避免并行测试互相改根。
        let meta = Meta {
            title: "第一行\n第二行 \"引号\"".into(),
            artist: "A\\B".into(),
            album: "专辑".into(),
            source: "QQ".into(),
            at: 7,
        };
        let text = toml::to_string_pretty(&meta).unwrap();
        let back: Meta = toml::from_str(&text).unwrap();
        assert_eq!(back.title, meta.title);
        assert_eq!(back.artist, meta.artist);
        assert_eq!(back.at, 7);
    }

    #[test]
    fn key_is_stable_and_path_specific() {
        let a = key(Path::new(r"D:\music\a.flac"));
        let b = key(Path::new(r"D:\music\a.flac"));
        let c = key(Path::new(r"D:\music\b.flac"));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn key_ignores_case_on_windows() {
        let lower = key(Path::new(r"D:\music\a.flac"));
        let upper = key(Path::new(r"D:\MUSIC\A.FLAC"));
        if cfg!(windows) {
            assert_eq!(lower, upper);
        }
    }

    /// 曲库根目录是全局状态，这些断言必须在同一个测试里顺序执行，
    /// 否则并行跑会互相把 root 改掉（曾经真的踩过）。
    #[test]
    fn storage_rules_are_respected() {
        let root = std::env::temp_dir().join(format!("rhythm_assets_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let library = root.join("music");
        let outside = root.join("elsewhere");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        set_library_root(&library);

        // 1) 链接进来的外部文件：资产写到应用内，音频目录里不留任何东西
        let jpeg: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let linked = outside.join("linked.flac");
        std::fs::write(&linked, b"fake").unwrap();
        let cover = write_cover(&linked, jpeg).unwrap();
        assert!(
            cover.starts_with(paths::data_dir()),
            "链接曲目不应写音频目录"
        );
        assert_eq!(read_cover(&linked).as_deref(), Some(jpeg));
        assert!(
            !outside.join("cover.jpg").exists(),
            "导入前的目录不应被写入封面"
        );
        let _ = std::fs::remove_dir_all(dir(&linked));

        // 2) 曲库内的文件：封面歌词也一律写应用内缓存（不往用户音乐目录写任何文件）
        let track = library.join("song.flac");
        std::fs::write(&track, b"fake").unwrap();
        let cover = write_cover(&track, jpeg).unwrap();
        assert!(cover.starts_with(paths::data_dir()), "封面应只写应用内缓存");
        assert!(
            !library.join("song.cover.jpg").exists(),
            "曲库目录不应被写入封面"
        );
        let lyric = write_lyrics(&track, "[00:01.00]hi").unwrap();
        assert!(lyric.starts_with(paths::data_dir()), "歌词应只写应用内缓存");
        assert!(
            !track.with_extension("lrc").exists(),
            "曲库目录不应被写入同名 lrc"
        );
        let stored = read_lyrics(&track).unwrap();
        assert!(stored.contains("[re:韵律Music]"), "歌词原件应带项目文件头");
        assert!(stored.contains("[00:01.00]hi"));

        // 3) 曲目信息永远写应用内存储
        let meta = Meta {
            title: "九张机".into(),
            artist: "叶炫清".into(),
            album: "双世宠妃".into(),
            source: "iTunes".into(),
            at: 42,
        };
        write_meta(&track, &meta).unwrap();
        let back = read_meta(&track).unwrap();
        assert_eq!(back.title, "九张机");
        assert_eq!(back.source, "iTunes");
        assert_eq!(back.at, 42);

        // 4) 旧版本写下的 WebP `.cover.jpg` 必须当作「没有封面」，让匹配流程重新下载替换。
        let webp = b"RIFF\x24\x00\x00\x00WEBPVP8 ";
        let old_track = library.join("old.flac");
        std::fs::write(&old_track, b"fake").unwrap();
        std::fs::write(library.join("old.cover.jpg"), webp).unwrap();
        assert!(write_cover(&old_track, webp).is_err());
        assert!(read_cover(&old_track).is_none());
        assert!(write_cover(&old_track, jpeg).is_ok());
        assert_eq!(read_cover(&old_track).as_deref(), Some(jpeg));

        let _ = std::fs::remove_dir_all(dir(&track));
        let _ = std::fs::remove_dir_all(dir(&old_track));
        let _ = std::fs::remove_dir_all(&root);
    }
}
