//! 各来源的请求节流与 JSON 解析工具。
//!
//! 设计要点：
//! - 节流锁按来源拆分，等待只影响同一来源的请求，不再用一把全局锁把所有网络 I/O 串死；
//! - 同一来源只保持最小发送间隔，**不再有整源冷却锁死**：限流 / 风控只把本次错误返回给
//!   调用方，用户可以立刻重试，不会出现「冷却中，请在 87 秒后重试」；
//! - 图片封面不走来源节流，避免封面 CDN 403 把搜索接口一起拖慢。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::error::MatchError;
use super::model::Source;
use crate::net::http::{self, HttpError};

#[derive(Default)]
struct Slot {
    next_allowed: Option<Instant>,
}

static SLOTS: OnceLock<Mutex<HashMap<Source, Arc<Mutex<Slot>>>>> = OnceLock::new();

fn slots() -> &'static Mutex<HashMap<Source, Arc<Mutex<Slot>>>> {
    SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn slot(source: Source) -> Arc<Mutex<Slot>> {
    let mut guard = slots().lock().unwrap_or_else(|error| error.into_inner());
    guard
        .entry(source)
        .or_insert_with(|| Arc::new(Mutex::new(Slot::default())))
        .clone()
}

fn min_gap(source: Source) -> Duration {
    match source {
        Source::QQMusic => Duration::from_millis(1_500),
        Source::Netease | Source::Kugou | Source::Kuwo => Duration::from_millis(750),
        Source::ITunes | Source::Lrclib => Duration::from_millis(350),
    }
}

