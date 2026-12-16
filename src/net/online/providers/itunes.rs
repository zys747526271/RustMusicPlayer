//! iTunes Search API：封面与曲目信息（不提供歌词）。

use serde_json::Value;

use super::super::error::MatchError;
use super::super::model::{Candidate, SearchKeyword, Source, split_artists};
use super::super::transport;
use super::{UA_APP, json_i64, upgrade_cover_url};

fn has_cjk(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{4E00}'..='\u{9FFF}').contains(&ch))
}

/// iTunes Search 的中国大陆区（`country=CN`）音乐目录基本为空，中文歌会直接返回 0 条；
/// 港台区覆盖完整。中文查询按 台湾 → 香港 → 美国 依次回退，英文查询直接用美国区。
fn regions(text: &str) -> &'static [&'static str] {
    if has_cjk(text) {
        &["TW", "HK", "US"]
    } else {
        &["US"]
    }
}

pub(super) fn search(keyword: &SearchKeyword) -> Result<Vec<Candidate>, MatchError> {
    let text = keyword.text();
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    for region in regions(&text) {
        let url = format!(
            "https://itunes.apple.com/search?term={}&entity=song&limit=20&country={region}",
            transport::urlencode(&text)
        );
        let json = transport::get_json(Source::ITunes, &url, &[("User-Agent", UA_APP)])?;
        let list = parse_search(&json)?;
        if !list.is_empty() {
            return Ok(list);
        }
    }
    Ok(Vec::new())
}

pub(crate) fn parse_search(json: &Value) -> Result<Vec<Candidate>, MatchError> {
    let Some(results) = json.get("results").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for item in results {
        let title = item
            .get("trackName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let artist_raw = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let artists = split_artists(&artist_raw);
        let album = item
            .get("collectionName")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let cover_url = item
            .get("artworkUrl100")
            .and_then(Value::as_str)
            .map(|url| upgrade_cover_url(url, "100x100bb", "600x600bb"))
            .unwrap_or_default();
        let id = item
            .get("trackId")
            .and_then(json_i64)
            .map(|value| value.to_string())
            .unwrap_or_default();
        out.push(Candidate {
            title,
            artist: artists.join(" / "),
            artists,
            album,
            duration_ms: item
                .get("trackTimeMillis")
                .and_then(json_i64)
                .unwrap_or(0)
                .max(0) as u32,
            cover_url,
            id,
            numeric_id: String::new(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_itunes_results() {
        let json: Value = serde_json::from_str(
            r#"{"resultCount":1,"results":[{
              "trackId":99,"trackName":"稻香","artistName":"周杰伦","collectionName":"魔杰座",
              "trackTimeMillis":223000,
              "artworkUrl100":"https://is1-ssl.mzstatic.com/image/100x100bb.jpg"
            }]}"#,
        )
        .unwrap();
        let list = parse_search(&json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "99");
        assert_eq!(list[0].album, "魔杰座");
        assert_eq!(list[0].duration_ms, 223_000);
        assert_eq!(
            list[0].cover_url,
            "https://is1-ssl.mzstatic.com/image/600x600bb.jpg"
        );
    }

    #[test]
    fn zero_result_is_empty_not_error() {
        let json: Value = serde_json::from_str(r#"{"resultCount":0}"#).unwrap();
        assert!(parse_search(&json).unwrap().is_empty());
        assert!(has_cjk("周杰伦"));
        assert!(!has_cjk("Jay Chou"));
        assert_eq!(regions("周杰伦"), &["TW", "HK", "US"]);
        assert_eq!(regions("Shape of You"), &["US"]);
    }
}
