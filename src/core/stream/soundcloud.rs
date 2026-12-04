//! SoundCloud на чистом Rust: поиск, загрузка трека в локальный кэш и сохранение в библиотеку.
//!
//! Клиент `api-v2` живёт в [`api`]. SoundCloud отдаёт большинство треков сегментами HLS,
//! поэтому трек целиком скачивается в кэш и играет как локальный файл с полной перемоткой.
//! Треки SoundCloud едут по очереди в `QueueSource::Ytm` с идентификатором `sc:<id>`:
//! так они используют общий resolver, предзагрузку следующего трека и повтор при ошибке.

mod api;

use self::api::Api;
use crate::config::app_data_dir;
use crate::core::stream::youtube::ResolvedSource;
use crate::core::types::{TrackSource, YtTrackItem};
use crossbeam_channel::{Receiver, Sender, bounded};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, Tag};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

pub const ID_PREFIX: &str = "sc:";
pub const SAVE_FOLDER: &str = "SoundCloud";
const CACHE_LIMIT_BYTES: u64 = 1 << 30;
const COVER_LIMIT_BYTES: u64 = 4 << 20;
const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "opus", "ogg", "aac", "webm", "flac", "wav"];
pub fn is_soundcloud(item: &YtTrackItem) -> bool {
    item.id.starts_with(ID_PREFIX)
}

pub fn is_soundcloud_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw.trim()) else {
        return false;
    };
    matches!(url.scheme(), "https" | "http")
        && matches!(
            url.host_str(),
            Some(
                "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com" | "on.soundcloud.com"
            )
        )
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// SoundCloud по умолчанию отдаёт обложку 100×100: берём вариант 500×500.
fn large_artwork(url: &str) -> String {
    for small in ["-large.", "-t300x300.", "-badge.", "-small."] {
        if url.contains(small) {
            return url.replacen(small, "-t500x500.", 1);
        }
    }
    url.to_owned()
}

static API: LazyLock<Api> =
    LazyLock::new(|| Api::production(app_data_dir().join("soundcloud_client_id")));

/// Поиск по тексту или открытие ссылки на трек, плейлист или профиль SoundCloud.
pub fn search(query: &str) -> Result<Vec<YtTrackItem>, String> {
    API.search(query)
}

/// Популярные треки для пустой вкладки.
pub fn popular() -> Result<Vec<YtTrackItem>, String> {
    API.popular()
}

pub fn cache_dir() -> PathBuf {
    app_data_dir().join("cache").join("soundcloud")
}

fn cache_stem(item: &YtTrackItem) -> Option<String> {
    let id = item.id.strip_prefix(ID_PREFIX)?;
    valid_id(id).then(|| format!("sc-{id}"))
}

fn find_with_stem(dir: &Path, stem: &str) -> Option<PathBuf> {
    AUDIO_EXTS
        .iter()
        .map(|ext| dir.join(format!("{stem}.{ext}")))
        .find(|path| fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() > 0))
}

// Один и тот же трек может одновременно запросить воспроизведение, предзагрузка и сердечко.
static DOWNLOADS: LazyLock<Mutex<HashMap<String, Arc<Mutex<()>>>>> = LazyLock::new(Mutex::default);

fn download_lock(stem: &str) -> Arc<Mutex<()>> {
    DOWNLOADS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .entry(stem.to_owned())
        .or_default()
        .clone()
}

pub fn resolve(item: &YtTrackItem) -> Result<ResolvedSource, String> {
    resolve_in(item, &cache_dir(), download)
}

fn resolve_in(
    item: &YtTrackItem,
    dir: &Path,
    fetch: impl FnOnce(&YtTrackItem, &Path, &str) -> Result<PathBuf, String>,
) -> Result<ResolvedSource, String> {
    let Some(stem) = cache_stem(item).filter(|_| is_soundcloud_url(&item.webpage_url)) else {
        return Err("Некорректная ссылка SoundCloud".into());
    };
    let lock = download_lock(&stem);
    let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = match find_with_stem(dir, &stem) {
        Some(path) => {
            // Свежая дата защищает недавно игравший трек от очистки кэша.
            if let Ok(file) = fs::File::options().append(true).open(&path) {
                let _ = file.set_modified(SystemTime::now());
            }
            path
        }
        None => {
            fs::create_dir_all(dir)
                .map_err(|error| format!("Кэш SoundCloud недоступен: {error}"))?;
            let path = fetch(item, dir, &stem)?;
            write_tags(&path, item);
            evict(dir, CACHE_LIMIT_BYTES, &path);
            path
        }
    };
    Ok(ResolvedSource {
        item: item.clone(),
        source: TrackSource::Local(path),
        duration_ms: item.duration_ms,
    })
}

