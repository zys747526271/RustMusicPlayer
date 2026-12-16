//! 酷狗 KRC / QQ QRC 逐字歌词：纯 Rust 解密与转换。
//!
//! 参考 Lyricify-Lyrics-Helper（Apache-2.0）的算法，不引入 C 依赖：
//! - KRC：base64 → 去 4 字节头 → 16 字节循环 XOR → zlib → UTF-8；
//! - QRC：hex → 3DES-ECB（24 字节密钥）→ zlib → UTF-8；
//! - 解密后的 KRC / QRC 统一转成增强 LRC（`<mm:ss.mmm>` 行内时间戳），
//!   这样曲库解析、缓存、嵌入与 KTV 渲染都走现有的一条链路。
//!
//! 这里只做格式转换，不发网络请求；网络层负责拿到加密正文。

use std::io::Read;

use flate2::read::ZlibDecoder;

const KRC_KEY: &[u8; 16] = &[
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69,
];
const QRC_KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";

/// 读取本地歌词文本：已经是明文就原样返回，否则按加密格式解密。
pub fn decode_krc_text(input: &str) -> Result<String, String> {
    let text = input.trim();
    if text.starts_with('[') {
        return Ok(text.to_string());
    }
    decrypt_krc(text)
}

/// 读取本地歌词文本：已经是明文就原样返回，否则按加密格式解密。
pub fn decode_qrc_text(input: &str) -> Result<String, String> {
    let text = input.trim();
    if text.starts_with('[') {
        return Ok(text.to_string());
    }
    decrypt_qrc(text)
}

/// 解密酷狗 KRC 正文，返回明文 KRC。
pub fn decrypt_krc(input: &str) -> Result<String, String> {
    let raw = decode_base64(input.trim()).ok_or_else(|| "KRC base64 解码失败".to_string())?;
    if raw.len() <= 4 {
        return Err("KRC 内容过短".to_string());
    }
    let mut data = raw[4..].to_vec();
    for (index, byte) in data.iter_mut().enumerate() {
        *byte ^= KRC_KEY[index % KRC_KEY.len()];
    }
    decode_utf8(&inflate(&data)?)
}

/// 解密 QQ QRC 正文，返回明文 QRC。
pub fn decrypt_qrc(input: &str) -> Result<String, String> {
    let mut data = decode_hex(input.trim()).ok_or_else(|| "QRC hex 解码失败".to_string())?;
    if data.is_empty() || !data.len().is_multiple_of(8) {
        return Err("QRC 密文长度不是 8 字节整数倍".to_string());
    }
    let des = QrcDes::new();
    for block in data.as_chunks_mut::<8>().0 {
        let mut source = [0_u8; 8];
        source.copy_from_slice(block);
        block.copy_from_slice(&des.decrypt_block(&source));
    }
    decode_utf8(&inflate(&data)?)
}

/// KRC → 增强 LRC。KRC 音节时间是「相对行首」的毫秒数。
pub fn krc_to_lrc(input: &str) -> String {
    let mut lines = Vec::new();
    for raw in input.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((head, body)) = rest.split_once(']') else {
            continue;
        };
        let Some(base) = parse_ms(head.split(',').next().unwrap_or_default()) else {
            continue;
        };
        let (text, times) = parse_krc_body(body, base);
        if text.trim().is_empty() {
            continue;
        }
        lines.push(render_lrc(base, &text, &times));
    }
    lines.join("\n")
}

/// QRC → 增强 LRC。QRC 音节时间是「相对整首歌」的毫秒数，不再叠加行首时间。
pub fn qrc_to_lrc(input: &str) -> String {
    // QQ 解出来的往往是 QrcInfos XML，歌词正文藏在 LyricContent 属性里。
    let unwrapped = extract_lyric_content(input);
    let input = unwrapped.as_deref().unwrap_or(input);
    let mut lines = Vec::new();
    for raw in input.lines() {
        let line = raw.trim();
        let Some(rest) = line.strip_prefix('[') else {
            continue;
        };
        let Some((head, body)) = rest.split_once(']') else {
            continue;
        };
        let Some(base) = parse_ms(head.split(',').next().unwrap_or_default()) else {
            continue;
        };
        let (text, times) = parse_qrc_body(body, base);
        if text.trim().is_empty() {
            continue;
        }
        lines.push(render_lrc(base, &text, &times));
    }
    lines.join("\n")
}

