//! Теги и длительность: ID3v2/ID3v1 и заголовки кадров MP3, WAV.

use alloc::string::String;
use alloc::vec::Vec;

use crate::text;
use crate::Source;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: Option<CoverRef>,
}

/// Где в файле лежит картинка обложки.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverRef {
    pub offset: u32,
    pub len: u32,
    /// Данные «рассинхронизированы» (FF 00 вместо FF) и их надо восстановить.
    pub unsync: bool,
}

impl CoverRef {
    pub fn read(&self, src: &mut dyn Source) -> Vec<u8> {
        let raw = src.read_vec(self.offset as u64, self.len as usize);
        if self.unsync {
            resync(&raw)
        } else {
            raw
        }
    }
}

fn resync(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut prev = 0u8;
    for &b in data {
        if !(prev == 0xFF && b == 0) {
            out.push(b);
        }
        prev = b;
    }
    out
}

fn syncsafe(b: &[u8]) -> u32 {
    ((b[0] as u32 & 0x7F) << 21) | ((b[1] as u32 & 0x7F) << 14) | ((b[2] as u32 & 0x7F) << 7) | (b[3] as u32 & 0x7F)
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Полный размер тега ID3v2 в начале файла (0, если его нет).
pub fn id3_size(head: &[u8]) -> u32 {
    if head.len() < 10 || &head[0..3] != b"ID3" {
        return 0;
    }
    let footer = if head[5] & 0x10 != 0 { 10 } else { 0 };
    syncsafe(&head[6..10]) + 10 + footer
}

/// Начало звука: теги ID3v2 бывают и по нескольку подряд.
pub fn audio_start(src: &mut dyn Source) -> u32 {
    let mut pos = 0u32;
    for _ in 0..4 {
        let mut head = [0u8; 10];
        if src.read_at(pos as u64, &mut head) < 10 {
            break;
        }
        let size = id3_size(&head);
        if size == 0 {
            break;
        }
        pos += size;
    }
    pos
}

fn decode_text(enc: u8, data: &[u8]) -> String {
    let s = match enc {
        1 => {
            if data.len() >= 2 && data[0] == 0xFF && data[1] == 0xFE {
                text::utf16(&data[2..], true)
            } else if data.len() >= 2 && data[0] == 0xFE && data[1] == 0xFF {
                text::utf16(&data[2..], false)
            } else {
                text::utf16(data, true)
            }
        }
        2 => text::utf16(data, false),
        3 => String::from_utf8_lossy(data).into_owned(),
        _ => text::legacy(data),
    };
    text::clean(&s)
}

/// Длина строки с завершающим нулём в данной кодировке.
fn skip_string(enc: u8, data: &[u8]) -> usize {
    if enc == 1 || enc == 2 {
        let mut i = 0;
        while i + 1 < data.len() {
            if data[i] == 0 && data[i + 1] == 0 {
                return i + 2;
            }
            i += 2;
        }
        data.len()
    } else {
        data.iter().position(|&b| b == 0).map(|p| p + 1).unwrap_or(data.len())
    }
}

/// Читает ID3v2 по кадрам: длинные кадры (картинки) не загружаются целиком.
pub fn read_id3v2(src: &mut dyn Source) -> Tags {
    let mut tags = Tags::default();
    let mut head = [0u8; 10];
    if src.read_at(0, &mut head) < 10 || &head[0..3] != b"ID3" {
        return tags;
    }
    let major = head[3];
    if !(2..=4).contains(&major) {
        return tags;
    }
    let flags = head[5];
    let tag_unsync = flags & 0x80 != 0;
    let end = 10 + syncsafe(&head[6..10]) as u64;
    let mut pos = 10u64;
    if flags & 0x40 != 0 && major >= 3 {
        let mut ext = [0u8; 4];
        src.read_at(pos, &mut ext);
        pos += if major == 4 { syncsafe(&ext) as u64 } else { be32(&ext) as u64 + 4 };
    }
    let header_len = if major == 2 { 6 } else { 10 };
    let mut best_cover: Option<(u8, CoverRef)> = None;
    // Для тега, рассинхронизированного целиком (v2.3), читать кадры по смещениям нельзя:
    // такие теги редкие и маленькие, их проще прочитать в память и восстановить.
    if tag_unsync && major < 4 {
        let raw = src.read_vec(0, end.min(4 * 1024 * 1024) as usize);
        let mut fixed = Vec::with_capacity(raw.len());
        fixed.extend_from_slice(&raw[..10]);
        fixed.extend_from_slice(&resync(&raw[10..]));
        fixed[5] &= !0x80;
        let n = (fixed.len() - 10) as u32;
        fixed[6] = ((n >> 21) & 0x7F) as u8;
        fixed[7] = ((n >> 14) & 0x7F) as u8;
        fixed[8] = ((n >> 7) & 0x7F) as u8;
        fixed[9] = (n & 0x7F) as u8;
        let mut t = read_id3v2(&mut fixed.as_slice());
        t.cover = None; // смещения в восстановленном теге не совпадают с файлом
        return t;
    }
    while pos + header_len as u64 <= end {
        let mut fh = [0u8; 10];
        if src.read_at(pos, &mut fh[..header_len]) < header_len {
            break;
        }
        if fh[0] == 0 {
            break; // заполнитель до конца тега
        }
        let (id, size, fflags): (&[u8], u32, u16) = if major == 2 {
            (&fh[0..3], ((fh[3] as u32) << 16) | ((fh[4] as u32) << 8) | fh[5] as u32, 0)
        } else if major == 3 {
            (&fh[0..4], be32(&fh[4..8]), u16::from_be_bytes([fh[8], fh[9]]))
        } else {
            (&fh[0..4], syncsafe(&fh[4..8]), u16::from_be_bytes([fh[8], fh[9]]))
        };
        if !id.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
            break;
        }
        let data_pos = pos + header_len as u64;
        pos = data_pos + size as u64;
        if size == 0 || pos > end {
            if pos > end {
                break;
            }
            continue;
        }
        let (compressed, frame_unsync, has_len) = match major {
            3 => (fflags & 0x00C0 != 0, false, false),
            4 => (fflags & 0x000C != 0, fflags & 0x0002 != 0, fflags & 0x0001 != 0),
            _ => (false, false, false),
        };
        if compressed {
            continue;
        }
        let skip = if has_len { 4 } else { 0 };
        let id: [u8; 4] = [id[0], id[1], id[2], *id.get(3).unwrap_or(&b' ')];
        let field = match &id {
            b"TIT2" | b"TT2 " => Some(0),
            b"TPE1" | b"TP1 " => Some(1),
            b"TALB" | b"TAL " => Some(2),
            b"TPE2" | b"TP2 " => Some(3),
            _ => None,
        };
        if let Some(field) = field {
            if size > 4096 {
                continue;
            }
            let mut data = src.read_vec(data_pos + skip, size as usize - skip as usize);
            if frame_unsync {
                data = resync(&data);
            }
            if data.is_empty() {
                continue;
            }
            let value = decode_text(data[0], &data[1..]);
            match field {
                0 if tags.title.is_empty() => tags.title = value,
                1 if tags.artist.is_empty() => tags.artist = value,
                2 if tags.album.is_empty() => tags.album = value,
                3 if tags.artist.is_empty() => tags.artist = value,
                _ => {}
            }
        } else if &id == b"APIC" || &id == b"PIC " {
            let peek_len = (size as usize - skip as usize).min(512);
            let mut peek = src.read_vec(data_pos + skip, peek_len);
            if frame_unsync {
                peek = resync(&peek);
            }
            if peek.len() < 4 {
                continue;
            }
            let enc = peek[0];
            let mut i = 1;
            if major == 2 {
                i += 3;
            } else {
                i += skip_string(0, &peek[i..]);
            }
            let kind = *peek.get(i).unwrap_or(&0);
            i += 1;
            if i >= peek.len() {
                continue;
            }
            i += skip_string(enc, &peek[i..]);
            if i >= peek.len() && peek_len == 512 {
                continue; // описание длиннее, чем мы прочитали
            }
            // При рассинхронизации смещение внутри кадра приблизительное: такие теги редки.
            let cover = CoverRef {
                offset: (data_pos + skip + i as u64) as u32,
                len: size.saturating_sub(skip as u32 + i as u32),
                unsync: frame_unsync,
            };
            let rank = if kind == 3 { 0 } else { 1 };
            if best_cover.map_or(true, |(r, _)| rank < r) {
                best_cover = Some((rank, cover));
            }
        }
    }
    tags.cover = best_cover.map(|(_, c)| c);
    tags
}

