//! QQ 音乐：移动端搜索（新 `comm` + `req_1` 信封，实测最稳定）失败 / 为空时回退桌面接口；
//! 歌词走 `fcg_query_lyric_new`。

use serde_json::{Map, Value, json};

use super::super::error::MatchError;
use super::super::model::{Candidate, SearchKeyword, Source};
use super::super::transport;
use super::{UA_BROWSER, base64_decode, json_i64, strip_html_tags, unescape_html};

const SEARCH_URL: &str = "https://u6.y.qq.com/cgi-bin/musicu.fcg";
const MOBILE_MODULE: &str = "music.search.SearchCgiService";
const MOBILE_METHOD: &str = "DoSearchForQQMusicMobile";
const DESKTOP_METHOD: &str = "DoSearchForQQMusicDesktop";
const UA_MOBILE: &str = "QQMusic 20080508(android)";

fn code_error(code: i64) -> MatchError {
    match code {
        2001 | 1003 | 1004 | 1006 | 3003 | 4001 => {
            MatchError::RateLimited("触发访问频率限制，请稍后再试".to_string())
        }
        other => MatchError::Unavailable(format!("请求失败（代码 {other}）")),
    }
}

/// 移动端搜索请求体（测试也直接用它校验信封结构）。
/// 新版 `comm`（ct=11 / cv=1003006）与 `req_1` 包装在 2001 风控频发时更稳定。
pub(crate) fn mobile_body(keyword: &str, limit: usize) -> String {
    json!({
        "comm": { "ct": 11, "cv": 1003006, "v": 1003006, "uin": "0" },
        "req_1": {
            "module": MOBILE_MODULE,
            "method": MOBILE_METHOD,
            "param": {
                "query": keyword,
                "num_per_page": limit,
                "page_num": 1,
                "search_type": 0
            }
        }
    })
    .to_string()
}

fn desktop_body(keyword: &str) -> String {
    let mut request = Map::new();
    request.insert("module".into(), json!(MOBILE_MODULE));
    request.insert("method".into(), json!(DESKTOP_METHOD));
    let mut param = Map::new();
    param.insert("num_per_page".into(), json!(20));
    param.insert("page_num".into(), json!(1));
    param.insert("query".into(), json!(keyword));
    param.insert("search_type".into(), json!(0));
    request.insert("param".into(), Value::Object(param));
    json!({ "req_1": Value::Object(request) }).to_string()
}

pub(super) fn search(keyword: &SearchKeyword) -> Result<Vec<Candidate>, MatchError> {
    let text = keyword.text();
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let headers = [
        ("User-Agent", UA_MOBILE),
        ("Accept", "*/*"),
        ("Content-Type", "application/json"),
        ("Referer", "https://y.qq.com/"),
    ];
    let body = mobile_body(&text, 20);
    let mobile = transport::request_bytes(
        Source::QQMusic,
        "POST",
        SEARCH_URL,
        &headers,
        body.as_bytes(),
    )
    .and_then(|bytes| parse_search(&bytes));
    let mut mobile_error: Option<MatchError> = None;
    match mobile {
        Ok(list) if !list.is_empty() => return Ok(list),
        Ok(_) => {}
        Err(error @ MatchError::Network(_)) | Err(error @ MatchError::Unavailable(_)) => {
            return Err(error);
        }
        Err(error) => mobile_error = Some(error),
    }
    // 移动接口返回限流 / 空列表时才尝试桌面接口，不重复消耗移动端配额。
    let desktop = desktop_body(&text);
    let headers = [
        ("User-Agent", UA_BROWSER),
        ("Content-Type", "application/json"),
        ("Referer", "https://y.qq.com/"),
    ];
    let fallback = transport::request_bytes(
        Source::QQMusic,
        "POST",
        SEARCH_URL,
        &headers,
        desktop.as_bytes(),
    )
    .and_then(|bytes| parse_search(&bytes));
    match fallback {
        Ok(list) if !list.is_empty() => Ok(list),
        Ok(_) => match mobile_error {
            Some(error) => Err(error),
            None => Ok(Vec::new()),
        },
        Err(error) => Err(mobile_error.unwrap_or(error)),
    }
}