fn extract_lyric_content(text: &str) -> Option<String> {
    let marker = "LyricContent=";
    let start = text.find(marker)? + marker.len();
    let quote = text[start..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let value_start = start + quote.len_utf8();
    let end = value_start + text[value_start..].find(quote)?;
    Some(unescape_xml(&text[value_start..end]))
}

fn unescape_xml(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// `<0,120,0>字<120,200,0>词`：时间戳在前，文字在后。
fn parse_krc_body(body: &str, base: u64) -> (String, Vec<u64>) {
    let mut text = String::new();
    let mut times = Vec::new();
    let mut cursor = 0usize;
    let mut current = base;

    while let Some(offset) = body[cursor..].find('<') {
        let open = cursor + offset;
        let Some(close_offset) = body[open..].find('>') else {
            push_chars(&body[cursor..], current, &mut text, &mut times);
            return (text, times);
        };
        let close = open + close_offset;
        let inner = &body[open + 1..close];
        if let Some(start) = parse_time_pair(inner) {
            push_chars(&body[cursor..open], current, &mut text, &mut times);
            current = base.saturating_add(start);
            cursor = close + 1;
        } else {
            // 不是合法音节标签：当作普通文本，避免把歌词里的尖括号吞掉。
            push_chars(&body[cursor..=close], current, &mut text, &mut times);
            cursor = close + 1;
        }
    }
    push_chars(&body[cursor..], current, &mut text, &mut times);
    (text, times)
}

/// `文字(0,120)文字(120,200)`：文字在前，时间戳在后。
fn parse_qrc_body(body: &str, base: u64) -> (String, Vec<u64>) {
    let mut text = String::new();
    let mut times = Vec::new();
    let mut cursor = 0usize;
    let mut current = base;

    while let Some(offset) = body[cursor..].find('(') {
        let open = cursor + offset;
        let Some(close_offset) = body[open..].find(')') else {
            push_chars(&body[cursor..], current, &mut text, &mut times);
            return (text, times);
        };
        let close = open + close_offset;
        let inner = &body[open + 1..close];
        if let Some(start) = parse_time_pair(inner) {
            // 括号前的文字属于这个时间戳（含词间空格），与参考解析器一致。
            push_chars(&body[cursor..open], start, &mut text, &mut times);
            current = start;
            cursor = close + 1;
        } else {
            // 歌词里的普通括号原样保留。
            push_chars(&body[cursor..=close], current, &mut text, &mut times);
            cursor = close + 1;
        }
    }
    push_chars(&body[cursor..], current, &mut text, &mut times);
    (text, times)
}

fn push_chars(text: &str, time: u64, out: &mut String, times: &mut Vec<u64>) {
    for ch in text.chars() {
        out.push(ch);
        times.push(time);
    }
}

fn parse_time_pair(inner: &str) -> Option<u64> {
    let (start, rest) = inner.split_once(',')?;
    // KRC 的第三个字段是标志位（`<start,duration,flag>`），QRC 只有两个字段。
    let duration = rest.split(',').next().unwrap_or_default();
    let start = parse_ms(start)?;
    let _duration = parse_ms(duration)?;
    Some(start)
}

fn parse_ms(value: &str) -> Option<u64> {
    value.trim().parse::<u64>().ok()
}

fn format_ms(ms: u64) -> String {
    format!(
        "{:02}:{:02}.{:03}",
        ms / 60_000,
        (ms / 1_000) % 60,
        ms % 1_000
    )
}

fn render_lrc(line_time: u64, text: &str, times: &[u64]) -> String {
    let mut out = format!("[{}]", format_ms(line_time));
    for (index, ch) in text.chars().enumerate() {
        let time = times.get(index).copied().unwrap_or(line_time);
        out.push_str(&format!("<{}>{}", format_ms(time), ch));
    }
    out
}

fn inflate(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    ZlibDecoder::new(data)
        .read_to_end(&mut out)
        .map_err(|reason| format!("逐字歌词 zlib 解压失败：{reason}"))?;
    Ok(out)
}

fn decode_utf8(data: &[u8]) -> Result<String, String> {
    let bytes = if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &data[3..]
    } else {
        data
    };
    String::from_utf8(bytes.to_vec()).map_err(|reason| format!("逐字歌词不是合法 UTF-8：{reason}"))
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if bytes.is_empty() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = value(chunk[0])? as u32;
        let b = value(chunk[1])? as u32;
        let c = if chunk[2] == b'=' {
            0
        } else {
            value(chunk[2])? as u32
        };
        let d = if chunk[3] == b'=' {
            0
        } else {
            value(chunk[3])? as u32
        };
        let triple = (a << 18) | (b << 12) | (c << 6) | d;
        out.push((triple >> 16) as u8);
        if chunk[2] != b'=' {
            out.push((triple >> 8) as u8);
        }
        if chunk[3] != b'=' {
            out.push(triple as u8);
        }
    }
    Some(out)
}

