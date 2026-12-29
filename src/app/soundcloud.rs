use super::App;
use crate::core::queue::{QueueSource, ytm_track_id};
use crate::core::stream::soundcloud::{self, ScPlaylist, ScRequest, ScResponse};
use crate::core::types::{PlayerView, RepeatMode, SourceTab, TrackSource, YtTrackItem};
use crate::core::ytm::thumbnails::ThumbnailLoader;
use crate::ui::text_input::TextField;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub const POPULAR_TITLE: &str = "Популярное на SoundCloud";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heart {
    Empty,
    Saving,
    Saved,
}

/// Карточка сетки: плейлисты стоят первыми, за ними треки.
#[derive(Debug, Clone, Copy)]
pub enum ScCard<'a> {
    Playlist(&'a ScPlaylist),
    Track(&'a YtTrackItem),
}

/// Раздел результатов: треки или плейлисты.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScView {
    #[default]
    Tracks,
    Playlists,
}

/// Страница сетки, к которой возвращает «Назад».
struct ScPage {
    title: String,
    playlists: Vec<ScPlaylist>,
    tracks: Vec<YtTrackItem>,
    view: ScView,
    selected: usize,
    scroll: usize,
}

#[derive(Default)]
pub struct ScState {
    pub search: TextField,
    pub playlists: Vec<ScPlaylist>,
    pub tracks: Vec<YtTrackItem>,
    /// Какой раздел показан в сетке.
    pub view: ScView,
    history: Vec<ScPage>,
    pub selected: usize,
    pub scroll: usize,
    pub busy: bool,
    pub searched: bool,
    /// Заголовок над сеткой: «Популярное на SoundCloud» или текст запроса.
    pub title: String,
    popular_requested: bool,
    /// Недоступные треки, пропущенные подряд при игре очереди.
    pub(crate) skips: usize,
    /// Колонок в сетке при последней отрисовке: стрелки ↑/↓ двигают на ряд.
    pub columns: usize,
    pub thumbnails: ThumbnailLoader,
    pub error: Option<String>,
    request_id: u64,
    saved: HashMap<String, PathBuf>,
    saving: HashSet<String>,
    /// Сохраняемые плейлисты: ссылка → (готово, всего).
    playlist_progress: HashMap<String, (usize, usize)>,
    saved_playlists: HashSet<String>,
    /// Ожидаемый ответ с похожими треками для волны.
    wave: Option<u64>,
    wave_request: u64,
    /// Очередь кончилась раньше, чем пришли похожие треки: играть их сразу.
    wave_waiting: bool,
    /// Трек, от которого уже строилась волна: не просим одно и то же дважды.
    wave_seed: Option<String>,
}

impl ScState {
    /// Карточек в показанном разделе.
    pub fn len(&self) -> usize {
        match self.view {
            ScView::Tracks => self.tracks.len(),
            ScView::Playlists => self.playlists.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Есть ли хоть что-то в любом разделе.
    pub fn has_results(&self) -> bool {
        !self.tracks.is_empty() || !self.playlists.is_empty()
    }

    pub fn card(&self, index: usize) -> Option<ScCard<'_>> {
        match self.view {
            ScView::Tracks => self.tracks.get(index).map(ScCard::Track),
            ScView::Playlists => self.playlists.get(index).map(ScCard::Playlist),
        }
    }

    fn track_index(&self, index: usize) -> Option<usize> {
        (self.view == ScView::Tracks && index < self.tracks.len()).then_some(index)
    }

    /// Раздел с результатами: треки, а если их нет — плейлисты.
    fn pick_view(&mut self) {
        self.view = if self.tracks.is_empty() && !self.playlists.is_empty() {
            ScView::Playlists
        } else {
            ScView::Tracks
        };
    }

    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    /// Сердечко плейлиста: пустое, «…» во время сохранения или полное после него.
    pub fn playlist_heart(&self, url: &str) -> Heart {
        if self.playlist_progress.contains_key(url) {
            Heart::Saving
        } else if self.saved_playlists.contains(url) {
            Heart::Saved
        } else {
            Heart::Empty
        }
    }

    pub fn playlist_progress(&self, url: &str) -> Option<(usize, usize)> {
        self.playlist_progress.get(url).copied()
    }

    /// Удалённый файл больше не считается сохранённым.
    pub(crate) fn forget_saved(&mut self, path: &std::path::Path) {
        self.saved.retain(|_, saved| saved != path);
    }

    /// Новая очередь отменяет ожидание прежней волны.
    pub(crate) fn reset_wave(&mut self) {
        self.wave = None;
        self.wave_waiting = false;
        self.wave_seed = None;
    }

    /// Радио по треку: прежняя волна отменяется, но если очередь уже кончилась, новая заиграет сразу.
    pub(crate) fn restart_wave(&mut self) {
        let waiting = self.wave_waiting;
        self.reset_wave();
        self.wave_waiting = waiting;
    }

    pub fn heart(&self, id: &str) -> Heart {
        if self.saving.contains(id) {
            Heart::Saving
        } else if self
            .saved
            .get(id)
            .is_some_and(|path| !soundcloud::is_untaggable(path))
        {
            Heart::Saved
        } else {
            Heart::Empty
        }
    }
}

impl App {
    /// Пустой поиск возвращает популярное, иначе ищет запрос или открывает ссылку.
    pub fn submit_soundcloud_search(&mut self) {
        let query = self.soundcloud.search.as_str().trim().to_owned();
        if query.is_empty() {
            self.load_soundcloud_popular();
            return;
        }
        self.soundcloud.history.clear();
        self.soundcloud.request_id += 1;
        let request = ScRequest::Search {
            request_id: self.soundcloud.request_id,
            query: query.clone(),
            save_root: soundcloud::save_root(&self.roots),
        };
        self.send_soundcloud_request(request, query);
    }

