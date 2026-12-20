//! QQ 音乐：移动端搜索（新 `comm` + `req_1` 信封，实测最稳定）失败 / 为空时回退桌面接口；
//! 歌词优先走 `lyric_download.fcg` 的 QRC 逐字节，失败时回退 `fcg_query_lyric_new` 的普通 LRC。

use serde_json::{Map, Value, json};

use super::super::error::MatchError;
use super::super::model::{Candidate, SearchKeyword, Source};
use super::super::transport;
use super::{UA_BROWSER, base64_decode, json_i64, strip_html_tags, unescape_html};

const SEARCH_URL: &str = "https://u6.y.qq.com/cgi-bin/musicu.fcg";
const QRC_URL: &str = "https://c.y.qq.com/qqmusic/fcgi-bin/lyric_download.fcg";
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
///
/// 对齐 BetterLyrics / Lyricify-Lyrics-Helper 的匿名调用格式：
/// - `comm` 只带 ct=11 与协议版本 v，**绝不带 cv**——上游注释明确：ct=11 与 cv 同发会得到
///   空结果 / 2001 风控，这正是「第一次搜索没反应、多点几次又出来」的根因；
/// - 请求节点用完整别名 `模块.方法`，而不是 `req_1`；
/// - 参数补齐官方客户端字段（searchid / nqc_flag / sin / ein / cat / grp 等），降低风控概率。
pub(crate) fn mobile_body(keyword: &str, limit: usize) -> String {
    json!({
        "comm": {
            "ct": "11",
            "v": "20080508",
            "tmeLoginType": "0",
            "tmeLoginMethod": "0"
        },
        format!("{MOBILE_MODULE}.{MOBILE_METHOD}"): {
            "module": MOBILE_MODULE,
            "method": MOBILE_METHOD,
            "param": {
                "query": keyword,
                "highlight": 1,
                "searchid": "",
                "sub_searchid": 0,
                "search_type": 0,
                "nqc_flag": 0,
                "sin": 0,
                "ein": 30,
                "page_num": 1,
                "num_per_page": limit,
                "cat": 2,
                "grp": 1,
                "remoteplace": "",
                "from": "",
                "multi_zhida": 1,
                "sem": 0,
                "related_data": "",
                "ambi_data": ""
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
    // 对齐 BetterLyrics：移动端信封用 form-urlencoded 的 Content-Type（正文仍是 JSON），
    // Referer 指向 c.y.qq.com，比 application/json + y.qq.com 更少触发 2001 风控。
    let headers = [
        ("User-Agent", UA_MOBILE),
        ("Accept", "*/*"),
        ("Content-Type", "application/x-www-form-urlencoded"),
        ("Referer", "https://c.y.qq.com/"),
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
    // QRC 接口要的是数字 musicid，搜索结果里与 songmid 同时返回。
    let numeric_id = song
        .get("id")
        .and_then(json_i64)
        .map(|value| value.to_string())
        .unwrap_or_default();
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
        numeric_id,
    })
}

pub(super) fn lyrics(candidate: &Candidate) -> Result<Option<String>, MatchError> {
    if candidate.id.trim().is_empty() {
        return Ok(None);
    }

    // 逐字优先：QRC 需要数字 musicid；没有 id 或解析失败才退回普通 LRC。
    if !candidate.numeric_id.trim().is_empty() {
        let body = format!(
            "version=15&miniversion=82&lrctype=4&musicid={}",
            transport::urlencode(candidate.numeric_id.trim())
        );
        let headers = [
            ("User-Agent", UA_MOBILE),
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Referer", "https://c.y.qq.com/"),
        ];
        let qrc =
            transport::request_bytes(Source::QQMusic, "POST", QRC_URL, &headers, body.as_bytes())
                .and_then(|bytes| parse_qrc_response(&bytes));
        match qrc {
            Ok(Some(content)) => {
                if let Ok(qrc_text) = crate::word_lyrics::decode_qrc_text(&content) {
                    let lrc = crate::word_lyrics::qrc_to_lrc(&qrc_text);
                    if !lrc.trim().is_empty() {
                        return Ok(Some(lrc));
                    }
                }
            }
            Err(error @ MatchError::RateLimited(_)) => return Err(error),
            Ok(None) | Err(_) => {}
        }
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

/// 从 `lyric_download.fcg` 的 XML / JSON 响应里取 QRC 密文正文。
/// 只认 `content` 节点（原文）；译文 / 罗马音节点不参与播放歌词。
pub(crate) fn parse_qrc_response(bytes: &[u8]) -> Result<Option<String>, MatchError> {
    let text = crate::text::decode(bytes)
        .replace("<!--", "")
        .replace("-->", "");
    let trimmed = text.trim_start();
    if trimmed.starts_with('<') {
        return Ok(extract_xml_content(trimmed, "content"));
    }
    if trimmed.starts_with('{') {
        let json = transport::parse_json(bytes)?;
        for key in ["code", "retcode", "err_code"] {
            if let Some(code) = json.get(key).and_then(json_i64)
                && code != 0
            {
                return Err(code_error(code));
            }
        }
        return Ok(json
            .get("content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string));
    }
    Ok(None)
}

fn extract_xml_content(text: &str, tag: &str) -> Option<String> {
    let open_tag = format!("<{tag}");
    let close_tag = format!("</{tag}>");
    let start = text.find(&open_tag)?;
    let open_end = start + text[start..].find('>')? + 1;
    let close_start = open_end + text[open_end..].find(&close_tag)?;
    let mut content = text[open_end..close_start].trim();
    if let Some(rest) = content.strip_prefix("<![CDATA[")
        && let Some(inner) = rest.strip_suffix("]]>")
    {
        content = inner;
    }
    let content = content.trim();
    (!content.is_empty()).then(|| content.to_string())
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
        let candidate = crate::text::decode(&bytes);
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

    /// 真实网络诊断：遍历各歌词源搜《不凡2024》，打印歌词逐字情况。
    /// `cargo test qq_live_probe -- --ignored --nocapture` 运行，不作为常规测试。
    #[test]
    #[ignore]
    fn qq_live_probe() {
        use crate::net::online::{Query, Source, search_lyrics};
        let query = Query::new("不凡2024", "王铮亮");
        for source in Source::LYRIC_ALL {
            eprintln!("==== 源 {:?} ====", source);
            match search_lyrics(source, &query) {
                Ok(choices) => {
                    if choices.is_empty() {
                        eprintln!("  无候选");
                        continue;
                    }
                    for choice in choices.iter().take(2) {
                        let word_lines = choice.text.lines().filter(|l| l.contains('<')).count();
                        eprintln!(
                            "  {} - {} | 匹配 {}% | 歌词 {} 行 / 逐字 {} 行",
                            choice.title,
                            choice.artist,
                            choice.score,
                            choice.text.lines().count(),
                            word_lines
                        );
                        for line in choice.text.lines().take(2) {
                            eprintln!("    {line}");
                        }
                    }
                }
                Err(reason) => eprintln!("  失败：{reason}"),
            }
        }
    }

    #[test]
    fn mobile_envelope_has_comm_and_full_params() {
        let text = mobile_body("稻香 周杰伦", 12);
        let value: Value = serde_json::from_str(&text).unwrap();
        // 关键：匿名调用绝不能带 cv，否则 ct=11 与 cv 同发会触发空结果 / 2001 风控。
        assert_eq!(value["comm"]["ct"], json!("11"));
        assert!(value["comm"].get("cv").is_none(), "comm 不应带 cv");
        assert_eq!(value["comm"]["v"], json!("20080508"));
        let key = format!("{MOBILE_MODULE}.{MOBILE_METHOD}");
        let request = &value[&key];
        assert_eq!(request["module"], json!(MOBILE_MODULE));
        assert_eq!(request["method"], json!(MOBILE_METHOD));
        assert_eq!(request["param"]["query"], json!("稻香 周杰伦"));
        assert_eq!(request["param"]["num_per_page"], json!(12));
        assert!(
            value.get("req_1").is_none(),
            "请求节点应为完整别名而非 req_1"
        );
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
              "name":"稻香","mid":"003aAYrm3GE0Ac","id":1032937,"interval":223,
              "singer":[{"name":"周杰伦"}],
              "album":{"name":"魔杰座","mid":"002Neh8l0uciQZ"}
            }]}}
          }
        }"#;
        let list = parse_search(body.as_bytes()).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "稻香");
        assert_eq!(list[0].id, "003aAYrm3GE0Ac");
        assert_eq!(list[0].numeric_id, "1032937");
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
    fn qrc_response_extracts_original_lyric() {
        let xml = br#"<?xml version="1.0"?><root><!--
          <content><![CDATA[ABCD1234]]></content>
          <contentts><![CDATA[SHOULD_NOT_USE]]></contentts>
        --></root>"#;
        let content = parse_qrc_response(xml).unwrap().unwrap();
        assert_eq!(content, "ABCD1234");

        let limited = br#"{"code":2001}"#;
        assert!(parse_qrc_response(limited).unwrap_err().is_rate_limited());
        let empty = br#"{"code":0}"#;
        assert_eq!(parse_qrc_response(empty).unwrap(), None);
    }

    /// 手工回归：抓一份真实的 `lyric_download.fcg` 响应后运行
    /// `QQ_QRC_SAMPLE=<路径> cargo test qrc_real_sample -- --ignored`。
    /// 不纳入常规测试，避免网络抓包文件进入仓库。
    #[test]
    #[ignore]
    fn qrc_real_sample_decrypts() {
        let Ok(path) = std::env::var("QQ_QRC_SAMPLE") else {
            return;
        };
        let xml = std::fs::read_to_string(path).expect("读取 QQ 样例失败");
        let content = parse_qrc_response(xml.as_bytes())
            .unwrap()
            .expect("样例没有 content");
        let qrc = crate::word_lyrics::decrypt_qrc(&content).expect("QRC 解密失败");
        assert!(
            qrc.contains("["),
            "解密结果不像歌词：{}",
            &qrc[..qrc.len().min(120)]
        );
        let lrc = crate::word_lyrics::qrc_to_lrc(&qrc);
        assert!(!lrc.trim().is_empty(), "QRC 转 LRC 为空");
        eprintln!("{}", lrc.lines().take(3).collect::<Vec<_>>().join("\n"));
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
