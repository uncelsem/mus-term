//! Радио по треку (`W`): играющий трек доигрывает, а после него идут похожие, без конца.
//!
//! Работает из любой вкладки. Трек YouTube Music сразу продолжается его радио, трек
//! SoundCloud — волной SoundCloud. Для локального файла и песни на интернет-радио
//! mus-term сначала находит эту песню на YouTube Music и строит радио от неё; станция
//! при этом сменяется найденной песней, ведь эфир сам не кончается.

use super::wave_target;
use crate::app::App;
use crate::core::queue::{QueueEntryId, QueueSource, ytm_track_id};
use crate::core::stream::soundcloud;
use crate::core::types::{TrackSource, YtTrackItem};
use crate::core::ytm::model::{BrowseTarget, YtmItem, YtmPage, YtmShelfStatus};
use crate::core::ytm::worker::{CatalogRequest, PageKey};

/// Поиск на YouTube Music песни, от которой строить радио.
pub(super) struct SeedSearch {
    pub(super) key: PageKey,
    /// Радио строится, только если этот трек ещё играет.
    entry: QueueEntryId,
    wanted: YtTrackItem,
}

impl App {
    pub fn track_radio(&mut self) {
        let Some(entry) = self.queue.current().cloned() else {
            self.set_status("Включи трек, и радио подберёт похожие на него");
            return;
        };
        match &entry.source {
            QueueSource::Ytm(item) if soundcloud::is_soundcloud(item) => {
                self.begin_track_radio(&item.title);
                self.prefetch_soundcloud_wave();
                self.set_status(format!("Радио по «{}»: подбираю похожие…", item.title));
            }
            QueueSource::Ytm(item) => {
                let (title, id) = (item.title.clone(), item.id.clone());
                self.begin_track_radio(&title);
                self.request_track_radio(id);
            }
            QueueSource::Local | QueueSource::Radio(_) => self.search_radio_seed(entry.id),
        }
    }

    /// Всё после играющего трека убирается: дальше очередь продолжит радио.
    fn begin_track_radio(&mut self, title: &str) {
        self.revoke_prime();
        self.queue.truncate_after_current();
        self.queue.continuation = None;
        self.queue.is_mix = true;
        // Если очередь уже кончилась и плеер ждёт продолжения, радио заиграет, как только придёт.
        let waiting = self.ytm.mix_waiting_at_eof;
        self.ytm.reset_mix();
        self.ytm.mix_waiting_at_eof = waiting;
        self.soundcloud.restart_wave();
        self.audio.set_queue_revision(self.queue.revision);
        self.ytm.radio_title = Some(title.to_owned());
    }

    fn request_track_radio(&mut self, video_id: String) {
        let key = self.ytm_key(wave_target(video_id, None), self.queue.revision);
        let request = CatalogRequest {
            session: self.ytm.account.session.clone(),
            key: key.clone(),
            continuation: None,
        };
        if self.catalog_tx.try_send(request).is_ok() {
            self.ytm.pending_mix = Some(key);
            let title = self.ytm.radio_title.as_deref().unwrap_or_default();
            self.set_status(format!("Радио по «{title}»: подбираю похожие…"));
        } else {
            self.set_status("Каталог YouTube Music занят. Нажми W ещё раз");
        }
    }