fn download(item: &YtTrackItem, dir: &Path, stem: &str) -> Result<PathBuf, String> {
    API.download(item, dir, stem)
}

/// Теги делают файл полноценным треком библиотеки: название, исполнитель и обложка.
fn write_tags(path: &Path, item: &YtTrackItem) {
    let cover = item.thumbnail.as_deref().and_then(fetch_cover);
    apply_tags(path, item, cover);
}

fn apply_tags(path: &Path, item: &YtTrackItem, cover: Option<Vec<u8>>) {
    let Ok(mut tagged) = Probe::open(path).and_then(|probe| probe.read()) else {
        return;
    };
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tagged.primary_tag_type()));
    }
    let Some(tag) = tagged.primary_tag_mut() else {
        return;
    };
    tag.set_title(item.title.clone());
    tag.set_artist(item.artist.clone());
    if tag.album().is_none() {
        tag.set_album("SoundCloud".into());
    }
    tag.set_comment(item.webpage_url.clone());
    if tag.pictures().is_empty()
        && let Some(bytes) = cover
        && let Ok(mut picture) = Picture::from_reader(&mut bytes.as_slice())
    {
        picture.set_pic_type(PictureType::CoverFront);
        tag.push_picture(picture);
    }
    let _ = tagged.save_to_path(path, WriteOptions::default());
}

fn fetch_cover(url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("https://") {
        return None;
    }
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .user_agent("term-player/0.1")
        .build()
        .new_agent();
    let mut response = agent.get(url).call().ok()?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(COVER_LIMIT_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(bytes)
}

/// Удаляет самые давние файлы кэша сверх лимита, не трогая только что полученный.
fn evict(dir: &Path, limit: u64, keep: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file().then(|| {
                (
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                    entry.path(),
                )
            })
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if path != keep && fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

/// Корень для сохранённых треков: первая папка библиотеки или «Музыка» пользователя.
pub fn save_root(roots: &[PathBuf]) -> PathBuf {
    if let Some(root) = roots.iter().find(|root| root.is_dir()) {
        return root.clone();
    }
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.filter(|home| !home.is_empty())
        .map(|home| PathBuf::from(home).join("Music"))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn save_folder(roots: &[PathBuf]) -> PathBuf {
    save_root(roots).join(SAVE_FOLDER)
}

pub fn file_stem(item: &YtTrackItem) -> String {
    sanitize_file_name(&format!("{} - {}", item.artist, item.title))
}

fn sanitize_file_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut name: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| c == '.' || c == ' ')
        .chars()
        .take(150)
        .collect();
    name = name.trim_end_matches(['.', ' ']).to_owned();
    if name.is_empty() {
        return "SoundCloud track".into();
    }
    let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit());
    if reserved {
        name.insert(0, '_');
    }
    name
}

pub fn saved_path(folder: &Path, item: &YtTrackItem) -> Option<PathBuf> {
    find_with_stem(folder, &file_stem(item))
}

pub fn save(item: &YtTrackItem, folder: &Path) -> Result<PathBuf, String> {
    save_with(item, folder, resolve)
}

