//! Клиент публичного веб-API SoundCloud (`api-v2`) на `ureq`, без внешних программ.
//!
//! Веб-плеер SoundCloud ходит в `api-v2` с публичным `client_id`, который вшит в его
//! JS-бандлы. Клиент один раз находит этот ключ, хранит его на диске и обновляет,
//! когда API отвечает 401/403. Аудио приходит прогрессивным файлом или плейлистом HLS,
//! сегменты которого склеиваются в один файл.

use super::{FetchError, ID_PREFIX, ScPlaylist, is_soundcloud_url, large_artwork, valid_id};
use crate::core::types::YtTrackItem;
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const WEB: &str = "https://soundcloud.com";
const API: &str = "https://api-v2.soundcloud.com";
const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0 Safari/537.36";
pub(super) const SEARCH_LIMIT: usize = 30;
/// Сколько плейлистов показывать над треками в результатах поиска.
const PLAYLIST_LIMIT: usize = 8;
const PAGE_LIMIT: u64 = 8 << 20;
const MAX_SEGMENTS: usize = 4096;

pub(super) struct Api {
    agent: ureq::Agent,
    web: String,
    api: String,
    client_id: Mutex<Option<String>>,
    id_file: Option<PathBuf>,
}

/// Выбранный вариант аудио трека.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stream {
    pub url: String,
    pub hls: bool,
    pub ext: &'static str,
}

impl Api {
    pub(super) fn production(id_file: PathBuf) -> Self {
        Self::new(WEB, API, Some(id_file))
    }

