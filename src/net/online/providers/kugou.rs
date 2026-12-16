//! 酷狗音乐：`song_search_v2` 搜索；歌词先查候选（status=200），再按 id/accesskey 下载 KRC。
//! KRC 解密失败时回退 LRC，保证老接口 / 无逐字版本仍可用。

use serde_json::Value;

use super::super::error::MatchError;
use super::super::model::{Candidate, Query, SearchKeyword, Source, split_artists};
use super::super::transport;
use super::{UA_BROWSER, base64_decode, json_i64, strip_html_tags};

fn headers() -> [(&'static str, &'static str); 2] {
    [
        ("User-Agent", UA_BROWSER),
        ("Referer", "https://www.kugou.com/"),
    ]
}

fn status_error(code: i64) -> MatchError {
    match code {
        403 | 429 => MatchError::RateLimited("触发访问频率限制，请稍后再试".to_string()),
        other => MatchError::Unavailable(format!("请求失败（代码 {other}）")),
    }
}

fn check_status(json: &Value) -> Result<(), MatchError> {
    for key in ["error_code", "err_code"] {
        if let Some(code) = json.get(key).and_then(json_i64)
            && code != 0
        {
            return Err(status_error(code));
        }
    }
    if let Some(status) = json.get("status").and_then(json_i64)
        && !matches!(status, 0 | 1 | 200)
    {
        return Err(status_error(status));
    }
    Ok(())
}

pub(super) fn search(keyword: &SearchKeyword) -> Result<Vec<Candidate>, MatchError> {
    let text = keyword.text();
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://songsearch.kugou.com/song_search_v2?keyword={}&page=1&pagesize=20&platform=WebFilter&userid=-1&clientver=2000",
        transport::urlencode(&text)
    );
    let json = transport::get_json(Source::Kugou, &url, &headers())?;
    parse_search(&json)
}

