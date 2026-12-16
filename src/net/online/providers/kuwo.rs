//! 酷我音乐：搜索接口返回 JS 风格对象字面量（单引号字符串、可能带双重转义的 `\u0026`），
//! 这里用极简解析器转成 `serde_json::Value`；封面取 `web_albumpic_short`（升级到 500 尺寸）；
//! 歌词走 `m.kuwo.cn/newh5/singles/songinfoandlrc`。

use serde_json::{Map, Number, Value};

use super::super::error::MatchError;
use super::super::model::{Candidate, SearchKeyword, Source, split_artists};
use super::super::transport;
use super::{UA_BROWSER, json_i64, strip_html_tags};

const SEARCH_URL: &str = "https://search.kuwo.cn/r.s?client=kt&all={}&pn=0&rn=20&uid=0&ver=kwplayer_ar_9.2.2.1&vipver=1&show_copyright_off=1&newver=1&ft=music&cluster=0&strategy=2012&encoding=utf8&rformat=json";

fn search_headers() -> [(&'static str, &'static str); 2] {
    [
        ("User-Agent", UA_BROWSER),
        ("Referer", "https://www.kuwo.cn/"),
    ]
}

fn lyric_headers() -> [(&'static str, &'static str); 2] {
    [
        ("User-Agent", UA_BROWSER),
        ("Referer", "https://m.kuwo.cn/"),
    ]
}

pub(super) fn search(keyword: &SearchKeyword) -> Result<Vec<Candidate>, MatchError> {
    let text = keyword.text();
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let url = SEARCH_URL.replace("{}", &transport::urlencode(&text));
    let bytes = transport::request_bytes(Source::Kuwo, "GET", &url, &search_headers(), &[])?;
    let body = String::from_utf8_lossy(&bytes);
    parse_search(&body)
}

pub(crate) fn parse_search(text: &str) -> Result<Vec<Candidate>, MatchError> {
    let json = parse_js_value(text)?;
    let Some(list) = json.get("abslist").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in list {
        let title = clean_kuwo_text(
            item.get("SONGNAME")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        if title.is_empty() {
            continue;
        }
        let artist_raw = clean_kuwo_text(
            item.get("ARTIST")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let artists = split_artists(&artist_raw);
        let album = clean_kuwo_text(
            item.get("ALBUM")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        );
        let seconds = item.get("DURATION").and_then(json_i64).unwrap_or(0).max(0) as u32;
        let duration_ms = seconds.saturating_mul(1000);
        let id = kuwo_id(item);
        if id.is_empty() {
            continue;
        }
        let cover_path = item
            .get("web_albumpic_short")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let cover_url = if cover_path.is_empty() {
            String::new()
        } else {
            let large = cover_path
                .strip_prefix("120/")
                .map(|rest| format!("500/{rest}"))
                .unwrap_or_else(|| cover_path.to_string());
            format!("https://img4.kuwo.cn/star/albumcover/{large}")
        };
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

fn kuwo_id(item: &Value) -> String {
    if let Some(value) = item.get("DC_TARGETID") {
        match value {
            Value::String(text) if !text.trim().is_empty() => return text.trim().to_string(),
            Value::Number(number) => return number.to_string(),
            _ => {}
        }
    }
    item.get("MUSICRID")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .strip_prefix("MUSIC_")
        .unwrap_or_default()
        .to_string()
}

/// 解码接口里残留的 `\uXXXX`（含被双重转义的 `\\u0026`）再剥 HTML 标签与实体。
pub(crate) fn clean_kuwo_text(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut text = String::with_capacity(raw.len());
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '\\' {
            let mut end = index;
            while end < chars.len() && chars[end] == '\\' {
                end += 1;
            }
            if end + 4 < chars.len()
                && chars[end] == 'u'
                && chars[end + 1..end + 5]
                    .iter()
                    .all(|ch| ch.is_ascii_hexdigit())
            {
                let hex: String = chars[end + 1..end + 5].iter().collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    text.push(ch);
                    index = end + 5;
                    continue;
                }
            }
        }
        text.push(chars[index]);
        index += 1;
    }
    strip_html_tags(&text)
}

pub(super) fn lyrics(candidate: &Candidate) -> Result<Option<String>, MatchError> {
    let id = candidate.id.trim();
    if id.is_empty() || !id.chars().all(|ch| ch.is_ascii_digit()) {
        return Ok(None);
    }
    let url = format!("https://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={id}");
    let json = transport::get_json(Source::Kuwo, &url, &lyric_headers())?;
    Ok(parse_lyrics(&json))
}

pub(crate) fn parse_lyrics(json: &Value) -> Option<String> {
    let rows = json
        .get("data")
        .and_then(|data| data.get("lrclist"))
        .and_then(Value::as_array)?;
    let mut lines: Vec<(f64, String)> = Vec::new();
    for row in rows {
        let line = row
            .get("lineLyric")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if line.is_empty() {
            continue;
        }
        let seconds = match row.get("time") {
            Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
            Some(Value::String(text)) => text.trim().parse::<f64>().unwrap_or(0.0),
            _ => 0.0,
        };
        lines.push((seconds.max(0.0), line));
    }
    if lines.is_empty() {
        return None;
    }
    lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out = String::new();
    for (seconds, line) in lines {
        let centis = (seconds * 100.0).round() as u64;
        let mins = centis / 6000;
        let secs = (centis % 6000) / 100;
        let cs = centis % 100;
        out.push_str(&format!("[{mins:02}:{secs:02}.{cs:02}]{line}\n"));
    }
    Some(out.trim_end().to_string())
}

// ---------------------------------------------------------------- 极简 JS 字面量解析

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

fn parse_js_value(text: &str) -> Result<Value, MatchError> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
    };
    parser.skip_ws();
    parser
        .value()
        .map_err(|reason| MatchError::InvalidResponse(format!("酷我响应解析失败：{reason}")))
}