    pub fn load_soundcloud_popular(&mut self) {
        self.soundcloud.popular_requested = true;
        self.soundcloud.history.clear();
        self.soundcloud.request_id += 1;
        let request = ScRequest::Popular {
            request_id: self.soundcloud.request_id,
            save_root: soundcloud::save_root(&self.roots),
        };
        self.send_soundcloud_request(request, POPULAR_TITLE.into());
    }

    /// Первое открытие вкладки сразу показывает популярные треки, а не пустой экран.
    pub(super) fn open_soundcloud_tab(&mut self) {
        if !self.soundcloud.popular_requested
            && !self.soundcloud.busy
            && !self.soundcloud.has_results()
        {
            self.load_soundcloud_popular();
        }
    }

    fn send_soundcloud_request(&mut self, request: ScRequest, title: String) {
        if self.sc_tx.try_send(request).is_ok() {
            self.soundcloud.busy = true;
            self.soundcloud.error = None;
            self.soundcloud.title = title;
        } else {
            self.set_status("Поиск SoundCloud занят. Повтори через секунду");
        }
    }

    pub(super) fn handle_soundcloud(&mut self, response: ScResponse) {
        match response {
            ScResponse::Search {
                request_id,
                result,
                from_youtube,
            } => {
                if request_id != self.soundcloud.request_id {
                    return;
                }
                let state = &mut self.soundcloud;
                if from_youtube && result.as_ref().is_ok_and(|found| !found.tracks.is_empty()) {
                    state.title = format!(
                        "{} · нет на SoundCloud, нашлось на YouTube Music",
                        state.title
                    );
                }
                state.busy = false;
                state.searched = true;
                state.selected = 0;
                state.scroll = 0;
                match result {
                    Ok(found) => {
                        state.playlists = found.playlists;
                        state.tracks = found
                            .tracks
                            .into_iter()
                            .map(|track| {
                                if let Some(path) = track.saved {
                                    state.saved.insert(track.item.id.clone(), path);
                                }
                                track.item
                            })
                            .collect();
                        state.pick_view();
                    }
                    Err(message) => {
                        state.playlists.clear();
                        state.tracks.clear();
                        state.error = Some(message.clone());
                        self.set_status(message);
                    }
                }
                self.hitboxes.invalidate();
            }
            ScResponse::Saved {
                item,
                result,
                rescan,
            } => {
                self.soundcloud.saving.remove(&item.id);
                match result {
                    Ok(path) => {
                        if rescan {
                            if self.roots.iter().any(|root| path.starts_with(root)) {
                                self.start_library_scan();
                            }
                            self.set_status(format!("♥ Сохранено: {}", path.display()));
                        }
                        self.soundcloud.saved.insert(item.id, path);
                    }
                    Err(message) if rescan => {
                        self.set_status(format!("Не удалось сохранить: {message}"))
                    }
                    Err(_) => {}
                }
            }
            ScResponse::PlaylistProgress { url, done, total } => {
                self.soundcloud.playlist_progress.insert(url, (done, total));
                self.set_status(format!("Сохраняю плейлист: {done} из {total}"));
            }
            ScResponse::PlaylistSaved { url, title, result } => {
                self.soundcloud.playlist_progress.remove(&url);
                match result {
                    Ok(summary) => {
                        if self
                            .roots
                            .iter()
                            .any(|root| summary.folder.starts_with(root))
                        {
                            self.start_library_scan();
                        }
                        let failed = if summary.failed > 0 {
                            format!(", не удалось: {}", summary.failed)
                        } else {
                            String::new()
                        };
                        self.set_status(format!(
                            "♥ Плейлист «{title}» сохранён: {} в {}{failed}",
                            crate::ui::sc_view::tracks_label(summary.saved as u32),
                            summary.folder.display()
                        ));
                        self.soundcloud.saved_playlists.insert(url);
                    }
                    Err(message) => {
                        self.set_status(format!("Плейлист «{title}» не сохранён: {message}"))
                    }
                }
            }
            ScResponse::Related { request_id, result } => {
                if self.soundcloud.wave != Some(request_id) {
                    return;
                }
                self.soundcloud.wave = None;
                let waiting = std::mem::take(&mut self.soundcloud.wave_waiting);
                let found = match result {
                    Ok(found) => found,
                    Err(message) => {
                        self.set_status(format!("Волна SoundCloud недоступна: {message}"));
                        return;
                    }
                };
                let mut seen = HashSet::new();
                let entries: Vec<_> = found
                    .into_iter()
                    .filter_map(|track| {
                        let id = ytm_track_id(&track.item.id);
                        if self.queue.contains_track(id) || !seen.insert(id) {
                            return None;
                        }
                        if let Some(path) = track.saved {
                            self.soundcloud.saved.insert(track.item.id.clone(), path);
                        }
                        Some((id, QueueSource::Ytm(track.item)))
                    })
                    .collect();
                if entries.is_empty() {
                    self.set_status("Волна SoundCloud: новых похожих треков нет");
                    return;
                }
                let added = entries.len();
                self.queue.append(entries);
                if waiting {
                    self.handle_track_ended();
                } else {
                    self.prime_next_track();
                }
                // После переключения, иначе сообщение затрёт «Загрузка…» следующего трека.
                self.set_status(format!(
                    "Волна SoundCloud: добавлено {} похожих",
                    crate::ui::sc_view::tracks_label(added as u32)
                ));
            }
        }
    }