fn decode_hex(input: &str) -> Option<Vec<u8>> {
    let text: String = input
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect();
    if text.is_empty() || !text.len().is_multiple_of(2) {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let high = (pair[0] as char).to_digit(16)? as u8;
        let low = (pair[1] as char).to_digit(16)? as u8;
        out.push((high << 4) | low);
    }
    Some(out)
}

// ── 3DES（QQ QRC 专用）─────────────────────────────────────────────
// 24 字节 3DES 解密顺序：D(K3) → E(K2) → D(K1)。
// 注意：QQ 的 DES S 盒有 2 个表项与教科书标准不同（见 S_BOXES[1]），
// 所以标准 TripleDES 库解不开，这里按 Lyricify 参考实现原样移植。
// 不依赖 openssl / CDylib，Windows 绿色版直接可跑。

struct QrcDes {
    schedule: [[[u8; 6]; 16]; 3],
}

impl QrcDes {
    fn new() -> Self {
        let mut schedule = [[[0_u8; 6]; 16]; 3];
        // QQ 的解密顺序：D(K3) → E(K2) → D(K1)。KeySchedule 内部
        // 在解密模式会把子密钥倒序写入 schedule，Crypt 始终正序取用。
        key_schedule(&QRC_KEY[0..8], &mut schedule[2], true);
        key_schedule(&QRC_KEY[8..16], &mut schedule[1], false);
        key_schedule(&QRC_KEY[16..24], &mut schedule[0], true);
        Self { schedule }
    }

    fn decrypt_block(&self, block: &[u8; 8]) -> [u8; 8] {
        let mut out = crypt(block, &self.schedule[0]);
        out = crypt(&out, &self.schedule[1]);
        crypt(&out, &self.schedule[2])
    }
}

const KEY_RND_SHIFT: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const KEY_PERM_C: [usize; 28] = [
    56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59,
    51, 43, 35,
];
const KEY_PERM_D: [usize; 28] = [
    62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12, 4,
    27, 19, 11, 3,
];
const KEY_COMPRESSION: [usize; 48] = [
    13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, 40, 51,
    30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
];
const IP_LEFT: [usize; 32] = [
    57, 49, 41, 33, 25, 17, 9, 1, 59, 51, 43, 35, 27, 19, 11, 3, 61, 53, 45, 37, 29, 21, 13, 5, 63,
    55, 47, 39, 31, 23, 15, 7,
];
const IP_RIGHT: [usize; 32] = [
    56, 48, 40, 32, 24, 16, 8, 0, 58, 50, 42, 34, 26, 18, 10, 2, 60, 52, 44, 36, 28, 20, 12, 4, 62,
    54, 46, 38, 30, 22, 14, 6,
];
const FP_GROUPS: [(usize, [usize; 4]); 8] = [
    (3, [7, 15, 23, 31]),
    (2, [6, 14, 22, 30]),
    (1, [5, 13, 21, 29]),
    (0, [4, 12, 20, 28]),
    (7, [3, 11, 19, 27]),
    (6, [2, 10, 18, 26]),
    (5, [1, 9, 17, 25]),
    (4, [0, 8, 16, 24]),
];
const S_BOXES: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12,
        11, 9, 5, 3, 8, 4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9,
        1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1,
        10, 6, 9, 11, 5, 0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15,
        4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5,
        14, 12, 11, 15, 1, 13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6,
        9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2,
        12, 1, 10, 14, 9, 10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10,
        10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15,
        10, 3, 9, 8, 6, 4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14,
        2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13,
        14, 0, 11, 3, 8, 9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5,
        15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5,
        12, 2, 15, 8, 6, 1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4,
        10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6,
        11, 0, 14, 9, 2, 7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10,
        8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];
