//! Программный декодер MP3 для файлов не на 44,1 кГц:
//! аппаратный декодер PSP умеет только эту частоту.

use alloc::boxed::Box;
use alloc::vec::Vec;

use nanomp3_core::{DecodeError, Decoder, MAX_SAMPLES_PER_FRAME};

use crate::Source;

const WINDOW: usize = 16 * 1024;

pub struct SoftMp3 {
    dec: Box<Decoder>,
    buf: Vec<u8>,
    head: usize,
    /// Откуда в файле читать дальше.
    next: u64,
    end: u64,
    pcm: Box<[i16; MAX_SAMPLES_PER_FRAME]>,
    pub rate: u32,
    pub channels: usize,
}

impl SoftMp3 {
    /// `start` — граница кадра, `end` — конец звука (без ID3v1).
    pub fn new(start: u64, end: u64) -> SoftMp3 {
        SoftMp3 {
            dec: Box::new(Decoder::new()),
            buf: Vec::with_capacity(WINDOW),
            head: 0,
            next: start,
            end,
            pcm: Box::new([0; MAX_SAMPLES_PER_FRAME]),
            rate: 0,
            channels: 2,
        }
    }

    fn refill(&mut self, src: &mut dyn Source) {
        if self.head > 0 {
            self.buf.drain(..self.head);
            self.head = 0;
        }
        let want = WINDOW.saturating_sub(self.buf.len()).min(self.end.saturating_sub(self.next) as usize);
        if want == 0 {
            return;
        }
        let old = self.buf.len();
        self.buf.resize(old + want, 0);
        let n = src.read_at(self.next, &mut self.buf[old..]);
        self.buf.truncate(old + n);
        self.next += n as u64;
    }

    /// Следующий кадр: чередующиеся сэмплы. None — файл закончился.
    pub fn next_frame(&mut self, src: &mut dyn Source) -> Option<&[i16]> {
        for _ in 0..64 {
            if self.buf.len() - self.head < WINDOW / 2 {
                self.refill(src);
            }
            let data = &self.buf[self.head..];
            if data.is_empty() {
                return None;
            }
            let at_end = self.next >= self.end;
            let (used, result) = self.dec.decode(data, &mut self.pcm[..]);
            self.head += used.min(data.len());
            match result {
                Ok(info) if info.samples_produced > 0 => {
                    self.rate = info.sample_rate;
                    self.channels = info.channels.num() as usize;
                    let n = info.samples_produced * self.channels;
                    return Some(&self.pcm[..n]);
                }
                Ok(_) | Err(DecodeError::ReservoirUnavailable(_)) | Err(DecodeError::Corrupt(_)) => continue,
                Err(_) => {
                    if used == 0 || at_end {
                        return None;
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_generated_mp3() {
        // Файл из тестов на компьютере; если его нет, проверка пропускается.
        let Ok(path) = std::env::var("MUS_TERM_TEST_MP3") else { return };
        let data = std::fs::read(path).unwrap();
        let mut src = data.as_slice();
        let info = crate::tags::mp3_info(&mut src).unwrap();
        let mut d = SoftMp3::new(info.audio_start as u64, info.audio_end as u64);
        let mut frames = 0usize;
        while let Some(pcm) = d.next_frame(&mut src) {
            frames += pcm.len() / d.channels;
        }
        let secs = frames as f32 / d.rate as f32;
        assert!((secs * 1000.0 - info.duration_ms as f32).abs() < 200.0, "{} vs {}", secs, info.duration_ms);
    }
}