    /// Выбранная карточка: плейлист открывается, трек играет вместе с остальными треками сетки.
    pub fn soundcloud_play_selected(&mut self) {
        let state = &self.soundcloud;
        if let Some(ScCard::Playlist(playlist)) = state.card(state.selected) {
            let playlist = playlist.clone();
            self.open_soundcloud_playlist(playlist);
            return;
        }
        let Some(start) = state.track_index(state.selected) else {
            return;
        };
        let entries = self
            .soundcloud
            .tracks
            .iter()
            .map(|item| (ytm_track_id(&item.id), QueueSource::Ytm(item.clone())))
            .collect();
        self.ytm.playback_error = None;
        self.start_queue(entries, start, false, None, false);
    }

    /// Открывает плейлист в сетке; текущая страница запоминается для «Назад».
    pub fn open_soundcloud_playlist(&mut self, playlist: ScPlaylist) {
        let state = &mut self.soundcloud;
        state.history.push(ScPage {
            title: std::mem::take(&mut state.title),
            playlists: std::mem::take(&mut state.playlists),
            tracks: std::mem::take(&mut state.tracks),
            view: state.view,
            selected: state.selected,
            scroll: state.scroll,
        });
        state.selected = 0;
        state.scroll = 0;
        state.request_id += 1;
        let request = ScRequest::Search {
            request_id: state.request_id,
            query: playlist.url.clone(),
            save_root: soundcloud::save_root(&self.roots),
        };
        let kind = if playlist.album {
            "Альбом"
        } else {
            "Плейлист"
        };
        let title = format!("{kind} «{}» · {}", playlist.title, playlist.author);
        self.send_soundcloud_request(request, title);
        self.hitboxes.invalidate();
    }

    /// Возвращает к предыдущей странице сетки; поздний ответ открытого плейлиста отбрасывается.
    pub fn soundcloud_back(&mut self) {
        let state = &mut self.soundcloud;
        let Some(page) = state.history.pop() else {
            return;
        };
        state.request_id += 1;
        state.busy = false;
        state.error = None;
        state.title = page.title;
        state.playlists = page.playlists;
        state.tracks = page.tracks;
        state.view = page.view;
        state.selected = page.selected;
        state.scroll = page.scroll;
        self.hitboxes.invalidate();
    }

    /// F1 — треки, F2 — плейлисты.
    pub fn soundcloud_view(&mut self, view: ScView) {
        let state = &mut self.soundcloud;
        if state.view != view {
            state.view = view;
            state.selected = 0;
            state.scroll = 0;
        }
        self.hitboxes.invalidate();
    }

    pub fn soundcloud_move(&mut self, delta: isize) {
        let len = self.soundcloud.len();
        self.soundcloud.selected = if len == 0 {
            0
        } else {
            self.soundcloud
                .selected
                .saturating_add_signed(delta)
                .min(len - 1)
        };
    }

    /// Играющий трек SoundCloud или YouTube Music: у него в плеере есть сердечко.
    pub fn current_soundcloud_track(&self) -> Option<&YtTrackItem> {
        match &self.queue.current()?.source {
            QueueSource::Ytm(item) => Some(item),
            _ => None,
        }
    }

    /// Сердечко сохраняет трек файлом в папку «SoundCloud» или «YouTube Music» библиотеки.
    pub fn save_soundcloud_track(&mut self, item: YtTrackItem) {
        // Полное сердечко убирает трек из библиотеки (после подтверждения).
        if self.soundcloud.heart(&item.id) == Heart::Saved
            && let Some(path) = self.soundcloud.saved.get(&item.id).cloned()
            && path.is_file()
        {
            let prompt = format!(
                "Убрать «{}» из библиотеки и удалить файл? Нажми ♥ ещё раз",
                item.title
            );
            if self.confirm_delete(super::DeleteTarget::Saved(item.id.clone()), prompt) {
                if self
                    .queue
                    .current()
                    .is_some_and(|entry| entry.track_id == ytm_track_id(&item.id))
                    && matches!(
                        self.stream_now_playing.as_ref().map(|meta| &meta.source),
                        Some(TrackSource::Local(playing)) if *playing == path
                    )
                {
                    let _ = self
                        .audio
                        .cmd_tx
                        .send(crate::core::types::AudioCommand::Stop);
                }
                self.delete_track_file(&path, &item.title);
            }
            return;
        }
        // Уже сохранённый файл тоже идёт в фоновый поток: там дописываются недостающие
        // теги и обложка, а WebM пересохраняется в M4A.
        if self
            .soundcloud
            .saved
            .get(&item.id)
            .is_some_and(|path| !path.is_file())
        {
            self.soundcloud.saved.remove(&item.id);
        }
        if self.soundcloud.saving.contains(&item.id) {
            self.set_status(format!("Уже сохраняю «{}»…", item.title));
            return;
        }
        let folder = soundcloud::folder_for(&soundcloud::save_root(&self.roots), &item);
        let title = item.title.clone();
        let id = item.id.clone();
        if self
            .sc_tx
            .try_send(ScRequest::Save {
                item,
                save_folder: folder.clone(),
            })
            .is_ok()
        {
            self.soundcloud.saving.insert(id);
            self.set_status(format!("Сохраняю «{title}» в {}…", folder.display()));
        } else {
            self.set_status("Очередь сохранения занята. Повтори позже");
        }
    }

    pub fn heart_soundcloud_row(&mut self, index: usize) {
        let state = &self.soundcloud;
        match state.card(index) {
            Some(ScCard::Track(item)) => {
                let item = item.clone();
                self.soundcloud.selected = index;
                self.save_soundcloud_track(item);
            }
            Some(ScCard::Playlist(playlist)) => {
                let playlist = playlist.clone();
                self.soundcloud.selected = index;
                self.save_soundcloud_playlist(playlist);
            }
            None => {}
        }
    }