/// 解析搜索响应：检查顶层 / 请求节点 / data 三层业务码，空结果只是 `Ok(vec![])`。
pub(crate) fn parse_search(bytes: &[u8]) -> Result<Vec<Candidate>, MatchError> {
    let json = transport::parse_json(bytes)?;
    if let Some(code) = json.get("code").and_then(json_i64)
        && code != 0
    {
        return Err(code_error(code));
    }
    let node = [
        "req_1",
        "Req_1",
        "Req_0",
        &format!("{MOBILE_MODULE}.{MOBILE_METHOD}"),
        &format!("{MOBILE_MODULE}.{DESKTOP_METHOD}"),
    ]
    .iter()
    .find_map(|key| json.get(*key))
    .ok_or_else(|| MatchError::InvalidResponse("缺少搜索结果节点".to_string()))?;
    if let Some(code) = node.get("code").and_then(json_i64)
        && code != 0
    {
        return Err(code_error(code));
    }
    let Some(data) = node.get("data") else {
        return Ok(Vec::new());
    };
    if let Some(code) = data.get("code").and_then(json_i64)
        && code != 0
    {
        return Err(code_error(code));
    }
    let Some(body) = data.get("body") else {
        return Ok(Vec::new());
    };
    let songs = body
        .get("item_song")
        .or_else(|| body.get("song").and_then(|song| song.get("list")))
        .or_else(|| body.get("list"))
        .and_then(Value::as_array);
    let Some(songs) = songs else {
        return Ok(Vec::new());
    };
    let mut list = Vec::new();
    for song in songs {
        if let Some(candidate) = parse_song(song) {
            list.push(candidate);
            if let Some(group) = song.get("grp").and_then(Value::as_array) {
                for item in group {
                    if let Some(candidate) = parse_song(item) {
                        list.push(candidate);
                    }
                }
            }
        }
    }
    Ok(list)
}

