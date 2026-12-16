//! 歌词 / 封面「内嵌」到音频文件（纯 Rust，依赖已有的 lofty）。
//!
//! 目标：曲库里的歌曲是自包含的——换机器、换播放器、拷走单个文件都不丢歌词和封面。
//!
//! 格式支持（lofty 0.26）：
//! - MP3 / AIFF / ID3 容器 → ID3v2 `USLT`（歌词）+ `APIC`（封面）
//! - FLAC / OGG → Vorbis Comment `UNSYNCEDLYRICS` + `METADATA_BLOCK_PICTURE`
//! - M4A / AAC(MP4) → `©lyr` + `covr`
//! - WAV（RIFF INFO）→ 没有歌词 / 封面字段，降级写入 `ICMT` 注释（带标记前缀），
//!   封面无法写入，保留外置 sidecar 由 `artifacts` 处理。
//!
//! 所有写入都幂等：内容一致时不重写文件（避免动辄几十 MB 的 FLAC 被反复落盘）。

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::{ItemKey, Tag, TagType};
use std::path::Path;
use std::sync::Mutex;

/// 所有内嵌写入串行化：匹配确认后可能先后派发「歌词+封面」与「补下封面」两个
/// 后台任务，若并发读写同一文件，后写者会覆盖掉先写者刚嵌入的字段。
/// 锁住整个「读标签→改标签→落盘」过程，保证同一时刻只有一个写入者。
static EMBED_LOCK: Mutex<()> = Mutex::new(());

/// WAV 注释里存放歌词的标记，用于区分普通备注与降级写入的歌词。
const LYRIC_COMMENT_PREFIX: &str = "YUNLU_LRC:";

/// 一次嵌入的结果：分别说明歌词 / 封面是否真的落进了标签。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmbedReport {
    pub lyrics: bool,
    pub cover: bool,
}

impl EmbedReport {
    pub fn any(&self) -> bool {
        self.lyrics || self.cover
    }
}

/// 把歌词文本与封面字节嵌入音频文件。
///
/// - `lyrics` / `cover` 传 `None` 表示这一项不处理；传 `Some("")` 表示清空该项。
/// - 内容未变化时不写盘，返回对应字段为 `false`。
/// - 失败通过 `Err` 返回，调用方应降级为外置 sidecar，不要因此中断导入。
pub fn embed_assets(
    path: &Path,
    lyrics: Option<&str>,
    cover: Option<&[u8]>,
) -> Result<EmbedReport, String> {
    // 持锁期间完成整次读改写；即便某次写入 panic 中毒，也取回内部锁继续，
    // 避免一个后台任务的异常卡死后续所有嵌入。
    let _guard = EMBED_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
    let file_type = tagged.file_type();
    let tag_type = file_type.primary_tag_type();
    let key = item_key_for(tag_type);

    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let tag = tagged
        .primary_tag_mut()
        .ok_or_else(|| "无法创建音频标签".to_string())?;

    let mut report = EmbedReport::default();

    if let Some(text) = lyrics {
        let stored = tag
            .get_string(ItemKey::UnsyncLyrics)
            .or_else(|| tag.get_string(ItemKey::Lyrics))
            .or_else(|| {
                tag.get_string(ItemKey::Comment)
                    .and_then(|c| c.strip_prefix(LYRIC_COMMENT_PREFIX))
            });
        let cleaned = text.trim();
        if stored != Some(cleaned) {
            if cleaned.is_empty() {
                // 只有确实删掉了字段才算变更，否则空写一遍白改文件
                let removed_lyric =
                    tag.take(ItemKey::UnsyncLyrics).count() + tag.take(ItemKey::Lyrics).count();
                let removed_comment = if tag
                    .get_string(ItemKey::Comment)
                    .is_some_and(|c| c.starts_with(LYRIC_COMMENT_PREFIX))
                {
                    let _ = tag.take(ItemKey::Comment).count();
                    1
                } else {
                    0
                };
                if removed_lyric + removed_comment > 0 {
                    report.lyrics = true;
                }
            } else if let Some(k) = key {
                if tag.insert_text(k, cleaned.to_string()) {
                    report.lyrics = true;
                }
            } else if tag.insert_text(ItemKey::Comment, format!("{LYRIC_COMMENT_PREFIX}{cleaned}"))
            {
                // RIFF INFO 等没有歌词字段的格式：降级到注释
                report.lyrics = true;
            }
        }
    }

    if let Some(bytes) = cover {
        let unchanged = tag
            .pictures()
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .is_some_and(|p| p.data() == bytes);
        if !unchanged {
            if bytes.is_empty() {
                tag.remove_picture_type(PictureType::CoverFront);
                report.cover = true;
            } else if tag_type != TagType::RiffInfo {
                tag.remove_picture_type(PictureType::CoverFront);
                let mime = detect_mime(bytes);
                let picture = Picture::unchecked(bytes.to_vec())
                    .pic_type(PictureType::CoverFront)
                    .mime_type(mime)
                    .description("cover")
                    .build();
                tag.push_picture(picture);
                report.cover = true;
            }
        }
    }

    if report.any() {
        tagged
            .save_to_path(path, WriteOptions::default())
            .map_err(|e| e.to_string())?;
    }
    Ok(report)
}