    /// `Delete` во вкладке SoundCloud удаляет только уже сохранённый трек.
    pub fn delete_selected_soundcloud(&mut self) {
        let state = &self.soundcloud;
        match state.card(state.selected) {
            Some(ScCard::Track(item)) if state.heart(&item.id) == Heart::Saved => {
                let item = item.clone();
                self.save_soundcloud_track(item);
            }
            Some(ScCard::Track(_)) => self.set_status("Этот трек не сохранён: удалять нечего"),
            _ => {}
        }
    }

    /// Сердечко плейлиста скачивает все его треки в папку с названием плейлиста.
    pub fn save_soundcloud_playlist(&mut self, playlist: ScPlaylist) {
        if let Some((done, total)) = self.soundcloud.playlist_progress(&playlist.url) {
            self.set_status(format!("Плейлист уже сохраняется: {done} из {total}"));
            return;
        }
        let root = soundcloud::save_root(&self.roots);
        let folder = soundcloud::playlist_folder(&root, &playlist);
        let total = playlist.track_count as usize;
        let url = playlist.url.clone();
        let title = playlist.title.clone();
        if self
            .sc_tx
            .try_send(ScRequest::SavePlaylist {
                playlist,
                save_root: root,
            })
            .is_ok()
        {
            self.soundcloud.playlist_progress.insert(url, (0, total));
            self.set_status(format!(
                "Сохраняю плейлист «{title}» ({}) в {}…",
                crate::ui::sc_view::tracks_label(total as u32),
                folder.display()
            ));
        } else {
            self.set_status("Очередь сохранения занята. Повтори позже");
        }
    }

    /// Когда в очереди SoundCloud играет последний трек, заранее просим похожие.
    pub(super) fn prefetch_soundcloud_wave(&mut self) {
        if (self.config.repeat != RepeatMode::Off && !self.queue.is_mix)
            || self.queue.remaining() > 0
            || self.soundcloud.wave.is_some()
        {
            return;
        }
        let Some(QueueSource::Ytm(item)) = self.queue.current().map(|entry| &entry.source) else {
            return;
        };
        if !soundcloud::is_soundcloud(item)
            || self.soundcloud.wave_seed.as_deref() == Some(item.id.as_str())
        {
            return;
        }
        let item = item.clone();
        self.soundcloud.wave_request += 1;
        let request_id = self.soundcloud.wave_request;
        self.soundcloud.wave_seed = Some(item.id.clone());
        if self
            .sc_tx
            .try_send(ScRequest::Related {
                request_id,
                item,
                save_root: soundcloud::save_root(&self.roots),
            })
            .is_ok()
        {
            self.soundcloud.wave = Some(request_id);
        }
    }

    /// Очередь закончилась: если похожие треки уже в пути, играем их, как только придут.
    pub(super) fn wait_for_soundcloud_wave(&mut self) {
        if self.soundcloud.wave.is_some() {
            self.soundcloud.wave_waiting = true;
            self.set_status("Волна SoundCloud: подбираю похожие треки…");
        }
    }

    pub fn heart_current_soundcloud(&mut self) {
        if let Some(item) = self.current_soundcloud_track().cloned() {
            self.save_soundcloud_track(item);
        }
    }

