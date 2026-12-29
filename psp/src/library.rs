//! Музыка на карте памяти: поиск файлов, теги, кэш, любимые.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::tags::{self, CoverRef};
use crate::text;
use crate::Source;

pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Файловая система: на PSP — sceIo, в тестах — обычная папка.
pub trait Fs {
    fn list(&mut self, dir: &str) -> Option<Vec<Entry>>;
    fn open(&mut self, path: &str) -> Option<Box<dyn Source>>;
    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        let mut f = self.open(path)?;
        let len = f.len() as usize;
        Some(f.read_vec(0, len))
    }
    fn write(&mut self, path: &str, data: &[u8]) -> bool;
    fn mkdir(&mut self, path: &str);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp3,
    Wav,
}

#[derive(Clone, Debug)]
pub struct Track {
    pub path: String,
    /// Папка относительно корня музыки, «Исполнитель/Альбом».
    pub folder: String,
    pub file: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u32,
    pub size: u64,
    pub kind: Kind,
    pub tagged: bool,
    pub cover: Option<CoverRef>,
}

impl Track {
    pub fn like_key(&self) -> String {
        format!("{}|{}", text::lower(&self.artist), text::lower(&self.title))
    }

    pub fn display(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} — {}", self.artist, self.title)
        }
    }
}

/// Где PSP хранит музыку: новые прошивки — MUSIC, старые — PSP/MUSIC, у PSP Go ещё ef0.
pub const ROOTS: [&str; 4] = ["ms0:/MUSIC", "ms0:/PSP/MUSIC", "ef0:/MUSIC", "ef0:/PSP/MUSIC"];
pub const DATA_DIR: &str = "ms0:/PSP/COMMON/mus-term";

#[derive(Default)]
pub struct Library {
    pub tracks: Vec<Track>,
    /// Картинка cover.jpg/folder.jpg для папки.
    pub folder_art: BTreeMap<String, String>,
    pub likes: BTreeSet<String>,
    pub roots_found: Vec<String>,
    next_tag: usize,
}

fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) => text::lower(&name[i + 1..]),
        None => String::new(),
    }
}

fn is_cover_name(name: &str) -> bool {
    let l = text::lower(name);
    let ext = ext_of(&l);
    if ext != "jpg" && ext != "jpeg" && ext != "png" {
        return false;
    }
    let stem = &l[..l.len() - ext.len() - 1];
    matches!(stem, "cover" | "folder" | "front" | "album" | "albumart" | "обложка")
        || stem.starts_with("albumart")
        || stem.starts_with("cover")
}

impl Library {
    /// Обходит папки с музыкой. Теги читаются потом, понемногу, чтобы список появился сразу.
    pub fn scan(fs: &mut dyn Fs, roots: &[&str]) -> Library {
        let mut lib = Library::default();
        for root in roots {
            if fs.list(root).is_none() {
                continue;
            }
            lib.roots_found.push(String::from(*root));
            let mut stack: Vec<(String, String, u32)> = alloc::vec![(String::from(*root), String::new(), 0)];
            while let Some((dir, rel, depth)) = stack.pop() {
                let Some(mut entries) = fs.list(&dir) else { continue };
                entries.sort_by(|a, b| text::sort_key(&a.name).cmp(&text::sort_key(&b.name)));
                let mut subdirs = Vec::new();
                for e in entries {
                    if e.name.starts_with('.') {
                        continue;
                    }
                    let path = format!("{}/{}", dir, e.name);
                    if e.is_dir {
                        if depth < 8 {
                            let r = if rel.is_empty() { e.name.clone() } else { format!("{}/{}", rel, e.name) };
                            subdirs.push((path, r, depth + 1));
                        }
                        continue;
                    }
                    let kind = match ext_of(&e.name).as_str() {
                        "mp3" => Kind::Mp3,
                        "wav" => Kind::Wav,
                        _ => {
                            if is_cover_name(&e.name) {
                                lib.folder_art.entry(rel.clone()).or_insert(path);
                            }
                            continue;
                        }
                    };
                    let (artist, title) = tags::from_name(&e.name);
                    lib.tracks.push(Track {
                        path,
                        folder: rel.clone(),
                        file: e.name.clone(),
                        title,
                        artist,
                        album: String::new(),
                        duration_ms: 0,
                        size: e.size,
                        kind,
                        tagged: false,
                        cover: None,
                    });
                }
                // В стек в обратном порядке, чтобы папки шли по алфавиту.
                stack.extend(subdirs.into_iter().rev());
            }
        }
        lib
    }

