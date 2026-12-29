//! mus-term для PSP: всё, что не зависит от приставки.
//! Тот же код собирается на компьютере для тестов и снимков экрана.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod app;
pub mod cover;
pub mod font;
pub mod gfx;
pub mod library;
pub mod mp3soft;
pub mod spectrum;
pub mod tags;
pub mod text;
pub mod theme;

/// Чтение файла кусками: на PSP это sceIo, в тестах — массив в памяти.
pub trait Source {
    fn len(&self) -> u64;
    /// Читает с позиции `offset`, возвращает сколько прочитано.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> usize;

    fn read_vec(&mut self, offset: u64, len: usize) -> alloc::vec::Vec<u8> {
        let len = len.min(self.len().saturating_sub(offset) as usize);
        let mut v = alloc::vec![0u8; len];
        let n = self.read_at(offset, &mut v);
        v.truncate(n);
        v
    }
}

impl Source for &[u8] {
    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> usize {
        let start = (offset as usize).min(<[u8]>::len(self));
        let n = buf.len().min(<[u8]>::len(self) - start);
        buf[..n].copy_from_slice(&self[start..start + n]);
        n
    }
}
