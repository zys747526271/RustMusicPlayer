//! 极简 HTTPS 客户端（Windows 原生 WinHTTP，GET / POST）。
//!
//! 只负责「发请求、拿字节、自动跟随最多 4 次重定向、按 HTTP 状态给出类型化错误」；
//! 各平台的节流与业务错误分类在 `online::transport` / 各 Provider 内完成。
//! 不引入 TLS 依赖，免安装版也不需要 OpenSSL。

use std::fmt;

/// HTTP 请求失败原因。状态码与网络错误分开，便于上层给出可读提示。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// 服务端返回的 4xx / 5xx 状态码。
    Status(u16),
    /// 连接失败、DNS 失败、发送失败等。
    Network(String),
    /// 等待响应超时。
    Timeout(String),
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(code) => write!(f, "HTTP {code}"),
            Self::Network(message) | Self::Timeout(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for HttpError {}

pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, HttpError> {
    request("GET", url, headers, &[])
}

/// 简单百分号编码（查询串参数用；空格编码为 `%20`，在路径与参数里都安全）。
pub fn urlencode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

pub fn request(
    verb: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Result<Vec<u8>, HttpError> {
    imp::request(verb, url, headers, body)
}

/// 把重定向 Location 按原 URL 补全为绝对地址（支持绝对 URL、协议相对与站内路径）。
fn resolve_redirect(base: &str, location: &str) -> String {
    let location = location.trim();
    if location.starts_with("https://") || location.starts_with("http://") {
        return location.to_string();
    }
    let (scheme, rest) = if let Some(rest) = base.strip_prefix("https://") {
        ("https", rest)
    } else if let Some(rest) = base.strip_prefix("http://") {
        ("http", rest)
    } else {
        return location.to_string();
    };
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let host_end = rest.find('/').unwrap_or(rest.len());
    let host = &rest[..host_end];
    if location.starts_with('/') {
        return format!("{scheme}://{host}{location}");
    }
    match base.rfind('/') {
        Some(index) if index > scheme.len() + 2 => format!("{}{location}", &base[..=index]),
        _ => format!("{scheme}://{host}/{location}"),
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use super::{HttpError, resolve_redirect};

    type Handle = isize;

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access_type: u32,
            proxy: *const u16,
            proxy_bypass: *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpConnect(session: Handle, host: *const u16, port: u16, reserved: u32) -> Handle;
        fn WinHttpOpenRequest(
            connect: Handle,
            verb: *const u16,
            object: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept_types: *const *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpSendRequest(
            request: Handle,
            headers: *const u16,
            headers_len: u32,
            optional: *const c_void,
            optional_len: u32,
            total_len: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
        fn WinHttpReadData(
            request: Handle,
            buffer: *mut c_void,
            to_read: u32,
            read: *mut u32,
        ) -> i32;
        fn WinHttpCloseHandle(handle: Handle) -> i32;
        fn WinHttpSetTimeouts(
            handle: Handle,
            resolve: i32,
            connect: i32,
            send: i32,
            receive: i32,
        ) -> i32;
        fn WinHttpQueryHeaders(
            request: Handle,
            info_level: u32,
            name: *const u16,
            buffer: *mut c_void,
            buffer_len: *mut u32,
            index: *mut u32,
        ) -> i32;
    }

    #[repr(C)]
    struct WinHttpProxyConfig {
        access_type: u32,
        proxy: *const u16,
        proxy_bypass: *const u16,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalFree(mem: *mut c_void) -> *mut c_void;
    }

    #[link(name = "winhttp")]
    unsafe extern "system" {
        fn WinHttpGetIEProxyConfigForCurrentUser(config: *mut WinHttpProxyConfig) -> i32;
    }

    // 0 = DEFAULT_PROXY 只读 WinHTTP 自己的配置（多数用户为空，等同直连），
    // 3 = NAMED_PROXY 用注册表里的系统/浏览器代理，4 = AUTOMATIC_PROXY 自动发现。
    const ACCESS_TYPE_NAMED_PROXY: u32 = 3;
    const ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const PORT_HTTP: u16 = 80;
    const PORT_HTTPS: u16 = 443;
    const NULL_TERMINATED: u32 = u32::MAX;
    const TIMEOUT_MS: i32 = 10_000;
    // WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER：状态以 DWORD 返回
    const QUERY_STATUS_CODE: u32 = 19 | 0x2000_0000;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct Url<'a> {
        secure: bool,
        host: &'a str,
        port: u16,
        path: String,
    }

    fn parse(url: &str) -> Result<Url<'_>, HttpError> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(HttpError::Network(format!("不支持的地址：{url}")));
        };
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (
                host,
                port.parse::<u16>()
                    .map_err(|_| HttpError::Network(format!("端口无效：{port}")))?,
            ),
            None => (authority, if secure { PORT_HTTPS } else { PORT_HTTP }),
        };
        if host.is_empty() {
            return Err(HttpError::Network("地址缺少主机名".to_string()));
        }
        Ok(Url {
            secure,
            host,
            port,
            path: path.to_string(),
        })
    }

    pub fn request(
        verb: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Vec<u8>, HttpError> {
        request_hop(verb, url, headers, body, 4)
    }

    enum HopOutcome {
        Body(Vec<u8>),
        Redirect(String),
    }

    fn query_location(request: Handle) -> Option<String> {
        const QUERY_LOCATION: u32 = 33;
        let mut buffer = vec![0u16; 2048];
        let mut len = (buffer.len() * std::mem::size_of::<u16>()) as u32;
        let queried = unsafe {
            WinHttpQueryHeaders(
                request,
                QUERY_LOCATION,
                std::ptr::null(),
                buffer.as_mut_ptr() as *mut c_void,
                &mut len,
                std::ptr::null_mut(),
            )
        };
        if queried == 0 {
            return None;
        }
        let chars = ((len as usize) / std::mem::size_of::<u16>()).min(buffer.len());
        let end = buffer[..chars]
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(chars);
        if end == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buffer[..end]))
    }

    /// 读取系统 / 浏览器代理配置（IE 设置，VPN 与代理软件普遍写这里）。
    /// Windows 的 `DEFAULT_PROXY` 只读 WinHTTP 独立配置，多数用户为空 → 实际直连；
    /// 这里改读 IE 配置并显式传给 `NAMED_PROXY`，没有代理时用 `AUTOMATIC_PROXY`。
    fn system_proxy() -> (u32, Vec<u16>, Vec<u16>) {
        let mut config = WinHttpProxyConfig {
            access_type: 0,
            proxy: std::ptr::null(),
            proxy_bypass: std::ptr::null(),
        };
        let ok = unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut config) };
        if ok == 0 || config.proxy.is_null() || config.access_type != ACCESS_TYPE_NAMED_PROXY {
            // 没有手动代理：交给 WinHTTP 自动发现（PAC / WPAD），仍比直连更友好。
            return (ACCESS_TYPE_AUTOMATIC_PROXY, Vec::new(), Vec::new());
        }
        let copy_wide = |ptr: *const u16| -> Vec<u16> {
            if ptr.is_null() {
                return Vec::new();
            }
            let mut end = 0;
            while unsafe { *ptr.add(end) } != 0 {
                end += 1;
            }
            unsafe { std::slice::from_raw_parts(ptr, end + 1) }.to_vec()
        };
        let proxy = copy_wide(config.proxy);
        let bypass = copy_wide(config.proxy_bypass);
        unsafe {
            if !config.proxy.is_null() {
                GlobalFree(config.proxy as *mut c_void);
            }
            if !config.proxy_bypass.is_null() {
                GlobalFree(config.proxy_bypass as *mut c_void);
            }
        }
        (ACCESS_TYPE_NAMED_PROXY, proxy, bypass)
    }

    /// 进程级复用一个 WinHTTP 会话，让 TLS 连接可以复用（不再每请求新建会话）。
    fn shared_session() -> Result<Handle, HttpError> {
        static SESSION: std::sync::OnceLock<Handle> = std::sync::OnceLock::new();
        if let Some(handle) = SESSION.get() {
            return Ok(*handle);
        }
        let agent = wide("RhythmMusicPlayer/0.9");
        let (access, proxy, bypass) = system_proxy();
        let session = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                access,
                if proxy.is_empty() {
                    std::ptr::null()
                } else {
                    proxy.as_ptr()
                },
                if bypass.is_empty() {
                    std::ptr::null()
                } else {
                    bypass.as_ptr()
                },
                0,
            )
        };
        if session == 0 {
            return Err(HttpError::Network("初始化网络会话失败".to_string()));
        }
        unsafe {
            WinHttpSetTimeouts(session, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS);
        }
        let _ = SESSION.set(session);
        Ok(session)
    }

    fn request_hop(
        verb: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        hops: u8,
    ) -> Result<Vec<u8>, HttpError> {
        let parsed = parse(url)?;
        let session = shared_session()?;

        let result = (|| -> Result<HopOutcome, HttpError> {
            let host = wide(parsed.host);
            let connect = unsafe { WinHttpConnect(session, host.as_ptr(), parsed.port, 0) };
            if connect == 0 {
                return Err(HttpError::Network(format!("无法连接 {}", parsed.host)));
            }
            let verb_w = wide(verb);
            let object = wide(&parsed.path);
            let flags = if parsed.secure { FLAG_SECURE } else { 0 };
            let request = unsafe {
                WinHttpOpenRequest(
                    connect,
                    verb_w.as_ptr(),
                    object.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    std::ptr::null(),
                    flags,
                )
            };
            if request == 0 {
                unsafe { WinHttpCloseHandle(connect) };
                return Err(HttpError::Network("创建请求失败".to_string()));
            }

            let header_text = if headers.is_empty() {
                String::new()
            } else {
                let mut text = headers
                    .iter()
                    .map(|(key, value)| format!("{key}: {value}"))
                    .collect::<Vec<_>>()
                    .join("\r\n");
                text.push_str("\r\n");
                text
            };
            let header_wide = wide(&header_text);
            let sent = unsafe {
                WinHttpSendRequest(
                    request,
                    if header_text.is_empty() {
                        std::ptr::null()
                    } else {
                        header_wide.as_ptr()
                    },
                    if header_text.is_empty() {
                        0
                    } else {
                        NULL_TERMINATED
                    },
                    if body.is_empty() {
                        std::ptr::null()
                    } else {
                        body.as_ptr() as *const c_void
                    },
                    body.len() as u32,
                    body.len() as u32,
                    0,
                )
            };
            if sent == 0 {
                unsafe {
                    WinHttpCloseHandle(request);
                    WinHttpCloseHandle(connect);
                }
                return Err(HttpError::Network(
                    "发送请求失败（检查网络连接）".to_string(),
                ));
            }
            let received = unsafe { WinHttpReceiveResponse(request, std::ptr::null_mut()) };
            if received == 0 {
                unsafe {
                    WinHttpCloseHandle(request);
                    WinHttpCloseHandle(connect);
                }
                return Err(HttpError::Timeout("等待响应超时".to_string()));
            }

            // 在读取响应体之前先取状态码，避免把 4xx 的 HTML 验证码当 JSON 解析。
            let mut status: u32 = 0;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            let queried = unsafe {
                WinHttpQueryHeaders(
                    request,
                    QUERY_STATUS_CODE,
                    std::ptr::null(),
                    &mut status as *mut u32 as *mut c_void,
                    &mut status_len,
                    std::ptr::null_mut(),
                )
            };
            // 3xx（封面 CDN / CoverArtArchive 常见）按 Location 自动跟随，最多 4 跳。
            if queried != 0 && (300..400).contains(&status) {
                let location = query_location(request);
                unsafe {
                    WinHttpCloseHandle(request);
                    WinHttpCloseHandle(connect);
                }
                return match location {
                    Some(location) if hops > 0 => Ok(HopOutcome::Redirect(location)),
                    _ => Err(HttpError::Status(status.min(u16::MAX as u32) as u16)),
                };
            }
            if queried != 0 && status >= 400 {
                unsafe {
                    WinHttpCloseHandle(request);
                    WinHttpCloseHandle(connect);
                }
                return Err(HttpError::Status(status.min(u16::MAX as u32) as u16));
            }

            let mut response = Vec::new();
            loop {
                let mut buffer = vec![0u8; 8192];
                let mut read: u32 = 0;
                let ok = unsafe {
                    WinHttpReadData(
                        request,
                        buffer.as_mut_ptr() as *mut c_void,
                        buffer.len() as u32,
                        &mut read,
                    )
                };
                if ok == 0 || read == 0 {
                    break;
                }
                response.extend_from_slice(&buffer[..read as usize]);
            }

            unsafe {
                WinHttpCloseHandle(request);
                WinHttpCloseHandle(connect);
            }
            if response.is_empty() {
                return Err(HttpError::Network("响应为空".to_string()));
            }
            Ok(HopOutcome::Body(response))
        })();

        // session 是进程级共享的，不能在这里关闭。
        match result? {
            HopOutcome::Body(bytes) => Ok(bytes),
            HopOutcome::Redirect(location) => {
                let next = resolve_redirect(url, &location);
                request_hop(verb, &next, headers, body, hops - 1)
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::HttpError;

    pub fn request(
        _verb: &str,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
    ) -> Result<Vec<u8>, HttpError> {
        Err(HttpError::Network("当前平台不支持在线匹配".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlencode_handles_chinese_and_spaces() {
        assert_eq!(urlencode("a b"), "a%20b");
        assert_eq!(urlencode("周杰伦"), "%E5%91%A8%E6%9D%B0%E4%BC%A6");
        assert_eq!(urlencode("A-z_0.9~"), "A-z_0.9~");
    }

    #[test]
    fn http_error_display_is_readable() {
        assert_eq!(HttpError::Status(404).to_string(), "HTTP 404");
        assert_eq!(
            HttpError::Network("无法连接".into()).to_string(),
            "无法连接"
        );
    }

    #[test]
    fn redirect_locations_are_resolved_against_base() {
        assert_eq!(
            resolve_redirect("https://a.com/x", "https://b.com/y"),
            "https://b.com/y"
        );
        assert_eq!(
            resolve_redirect("https://a.com/x/y.jpg", "z.jpg"),
            "https://a.com/x/z.jpg"
        );
        assert_eq!(
            resolve_redirect("https://a.com/x", "/y.jpg"),
            "https://a.com/y.jpg"
        );
        assert_eq!(
            resolve_redirect("https://a.com/x", "//b.com/y"),
            "https://b.com/y"
        );
    }
}
