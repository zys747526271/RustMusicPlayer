//! 各平台适配器：统一通过 `Providers` 接口暴露「搜索 / 取歌词 / 取封面」。
//!
//! 每个平台一个文件，只关心自己的 URL、请求头与响应字段；
//! 搜索返回空列表是正常结果（`Ok(vec![])`），不作为错误抛出；
//! 覆盖内地网络可稳定直连的来源：QQ / 网易云 / 酷狗 / 酷我 / iTunes / lrclib。

mod itunes;
mod kugou;
mod kuwo;
mod lrclib;
mod netease;
mod qq;

use serde_json::Value;

use super::error::MatchError;
use super::model::{Candidate, Query, SearchKeyword, Source};
use super::transport;
use crate::net::http;

pub(crate) const UA_BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";
pub(crate) const UA_APP: &str = "RhythmMusicPlayer/0.9";

/// 平台适配器集合。生产环境用 `RealProviders`，单元测试可注入假的实现验证编排逻辑。
pub trait Providers: Send + Sync {
    fn search(
        &self,
        source: Source,
        query: &Query,
        keyword: &SearchKeyword,
    ) -> Result<Vec<Candidate>, MatchError>;

    fn lyrics(
        &self,
        source: Source,
        query: &Query,
        candidate: &Candidate,
    ) -> Result<Option<String>, MatchError>;

    fn cover(&self, url: &str) -> Result<Vec<u8>, MatchError>;
}

pub struct RealProviders;

impl Providers for RealProviders {
    fn search(
        &self,
        source: Source,
        query: &Query,
        keyword: &SearchKeyword,
    ) -> Result<Vec<Candidate>, MatchError> {
        match source {
            Source::QQMusic => qq::search(keyword),
            Source::Netease => netease::search(keyword),
            Source::Kugou => kugou::search(keyword),
            Source::ITunes => itunes::search(keyword),
            Source::Kuwo => kuwo::search(keyword),
            Source::Lrclib => lrclib::search(query, keyword),
        }
    }

    fn lyrics(
        &self,
        source: Source,
        query: &Query,
        candidate: &Candidate,
    ) -> Result<Option<String>, MatchError> {
        match source {
            Source::QQMusic => qq::lyrics(candidate),
            Source::Netease => netease::lyrics(candidate),
            Source::Kugou => kugou::lyrics(query, candidate),
            Source::Kuwo => kuwo::lyrics(candidate),
            Source::Lrclib => lrclib::lyrics(candidate),
            Source::ITunes => {
                // iTunes Search API 本身不返回歌词。用候选的标题 / 歌手走 lrclib 兜底拉
                // 普通歌词，这样在线匹配窗口里 iTunes 候选也能有歌词预览（无逐字时间轴）。
                let keyword = SearchKeyword {
                    title: candidate.title.clone(),
                    artist: candidate.artist.clone(),
                };
                match lrclib::search(query, &keyword) {
                    Ok(list) => {
                        for top in list.iter().take(1) {
                            if let Ok(Some(text)) = lrclib::lyrics(top) {
                                return Ok(Some(text));
                            }
                        }
                        Ok(None)
                    }
                    Err(_) => Ok(None),
                }
            }
        }
    }

    fn cover(&self, url: &str) -> Result<Vec<u8>, MatchError> {
        fetch_cover(url)
    }
}