fn parse_song(song: &Value) -> Option<Candidate> {
    let id = song
        .get("mid")
        .or_else(|| song.get("songmid"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    let title = strip_html_tags(
        song.get("name")
            .or_else(|| song.get("title"))
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    if id.is_empty() || title.is_empty() {
        return None;
    }
    let artists: Vec<String> = match song.get("singer") {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.get("name").and_then(Value::as_str))
            .map(strip_html_tags)
            .filter(|name| !name.is_empty())
            .collect(),
        Some(Value::String(text)) => super::super::model::split_artists(&strip_html_tags(text))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    };
    let album = song.get("album");
    let album_mid = album
        .and_then(|value| value.get("mid"))
        .and_then(Value::as_str)
        .or_else(|| song.get("albummid").and_then(Value::as_str))
        .unwrap_or_default()
        .trim()
        .to_string();
    let album_name = album
        .and_then(|value| value.get("name"))
        .and_then(Value::as_str)
        .or_else(|| song.get("albumname").and_then(Value::as_str))
        .unwrap_or_default()
        .trim()
        .to_string();
    let raw_duration = song
        .get("interval")
        .or_else(|| song.get("duration"))
        .and_then(json_i64)
        .unwrap_or(0)
        .max(0) as u32;
    let duration_ms = if raw_duration == 0 {
        0
    } else if raw_duration < 36_000 {
        raw_duration.saturating_mul(1000)
    } else {
        raw_duration
    };
    let cover_url = if album_mid.is_empty() {
        String::new()
    } else {
        format!("https://y.qq.com/music/photo_new/T002R500x500M000{album_mid}.jpg")
    };
    Some(Candidate {
        title,
        artist: artists.join(" / "),
        artists,
        album: album_name,
        duration_ms,
        cover_url,
        id,
    })
}

pub(super) fn lyrics(candidate: &Candidate) -> Result<Option<String>, MatchError> {
    if candidate.id.trim().is_empty() {
        return Ok(None);
    }
    let url = format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=1&platform=yqq",
        transport::urlencode(&candidate.id)
    );
    let headers = [
        ("User-Agent", "QQMusic 20080508(android)"),
        ("Referer", "https://c.y.qq.com/"),
    ];
    let bytes = transport::request_bytes(Source::QQMusic, "GET", &url, &headers, &[])?;
    parse_lyric(&bytes)
}

pub(crate) fn parse_lyric(bytes: &[u8]) -> Result<Option<String>, MatchError> {
    let json = transport::parse_json(bytes)?;
    for key in ["code", "retcode", "err_code"] {
        if let Some(code) = json.get(key).and_then(json_i64)
            && code != 0
        {
            return Err(code_error(code));
        }
    }
    let text = json
        .get("lyric")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if text.is_empty() {
        return Ok(None);
    }
    // nobase64=1 时直接是 LRC；个别网关仍返回 base64。
    let decoded = if text.contains('[') {
        unescape_html(text)
    } else if let Some(bytes) = base64_decode(text) {
        let candidate = String::from_utf8_lossy(&bytes).into_owned();
        if candidate.contains('[') || !candidate.trim().is_empty() {
            candidate
        } else {
            unescape_html(text)
        }
    } else {
        unescape_html(text)
    };
    let decoded = decoded.trim().to_string();
    if decoded.is_empty() {
        Ok(None)
    } else {
        Ok(Some(decoded))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mobile_envelope_has_comm_and_full_params() {
        let text = mobile_body("稻香 周杰伦", 12);
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["comm"]["ct"], json!(11));
        assert_eq!(value["comm"]["cv"], json!(1003006));
        let request = &value["req_1"];
        assert_eq!(request["module"], json!(MOBILE_MODULE));
        assert_eq!(request["method"], json!(MOBILE_METHOD));
        assert_eq!(request["param"]["query"], json!("稻香 周杰伦"));
        assert_eq!(request["param"]["num_per_page"], json!(12));
    }

    #[test]
    fn nested_business_codes_are_classified() {
        let nested = r#"{"code":0,"req_1":{"code":2001,"data":{"code":0}}}"#;
        let err = parse_search(nested.as_bytes()).unwrap_err();
        assert!(err.is_rate_limited(), "{err:?}");

        let inner = r#"{"code":0,"req_1":{"code":0,"data":{"code":1004}}}"#;
        assert!(
            parse_search(inner.as_bytes())
                .unwrap_err()
                .is_rate_limited()
        );

        let other = r#"{"code":0,"req_1":{"code":1234,"data":{"code":0}}}"#;
        assert!(matches!(
            parse_search(other.as_bytes()).unwrap_err(),
            MatchError::Unavailable(_)
        ));
    }

    #[test]
    fn parses_mobile_song_shape() {
        let body = r#"{
          "code":0,
          "music.search.SearchCgiService.DoSearchForQQMusicMobile":{
            "code":0,
            "data":{"code":0,"body":{"item_song":[{
              "name":"稻香","mid":"003aAYrm3GE0Ac","interval":223,
              "singer":[{"name":"周杰伦"}],
              "album":{"name":"魔杰座","mid":"002Neh8l0uciQZ"}
            }]}}
          }
        }"#;
        let list = parse_search(body.as_bytes()).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "稻香");
        assert_eq!(list[0].id, "003aAYrm3GE0Ac");
        assert_eq!(list[0].duration_ms, 223_000);
        assert!(list[0].cover_url.contains("002Neh8l0uciQZ"));
    }

    #[test]
    fn parses_desktop_song_list_and_empty_is_not_error() {
        let body = r#"{"code":0,"req_1":{"code":0,"data":{"code":0,"body":{"song":{"list":[{
          "name":"晴天","mid":"003OUlho2HcRHC","interval":269,
          "singer":[{"name":"周杰伦"}],"album":{"name":"叶惠美","mid":"000MkMU9"}
        }]}}}}}"#;
        let list = parse_search(body.as_bytes()).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "晴天");

        let empty = r#"{"code":0,"req_1":{"code":0,"data":{"code":0,"body":{}}}}"#;
        assert!(parse_search(empty.as_bytes()).unwrap().is_empty());
    }

    #[test]
    fn lyric_plain_base64_and_business_error() {
        let plain = r#"{"retcode":0,"code":0,"lyric":"[00:01.00]稻香&amp;晴天"}"#;
        assert_eq!(
            parse_lyric(plain.as_bytes()).unwrap().as_deref(),
            Some("[00:01.00]稻香&晴天")
        );
        let encoded = r#"{"code":0,"lyric":"WzAwOjAxLjAwXWhp"}"#;
        assert_eq!(
            parse_lyric(encoded.as_bytes()).unwrap().as_deref(),
            Some("[00:01.00]hi")
        );
        let limited = r#"{"code":2001,"lyric":""}"#;
        assert!(
            parse_lyric(limited.as_bytes())
                .unwrap_err()
                .is_rate_limited()
        );
        let empty = r#"{"code":0,"lyric":""}"#;
        assert_eq!(parse_lyric(empty.as_bytes()).unwrap(), None);
    }
}
