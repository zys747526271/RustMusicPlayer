//! 文本编码统一入口：中文歌词 / 老标签最常见的三种坑一次解决。
//!
//! - UTF-8 BOM / UTF-16 LE / BE BOM：按 BOM 解码，去掉 BOM；
//! - UTF-8 校验失败：回退 GBK（国内下载站老 `.lrc` 的默认编码）；
//! - ID3v2.3 误把 GBK 字节标成 Latin-1： lofty 读出的字符串里全是 U+0080..U+00FF
//!   的「伪西欧字符」，这里按 Latin-1 还原字节再当 GBK 解一次。
//!
//! 全程使用 `encoding_rs`（纯 Rust，无 C 依赖）。

use encoding_rs::GBK;

/// 把任意来源的字节解成文本：BOM 嗅探 → UTF-8 → GBK 回退。
pub fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return decode_utf16(&bytes[2..], true);
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return decode_utf16(&bytes[2..], false);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    // UTF-8 校验失败才到 GBK：纯 ASCII / 合法 UTF-8 不受影响。
    let (text, _, _) = GBK.decode(bytes);
    text.into_owned()
}

/// 读文本文件并按 [`decode`] 的规则解码；IO 失败返回 None。
pub fn read_file(path: &std::path::Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(decode(&bytes))
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    if bytes.len() < 2 {
        return String::new();
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs
        .iter()
        .map(|pair| {
            if little_endian {
                u16::from_le_bytes([pair[0], pair[1]])
            } else {
                u16::from_be_bytes([pair[0], pair[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

/// 把「标成 Latin-1 实为 GBK」的中文标签修正回来；已经是正常文本则原样返回。
///
/// 只在整串都能无损还原成单字节、且重解后确实出现中日韩字符时才替换，
/// 避免把真正的西欧文本（如 `Café`）误伤。
pub fn repair_latin1_cjk(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    // 中文 GBK 字节几乎必然出现相邻高位字节；像 Björk / Café 这种西欧文本
    // 只有孤立的重音字符，不能误判成乱码去"修复"。
    if !chars
        .windows(2)
        .any(|pair| pair.iter().all(|ch| is_latin1_high(*ch)))
    {
        return text.to_string();
    }
    let mut bytes = Vec::with_capacity(chars.len());
    for ch in &chars {
        let code = *ch as u32;
        if code > 0xFF {
            return text.to_string();
        }
        bytes.push(code as u8);
    }
    let (fixed, _, had_errors) = GBK.decode(&bytes);
    if had_errors || !has_consecutive_cjk(&fixed) {
        return text.to_string();
    }
    fixed.into_owned()
}

fn is_latin1_high(ch: char) -> bool {
    ('\u{00A1}'..='\u{00FF}').contains(&ch)
}

fn is_cjk(ch: char) -> bool {
    ('\u{3400}'..='\u{4DBF}').contains(&ch)
        || ('\u{4E00}'..='\u{9FFF}').contains(&ch)
        || ('\u{F900}'..='\u{FAFF}').contains(&ch)
}

/// 至少两个连续汉字：单个偶发汉字更可能是误判。
fn has_consecutive_cjk(text: &str) -> bool {
    text.chars()
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| pair.iter().all(|ch| is_cjk(*ch)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_plain_and_bom() {
        let plain = "红尘客栈".as_bytes();
        assert_eq!(decode(plain), "红尘客栈");
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(plain);
        assert_eq!(decode(&bom), "红尘客栈");
    }

    #[test]
    fn gbk_lrc_decodes_instead_of_replacement_chars() {
        // GBK 字节：红 尘 客 栈（用 encoding_rs 的 GBK 编码器构造）
        let (bytes, _, _) = GBK.encode("红尘客栈");
        let decoded = decode(&bytes);
        assert_eq!(decoded, "红尘客栈");
        assert!(!decoded.contains('\u{FFFD}'));
    }

    #[test]
    fn read_file_handles_gbk_and_utf8_on_disk() {
        let dir = std::env::temp_dir().join(format!("rmp_text_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let gbk_path = dir.join("gbk.lrc");
        let (gbk, _, _) = GBK.encode("[00:01.00]红尘客栈");
        std::fs::write(&gbk_path, &gbk).unwrap();
        let text = read_file(&gbk_path).unwrap();
        assert_eq!(text, "[00:01.00]红尘客栈");
        assert!(!text.contains('\u{FFFD}'));
        let utf8_path = dir.join("utf8.lrc");
        std::fs::write(&utf8_path, "[00:02.00]青花瓷").unwrap();
        assert_eq!(read_file(&utf8_path).as_deref(), Some("[00:02.00]青花瓷"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn utf16_bom_decodes() {
        let mut le = vec![0xFF, 0xFE];
        for unit in "歌词".encode_utf16() {
            le.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode(&le), "歌词");
        let mut be = vec![0xFE, 0xFF];
        for unit in "歌词".encode_utf16() {
            be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode(&be), "歌词");
    }

    #[test]
    fn latin1_mislabeled_gbk_tag_is_repaired() {
        let (gbk, _, _) = GBK.encode("周杰伦");
        let mojibake: String = gbk.iter().map(|&b| char::from(b)).collect();
        assert_eq!(repair_latin1_cjk(&mojibake), "周杰伦");
    }

    #[test]
    fn real_western_text_is_not_touched() {
        assert_eq!(repair_latin1_cjk("Café"), "Café");
        assert_eq!(repair_latin1_cjk("Björk"), "Björk");
    }
}