impl Parser {
    fn skip_ws(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn value(&mut self) -> Result<Value, String> {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.object(),
            Some('[') => self.array(),
            Some('\'') | Some('"') => self.string().map(Value::String),
            Some('-') | Some('0'..='9') => self.number(),
            Some(_) => self.ident(),
            None => Err("响应提前结束".to_string()),
        }
    }

    fn object(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut map = Map::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                Some('\'') | Some('"') => {
                    let key = self.string()?;
                    self.skip_ws();
                    if self.peek() != Some(':') {
                        return Err(format!("对象缺少冒号（位置 {}）", self.pos));
                    }
                    self.pos += 1;
                    let value = self.value()?;
                    map.insert(key, value);
                }
                Some(_) => {
                    let key = self.ident_text()?;
                    self.skip_ws();
                    if self.peek() != Some(':') {
                        return Err(format!("对象缺少冒号（位置 {}）", self.pos));
                    }
                    self.pos += 1;
                    let value = self.value()?;
                    map.insert(key, value);
                }
                None => return Err("对象未闭合".to_string()),
            }
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some('}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => return Err(format!("对象分隔符无效（位置 {}）", self.pos)),
            }
        }
    }

    fn array(&mut self) -> Result<Value, String> {
        self.pos += 1;
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            match self.peek() {
                Some(']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                None => return Err("数组未闭合".to_string()),
                _ => {}
            }
            items.push(self.value()?);
            self.skip_ws();
            match self.peek() {
                Some(',') => self.pos += 1,
                Some(']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(format!("数组分隔符无效（位置 {}）", self.pos)),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        let quote = self.peek().ok_or_else(|| "字符串缺少引号".to_string())?;
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(ch) = self.peek() else {
                return Err("字符串未闭合".to_string());
            };
            self.pos += 1;
            if ch == quote {
                return Ok(out);
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            let Some(escape) = self.peek() else {
                return Err("转义序列不完整".to_string());
            };
            self.pos += 1;
            match escape {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{0008}'),
                'f' => out.push('\u{000C}'),
                'u' => {
                    let code = self.hex4()?;
                    if (0xD800..=0xDBFF).contains(&code) {
                        // 代理对：后面应跟 \uXXXX
                        let look = self.pos;
                        if self.chars.get(look) == Some(&'\\')
                            && self.chars.get(look + 1) == Some(&'u')
                        {
                            self.pos += 2;
                            let low = self.hex4()?;
                            let combined =
                                0x10000 + ((code - 0xD800) << 10) + (low.wrapping_sub(0xDC00));
                            out.push(char::from_u32(combined).unwrap_or('\u{FFFD}'));
                        } else {
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                    } else {
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                }
                other => out.push(other),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        if self.pos + 4 > self.chars.len() {
            return Err("\\u 转义不完整".to_string());
        }
        let hex: String = self.chars[self.pos..self.pos + 4].iter().collect();
        let value = u32::from_str_radix(&hex, 16).map_err(|_| "\\u 转义无效".to_string())?;
        self.pos += 4;
        Ok(value)
    }

    fn number(&mut self) -> Result<Value, String> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() || matches!(ch, '.' | 'e' | 'E' | '+' | '-') {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        if let Ok(integer) = text.parse::<i64>() {
            return Ok(Value::Number(Number::from(integer)));
        }
        text.parse::<f64>()
            .ok()
            .and_then(Number::from_f64)
            .map(Value::Number)
            .ok_or_else(|| format!("数字无效：{text}"))
    }

    fn ident_text(&mut self) -> Result<String, String> {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_alphanumeric() || matches!(ch, '_' | '$') {
                self.pos += 1;
            } else {
                break;
            }
        }
        if start == self.pos {
            return Err(format!("无法识别的字符（位置 {}）", self.pos));
        }
        Ok(self.chars[start..self.pos].iter().collect())
    }

    fn ident(&mut self) -> Result<Value, String> {
        let text = self.ident_text()?;
        match text.as_str() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            "null" | "undefined" => Ok(Value::Null),
            other => Err(format!("无法识别的字面量：{other}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_js_literal_search_results() {
        let body = r#"{'ARTISTPIC':'','HIT':'6422','abslist':[
            {'SONGNAME':'稻香','ARTIST':'周杰伦','ALBUM':'魔杰座','DURATION':'223',
             'DC_TARGETID':'440613','MUSICRID':'MUSIC_440613',
             'web_albumpic_short':'120/s4s0/93/1794217775.jpg'},
            {'SONGNAME':'山河为誓&nbsp;(《大理寺日志》第三季动画收官曲\\\\u0026片尾曲)',
             'ARTIST':'邓川\\\\u0026某人','ALBUM':'山河为誓','DURATION':'256',
             'DC_TARGETID':'674680700','web_albumpic_short':''}
        ],'TOTAL':'2','SHOW':1,'flag':true,'none':null}"#;
        let list = parse_search(body).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].title, "稻香");
        assert_eq!(list[0].artist, "周杰伦");
        assert_eq!(list[0].album, "魔杰座");
        assert_eq!(list[0].duration_ms, 223_000);
        assert_eq!(list[0].id, "440613");
        assert_eq!(
            list[0].cover_url,
            "https://img4.kuwo.cn/star/albumcover/500/s4s0/93/1794217775.jpg"
        );
        assert_eq!(
            list[1].title,
            "山河为誓 (《大理寺日志》第三季动画收官曲&片尾曲)"
        );
        assert_eq!(
            list[1].artists,
            vec!["邓川".to_string(), "某人".to_string()]
        );
        assert!(list[1].cover_url.is_empty());
    }

    #[test]
    fn empty_or_invalid_body_is_handled() {
        assert!(parse_search("").is_err());
        assert!(parse_search("not a js object").is_err());
        assert!(parse_search("{'abslist':[]}").unwrap().is_empty());
    }

    #[test]
    fn parses_lyric_list_to_lrc() {
        let json: Value = serde_json::from_str(
            r#"{"data":{"lrclist":[
              {"lineLyric":"第二句","time":"7.73"},
              {"lineLyric":"第一句","time":"1.5"},
              {"lineLyric":"","time":"9.0"}
            ]}}"#,
        )
        .unwrap();
        assert_eq!(
            parse_lyrics(&json).as_deref(),
            Some("[00:01.50]第一句\n[00:07.73]第二句")
        );
        let empty: Value = serde_json::from_str(r#"{"data":{"lrclist":[]}}"#).unwrap();
        assert_eq!(parse_lyrics(&empty), None);
    }
}