    pub(super) fn new(web: &str, api: &str, id_file: Option<PathBuf>) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(15)))
            .timeout_recv_body(Some(Duration::from_secs(60)))
            .user_agent(USER_AGENT)
            .build()
            .new_agent();
        let cached = id_file
            .as_deref()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|id| id.trim().to_owned())
            .filter(|id| valid_client_id(id));
        Self {
            agent,
            web: web.trim_end_matches('/').to_owned(),
            api: api.trim_end_matches('/').to_owned(),
            client_id: Mutex::new(cached),
            id_file,
        }
    }

    fn client_id(&self, refresh: bool) -> Result<String, String> {
        let mut slot = self
            .client_id
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !refresh && let Some(id) = slot.as_ref() {
            return Ok(id.clone());
        }
        let id = self.scrape_client_id()?;
        if let Some(path) = &self.id_file {
            let _ = crate::config::atomic_write(path, id.as_bytes());
        }
        *slot = Some(id.clone());
        Ok(id)
    }

    /// Ищет `client_id` в JS-бандлах главной страницы, начиная с последних.
    fn scrape_client_id(&self) -> Result<String, String> {
        let base = format!("{}/", self.web);
        let page = self.text(&base).map_err(|_| unreachable_message())?;
        let base = url::Url::parse(&base).map_err(|_| unreachable_message())?;
        for src in script_sources(&page).into_iter().rev().take(12) {
            let Ok(script_url) = base.join(&src) else {
                continue;
            };
            if let Ok(script) = self.text(script_url.as_str())
                && let Some(id) = find_client_id(&script)
            {
                return Ok(id);
            }
        }
        Err("Не удалось получить ключ SoundCloud. Попробуй позже".into())
    }

    fn text(&self, url: &str) -> Result<String, ureq::Error> {
        self.agent
            .get(url)
            .call()?
            .body_mut()
            .with_config()
            .limit(PAGE_LIMIT)
            .read_to_string()
    }

    /// Запрос к API с ключом; устаревший ключ обновляется один раз.
    fn json(&self, url: &str, query: &[(&str, &str)]) -> Result<Value, String> {
        let mut refresh = false;
        loop {
            let client_id = self.client_id(refresh)?;
            let mut request = self.agent.get(url).query("client_id", &client_id);
            for (key, value) in query {
                request = request.query(*key, *value);
            }
            match request.call() {
                Ok(mut response) => {
                    let body = response
                        .body_mut()
                        .with_config()
                        .limit(PAGE_LIMIT)
                        .read_to_vec()
                        .map_err(|_| unreachable_message())?;
                    return serde_json::from_slice(&body)
                        .map_err(|_| "SoundCloud вернул некорректный ответ".into());
                }
                Err(ureq::Error::StatusCode(401 | 403)) if !refresh => refresh = true,
                Err(ureq::Error::StatusCode(404)) => return Err("SoundCloud не нашёл трек".into()),
                Err(ureq::Error::StatusCode(429)) => {
                    return Err("SoundCloud ограничил запросы. Подожди минуту".into());
                }
                Err(ureq::Error::StatusCode(code)) => {
                    return Err(format!("SoundCloud ответил ошибкой {code}"));
                }
                Err(_) => return Err(unreachable_message()),
            }
        }
    }

    pub(super) fn search(&self, query: &str) -> Result<Vec<YtTrackItem>, String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        if is_soundcloud_url(query) {
            return self.resolve_url(query);
        }
        let limit = SEARCH_LIMIT.to_string();
        let page = self.json(
            &format!("{}/search/tracks", self.api),
            &[("q", query), ("limit", &limit)],
        )?;
        Ok(collection(&page))
    }

    /// Популярное: чарт «Top 50», затем «Trending», затем поиск хитов как запасной вариант.
    pub(super) fn popular(&self) -> Result<Vec<YtTrackItem>, String> {
        let limit = SEARCH_LIMIT.to_string();
        let mut error = None;
        for kind in ["top", "trending"] {
            match self.json(
                &format!("{}/charts", self.api),
                &[
                    ("kind", kind),
                    ("genre", "soundcloud:genres:all-music"),
                    ("limit", &limit),
                ],
            ) {
                Ok(page) => {
                    let tracks = collection(&page);
                    if !tracks.is_empty() {
                        return Ok(tracks);
                    }
                }
                Err(message) => error = Some(message),
            }
        }
        match self.search("top hits") {
            Ok(tracks) if !tracks.is_empty() => Ok(tracks),
            Ok(_) => Err(error.unwrap_or_else(|| "SoundCloud не вернул популярные треки".into())),
            Err(message) => Err(message),
        }
    }

    /// Плейлисты и треки по запросу: текст ищется, ссылка открывается
    /// (у профиля — его плейлисты и треки, у плейлиста — его треки).
    pub(super) fn find(&self, query: &str) -> Result<(Vec<ScPlaylist>, Vec<YtTrackItem>), String> {
        let query = query.trim();
        if query.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        if is_soundcloud_url(query) {
            let resource = self.json(&format!("{}/resolve", self.api), &[("url", query)])?;
            if resource["kind"].as_str() == Some("user") {
                let id = resource["id"]
                    .as_u64()
                    .ok_or("SoundCloud не вернул профиль")?;
                // Плейлисты профиля не обязательны: без них остаются треки.
                let playlists = self
                    .json(
                        &format!("{}/users/{id}/playlists", self.api),
                        &[("limit", "24")],
                    )
                    .map(|page| playlists(&page))
                    .unwrap_or_default();
                return Ok((playlists, self.resource_tracks(&resource)?));
            }
            return Ok((Vec::new(), self.resource_tracks(&resource)?));
        }
        let limit = PLAYLIST_LIMIT.to_string();
        let found = self
            .json(
                &format!("{}/search/playlists", self.api),
                &[("q", query), ("limit", &limit)],
            )
            .map(|page| playlists(&page))
            .unwrap_or_default();
        Ok((found, self.search(query)?))
    }

    /// Ссылка на трек, плейлист или профиль превращается в список треков.
    fn resolve_url(&self, link: &str) -> Result<Vec<YtTrackItem>, String> {
        let resource = self.json(&format!("{}/resolve", self.api), &[("url", link.trim())])?;
        self.resource_tracks(&resource)
    }

    fn resource_tracks(&self, resource: &Value) -> Result<Vec<YtTrackItem>, String> {
        match resource["kind"].as_str() {
            Some("track") => Ok(parse_track(resource).into_iter().collect()),
            Some("playlist") => {
                let stubs = resource["tracks"].as_array().cloned().unwrap_or_default();
                let missing: Vec<String> = stubs
                    .iter()
                    .filter(|track| track.get("title").is_none())
                    .filter_map(|track| track["id"].as_u64().map(|id| id.to_string()))
                    .collect();
                let mut full = std::collections::HashMap::new();
                for chunk in missing.chunks(50) {
                    let ids = chunk.join(",");
                    let tracks = self.json(&format!("{}/tracks", self.api), &[("ids", &ids)])?;
                    for track in tracks.as_array().into_iter().flatten() {
                        if let Some(id) = track["id"].as_u64() {
                            full.insert(id, track.clone());
                        }
                    }
                }
                Ok(stubs
                    .iter()
                    .filter_map(|stub| {
                        let track = stub["id"]
                            .as_u64()
                            .and_then(|id| full.get(&id))
                            .unwrap_or(stub);
                        parse_track(track)
                    })
                    .collect())
            }
            Some("user") => {
                let id = resource["id"]
                    .as_u64()
                    .ok_or("SoundCloud не вернул профиль")?;
                let page = self.json(
                    &format!("{}/users/{id}/tracks", self.api),
                    &[("limit", "50")],
                )?;
                Ok(collection(&page))
            }
            _ => Err("Ссылка SoundCloud не ведёт на трек, плейлист или профиль".into()),
        }
    }

    /// Похожие треки: из них собирается волна SoundCloud.
    pub(super) fn related(&self, item: &YtTrackItem) -> Result<Vec<YtTrackItem>, String> {
        let id = item
            .id
            .strip_prefix(ID_PREFIX)
            .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("волна строится только от треков SoundCloud")?;
        let limit = SEARCH_LIMIT.to_string();
        let page = self.json(
            &format!("{}/tracks/{id}/related", self.api),
            &[("limit", &limit)],
        )?;
        Ok(collection(&page))
    }

    /// Скачивает трек в `dir/<stem>.<ext>` и возвращает путь к готовому файлу.
    pub(super) fn download(
        &self,
        item: &YtTrackItem,
        dir: &Path,
        stem: &str,
    ) -> Result<PathBuf, FetchError> {
        let id = item
            .id
            .strip_prefix(ID_PREFIX)
            .filter(|id| id.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("Некорректный трек SoundCloud")?;
        let track = self.json(&format!("{}/tracks/{id}", self.api), &[])?;
        if let Some(reason) = unplayable_reason(&track) {
            return Err(FetchError::Unplayable(reason.into()));
        }
        let Some(choice) = choose_transcoding(&track) else {
            return Err(FetchError::Unplayable(
                "SoundCloud не отдаёт аудио этого трека".into(),
            ));
        };
        let authorization = track["track_authorization"].as_str().unwrap_or_default();
        let located = self.json(&choice.url, &[("track_authorization", authorization)])?;
        let url = located["url"]
            .as_str()
            .ok_or("SoundCloud не вернул ссылку на аудио")?;
        let dest = dir.join(format!("{stem}.{}", choice.ext));
        let part = dir.join(format!("{stem}.{}.part", choice.ext));
        let result = fs::File::create(&part)
            .map_err(|error| format!("Кэш SoundCloud недоступен: {error}"))
            .and_then(|mut file| {
                if choice.hls {
                    self.fetch_hls(url, &mut file)?;
                } else {
                    self.fetch_into(url, &mut file)?;
                }
                file.flush().map_err(|error| error.to_string())
            })
            .and_then(|()| fs::rename(&part, &dest).map_err(|error| error.to_string()));
        if result.is_err() {
            let _ = fs::remove_file(&part);
        }
        result.map(|()| dest).map_err(FetchError::Failed)
    }

    fn fetch_into(&self, url: &str, out: &mut impl Write) -> Result<(), String> {
        let mut response = self.agent.get(url).call().map_err(|_| download_failed())?;
        io::copy(&mut response.body_mut().as_reader(), out).map_err(|_| download_failed())?;
        Ok(())
    }

    fn fetch_hls(&self, url: &str, out: &mut impl Write) -> Result<(), String> {
        let mut playlist_url = url::Url::parse(url).map_err(|_| download_failed())?;
        let mut text = self
            .text(playlist_url.as_str())
            .map_err(|_| download_failed())?;
        // Мастер-плейлист указывает на медиаплейлист первой строкой с URI.
        if text.contains("#EXT-X-STREAM-INF") {
            let variant = hls_lines(&text).next().ok_or_else(download_failed)?;
            playlist_url = playlist_url.join(variant).map_err(|_| download_failed())?;
            text = self
                .text(playlist_url.as_str())
                .map_err(|_| download_failed())?;
        }
        let parts = parse_media_playlist(&text)?;
        for uri in parts {
            let part_url = playlist_url.join(&uri).map_err(|_| download_failed())?;
            self.fetch_into(part_url.as_str(), out)?;
        }
        Ok(())
    }
}

