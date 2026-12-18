use crate::artifacts;
use crate::embed;
use crate::lyrics::{self, LyricLine};
use crate::md5;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::Accessor;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Duration,
    pub lyrics: Vec<LyricLine>,
    /// 封面原始字节（应用内存储 / 内嵌标签 / 外置文件），按需解码，避免启动时全量解码。
    pub cover_bytes: Option<Vec<u8>>,
    /// 是否只是链接引用（文件不在曲库目录内，删除曲库文件不会影响它）
    pub linked: bool,
}

/// 导入方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportMode {
    /// 复制进曲库：所有歌曲直接平铺在 music 根目录，按「歌曲名-歌手」命名
    Copy,
    /// 只登记原路径，不复制文件（适合文件已经在自己的音乐盘里）
    Link,
}

impl ImportMode {
    pub fn parse(value: &str) -> Self {
        if value == "link" {
            Self::Link
        } else {
            Self::Copy
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Link => "link",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Copy => "复制进曲库（歌曲名-歌手）",
            Self::Link => "链接原文件",
        }
    }
}

/// 导入结果统计。
#[derive(Clone, Debug, Default)]
pub struct ImportReport {
    pub copied: usize,
    pub linked: usize,
    pub skipped: usize,
    /// 内容相同（MD5 一致）而被跳过的文件数
    pub duplicates: usize,
    /// 已把歌词 / 封面嵌入标签的歌曲数
    pub embedded: usize,
    /// 新登记的链接路径
    pub linked_paths: Vec<String>,
}

/// 递归扫描曲库目录（最多 3 层）+ 链接进来的单曲。
pub fn scan(dir: &Path, linked: &[String]) -> Vec<Track> {
    let mut files = Vec::new();
    collect(dir, 0, &mut files);
    files.sort();
    let mut tracks: Vec<Track> = files.iter().filter_map(|path| read_track(path)).collect();
    for path in linked {
        let path = PathBuf::from(path);
        if !path.is_file() || files.iter().any(|known| known == &path) {
            continue;
        }
        if let Some(mut track) = read_track(&path) {
            track.linked = true;
            tracks.push(track);
        }
    }
    tracks
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        tracing::warn!(dir = %dir.display(), "曲库目录不可读，已跳过");
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, depth + 1, out);
        } else if is_audio(&path) {
            out.push(path);
        }
    }
}

/// 是否音频文件
pub fn is_audio(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("mp3") | Some("flac") | Some("ogg") | Some("wav") | Some("m4a") | Some("aac")
    )
}

/// 导入时的「媒体文件」：音频 + 同名歌词 + 封面图片，一起递归收集。
pub fn is_media(path: &Path) -> bool {
    if is_audio(path) {
        return true;
    }
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("lrc")
            | Some("krc")
            | Some("qrc")
            | Some("jpg")
            | Some("jpeg")
            | Some("png")
            | Some("webp")
    )
}

/// 递归收集可导入的媒体文件（用于导入整个文件夹，支持嵌套）。
pub fn collect_media(dir: &Path, out: &mut Vec<PathBuf>) {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth > 6 {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, depth + 1, out);
            } else if is_media(&path) {
                out.push(path);
            }
        }
    }
    walk(dir, 0, out);
}

fn read_word_sidecar(
    path: &Path,
    decode: fn(&str) -> Result<String, String>,
    convert: fn(&str) -> String,
) -> Option<String> {
    let raw = crate::text::read_file(path)?;
    let decoded = decode(&raw).ok()?;
    let lrc = convert(&decoded);
    (!lrc.trim().is_empty()).then_some(lrc)
}

