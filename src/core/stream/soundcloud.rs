//! SoundCloud на чистом Rust: поиск, загрузка трека в локальный кэш и сохранение в библиотеку.
//!
//! Клиент `api-v2` живёт в [`api`]. SoundCloud отдаёт большинство треков сегментами HLS,
//! поэтому трек целиком скачивается в кэш и играет как локальный файл с полной перемоткой.
//! Треки SoundCloud едут по очереди в `QueueSource::Ytm` с идентификатором `sc:<id>`:
//! так они используют общий resolver, предзагрузку следующего трека и повтор при ошибке.

mod api;

use self::api::Api;
use crate::config::app_data_dir;
use crate::core::stream::youtube::{ResolvedSource, resolve_guest};
use crate::core::types::{TrackSource, YtTrackItem};
use crate::core::ytm::innertube::{self, MusicApi};
use crate::core::ytm::model::{BrowseTarget, YtmItem};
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
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

pub const ID_PREFIX: &str = "sc:";
pub const SAVE_FOLDER: &str = "SoundCloud";
pub const YOUTUBE_FOLDER: &str = "YouTube Music";
const CHUNK_BYTES: u64 = 4 << 20;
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

/// Плейлист или альбом SoundCloud: открывается по ссылке в той же сетке.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScPlaylist {
    pub url: String,
    pub title: String,
    pub author: String,
    pub track_count: u32,
    pub thumbnail: Option<String>,
    pub album: bool,
}

/// Плейлисты и треки по запросу или ссылке.
pub fn find(query: &str) -> Result<(Vec<ScPlaylist>, Vec<YtTrackItem>), String> {
    API.find(query)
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

/// Почему SoundCloud не отдал трек: его нельзя проиграть там (DRM, регион) или сбой.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum FetchError {
    Unplayable(String),
    Failed(String),
}

impl From<String> for FetchError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<&str> for FetchError {
    fn from(message: &str) -> Self {
        Self::Failed(message.into())
    }
}

/// Трек SoundCloud; если там его проиграть нельзя, та же песня берётся с YouTube Music.
pub fn resolve(item: &YtTrackItem) -> Result<ResolvedSource, String> {
    resolve_with(item, &cache_dir(), download, |item| {
        youtube_fallback(item, false)
    })
}

fn resolve_with(
    item: &YtTrackItem,
    dir: &Path,
    fetch: impl FnOnce(&YtTrackItem, &Path, &str) -> Result<PathBuf, FetchError>,
    fallback: impl FnOnce(&YtTrackItem) -> Result<ResolvedSource, String>,
) -> Result<ResolvedSource, String> {
    match resolve_in(item, dir, fetch) {
        Ok(resolved) => Ok(resolved),
        Err(FetchError::Failed(message)) => Err(message),
        Err(FetchError::Unplayable(reason)) => {
            fallback(item).map_err(|error| format!("{reason}. YouTube Music: {error}"))
        }
    }
}

/// Находит ту же песню на YouTube Music и оставляет треку название и обложку SoundCloud.
fn youtube_fallback(item: &YtTrackItem, for_saving: bool) -> Result<ResolvedSource, String> {
    let query = format!("{} {}", item.artist, item.title);
    let candidates = youtube_search(&query)?;
    let found = best_match(item, &candidates).ok_or("такого трека там нет")?;
    let mut resolved = resolve_guest(found, for_saving)?;
    if let TrackSource::HttpVod { cover_url, .. } = &mut resolved.source
        && item.thumbnail.is_some()
    {
        cover_url.clone_from(&item.thumbnail);
    }
    resolved.item = YtTrackItem {
        duration_ms: resolved.duration_ms.or(item.duration_ms),
        ..item.clone()
    };
    Ok(resolved)
}

