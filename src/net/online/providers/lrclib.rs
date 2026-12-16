//! lrclib：只提供歌词（带时间轴优先）。
//!
//! 旧实现把「歌名 歌手 专辑」整串当 `track_name` 传，基本搜不到；
//! 这里按 lrclib 文档使用结构化参数 `track_name` + `artist_name`，搜索结果只保留 id 与元数据，
//! 真正需要的歌词在详情接口按 id 取，避免把 20 首歌词全文都读进内存。

use serde_json::Value;

use super::super::error::MatchError;
use super::super::model::{Candidate, Query, SearchKeyword, Source, split_artists};
use super::super::transport;

const USER_AGENT: &str = "RhythmMusicPlayer/0.9 (https://github.com/rhythm-music-player)";

fn headers() -> [(&'static str, &'static str); 2] {
    [("User-Agent", USER_AGENT), ("Accept", "application/json")]
}

pub(super) fn search(query: &Query, keyword: &SearchKeyword) -> Result<Vec<Candidate>, MatchError> {
    let title = keyword.title.trim();
    if title.is_empty() {
        return Ok(Vec::new());
    }
    let mut url = format!(
        "https://lrclib.net/api/search?track_name={}",
        transport::urlencode(title)
    );
    if !keyword.artist.trim().is_empty() {
        url.push_str(&format!(
            "&artist_name={}",
            transport::urlencode(keyword.artist.trim())
        ));
    }
    // 结构化接口在标题没有匹配时用 q 兜底（q 会搜索标题 / 歌手 / 专辑任意字段）。
    let json = match transport::get_json(Source::Lrclib, &url, &headers()) {
        Ok(json) => json,
        Err(MatchError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let list = parse_search(&json, query);
    if !list.is_empty() || keyword.artist.trim().is_empty() {
        return Ok(list);
    }
    let fallback = format!(
        "https://lrclib.net/api/search?q={}",
        transport::urlencode(&format!("{} {}", title, keyword.artist.trim()))
    );
    let json = match transport::get_json(Source::Lrclib, &fallback, &headers()) {
        Ok(json) => json,
        Err(MatchError::NotFound) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    Ok(parse_search(&json, query))
}

pub(crate) fn parse_search(json: &Value, _query: &Query) -> Vec<Candidate> {
    let Some(items) = json.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let title = item
            .get("trackName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let artist_raw = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if title.is_empty() || artist_raw.is_empty() {
            continue;
        }
        let has_lyrics = item
            .get("syncedLyrics")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.trim().is_empty())
            || item
                .get("plainLyrics")
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty());
        if !has_lyrics {
            continue;
        }
        let id = match item.get("id") {
            Some(Value::Number(number)) => number.to_string(),
            Some(Value::String(text)) => text.clone(),
            _ => continue,
        };
        let artists = split_artists(&artist_raw);
        let duration_ms = item
            .get("duration")
            .and_then(|value| {
                value
                    .as_f64()
                    .or_else(|| value.as_str().and_then(|text| text.parse::<f64>().ok()))
            })
            .map(|secs| (secs * 1000.0).round() as u32)
            .unwrap_or(0);
        out.push(Candidate {
            title,
            artist: artists.join(" / "),
            artists,
            album: item
                .get("albumName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_string(),
            duration_ms,
            cover_url: String::new(),
            id,
            numeric_id: String::new(),
        });
    }
    out
}

pub(super) fn lyrics(candidate: &Candidate) -> Result<Option<String>, MatchError> {
    if candidate.id.trim().is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://lrclib.net/api/get/{}",
        transport::urlencode(&candidate.id)
    );
    let json = match transport::get_json(Source::Lrclib, &url, &headers()) {
        Ok(json) => json,
        Err(MatchError::NotFound) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(parse_lyrics(&json))
}

pub(crate) fn parse_lyrics(json: &Value) -> Option<String> {
    // 同步歌词优先，其次纯文本；两者都为空表示没有歌词。
    for key in ["syncedLyrics", "plainLyrics"] {
        if let Some(text) = json.get(key).and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            return Some(text.trim().to_string());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_results_and_skips_instrumentals() {
        let json: Value = serde_json::from_str(
            r#"[
              {"id":1,"trackName":"晴天","artistName":"周杰伦","albumName":"叶惠美",
               "duration":269.0,"syncedLyrics":"[00:01.00]hi","plainLyrics":null},
              {"id":2,"trackName":"纯音乐","artistName":"某人","duration":100.0,
               "instrumental":true,"syncedLyrics":null,"plainLyrics":null}
            ]"#,
        )
        .unwrap();
        let list = parse_search(&json, &Query::default());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "1");
        assert_eq!(list[0].duration_ms, 269_000);
        assert_eq!(list[0].artist, "周杰伦");
    }

    #[test]
    fn lyrics_prefers_synced_then_plain() {
        let synced: Value =
            serde_json::from_str(r#"{"syncedLyrics":"[00:01.00]hi","plainLyrics":"hi"}"#).unwrap();
        assert_eq!(parse_lyrics(&synced).as_deref(), Some("[00:01.00]hi"));
        let plain: Value =
            serde_json::from_str(r#"{"syncedLyrics":null,"plainLyrics":"just text"}"#).unwrap();
        assert_eq!(parse_lyrics(&plain).as_deref(), Some("just text"));
        let none: Value = serde_json::from_str(r#"{"syncedLyrics":"","plainLyrics":""}"#).unwrap();
        assert_eq!(parse_lyrics(&none), None);
    }
}