fn read_track(path: &Path) -> Option<Track> {
    let stem = display_stem(path);
    let (title, artist, album, duration) = match lofty::read_from_path(path) {
        Ok(tagged) => {
            let tag = tagged.primary_tag();
            let duration = tagged.properties().duration();
            // ID3v2.3 老标签常把 GBK 字节标成 Latin-1，lofty 读出来是一串伪西欧字符，
            // 这里先尝试还原成中文；正常 UTF-8 / 西欧文本不受影响。
            let non_empty = |value: Option<&str>| {
                value
                    .map(crate::text::repair_latin1_cjk)
                    .filter(|value| !value.is_empty())
            };
            (
                tag.and_then(|t| non_empty(t.title().as_deref()))
                    // 标签没有标题时，用去掉序号后的文件名，软件内部不显示序号
                    .unwrap_or_else(|| split_filename(&stem).0),
                tag.and_then(|t| non_empty(t.artist().as_deref()))
                    .unwrap_or_else(|| split_filename(&stem).1),
                tag.and_then(|t| non_empty(t.album().as_deref()))
                    .unwrap_or_default(),
                duration,
            )
        }
        Err(reason) => {
            tracing::warn!(path = %path.display(), error = %reason, "读取音频元数据失败，回退到文件名");
            let (title, artist) = split_filename(&stem);
            (title, artist, String::new(), estimate_duration(path))
        }
    };
    // 部分文件标签里没有时长（或标签解析失败），用解码器读取流信息补上
    let duration = if duration.is_zero() {
        estimate_duration(path)
    } else {
        duration
    };

    // 歌词优先级：解析缓存 > 应用内存储 > 内嵌标签 > 同名 .lrc / .krc / .qrc。
    // 解析结果按「音频 + 所有 sidecar」指纹缓存，重复启动不再逐首解码歌词；
    // KRC / QRC 先转成增强 LRC，逐字信息就能被现有解析器直接消费。
    let cache_key = artifacts::key(path);
    let cache_root = crate::cache::root();
    let fingerprint = crate::cache::lyric_source_fingerprint(path);
    // QQ 音乐式语义命名：`歌手 - 歌名 - 时长秒 - 歌名_qm.json`。
    let secs = duration.as_secs().min(u32::MAX as u64) as u32;
    let cache_name = crate::cache::lyric_cache_name(&artist, &title, secs, &cache_key);
    // 先读语义名，未命中再回落历史 hash 名（兼容旧缓存，避免升级后全量重解析）。
    let lyric_lines = crate::cache::read_lyric_cache_named(&cache_root, &cache_name, &fingerprint)
        .or_else(|| crate::cache::read_lyric_cache(&cache_root, &cache_key, &fingerprint))
        .unwrap_or_else(|| {
            let lines = artifacts::read_lyrics(path)
                .or_else(|| embed::read_embedded_lyrics(path))
                .or_else(|| crate::text::read_file(&path.with_extension("lrc")))
                .or_else(|| {
                    read_word_sidecar(
                        &path.with_extension("krc"),
                        crate::word_lyrics::decode_krc_text,
                        crate::word_lyrics::krc_to_lrc,
                    )
                })
                .or_else(|| {
                    read_word_sidecar(
                        &path.with_extension("qrc"),
                        crate::word_lyrics::decode_qrc_text,
                        crate::word_lyrics::qrc_to_lrc,
                    )
                })
                .map(|text| lyrics::parse_lrc(&text))
                .unwrap_or_default();
            if !lines.is_empty() {
                crate::cache::write_lyric_cache_named(
                    &cache_root,
                    &cache_name,
                    &fingerprint,
                    &lines,
                );
            }
            lines
        });

    Some(Track {
        path: path.to_path_buf(),
        title,
        artist,
        album,
        duration,
        lyrics: lyric_lines,
        // 入库时就把大封面等比压到显示所需尺寸，避免每首歌常驻几 MB 的原图字节。
        cover_bytes: crate::cover::load_bytes(path)
            .map(|bytes| crate::cover::downscale_bytes(bytes, crate::cover::STORED_COVER_MAX)),
        linked: false,
    })
}

/// 文件名里我们追加的序号：`歌曲名-歌手 (2).flac` → `歌曲名-歌手`。
/// 只剥剥离末尾的 ` (数字)`，正常歌曲名里的括号（如「落空 (粤语版)」）不受影响。
fn strip_sequence_suffix(stem: &str) -> &str {
    let trimmed = stem.trim_end();
    if !trimmed.ends_with(')') {
        return stem;
    }
    let Some(open) = trimmed.rfind(" (") else {
        return stem;
    };
    let inner = &trimmed[open + 2..trimmed.len() - 1];
    if !inner.is_empty() && inner.bytes().all(|b| b.is_ascii_digit()) {
        &trimmed[..open]
    } else {
        stem
    }
}

/// 取用于显示 / 解析的文件名主干（去掉序号）。
fn display_stem(path: &Path) -> String {
    let raw = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    strip_sequence_suffix(&raw).to_string()
}

/// 从 `标题-艺术家`（新格式）或 `标题 - 艺术家`（旧格式）拆出标题与艺术家。
fn split_filename(stem: &str) -> (String, String) {
    let stem = strip_sequence_suffix(stem);
    let parts: Option<(&str, &str)> = stem.split_once(" - ").or_else(|| stem.split_once('-'));
    match parts {
        Some((title, artist)) if !title.trim().is_empty() && !artist.trim().is_empty() => {
            (title.trim().to_string(), artist.trim().to_string())
        }
        _ => (stem.to_string(), String::new()),
    }
}