fn unreachable_message() -> String {
    "SoundCloud не отвечает. Проверь подключение".into()
}

fn download_failed() -> String {
    "Не удалось скачать аудио SoundCloud".into()
}

fn valid_client_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn script_sources(html: &str) -> Vec<String> {
    let mut sources = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        rest = &rest[start + 7..];
        let tag_end = rest.find('>').unwrap_or(rest.len());
        let tag = &rest[..tag_end];
        if let Some(src) = tag.find("src=") {
            let value = &tag[src + 4..];
            let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'');
            let value = match quote {
                Some(q) => value[1..].split(q).next().unwrap_or(""),
                None => value.split_whitespace().next().unwrap_or(""),
            };
            if value.ends_with(".js") {
                sources.push(value.to_owned());
            }
        }
        rest = &rest[tag_end..];
    }
    sources
}

fn find_client_id(script: &str) -> Option<String> {
    let mut rest = script;
    while let Some(at) = rest.find("client_id") {
        rest = &rest[at + "client_id".len()..];
        let value = rest.trim_start_matches([':', '=', ' ', '"', '\'']);
        let id: String = value
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        if valid_client_id(&id) {
            return Some(id);
        }
    }
    None
}

fn collection(page: &Value) -> Vec<YtTrackItem> {
    page["collection"]
        .as_array()
        .into_iter()
        .flatten()
        // В чартах трек вложен в запись вместе с её местом: {"track": {...}, "score": ...}.
        .map(|entry| entry.get("track").unwrap_or(entry))
        .filter_map(parse_track)
        .collect()
}