/// Треки из поиска YouTube Music без входа в аккаунт.
pub fn youtube_search(query: &str) -> Result<Vec<YtTrackItem>, String> {
    let agent = innertube::agent();
    let cancelled = AtomicBool::new(false);
    let page = MusicApi::new(&agent, None, &cancelled)
        .page(&BrowseTarget::Search(query.trim().to_owned()), None)
        .map_err(|_| "YouTube Music не отвечает".to_string())?;
    let mut seen = std::collections::HashSet::new();
    Ok(page
        .shelves
        .into_iter()
        .flat_map(|shelf| shelf.items)
        .filter_map(|card| match card {
            YtmItem::Track { item, .. } => Some(item),
            YtmItem::Collection { .. } => None,
        })
        .filter(|item| seen.insert(item.id.clone()))
        .collect())
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Доля слов `wanted`, которые встречаются в `found`.
fn overlap(wanted: &str, found: &str) -> f32 {
    let wanted = words(wanted);
    if wanted.is_empty() {
        return 0.0;
    }
    let found = words(found);
    wanted.iter().filter(|word| found.contains(word)).count() as f32 / wanted.len() as f32
}

/// Лучшее совпадение по названию, исполнителю и длительности; чужие песни отбрасываются.
fn best_match<'a>(wanted: &YtTrackItem, candidates: &'a [YtTrackItem]) -> Option<&'a YtTrackItem> {
    candidates
        .iter()
        .filter_map(|candidate| {
            let title = overlap(
                &wanted.title,
                &format!("{} {}", candidate.title, candidate.artist),
            );
            if title < 0.5 {
                return None;
            }
            let artist = overlap(
                &wanted.artist,
                &format!("{} {}", candidate.artist, candidate.title),
            );
            let timing = match (wanted.duration_ms, candidate.duration_ms) {
                (Some(a), Some(b)) if a.abs_diff(b) <= 8_000 => 1.0,
                (Some(a), Some(b)) if a.abs_diff(b) > 30_000 => -1.5,
                _ => 0.0,
            };
            Some((title * 2.0 + artist + timing, candidate))
        })
        .filter(|(score, _)| *score >= 1.5)
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, candidate)| candidate)
}

/// Трек YouTube Music, от которого строить радио: та же песня, а если её нет — песня того же исполнителя.
pub(crate) fn radio_seed<'a>(
    wanted: &YtTrackItem,
    candidates: &'a [YtTrackItem],
) -> Option<&'a YtTrackItem> {
    best_match(wanted, candidates).or_else(|| {
        candidates
            .iter()
            .find(|candidate| overlap(&wanted.artist, &candidate.artist) >= 0.5)
    })
}

