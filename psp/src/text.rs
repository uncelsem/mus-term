//! Кодировки текста в тегах и именах файлов.

use alloc::string::String;
use alloc::vec::Vec;

const CP1251_HIGH: [u16; 64] = [
    0x0402, 0x0403, 0x201A, 0x0453, 0x201E, 0x2026, 0x2020, 0x2021, 0x20AC, 0x2030, 0x0409, 0x2039, 0x040A, 0x040C,
    0x040B, 0x040F, 0x0452, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x003F, 0x2122, 0x0459, 0x203A,
    0x045A, 0x045C, 0x045B, 0x045F, 0x00A0, 0x040E, 0x045E, 0x0408, 0x00A4, 0x0490, 0x00A6, 0x00A7, 0x0401, 0x00A9,
    0x0404, 0x00AB, 0x00AC, 0x00AD, 0x00AE, 0x0407, 0x00B0, 0x00B1, 0x0406, 0x0456, 0x0491, 0x00B5, 0x00B6, 0x00B7,
    0x0451, 0x2116, 0x0454, 0x00BB, 0x0458, 0x0405, 0x0455, 0x0457,
];

pub fn cp1251(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| match b {
            0..=0x7F => b as char,
            0x80..=0xBF => char::from_u32(CP1251_HIGH[(b - 0x80) as usize] as u32).unwrap_or('?'),
            _ => char::from_u32(0x0410 + (b - 0xC0) as u32).unwrap_or('?'),
        })
        .collect()
}

pub fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

pub fn utf16(bytes: &[u8], little_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| if little_endian { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
        .collect();
    char::decode_utf16(units).map(|r| r.unwrap_or('\u{FFFD}')).collect()
}

/// Текст без указанной кодировки: UTF-8, если он корректен, иначе
/// cp1251 (русские теги почти всегда в ней) или Latin-1.
pub fn legacy(bytes: &[u8]) -> String {
    if bytes.iter().all(|&b| b < 0x80) {
        return latin1(bytes);
    }
    if let Ok(s) = core::str::from_utf8(bytes) {
        return String::from(s);
    }
    let high = bytes.iter().filter(|&&b| b >= 0xC0).count();
    if high * 4 > bytes.len() {
        cp1251(bytes)
    } else {
        latin1(bytes)
    }
}

/// Строка до первого нуля, без пробелов по краям.
pub fn clean(s: &str) -> String {
    String::from(s.split('\0').next().unwrap_or("").trim())
}

pub fn lower(s: &str) -> String {
    s.to_lowercase()
}

/// Сравнение для сортировки: без учёта регистра, «ё» рядом с «е».
pub fn sort_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        for l in c.to_lowercase() {
            out.push(if l == 'ё' { 'е' } else { l });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_cp1251() {
        assert_eq!(cp1251(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2, 0xA8]), "ПриветЁ");
        assert_eq!(legacy(&[0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2]), "Привет");
        assert_eq!(legacy("Привет".as_bytes()), "Привет");
        assert_eq!(legacy(b"Caf\xe9"), "Café");
    }

    #[test]
    fn decodes_utf16() {
        assert_eq!(utf16(&[0x1F, 0x04, 0x40, 0x04], true), "Пр");
        assert_eq!(utf16(&[0x04, 0x1F, 0x04, 0x40], false), "Пр");
    }
}