    /// Читает теги ещё нескольких треков. Возвращает true, когда прочитаны все.
    pub fn scan_tags_step(&mut self, fs: &mut dyn Fs, count: usize) -> bool {
        let mut done = 0;
        while self.next_tag < self.tracks.len() && done < count {
            let i = self.next_tag;
            self.next_tag += 1;
            if self.tracks[i].tagged {
                continue;
            }
            if let Some(mut src) = fs.open(&self.tracks[i].path.clone()) {
                read_tags(&mut self.tracks[i], src.as_mut());
            }
            self.tracks[i].tagged = true;
            done += 1;
        }
        self.next_tag >= self.tracks.len()
    }

    pub fn tags_progress(&self) -> (usize, usize) {
        (self.next_tag.min(self.tracks.len()), self.tracks.len())
    }

    pub fn tags_done(&self) -> bool {
        self.next_tag >= self.tracks.len()
    }

    /// Кэш тегов: строка на файл, поля через табуляцию.
    pub fn cache_text(&self) -> String {
        let mut out = String::from("mus-term-psp 1\n");
        let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        for t in self.tracks.iter().filter(|t| t.tagged) {
            let (co, cl, cu) = match t.cover {
                Some(c) => (c.offset, c.len, c.unsync as u8),
                None => (0, 0, 0),
            };
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                clean(&t.path),
                t.size,
                t.duration_ms,
                clean(&t.artist),
                clean(&t.title),
                clean(&t.album),
                co,
                cl,
                cu
            ));
        }
        out
    }

    pub fn apply_cache(&mut self, cache: &str) {
        let mut lines = cache.lines();
        if lines.next() != Some("mus-term-psp 1") {
            return;
        }
        let mut map: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for line in lines {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() == 9 {
                map.insert(f[0], f);
            }
        }
        for t in self.tracks.iter_mut() {
            let Some(f) = map.get(t.path.as_str()) else { continue };
            if f[1].parse::<u64>().ok() != Some(t.size) {
                continue;
            }
            t.duration_ms = f[2].parse().unwrap_or(0);
            if !f[3].is_empty() || !f[4].is_empty() {
                t.artist = f[3].to_string();
                t.title = f[4].to_string();
            }
            t.album = f[5].to_string();
            let len: u32 = f[7].parse().unwrap_or(0);
            t.cover = (len > 0).then(|| CoverRef { offset: f[6].parse().unwrap_or(0), len, unsync: f[8] == "1" });
            t.tagged = true;
        }
    }

    pub fn load_likes(&mut self, text: &str) {
        self.likes = text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).map(String::from).collect();
    }

    pub fn likes_text(&self) -> String {
        let mut s = String::new();
        for l in &self.likes {
            s.push_str(l);
            s.push('\n');
        }
        s
    }

    pub fn is_liked(&self, i: usize) -> bool {
        self.likes.contains(&self.tracks[i].like_key())
    }

    /// Ставит или снимает ♥. Возвращает новое состояние.
    pub fn toggle_like(&mut self, i: usize) -> bool {
        let key = self.tracks[i].like_key();
        if self.likes.remove(&key) {
            false
        } else {
            self.likes.insert(key);
            true
        }
    }

    /// Обложка: из тегов, иначе картинка в папке.
    pub fn cover_bytes(&self, fs: &mut dyn Fs, i: usize) -> Option<Vec<u8>> {
        let t = &self.tracks[i];
        if let Some(c) = t.cover {
            if (c.len as usize) <= crate::cover::MAX_BYTES {
                if let Some(mut src) = fs.open(&t.path) {
                    let data = c.read(src.as_mut());
                    if data.len() > 8 {
                        return Some(data);
                    }
                }
            }
        }
        let art = self.folder_art.get(&t.folder)?;
        fs.read(&art.clone())
    }
}

/// Теги и длительность одного файла.
pub fn read_tags(t: &mut Track, src: &mut dyn Source) {
    match t.kind {
        Kind::Mp3 => {
            let mut tg = tags::read_id3v2(src);
            if tg.title.is_empty() && tg.artist.is_empty() {
                let v1 = tags::read_id3v1(src);
                tg.title = v1.title;
                tg.artist = v1.artist;
                if tg.album.is_empty() {
                    tg.album = v1.album;
                }
            }
            if !tg.title.is_empty() {
                t.title = tg.title;
                if !tg.artist.is_empty() {
                    t.artist = tg.artist;
                }
            } else if !tg.artist.is_empty() {
                t.artist = tg.artist;
            }
            t.album = tg.album;
            t.cover = tg.cover;
            if let Some(info) = tags::mp3_info(src) {
                t.duration_ms = info.duration_ms;
            }
        }
        Kind::Wav => {
            if let Some(info) = tags::wav_info(src) {
                t.duration_ms = info.duration_ms;
            }
        }
    }
}