fn resolve_in(
    item: &YtTrackItem,
    dir: &Path,
    fetch: impl FnOnce(&YtTrackItem, &Path, &str) -> Result<PathBuf, FetchError>,
) -> Result<ResolvedSource, FetchError> {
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

fn download(item: &YtTrackItem, dir: &Path, stem: &str) -> Result<PathBuf, FetchError> {
    API.download(item, dir, stem)
}

/// Теги делают файл полноценным треком библиотеки: название, исполнитель и обложка.
fn write_tags(path: &Path, item: &YtTrackItem) {
    let cover = item.thumbnail.as_deref().and_then(fetch_cover);
    apply_tags(path, item, cover);
}

/// Открывает файл для тегов, определяя формат по содержимому: имя может быть временным (`.part`).
fn open_tagged(path: &Path) -> Option<lofty::file::TaggedFile> {
    Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()
}

/// Есть ли у сохранённого файла название и обложка.
fn has_tags(path: &Path) -> bool {
    open_tagged(path).is_some_and(|tagged| {
        tagged
            .primary_tag()
            .is_some_and(|tag| tag.title().is_some() && !tag.pictures().is_empty())
    })
}

fn apply_tags(path: &Path, item: &YtTrackItem, cover: Option<Vec<u8>>) {
    let Some(mut tagged) = open_tagged(path) else {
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
        .user_agent("mus-term/0.4")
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

/// Папка для трека: «SoundCloud» или «YouTube Music» внутри корня библиотеки.
pub fn folder_for(root: &Path, item: &YtTrackItem) -> PathBuf {
    root.join(if is_soundcloud(item) {
        SAVE_FOLDER
    } else {
        YOUTUBE_FOLDER
    })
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

/// В WebM (Matroska) теги и обложку записать нельзя, поэтому он хуже M4A.
pub fn is_untaggable(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("webm"))
}

pub fn save(item: &YtTrackItem, folder: &Path) -> Result<PathBuf, String> {
    save_with(item, folder, |item| {
        if is_soundcloud(item) {
            resolve_with(item, &cache_dir(), download, |item| {
                youtube_fallback(item, true)
            })
        } else {
            resolve_guest(item, true)
        }
    })
}

fn save_with(
    item: &YtTrackItem,
    folder: &Path,
    resolve: impl FnOnce(&YtTrackItem) -> Result<ResolvedSource, String>,
) -> Result<PathBuf, String> {
    // WebM из ранних версий без тегов и длительности: такой файл заменяется на M4A.
    let outdated = match saved_path(folder, item) {
        Some(path) if !is_untaggable(&path) => {
            // Файл из ранней версии без тегов: дописываем название и обложку на месте.
            if !has_tags(&path) {
                write_tags(&path, item);
            }
            return Ok(path);
        }
        other => other,
    };
    let source = resolve(item)?.source;
    let ext = match &source {
        TrackSource::Local(cached) => cached
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("mp3")
            .to_ascii_lowercase(),
        TrackSource::HttpVod { ext, .. } if !ext.is_empty() => ext.to_ascii_lowercase(),
        TrackSource::HttpVod { .. } => "m4a".into(),
        TrackSource::LiveStream { .. } => return Err("Прямой эфир нельзя сохранить".into()),
    };
    fs::create_dir_all(folder)
        .map_err(|error| format!("Не удалось создать {}: {error}", folder.display()))?;
    let dest = folder.join(format!("{}.{ext}", file_stem(item)));
    let temp = folder.join(format!(".{}.{ext}.part", file_stem(item)));
    let written = match &source {
        TrackSource::Local(cached) => fs::copy(cached, &temp)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        TrackSource::HttpVod { url, headers, .. } => download_to(url, headers, &temp),
        TrackSource::LiveStream { .. } => unreachable!(),
    };
    written
        .and_then(|()| {
            // Файл с YouTube приходит без тегов: подписываем его как трек из карточки.
            if !matches!(source, TrackSource::Local(_)) {
                write_tags(&temp, item);
            }
            fs::rename(&temp, &dest).map_err(|e| e.to_string())
        })
        .map_err(|error| {
            let _ = fs::remove_file(&temp);
            format!("Не удалось сохранить трек: {error}")
        })?;
    if let Some(old) = outdated.filter(|old| *old != dest) {
        let _ = fs::remove_file(old);
    }
    Ok(dest)
}

/// Скачивает аудиофайл по ссылке частями по 4 МБ: так YouTube не урезает скорость.
fn download_to(url: &str, headers: &[(String, String)], dest: &Path) -> Result<(), String> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .timeout_recv_body(Some(Duration::from_secs(60)))
        .build()
        .new_agent();
    let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut start = 0u64;
    loop {
        let mut request = agent.get(url).header(
            "Range",
            &format!("bytes={start}-{}", start + CHUNK_BYTES - 1),
        );
        for (name, value) in headers {
            request = request.header(name.as_str(), value.as_str());
        }
        let mut response = match request.call() {
            Ok(response) => response,
            Err(ureq::Error::StatusCode(416)) if start > 0 => break,
            Err(_) => return Err("сервер не отдал аудио".into()),
        };
        let partial = response.status() == 206;
        let copied = std::io::copy(&mut response.body_mut().as_reader(), &mut file)
            .map_err(|_| "загрузка прервалась".to_string())?;
        start += copied;
        if !partial || copied < CHUNK_BYTES {
            break;
        }
    }
    if start == 0 {
        return Err("сервер отдал пустой файл".into());
    }
    Ok(())
}

pub enum ScRequest {
    Search {
        request_id: u64,
        query: String,
        save_root: PathBuf,
    },
    Popular {
        request_id: u64,
        save_root: PathBuf,
    },
    Save {
        item: YtTrackItem,
        save_folder: PathBuf,
    },
    /// Скачать все треки плейлиста в папку с его названием.
    SavePlaylist {
        playlist: ScPlaylist,
        save_root: PathBuf,
    },
    /// Похожие треки для волны SoundCloud.
    Related {
        request_id: u64,
        item: YtTrackItem,
        save_root: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct ScTrack {
    pub item: YtTrackItem,
    pub saved: Option<PathBuf>,
}

/// Найденное: плейлисты (показываются первыми) и треки.
#[derive(Debug, Default)]
pub struct ScFound {
    pub playlists: Vec<ScPlaylist>,
    pub tracks: Vec<ScTrack>,
}

/// Итог сохранения плейлиста.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistSaved {
    pub folder: PathBuf,
    pub saved: usize,
    pub failed: usize,
}

#[derive(Debug)]
pub enum ScResponse {
    Search {
        request_id: u64,
        result: Result<ScFound, String>,
        /// На SoundCloud ничего не нашлось, и это результаты YouTube Music.
        from_youtube: bool,
    },
    Saved {
        item: YtTrackItem,
        result: Result<PathBuf, String>,
        /// Пересканировать библиотеку сразу; треки плейлиста сканируются один раз в конце.
        rescan: bool,
    },
    PlaylistProgress {
        url: String,
        done: usize,
        total: usize,
    },
    PlaylistSaved {
        url: String,
        title: String,
        result: Result<PlaylistSaved, String>,
    },
    Related {
        request_id: u64,
        result: Result<Vec<ScTrack>, String>,
    },
}

/// Похожие треки SoundCloud.
pub fn related(item: &YtTrackItem) -> Result<Vec<YtTrackItem>, String> {
    API.related(item)
}

/// Папка плейлиста внутри «SoundCloud» библиотеки.
pub fn playlist_folder(root: &Path, playlist: &ScPlaylist) -> PathBuf {
    root.join(SAVE_FOLDER)
        .join(sanitize_file_name(&playlist.title))
}

/// Скачивает треки плейлиста по одному, сообщая о каждом; уже сохранённые пропускаются быстро.
fn save_playlist(
    playlist: &ScPlaylist,
    root: &Path,
    tracks: impl FnOnce(&str) -> Result<Vec<YtTrackItem>, String>,
    mut save_one: impl FnMut(&YtTrackItem, &Path) -> Result<PathBuf, String>,
    mut report: impl FnMut(ScResponse) -> bool,
) -> Result<PlaylistSaved, String> {
    let items = tracks(&playlist.url)?;
    if items.is_empty() {
        return Err("в плейлисте нет треков".into());
    }
    let folder = playlist_folder(root, playlist);
    let total = items.len();
    let (mut saved, mut failed) = (0, 0);
    for (done, item) in items.into_iter().enumerate() {
        let result = save_one(&item, &folder);
        match result {
            Ok(_) => saved += 1,
            Err(_) => failed += 1,
        }
        let alive = report(ScResponse::Saved {
            item,
            result,
            rescan: false,
        }) && report(ScResponse::PlaylistProgress {
            url: playlist.url.clone(),
            done: done + 1,
            total,
        });
        if !alive {
            break;
        }
    }
    Ok(PlaylistSaved {
        folder,
        saved,
        failed,
    })
}

enum SaveJob {
    Track(YtTrackItem, PathBuf),
    Playlist(ScPlaylist, PathBuf),
}

fn with_saved(root: &Path, items: Vec<YtTrackItem>) -> Vec<ScTrack> {
    items
        .into_iter()
        .map(|item| ScTrack {
            saved: saved_path(&folder_for(root, &item), &item),
            item,
        })
        .collect()
}

/// Поиск, сохранение и волна идут в отдельных потоках и не задерживают друг друга.
pub fn spawn_worker() -> (Sender<ScRequest>, Receiver<ScResponse>) {
    let (request_tx, request_rx) = bounded::<ScRequest>(32);
    let (response_tx, response_rx) = bounded::<ScResponse>(64);
    let (search_tx, search_rx) = bounded::<(u64, Option<String>, PathBuf)>(8);
    let (save_tx, save_rx) = bounded::<SaveJob>(32);
    let (wave_tx, wave_rx) = bounded::<(u64, YtTrackItem, PathBuf)>(4);

    let responses = response_tx.clone();
    let _ = std::thread::Builder::new()
        .name("soundcloud-search".into())
        .spawn(move || {
            while let Ok(mut request) = search_rx.recv() {
                while let Ok(newer) = search_rx.try_recv() {
                    request = newer;
                }
                let (request_id, query, root) = request;
                let mut from_youtube = false;
                let found = match &query {
                    // Пусто на SoundCloud: ищем ту же фразу на YouTube Music.
                    Some(query) => match find(query) {
                        Ok((playlists, tracks))
                            if playlists.is_empty()
                                && tracks.is_empty()
                                && !is_soundcloud_url(query) =>
                        {
                            from_youtube = true;
                            youtube_search(query).map(|tracks| (Vec::new(), tracks))
                        }
                        other => other,
                    },
                    None => popular().map(|tracks| (Vec::new(), tracks)),
                };
                let result = found.map(|(playlists, items)| ScFound {
                    playlists,
                    tracks: with_saved(&root, items),
                });
                if responses
                    .send(ScResponse::Search {
                        request_id,
                        result,
                        from_youtube,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
    let responses = response_tx.clone();
    let _ = std::thread::Builder::new()
        .name("soundcloud-save".into())
        .spawn(move || {
            while let Ok(job) = save_rx.recv() {
                let sent = match job {
                    SaveJob::Track(item, folder) => {
                        let result = save(&item, &folder);
                        responses
                            .send(ScResponse::Saved {
                                item,
                                result,
                                rescan: true,
                            })
                            .is_ok()
                    }
                    SaveJob::Playlist(playlist, root) => {
                        let result = save_playlist(
                            &playlist,
                            &root,
                            |url| find(url).map(|(_, tracks)| tracks),
                            save,
                            |response| responses.send(response).is_ok(),
                        );
                        responses
                            .send(ScResponse::PlaylistSaved {
                                url: playlist.url,
                                title: playlist.title,
                                result,
                            })
                            .is_ok()
                    }
                };
                if !sent {
                    break;
                }
            }
        });
    let _ = std::thread::Builder::new()
        .name("soundcloud-wave".into())
        .spawn(move || {
            while let Ok((request_id, item, root)) = wave_rx.recv() {
                let result = related(&item).map(|items| with_saved(&root, items));
                if response_tx
                    .send(ScResponse::Related { request_id, result })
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
                        save_root,
                    } => search_tx.send((request_id, Some(query), save_root)).is_ok(),
                    ScRequest::Popular {
                        request_id,
                        save_root,
                    } => search_tx.send((request_id, None, save_root)).is_ok(),
                    ScRequest::Save { item, save_folder } => {
                        save_tx.send(SaveJob::Track(item, save_folder)).is_ok()
                    }
                    ScRequest::SavePlaylist {
                        playlist,
                        save_root,
                    } => save_tx.send(SaveJob::Playlist(playlist, save_root)).is_ok(),
                    ScRequest::Related {
                        request_id,
                        item,
                        save_root,
                    } => wave_tx.send((request_id, item, save_root)).is_ok(),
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
        let saved = save_with(&item, &library, |item| {
            resolve_in(item, &cache, fetch).map_err(|error| format!("{error:?}"))
        })
        .unwrap();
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

    fn yt(id: &str, title: &str, artist: &str, seconds: u64) -> YtTrackItem {
        YtTrackItem {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            webpage_url: format!("https://music.youtube.com/watch?v={id}"),
            duration_ms: Some(seconds * 1000),
            thumbnail: None,
        }
    }

    #[test]
    fn youtube_match_prefers_the_same_song_and_rejects_strangers() {
        let mut wanted = track("1", "Esmeralda");
        wanted.artist = "PapashkaTV".into();
        wanted.duration_ms = Some(191_000);
        let candidates = [
            yt("aaaaaaaaaaa", "Completely Different", "Someone", 191),
            yt("bbbbbbbbbbb", "Esmeralda (Live)", "Cover Band", 260),
            yt("ccccccccccc", "Esmeralda", "PapashkaTV", 192),
        ];
        assert_eq!(best_match(&wanted, &candidates).unwrap().id, "ccccccccccc");
        assert!(
            best_match(&wanted, &candidates[..1]).is_none(),
            "чужая песня не подставляется"
        );
    }

    #[test]
    fn only_unplayable_tracks_fall_back_to_youtube() {
        let fixture = TestLibrary::new();
        let item = track("7", "Song");
        let from_youtube = |item: &YtTrackItem| {
            Ok(ResolvedSource {
                item: item.clone(),
                source: TrackSource::HttpVod {
                    url: "https://yt.invalid/a".into(),
                    ext: "m4a".into(),
                    headers: vec![],
                    cover_url: None,
                },
                duration_ms: None,
            })
        };
        let drm = |_: &YtTrackItem, _: &Path, _: &str| -> Result<PathBuf, FetchError> {
            Err(FetchError::Unplayable("зашифрован".into()))
        };
        let resolved = resolve_with(&item, &fixture.0, drm, from_youtube).unwrap();
        assert!(matches!(resolved.source, TrackSource::HttpVod { .. }));
        assert_eq!(resolved.item.id, "sc:7", "трек остаётся треком SoundCloud");

        let offline = |_: &YtTrackItem, _: &Path, _: &str| -> Result<PathBuf, FetchError> {
            Err(FetchError::Failed("SoundCloud не отвечает".into()))
        };
        let never = |_: &YtTrackItem| -> Result<ResolvedSource, String> {
            panic!("сбой сети не повод играть другую запись")
        };
        assert_eq!(
            resolve_with(&item, &fixture.0, offline, never).unwrap_err(),
            "SoundCloud не отвечает"
        );
        let missing = |_: &YtTrackItem| -> Result<ResolvedSource, String> {
            Err("такого трека там нет".into())
        };
        let message = resolve_with(&item, &fixture.0, drm, missing).unwrap_err();
        assert!(message.contains("зашифрован") && message.contains("такого трека там нет"));
    }

    #[test]
    fn youtube_tracks_are_saved_in_chunks_into_their_own_folder() {
        use crate::core::stream::http_source::tests::{Server, ranged_response};
        let audio: Vec<u8> = (0..(CHUNK_BYTES as usize + 1000))
            .map(|i| (i % 251) as u8)
            .collect();
        let body = audio.clone();
        let server = Server::start(move |request| ranged_response(&body, request));
        let fixture = TestLibrary::new();
        let item = yt("ddddddddddd", "Song", "Artist", 3);
        let folder = folder_for(&fixture.0, &item);
        assert_eq!(folder, fixture.0.join(YOUTUBE_FOLDER));
        assert_eq!(
            folder_for(&fixture.0, &track("1", "x")),
            fixture.0.join(SAVE_FOLDER)
        );
        let url = server.url.clone();
        let saved = save_with(&item, &folder, |item| {
            Ok(ResolvedSource {
                item: item.clone(),
                source: TrackSource::HttpVod {
                    url,
                    ext: "m4a".into(),
                    headers: vec![("X-Test".into(), "1".into())],
                    cover_url: None,
                },
                duration_ms: None,
            })
        })
        .unwrap();
        assert_eq!(saved, folder.join("Artist - Song.m4a"));
        assert_eq!(fs::read(&saved).unwrap(), audio);
        let requests = server.requests();
        assert_eq!(requests.len(), 2, "файл больше 4 МБ скачан двумя частями");
        assert!(
            requests
                .iter()
                .all(|r| r.contains("X-Test: 1") || r.contains("x-test: 1"))
        );
        assert_eq!(saved_path(&folder, &item), Some(saved));
    }

    #[test]
    fn heart_replaces_an_untagged_webm_with_m4a() {
        let fixture = TestLibrary::new();
        let folder = fixture.0.join(SAVE_FOLDER);
        fs::create_dir_all(&folder).unwrap();
        let item = track("3", "ZOZO diss");
        let webm = folder.join("Artist - ZOZO diss.webm");
        fs::write(&webm, b"old").unwrap();
        assert!(is_untaggable(&webm));
        assert_eq!(saved_path(&folder, &item), Some(webm.clone()));

        let cache = fixture.0.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let cached = cache.join("sc-3.m4a");
        fs::write(&cached, b"new").unwrap();
        let saved = save_with(&item, &folder, |item| {
            Ok(ResolvedSource {
                item: item.clone(),
                source: TrackSource::Local(cached.clone()),
                duration_ms: None,
            })
        })
        .unwrap();
        assert_eq!(saved, folder.join("Artist - ZOZO diss.m4a"));
        assert!(!webm.exists(), "старый WebM удалён");
        assert_eq!(saved_path(&folder, &item), Some(saved.clone()));
        let again = save_with(&item, &folder, |_| Err("M4A уже сохранён".into())).unwrap();
        assert_eq!(again, saved);
    }

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::new(2, 2)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn tags_are_written_whatever_the_temporary_file_is_called() {
        let fixture = TestLibrary::new();
        let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0";
        let part = fixture.file(".Artist - Song.wav.part", wav);
        assert!(!has_tags(&part));
        apply_tags(&part, &track("1", "Song"), Some(png()));
        assert!(
            has_tags(&part),
            "формат определяется по содержимому, а не по .part"
        );
        let tagged = open_tagged(&part).unwrap();
        let tag = tagged.primary_tag().unwrap();
        assert_eq!(tag.title().as_deref(), Some("Song"));
        assert_eq!(tag.artist().as_deref(), Some("Artist"));
    }

    #[test]
    fn playlists_are_saved_track_by_track_into_their_own_folder() {
        let fixture = TestLibrary::new();
        let playlist = ScPlaylist {
            url: "https://soundcloud.com/u/sets/gym".into(),
            title: "Gym: Phonk?".into(),
            author: "Owner".into(),
            track_count: 3,
            thumbnail: None,
            album: false,
        };
        let mut reports = Vec::new();
        let summary = save_playlist(
            &playlist,
            &fixture.0,
            |url| {
                assert_eq!(url, playlist.url);
                Ok(vec![
                    track("1", "One"),
                    track("2", "Two"),
                    track("3", "Three"),
                ])
            },
            |item, folder| {
                if item.title == "Two" {
                    Err("зашифрован".into())
                } else {
                    Ok(folder.join(format!("{}.mp3", item.title)))
                }
            },
            |response| {
                reports.push(response);
                true
            },
        )
        .unwrap();
        let folder = fixture.0.join(SAVE_FOLDER).join("Gym_ Phonk_");
        assert_eq!(
            summary,
            PlaylistSaved {
                folder,
                saved: 2,
                failed: 1
            }
        );
        let progress: Vec<_> = reports
            .iter()
            .filter_map(|r| match r {
                ScResponse::PlaylistProgress { done, total, .. } => Some((*done, *total)),
                _ => None,
            })
            .collect();
        assert_eq!(progress, [(1, 3), (2, 3), (3, 3)]);
        assert!(
            reports
                .iter()
                .all(|r| !matches!(r, ScResponse::Saved { rescan: true, .. }))
        );
        assert!(
            save_playlist(
                &playlist,
                &fixture.0,
                |_| Ok(vec![]),
                |_, _| unreachable!(),
                |_| true
            )
            .is_err()
        );
    }

    #[test]
    fn invalid_items_never_reach_the_downloader() {
        let fixture = TestLibrary::new();
        let mut item = track("1", "x");
        item.webpage_url = "https://example.com/1".into();
        let never = |_: &YtTrackItem, _: &Path, _: &str| -> Result<PathBuf, FetchError> {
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