/// ID3v1 в последних 128 байтах.
pub fn read_id3v1(src: &mut dyn Source) -> Tags {
    let mut tags = Tags::default();
    if src.len() < 128 {
        return tags;
    }
    let tail = src.read_vec(src.len() - 128, 128);
    if tail.len() < 128 || &tail[0..3] != b"TAG" {
        return tags;
    }
    let field = |b: &[u8]| {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        text::clean(&text::legacy(&b[..end]))
    };
    tags.title = field(&tail[3..33]);
    tags.artist = field(&tail[33..63]);
    tags.album = field(&tail[63..93]);
    tags
}

pub fn has_id3v1(src: &mut dyn Source) -> bool {
    if src.len() < 128 {
        return false;
    }
    let mut t = [0u8; 3];
    src.read_at(src.len() - 128, &mut t);
    &t == b"TAG"
}

/// Исполнитель и название из имени файла: «01 - Исполнитель - Песня.mp3».
pub fn from_name(name: &str) -> (String, String) {
    let base = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    let base: String = base.replace('_', " ");
    let base = base.trim();
    let strip_number = |s: &str| -> String {
        let t = s.trim_start_matches(|c: char| c.is_ascii_digit());
        if t.len() != s.len() {
            let t = t.trim_start_matches(['.', ' ', '-', ')']);
            if !t.is_empty() {
                return String::from(t.trim());
            }
        }
        String::from(s.trim())
    };
    let mut parts: Vec<&str> = Vec::new();
    for sep in [" - ", " – ", " — "] {
        if base.contains(sep) {
            parts = base.split(sep).collect();
            break;
        }
    }
    if parts.len() >= 2 {
        let mut i = 0;
        // «01 - Исполнитель - Песня»: первая часть — номер.
        if parts.len() >= 3 && parts[0].trim().chars().all(|c| c.is_ascii_digit()) {
            i = 1;
        }
        let artist = strip_number(parts[i]);
        let title = parts[i + 1..].join(" - ");
        return (artist, String::from(title.trim()));
    }
    (String::new(), strip_number(base))
}

