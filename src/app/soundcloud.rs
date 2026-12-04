use super::App;
use crate::core::queue::{QueueSource, ytm_track_id};
use crate::core::stream::soundcloud::{self, ScRequest, ScResponse};
use crate::core::types::{PlayerView, SourceTab, YtTrackItem};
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

#[derive(Default)]
pub struct ScState {
    pub search: TextField,
    pub tracks: Vec<YtTrackItem>,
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
}

impl ScState {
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
            && self.soundcloud.tracks.is_empty()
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
                if from_youtube && result.as_ref().is_ok_and(|found| !found.is_empty()) {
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
                        state.tracks = found
                            .into_iter()
                            .map(|track| {
                                if let Some(path) = track.saved {
                                    state.saved.insert(track.item.id.clone(), path);
                                }
                                track.item
                            })
                            .collect();
                    }
                    Err(message) => {
                        state.tracks.clear();
                        state.error = Some(message.clone());
                        self.set_status(message);
                    }
                }
                self.hitboxes.invalidate();
            }
            ScResponse::Saved { item, result } => {
                self.soundcloud.saving.remove(&item.id);
                match result {
                    Ok(path) => {
                        if self.roots.iter().any(|root| path.starts_with(root)) {
                            self.start_library_scan();
                        }
                        self.set_status(format!("♥ Сохранено: {}", path.display()));
                        self.soundcloud.saved.insert(item.id, path);
                    }
                    Err(message) => self.set_status(format!("Не удалось сохранить: {message}")),
                }
            }
        }
    }

    pub fn soundcloud_play_selected(&mut self) {
        if self.soundcloud.selected >= self.soundcloud.tracks.len() {
            return;
        }
        let entries = self
            .soundcloud
            .tracks
            .iter()
            .map(|item| (ytm_track_id(&item.id), QueueSource::Ytm(item.clone())))
            .collect();
        self.ytm.playback_error = None;
        self.start_queue(entries, self.soundcloud.selected, false, None, false);
    }

    pub fn soundcloud_move(&mut self, delta: isize) {
        let len = self.soundcloud.tracks.len();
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
        if let Some(item) = self.soundcloud.tracks.get(index).cloned() {
            self.soundcloud.selected = index;
            self.save_soundcloud_track(item);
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
            && !self.soundcloud.tracks.is_empty()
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
    use crate::core::stream::soundcloud::{SAVE_FOLDER, ScTrack, tests::track};
    use crate::core::types::{AudioCommand, TrackSource};
    use crossbeam_channel::{Receiver, bounded};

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
            result: Ok(vec![]),
            from_youtube: false,
        });
        assert!(app.soundcloud.busy, "устаревший ответ игнорируется");
        app.handle_soundcloud(ScResponse::Search {
            request_id,
            result: Ok(vec![
                ScTrack {
                    item: track("1", "One"),
                    saved: None,
                },
                ScTrack {
                    item: track("2", "Two"),
                    saved: Some(saved),
                },
            ]),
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
        });
        assert_eq!(app.soundcloud.heart(&item.id), Heart::Saved);
        assert!(
            app.scanning,
            "сохранённый трек появляется в локальной библиотеке"
        );
        // Повторное сердечко проверяет файл: фоновый поток допишет теги, если их нет.
        app.heart_soundcloud();
        assert!(matches!(requests.try_recv(), Ok(ScRequest::Save { .. })));
        assert_eq!(app.soundcloud.heart(&item.id), Heart::Saving);
        app.handle_soundcloud(ScResponse::Saved {
            item: item.clone(),
            result: Ok(path.clone()),
        });

        std::fs::remove_file(&path).unwrap();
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
        let Ok(ScRequest::Save { item, .. }) = requests.try_recv() else {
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
        let Ok(ScRequest::Save { item, .. }) = requests.try_recv() else {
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
        let ScRequest::Save { item, .. } = requests.try_recv().unwrap() else {
            panic!("expected save")
        };
        assert_eq!(item.id, "sc:9");
    }
}