    fn search_radio_seed(&mut self, entry: QueueEntryId) {
        let Some(meta) = self.current_track() else {
            self.set_status("Трек ещё загружается. Нажми W через секунду");
            return;
        };
        let live = match &meta.source {
            TrackSource::LiveStream { station_name, .. } => Some(station_name.as_str()),
            _ => None,
        };
        let title = if meta.title.trim().is_empty() {
            std::path::Path::new(&meta.file_name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            meta.title.trim().to_owned()
        };
        if title.is_empty() || live.is_some_and(|station| station.trim() == title) {
            self.set_status("Станция не сообщает, какая песня играет: радио по треку не построить");
            return;
        }
        // Пока станция не прислала «исполнитель - песня», в исполнителе стоит «RADIO · страна».
        let artist = if live.is_some() && meta.artist.starts_with("RADIO ·") {
            String::new()
        } else {
            meta.artist.trim().to_owned()
        };
        let wanted = YtTrackItem {
            id: String::new(),
            artist,
            webpage_url: String::new(),
            // У эфира длительности нет, а у файла она помогает отличить ремикс от оригинала.
            duration_ms: live.is_none().then_some(meta.duration_ms).flatten(),
            thumbnail: None,
            title,
        };
        let query = format!("{} {}", wanted.artist, wanted.title)
            .trim()
            .to_owned();
        let key = self.ytm_key(BrowseTarget::Search(query), self.queue.revision);
        let request = CatalogRequest {
            session: self.ytm.account.session.clone(),
            key: key.clone(),
            continuation: None,
        };
        if self.catalog_tx.try_send(request).is_ok() {
            self.set_status(format!(
                "Радио по треку: ищу «{}» на YouTube Music…",
                wanted.title
            ));
            self.ytm.seed_search = Some(SeedSearch { key, entry, wanted });
        } else {
            self.set_status("Каталог YouTube Music занят. Нажми W ещё раз");
        }
    }

    pub(super) fn radio_seed_found(&mut self, result: Result<YtmPage, YtmShelfStatus>) {
        let Some(search) = self.ytm.seed_search.take() else {
            return;
        };
        let Some(current) = self.queue.current().cloned() else {
            return;
        };
        if current.id != search.entry {
            self.set_status("Трек сменился. Нажми W ещё раз, чтобы включить радио по нему");
            return;
        }
        let page = match result {
            Ok(page) => page,
            Err(status) => {
                self.set_status(status.message().unwrap_or("YouTube Music не отвечает"));
                return;
            }
        };
        let candidates: Vec<YtTrackItem> = page
            .shelves
            .into_iter()
            .flat_map(|shelf| shelf.items)
            .filter_map(|card| match card {
                YtmItem::Track { item, .. } => Some(item),
                YtmItem::Collection { .. } => None,
            })
            .collect();
        let Some(found) = soundcloud::radio_seed(&search.wanted, &candidates).cloned() else {
            self.set_status(format!(
                "Не нашёл «{}» на YouTube Music: радио не построить",
                search.wanted.title
            ));
            return;
        };
        let found_id = ytm_track_id(&found.id);
        if matches!(current.source, QueueSource::Radio(_)) {
            // Эфир сам не кончается: найденная песня сменяет станцию и открывает радио.
            self.start_queue(
                vec![(found_id, QueueSource::Ytm(found.clone()))],
                0,
                true,
                None,
                true,
            );
            self.ytm.radio_title = Some(found.title.clone());
        } else {
            self.begin_track_radio(&search.wanted.title);
            self.ytm.radio_skip = Some(found_id);
        }
        self.request_track_radio(found.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::core::library::tests::TestLibrary;
    use crate::core::library::{LibraryEvent, ScanBatch, ScanUpdate};
    use crate::core::types::{AudioCommand, RadioStation, RepeatMode, SourceTab, TrackMeta};
    use crate::core::ytm::model::YtmShelf;
    use crate::core::ytm::worker::CatalogResponse;
    use crossbeam_channel::{Receiver, bounded};

    fn app() -> (App, Receiver<AudioCommand>) {
        let (app, audio, _) = App::for_test(AppConfig::default());
        (app, audio)
    }

    fn yt(id: &str, title: &str, artist: &str) -> YtTrackItem {
        YtTrackItem {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            webpage_url: format!("https://music.youtube.com/watch?v={id}"),
            duration_ms: Some(200_000),
            thumbnail: None,
        }
    }

    fn page(items: Vec<YtTrackItem>) -> YtmPage {
        YtmPage {
            shelves: vec![YtmShelf {
                title: String::new(),
                items: items
                    .into_iter()
                    .map(|item| YtmItem::Track {
                        video_id: item.id.clone(),
                        radio: None,
                        item,
                        occurrence: None,
                    })
                    .collect(),
                continuation: None,
            }],
            ..YtmPage::default()
        }
    }

    fn catalog(app: &mut App) -> Receiver<CatalogRequest> {
        let (tx, rx) = bounded(8);
        app.catalog_tx = tx;
        rx
    }

    fn answer(app: &mut App, key: PageKey, items: Vec<YtTrackItem>) {
        app.handle_catalog(CatalogResponse {
            key,
            result: Ok(page(items)),
        });
    }

    fn watch_of(request: &CatalogRequest) -> &str {
        match &request.key.target {
            BrowseTarget::Watch { video_id, .. } => video_id,
            other => panic!("ожидалось радио трека, а не {other:?}"),
        }
    }

    /// Локальная библиотека из двух треков; первый играет.
    fn local(app: &mut App, songs: [(&str, &str); 2]) -> (TestLibrary, Vec<u64>) {
        let fixture = TestLibrary::new();
        let tracks: Vec<TrackMeta> = songs
            .iter()
            .enumerate()
            .map(|(index, (artist, title))| {
                let mut meta = fixture.track(&format!("{index}.mp3"));
                meta.artist = (*artist).into();
                meta.title = (*title).into();
                meta.duration_ms = Some(200_000);
                meta
            })
            .collect();
        let ids: Vec<_> = tracks.iter().map(|meta| meta.id).collect();
        let (tx, rx) = bounded(1);
        tx.send(LibraryEvent {
            generation: 0,
            update: ScanUpdate::Batch(ScanBatch {
                tracks,
                ..ScanBatch::default()
            }),
        })
        .unwrap();
        app.library_rx = rx;
        app.tick(0.0);
        app.start_local_queue(ids.clone(), 0, true);
        app.snapshot.track_id = Some(ids[0]);
        (fixture, ids)
    }

    fn tune_in(app: &mut App, name: &str) {
        app.radio_stations = vec![RadioStation {
            uuid: name.into(),
            name: name.into(),
            url_resolved: "https://stream.example/live".into(),
            country: "FR".into(),
            codec: "MP3".into(),
            bitrate: 128,
            tags: String::new(),
        }];
        app.radio_selected = 0;
        app.active_tab = SourceTab::Radio;
        app.play_current_tab_selection();
        let QueueSource::Radio(meta) = &app.queue.current().unwrap().source else {
            panic!("станция не включилась");
        };
        app.snapshot.track_id = Some(meta.id);
        app.stream_now_playing = Some(meta.as_ref().clone());
    }

    #[test]
    fn ytm_track_keeps_playing_and_the_rest_of_the_queue_becomes_its_radio() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        let entries = ["seed", "old1", "old2"]
            .iter()
            .map(|id| (ytm_track_id(id), QueueSource::Ytm(yt(id, id, "Artist"))))
            .collect();
        app.start_queue(entries, 0, true, None, false);
        let playing = app.queue.current().unwrap().id;

        app.track_radio();

        assert_eq!(
            app.queue.current().unwrap().id,
            playing,
            "трек не прерывается"
        );
        assert_eq!(app.queue.remaining(), 0, "старая очередь убрана");
        let request = requests.try_recv().unwrap();
        assert!(matches!(
            &request.key.target,
            BrowseTarget::Watch { video_id, playlist_id: Some(list), .. }
                if video_id == "seed" && list == "RDAMVMseed"
        ));
        answer(
            &mut app,
            request.key,
            vec![
                yt("seed", "seed", "Artist"),
                yt("r1", "One", "Other"),
                yt("r2", "Two", "Other"),
            ],
        );
        assert_eq!(
            app.queue.track_ids(),
            vec![ytm_track_id("seed"), ytm_track_id("r1"), ytm_track_id("r2")]
        );
        assert!(app.queue.is_mix);
        assert!(app.status_msg.as_ref().unwrap().0.contains("добавлено 2"));
    }

    #[test]
    fn local_file_finds_itself_on_youtube_music_and_is_not_played_twice() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        let (_fixture, ids) = local(
            &mut app,
            [("Daft Punk", "Digital Love"), ("Daft Punk", "Aerodynamic")],
        );
        let playing = app.queue.current().unwrap().id;

        app.track_radio();
        assert_eq!(
            app.queue.remaining(),
            1,
            "очередь не трогаем, пока песня не найдена"
        );
        let search = requests.try_recv().unwrap();
        let BrowseTarget::Search(query) = &search.key.target else {
            panic!("ожидался поиск, а не {:?}", search.key.target);
        };
        assert_eq!(query, "Daft Punk Digital Love");
        answer(
            &mut app,
            search.key,
            vec![
                yt("cover", "Digital Love (Piano Cover)", "Someone"),
                yt("dl", "Digital Love", "Daft Punk"),
            ],
        );

        let radio = requests.try_recv().unwrap();
        assert_eq!(watch_of(&radio), "dl");
        assert_eq!(app.queue.current().unwrap().id, playing, "файл доигрывает");
        assert_eq!(app.queue.remaining(), 0);
        answer(
            &mut app,
            radio.key,
            vec![yt("dl", "Digital Love", "Daft Punk"), yt("r1", "One", "X")],
        );
        assert_eq!(
            app.queue.track_ids(),
            vec![ids[0], ytm_track_id("r1")],
            "найденная копия играющего файла не повторяется"
        );
    }

    #[test]
    fn a_local_queue_that_ends_during_the_search_continues_with_the_radio() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        let (_fixture, ids) = local(&mut app, [("A", "First"), ("B", "Second")]);
        app.next_track();
        app.snapshot.track_id = Some(ids[1]);

        app.track_radio();
        let search = requests.try_recv().unwrap();
        app.handle_track_ended();
        answer(&mut app, search.key, vec![yt("s", "Second", "B")]);
        let radio = requests.try_recv().unwrap();
        answer(&mut app, radio.key, vec![yt("r1", "One", "X")]);

        assert_eq!(
            app.queue.current().unwrap().track_id,
            ytm_track_id("r1"),
            "радио заиграло само, хотя файл уже кончился"
        );
    }