/// 下载封面。图片请求不走平台搜索的节流与冷却，避免封面 CDN 403 影响搜索接口。
///
/// 关键：请求头**只声明 JPEG / PNG**。若把 `image/webp` 写进 Accept，
/// QQ / 酷狗等 CDN 会按协商结果返回 WebP，而当前只编译了 png / jpeg 解码器，
/// 结果是「封面下载成功但解不出图」，写进曲库后每帧解码失败。
pub(crate) fn fetch_cover(url: &str) -> Result<Vec<u8>, MatchError> {
    if url.trim().is_empty() {
        return Err(MatchError::NotFound);
    }
    let url = if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        url.to_string()
    };
    let mut headers: Vec<(&str, &str)> = vec![
        ("User-Agent", UA_BROWSER),
        ("Accept", "image/jpeg,image/png,image/*;q=0.8,*/*;q=0.5"),
    ];
    if url.contains(".qq.com") {
        headers.push(("Referer", "https://y.qq.com/"));
    } else if url.contains("music.126.net") || url.contains("music.163.com") {
        headers.push(("Referer", "https://music.163.com/"));
    } else if url.contains("kugou.com") {
        headers.push(("Referer", "https://www.kugou.com/"));
    } else if url.contains("kuwo.cn") {
        headers.push(("Referer", "https://www.kuwo.cn/"));
    }
    let bytes = http::get(&url, &headers).map_err(transport::classify_http)?;
    if bytes.len() < 512 {
        return Err(MatchError::InvalidResponse(
            "封面文件过小，可能不存在".to_string(),
        ));
    }
    if !cover_format_supported(&bytes) {
        return Err(MatchError::InvalidResponse(
            "封面格式不受支持（仅支持 JPEG / PNG）".to_string(),
        ));
    }
    Ok(bytes)
}

/// 只接受界面与嵌入链路都能解码的 JPEG / PNG（按文件头判断）。
pub(crate) fn cover_format_supported(bytes: &[u8]) -> bool {
    crate::artifacts::cover_format_supported(bytes)
}

/// 从 JSON 值中取整数（兼容数字字符串）。
pub(crate) fn json_i64(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_str()
            .and_then(|text| text.trim().parse::<i64>().ok())
    })
}

pub(crate) fn strip_html_tags(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    unescape_html(out.trim())
}

pub(crate) fn unescape_html(text: &str) -> String {
    text.replace("&#58;", ":")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// 极简 base64 解码（酷狗 / QQ 歌词接口会返回 base64 文本）。
pub(crate) fn base64_decode(input: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let a = value(chunk[0])? as u32;
        let b = value(chunk[1])? as u32;
        let c = if chunk[2] == b'=' {
            0
        } else {
            value(chunk[2])? as u32
        };
        let d = if chunk[3] == b'=' {
            0
        } else {
            value(chunk[3])? as u32
        };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push((triple >> 16) as u8);
        if chunk[2] != b'=' {
            out.push((triple >> 8) as u8);
        }
        if chunk[3] != b'=' {
            out.push(triple as u8);
        }
    }
    Some(out)
}

/// 把候选 API 封面地址提升到更高分辨率（尽力而为，失败保留原地址）。
pub(crate) fn upgrade_cover_url(url: &str, from: &str, to: &str) -> String {
    let url = url.trim();
    if url.is_empty() {
        return String::new();
    }
    let https = if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        url.to_string()
    };
    if !from.is_empty() && https.contains(from) {
        https.replace(from, to)
    } else {
        https
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_html_helpers_work() {
        assert_eq!(base64_decode("YWJj"), Some(b"abc".to_vec()));
        assert_eq!(base64_decode("@@@!"), None);
        assert_eq!(unescape_html("a&#39;b&amp;c"), "a'b&c");
        assert_eq!(strip_html_tags("<em>稻香</em>"), "稻香");
        assert_eq!(
            upgrade_cover_url("http://a.com/100x100bb.jpg", "100x100bb", "600x600bb"),
            "https://a.com/600x600bb.jpg"
        );
    }

    #[test]
    fn webp_cover_is_rejected_before_writing_to_library() {
        let webp = b"RIFF\x24\x00\x00\x00WEBPVP8 ";
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 0];
        let png = b"\x89PNG\r\n\x1a\n";
        assert!(!cover_format_supported(webp));
        assert!(cover_format_supported(&jpeg));
        assert!(cover_format_supported(png));
    }
}