fn playlists(page: &Value) -> Vec<ScPlaylist> {
    page["collection"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_playlist)
        .collect()
}

pub(super) fn parse_playlist(playlist: &Value) -> Option<ScPlaylist> {
    if playlist["kind"].as_str() != Some("playlist") {
        return None;
    }
    let url = playlist["permalink_url"]
        .as_str()
        .filter(|url| is_soundcloud_url(url))?;
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let title = text(&playlist["title"])?;
    let count = playlist["track_count"].as_u64().unwrap_or(0);
    if count == 0 {
        return None;
    }
    // Без своей обложки берётся обложка первого трека или аватар автора.
    let thumbnail = text(&playlist["artwork_url"])
        .or_else(|| text(&playlist["tracks"][0]["artwork_url"]))
        .or_else(|| text(&playlist["user"]["avatar_url"]))
        .filter(|url| url.starts_with("https://"))
        .map(|url| large_artwork(&url));
    let album = playlist["is_album"].as_bool().unwrap_or(false)
        || matches!(
            playlist["set_type"].as_str(),
            Some("album" | "ep" | "single" | "compilation")
        );
    Some(ScPlaylist {
        url: url.to_owned(),
        title,
        author: text(&playlist["user"]["username"]).unwrap_or_else(|| "SoundCloud".into()),
        track_count: u32::try_from(count).unwrap_or(u32::MAX),
        thumbnail,
        album,
    })
}

pub(super) fn parse_track(track: &Value) -> Option<YtTrackItem> {
    if track["kind"].as_str().is_some_and(|kind| kind != "track") {
        return None;
    }
    let id = track["id"].as_u64()?.to_string();
    let url = track["permalink_url"]
        .as_str()
        .filter(|url| is_soundcloud_url(url))?;
    if !valid_id(&id) {
        return None;
    }
    let text = |value: &Value| {
        value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let title = text(&track["title"])?;
    let artist = text(&track["publisher_metadata"]["artist"])
        .or_else(|| text(&track["user"]["username"]))
        .unwrap_or_else(|| "SoundCloud".into());
    let duration_ms = track["full_duration"]
        .as_u64()
        .or_else(|| track["duration"].as_u64())
        .filter(|ms| *ms > 0);
    let thumbnail = text(&track["artwork_url"])
        .or_else(|| text(&track["user"]["avatar_url"]))
        .filter(|url| url.starts_with("https://"))
        .map(|url| large_artwork(&url));
    Some(YtTrackItem {
        id: format!("{ID_PREFIX}{id}"),
        title,
        artist,
        webpage_url: url.to_owned(),
        duration_ms,
        thumbnail,
    })
}

/// Полная версия важнее превью; MP3 надёжнее всего склеивается из сегментов,
/// затем AAC и Opus. Как и yt-dlp, тип потока определяется и по адресу (`/hls`,
/// `/encrypted-hls`, `/preview/`); зашифрованные потоки пропускаются.
pub(super) fn choose_transcoding(track: &Value) -> Option<Stream> {
    transcodings(track)
        .filter_map(|transcoding| match transcoding {
            Transcoding::Open { stream, rank } => Some((rank, stream)),
            Transcoding::Encrypted | Transcoding::Unsupported => None,
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, stream)| stream)
}

enum Transcoding {
    Open {
        stream: Stream,
        rank: (bool, u8, bool),
    },
    Encrypted,
    Unsupported,
}

fn transcodings(track: &Value) -> impl Iterator<Item = Transcoding> + '_ {
    track["media"]["transcodings"]
        .as_array()
        .into_iter()
        .flatten()
        .map(classify_transcoding)
}

fn classify_transcoding(transcoding: &Value) -> Transcoding {
    let Some(url) = transcoding["url"]
        .as_str()
        .filter(|url| url.starts_with("http"))
    else {
        return Transcoding::Unsupported;
    };
    let protocol = transcoding["format"]["protocol"]
        .as_str()
        .unwrap_or("progressive");
    let preset = transcoding["preset"].as_str().unwrap_or("");
    if protocol.starts_with("ctr-")
        || protocol.starts_with("cbc-")
        || protocol.contains("encrypted")
        || url.contains("/encrypted-hls")
    {
        return Transcoding::Encrypted;
    }
    if preset.starts_with("abr") {
        return Transcoding::Unsupported;
    }
    let hls = protocol == "hls" || url.contains("/hls");
    if !hls && !matches!(protocol, "progressive" | "http") {
        return Transcoding::Unsupported;
    }
    let mime = transcoding["format"]["mime_type"].as_str().unwrap_or("");
    let (codec_rank, ext) = if mime.starts_with("audio/mpeg") || preset.starts_with("mp3") {
        (0, "mp3")
    } else if mime.starts_with("audio/mp4")
        || mime.starts_with("audio/aac")
        || preset.starts_with("aac")
    {
        (1, "m4a")
    } else if mime.starts_with("audio/ogg") || preset.starts_with("opus") {
        (2, "opus")
    } else {
        return Transcoding::Unsupported;
    };
    let snipped = transcoding["snipped"].as_bool().unwrap_or(false) || url.contains("/preview/");
    Transcoding::Open {
        stream: Stream {
            url: url.to_owned(),
            hls,
            ext,
        },
        rank: (snipped, codec_rank, hls),
    }
}

