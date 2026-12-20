//! 媒体与资产层：音频引擎、音效链、封面缓存、标签嵌入与 MD5 去重。
//!
//! 只处理「文件与字节」，不涉及窗口与网络；在线匹配得到的资产由应用层写回此处。

pub(crate) mod analysis;
pub(crate) mod apo;
pub(crate) mod artifacts;
pub(crate) mod audio;
pub(crate) mod cover;
pub(crate) mod dsp;
pub(crate) mod effects;
pub(crate) mod embed;
pub(crate) mod fx_engine;
pub(crate) mod md5;
pub(crate) mod opus_source;
pub(crate) mod search_cache;
pub(crate) mod smtc;