    /// Клавиша сердечка: выбранный трек списка, а вне списка — текущий трек SoundCloud.
    pub fn heart_soundcloud(&mut self) {
        if self.active_tab == SourceTab::SoundCloud
            && self.view_mode == PlayerView::Split
            && !self.soundcloud.is_empty()
        {
            self.heart_soundcloud_row(self.soundcloud.selected);
        } else {
            self.heart_current_soundcloud();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::core::library::tests::TestLibrary;
    use crate::core::stream::soundcloud::{SAVE_FOLDER, ScFound, ScTrack, tests::track};
    use crate::core::types::{AudioCommand, TrackSource};
    use crate::ui::sc_view::tracks_label;
    use crossbeam_channel::{Receiver, bounded};

    /// Следующий запрос, кроме запросов волны (их шлёт очередь, закончившаяся на треке).
    fn next_request(requests: &Receiver<ScRequest>) -> Option<ScRequest> {
        std::iter::from_fn(|| requests.try_recv().ok())
            .find(|request| !matches!(request, ScRequest::Related { .. }))
    }

    fn worker(app: &mut App) -> Receiver<ScRequest> {
        let (tx, rx) = bounded(8);
        app.sc_tx = tx;
        rx
    }

    #[test]
    fn search_results_play_as_a_queue_resolved_by_the_shared_resolver() {
        let (mut app, audio, _) = App::for_test(AppConfig::default());
        let requests = worker(&mut app);
        let (resolve_tx, resolves) = bounded(8);
        app.resolve_tx = resolve_tx;
        app.switch_tab(SourceTab::SoundCloud);
        let Ok(ScRequest::Popular { .. }) = requests.try_recv() else {
            panic!("пустая вкладка сразу загружает популярное")
        };
        assert_eq!(app.soundcloud.title, POPULAR_TITLE);
        app.switch_tab(SourceTab::Local);
        app.switch_tab(SourceTab::SoundCloud);
        assert!(
            requests.try_recv().is_err(),
            "популярное запрашивается один раз"
        );
        app.soundcloud.search.set("lofi");
        app.submit_search();
        let ScRequest::Search { request_id, .. } = requests.try_recv().unwrap() else {
            panic!("expected search")
        };
        assert!(app.soundcloud.busy);
        assert_eq!(app.soundcloud.title, "lofi");

        let saved = PathBuf::from("/music/SoundCloud/Artist - Two.mp3");
        app.handle_soundcloud(ScResponse::Search {
            request_id: request_id - 1,
            result: Ok(ScFound::default()),
            from_youtube: false,
        });
        assert!(app.soundcloud.busy, "устаревший ответ игнорируется");
        app.handle_soundcloud(ScResponse::Search {
            request_id,
            result: Ok(ScFound {
                playlists: Vec::new(),
                tracks: vec![
                    ScTrack {
                        item: track("1", "One"),
                        saved: None,
                    },
                    ScTrack {
                        item: track("2", "Two"),
                        saved: Some(saved),
                    },
                ],
            }),
            from_youtube: false,
        });
        assert_eq!(app.soundcloud.heart("sc:1"), Heart::Empty);
        assert_eq!(app.soundcloud.heart("sc:2"), Heart::Saved);

        app.move_active_list(1);
        app.play_current_tab_selection();
        let request = resolves.try_recv().unwrap();
        assert_eq!(request.item.id, "sc:2");
        assert_eq!(app.queue.track_ids().len(), 2);
        assert_eq!(app.current_soundcloud_track().unwrap().id, "sc:2");

        app.handle_resolve(crate::core::stream::youtube::ResolveResponse {
            key: request.key,
            result: Ok(crate::core::stream::youtube::ResolvedSource {
                item: request.item,
                source: TrackSource::Local(PathBuf::from("/cache/sc-2.mp3")),
                duration_ms: Some(1000),
            }),
        });
        let AudioCommand::Open {
            request_id,
            playable,
            ..
        } = audio.try_recv().unwrap()
        else {
            panic!("expected Open")
        };
        assert_eq!(
            playable.source,
            TrackSource::Local(PathBuf::from("/cache/sc-2.mp3"))
        );
        app.handle_opened(request_id);
        let playing = app.stream_now_playing.as_ref().unwrap();
        assert_eq!(playing.album, "SoundCloud");
        assert_eq!(playing.container, "mp3");
    }

    #[test]
    fn unavailable_tracks_are_skipped_but_not_forever() {
        use crate::core::stream::youtube::ResolveResponse;
        let (mut app, _, _) = App::for_test(AppConfig::default());
        let (resolve_tx, resolves) = bounded(8);
        app.resolve_tx = resolve_tx;
        let items: Vec<_> = (0..8).map(|i| track(&i.to_string(), "X")).collect();
        app.start_queue(
            items
                .iter()
                .map(|item| (ytm_track_id(&item.id), QueueSource::Ytm(item.clone())))
                .collect(),
            0,
            true,
            None,
            false,
        );
        let mut fail = |app: &mut App| {
            let request = resolves.try_recv().unwrap();
            let id = request.item.id.clone();
            app.handle_resolve(ResolveResponse {
                key: request.key,
                result: Err("SoundCloud отдаёт этот трек только в зашифрованном виде".into()),
            });
            id
        };
        for expected in 0..5 {
            assert_eq!(fail(&mut app), format!("sc:{expected}"));
            assert!(
                app.status_msg
                    .as_ref()
                    .unwrap()
                    .0
                    .contains("Включаю следующий")
            );
        }
        assert_eq!(fail(&mut app), "sc:5");
        assert!(
            resolves.try_recv().is_err(),
            "после 5 пропусков подряд плеер останавливается"
        );
        assert!(
            app.ytm
                .playback_error
                .as_deref()
                .unwrap()
                .contains("зашифрованном")
        );
    }

    fn playlist(id: &str, title: &str) -> ScPlaylist {
        ScPlaylist {
            url: format!("https://soundcloud.com/u/sets/{id}"),
            title: title.into(),
            author: "Owner".into(),
            track_count: 3,
            thumbnail: None,
            album: false,
        }
    }

    #[test]
    fn playlists_open_in_the_grid_and_back_restores_the_results() {
        use crate::ui::hitboxes::HitAction;
        use ratatui::{Terminal, backend::TestBackend};
        let (mut app, _, _) = App::for_test(AppConfig::default());
        let requests = worker(&mut app);
        let (resolve_tx, resolves) = bounded(8);
        app.resolve_tx = resolve_tx;
        app.switch_tab(SourceTab::SoundCloud);
        let _ = requests.try_recv();
        app.soundcloud.busy = false;
        app.soundcloud.title = "phonk".into();
        app.soundcloud.playlists = vec![playlist("1", "Gym Phonk")];
        app.soundcloud.tracks = vec![track("1", "One"), track("2", "Two")];

        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
        let mut draw = |app: &mut App| {
            terminal.draw(|f| crate::ui::draw(f, app)).unwrap();
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        // Треки и плейлисты разделены вкладками F1 / F2.
        let screen = draw(&mut app);
        assert!(screen.contains("F1 треки 2") && screen.contains("F2 плейлисты 1"));
        assert!(screen.contains("One") && !screen.contains("Gym Phonk"));
        assert_eq!(app.soundcloud.len(), 2);

        // Трек играет вместе с остальными треками раздела.
        app.soundcloud.selected = 1;
        app.play_current_tab_selection();
        assert_eq!(resolves.try_recv().unwrap().item.id, "sc:2");
        assert_eq!(app.queue.track_ids().len(), 2);

        crate::ui::input::handle_event(
            &mut app,
            crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::F(2),
                crossterm::event::KeyModifiers::NONE,
            )),
        );
        assert_eq!(app.soundcloud.view, ScView::Playlists);
        let screen = draw(&mut app);
        assert!(screen.contains("▤ Gym Phonk") && screen.contains("3 трека · Owner"));
        assert!(!screen.contains("♡ One"));
        assert_eq!(app.soundcloud.len(), 1);
        assert!(
            app.hitboxes.target(&HitAction::ScHeart(0)).is_some(),
            "у плейлиста есть сердечко: оно сохраняет плейлист целиком"
        );

        // Сердечко плейлиста сохраняет его целиком.
        app.heart_soundcloud_row(0);
        assert!(matches!(
            next_request(&requests),
            Some(ScRequest::SavePlaylist { ref playlist, .. }) if playlist.title == "Gym Phonk"
        ));
        assert_eq!(
            app.soundcloud
                .playlist_heart("https://soundcloud.com/u/sets/1"),
            Heart::Saving
        );

        app.soundcloud.selected = 0;
        app.play_current_tab_selection();
        let Some(ScRequest::Search {
            request_id, query, ..
        }) = next_request(&requests)
        else {
            panic!("плейлист открывается запросом по ссылке")
        };
        assert_eq!(query, "https://soundcloud.com/u/sets/1");
        assert!(app.soundcloud.can_go_back() && app.soundcloud.is_empty());
        assert!(app.soundcloud.title.contains("Gym Phonk"));
        let screen = draw(&mut app);
        assert!(screen.contains("← Назад") && screen.contains("загружаю треки плейлиста"));

        app.handle_soundcloud(ScResponse::Search {
            request_id,
            result: Ok(ScFound {
                playlists: Vec::new(),
                tracks: vec![ScTrack {
                    item: track("7", "Seven"),
                    saved: None,
                }],
            }),
            from_youtube: false,
        });
        assert_eq!(app.soundcloud.tracks[0].id, "sc:7");
        draw(&mut app);
        let back = app.hitboxes.target(&HitAction::ScBack).unwrap().rect;
        crate::ui::input::handle_event(
            &mut app,
            crossterm::event::Event::Mouse(crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: back.x,
                row: back.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            }),
        );
        assert_eq!(app.soundcloud.title, "phonk");
        assert_eq!(app.soundcloud.playlists.len(), 1);
        assert_eq!(
            app.soundcloud.selected, 0,
            "выделение возвращается на плейлист"
        );
        assert_eq!(
            app.soundcloud.view,
            ScView::Playlists,
            "назад — в раздел плейлистов"
        );
        assert!(!app.soundcloud.can_go_back());

        // Ответ плейлиста, пришедший после «Назад», не затирает результаты.
        app.soundcloud.selected = 0;
        app.soundcloud_play_selected();
        let Some(ScRequest::Search { request_id, .. }) = next_request(&requests) else {
            panic!("expected playlist request")
        };
        crate::ui::input::handle_event(
            &mut app,
            crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Backspace,
                crossterm::event::KeyModifiers::NONE,
            )),
        );
        app.handle_soundcloud(ScResponse::Search {
            request_id,
            result: Ok(ScFound::default()),
            from_youtube: false,
        });
        assert_eq!(app.soundcloud.len(), 1);
        assert!(app.soundcloud.has_results());
    }

    #[test]
    fn soundcloud_wave_appends_related_tracks_once_and_continues_at_the_end() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        let requests = worker(&mut app);
        let (resolve_tx, resolves) = bounded(8);
        app.resolve_tx = resolve_tx;
        let seed = track("1", "Seed");
        app.start_queue(
            vec![(ytm_track_id(&seed.id), QueueSource::Ytm(seed.clone()))],
            0,
            true,
            None,
            false,
        );
        let Ok(ScRequest::Related {
            request_id, item, ..
        }) = requests.try_recv()
        else {
            panic!("последний трек очереди SoundCloud просит похожие")
        };
        assert_eq!(item.id, "sc:1");
        app.tick(0.0);
        assert!(
            !std::iter::from_fn(|| requests.try_recv().ok())
                .any(|r| matches!(r, ScRequest::Related { .. })),
            "похожие для одного трека запрашиваются один раз"
        );
        let _ = resolves.try_recv();

        // Очередь кончилась раньше ответа: волна сама продолжает игру.
        app.handle_track_ended();
        assert!(
            app.status_msg
                .as_ref()
                .unwrap()
                .0
                .contains("подбираю похожие")
        );
        app.handle_soundcloud(ScResponse::Related {
            request_id,
            result: Ok(vec![
                ScTrack {
                    item: seed.clone(),
                    saved: None,
                },
                ScTrack {
                    item: track("2", "Next"),
                    saved: None,
                },
                ScTrack {
                    item: track("3", "Later"),
                    saved: None,
                },
            ]),
        });
        assert_eq!(
            app.queue.track_ids().len(),
            3,
            "уже игравший трек не повторяется"
        );
        assert_eq!(resolves.try_recv().unwrap().item.id, "sc:2");
        assert!(
            app.status_msg
                .as_ref()
                .unwrap()
                .0
                .contains("Волна SoundCloud")
        );

        // С повтором очередь крутится сама, волна не нужна.
        let mut config = AppConfig::default();
        config.repeat = RepeatMode::All;
        let (mut app, _, _) = App::for_test(config);
        let requests = worker(&mut app);
        app.resolve_tx = bounded(8).0;
        app.start_queue(
            vec![(ytm_track_id(&seed.id), QueueSource::Ytm(seed))],
            0,
            true,
            None,
            false,
        );
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn cached_soundcloud_tracks_are_primed_for_gapless_and_crossfade() {
        use crate::core::stream::youtube::{ResolveResponse, ResolvedSource};
        use crate::core::types::{AudioCommand, AudioEvent, SourceCapabilities, SourceFormatInfo};
        let (mut app, audio, events) = App::for_test(AppConfig::default());
        let (resolve_tx, resolves) = bounded(8);
        let (prefetch_tx, prefetches) = bounded(8);
        app.resolve_tx = resolve_tx;
        app.prefetch_tx = prefetch_tx;
        let tracks = [track("1", "One"), track("2", "Two")];
        app.start_queue(
            tracks
                .iter()
                .map(|item| (ytm_track_id(&item.id), QueueSource::Ytm(item.clone())))
                .collect(),
            0,
            true,
            None,
            false,
        );
        let local =
            |request: crate::core::stream::youtube::ResolveRequest, path: &str| ResolveResponse {
                key: request.key,
                result: Ok(ResolvedSource {
                    item: request.item,
                    source: TrackSource::Local(PathBuf::from(path)),
                    duration_ms: Some(1000),
                }),
            };
        app.handle_resolve(local(resolves.try_recv().unwrap(), "/cache/sc-1.m4a"));
        let AudioCommand::Open { request_id, .. } = std::iter::from_fn(|| audio.try_recv().ok())
            .find(|c| matches!(c, AudioCommand::Open { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        app.handle_opened(request_id);
        app.handle_resolve(local(prefetches.try_recv().unwrap(), "/cache/sc-2.m4a"));
        let Some(AudioCommand::PrimeNext {
            playable: Some(playable),
            transition: Some(transition),
        }) = std::iter::from_fn(|| audio.try_recv().ok()).find(|c| {
            matches!(
                c,
                AudioCommand::PrimeNext {
                    playable: Some(_),
                    ..
                }
            )
        })
        else {
            panic!("скачанный следующий трек открывается в движке заранее")
        };
        assert_eq!(
            playable.source,
            TrackSource::Local(PathBuf::from("/cache/sc-2.m4a"))
        );

        events
            .send(AudioEvent::TrackChanged {
                transition,
                track_id: ytm_track_id("sc:2"),
                generation: 1,
                capabilities: SourceCapabilities::default(),
                source_format: SourceFormatInfo {
                    codec: "AAC".into(),
                    sample_rate: 48_000,
                    channels: 2,
                    bit_depth: None,
                },
            })
            .unwrap();
        app.tick(0.0);
        assert_eq!(app.current_soundcloud_track().unwrap().id, "sc:2");
        assert_eq!(app.stream_now_playing.as_ref().unwrap().title, "Two");
    }

    #[test]
    fn delete_removes_a_local_track_only_after_confirmation() {
        use crate::core::library::{LibraryEvent, ScanBatch, ScanUpdate};
        let fixture = TestLibrary::new();
        let local = fixture.track("music/doomed.mp3");
        let TrackSource::Local(path) = &local.source else {
            panic!()
        };
        std::fs::write(path, b"audio").unwrap();
        let (mut app, _, _) = App::for_test(AppConfig::default());
        app.roots = vec![fixture.0.join("music")];
        let (tx, rx) = bounded(1);
        tx.send(LibraryEvent {
            generation: 0,
            update: ScanUpdate::Batch(ScanBatch {
                tracks: vec![local.clone()],
                ..ScanBatch::default()
            }),
        })
        .unwrap();
        app.library_rx = rx;
        app.tick(0.0);
        app.selected_idx = app
            .local_rows
            .iter()
            .position(|row| row.track == Some(local.id))
            .unwrap();

        let delete = |app: &mut App| {
            crate::ui::input::handle_event(
                app,
                crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
                    crossterm::event::KeyCode::Delete,
                    crossterm::event::KeyModifiers::NONE,
                )),
            );
        };
        delete(&mut app);
        assert!(path.exists(), "первое нажатие только спрашивает");
        assert!(
            app.status_msg
                .as_ref()
                .unwrap()
                .0
                .contains("Нажми Delete ещё раз")
        );
        delete(&mut app);
        assert!(!path.exists(), "второе нажатие удаляет файл");
        assert!(app.status_msg.as_ref().unwrap().0.starts_with("Удалено"));
    }

    #[test]
    fn track_counts_are_declined_in_russian() {
        let labels: Vec<_> = [1, 3, 5, 11, 12, 21, 22, 25, 101, 111]
            .into_iter()
            .map(tracks_label)
            .collect();
        assert_eq!(
            labels,
            [
                "1 трек",
                "3 трека",
                "5 треков",
                "11 треков",
                "12 треков",
                "21 трек",
                "22 трека",
                "25 треков",
                "101 трек",
                "111 треков"
            ]
        );
    }

    #[test]
    fn heart_saves_once_into_the_library_and_rescans_it() {
        let fixture = TestLibrary::new();
        let (mut app, _, _) = App::for_test(AppConfig::default());
        app.roots = vec![fixture.0.clone()];
        let requests = worker(&mut app);
        app.soundcloud.tracks = vec![track("1", "One")];
        app.switch_tab(SourceTab::SoundCloud);

        app.heart_soundcloud();
        let ScRequest::Save { item, save_folder } = requests.try_recv().unwrap() else {
            panic!("expected save")
        };
        assert_eq!(save_folder, fixture.0.join(SAVE_FOLDER));
        assert_eq!(app.soundcloud.heart(&item.id), Heart::Saving);
        app.heart_soundcloud_row(0);
        assert!(
            requests.try_recv().is_err(),
            "повторное нажатие не дублирует загрузку"
        );

        let path = fixture.file("SoundCloud/Artist - One.mp3", b"audio");
        app.handle_soundcloud(ScResponse::Saved {
            item: item.clone(),
            result: Ok(path.clone()),
            rescan: true,
        });
        assert_eq!(app.soundcloud.heart(&item.id), Heart::Saved);
        assert!(
            app.scanning,
            "сохранённый трек появляется в локальной библиотеке"
        );

        // Полное сердечко убирает трек: первое нажатие спрашивает, второе удаляет файл.
        app.heart_soundcloud();
        assert!(requests.try_recv().is_err());
        assert!(path.exists(), "без подтверждения ничего не удаляется");
        assert!(
            app.status_msg
                .as_ref()
                .unwrap()
                .0
                .contains("Нажми ♥ ещё раз")
        );
        app.heart_soundcloud();
        assert!(!path.exists(), "файл удалён после подтверждения");
        assert_eq!(app.soundcloud.heart(&item.id), Heart::Empty);
        assert!(app.status_msg.as_ref().unwrap().0.starts_with("Удалено"));

        // После удаления сердечко снова сохраняет.
        app.heart_soundcloud();
        assert!(matches!(requests.try_recv(), Ok(ScRequest::Save { .. })));
    }

    #[test]
    fn tab_four_draws_hearts_and_clicks_save_the_row_or_the_playing_track() {
        use crate::ui::hitboxes::HitAction;
        use crossterm::event::{
            Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
        };
        use ratatui::{Terminal, backend::TestBackend};

        let (mut app, _, _) = App::for_test(AppConfig::default());
        let requests = worker(&mut app);
        app.resolve_tx = bounded(8).0;
        crate::ui::input::handle_event(
            &mut app,
            Event::Key(KeyEvent::new(KeyCode::Char('4'), KeyModifiers::NONE)),
        );
        assert_eq!(app.active_tab, SourceTab::SoundCloud);
        assert!(matches!(requests.try_recv(), Ok(ScRequest::Popular { .. })));
        app.soundcloud.busy = false;
        app.soundcloud.tracks = vec![track("1", "One"), track("2", "Two")];
        app.soundcloud
            .saved
            .insert("sc:1".into(), PathBuf::from("/x.mp3"));
        app.soundcloud.selected = 1;
        app.soundcloud_play_selected();

        let mut terminal = Terminal::new(TestBackend::new(110, 30)).unwrap();
        let mut draw = |app: &mut App| {
            terminal.draw(|frame| crate::ui::draw(frame, app)).unwrap();
            terminal
                .backend()
                .buffer()
                .content()
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };
        let screen = draw(&mut app);
        if std::env::var_os("SHOW_SCREEN").is_some() {
            let cells: Vec<char> = screen.chars().collect();
            for row in cells.chunks(110) {
                println!("{}", row.iter().collect::<String>());
            }
        }
        assert!(screen.contains("4 soundcloud"));
        assert!(screen.contains(POPULAR_TITLE));
        assert!(screen.contains("♥ One") && screen.contains("♡ ▶ Two"));
        assert!(screen.contains("Artist · 0:01"));
        assert!(app.hitboxes.target(&HitAction::ScCard(0)).is_some());

        let click = |app: &mut App, action: HitAction| {
            let rect = app.hitboxes.target(&action).unwrap().rect;
            crate::ui::input::handle_event(
                app,
                Event::Mouse(MouseEvent {
                    column: rect.x,
                    row: rect.y,
                    kind: MouseEventKind::Down(MouseButton::Left),
                    modifiers: KeyModifiers::NONE,
                }),
            );
        };
        click(&mut app, HitAction::ScHeart(1));
        let Some(ScRequest::Save { item, .. }) = next_request(&requests) else {
            panic!("heart in the list must save")
        };
        assert_eq!(item.id, "sc:2");
        assert!(draw(&mut app).contains("… ▶ Two"));
        click(&mut app, HitAction::ScCard(0));
        assert_eq!(app.current_soundcloud_track().unwrap().id, "sc:1");
        assert!(
            requests.try_recv().is_err(),
            "клик по карточке играет, а не сохраняет"
        );

        app.soundcloud.saving.clear();
        app.switch_tab(SourceTab::Local);
        assert!(draw(&mut app).contains("выбери трек справа"));
        assert!(
            app.hitboxes.target(&HitAction::ScCurrentHeart).is_none(),
            "до запуска звука нет"
        );
        let id = ytm_track_id("sc:1");
        let mut meta = crate::core::library::tests::TestLibrary::new().track("two.mp3");
        meta.id = id;
        meta.title = "One".into();
        app.stream_now_playing = Some(meta);
        app.snapshot.track_id = Some(id);
        assert!(draw(&mut app).contains("♥ One"));
        click(&mut app, HitAction::ScCurrentHeart);
        let Some(ScRequest::Save { item, .. }) = next_request(&requests) else {
            panic!("heart in the player must save")
        };
        assert_eq!(
            item.id, "sc:1",
            "файл пропал с диска: сердечко сохраняет заново"
        );
    }

    #[test]
    fn heart_outside_the_list_targets_the_playing_soundcloud_track_only() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        let requests = worker(&mut app);
        app.resolve_tx = bounded(8).0;
        app.heart_soundcloud();
        assert!(requests.try_recv().is_err());

        let item = track("9", "Nine");
        app.start_queue(
            vec![(ytm_track_id(&item.id), QueueSource::Ytm(item))],
            0,
            true,
            None,
            false,
        );
        app.switch_tab(SourceTab::Local);
        app.heart_soundcloud();
        let Some(ScRequest::Save { item, .. }) = next_request(&requests) else {
            panic!("expected save")
        };
        assert_eq!(item.id, "sc:9");
    }
}