fn save_with(
    item: &YtTrackItem,
    folder: &Path,
    resolve: impl FnOnce(&YtTrackItem) -> Result<ResolvedSource, String>,
) -> Result<PathBuf, String> {
    if let Some(path) = saved_path(folder, item) {
        return Ok(path);
    }
    let TrackSource::Local(cached) = resolve(item)?.source else {
        return Err("SoundCloud не вернул файл".into());
    };
    let ext = cached
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("mp3")
        .to_ascii_lowercase();
    fs::create_dir_all(folder)
        .map_err(|error| format!("Не удалось создать {}: {error}", folder.display()))?;
    let dest = folder.join(format!("{}.{ext}", file_stem(item)));
    let temp = folder.join(format!(".{}.{ext}.part", file_stem(item)));
    fs::copy(&cached, &temp)
        .and_then(|_| fs::rename(&temp, &dest))
        .map_err(|error| {
            let _ = fs::remove_file(&temp);
            format!("Не удалось сохранить трек: {error}")
        })?;
    Ok(dest)
}

pub enum ScRequest {
    Search {
        request_id: u64,
        query: String,
        save_folder: PathBuf,
    },
    Popular {
        request_id: u64,
        save_folder: PathBuf,
    },
    Save {
        item: YtTrackItem,
        save_folder: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct ScTrack {
    pub item: YtTrackItem,
    pub saved: Option<PathBuf>,
}

#[derive(Debug)]
pub enum ScResponse {
    Search {
        request_id: u64,
        result: Result<Vec<ScTrack>, String>,
    },
    Saved {
        item: YtTrackItem,
        result: Result<PathBuf, String>,
    },
}

/// Поиск и сохранение идут в отдельных потоках: долгая загрузка не задерживает поиск.
pub fn spawn_worker() -> (Sender<ScRequest>, Receiver<ScResponse>) {
    let (request_tx, request_rx) = bounded::<ScRequest>(32);
    let (response_tx, response_rx) = bounded::<ScResponse>(32);
    let (search_tx, search_rx) = bounded::<(u64, Option<String>, PathBuf)>(8);
    let (save_tx, save_rx) = bounded::<(YtTrackItem, PathBuf)>(32);

    let responses = response_tx.clone();
    let _ = std::thread::Builder::new()
        .name("soundcloud-search".into())
        .spawn(move || {
            while let Ok(mut request) = search_rx.recv() {
                while let Ok(newer) = search_rx.try_recv() {
                    request = newer;
                }
                let (request_id, query, folder) = request;
                let found = match &query {
                    Some(query) => search(query),
                    None => popular(),
                };
                let result = found.map(|items| {
                    items
                        .into_iter()
                        .map(|item| ScTrack {
                            saved: saved_path(&folder, &item),
                            item,
                        })
                        .collect()
                });
                if responses
                    .send(ScResponse::Search { request_id, result })
                    .is_err()
                {
                    break;
                }
            }
        });
    let _ = std::thread::Builder::new()
        .name("soundcloud-save".into())
        .spawn(move || {
            while let Ok((item, folder)) = save_rx.recv() {
                let result = save(&item, &folder);
                if response_tx
                    .send(ScResponse::Saved { item, result })
                    .is_err()
                {
                    break;
                }
            }
        });
    let _ = std::thread::Builder::new()
        .name("soundcloud-router".into())
        .spawn(move || {
            while let Ok(request) = request_rx.recv() {
                let sent = match request {
                    ScRequest::Search {
                        request_id,
                        query,
                        save_folder,
                    } => search_tx
                        .send((request_id, Some(query), save_folder))
                        .is_ok(),
                    ScRequest::Popular {
                        request_id,
                        save_folder,
                    } => search_tx.send((request_id, None, save_folder)).is_ok(),
                    ScRequest::Save { item, save_folder } => {
                        save_tx.send((item, save_folder)).is_ok()
                    }
                };
                if !sent {
                    break;
                }
            }
        });
    (request_tx, response_rx)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::core::library::tests::TestLibrary;

    pub(crate) fn track(id: &str, title: &str) -> YtTrackItem {
        YtTrackItem {
            id: format!("{ID_PREFIX}{id}"),
            title: title.into(),
            artist: "Artist".into(),
            webpage_url: format!("https://soundcloud.com/artist/{id}"),
            duration_ms: Some(1000),
            thumbnail: None,
        }
    }

    #[test]
    fn only_soundcloud_hosts_count_as_soundcloud_links() {
        assert!(is_soundcloud_url("https://soundcloud.com/a/b"));
        assert!(is_soundcloud_url("https://on.soundcloud.com/xyz"));
        assert!(!is_soundcloud_url("https://evil.example/soundcloud.com"));
        assert!(!is_soundcloud_url("https://soundcloud.com.evil.example/a"));
        assert!(!is_soundcloud_url("file:///etc/passwd"));
        assert_eq!(
            large_artwork("https://i1.sndcdn.com/artworks-abc-large.jpg"),
            "https://i1.sndcdn.com/artworks-abc-t500x500.jpg"
        );
    }

    #[test]
    fn file_names_are_safe_on_every_platform() {
        assert_eq!(sanitize_file_name("AC/DC: \"Live\"?"), "AC_DC_ _Live__");
        assert_eq!(sanitize_file_name("  ..  "), "SoundCloud track");
        assert_eq!(sanitize_file_name("con"), "_con");
        assert_eq!(sanitize_file_name("COM1.mix"), "_COM1.mix");
        assert_eq!(sanitize_file_name("trail. . "), "trail");
        assert_eq!(sanitize_file_name(&"я".repeat(400)).chars().count(), 150);
    }

    #[test]
    fn cached_track_is_reused_and_saved_once_into_the_library() {
        let fixture = TestLibrary::new();
        let cache = fixture.0.join("cache");
        let library = fixture.0.join("music").join(SAVE_FOLDER);
        let item = track("42", "Song");
        let fetched = std::cell::Cell::new(0);
        let fetch = |_: &YtTrackItem, dir: &Path, stem: &str| {
            fetched.set(fetched.get() + 1);
            let path = dir.join(format!("{stem}.mp3"));
            fs::write(&path, b"audio").unwrap();
            Ok(path)
        };
        let first = resolve_in(&item, &cache, fetch).unwrap();
        let second = resolve_in(&item, &cache, |_: &YtTrackItem, _: &Path, _: &str| {
            Err("второй загрузки быть не должно".into())
        })
        .unwrap();
        assert_eq!(fetched.get(), 1);
        assert_eq!(first.source, second.source);
        assert_eq!(first.source, TrackSource::Local(cache.join("sc-42.mp3")));

        assert_eq!(saved_path(&library, &item), None);
        let saved = save_with(&item, &library, |item| resolve_in(item, &cache, fetch)).unwrap();
        assert_eq!(saved, library.join("Artist - Song.mp3"));
        assert_eq!(fs::read(&saved).unwrap(), b"audio");
        assert_eq!(saved_path(&library, &item), Some(saved.clone()));
        let again = save_with(&item, &library, |_| Err("уже сохранено".into())).unwrap();
        assert_eq!(again, saved);
        assert_eq!(
            fs::read_dir(&library).unwrap().count(),
            1,
            "без временных файлов"
        );
    }

    #[test]
    fn invalid_items_never_reach_the_downloader() {
        let fixture = TestLibrary::new();
        let mut item = track("1", "x");
        item.webpage_url = "https://example.com/1".into();
        let never = |_: &YtTrackItem, _: &Path, _: &str| -> Result<PathBuf, String> {
            panic!("загрузчик вызван")
        };
        assert!(resolve_in(&item, &fixture.0, never).is_err());
        let mut item = track("1", "x");
        item.id = "sc:../../etc".into();
        assert!(resolve_in(&item, &fixture.0, never).is_err());
    }

    #[test]
    fn eviction_drops_the_oldest_files_but_keeps_the_new_one() {
        let fixture = TestLibrary::new();
        let dir = fixture.0.join("cache");
        fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        let mut paths = Vec::new();
        for (index, age) in [30, 20, 10].into_iter().enumerate() {
            let path = dir.join(format!("sc-{index}.mp3"));
            fs::write(&path, [0u8; 10]).unwrap();
            fs::File::options()
                .append(true)
                .open(&path)
                .unwrap()
                .set_modified(now - Duration::from_secs(age))
                .unwrap();
            paths.push(path);
        }
        evict(&dir, 20, &paths[0]);
        assert!(paths[0].exists(), "только что скачанный файл остаётся");
        assert!(!paths[1].exists());
        assert!(paths[2].exists());
    }
}
