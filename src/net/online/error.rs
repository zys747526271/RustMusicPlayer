//! 在线匹配的错误类型。
//!
//! 不再靠中文文案里是否包含「风控 / 冷却」等字样猜测错误性质：
//! 限流、未找到、网络失败、响应异常在类型层面分开，降级与冷却策略都由枚举决定。

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchError {
    /// 来源限流 / 风控 / 冷却中。触发后该来源进入冷却窗口。
    RateLimited(String),
    /// 来源明确返回服务不可用 / 业务失败。
    Unavailable(String),
    /// 网络层失败（连接、发送、超时）。
    Network(String),
    /// 响应不是预期格式（非 JSON、缺少关键节点等）。
    InvalidResponse(String),
    /// 资源不存在（例如歌词详情 404、封面不存在）。通常等价于「没有结果」。
    NotFound,
}

impl MatchError {
    pub fn message(&self) -> String {
        match self {
            Self::RateLimited(message)
            | Self::Unavailable(message)
            | Self::Network(message)
            | Self::InvalidResponse(message) => message.clone(),
            Self::NotFound => "没有找到结果".to_string(),
        }
    }

    #[cfg(test)]
    pub fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited(_))
    }
}

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for MatchError {}