/// 在来源节流保护下执行一次网络请求。
///
/// 同一来源的请求按最小间隔排程；**锁只在读写排程时间时短暂持有，网络请求与等待都在锁外**：
/// 界面每帧绘制不会被慢请求 / 超时卡住。
/// 限流错误直接返回调用方，不锁死来源，可立即重试。
pub(crate) fn call<T>(
    source: Source,
    action: impl FnOnce() -> Result<T, MatchError>,
) -> Result<T, MatchError> {
    let slot = slot(source);
    let now = Instant::now();
    let wait = {
        let mut guard = slot.lock().unwrap_or_else(|error| error.into_inner());
        // 预约本次发送时刻：下一请求至少间隔 min_gap，且不与已预约的请求撞车。
        let scheduled = guard.next_allowed.filter(|next| *next > now).unwrap_or(now);
        guard.next_allowed = Some(scheduled + min_gap(source));
        scheduled.saturating_duration_since(now)
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
    action()
}

/// 把 HTTP 层错误翻译成匹配错误：区分限流、不存在与服务不可用。
pub(crate) fn classify_http(error: HttpError) -> MatchError {
    match error {
        HttpError::Status(404) => MatchError::NotFound,
        HttpError::Status(429) => {
            MatchError::RateLimited("触发访问频率限制，请稍后再试".to_string())
        }
        HttpError::Status(403) => {
            MatchError::RateLimited("请求被服务器拒绝（可能触发风控），请稍后再试".to_string())
        }
        HttpError::Status(code) if (400..500).contains(&code) => {
            MatchError::Unavailable(format!("HTTP {code}：请求被服务器拒绝"))
        }
        HttpError::Status(code) if (500..600).contains(&code) => {
            MatchError::Unavailable(format!("HTTP {code}：服务器暂时不可用"))
        }
        HttpError::Status(code) => MatchError::Unavailable(format!("HTTP {code}")),
        HttpError::Network(message) | HttpError::Timeout(message) => MatchError::Network(message),
    }
}

/// 在来源节流保护下发一次 HTTP 请求并返回原始字节。
pub(crate) fn request_bytes(
    source: Source,
    verb: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<Vec<u8>, MatchError> {
    call(source, || {
        http::request(verb, url, headers, body).map_err(classify_http)
    })
}

/// 发送 GET 并解析 JSON。
pub(crate) fn get_json(
    source: Source,
    url: &str,
    headers: &[(&str, &str)],
) -> Result<Value, MatchError> {
    let bytes = request_bytes(source, "GET", url, headers, &[])?;
    parse_json(&bytes)
}

/// 解析 JSON（兼容 JSONP 回调包裹：截取首尾花括号）。
pub(crate) fn parse_json(bytes: &[u8]) -> Result<Value, MatchError> {
    // 国内接口偶尔返回 GBK；先走统一编码嗅探，合法 UTF-8 不受影响。
    let text = crate::text::decode(bytes);
    let start = text
        .find('{')
        .or_else(|| text.find('['))
        .ok_or_else(|| MatchError::InvalidResponse("响应不是 JSON".to_string()))?;
    let end = text
        .rfind('}')
        .or_else(|| text.rfind(']'))
        .ok_or_else(|| MatchError::InvalidResponse("响应不是 JSON".to_string()))?;
    if end < start {
        return Err(MatchError::InvalidResponse("响应不是 JSON".to_string()));
    }
    serde_json::from_str(&text[start..=end])
        .map_err(|reason| MatchError::InvalidResponse(format!("解析响应失败：{reason}")))
}

pub(crate) fn urlencode(input: &str) -> String {
    http::urlencode(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classify(error: HttpError) -> MatchError {
        classify_http(error)
    }

    #[test]
    fn http_errors_are_classified_by_type() {
        assert_eq!(classify(HttpError::Status(404)), MatchError::NotFound);
        assert!(matches!(
            classify(HttpError::Status(429)),
            MatchError::RateLimited(_)
        ));
        assert!(matches!(
            classify(HttpError::Status(403)),
            MatchError::RateLimited(_)
        ));
        assert!(matches!(
            classify(HttpError::Status(500)),
            MatchError::Unavailable(_)
        ));
        assert!(matches!(
            classify(HttpError::Timeout("超时".into())),
            MatchError::Network(_)
        ));
    }

    #[test]
    fn parser_accepts_jsonp_and_rejects_garbage() {
        let value =
            parse_json(b"MusicJsonCallback({\"code\":0,\"lyric\":\"[00:01.00]hi\"});").unwrap();
        assert_eq!(value["lyric"], "[00:01.00]hi");
        assert!(matches!(
            parse_json(b"<html>blocked</html>"),
            Err(MatchError::InvalidResponse(_))
        ));
    }

    #[test]
    fn rate_limited_error_does_not_lock_source() {
        let source = Source::Lrclib;
        let first: Result<(), MatchError> =
            call(source, || Err(MatchError::RateLimited("限流".into())));
        assert!(matches!(first, Err(MatchError::RateLimited(_))));

        // 清除排程时间，验证来源没有被写入任何冷却期：下一次调用立刻真正执行。
        slot(source).lock().unwrap().next_allowed = None;
        let called = std::sync::atomic::AtomicBool::new(false);
        let second: Result<(), MatchError> = call(source, || {
            called.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(())
        });
        assert!(second.is_ok());
        assert!(
            called.load(std::sync::atomic::Ordering::Relaxed),
            "限流错误后来源不应被冷却锁死"
        );
        slot(source).lock().unwrap().next_allowed = None;
    }

    #[test]
    fn gaps_grow_from_overseas_to_qq() {
        assert!(min_gap(Source::QQMusic) > min_gap(Source::Netease));
        assert!(min_gap(Source::Netease) > min_gap(Source::ITunes));
    }

    #[test]
    fn slow_request_does_not_hold_slot_lock() {
        let source = Source::ITunes;
        let worker = std::thread::spawn(move || {
            let _: Result<(), MatchError> = call(source, || {
                std::thread::sleep(Duration::from_millis(160));
                Ok(())
            });
        });
        // 等后台线程进入慢请求（锁已释放）后再读取/预约排程，必须立即完成。
        std::thread::sleep(Duration::from_millis(20));
        let started = Instant::now();
        {
            let slot = slot(source);
            let guard = slot.lock().unwrap_or_else(|error| error.into_inner());
            let _ = guard.next_allowed;
        }
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(60),
            "排程锁不应被慢请求持有：{elapsed:?}"
        );
        worker.join().unwrap();
        slot(source).lock().unwrap().next_allowed = None;
    }
}
