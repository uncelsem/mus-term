//! Полосы визуализатора из последних сэмплов: БПФ на 512 точек.

use alloc::vec::Vec;

pub const N: usize = 512;

pub struct Spectrum {
    cos: Vec<f32>,
    sin: Vec<f32>,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    smooth: Vec<f32>,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self::new()
    }
}

impl Spectrum {
    pub fn new() -> Self {
        let pi = core::f32::consts::PI;
        Spectrum {
            cos: (0..N / 2).map(|i| libm::cosf(-2.0 * pi * i as f32 / N as f32)).collect(),
            sin: (0..N / 2).map(|i| libm::sinf(-2.0 * pi * i as f32 / N as f32)).collect(),
            window: (0..N).map(|i| 0.5 - 0.5 * libm::cosf(2.0 * pi * i as f32 / (N - 1) as f32)).collect(),
            re: alloc::vec![0.0; N],
            im: alloc::vec![0.0; N],
            smooth: Vec::new(),
        }
    }

    /// `samples` — моно, не меньше N. Возвращает `count` полос от 0 до 1.
    pub fn bands(&mut self, samples: &[i16], rate: u32, count: usize) -> &[f32] {
        if self.smooth.len() != count {
            self.smooth = alloc::vec![0.0; count];
        }
        if samples.len() < N {
            for v in self.smooth.iter_mut() {
                *v *= 0.8;
            }
            return &self.smooth;
        }
        for i in 0..N {
            self.re[i] = samples[i] as f32 / 32768.0 * self.window[i];
            self.im[i] = 0.0;
        }
        // Перестановка с обратным порядком бит.
        let mut j = 0;
        for i in 1..N {
            let mut bit = N >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                self.re.swap(i, j);
                self.im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= N {
            let step = N / len;
            for start in (0..N).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = (self.cos[k * step], self.sin[k * step]);
                    let a = start + k;
                    let b = a + len / 2;
                    let tr = self.re[b] * wr - self.im[b] * wi;
                    let ti = self.re[b] * wi + self.im[b] * wr;
                    self.re[b] = self.re[a] - tr;
                    self.im[b] = self.im[a] - ti;
                    self.re[a] += tr;
                    self.im[a] += ti;
                }
            }
            len <<= 1;
        }
        let rate = rate.max(8000) as f32;
        let bins = N / 2;
        for i in 0..count {
            // Полосы по логарифмической шкале частот, от 40 Гц до 16 кГц.
            let f0 = 40.0 * libm::powf(16000.0 / 40.0, i as f32 / count as f32);
            let f1 = 40.0 * libm::powf(16000.0 / 40.0, (i + 1) as f32 / count as f32);
            let a = ((f0 / rate * N as f32) as usize).min(bins - 1);
            let b = ((f1 / rate * N as f32) as usize).max(a + 1).min(bins);
            let mut m = 0.0f32;
            for k in a..b {
                m = m.max(libm::sqrtf(self.re[k] * self.re[k] + self.im[k] * self.im[k]));
            }
            // В децибелы: тихие полосы тоже видны.
            let db = 20.0 * libm::log10f(m / (N as f32 / 4.0) + 1e-6);
            let v = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
            let s = &mut self.smooth[i];
            *s = if v > *s { v } else { *s * 0.82 + v * 0.18 };
        }
        &self.smooth
    }

    pub fn decay(&mut self) -> &[f32] {
        for v in self.smooth.iter_mut() {
            *v *= 0.8;
        }
        &self.smooth
    }
}