/// 用解码器读取流信息估算时长（不解码整首歌，只解析头部）。
fn estimate_duration(path: &Path) -> Duration {
    use rodio::Source;
    let Ok(file) = std::fs::File::open(path) else {
        return Duration::ZERO;
    };
    match rodio::Decoder::try_from(file) {
        Ok(decoder) => decoder.total_duration().unwrap_or(Duration::ZERO),
        Err(reason) => {
            tracing::debug!(path = %path.display(), error = %reason, "无法估算时长");
            Duration::ZERO
        }
    }
}

/// 把文件名里不能出现在 Windows 路径中的字符替换掉。
fn sanitize(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch.is_control() => ' ',
            ch => ch,
        })
        .collect();
    let trimmed = cleaned.trim().trim_end_matches('.').trim();
    if trimmed.is_empty() {
        "未分类".to_string()
    } else {
        // 路径长度保护：Windows 单段名称过长会失败；标题+歌手各留 60 字符
        trimmed.chars().take(60).collect()
    }
}

/// 歌曲的目标文件名主干：`歌曲名-歌手`。信息缺失时退化到可用名称。
fn song_stem(title: &str, artist: &str, fallback: &str) -> String {
    let title = title.trim();
    let artist = artist.trim();
    match (title.is_empty(), artist.is_empty()) {
        (false, false) => format!("{}-{}", sanitize(title), sanitize(artist)),
        (false, true) => sanitize(title),
        (true, false) => sanitize(artist),
        (true, true) => sanitize(fallback),
    }
}

/// 读取音频标签里的标题与艺术家；缺失时用文件名解析补全。
fn title_artist_of(file: &Path) -> (String, String) {
    let stem = display_stem(file);
    let fallback = split_filename(&stem);
    if let Ok(tagged) = lofty::read_from_path(file) {
        let get = |value: Option<std::borrow::Cow<'_, str>>| {
            value
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        if let Some(tag) = tagged.primary_tag() {
            let title = get(tag.title()).unwrap_or_else(|| fallback.0.clone());
            let artist = get(tag.artist()).unwrap_or_else(|| fallback.1.clone());
            return (title, artist);
        }
    }
    fallback
}

/// 查找落盘位置：同名文件存在时，MD5 相同视为重复跳过；不同则追加序号 ` (2)`、` (3)`…
///
/// 返回 `None` 表示内容完全相同的重复文件，调用方应跳过。
fn allocate_target(dest: &Path, stem: &str, ext: &str, source: &Path) -> Option<PathBuf> {
    let source_hash = md5::file_hex(source);
    for sequence in 1..=999 {
        let name = if sequence == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({sequence}).{ext}")
        };
        let candidate = dest.join(name);
        if !candidate.exists() {
            return Some(candidate);
        }
        // 目标已存在：优先用入库前记录的「原始 MD5」比较（嵌入会改变文件字节），
        // 没有记录的老文件再退回直接比较当前文件 MD5。
        if let Some(left) = &source_hash {
            let existing =
                artifacts::read_source_hash(&candidate).or_else(|| md5::file_hex(&candidate));
            if existing.as_deref() == Some(left.as_str()) {
                tracing::info!(path = %candidate.display(), "同名且内容相同，跳过导入");
                return None;
            }
        } else {
            return None; // 源都读不出来，保守跳过
        }
    }
    tracing::warn!(stem = %stem, "同名序号已用尽（999）");
    None
}

/// 一组与某首歌相关的外置资产（歌词文本 + 封面字节）。
#[derive(Clone, Debug, Default)]
pub struct Sidecars {
    pub lyrics: Option<Vec<u8>>,
    pub cover: Option<Vec<u8>>,
}

/// 候选资产文件名与音频文件名的相关度；0 表示完全无关，绝不能采纳。
///
/// 曲库文件名是「歌曲名-歌手.ext」，而歌词 / 封面常只写歌曲名，或写成
/// 「歌曲名 - 歌手」。这里按「全名 → 去序号 → 标题 → 标题前缀」逐级匹配，
/// 容忍歌手省略。**同目录 / lyrics 目录只能作为加权，不能让无关文件入选**：
/// 早期版本只要同目录就加 50 分，导致源文件夹里任何一份 .lrc 都被嵌进每首歌。
fn name_relevance(audio_stem: &str, candidate: &str) -> i32 {
    let norm = |s: &str| s.trim().to_lowercase();
    let audio = norm(audio_stem);
    let cand = norm(candidate);
    if cand == audio {
        return 100;
    }
    let audio_base = norm(strip_sequence_suffix(audio_stem));
    if cand == audio_base {
        return 95;
    }
    let (audio_title, _) = split_filename(audio_stem);
    let audio_title = norm(&audio_title);
    if !audio_title.is_empty() && cand == audio_title {
        return 80;
    }
    let (cand_title, _) = split_filename(candidate);
    let cand_title = norm(&cand_title);
    if !cand_title.is_empty() && cand_title == audio_title {
        return 75;
    }
    // 标题互为前缀：音频「歌名-歌手」配歌词「歌名 (Live)」等
    if audio_title.chars().count() >= 2
        && (cand.starts_with(&audio_title) || audio.starts_with(&cand_title))
    {
        return 40;
    }
    0
}