const P_BITS: [u32; 32] = [
    15, 6, 19, 20, 28, 11, 27, 16, 0, 14, 22, 25, 4, 17, 30, 9, 1, 7, 23, 13, 31, 26, 2, 8, 18, 12,
    29, 5, 21, 10, 3, 24,
];

fn bitnum(bytes: &[u8], bit: usize, shift: u32) -> u32 {
    let index = bit / 32 * 4 + 3 - (bit % 32) / 8;
    u32::from((bytes[index] >> (7 - (bit % 8))) & 1) << shift
}

fn bitnum_intr(value: u32, bit: usize, shift: u32) -> u8 {
    (((value >> (31 - bit)) & 1) << shift) as u8
}

fn bitnum_intl(value: u32, bit: u32, shift: u32) -> u32 {
    ((value << bit) & 0x8000_0000) >> shift
}

fn sbox_bit(value: u8) -> usize {
    ((value & 0x20) | ((value & 0x1F) >> 1) | ((value & 0x01) << 4)) as usize
}

fn key_schedule(key: &[u8], schedule: &mut [[u8; 6]; 16], decrypt: bool) {
    let mut c = 0_u32;
    let mut d = 0_u32;
    for index in 0..28 {
        c |= bitnum(key, KEY_PERM_C[index], 31 - index as u32);
        d |= bitnum(key, KEY_PERM_D[index], 31 - index as u32);
    }
    for (index, &shift) in KEY_RND_SHIFT.iter().enumerate() {
        c = ((c << shift) | (c >> (28 - shift))) & 0xFFFF_FFF0;
        d = ((d << shift) | (d >> (28 - shift))) & 0xFFFF_FFF0;
        let target = if decrypt { 15 - index } else { index };
        schedule[target] = [0_u8; 6];
        for bit in 0..24 {
            schedule[target][bit / 8] |= bitnum_intr(c, KEY_COMPRESSION[bit], 7 - (bit % 8) as u32);
        }
        for bit in 24..48 {
            schedule[target][bit / 8] |=
                bitnum_intr(d, KEY_COMPRESSION[bit] - 27, 7 - (bit % 8) as u32);
        }
    }
}

fn initial_permutation(block: &[u8; 8]) -> [u32; 2] {
    let mut state = [0_u32; 2];
    for (index, bit) in IP_LEFT.iter().enumerate() {
        state[0] |= bitnum(block, *bit, 31 - index as u32);
    }
    for (index, bit) in IP_RIGHT.iter().enumerate() {
        state[1] |= bitnum(block, *bit, 31 - index as u32);
    }
    state
}

fn inverse_initial_permutation(state: [u32; 2]) -> [u8; 8] {
    let mut out = [0_u8; 8];
    for (out_index, bases) in FP_GROUPS {
        for (step, base) in bases.into_iter().enumerate() {
            let high = 7 - 2 * step as u32;
            out[out_index] |= bitnum_intr(state[1], base, high);
            out[out_index] |= bitnum_intr(state[0], base, high - 1);
        }
    }
    out
}