/// Почему трек нельзя проиграть; `None`, если играть можно.
pub(super) fn unplayable_reason(track: &Value) -> Option<&'static str> {
    if track["policy"].as_str() == Some("BLOCK") {
        return Some("Трек SoundCloud недоступен в вашем регионе");
    }
    if choose_transcoding(track).is_some() {
        return None;
    }
    if transcodings(track).any(|t| matches!(t, Transcoding::Encrypted)) {
        Some("SoundCloud отдаёт этот трек только в зашифрованном виде, mus-term его не проиграет")
    } else {
        Some("SoundCloud не отдаёт аудио этого трека")
    }
}

fn hls_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

/// Возвращает адреса init-сегмента (для fMP4) и медиасегментов по порядку.
pub(super) fn parse_media_playlist(text: &str) -> Result<Vec<String>, String> {
    if !text.trim_start().starts_with("#EXTM3U") {
        return Err(download_failed());
    }
    let mut parts = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(attributes) = line.strip_prefix("#EXT-X-KEY:")
            && !attributes.contains("METHOD=NONE")
        {
            return Err("Трек SoundCloud зашифрован (DRM)".into());
        }
        if let Some(attributes) = line.strip_prefix("#EXT-X-MAP:")
            && let Some(uri) = attributes
                .split("URI=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
        {
            parts.push(uri.to_owned());
        }
    }
    parts.extend(hls_lines(text).map(str::to_owned));
    if parts.is_empty() || parts.len() > MAX_SEGMENTS {
        return Err(download_failed());
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::library::tests::TestLibrary;
    use crate::core::stream::http_source::tests::{Server, response};
    use serde_json::json;

    const CLIENT_ID: &str = "abcDEF1234567890abcdEF12";

    fn path(request: &str) -> String {
        request.split_whitespace().nth(1).unwrap_or("").to_owned()
    }

    fn origin(server: &Server) -> String {
        server.url.trim_end_matches("/audio").to_owned()
    }

    fn json_response(value: Value) -> Vec<u8> {
        response(
            "200 OK",
            "Content-Type: application/json\r\n",
            value.to_string().as_bytes(),
        )
    }

    #[test]
    fn client_id_is_found_in_the_player_bundles() {
        let html = r#"<script crossorigin src="https://a-v2.sndcdn.com/assets/0-a.js"></script>
            <script src='/assets/49-b.js'></script><script>inline()</script>"#;
        assert_eq!(
            script_sources(html),
            ["https://a-v2.sndcdn.com/assets/0-a.js", "/assets/49-b.js"]
        );
        assert_eq!(
            find_client_id(
                r#"x={client_id:"short"},y=({client_id:"abcDEF1234567890abcdEF12",env:1})"#
            )
            .as_deref(),
            Some(CLIENT_ID)
        );
        assert_eq!(
            find_client_id("?client_id=abcDEF1234567890abcdEF12&").as_deref(),
            Some(CLIENT_ID)
        );
        assert_eq!(find_client_id("no key here"), None);
    }

    #[test]
    fn search_scrapes_the_key_refreshes_a_stale_one_and_parses_tracks() {
        let server = Server::start(|request| {
            let path = path(request);
            if path == "/" {
                return response("200 OK", "", br#"<script src="/assets/app.js"></script>"#);
            }
            if path == "/assets/app.js" {
                return response(
                    "200 OK",
                    "",
                    br#"n({client_id:"abcDEF1234567890abcdEF12"})"#,
                );
            }
            if !path.contains(&format!("client_id={CLIENT_ID}")) {
                return response("401 Unauthorized", "", b"");
            }
            assert!(path.starts_with("/search/tracks?"));
            assert!(path.contains("q=night+drive") || path.contains("q=night%20drive"));
            json_response(
                serde_json::from_str(include_str!(
                    "../../../../tests/fixtures/soundcloud/search.json"
                ))
                .unwrap(),
            )
        });
        let fixture = TestLibrary::new();
        let id_file = fixture.0.join("client_id");
        fs::write(&id_file, "staleStaleStaleStale0000").unwrap();
        let base = origin(&server);
        let api = Api::new(&base, &base, Some(id_file.clone()));
        let tracks = api.search("night drive").unwrap();
        assert_eq!(fs::read_to_string(&id_file).unwrap(), CLIENT_ID);
        assert_eq!(tracks.len(), 2, "плейлисты и битые записи отброшены");
        assert_eq!(tracks[0].id, "sc:1001");
        assert_eq!(tracks[0].title, "Night Drive");
        assert_eq!(tracks[0].artist, "Synth Artist");
        assert_eq!(tracks[0].duration_ms, Some(215_500));
        assert_eq!(
            tracks[0].thumbnail.as_deref(),
            Some("https://i1.sndcdn.com/artworks-abc-t500x500.jpg")
        );
        assert_eq!(
            tracks[1].artist, "Rain Maker",
            "имя из профиля, если нет метаданных"
        );
        assert_eq!(
            tracks[1].thumbnail.as_deref(),
            Some("https://i1.sndcdn.com/avatars-x-t500x500.jpg")
        );
        let scrapes = server.requests().iter().filter(|r| path(r) == "/").count();
        api.search("night drive").unwrap();
        assert_eq!(
            server.requests().iter().filter(|r| path(r) == "/").count(),
            scrapes,
            "ключ переиспользуется"
        );
    }

    #[test]
    fn popular_uses_the_top_chart_and_falls_back_to_trending_and_search() {
        let track = |id: u64, title: &str| {
            json!({"id": id, "kind": "track", "title": title,
                   "permalink_url": format!("https://soundcloud.com/a/{id}"), "user": {"username": "A"}})
        };
        let chart = |kind: &'static str| {
            let track = track;
            Server::start(move |request| {
                let path = path(request);
                if path.starts_with("/charts?") {
                    assert!(path.contains("genre=soundcloud%3Agenres%3Aall-music"));
                    if path.contains("kind=top") && kind == "top" {
                        return json_response(
                            json!({"collection": [{"score": 9, "track": track(1, "Hit")}]}),
                        );
                    }
                    if path.contains("kind=trending") && kind == "trending" {
                        return json_response(
                            json!({"collection": [{"track": track(2, "Rising")}]}),
                        );
                    }
                    return response("404 Not Found", "", b"");
                }
                assert!(path.starts_with("/search/tracks?"));
                json_response(json!({"collection": [track(3, "Searched")]}))
            })
        };
        for (kind, expected) in [("top", "Hit"), ("trending", "Rising"), ("none", "Searched")] {
            let server = chart(kind);
            let base = origin(&server);
            let api = Api::new(&base, &base, None);
            *api.client_id.lock().unwrap() = Some(CLIENT_ID.into());
            let tracks = api.popular().unwrap();
            assert_eq!(tracks[0].title, expected);
        }
    }

    #[test]
    fn playlists_come_with_tracks_and_profiles_show_their_playlists() {
        let playlist = |id: u64, title: &str, extra: Value| {
            let mut value = json!({"kind": "playlist", "id": id, "title": title,
                "permalink_url": format!("https://soundcloud.com/u/sets/{id}"),
                "track_count": 3, "user": {"username": "Owner", "avatar_url": "https://i1.sndcdn.com/avatars-a-large.jpg"}});
            for (key, item) in extra.as_object().unwrap() {
                value[key] = item.clone();
            }
            value
        };
        let server = Server::start(move |request| {
            let path = path(request);
            if path.starts_with("/search/playlists?") {
                assert!(path.contains("q=phonk"));
                return json_response(json!({"collection": [
                    playlist(1, "Own art", json!({"artwork_url": "https://i1.sndcdn.com/artworks-p-large.jpg"})),
                    playlist(2, "First track art", json!({"artwork_url": null,
                        "tracks": [{"artwork_url": "https://i1.sndcdn.com/artworks-t-large.jpg"}]})),
                    playlist(3, "Album", json!({"set_type": "album"})),
                    playlist(4, "Empty", json!({"track_count": 0})),
                ]}));
            }
            if path.starts_with("/search/tracks?") {
                return json_response(
                    json!({"collection": [{"id": 9, "kind": "track", "title": "Song",
                    "permalink_url": "https://soundcloud.com/u/song", "user": {"username": "Owner"}}]}),
                );
            }
            if path.starts_with("/resolve?") {
                return json_response(json!({"kind": "user", "id": 77}));
            }
            if path.starts_with("/users/77/playlists?") {
                return json_response(
                    json!({"collection": [playlist(5, "Profile set", json!({}))]}),
                );
            }
            if path.starts_with("/users/77/tracks?") {
                return json_response(json!({"collection": []}));
            }
            response("404 Not Found", "", b"")
        });
        let base = origin(&server);
        let api = Api::new(&base, &base, None);
        *api.client_id.lock().unwrap() = Some(CLIENT_ID.into());

        let (playlists, tracks) = api.find("phonk").unwrap();
        let titles: Vec<_> = playlists.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Own art", "First track art", "Album"],
            "пустой плейлист скрыт"
        );
        assert_eq!(
            playlists[0].thumbnail.as_deref(),
            Some("https://i1.sndcdn.com/artworks-p-t500x500.jpg")
        );
        assert_eq!(
            playlists[1].thumbnail.as_deref(),
            Some("https://i1.sndcdn.com/artworks-t-t500x500.jpg"),
            "без своей обложки берётся обложка первого трека"
        );
        assert!(playlists[2].album && !playlists[0].album);
        assert_eq!(playlists[0].author, "Owner");
        assert_eq!(playlists[0].track_count, 3);
        assert_eq!(tracks.len(), 1);

        let (profile, _) = api.find("https://soundcloud.com/owner").unwrap();
        assert_eq!(profile[0].title, "Profile set");
    }

    #[test]
    fn playlist_links_fill_in_stub_tracks() {
        let server = Server::start(|request| {
            let path = path(request);
            if path.starts_with("/resolve?") {
                assert!(path.contains("url=https"));
                return json_response(json!({"kind": "playlist", "tracks": [
                    {"id": 1, "kind": "track", "title": "Full", "permalink_url": "https://soundcloud.com/a/full", "user": {"username": "A"}},
                    {"id": 2, "kind": "track"}
                ]}));
            }
            assert!(path.starts_with("/tracks?"));
            assert!(path.contains("ids=2"));
            json_response(
                json!([{"id": 2, "kind": "track", "title": "Stub", "permalink_url": "https://soundcloud.com/a/stub", "user": {"username": "A"}}]),
            )
        });
        let base = origin(&server);
        let api = Api::new(&base, &base, None);
        *api.client_id.lock().unwrap() = Some(CLIENT_ID.into());
        let tracks = api.search("https://soundcloud.com/a/sets/mix").unwrap();
        let titles: Vec<_> = tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Full", "Stub"]);
    }

    #[test]
    fn full_mp3_beats_previews_aac_opus_and_drm() {
        let transcoding = |url: &str, protocol: &str, mime: &str, snipped: bool| {
            json!({"url": url, "preset": "x", "snipped": snipped,
                   "format": {"protocol": protocol, "mime_type": mime}})
        };
        let track = |list: Vec<Value>| json!({"media": {"transcodings": list}});
        let all = vec![
            transcoding("https://a/drm", "ctr-encrypted-hls", "audio/mp4", false),
            transcoding("https://a/preview", "progressive", "audio/mpeg", true),
            transcoding("https://a/opus", "hls", "audio/ogg; codecs=\"opus\"", false),
            transcoding(
                "https://a/aac",
                "hls",
                "audio/mp4; codecs=\"mp4a.40.2\"",
                false,
            ),
            transcoding("https://a/mp3", "hls", "audio/mpeg", false),
        ];
        let pick =
            |list: Vec<Value>| choose_transcoding(&track(list)).map(|s| (s.url, s.hls, s.ext));
        assert_eq!(
            pick(all.clone()),
            Some(("https://a/mp3".into(), true, "mp3"))
        );
        assert_eq!(
            pick(all[..4].to_vec()),
            Some(("https://a/aac".into(), true, "m4a"))
        );
        assert_eq!(
            pick(all[..2].to_vec()),
            Some(("https://a/preview".into(), false, "mp3"))
        );
        assert_eq!(pick(all[..1].to_vec()), None);
    }

    #[test]
    fn streams_are_recognized_like_yt_dlp_and_encrypted_tracks_are_hidden() {
        let track = |transcodings: Value, policy: &str| {
            json!({"id": 1, "kind": "track", "title": "T", "policy": policy,
                   "permalink_url": "https://soundcloud.com/a/t",
                   "media": {"transcodings": transcodings}})
        };
        // Протокол не указан, но адрес ведёт на HLS; MIME нет, формат берётся из пресета.
        let bare = track(
            json!([{"url": "https://api/x/hls", "preset": "mp3_0_1"}]),
            "ALLOW",
        );
        assert_eq!(
            choose_transcoding(&bare).map(|s| (s.hls, s.ext)),
            Some((true, "mp3"))
        );
        let preview = track(
            json!([
                {"url": "https://api/x/preview/progressive", "preset": "mp3_0_0"},
                {"url": "https://api/x/hls", "preset": "opus_0_0"}
            ]),
            "ALLOW",
        );
        assert_eq!(
            choose_transcoding(&preview).unwrap().ext,
            "opus",
            "полная версия важнее превью"
        );

        let encrypted = track(
            json!([
                {"url": "https://api/x/encrypted-hls", "preset": "aac_1_0",
                 "format": {"protocol": "encrypted-hls", "mime_type": "audio/mp4"}},
                {"url": "https://api/x/ctr", "preset": "aac_1_0",
                 "format": {"protocol": "ctr-encrypted-hls", "mime_type": "audio/mp4"}}
            ]),
            "ALLOW",
        );
        assert!(choose_transcoding(&encrypted).is_none());
        assert!(
            unplayable_reason(&encrypted)
                .unwrap()
                .contains("зашифрованном")
        );
        assert!(
            unplayable_reason(&track(json!([]), "BLOCK"))
                .unwrap()
                .contains("регионе")
        );
        assert!(unplayable_reason(&bare).is_none());

        let page = json!({"collection": [bare, encrypted, {"track": {
            "id": 2, "kind": "track", "title": "Без форматов",
            "permalink_url": "https://soundcloud.com/a/u"}}]});
        let titles: Vec<_> = collection(&page).into_iter().map(|t| t.title).collect();
        assert_eq!(
            titles,
            ["T", "T", "Без форматов"],
            "зашифрованный трек остаётся в сетке: его сыграет YouTube Music"
        );
    }

    #[test]
    fn media_playlists_keep_init_and_segment_order_and_reject_encryption() {
        let fmp4 = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:10,\nseg-0.m4s\n#EXTINF:10,\nhttps://cdn/seg-1.m4s\n#EXT-X-ENDLIST\n";
        assert_eq!(
            parse_media_playlist(fmp4).unwrap(),
            ["init.mp4", "seg-0.m4s", "https://cdn/seg-1.m4s"]
        );
        assert!(
            parse_media_playlist("#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\na.ts\n").is_err()
        );
        assert!(parse_media_playlist("<html>").is_err());
    }

    #[test]
    fn hls_and_progressive_downloads_land_in_one_file() {
        let server = Server::start(|request| {
            let path = path(request);
            let base = request
                .lines()
                .find_map(|line| {
                    line.strip_prefix("Host: ")
                        .or_else(|| line.strip_prefix("host: "))
                })
                .map(|host| format!("http://{}", host.trim()))
                .unwrap();
            if path.starts_with("/tracks/5?") {
                return json_response(json!({
                    "id": 5, "track_authorization": "auth-token",
                    "media": {"transcodings": [
                        {"url": format!("{base}/media/mp3"), "preset": "mp3_1_0",
                         "format": {"protocol": "hls", "mime_type": "audio/mpeg"}}
                    ]}
                }));
            }
            if path.starts_with("/tracks/6?") {
                return json_response(json!({
                    "id": 6, "media": {"transcodings": [
                        {"url": format!("{base}/media/progressive"), "preset": "mp3_0_0",
                         "format": {"protocol": "progressive", "mime_type": "audio/mpeg"}}
                    ]}
                }));
            }
            if path.starts_with("/tracks/7?") {
                return json_response(
                    json!({"id": 7, "policy": "BLOCK", "media": {"transcodings": []}}),
                );
            }
            if path.starts_with("/media/mp3?") {
                assert!(path.contains("track_authorization=auth-token"));
                return json_response(json!({"url": format!("{base}/hls/master.m3u8")}));
            }
            if path.starts_with("/media/progressive?") {
                return json_response(json!({"url": format!("{base}/file.mp3")}));
            }
            let body: &[u8] = match path.as_str() {
                "/hls/master.m3u8" => b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nlow/index.m3u8\n",
                "/hls/low/index.m3u8" => {
                    b"#EXTM3U\n#EXTINF:1,\nseg0.mp3\n#EXTINF:1,\nseg1.mp3\n#EXT-X-ENDLIST\n"
                }
                "/hls/low/seg0.mp3" => b"AAA",
                "/hls/low/seg1.mp3" => b"BBB",
                "/file.mp3" => b"WHOLE",
                _ => return response("404 Not Found", "", b""),
            };
            response("200 OK", "", body)
        });
        let fixture = TestLibrary::new();
        let base = origin(&server);
        let api = Api::new(&base, &base, None);
        *api.client_id.lock().unwrap() = Some(CLIENT_ID.into());
        let item = |id: &str| YtTrackItem {
            id: format!("sc:{id}"),
            title: id.into(),
            artist: "A".into(),
            webpage_url: format!("https://soundcloud.com/a/{id}"),
            duration_ms: None,
            thumbnail: None,
        };
        let hls = api.download(&item("5"), &fixture.0, "sc-5").unwrap();
        assert_eq!(hls, fixture.0.join("sc-5.mp3"));
        assert_eq!(fs::read(&hls).unwrap(), b"AAABBB");
        let whole = api.download(&item("6"), &fixture.0, "sc-6").unwrap();
        assert_eq!(fs::read(&whole).unwrap(), b"WHOLE");
        let blocked = api.download(&item("7"), &fixture.0, "sc-7").unwrap_err();
        assert!(
            matches!(&blocked, FetchError::Unplayable(reason) if reason.contains("регионе")),
            "недоступный трек уходит на YouTube Music, а не считается сбоем"
        );
        assert!(
            fs::read_dir(&fixture.0).unwrap().all(|entry| !entry
                .unwrap()
                .path()
                .to_string_lossy()
                .ends_with(".part")),
            "незавершённые файлы не остаются"
        );
        assert!(api.download(&item("../x"), &fixture.0, "x").is_err());
    }
}