/// 读取内嵌歌词；没有则 None。找不到时调用方回退到外置 .lrc / 应用内存储。
pub fn read_embedded_lyrics(path: &Path) -> Option<String> {
    let tagged = lofty::read_from_path(path).ok()?;
    for tag in tagged.tags() {
        if let Some(text) = tag
            .get_string(ItemKey::UnsyncLyrics)
            .or_else(|| tag.get_string(ItemKey::Lyrics))
            && !text.trim().is_empty()
        {
            return Some(text.to_string());
        }
        if let Some(comment) = tag.get_string(ItemKey::Comment)
            && let Some(rest) = comment.strip_prefix(LYRIC_COMMENT_PREFIX)
            && !rest.trim().is_empty()
        {
            return Some(rest.to_string());
        }
    }
    None
}

/// 读取内嵌封面首图；没有则 None。
pub fn read_embedded_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    for tag in tagged.tags() {
        if let Some(picture) = tag
            .pictures()
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| tag.pictures().first())
            && !picture.data().is_empty()
        {
            return Some(picture.data().to_vec());
        }
    }
    None
}

fn item_key_for(tag_type: TagType) -> Option<ItemKey> {
    match tag_type {
        TagType::Id3v2 | TagType::VorbisComments | TagType::Mp4Ilst | TagType::Ape => {
            Some(ItemKey::UnsyncLyrics)
        }
        // RIFF INFO 无歌词字段，由调用方降级到 Comment
        _ => None,
    }
}

fn detect_mime(bytes: &[u8]) -> MimeType {
    if bytes.starts_with(b"\xff\xd8\xff") {
        MimeType::Jpeg
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        MimeType::Png
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        MimeType::from_str("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        MimeType::Gif
    } else if bytes.starts_with(b"BM") {
        MimeType::Bmp
    } else {
        // 未知类型：交给 lofty 按默认处理，仍可写入 APIC
        MimeType::from_str("application/octet-stream")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_detection_covers_common_formats() {
        assert_eq!(detect_mime(b"\xff\xd8\xff\xe0junk"), MimeType::Jpeg);
        assert_eq!(detect_mime(b"\x89PNG\r\n\x1a\njunk"), MimeType::Png);
        assert_eq!(
            detect_mime(b"RIFF\x00\x00\x00\x00WEBPVP8 "),
            MimeType::from_str("image/webp")
        );
        assert_eq!(detect_mime(b"GIF89a....."), MimeType::Gif);
    }

    #[test]
    fn unsupported_container_degrades_to_comment_key() {
        assert_eq!(item_key_for(TagType::RiffInfo), None);
        assert_eq!(item_key_for(TagType::Id3v2), Some(ItemKey::UnsyncLyrics));
        assert_eq!(
            item_key_for(TagType::VorbisComments),
            Some(ItemKey::UnsyncLyrics)
        );
        assert_eq!(item_key_for(TagType::Mp4Ilst), Some(ItemKey::UnsyncLyrics));
    }

    /// 真实音频的嵌入往返验证：找到仓库里的示例歌曲，拷贝到临时目录后嵌入并读回。
    /// 没有示例文件（例如 CI 精简检出）时自动跳过，不让测试变红。
    #[test]
    fn real_audio_round_trip() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let candidates = [
            "target/release/music/国风堂 - 知我/知我 - 国风堂_哦漏 (320CBR).mp3",
            "target/release/music/王铮亮 - 凡人修仙传 韩立结婴纪念专辑/王铮亮 - 旅人.flac",
        ];
        let Some(rel) = candidates.iter().find(|p| manifest.join(p).is_file()) else {
            eprintln!("没有找到示例音频，跳过真实文件往返测试");
            return;
        };
        let source = manifest.join(rel);
        let dir = std::env::temp_dir().join(format!("rhythm_embed_rt_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("song.mp3");
        std::fs::copy(&source, &target).unwrap();

        let lrc = "[00:00.00]测试歌词\n[00:02.00]嵌入成功";
        // 一个最小的合法 PNG（1x1 透明像素）
        let png: &[u8] = &[
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x08,
            0xd7, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x00, 0x01, 0x05, 0x01, 0xff, 0x9e, 0x3d, 0x7e,
            0x00, 0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ];

        let report = embed_assets(&target, Some(lrc), Some(png)).expect("真实文件嵌入应成功");
        assert!(report.lyrics, "歌词应写入标签");
        assert!(report.cover, "封面应写入标签");
        assert_eq!(read_embedded_lyrics(&target).as_deref(), Some(lrc));
        assert_eq!(read_embedded_cover(&target).as_deref(), Some(png));

        // 幂等：同样内容再写一次不应产生变更
        let again = embed_assets(&target, Some(lrc), Some(png)).unwrap();
        assert_eq!(again, EmbedReport::default(), "内容未变时应跳过写入");

        // 清空歌词：应真正落盘，读回为 None（修复错误歌词误嵌入的关键）
        let cleared = embed_assets(&target, Some(""), None).unwrap();
        assert!(cleared.lyrics, "清空已有歌词应标记为已变更并写盘");
        assert!(read_embedded_lyrics(&target).is_none(), "歌词应被清除");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