fn feistel(state: u32, key: &[u8; 6]) -> u32 {
    let t1 = bitnum_intl(state, 31, 0)
        | ((state & 0xF000_0000) >> 1)
        | bitnum_intl(state, 4, 5)
        | bitnum_intl(state, 3, 6)
        | ((state & 0x0F00_0000) >> 3)
        | bitnum_intl(state, 8, 11)
        | bitnum_intl(state, 7, 12)
        | ((state & 0x00F0_0000) >> 5)
        | bitnum_intl(state, 12, 17)
        | bitnum_intl(state, 11, 18)
        | ((state & 0x000F_0000) >> 7)
        | bitnum_intl(state, 16, 23);
    let t2 = bitnum_intl(state, 15, 0)
        | ((state & 0x0000_F000) << 15)
        | bitnum_intl(state, 20, 5)
        | bitnum_intl(state, 19, 6)
        | ((state & 0x0000_0F00) << 13)
        | bitnum_intl(state, 24, 11)
        | bitnum_intl(state, 23, 12)
        | ((state & 0x0000_00F0) << 11)
        | bitnum_intl(state, 28, 17)
        | bitnum_intl(state, 27, 18)
        | ((state & 0x0000_000F) << 9)
        | bitnum_intl(state, 0, 23);

    let mut expanded = [0_u8; 6];
    expanded[0] = (t1 >> 24) as u8;
    expanded[1] = (t1 >> 16) as u8;
    expanded[2] = (t1 >> 8) as u8;
    expanded[3] = (t2 >> 24) as u8;
    expanded[4] = (t2 >> 16) as u8;
    expanded[5] = (t2 >> 8) as u8;
    for (byte, key_byte) in expanded.iter_mut().zip(key) {
        *byte ^= key_byte;
    }

    let substituted = (u32::from(S_BOXES[0][sbox_bit(expanded[0] >> 2)]) << 28)
        | (u32::from(S_BOXES[1][sbox_bit(((expanded[0] & 0x03) << 4) | (expanded[1] >> 4))]) << 24)
        | (u32::from(S_BOXES[2][sbox_bit(((expanded[1] & 0x0F) << 2) | (expanded[2] >> 6))]) << 20)
        | (u32::from(S_BOXES[3][sbox_bit(expanded[2] & 0x3F)]) << 16)
        | (u32::from(S_BOXES[4][sbox_bit(expanded[3] >> 2)]) << 12)
        | (u32::from(S_BOXES[5][sbox_bit(((expanded[3] & 0x03) << 4) | (expanded[4] >> 4))]) << 8)
        | (u32::from(S_BOXES[6][sbox_bit(((expanded[4] & 0x0F) << 2) | (expanded[5] >> 6))]) << 4)
        | u32::from(S_BOXES[7][sbox_bit(expanded[5] & 0x3F)]);

    let mut out = 0_u32;
    for (index, bit) in P_BITS.iter().enumerate() {
        out |= bitnum_intl(substituted, *bit, index as u32);
    }
    out
}

