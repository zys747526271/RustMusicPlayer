//! 在线匹配：多来源曲目信息 / 封面 / 歌词的统一入口。
//!
//! 分层：
//! - `model`    纯模型：来源、查询词、候选、归一化与多维评分；
//! - `providers` 各平台 HTTP 适配器（QQ / 网易云 / 酷狗 / 酷我 / iTunes / lrclib）；
//! - `transport` 按来源拆分的最小间隔节流与 HTTP 错误分类（不锁死来源，限流可立即重试）；
//! - `cache`    持久歌词缓存与人工搜索映射（`data/match_cache.toml`）；
//! - `engine`   自动匹配与匹配窗口查询的编排（可注入假 Provider 做单测）。
//!
//! 界面层只需要依赖本文件导出的简单函数与数据类型。

mod cache;
mod engine;
mod error;
mod model;
mod providers;
mod transport;

pub use engine::{LyricChoice, Outcome, TrackInfo, Wants};
pub use model::{Query, Source};

/// 自动匹配：使用全部默认来源（曲目信息 / 封面按优先级逐源尝试，歌词复用搜索候选）。
pub fn match_track(query: &Query, wants: Wants) -> Outcome {
    let providers = providers::RealProviders;
    let plan = engine::MatchPlan {
        info_sources: &Source::ALL,
        lyric_sources: &Source::LYRIC_ALL,
    };
    engine::run_match(&providers, cache::global(), query, wants, &plan)
}

/// 指定来源自动匹配（整库匹配 / 单曲指定源）：
/// - 来源提供曲目信息时，信息与封面只查该来源；
/// - 来源提供歌词时，歌词只查该来源，否则按默认歌词来源链补齐；
/// - 纯歌词来源（lrclib）不会覆盖曲目信息与封面。
pub fn match_track_with_source(source: Source, query: &Query, wants: Wants) -> Outcome {
    let providers = providers::RealProviders;
    let info_sources: Vec<Source> = if source.supports_info() {
        vec![source]
    } else {
        Vec::new()
    };
    let lyric_sources: Vec<Source> = if source.provides_lyrics() {
        vec![source]
    } else {
        Source::LYRIC_ALL.to_vec()
    };
    let effective = Wants {
        cover: wants.cover && source.supports_info(),
        lyric: wants.lyric,
        info: wants.info && source.supports_info(),
    };
    let plan = engine::MatchPlan {
        info_sources: &info_sources,
        lyric_sources: &lyric_sources,
    };
    engine::run_match(&providers, cache::global(), query, effective, &plan)
}

/// 匹配窗口：指定来源的曲目信息候选（按匹配度降序）。
pub fn search_candidates(source: Source, query: &Query) -> Result<Vec<TrackInfo>, String> {
    engine::search_info(&providers::RealProviders, query, source)
}

/// 匹配窗口：指定来源的歌词候选。
pub fn search_lyrics(source: Source, query: &Query) -> Result<Vec<LyricChoice>, String> {
    engine::search_lyrics(&providers::RealProviders, query, source)
}

/// 下载封面图片字节。
pub fn fetch_cover(url: &str) -> Result<Vec<u8>, String> {
    providers::fetch_cover(url).map_err(|error| error.message())
}

/// 记住人工确认的曲目信息与来源；下次自动匹配按修正后的信息搜索并优先用该来源。
pub fn remember_mapping(query: &Query, title: &str, artist: &str, album: &str, source: Source) {
    cache::global().remember_mapping(query, title, artist, album, source);
}

/// 记住人工确认的歌词（下次同曲自动匹配直接命中缓存）。
pub fn remember_lyric(
    query: &Query,
    source: Source,
    title: &str,
    artist: &str,
    album: &str,
    score: u8,
    text: &str,
) {
    cache::global().put_lyric(query, source, title, artist, album, score, text);
}

/// 标记纯音乐：之后自动匹配直接跳过。
pub fn mark_pure_music(query: &Query) {
    cache::global().mark_pure_music(query);
}

/// 清除当前曲目的人工映射记忆。
pub fn forget(query: &Query) {
    cache::global().forget(query);
}

/// 缓存统计：(歌词条数, 人工映射条数)。
pub fn cache_summary() -> (usize, usize) {
    cache::global().summary()
}

/// 清空匹配缓存与人工映射。
pub fn clear_cache() {
    cache::global().clear();
}

#[cfg(test)]
mod live_probe {
    use super::*;

    #[test]
    #[ignore]
    fn probe_live_sources() {
        let cases: Vec<(String, String)> = std::env::var("PROBE_SONG")
            .ok()
            .map(|text| {
                let mut parts = text.splitn(2, '|');
                vec![(
                    parts.next().unwrap_or_default().to_string(),
                    parts.next().unwrap_or_default().to_string(),
                )]
            })
            .unwrap_or_else(|| {
                vec![
                    ("可以了".to_string(), "陈奕迅".to_string()),
                    ("对你说".to_string(), "Li敖".to_string()),
                ]
            });
        for (title, artist) in &cases {
            let query = Query::new(title.clone(), artist.clone());
            println!("=== {title} - {artist}");
            for source in Source::ALL {
                match search_candidates(source, &query) {
                    Ok(list) => {
                        println!("  [{}] {} 条", source.label(), list.len());
                        for item in list.iter().take(3) {
                            println!(
                                "    {} | {} | {} | {}% | url={}",
                                item.title, item.artist, item.album, item.score, item.cover_url
                            );
                            if !item.cover_url.is_empty() {
                                match providers::fetch_cover(&item.cover_url) {
                                    Ok(bytes) => println!("      cover ok {} bytes", bytes.len()),
                                    Err(error) => println!("      cover ERR {error:?}"),
                                }
                            }
                        }
                    }
                    Err(error) => println!("  [{}] ERR {}", source.label(), error),
                }
            }
        }
    }
}