pub(crate) fn parse_search(json: &Value) -> Result<Vec<Candidate>, MatchError> {
    check_status(json)?;
    let Some(lists) = json
        .get("data")
        .and_then(|data| data.get("lists"))
        .and_then(Value::as_array)
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for song in lists {
        let title = strip_html_tags(
            song.get("SongName")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        if title.is_empty() {
            continue;
        }
        let artist_raw = strip_html_tags(
            song.get("SingerName")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let artists = split_artists(&artist_raw);
        let album = strip_html_tags(
            song.get("AlbumName")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let duration_ms = song.get("Duration").and_then(json_i64).unwrap_or(0).max(0) as u32 * 1000;
        let id = song
            .get("FileHash")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let cover_url = song
            .get("Image")
            .and_then(Value::as_str)
            .map(|url| super::upgrade_cover_url(url, "{size}", "400"))
            .unwrap_or_default();
        out.push(Candidate {
            title,
            artist: artists.join(" / "),
            artists,
            album,
            duration_ms,
            cover_url,
            id,
            numeric_id: String::new(),
        });
    }
    Ok(out)
}

pub(super) fn lyrics(query: &Query, candidate: &Candidate) -> Result<Option<String>, MatchError> {
    let duration_ms = if candidate.duration_ms > 0 {
        candidate.duration_ms
    } else {
        query.duration_ms
    };
    let keyword = format!("{} {}", candidate.title.trim(), candidate.artist.trim());
    let search_url = format!(
        "https://lyrics.kugou.com/search?ver=1&man=yes&client=pc&keyword={}&duration={}&hash={}",
        transport::urlencode(&keyword),
        duration_ms,
        transport::urlencode(&candidate.id)
    );
    let json = transport::get_json(Source::Kugou, &search_url, &headers())?;
    let Some((id, accesskey)) = parse_lyric_candidate(&json)? else {
        return Ok(None);
    };
    let download = |format: &str| {
        let url = format!(
            "https://lyrics.kugou.com/download?ver=1&client=pc&id={}&accesskey={}&fmt={}&charset=utf8",
            transport::urlencode(&id),
            transport::urlencode(&accesskey),
            format
        );
        transport::get_json(Source::Kugou, &url, &headers())
    };

    // 优先逐字：KRC 是加密 base64，解出来后转成增强 LRC。
    if let Ok(json) = download("krc")
        && let Some(text) = parse_krc_download(&json)?
    {
        return Ok(Some(text));
    }
    // 老歌词 / 无逐字版本回退普通 LRC。
    let json = download("lrc")?;
    parse_lyric_download(&json)
}

pub(crate) fn parse_lyric_candidate(json: &Value) -> Result<Option<(String, String)>, MatchError> {
    check_status(json)?;
    let Some(candidate) = json
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
    else {
        return Ok(None);
    };
    let id = candidate
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let accesskey = candidate
        .get("accesskey")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if id.is_empty() || accesskey.is_empty() {
        Ok(None)
    } else {
        Ok(Some((id, accesskey)))
    }
}

fn lyric_content(json: &Value) -> Option<String> {
    let text = json.get("content").and_then(Value::as_str)?.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// 解析 KRC 下载响应。解密失败当作「没有逐字歌词」，交给调用方回退 LRC。
pub(crate) fn parse_krc_download(json: &Value) -> Result<Option<String>, MatchError> {
    check_status(json)?;
    let Some(content) = lyric_content(json) else {
        return Ok(None);
    };
    let Ok(krc) = crate::word_lyrics::decode_krc_text(&content) else {
        return Ok(None);
    };
    let lrc = crate::word_lyrics::krc_to_lrc(&krc);
    Ok((!lrc.trim().is_empty()).then_some(lrc))
}

pub(crate) fn parse_lyric_download(json: &Value) -> Result<Option<String>, MatchError> {
    check_status(json)?;
    let Some(content) = lyric_content(json) else {
        return Ok(None);
    };
    let Some(bytes) = base64_decode(&content) else {
        return Err(MatchError::InvalidResponse("歌词解码失败".to_string()));
    };
    // 酷狗下载的歌词常是 GBK 编码的 base64，统一走编码嗅探。
    let text = crate::text::decode(&bytes).trim().to_string();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_results_and_strips_highlight() {
        let json: Value = serde_json::from_str(
            r#"{"status":1,"error_code":0,"data":{"lists":[{
              "SongName":"<em>稻香</em>","SingerName":"周杰伦","AlbumName":"魔杰座",
              "Duration":223,"FileHash":"HASH123","Image":"http://imge.kugou.com/stdmusic/{size}/a.jpg"
            }]}}"#,
        )
        .unwrap();
        let list = parse_search(&json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "稻香");
        assert_eq!(list[0].duration_ms, 223_000);
        assert_eq!(list[0].id, "HASH123");
        assert_eq!(
            list[0].cover_url,
            "https://imge.kugou.com/stdmusic/400/a.jpg"
        );
    }

    #[test]
    fn empty_search_is_not_error() {
        let json: Value = serde_json::from_str(r#"{"status":1,"data":{"lists":[]}}"#).unwrap();
        assert!(parse_search(&json).unwrap().is_empty());
    }

    #[test]
    fn lyric_search_accepts_status_200() {
        let json: Value = serde_json::from_str(
            r#"{"status":200,"error_code":0,"candidates":[{"id":"42","accesskey":"KEY"}]}"#,
        )
        .unwrap();
        assert_eq!(
            parse_lyric_candidate(&json).unwrap(),
            Some(("42".to_string(), "KEY".to_string()))
        );
        let empty: Value = serde_json::from_str(r#"{"status":200,"candidates":[]}"#).unwrap();
        assert_eq!(parse_lyric_candidate(&empty).unwrap(), None);
    }

    #[test]
    fn krc_download_converts_to_word_lrc() {
        let krc = "[0,300]<0,100>我<100,100>爱<200,100>你";
        let json = serde_json::json!({"status": 200, "error_code": 0, "content": krc});
        let lrc = parse_krc_download(&json).unwrap().unwrap();
        let lines = crate::lyrics::parse_lrc(&lrc);
        assert_eq!(lines[0].text, "我爱你");
        assert_eq!(lines[0].char_times.len(), 3);

        let bad: Value = serde_json::from_str(r#"{"status":200,"content":"not-krc"}"#).unwrap();
        assert_eq!(parse_krc_download(&bad).unwrap(), None);
    }

    #[test]
    fn lyric_download_decodes_base64() {
        let json: Value =
            serde_json::from_str(r#"{"status":200,"error_code":0,"content":"WzAwOjAxLjAwXWhp"}"#)
                .unwrap();
        assert_eq!(
            parse_lyric_download(&json).unwrap().as_deref(),
            Some("[00:01.00]hi")
        );
        let empty: Value = serde_json::from_str(r#"{"status":200,"content":""}"#).unwrap();
        assert_eq!(parse_lyric_download(&empty).unwrap(), None);
    }
}