fn crypt(block: &[u8; 8], key: &[[u8; 6]; 16]) -> [u8; 8] {
    let mut state = initial_permutation(block);
    for round in key.iter().take(15) {
        let previous = state[1];
        state[1] = feistel(state[1], round) ^ state[0];
        state[0] = previous;
    }
    state[0] ^= feistel(state[1], &key[15]);
    inverse_initial_permutation(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;
    use std::time::Duration;

    fn compress(input: &str) -> Vec<u8> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(input.as_bytes()).unwrap();
        encoder.finish().unwrap()
    }

    fn encode_base64(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let a = chunk[0] as u32;
            let b = chunk.get(1).copied().unwrap_or(0) as u32;
            let c = chunk.get(2).copied().unwrap_or(0) as u32;
            let triple = (a << 16) | (b << 8) | c;
            out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((triple >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(triple & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    fn encode_hex(data: &[u8]) -> String {
        data.iter().map(|byte| format!("{byte:02X}")).collect()
    }

    fn qrc_encrypt_for_test(block: &[u8; 8]) -> [u8; 8] {
        let mut schedule = [[[0_u8; 6]; 16]; 3];
        key_schedule(&QRC_KEY[0..8], &mut schedule[0], false);
        key_schedule(&QRC_KEY[8..16], &mut schedule[1], true);
        key_schedule(&QRC_KEY[16..24], &mut schedule[2], false);
        let mut out = crypt(block, &schedule[0]);
        out = crypt(&out, &schedule[1]);
        crypt(&out, &schedule[2])
    }

    #[test]
    fn qq_des_variant_round_trips_but_is_not_standard_des() {
        let key = [0x13, 0x34, 0x57, 0x79, 0x9B, 0xBC, 0xDF, 0xF1];
        let plain = [0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD, 0xEF];
        let mut encrypt = [[[0_u8; 6]; 16]; 3];
        key_schedule(&key, &mut encrypt[0], false);
        let cipher = crypt(&plain, &encrypt[0]);
        assert_ne!(cipher, [0x85, 0xE8, 0x13, 0x54, 0x0F, 0x0A, 0xB4, 0x05]);
        let mut decrypt = [[[0_u8; 6]; 16]; 3];
        key_schedule(&key, &mut decrypt[0], true);
        assert_eq!(crypt(&cipher, &decrypt[0]), plain);
    }

    #[test]
    fn krc_decrypts_and_converts_to_enhanced_lrc() {
        let krc = "[419,610]<0,509,0>OneRepublic <509,51,0>- <560,50,0>Counting <610,0,0>Stars";
        let mut data = compress(krc);
        for (index, byte) in data.iter_mut().enumerate() {
            *byte ^= KRC_KEY[index % KRC_KEY.len()];
        }
        let mut encrypted = vec![0_u8, 0, 0, 0];
        encrypted.extend_from_slice(&data);
        let encrypted = encode_base64(&encrypted);

        let decrypted = decrypt_krc(&encrypted).unwrap();
        assert_eq!(decrypted, krc);
        let lrc = krc_to_lrc(&decrypted);
        let parsed = crate::lyrics::parse_lrc(&lrc);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].time, Duration::from_millis(419));
        assert_eq!(parsed[0].text, "OneRepublic - Counting Stars");
        assert_eq!(parsed[0].char_times.len(), parsed[0].text.chars().count());
        assert_eq!(parsed[0].char_times[0], Duration::from_millis(419));
        assert_eq!(
            parsed[0].char_times.last().copied(),
            Some(Duration::from_millis(1029))
        );
    }

    #[test]
    fn qrc_decrypts_and_converts_to_enhanced_lrc() {
        let qrc = "[0,4390]Stop(0,274) And(274,274) Stare(548,274)";
        let mut encrypted = Vec::new();
        for chunk in compress(qrc).chunks(8) {
            let mut block = [0_u8; 8];
            block[..chunk.len()].copy_from_slice(chunk);
            encrypted.extend_from_slice(&qrc_encrypt_for_test(&block));
        }
        let encrypted = encode_hex(&encrypted);

        let decrypted = decrypt_qrc(&encrypted).unwrap();
        assert_eq!(decrypted, qrc);
        let lrc = qrc_to_lrc(&decrypted);
        let parsed = crate::lyrics::parse_lrc(&lrc);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].text, "Stop And Stare");
        assert_eq!(parsed[0].char_times.len(), parsed[0].text.chars().count());
        assert_eq!(parsed[0].char_times[0], Duration::ZERO);
        assert_eq!(parsed[0].char_times[5], Duration::from_millis(274));
        assert_eq!(parsed[0].char_times[9], Duration::from_millis(548));
    }

    #[test]
    fn plain_word_lyrics_are_accepted_without_decryption() {
        assert_eq!(
            decode_krc_text("[0,100]<0,100>词").unwrap(),
            "[0,100]<0,100>词"
        );
        assert_eq!(
            decode_qrc_text("[0,100]词(0,100)").unwrap(),
            "[0,100]词(0,100)"
        );
        assert!(decode_krc_text("not-base64").is_err());
        assert!(decode_qrc_text("zz").is_err());
    }

    #[test]
    fn malformed_syllable_tags_do_not_eat_lyrics() {
        let lrc = krc_to_lrc("[0,100]<0,100>爱<bad>你");
        assert!(lrc.contains('爱') && lrc.contains('你'));
        let lrc = qrc_to_lrc("[0,100]爱(bad)你(50,50)");
        assert!(lrc.contains('爱') && lrc.contains('你'));
    }
}