/// 封面的相关度：标准文件夹封面名（cover/folder/album）按约定可直接用，
/// 其余走与歌词相同的名字匹配规则。
fn cover_relevance(audio_stem: &str, name: &str) -> i32 {
    let lower = name.trim().to_lowercase();
    if matches!(
        lower.as_str(),
        "cover" | "folder" | "album" | "front" | "albumcover"
    ) {
        return 90;
    }
    if lower.contains("cover") || lower.contains("album") {
        return 30;
    }
    name_relevance(audio_stem, name)
}

/// 查找某首歌的外置歌词 / 封面：同目录优先，其次在 `search_root` 下递归匹配。
///
/// 这是为「导入文件夹可能存在文件夹嵌套」预留的扩展点：候选规则集中在这里，
/// 以后要支持 `lyrics/` `artwork/` 之类的子目录，只改本函数，导入主流程不用动。
#[cfg(test)]
pub fn find_sidecars(audio: &Path, search_root: &Path) -> Sidecars {
    let mut files = Vec::new();
    collect_media(search_root, &mut files);
    find_sidecars_in(audio, &files)
}

/// 从**已收集好的候选文件列表**里为某首歌挑歌词 / 封面。
///
/// 导入整批时只遍历一次目录树，然后每首歌复用这份列表，避免 O(n²) 重扫。
/// `files` 需已排序（调用方 `collect_media` 后 `sort`）。
fn find_sidecars_in(audio: &Path, files: &[PathBuf]) -> Sidecars {
    let stem = audio
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let audio_dir = audio.parent().unwrap_or_else(|| Path::new(""));
    let mut result = Sidecars::default();
    let mut lrc_best = None;
    let mut cover_best = None;

    for path in files {
        if is_audio(path) {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let same_dir = path.parent() == Some(audio_dir);
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let in_lyric_dir = path
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n.to_string_lossy().to_lowercase().contains("lyric"));
        let in_art_dir = path.parent().and_then(|p| p.file_name()).is_some_and(|n| {
            let n = n.to_string_lossy().to_lowercase();
            n.contains("cover") || n.contains("art") || n.contains("album")
        });

        if matches!(ext.as_str(), "lrc" | "krc" | "qrc") {
            // 相关性是准入门槛：无关歌词绝不采纳，同目录只是加权。
            let relevance = name_relevance(&stem, &name);
            if relevance == 0 {
                continue;
            }
            let mut score = relevance;
            if same_dir {
                score += 50;
            }
            if in_lyric_dir {
                score += 20;
            }
            if lrc_best.as_ref().is_none_or(|(s, _)| score > *s)
                && let Ok(bytes) = fs::read(path)
                && !bytes.is_empty()
            {
                // KRC / QRC 统一转成增强 LRC，后面嵌入和读取都只处理一种格式。
                let lyrics_bytes = match ext.as_str() {
                    "krc" => {
                        let text = crate::text::decode(&bytes);
                        let Ok(decoded) = crate::word_lyrics::decode_krc_text(&text) else {
                            continue;
                        };
                        crate::word_lyrics::krc_to_lrc(&decoded).into_bytes()
                    }
                    "qrc" => {
                        let text = crate::text::decode(&bytes);
                        let Ok(decoded) = crate::word_lyrics::decode_qrc_text(&text) else {
                            continue;
                        };
                        crate::word_lyrics::qrc_to_lrc(&decoded).into_bytes()
                    }
                    _ => bytes,
                };
                if !lyrics_bytes.is_empty() {
                    lrc_best = Some((score, lyrics_bytes));
                }
            }
        } else if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
            let relevance = cover_relevance(&stem, &name);
            if relevance == 0 {
                continue;
            }
            let mut score = relevance;
            if same_dir {
                score += 50;
            }
            if in_art_dir {
                score += 20;
            }
            if cover_best.as_ref().is_none_or(|(s, _)| score > *s)
                && let Ok(bytes) = fs::read(path)
                && !bytes.is_empty()
            {
                cover_best = Some((score, bytes));
            }
        }
    }

    result.lyrics = lrc_best.map(|(_, bytes)| bytes);
    result.cover = cover_best.map(|(_, bytes)| bytes);
    result
}