    #[test]
    fn a_seed_that_arrives_after_the_track_changed_is_dropped() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        let (_fixture, ids) = local(&mut app, [("A", "First"), ("B", "Second")]);
        app.track_radio();
        let search = requests.try_recv().unwrap();
        app.next_track();

        answer(&mut app, search.key, vec![yt("f", "First", "A")]);
        assert!(
            requests.try_recv().is_err(),
            "радио по прошлому треку не строится"
        );
        assert_eq!(app.queue.track_ids(), ids);
        assert!(app.status_msg.as_ref().unwrap().0.contains("Трек сменился"));
    }

    #[test]
    fn a_song_heard_on_a_station_replaces_the_station_with_its_radio() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        tune_in(&mut app, "Nightride FM");
        let meta = app.stream_now_playing.as_mut().unwrap();
        meta.artist = "Kavinsky".into();
        meta.title = "Nightcall".into();

        app.track_radio();
        let search = requests.try_recv().unwrap();
        assert_eq!(
            search.key.target,
            BrowseTarget::Search("Kavinsky Nightcall".into())
        );
        answer(
            &mut app,
            search.key,
            vec![yt("nc", "Nightcall", "Kavinsky")],
        );

        assert_eq!(app.queue.track_ids(), vec![ytm_track_id("nc")]);
        assert!(app.queue.is_mix);
        assert_eq!(watch_of(&requests.try_recv().unwrap()), "nc");
    }

    #[test]
    fn a_station_title_without_an_artist_still_searches_without_the_country_label() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        tune_in(&mut app, "Silent FM");
        app.track_radio();
        assert!(requests.try_recv().is_err());
        assert!(app.status_msg.as_ref().unwrap().0.contains("не сообщает"));

        app.stream_now_playing.as_mut().unwrap().title = "Nightcall".into();
        app.track_radio();
        assert_eq!(
            requests.try_recv().unwrap().key.target,
            BrowseTarget::Search("Nightcall".into())
        );
    }

    #[test]
    fn soundcloud_track_radio_asks_for_related_even_with_repeat_on() {
        let (mut app, _audio) = app();
        let (tx, requests) = bounded(8);
        app.sc_tx = tx;
        app.config.repeat = RepeatMode::All;
        let seed = soundcloud::tests::track("1", "Seed");
        let other = soundcloud::tests::track("2", "Old");
        app.start_queue(
            vec![
                (ytm_track_id(&seed.id), QueueSource::Ytm(seed.clone())),
                (ytm_track_id(&other.id), QueueSource::Ytm(other)),
            ],
            0,
            true,
            None,
            false,
        );
        while requests.try_recv().is_ok() {}

        app.track_radio();
        assert_eq!(app.queue.remaining(), 0);
        assert!(
            std::iter::from_fn(|| requests.try_recv().ok()).any(|request| matches!(
                request,
                soundcloud::ScRequest::Related { ref item, .. } if item.id == seed.id
            ))
        );
    }

    #[test]
    fn nothing_playing_explains_how_to_start() {
        let (mut app, _audio) = app();
        let requests = catalog(&mut app);
        app.track_radio();
        assert!(requests.try_recv().is_err());
        assert!(app.status_msg.as_ref().unwrap().0.contains("Включи трек"));
    }
}
