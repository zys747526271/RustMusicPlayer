//! 核心领域层：曲库扫描与导入、歌词解析、排序、随机、配置与本地存储。
//!
//! 该层不依赖任何 UI / 网络代码，可独立测试与复用。

pub(crate) mod album_art;
pub(crate) mod cache;
pub(crate) mod cache_layout;
pub(crate) mod cache_store;
pub(crate) mod config;
pub(crate) mod greeting;
pub(crate) mod heat;
pub(crate) mod keymap;
pub(crate) mod library;
pub(crate) mod lyric_effect;
pub(crate) mod lyric_style;
pub(crate) mod lyrics;
pub(crate) mod marquee;
pub(crate) mod paging;
pub(crate) mod paths;
pub(crate) mod persist;
pub(crate) mod recommend;
pub(crate) mod search;
pub(crate) mod shuffle;
pub(crate) mod sort;
pub(crate) mod stats;
pub(crate) mod store;
pub(crate) mod text;
pub(crate) mod word_lyrics;