/// 把外置资产写入目标文件旁边（嵌入失败时的降级方案）。
fn write_sidecars(target: &Path, sidecars: &Sidecars) {
    if let Some(bytes) = &sidecars.lyrics {
        let to = target.with_extension("lrc");
        if !to.exists() && fs::write(&to, bytes).is_err() {
            tracing::debug!(path = %to.display(), "降级写入歌词失败");
        }
    }
    if let Some(bytes) = &sidecars.cover
        && let Some(folder) = target.parent()
    {
        let to = folder.join(format!(
            "{}.cover.jpg",
            target.file_stem().unwrap_or_default().to_string_lossy()
        ));
        if !to.exists() && fs::write(&to, bytes).is_err() {
            tracing::debug!(path = %to.display(), "降级写入封面失败");
        }
    }
}

/// 导入：所有歌曲直接平铺进曲库根目录，按「歌曲名-歌手」命名；
/// 同名不同内容追加序号，同名同内容跳过；文件夹里的歌词 / 封面在复制后嵌入标签。
pub fn import(sources: &[PathBuf], dest: &Path, mode: ImportMode) -> ImportReport {
    let mut report = ImportReport::default();
    // 同时记住每个媒体的「导入根」：文件夹导入时是那个文件夹，
    // 单文件导入时是文件所在目录。find_sidecars 据此在整个子树里找歌词 / 封面。
    let mut files: Vec<(PathBuf, PathBuf)> = Vec::new();
    // 每个导入根只遍历一次目录树；同一根下的所有歌曲共用这份候选列表找歌词 / 封面。
    let mut sidecar_cache: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for source in sources {
        if source.is_dir() {
            let root = source.clone();
            let mut found = Vec::new();
            collect_media(&root, &mut found);
            found.sort();
            sidecar_cache.insert(root.clone(), found.clone());
            files.extend(found.into_iter().map(|f| (f, root.clone())));
        } else if is_media(source) {
            let root = source.parent().unwrap_or(source).to_path_buf();
            files.push((source.clone(), root.clone()));
            sidecar_cache.entry(root.clone()).or_insert_with(|| {
                let mut found = Vec::new();
                // 与原 find_sidecars 一致：单文件导入时在其父目录下找同名歌词 / 封面。
                collect_media(&root, &mut found);
                found.sort();
                found
            });
        }
    }

    if mode == ImportMode::Link {
        for (file, _) in files {
            if !is_audio(&file) {
                continue;
            }
            report.linked += 1;
            report
                .linked_paths
                .push(file.to_string_lossy().into_owned());
        }
        return report;
    }

    if let Err(reason) = fs::create_dir_all(dest) {
        tracing::warn!(dir = %dest.display(), error = %reason, "创建导入目标目录失败");
        report.skipped = files.len();
        return report;
    }

    // 先复制音频：同一批导入里的重复内容靠 allocate_target 的 MD5 比较自动去重。
    for (file, source_root) in files {
        if !is_audio(&file) {
            continue;
        }
        let ext = file
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp3")
            .to_ascii_lowercase();
        let (title, artist) = title_artist_of(&file);
        let stem = song_stem(&title, &artist, "未分类");
        let Some(target) = allocate_target(dest, &stem, &ext, &file) else {
            report.skipped += 1;
            report.duplicates += 1;
            continue;
        };

        // 复用本导入根一次性收集的候选列表，避免每首歌都重扫整棵目录树。
        let candidates = sidecar_cache
            .get(&source_root)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let sidecars = find_sidecars_in(&file, candidates);

        if let Err(reason) = fs::copy(&file, &target) {
            tracing::warn!(from = %file.display(), error = %reason, "导入文件失败");
            report.skipped += 1;
            continue;
        }
        report.copied += 1;

        // 记录源文件 MD5：嵌入改变字节后仍能识别「同一首歌」并重导入去重
        if let Some(hash) = md5::file_hex(&file) {
            artifacts::write_source_hash(&target, &hash);
        }

        // sidecar 可能是 GBK / UTF-16，先用编码嗅探解码再嵌入，避免乱码被永久写进标签。
        let lyrics_text = sidecars.lyrics.as_deref().map(crate::text::decode);
        let outcome =
            embed::embed_assets(&target, lyrics_text.as_deref(), sidecars.cover.as_deref());
        match outcome {
            Ok(done) if done.any() => {
                report.embedded += 1;
                tracing::info!(
                    path = %target.display(),
                    lyrics = done.lyrics,
                    cover = done.cover,
                    "导入时已嵌入歌词 / 封面"
                );
            }
            Ok(_) => {}
            Err(reason) => {
                tracing::warn!(path = %target.display(), error = %reason, "嵌入失败，降级为外置文件");
                write_sidecars(&target, &sidecars);
            }
        }
    }
    report
}

