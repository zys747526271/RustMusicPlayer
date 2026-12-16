//! 网易云音乐：搜索走 `/api/cloudsearch/pc`（返回 `al.picUrl`，保证曲目信息带封面），
//! 歌词走 `/api/song/lyric`。
//! 解析同时兼容旧字段（`artists` / `album`）与新字段（`ar` / `al`）。

use serde_json::Value;

use super::super::error::MatchError;
use super::super::model::{Candidate, SearchKeyword, Source, split_artists};
use super::super::transport;
use super::{UA_BROWSER, json_i64};

fn headers() -> [(&'static str, &'static str); 3] {
    [
        ("User-Agent", UA_BROWSER),
        ("Referer", "https://music.163.com/"),
        ("Cookie", "os=pc; appver=2.0.2"),
    ]
}

fn code_error(code: i64) -> MatchError {
    match code {
        403 | 405 | 406 | 429 | -460 | -462 => {
            MatchError::RateLimited("触发访问频率限制，请稍后再试".to_string())
        }
        other => MatchError::Unavailable(format!("请求失败（代码 {other}）")),
    }
}

pub(super) fn search(keyword: &SearchKeyword) -> Result<Vec<Candidate>, MatchError> {
    let text = keyword.text();
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    // `/api/search/get` 的专辑对象只有 picId、没有 picUrl，导致匹配信息 / 封面始终为空；
    // cloudsearch 接口返回完整 `al.picUrl`，作为唯一搜索入口。
    let url = format!(
        "https://music.163.com/api/cloudsearch/pc?s={}&type=1&limit=20&offset=0",
        transport::urlencode(&text)
    );
    let json = transport::get_json(Source::Netease, &url, &headers())?;
    parse_search(&json)
}

pub(crate) fn parse_search(json: &Value) -> Result<Vec<Candidate>, MatchError> {
    if let Some(code) = json.get("code").and_then(json_i64)
        && code != 200
    {
        return Err(code_error(code));
    }
    let Some(songs) = json
        .get("result")
        .and_then(|result| result.get("songs"))
        .and_then(Value::as_array)
    else {
        return Ok(Vec::new());
    };
    let mut list = Vec::new();
    for song in songs {
        let id = match song.get("id") {
            Some(Value::Number(number)) => number.to_string(),
            Some(Value::String(text)) => text.clone(),
            _ => continue,
        };
        let title = song
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        let artists: Vec<String> = song
            .get("artists")
            .or_else(|| song.get("ar"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|artist| artist.get("name").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        let album = song.get("album").or_else(|| song.get("al"));
        let album_name = album
            .and_then(|value| value.get("name"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let cover_url = album
            .and_then(|value| value.get("picUrl"))
            .and_then(Value::as_str)
            .map(upgrade_cover)
            .unwrap_or_default();
        let duration_ms = song
            .get("duration")
            .or_else(|| song.get("dt"))
            .and_then(json_i64)
            .unwrap_or(0)
            .max(0) as u32;
        if artists.is_empty()
            && let Some(song_artist) = song.get("artist").and_then(Value::as_str)
        {
            list.push(build_candidate(
                id,
                title,
                split_artists(song_artist),
                album_name,
                duration_ms,
                cover_url,
            ));
            continue;
        }
        list.push(build_candidate(
            id,
            title,
            artists,
            album_name,
            duration_ms,
            cover_url,
        ));
    }
    Ok(list)
}

fn build_candidate(
    id: String,
    title: String,
    artists: Vec<String>,
    album: String,
    duration_ms: u32,
    cover_url: String,
) -> Candidate {
    Candidate {
        title,
        artist: artists.join(" / "),
        artists,
        album,
        duration_ms,
        cover_url,
        id,
        numeric_id: String::new(),
    }
}

fn upgrade_cover(url: &str) -> String {
    let url = super::upgrade_cover_url(url, "", "");
    if url.is_empty() || url.contains('?') {
        url
    } else {
        format!("{url}?param=600y600")
    }
}

pub(super) fn lyrics(candidate: &Candidate) -> Result<Option<String>, MatchError> {
    if candidate.id.trim().is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://music.163.com/api/song/lyric?id={}&lv=1&kv=1&tv=-1",
        transport::urlencode(&candidate.id)
    );
    let json = transport::get_json(Source::Netease, &url, &headers())?;
    parse_lyric(&json)
}

pub(crate) fn parse_lyric(json: &Value) -> Result<Option<String>, MatchError> {
    if let Some(code) = json.get("code").and_then(json_i64)
        && code != 200
    {
        return Err(code_error(code));
    }
    let text = json
        .get("lrc")
        .and_then(|lrc| lrc.get("lyric"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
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
    fn parses_legacy_and_new_song_shapes() {
        let legacy = r#"{"code":200,"result":{"songs":[{
          "id":123,"name":"稻香","duration":223000,
          "artists":[{"name":"周杰伦"}],
          "album":{"name":"魔杰座","picUrl":"http://p1.music.126.net/a.jpg"}
        }]}}"#;
        let json: Value = serde_json::from_str(legacy).unwrap();
        let list = parse_search(&json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "123");
        assert_eq!(list[0].artist, "周杰伦");
        assert_eq!(
            list[0].cover_url,
            "https://p1.music.126.net/a.jpg?param=600y600"
        );

        let modern = r#"{"code":200,"result":{"songs":[{
          "id":456,"name":"晴天","dt":269000,
          "ar":[{"name":"周杰伦"}],
          "al":{"name":"叶惠美","picUrl":"https://p2.music.126.net/b.jpg?param=100y100"}
        }]}}"#;
        let json: Value = serde_json::from_str(modern).unwrap();
        let list = parse_search(&json).unwrap();
        assert_eq!(list[0].duration_ms, 269_000);
        assert_eq!(
            list[0].cover_url,
            "https://p2.music.126.net/b.jpg?param=100y100"
        );
    }

    #[test]
    fn empty_result_is_not_an_error() {
        let json: Value = serde_json::from_str(r#"{"code":200,"result":{"songCount":0}}"#).unwrap();
        assert!(parse_search(&json).unwrap().is_empty());
        let blocked: Value = serde_json::from_str(r#"{"code":-460}"#).unwrap();
        assert!(parse_search(&blocked).unwrap_err().is_rate_limited());
    }

    #[test]
    fn lyric_parsing_handles_empty_and_error() {
        let json: Value =
            serde_json::from_str(r#"{"code":200,"lrc":{"lyric":"[00:01.00]hi"}}"#).unwrap();
        assert_eq!(parse_lyric(&json).unwrap().as_deref(), Some("[00:01.00]hi"));
        let empty: Value = serde_json::from_str(r#"{"code":200,"nolyric":true}"#).unwrap();
        assert_eq!(parse_lyric(&empty).unwrap(), None);
        let limited: Value = serde_json::from_str(r#"{"code":429}"#).unwrap();
        assert!(parse_lyric(&limited).unwrap_err().is_rate_limited());
    }
}