// --- MP3 ---

#[derive(Clone, Debug, PartialEq)]
pub struct Mp3Info {
    pub sample_rate: u32,
    pub channels: u8,
    pub bitrate_kbps: u32,
    pub duration_ms: u32,
    /// Первый кадр со звуком (смещение в файле).
    pub audio_start: u32,
    pub audio_end: u32,
    /// Оглавление Xing для перемотки VBR.
    pub toc: Option<[u8; 100]>,
}

const BITRATES_V1: [u32; 15] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];
const BITRATES_V2: [u32; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

#[derive(Clone, Copy, Debug)]
struct FrameHeader {
    mpeg1: bool,
    sample_rate: u32,
    bitrate: u32,
    mono: bool,
    len: u32,
    samples: u32,
}

fn frame_header(b: &[u8]) -> Option<FrameHeader> {
    if b.len() < 4 || b[0] != 0xFF || b[1] & 0xE0 != 0xE0 {
        return None;
    }
    let version = (b[1] >> 3) & 3; // 0: 2.5, 2: 2, 3: 1
    let layer = (b[1] >> 1) & 3;
    if version == 1 || layer != 1 {
        return None; // только Layer III
    }
    let br_index = (b[2] >> 4) as usize;
    let sr_index = ((b[2] >> 2) & 3) as usize;
    if br_index == 0 || br_index == 15 || sr_index == 3 {
        return None;
    }
    let mpeg1 = version == 3;
    let bitrate = if mpeg1 { BITRATES_V1[br_index] } else { BITRATES_V2[br_index] };
    let base = [44100, 48000, 32000][sr_index];
    let sample_rate = match version {
        3 => base,
        2 => base / 2,
        _ => base / 4,
    };
    let pad = ((b[2] >> 1) & 1) as u32;
    let samples = if mpeg1 { 1152 } else { 576 };
    let len = samples / 8 * bitrate * 1000 / sample_rate + pad;
    Some(FrameHeader { mpeg1, sample_rate, bitrate, mono: (b[3] >> 6) == 3, len, samples })
}

/// Первый настоящий кадр в буфере: за ним должен идти ещё один такой же.
/// Нужен после перемотки, чтобы декодер начал с границы кадра.
pub fn find_frame(buf: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i + 4 <= buf.len() {
        if let Some(h) = frame_header(&buf[i..]) {
            let next = i + h.len as usize;
            if next + 4 > buf.len() {
                return Some(i);
            }
            if let Some(n) = frame_header(&buf[next..]) {
                if n.sample_rate == h.sample_rate {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// Ищет первый настоящий кадр и считает длительность.
pub fn mp3_info(src: &mut dyn Source) -> Option<Mp3Info> {
    let start = audio_start(src);
    let audio_end = if has_id3v1(src) { src.len() - 128 } else { src.len() } as u32;
    let buf = src.read_vec(start as u64, 64 * 1024);
    let mut i = 0;
    while i + 4 <= buf.len() {
        let Some(h) = frame_header(&buf[i..]) else {
            i += 1;
            continue;
        };
        // Проверяем, что следующий кадр начинается там, где должен.
        let next = i + h.len as usize;
        if next + 4 <= buf.len() {
            match frame_header(&buf[next..]) {
                Some(n) if n.sample_rate == h.sample_rate => {}
                _ => {
                    i += 1;
                    continue;
                }
            }
        }
        let frame_start = start + i as u32;
        let side = match (h.mpeg1, h.mono) {
            (true, false) => 32,
            (true, true) => 17,
            (false, false) => 17,
            (false, true) => 9,
        };
        let x = i + 4 + side;
        let mut frames = None;
        let mut bytes = None;
        let mut toc = None;
        if x + 8 <= buf.len() && (&buf[x..x + 4] == b"Xing" || &buf[x..x + 4] == b"Info") {
            let flags = be32(&buf[x + 4..]);
            let mut p = x + 8;
            if flags & 1 != 0 && p + 4 <= buf.len() {
                frames = Some(be32(&buf[p..]));
                p += 4;
            }
            if flags & 2 != 0 && p + 4 <= buf.len() {
                bytes = Some(be32(&buf[p..]));
                p += 4;
            }
            if flags & 4 != 0 && p + 100 <= buf.len() {
                let mut t = [0u8; 100];
                t.copy_from_slice(&buf[p..p + 100]);
                toc = Some(t);
            }
        } else if i + 36 + 18 <= buf.len() && &buf[i + 36..i + 40] == b"VBRI" {
            bytes = Some(be32(&buf[i + 36 + 10..]));
            frames = Some(be32(&buf[i + 36 + 14..]));
        }
        let audio_bytes = audio_end.saturating_sub(frame_start);
        let (duration_ms, bitrate_kbps) = match frames {
            Some(f) if f > 0 => {
                let ms = (f as u64 * h.samples as u64 * 1000 / h.sample_rate as u64) as u32;
                let b = bytes.unwrap_or(audio_bytes);
                let kbps = if ms > 0 { (b as u64 * 8 / ms as u64) as u32 } else { h.bitrate };
                (ms, kbps)
            }
            _ => ((audio_bytes as u64 * 8 / h.bitrate as u64) as u32, h.bitrate),
        };
        return Some(Mp3Info {
            sample_rate: h.sample_rate,
            channels: if h.mono { 1 } else { 2 },
            bitrate_kbps,
            duration_ms,
            audio_start: frame_start,
            audio_end,
            toc,
        });
    }
    None
}

impl Mp3Info {
    /// Смещение в файле для перемотки на `ms`.
    pub fn seek_offset(&self, ms: u32) -> u32 {
        let total = self.audio_end.saturating_sub(self.audio_start) as u64;
        if self.duration_ms == 0 {
            return self.audio_start;
        }
        let ms = ms.min(self.duration_ms);
        let rel = match &self.toc {
            Some(toc) => {
                let pct = ms as f32 * 100.0 / self.duration_ms as f32;
                let a = (pct as usize).min(99);
                let fa = toc[a] as f32;
                let fb = if a < 99 { toc[a + 1] as f32 } else { 256.0 };
                let f = fa + (fb - fa) * (pct - a as f32);
                (f / 256.0 * total as f32) as u64
            }
            None => total * ms as u64 / self.duration_ms as u64,
        };
        self.audio_start + rel.min(total) as u32
    }
}

// --- WAV ---

#[derive(Clone, Debug, PartialEq)]
pub struct WavInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits: u16,
    pub data_offset: u32,
    pub data_len: u32,
    pub duration_ms: u32,
}

pub fn wav_info(src: &mut dyn Source) -> Option<WavInfo> {
    let head = src.read_vec(0, 12);
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12u64;
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    for _ in 0..32 {
        let ch = src.read_vec(pos, 8);
        if ch.len() < 8 {
            return None;
        }
        let size = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
        if &ch[0..4] == b"fmt " {
            let f = src.read_vec(pos + 8, 16);
            if f.len() < 16 {
                return None;
            }
            let format = u16::from_le_bytes([f[0], f[1]]);
            let channels = u16::from_le_bytes([f[2], f[3]]);
            let rate = u32::from_le_bytes([f[4], f[5], f[6], f[7]]);
            let bits = u16::from_le_bytes([f[14], f[15]]);
            fmt = Some((format, channels, rate, bits));
        } else if &ch[0..4] == b"data" {
            let (format, channels, rate, bits) = fmt?;
            // Только обычный PCM 16 бит: другое PSP без перекодирования не сыграет.
            if !(format == 1 || format == 0xFFFE) || bits != 16 || channels == 0 || channels > 2 || rate == 0 {
                return None;
            }
            let data_len = size.min((src.len() - pos - 8) as u32);
            let frame = channels as u32 * 2;
            return Some(WavInfo {
                sample_rate: rate,
                channels,
                bits,
                data_offset: (pos + 8) as u32,
                data_len,
                duration_ms: (data_len as u64 / frame as u64 * 1000 / rate as u64) as u32,
            });
        }
        pos += 8 + size as u64 + (size & 1) as u64;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn frame(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut f = id.to_vec();
        f.extend_from_slice(&(body.len() as u32).to_be_bytes());
        f.extend_from_slice(&[0, 0]);
        f.extend_from_slice(body);
        f
    }

    fn tag(frames: &[Vec<u8>]) -> Vec<u8> {
        let body: Vec<u8> = frames.concat();
        let n = body.len() as u32;
        let mut t = b"ID3\x03\x00\x00".to_vec();
        t.extend_from_slice(&[
            ((n >> 21) & 0x7F) as u8,
            ((n >> 14) & 0x7F) as u8,
            ((n >> 7) & 0x7F) as u8,
            (n & 0x7F) as u8,
        ]);
        t.extend_from_slice(&body);
        t
    }

    #[test]
    fn reads_id3v2_frames_and_cover() {
        let mut apic = vec![0u8];
        apic.extend_from_slice(b"image/jpeg\0");
        apic.push(3);
        apic.extend_from_slice(b"\0");
        apic.extend_from_slice(&[0xFF, 0xD8, 0xFF, 0xE0]);
        let mut title = vec![1u8, 0xFF, 0xFE];
        for u in "Кино".encode_utf16() {
            title.extend_from_slice(&u.to_le_bytes());
        }
        let file = tag(&[
            frame(b"APIC", &apic),
            frame(b"TIT2", &title),
            frame(b"TPE1", &[0, 0xC2, 0xE8, 0xEA, 0xF2, 0xEE, 0xF0]),
            frame(b"TALB", b"\x03Album"),
        ]);
        let mut src = file.as_slice();
        let t = read_id3v2(&mut src);
        assert_eq!(t.title, "Кино");
        assert_eq!(t.artist, "Виктор");
        assert_eq!(t.album, "Album");
        let c = t.cover.unwrap();
        assert_eq!(c.read(&mut file.as_slice()), vec![0xFF, 0xD8, 0xFF, 0xE0]);
    }

    #[test]
    fn names() {
        assert_eq!(from_name("01 - Кино - Группа крови.mp3"), ("Кино".into(), "Группа крови".into()));
        assert_eq!(from_name("Artist - Song.mp3"), ("Artist".into(), "Song".into()));
        assert_eq!(from_name("03. Track_name.mp3"), ("".into(), "Track name".into()));
    }

    #[test]
    fn mp3_cbr_duration() {
        // 128 кбит/с, 44,1 кГц, стерео: кадр 417/418 байт.
        let mut file = Vec::new();
        for i in 0..200 {
            let pad = if i % 3 == 0 { 0x02 } else { 0 };
            let len = 417 + if pad != 0 { 1 } else { 0 };
            let mut f = vec![0u8; len];
            f[0] = 0xFF;
            f[1] = 0xFB;
            f[2] = 0x90 | pad;
            f[3] = 0x00;
            file.extend_from_slice(&f);
        }
        let info = mp3_info(&mut file.as_slice()).unwrap();
        assert_eq!(info.sample_rate, 44100);
        assert_eq!(info.bitrate_kbps, 128);
        assert!((info.duration_ms as i32 - 5224).abs() < 30, "{}", info.duration_ms);
        assert_eq!(info.seek_offset(0), 0);
    }
}
