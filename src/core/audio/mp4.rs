//! Длительность фрагментированного MP4 (fMP4): HLS-AAC SoundCloud, DASH-аудио YouTube.
//!
//! В таком файле `moov` описывает лишь начало, а остальные сэмплы лежат во фрагментах
//! `moof`. Symphonia берёт длительность из `moov` и видит только первый фрагмент,
//! поэтому здесь сэмплы всех фрагментов суммируются напрямую. Аудиоданные (`mdat`)
//! пропускаются через seek, читаются только служебные блоки.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const MAX_BOX: u64 = 16 << 20;

pub fn is_mp4_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "m4a" | "mp4" | "m4b" | "aac"
    )
}

/// Полная длительность файла, если он фрагментирован; для обычного MP4 — `None`.
pub fn fragmented_duration_ms(path: &Path) -> Option<u64> {
    let file = File::open(path).ok()?;
    fragmented_duration(BufReader::new(file))
}

#[derive(Default)]
struct Scan {
    timescale: u64,
    default_duration: u64,
    fragment_duration: Option<u64>,
    ticks: u64,
    fragmented: bool,
}

fn fragmented_duration(mut reader: impl Read + Seek) -> Option<u64> {
    let mut scan = Scan::default();
    let end = reader.seek(SeekFrom::End(0)).ok()?;
    reader.seek(SeekFrom::Start(0)).ok()?;
    let mut position = 0;
    while position + 8 <= end {
        let (kind, header, size) = read_header(&mut reader, end - position)?;
        let body = size - header;
        match &kind {
            b"moov" | b"moof" if body <= MAX_BOX => {
                let mut bytes = vec![0; body as usize];
                reader.read_exact(&mut bytes).ok()?;
                if &kind == b"moov" {
                    parse_moov(&bytes, &mut scan);
                } else {
                    scan.fragmented = true;
                    parse_container(&bytes, &mut scan, parse_moof_child);
                }
            }
            _ => {
                reader.seek(SeekFrom::Current(body as i64)).ok()?;
            }
        }
        position += size;
    }
    if !scan.fragmented || scan.timescale == 0 {
        return None;
    }
    let ticks = scan
        .fragment_duration
        .filter(|ticks| *ticks > 0)
        .unwrap_or(scan.ticks);
    (ticks > 0).then(|| (ticks as u128 * 1000 / scan.timescale as u128) as u64)
}

fn read_header(reader: &mut impl Read, remaining: u64) -> Option<([u8; 4], u64, u64)> {
    let mut head = [0u8; 8];
    reader.read_exact(&mut head).ok()?;
    let kind = [head[4], head[5], head[6], head[7]];
    let (header, size) = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
        0 => (8, remaining),
        1 => {
            let mut large = [0u8; 8];
            reader.read_exact(&mut large).ok()?;
            (16, u64::from_be_bytes(large))
        }
        size => (8, u64::from(size)),
    };
    (size >= header && size <= remaining).then_some((kind, header, size))
}

/// Обходит дочерние блоки, вызывая `visit(тип, содержимое)`.
fn children(mut bytes: &[u8], mut visit: impl FnMut(&[u8; 4], &[u8])) {
    while bytes.len() >= 8 {
        let size = be32(bytes, 0) as usize;
        let kind = [bytes[4], bytes[5], bytes[6], bytes[7]];
        let (header, size) = match size {
            0 => (8, bytes.len()),
            1 if bytes.len() >= 16 => (16, be64(bytes, 8) as usize),
            size => (8, size),
        };
        if size < header || size > bytes.len() {
            return;
        }
        visit(&kind, &bytes[header..size]);
        bytes = &bytes[size..];
    }
}

fn parse_container(bytes: &[u8], scan: &mut Scan, visit: fn(&[u8; 4], &[u8], &mut Scan)) {
    children(bytes, |kind, body| visit(kind, body, scan));
}

fn parse_moov(bytes: &[u8], scan: &mut Scan) {
    children(bytes, |kind, body| match kind {
        b"trak" if scan.timescale == 0 => {
            children(body, |kind, body| {
                if kind == b"mdia" {
                    children(body, |kind, body| {
                        if kind == b"mdhd" && body.len() >= 24 {
                            let offset = if body[0] == 1 { 20 } else { 12 };
                            scan.timescale = u64::from(be32(body, offset));
                        }
                    });
                }
            });
        }
        b"mvex" => children(body, |kind, body| match kind {
            b"mehd" if body.len() >= 8 => {
                scan.fragmented = true;
                scan.fragment_duration = Some(if body[0] == 1 && body.len() >= 12 {
                    be64(body, 4)
                } else {
                    u64::from(be32(body, 4))
                });
            }
            b"trex" if body.len() >= 20 => {
                scan.fragmented = true;
                scan.default_duration = u64::from(be32(body, 12));
            }
            _ => {}
        }),
        _ => {}
    });
}