/// 把在线匹配得到的元数据覆盖应用到曲库（只影响显示，不改音频标签）。
pub fn apply_overrides(tracks: &mut [Track], overrides: &BTreeMap<String, MetaOverride>) {
    for track in tracks.iter_mut() {
        // 新的覆盖来源：应用内 meta.toml
        if let Some(meta) = artifacts::read_meta(&track.path) {
            if !meta.title.is_empty() {
                track.title = meta.title.clone();
            }
            if !meta.artist.is_empty() {
                track.artist = meta.artist.clone();
            }
            if !meta.album.is_empty() {
                track.album = meta.album.clone();
            }
        }
        let Some(entry) = overrides.get(&track.path.to_string_lossy().into_owned()) else {
            continue;
        };
        if let Some(title) = &entry.title {
            track.title = title.clone();
        }
        if let Some(artist) = &entry.artist {
            track.artist = artist.clone();
        }
        if let Some(album) = &entry.album {
            track.album = album.clone();
        }
    }
}

use crate::store::MetaOverride;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_extensions_are_recognized() {
        assert!(is_audio(Path::new("a.flac")));
        assert!(is_audio(Path::new("a.MP3")));
        assert!(!is_audio(Path::new("a.lrc")));
    }

    #[test]
    fn media_extensions_include_lyrics_and_cover() {
        assert!(is_media(Path::new("a.mp3")));
        assert!(is_media(Path::new("a.lrc")));
        assert!(is_media(Path::new("a.krc")));
        assert!(is_media(Path::new("a.qrc")));
        assert!(is_media(Path::new("cover.JPG")));
        assert!(!is_media(Path::new("a.txt")));
    }

    #[test]
    fn filename_split_supports_new_and_legacy_formats() {
        assert_eq!(
            split_filename("旅人-王铮亮"),
            ("旅人".to_string(), "王铮亮".to_string())
        );
        assert_eq!(
            split_filename("旅人 - 王铮亮"),
            ("旅人".to_string(), "王铮亮".to_string())
        );
        assert_eq!(
            split_filename("没有分隔符"),
            ("没有分隔符".to_string(), String::new())
        );
    }

    #[test]
    fn sequence_suffix_is_stripped_for_display() {
        assert_eq!(strip_sequence_suffix("稻香-周杰伦 (2)"), "稻香-周杰伦");
        assert_eq!(strip_sequence_suffix("稻香-周杰伦 (12)"), "稻香-周杰伦");
        assert_eq!(strip_sequence_suffix("落空 (粤语版)"), "落空 (粤语版)");
        assert_eq!(strip_sequence_suffix("稻香-周杰伦"), "稻香-周杰伦");
        assert_eq!(split_filename("知我-国风堂 (3)").0, "知我");
    }

    #[test]
    fn song_stem_uses_title_artist_order() {
        assert_eq!(song_stem("旅人", "王铮亮", "x"), "旅人-王铮亮");
        assert_eq!(song_stem("旅人", "", "x"), "旅人");
        assert_eq!(song_stem("", "", "fallback"), "fallback");
        assert_eq!(song_stem("A/B", "C:D", "x"), "A_B-C_D");
    }

    #[test]
    fn allocate_target_adds_sequence_only_for_different_content() {
        let root = std::env::temp_dir().join(format!("rhythm_alloc_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let source_a = root.join("a.bin");
        let source_b = root.join("b.bin");
        std::fs::write(&source_a, b"same content").unwrap();
        std::fs::write(&source_b, b"different content").unwrap();

        let first = allocate_target(&root, "歌-歌手", "flac", &source_a).unwrap();
        assert_eq!(first.file_name().unwrap(), "歌-歌手.flac");
        std::fs::write(&first, b"same content").unwrap();

        // 同内容 → 判重复
        assert!(allocate_target(&root, "歌-歌手", "flac", &source_a).is_none());
        // 不同内容 → 追加序号
        let second = allocate_target(&root, "歌-歌手", "flac", &source_b).unwrap();
        assert_eq!(second.file_name().unwrap(), "歌-歌手 (2).flac");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn find_sidecars_converts_krc_to_word_lrc() {
        let root = std::env::temp_dir().join(format!("rhythm_krc_sidecar_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&root);
        let song = root.join("song.mp3");
        let krc = root.join("song.krc");
        std::fs::write(&krc, "[0,300]<0,100>我<100,100>爱<200,100>你").unwrap();
        let found = find_sidecars(&song, &root);
        let text = String::from_utf8(found.lyrics.unwrap()).unwrap();
        assert!(text.contains("<00:00.000>我"));
        assert!(text.contains("<00:00.200>你"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn find_sidecars_walks_nested_folders() {
        let root = std::env::temp_dir().join(format!("rhythm_nested_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let disc = root.join("disc1").join("lyrics");
        let art = root.join("artwork");
        std::fs::create_dir_all(&disc).unwrap();
        std::fs::create_dir_all(&art).unwrap();
        let song = root.join("disc1").join("song.flac");
        std::fs::write(&song, b"fake").unwrap();
        std::fs::write(disc.join("song.lrc"), b"[00:01.00]hi").unwrap();
        std::fs::write(art.join("cover.jpg"), b"image").unwrap();

        let found = find_sidecars(&song, &root);
        assert_eq!(found.lyrics.as_deref(), Some(&b"[00:01.00]hi"[..]));
        assert_eq!(found.cover.as_deref(), Some(&b"image"[..]));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unrelated_lyric_in_same_dir_is_not_adopted() {
        // 回归：源文件夹里只有一份《红尘客栈.lrc》，导入其它歌时不能把它当自己的歌词。
        let root = std::env::temp_dir().join(format!("rhythm_sidecar_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let song = root.join("一路向北-周杰伦.wav");
        std::fs::write(&song, b"fake").unwrap();
        std::fs::write(root.join("红尘客栈.lrc"), "[00:01.00]天涯的尽头是风沙").unwrap();

        let found = find_sidecars(&song, &root);
        assert!(found.lyrics.is_none(), "同目录的无关歌词绝不能被采纳");

        // 同名（允许只写歌名、省略歌手）仍要能匹配上
        let right = "[00:02.00]正确的歌词";
        std::fs::write(root.join("一路向北.lrc"), right).unwrap();
        let found = find_sidecars(&song, &root);
        assert_eq!(found.lyrics.as_deref(), Some(right.as_bytes()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn name_relevance_requires_real_match() {
        assert_eq!(name_relevance("一路向北-周杰伦", "红尘客栈"), 0);
        assert_eq!(name_relevance("一路向北-周杰伦", "一路向北-周杰伦"), 100);
        assert_eq!(name_relevance("一路向北-周杰伦", "一路向北"), 80);
        assert!(name_relevance("蒲公英的约定-周杰伦", "蒲公英的约定 (Live)") > 0);
    }

    #[test]
    fn import_flattens_and_renames_with_sequence() {
        let root = std::env::temp_dir().join(format!("rhythm_import_{}", std::process::id()));
        let source = root.join("from").join("nested");
        let dest = root.join("to");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(source.join("a.flac"), b"fake audio a").unwrap();
        std::fs::write(source.join("a.lrc"), b"[00:01.00]hi").unwrap();
        std::fs::write(source.join("cover.jpg"), b"cover").unwrap();
        std::fs::write(source.join("notes.txt"), b"ignore").unwrap();

        let report = import(std::slice::from_ref(&source), &dest, ImportMode::Copy);
        assert_eq!(report.copied, 1);
        // 平铺到根目录，没有子文件夹；文件名来自标题（无歌手时只有标题）
        assert!(dest.join("a.flac").is_file(), "应平铺并按歌曲名命名");
        assert!(!dest.join("未分类").is_dir(), "不应再建专辑文件夹");
        assert!(!dest.join("notes.txt").exists(), "txt 不应被导入");

        // 内容不同的同名文件 → 序号
        std::fs::write(source.join("a.flac"), b"fake audio b").unwrap();
        let again = import(&[source], &dest, ImportMode::Copy);
        assert_eq!(again.copied, 1);
        assert!(dest.join("a (2).flac").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn reimport_skips_even_after_audio_bytes_changed() {
        // 模拟嵌入后字节变化：目标文件内容与源文件不同，但记录了原始 MD5
        let root = std::env::temp_dir().join(format!("rhythm_reimport_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("源.flac");
        let target = root.join("歌-歌手.flac");
        std::fs::write(&source, b"original").unwrap();
        std::fs::write(&target, b"embedded: different bytes").unwrap();

        // 没有记录时：内容不同 → 分配序号
        let second = allocate_target(&root, "歌-歌手", "flac", &source).unwrap();
        assert_eq!(second.file_name().unwrap(), "歌-歌手 (2).flac");

        // 记录原始 MD5 后：即使目标字节已变，仍判定为重复
        artifacts::write_source_hash(&target, &md5::file_hex(&source).unwrap());
        assert!(allocate_target(&root, "歌-歌手", "flac", &source).is_none());
        let _ = std::fs::remove_dir_all(artifacts::dir(&target));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 真实文件端到端：嵌套源目录 + 歌词/封面 → 平铺命名 + 嵌入 + 再导入去重。
    #[test]
    fn real_import_embeds_and_dedups() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let source_rel = "target/release/music/国风堂 - 知我/知我 - 国风堂_哦漏 (320CBR).mp3";
        if !manifest.join(source_rel).is_file() {
            eprintln!("没有找到示例音频，跳过真实导入测试");
            return;
        }
        let root = std::env::temp_dir().join(format!("rhythm_real_import_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let nested = root.join("源").join("CD1").join("lyrics");
        let artwork = root.join("源").join("artwork");
        let dest = root.join("库");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&artwork).unwrap();
        let lrc = "[00:00.00]真实导入测试\n[00:03.00]第二行";
        std::fs::write(nested.join("歌.lrc"), lrc).unwrap();
        // 1x1 透明 PNG
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x08,
            0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x00, 0x01, 0x05, 0x01, 0xff, 0x9e, 0x3d, 0x7e,
            0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(artwork.join("cover.jpg"), png).unwrap();
        let audio = root.join("源").join("CD1").join("歌.mp3");
        std::fs::copy(manifest.join(source_rel), &audio).unwrap();
        let source_root = root.join("源");

        let first = import(std::slice::from_ref(&source_root), &dest, ImportMode::Copy);
        assert_eq!(first.copied, 1, "只应导入一首（txt 等被忽略）");
        assert!(first.embedded >= 1, "歌词/封面应嵌入");
        let targets: Vec<_> = std::fs::read_dir(&dest)
            .unwrap()
            .flatten()
            .filter(|e| is_audio(&e.path()))
            .map(|e| e.path())
            .collect();
        assert_eq!(targets.len(), 1);
        let target = &targets[0];
        // 平铺 + 按标签里的「歌曲名-歌手」命名
        let name = target.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name == "知我-国风堂_哦漏 (320CBR).mp3" || name.starts_with("知我-"),
            "实际: {name}"
        );
        // 内嵌资产可读回
        assert!(
            embed::read_embedded_lyrics(target).is_some(),
            "歌词应可读回"
        );
        assert!(embed::read_embedded_cover(target).is_some(), "封面应可读回");

        // 再导入同一源：内容相同 → 跳过（即使嵌入已改变目标字节）
        let again = import(&[source_root], &dest, ImportMode::Copy);
        assert_eq!(again.copied, 0, "重复导入应跳过");
        assert_eq!(again.duplicates, 1);

        let _ = std::fs::remove_dir_all(artifacts::dir(target));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn link_mode_only_registers_paths() {
        let root = std::env::temp_dir().join(format!("rhythm_link_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("outside.flac");
        std::fs::write(&file, b"fake").unwrap();
        let dest = root.join("library");
        let report = import(std::slice::from_ref(&file), &dest, ImportMode::Link);
        assert_eq!(report.linked, 1);
        assert_eq!(report.copied, 0);
        assert!(!dest.exists(), "链接模式不应创建曲库副本");
        assert_eq!(report.linked_paths.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn overrides_patch_only_listed_fields() {
        let mut tracks = vec![Track {
            path: PathBuf::from("x.flac"),
            title: "旧标题".into(),
            artist: "旧艺术家".into(),
            album: String::new(),
            duration: Duration::ZERO,
            lyrics: Vec::new(),
            cover_bytes: None,
            linked: false,
        }];
        let mut overrides = BTreeMap::new();
        overrides.insert(
            "x.flac".to_string(),
            MetaOverride {
                title: Some("新标题".into()),
                artist: None,
                album: Some("新专辑".into()),
            },
        );
        apply_overrides(&mut tracks, &overrides);
        assert_eq!(tracks[0].title, "新标题");
        assert_eq!(tracks[0].artist, "旧艺术家");
        assert_eq!(tracks[0].album, "新专辑");
    }
}