fn parse_moof_child(kind: &[u8; 4], body: &[u8], scan: &mut Scan) {
    if kind != b"traf" {
        return;
    }
    let mut default_duration = scan.default_duration;
    children(body, |kind, body| match kind {
        b"tfhd" if body.len() >= 8 => {
            let flags = be32(body, 0) & 0x00ff_ffff;
            let mut offset = 8;
            if flags & 0x01 != 0 {
                offset += 8;
            }
            if flags & 0x02 != 0 {
                offset += 4;
            }
            if flags & 0x08 != 0 && body.len() >= offset + 4 {
                default_duration = u64::from(be32(body, offset));
            }
        }
        b"trun" if body.len() >= 8 => {
            let flags = be32(body, 0) & 0x00ff_ffff;
            let count = u64::from(be32(body, 4));
            if flags & 0x100 == 0 {
                scan.ticks += count * default_duration;
                return;
            }
            let mut offset =
                8 + if flags & 0x01 != 0 { 4 } else { 0 } + if flags & 0x04 != 0 { 4 } else { 0 };
            let stride = [0x100, 0x200, 0x400, 0x800]
                .iter()
                .filter(|bit| flags & **bit != 0)
                .count()
                * 4;
            for _ in 0..count {
                if body.len() < offset + 4 {
                    break;
                }
                scan.ticks += u64::from(be32(body, offset));
                offset += stride;
            }
        }
        _ => {}
    });
}

fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn be64(bytes: &[u8], at: usize) -> u64 {
    let mut value = [0u8; 8];
    value.copy_from_slice(&bytes[at..at + 8]);
    u64::from_be_bytes(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn mp4_box(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out
    }

    fn full(version_flags: u32, rest: &[u32]) -> Vec<u8> {
        std::iter::once(version_flags)
            .chain(rest.iter().copied())
            .flat_map(u32::to_be_bytes)
            .collect()
    }

    fn init(timescale: u32, trex_duration: u32) -> Vec<u8> {
        let mdhd = mp4_box(b"mdhd", &full(0, &[0, 0, timescale, 0, 0]));
        let trak = mp4_box(b"trak", &mp4_box(b"mdia", &mdhd));
        let mvex = mp4_box(
            b"mvex",
            &mp4_box(b"trex", &full(0, &[1, 1, trex_duration, 0, 0])),
        );
        let mut moov = trak;
        moov.extend(mvex);
        let mut file = mp4_box(b"ftyp", b"M4A isom");
        file.extend(mp4_box(b"moov", &moov));
        file
    }

    fn fragment(traf_children: Vec<Vec<u8>>, payload: usize) -> Vec<u8> {
        let mut out = mp4_box(b"moof", &mp4_box(b"traf", &traf_children.concat()));
        out.extend(mp4_box(b"mdat", &vec![0; payload]));
        out
    }

    #[test]
    fn sums_every_fragment_with_default_and_per_sample_durations() {
        let mut file = init(48_000, 1024);
        // 100 сэмплов по умолчанию из trex.
        file.extend(fragment(
            vec![
                mp4_box(b"tfhd", &full(0, &[1])),
                mp4_box(b"trun", &full(0, &[100])),
            ],
            64,
        ));
        // 50 сэмплов с длительностью из tfhd.
        file.extend(fragment(
            vec![
                mp4_box(b"tfhd", &full(0x08, &[1, 2048])),
                mp4_box(b"trun", &full(0x01, &[50, 0])),
            ],
            64,
        ));
        // 2 сэмпла с собственными длительностью и размером.
        file.extend(fragment(
            vec![
                mp4_box(b"tfhd", &full(0, &[1])),
                mp4_box(b"trun", &full(0x300, &[2, 480, 10, 960, 10])),
            ],
            64,
        ));
        let ticks = 100 * 1024 + 50 * 2048 + 480 + 960;
        assert_eq!(
            fragmented_duration(Cursor::new(file)),
            Some(ticks * 1000 / 48_000)
        );
    }

    #[test]
    fn mehd_wins_and_plain_files_are_left_to_symphonia() {
        let mdhd = mp4_box(b"mdhd", &full(0, &[0, 0, 1000, 0, 0]));
        let mvex = mp4_box(b"mvex", &mp4_box(b"mehd", &full(0, &[90_000])));
        let mut moov = mp4_box(b"trak", &mp4_box(b"mdia", &mdhd));
        moov.extend(mvex);
        assert_eq!(
            fragmented_duration(Cursor::new(mp4_box(b"moov", &moov))),
            Some(90_000)
        );

        let plain = mp4_box(b"moov", &mp4_box(b"trak", &mp4_box(b"mdia", &mdhd)));
        assert_eq!(fragmented_duration(Cursor::new(plain)), None);
        assert_eq!(fragmented_duration(Cursor::new(b"garbage!".to_vec())), None);
        assert_eq!(fragmented_duration(Cursor::new(Vec::new())), None);
    }
}
