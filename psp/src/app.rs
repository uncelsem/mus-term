//! Плеер: состояние, кнопки PSP и экран 480×272.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::cover;
use crate::font::{self, Font};
use crate::gfx::{button_icon, Button, Canvas, Color, Image, HEIGHT, WIDTH};
use crate::library::Library;
use crate::text;
use crate::theme::{Theme, THEMES};

// Кнопки — те же биты, что в sceCtrl.
pub const SELECT: u32 = 0x000001;
pub const START: u32 = 0x000008;
pub const UP: u32 = 0x000010;
pub const RIGHT: u32 = 0x000020;
pub const DOWN: u32 = 0x000040;
pub const LEFT: u32 = 0x000080;
pub const LTRIGGER: u32 = 0x000100;
pub const RTRIGGER: u32 = 0x000200;
pub const TRIANGLE: u32 = 0x001000;
pub const CIRCLE: u32 = 0x002000;
pub const CROSS: u32 = 0x004000;
pub const SQUARE: u32 = 0x008000;

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub buttons: u32,
    /// Аналоговый стик, 128 — середина.
    pub lx: u8,
    pub ly: u8,
}

/// Что приложение просит сделать платформу.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play { track: usize, start_ms: u32 },
    TogglePause,
    Seek(u32),
    Stop,
    LoadCover(usize),
    SaveLikes,
    SaveSettings,
    Rescan,
}

/// Состояние звука, которое платформа сообщает каждый кадр.
#[derive(Clone, Default, Debug)]
pub struct Status {
    pub playing: bool,
    pub paused: bool,
    pub pos_ms: u32,
    pub dur_ms: u32,
    /// Растёт на 1, когда трек доиграл до конца.
    pub finished: u32,
    /// Растёт на 1, когда файл не удалось сыграть.
    pub failed: u32,
    pub rate: u32,
    pub kbps: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    All,
    Folders,
    Liked,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    Off,
    All,
    One,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Artist,
    Album,
    Title,
    File,
}

impl Sort {
    fn label(self) -> &'static str {
        match self {
            Sort::Artist => "исполнитель",
            Sort::Album => "альбом",
            Sort::Title => "название",
            Sort::File => "файл",
        }
    }
    fn next(self) -> Sort {
        match self {
            Sort::Artist => Sort::Album,
            Sort::Album => Sort::Title,
            Sort::Title => Sort::File,
            Sort::File => Sort::Artist,
        }
    }
    fn id(self) -> &'static str {
        match self {
            Sort::Artist => "artist",
            Sort::Album => "album",
            Sort::Title => "title",
            Sort::File => "file",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Track(usize),
    Folder(usize),
    Up,
}

const MENU: [&str; 6] = ["Перемешать", "Повтор", "Тема", "Сортировка", "Обновить музыку", "Закрыть"];

pub struct App {
    pub lib: Library,
    pub tab: Tab,
    items: Vec<Item>,
    sel: usize,
    top: usize,
    folders: Vec<(String, usize)>,
    open_folder: Option<usize>,
    folder_sel: usize,
    pub current: Option<usize>,
    context: Vec<usize>,
    history: Vec<usize>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub sort: Sort,
    pub theme: usize,
    menu: Option<usize>,
    message: Option<(String, u64)>,
    cover: Option<Image>,
    cover_for: Option<usize>,
    swirl: Option<(String, Image)>,
    prev: u32,
    held_since: u64,
    last_repeat: u64,
    stick_acc: f32,
    last_finished: u32,
    last_failed: u32,
    failed_in_row: u32,
    pub status: Status,
    rng: u32,
    now: u64,
    pub battery: Option<i32>,
    pub clock: Option<(u8, u8)>,
    /// Последний сыгранный трек из настроек: выделяется при запуске.
    restore_path: Option<String>,
}

pub const COVER: usize = 128;
const LEFT_W: i32 = 170;
const LIST_X: i32 = 178;
const LIST_R: i32 = 472;
const LIST_Y: i32 = 40;
const ROW_H: i32 = 16;
const ROWS: usize = 13;
const BOTTOM_Y: i32 = 254;

impl App {
    pub fn new(lib: Library) -> Self {
        let mut app = App {
            lib,
            tab: Tab::All,
            items: Vec::new(),
            sel: 0,
            top: 0,
            folders: Vec::new(),
            open_folder: None,
            folder_sel: 0,
            current: None,
            context: Vec::new(),
            history: Vec::new(),
            shuffle: false,
            repeat: Repeat::All,
            sort: Sort::Artist,
            theme: 0,
            menu: None,
            message: None,
            cover: None,
            cover_for: None,
            swirl: None,
            prev: 0,
            held_since: 0,
            last_repeat: 0,
            stick_acc: 0.0,
            last_finished: 0,
            last_failed: 0,
            failed_in_row: 0,
            status: Status::default(),
            rng: 0x2545_F491,
            now: 0,
            battery: None,
            clock: None,
            restore_path: None,
        };
        app.rebuild();
        app
    }

    pub fn theme(&self) -> &'static Theme {
        &THEMES[self.theme % THEMES.len()]
    }

    // --- Настройки ---

    pub fn settings_text(&self) -> String {
        let repeat = match self.repeat {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        };
        let tab = match self.tab {
            Tab::All => "all",
            Tab::Folders => "folders",
            Tab::Liked => "liked",
        };
        let last = self.current.map(|i| self.lib.tracks[i].path.clone()).unwrap_or_default();
        format!(
            "theme={}\nshuffle={}\nrepeat={}\nsort={}\ntab={}\nlast={}\n",
            self.theme,
            self.shuffle as u8,
            repeat,
            self.sort.id(),
            tab,
            last
        )
    }

    pub fn load_settings(&mut self, text: &str) {
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "theme" => self.theme = v.parse().unwrap_or(0) % THEMES.len(),
                "shuffle" => self.shuffle = v == "1",
                "repeat" => {
                    self.repeat = match v {
                        "off" => Repeat::Off,
                        "one" => Repeat::One,
                        _ => Repeat::All,
                    }
                }
                "sort" => {
                    self.sort = match v {
                        "album" => Sort::Album,
                        "title" => Sort::Title,
                        "file" => Sort::File,
                        _ => Sort::Artist,
                    }
                }
                "tab" => {
                    self.tab = match v {
                        "folders" => Tab::Folders,
                        "liked" => Tab::Liked,
                        _ => Tab::All,
                    }
                }
                "last" if !v.is_empty() => self.restore_path = Some(v.to_string()),
                _ => {}
            }
        }
        self.rebuild();
        self.restore_selection();
    }

    fn restore_selection(&mut self) {
        let Some(path) = self.restore_path.clone() else { return };
        if let Some(pos) =
            self.items.iter().position(|it| matches!(it, Item::Track(i) if self.lib.tracks[*i].path == path))
        {
            self.sel = pos;
            self.top = pos.saturating_sub(ROWS / 2);
        }
    }

    /// Новая библиотека после пересканирования: играющий трек не теряется.
    pub fn replace_library(&mut self, lib: Library) {
        let current = self.current.map(|i| self.lib.tracks[i].path.clone());
        self.lib = lib;
        self.current = current.and_then(|p| self.lib.tracks.iter().position(|t| t.path == p));
        self.context.clear();
        self.history.clear();
        self.open_folder = None;
        self.rebuild();
    }

    // --- Список ---

    fn sorted(&self, mut idx: Vec<usize>, sort: Sort) -> Vec<usize> {
        let t = &self.lib.tracks;
        let key = |i: usize| -> (String, String, String) {
            let tr = &t[i];
            let file = text::sort_key(&tr.path);
            match sort {
                Sort::Artist => (text::sort_key(&tr.artist), text::sort_key(&tr.album), file),
                Sort::Album => (text::sort_key(&tr.album), text::sort_key(&tr.artist), file),
                Sort::Title => (text::sort_key(&tr.title), text::sort_key(&tr.artist), file),
                Sort::File => (file, String::new(), String::new()),
            }
        };
        let mut keyed: Vec<((String, String, String), usize)> = idx.drain(..).map(|i| (key(i), i)).collect();
        keyed.sort();
        keyed.into_iter().map(|(_, i)| i).collect()
    }

    /// Пересобирает видимый список после смены вкладки, сортировки или тегов.
    pub fn rebuild(&mut self) {
        let selected = self.items.get(self.sel).copied();
        let all: Vec<usize> = (0..self.lib.tracks.len()).collect();
        self.items = match self.tab {
            Tab::All => self.sorted(all, self.sort).into_iter().map(Item::Track).collect(),
            Tab::Liked => {
                let liked = all.into_iter().filter(|&i| self.lib.is_liked(i)).collect();
                self.sorted(liked, self.sort).into_iter().map(Item::Track).collect()
            }
            Tab::Folders => {
                let mut counts: alloc::collections::BTreeMap<String, usize> = Default::default();
                for t in &self.lib.tracks {
                    *counts.entry(t.folder.clone()).or_default() += 1;
                }
                let mut folders: Vec<(String, usize)> = counts.into_iter().collect();
                folders.sort_by(|a, b| text::sort_key(&a.0).cmp(&text::sort_key(&b.0)));
                self.folders = folders;
                match self.open_folder {
                    Some(f) if f < self.folders.len() => {
                        let name = &self.folders[f].0;
                        let inside: Vec<usize> =
                            all.into_iter().filter(|&i| &self.lib.tracks[i].folder == name).collect();
                        let mut v = alloc::vec![Item::Up];
                        v.extend(self.sorted(inside, Sort::File).into_iter().map(Item::Track));
                        v
                    }
                    _ => {
                        self.open_folder = None;
                        (0..self.folders.len()).map(Item::Folder).collect()
                    }
                }
            }
        };
        if let Some(s) = selected {
            if let Some(pos) = self.items.iter().position(|&it| it == s) {
                self.sel = pos;
            }
        }
        self.clamp_sel();
    }

    fn clamp_sel(&mut self) {
        if self.items.is_empty() {
            self.sel = 0;
            self.top = 0;
            return;
        }
        self.sel = self.sel.min(self.items.len() - 1);
        if self.sel < self.top {
            self.top = self.sel;
        }
        if self.sel >= self.top + ROWS {
            self.top = self.sel + 1 - ROWS;
        }
        self.top = self.top.min(self.items.len().saturating_sub(ROWS));
    }

    fn move_sel(&mut self, delta: i32) {
        if self.items.is_empty() {
            return;
        }
        let n = self.items.len() as i32;
        let mut s = self.sel as i32 + delta;
        if delta.abs() == 1 {
            s = (s + n) % n; // по одной строке — по кругу
        } else {
            s = s.clamp(0, n - 1);
        }
        self.sel = s as usize;
        self.clamp_sel();
    }

    fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.open_folder = None;
        self.sel = 0;
        self.top = 0;
        self.rebuild();
        if let Some(cur) = self.current {
            if let Some(pos) = self.items.iter().position(|&it| it == Item::Track(cur)) {
                self.sel = pos;
                self.top = pos.saturating_sub(ROWS / 2);
                self.clamp_sel();
            }
        }
    }

    fn view_tracks(&self) -> Vec<usize> {
        self.items.iter().filter_map(|it| if let Item::Track(i) = it { Some(*i) } else { None }).collect()
    }

    // --- Воспроизведение ---

    fn play(&mut self, track: usize, out: &mut Vec<Command>) {
        if let Some(cur) = self.current {
            if cur != track {
                self.history.push(cur);
                if self.history.len() > 200 {
                    self.history.remove(0);
                }
            }
        }
        self.current = Some(track);
        out.push(Command::Play { track, start_ms: 0 });
        if self.cover_for != Some(track) {
            self.cover = None;
            self.cover_for = None;
            out.push(Command::LoadCover(track));
        }
    }

    fn activate(&mut self, out: &mut Vec<Command>) {
        match self.items.get(self.sel).copied() {
            Some(Item::Track(i)) => {
                self.context = self.view_tracks();
                self.play(i, out);
            }
            Some(Item::Folder(f)) => {
                self.folder_sel = self.sel;
                self.open_folder = Some(f);
                self.sel = 1;
                self.top = 0;
                self.rebuild();
            }
            Some(Item::Up) => self.close_folder(),
            None => {}
        }
    }

    fn close_folder(&mut self) {
        if self.open_folder.take().is_some() {
            self.rebuild();
            self.sel = self.folder_sel;
            self.top = self.sel.saturating_sub(ROWS / 2);
            self.clamp_sel();
        }
    }

    fn random(&mut self) -> u32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng
    }

    fn step(&mut self, dir: i32, out: &mut Vec<Command>, auto: bool) {
        let Some(cur) = self.current else {
            self.activate(out);
            return;
        };
        if dir < 0 && self.status.pos_ms > 4000 && !auto {
            out.push(Command::Seek(0));
            return;
        }
        if self.context.is_empty() {
            self.context = self.view_tracks();
        }
        if self.context.is_empty() {
            return;
        }
        let list = self.context.clone();
        let next = if dir < 0 && !self.history.is_empty() && self.shuffle {
            self.history.pop()
        } else if self.shuffle && list.len() > 1 {
            let mut n;
            loop {
                n = list[(self.random() as usize) % list.len()];
                if n != cur {
                    break;
                }
            }
            Some(n)
        } else {
            let pos = list.iter().position(|&i| i == cur);
            let len = list.len() as i32;
            match pos {
                None => Some(list[0]),
                Some(p) => {
                    let j = p as i32 + dir;
                    if (0..len).contains(&j) {
                        Some(list[j as usize])
                    } else if self.repeat == Repeat::All || !auto {
                        Some(list[((j + len) % len) as usize])
                    } else {
                        None
                    }
                }
            }
        };
        match next {
            Some(n) => {
                self.play(n, out);
                if let Some(pos) = self.items.iter().position(|&it| it == Item::Track(n)) {
                    self.sel = pos;
                    self.clamp_sel();
                }
            }
            None => {
                out.push(Command::Stop);
            }
        }
    }

    fn toggle_like(&mut self, out: &mut Vec<Command>) {
        let target = self.current.or_else(|| match self.items.get(self.sel) {
            Some(Item::Track(i)) => Some(*i),
            _ => None,
        });
        let Some(i) = target else { return };
        let liked = self.lib.toggle_like(i);
        let title = self.lib.tracks[i].title.clone();
        self.say(if liked {
            format!("♥ «{}» в любимых", title)
        } else {
            format!("«{}» убран из любимых", title)
        });
        out.push(Command::SaveLikes);
        if self.tab == Tab::Liked {
            self.rebuild();
        }
    }

    pub fn say(&mut self, text: String) {
        self.message = Some((text, self.now + 2500));
    }

    /// Обложка загружена платформой.
    pub fn set_cover(&mut self, track: usize, img: Option<Image>) {
        if self.current == Some(track) {
            self.cover = img;
            self.cover_for = Some(track);
        }
    }

    fn menu_value(&self, i: usize) -> String {
        match i {
            0 => (if self.shuffle { "вкл" } else { "выкл" }).to_string(),
            1 => (match self.repeat {
                Repeat::Off => "выкл",
                Repeat::All => "список",
                Repeat::One => "трек",
            })
            .to_string(),
            2 => self.theme().name.to_string(),
            3 => self.sort.label().to_string(),
            _ => String::new(),
        }
    }

    fn menu_action(&mut self, i: usize, dir: i32, out: &mut Vec<Command>) {
        match i {
            0 => self.shuffle = !self.shuffle,
            1 => {
                self.repeat = match (self.repeat, dir < 0) {
                    (Repeat::Off, false) | (Repeat::One, true) => Repeat::All,
                    (Repeat::All, false) | (Repeat::Off, true) => Repeat::One,
                    _ => Repeat::Off,
                }
            }
            2 => {
                let n = THEMES.len();
                self.theme = (self.theme + if dir < 0 { n - 1 } else { 1 }) % n;
            }
            3 => {
                self.sort = self.sort.next();
                self.rebuild();
            }
            4 => {
                self.menu = None;
                self.say("Ищу музыку на карте памяти…".to_string());
                out.push(Command::Rescan);
                return;
            }
            _ => {
                self.menu = None;
                return;
            }
        }
        out.push(Command::SaveSettings);
    }

    // --- Кнопки ---

    /// Один кадр: кнопки и состояние звука. Возвращает команды для платформы.
    pub fn update(&mut self, input: Input, now_ms: u64, status: Status) -> Vec<Command> {
        self.now = now_ms;
        let mut out = Vec::new();
        if status.finished != self.last_finished {
            self.last_finished = status.finished;
            self.failed_in_row = 0;
            if self.repeat == Repeat::One {
                if let Some(cur) = self.current {
                    out.push(Command::Play { track: cur, start_ms: 0 });
                }
            } else {
                self.step(1, &mut out, true);
            }
        }
        if status.failed != self.last_failed {
            self.last_failed = status.failed;
            self.failed_in_row += 1;
            if let Some(cur) = self.current {
                let name = self.lib.tracks[cur].file.clone();
                self.say(format!("Не получается сыграть {}", name));
            }
            // Не крутим список бесконечно, если не играет ничего.
            if self.failed_in_row < 5 {
                self.step(1, &mut out, true);
            }
        }
        self.status = status;
        if let Some((_, until)) = &self.message {
            if now_ms > *until {
                self.message = None;
            }
        }

        let b = input.buttons;
        let pressed = b & !self.prev;
        if pressed != 0 {
            self.held_since = now_ms;
            self.last_repeat = now_ms;
        }
        // Повтор при удержании: сначала пауза, потом всё быстрее.
        let held = now_ms.saturating_sub(self.held_since);
        let interval = if held > 1500 { 35 } else { 90 };
        let repeat_fire = held > 320 && now_ms.saturating_sub(self.last_repeat) >= interval;
        if repeat_fire {
            self.last_repeat = now_ms;
        }
        let act = |mask: u32| pressed & mask != 0 || (b & mask != 0 && repeat_fire);
        self.prev = b;

        if let Some(m) = self.menu {
            if act(UP) {
                self.menu = Some((m + MENU.len() - 1) % MENU.len());
            }
            if act(DOWN) {
                self.menu = Some((m + 1) % MENU.len());
            }
            if pressed & (CROSS | RIGHT) != 0 {
                self.menu_action(m, 1, &mut out);
            } else if pressed & LEFT != 0 {
                self.menu_action(m, -1, &mut out);
            }
            if pressed & (CIRCLE | START) != 0 {
                self.menu = None;
            }
            return out;
        }

        if act(UP) {
            self.move_sel(-1);
        }
        if act(DOWN) {
            self.move_sel(1);
        }
        // Стик вверх-вниз листает быстро, скорость зависит от наклона.
        let dy = input.ly as i32 - 128;
        if dy.abs() > 40 {
            let speed = (dy.abs() - 40) as f32 / 88.0;
            self.stick_acc += speed * speed * 1.2 * dy.signum() as f32;
            let whole = self.stick_acc as i32;
            if whole != 0 {
                self.stick_acc -= whole as f32;
                self.move_sel(whole);
            }
        } else {
            self.stick_acc = 0.0;
        }
        if pressed & CROSS != 0 {
            self.activate(&mut out);
        }
        if pressed & CIRCLE != 0 {
            self.close_folder();
        }
        if pressed & SQUARE != 0 {
            if self.current.is_some() {
                out.push(Command::TogglePause);
            } else {
                self.activate(&mut out);
            }
        }
        if pressed & TRIANGLE != 0 {
            self.toggle_like(&mut out);
        }
        if pressed & RIGHT != 0 {
            self.step(1, &mut out, false);
        }
        if pressed & LEFT != 0 {
            self.step(-1, &mut out, false);
        }
        if self.current.is_some() && self.status.dur_ms > 0 {
            if act(LTRIGGER) {
                out.push(Command::Seek(self.status.pos_ms.saturating_sub(10_000)));
            }
            if act(RTRIGGER) {
                let to = (self.status.pos_ms + 10_000).min(self.status.dur_ms.saturating_sub(500));
                out.push(Command::Seek(to));
            }
        }
        if pressed & SELECT != 0 {
            let tab = match self.tab {
                Tab::All => Tab::Folders,
                Tab::Folders => Tab::Liked,
                Tab::Liked => Tab::All,
            };
            self.set_tab(tab);
            out.push(Command::SaveSettings);
        }
        if pressed & START != 0 {
            self.menu = Some(0);
        }
        out
    }

    // --- Экран ---

    pub fn draw(&mut self, cv: &mut Canvas, font: &mut Font, bars: &[f32], scanning: Option<(usize, usize)>) {
        let th = self.theme();
        cv.clear(th.bg);
        self.draw_tabs(cv, font, th);
        cv.fill(0, 20, WIDTH as i32, 1, th.line);
        self.draw_player(cv, font, th, bars);
        cv.fill(LEFT_W, 21, 1, BOTTOM_Y - 21, th.line);
        self.draw_list(cv, font, th, scanning);
        self.draw_bottom(cv, font, th);
        if let Some(m) = self.menu {
            self.draw_menu(cv, font, th, m);
        }
    }

    fn draw_tabs(&self, cv: &mut Canvas, font: &mut Font, th: &Theme) {
        let mut x = 8.0;
        for (tab, label) in [(Tab::All, "Все треки"), (Tab::Folders, "Папки"), (Tab::Liked, "♥ Любимые")]
        {
            let active = self.tab == tab;
            let w = font.draw(cv, x, 3, label, font::NORMAL, active, if active { th.fg } else { th.dim });
            if active {
                cv.fill(x as i32, 18, w as i32, 2, th.accent);
            }
            x += w + 18.0;
        }
        let mut right = String::new();
        if let Some(p) = self.battery {
            right.push_str(&format!("{}%", p));
        }
        if let Some((h, m)) = self.clock {
            if !right.is_empty() {
                right.push_str("  ");
            }
            right.push_str(&format!("{:02}:{:02}", h, m));
        }
        if !right.is_empty() {
            let w = font.width(&right, font::SMALL);
            font.draw(cv, WIDTH as f32 - 8.0 - w, 4, &right, font::SMALL, false, th.dim);
        }
    }

    fn draw_player(&mut self, cv: &mut Canvas, font: &mut Font, th: &Theme, bars: &[f32]) {
        let cx = (LEFT_W - COVER as i32) / 2;
        let cy = 28;
        let track = self.current.map(|i| self.lib.tracks[i].clone());
        match &self.cover {
            Some(img) => cv.image(img, cx, cy),
            None => {
                let seed = match &track {
                    Some(t) if !t.album.is_empty() => t.album.clone(),
                    Some(t) if !t.artist.is_empty() => t.artist.clone(),
                    Some(t) => t.title.clone(),
                    None => "mus-term".to_string(),
                };
                if self.swirl.as_ref().map(|(s, _)| s != &seed).unwrap_or(true) {
                    self.swirl = Some((seed.clone(), cover::swirl(&seed, COVER)));
                }
                if let Some((_, img)) = &self.swirl {
                    cv.image(img, cx, cy);
                }
            }
        }
        let w = (LEFT_W - 16) as f32;
        let (title, artist) = match &track {
            Some(t) => {
                let mut a = t.artist.clone();
                if !t.album.is_empty() {
                    if !a.is_empty() {
                        a.push_str(" · ");
                    }
                    a.push_str(&t.album);
                }
                (t.title.clone(), a)
            }
            None => ("ничего не играет".to_string(), "выбери трек и нажми ✕".to_string()),
        };
        let center = |font: &Font, s: &str, size: u8| -> f32 {
            let s = font.fit(s, size, w);
            (LEFT_W as f32 - font.width(&s, size)) / 2.0
        };
        let tx = center(font, &title, font::NORMAL);
        font.draw_fit(cv, tx, 161, &title, font::NORMAL, true, th.fg, w);
        let ax = center(font, &artist, font::SMALL);
        font.draw_fit(cv, ax, 178, &artist, font::SMALL, false, th.dim, w);

        // Визуализатор.
        let vy = 194;
        let vh = 26;
        let count = bars.len().max(1);
        let vx = 12;
        let vw = LEFT_W - 24;
        let bw = vw as f32 / count as f32;
        let playing = self.status.playing && !self.status.paused;
        for (i, v) in bars.iter().enumerate() {
            let h = if playing { ((v * vh as f32) as i32).max(1) } else { 1 };
            let x = vx + (i as f32 * bw + bw * 0.15) as i32;
            let bwi = (bw * 0.7).max(1.0) as i32;
            cv.fill(x, vy + vh - h, bwi, h, th.accent);
        }

        // Полоса прогресса.
        let py = 226;
        let px = 12;
        let pw = LEFT_W - 24;
        cv.fill(px, py, pw, 2, th.dim);
        let dur = self.status.dur_ms;
        if dur > 0 {
            let done = ((self.status.pos_ms.min(dur) as u64 * pw as u64) / dur as u64) as i32;
            cv.fill(px, py, done, 2, th.accent);
            cv.disc((px + done) as f32, py as f32 + 1.0, 3.5, th.accent);
        }
        let pos = clock_str(if track.is_some() { self.status.pos_ms } else { 0 });
        let total = clock_str(if track.is_some() { dur } else { 0 });
        font.draw(cv, px as f32, 234, &pos, font::SMALL, false, th.fg);
        let tw = font.width(&total, font::SMALL);
        font.draw(cv, (px + pw) as f32 - tw, 234, &total, font::SMALL, false, th.fg);

        // Режимы между временем: перемешивание, повтор, сердце, пауза.
        let liked = self.current.map(|i| self.lib.is_liked(i)).unwrap_or(false);
        let adv = font.advance(font::SMALL);
        let marks: [(&str, Color); 4] = [
            (
                if self.status.paused {
                    "‖"
                } else if playing {
                    "▶"
                } else {
                    "■"
                },
                th.accent,
            ),
            ("⇄", if self.shuffle { th.accent } else { th.dim }),
            (
                match self.repeat {
                    Repeat::One => "↻1",
                    _ => "↻",
                },
                if self.repeat != Repeat::Off { th.accent } else { th.dim },
            ),
            (if liked { "♥" } else { "♡" }, if liked { th.heart } else { th.dim }),
        ];
        let total_w: f32 = marks.iter().map(|(s, _)| s.chars().count() as f32 * adv).sum::<f32>() + 3.0 * adv;
        let mut mx = (LEFT_W as f32 - total_w) / 2.0;
        for (s, c) in marks {
            mx += font.draw(cv, mx, 234, s, font::SMALL, false, c) + adv;
        }
    }

    fn draw_list(&mut self, cv: &mut Canvas, font: &mut Font, th: &Theme, scanning: Option<(usize, usize)>) {
        let adv = font.advance(font::NORMAL);
        let title = match (self.tab, self.open_folder) {
            (Tab::Folders, Some(f)) => folder_label(&self.folders[f].0).to_string(),
            (Tab::Folders, None) => format!("{} папок", self.folders.len()),
            (Tab::Liked, _) => format!("{} любимых", self.items.len()),
            (Tab::All, _) => format!("{} треков", self.items.len()),
        };
        let right = match scanning {
            Some((a, b)) if b > 0 => format!("теги {}/{}", a, b),
            _ if self.tab != Tab::Folders => format!("сорт: {}", self.sort.label()),
            _ => String::new(),
        };
        let rw = font.width(&right, font::SMALL);
        font.draw(cv, LIST_R as f32 - rw, 24, &right, font::SMALL, false, th.dim);
        font.draw_fit(
            cv,
            LIST_X as f32 + 2.0,
            24,
            &title,
            font::SMALL,
            false,
            th.dim,
            (LIST_R - LIST_X) as f32 - rw - 12.0,
        );

        if self.items.is_empty() {
            let lines: &[&str] = match self.tab {
                Tab::Liked if !self.lib.tracks.is_empty() => {
                    &["Здесь будут любимые треки.", "", "Нажми △ у играющего трека."]
                }
                _ if self.lib.roots_found.is_empty() || self.lib.tracks.is_empty() => &[
                    "Здесь будет твоя музыка.",
                    "",
                    "Скопируй MP3 в папку MUSIC",
                    "на карте памяти (ms0:/MUSIC),",
                    "затем START → Обновить музыку.",
                ],
                _ => &["Пусто."],
            };
            for (i, l) in lines.iter().enumerate() {
                font.draw(cv, LIST_X as f32 + 4.0, LIST_Y + 8 + i as i32 * 16, l, font::NORMAL, false, th.dim);
            }
            return;
        }

        cv.set_clip(LIST_X, LIST_Y, LIST_R - LIST_X + 6, ROWS as i32 * ROW_H);
        for row in 0..ROWS {
            let idx = self.top + row;
            let Some(item) = self.items.get(idx).copied() else { break };
            let y = LIST_Y + row as i32 * ROW_H;
            let selected = idx == self.sel;
            if selected {
                cv.fill(LIST_X, y, LIST_R - LIST_X, ROW_H, th.sel);
            }
            let fg = if selected { th.sel_fg } else { th.fg };
            let ty = y + 1;
            let mut x = LIST_X as f32 + 3.0;
            match item {
                Item::Track(i) => {
                    let playing = self.current == Some(i);
                    let mark = if playing {
                        if self.status.paused {
                            "‖"
                        } else {
                            "▶"
                        }
                    } else if selected {
                        ">"
                    } else {
                        " "
                    };
                    font.draw(cv, x, ty, mark, font::NORMAL, false, th.accent);
                    x += adv * 1.6;
                    let t = &self.lib.tracks[i];
                    let dur = if t.duration_ms > 0 { clock_str(t.duration_ms) } else { String::new() };
                    let heart = self.lib.is_liked(i);
                    let right_w = font.width(&dur, font::SMALL) + 16.0;
                    let main = t.display();
                    let color = if playing { th.accent } else { fg };
                    font.draw_fit(cv, x, ty, &main, font::NORMAL, playing, color, LIST_R as f32 - x - right_w - 4.0);
                    let dw = font.width(&dur, font::SMALL);
                    font.draw(
                        cv,
                        LIST_R as f32 - 14.0 - dw,
                        ty + 2,
                        &dur,
                        font::SMALL,
                        false,
                        if selected { fg } else { th.dim },
                    );
                    if heart {
                        font.draw(cv, LIST_R as f32 - 11.0, ty, "♥", font::NORMAL, false, th.heart);
                    }
                }
                Item::Folder(f) => {
                    font.draw(cv, x, ty, if selected { ">" } else { " " }, font::NORMAL, false, th.accent);
                    x += adv * 1.6;
                    let (name, count) = &self.folders[f];
                    let cnt = format!("{}", count);
                    let cw = font.width(&cnt, font::SMALL);
                    font.draw(
                        cv,
                        LIST_R as f32 - 4.0 - cw,
                        ty + 2,
                        &cnt,
                        font::SMALL,
                        false,
                        if selected { fg } else { th.dim },
                    );
                    let label = format!("▸ {}", folder_label(name));
                    font.draw_fit(cv, x, ty, &label, font::NORMAL, false, fg, LIST_R as f32 - x - cw - 10.0);
                }
                Item::Up => {
                    font.draw(cv, x, ty, if selected { ">" } else { " " }, font::NORMAL, false, th.accent);
                    x += adv * 1.6;
                    font.draw(cv, x, ty, ".. назад", font::NORMAL, false, th.dim);
                }
            }
        }
        cv.reset_clip();
        // Полоса прокрутки.
        let n = self.items.len();
        if n > ROWS {
            let track_h = ROWS as i32 * ROW_H;
            let h = ((ROWS * track_h as usize) / n).max(10) as i32;
            let y = LIST_Y + ((self.top * (track_h - h) as usize) / (n - ROWS)) as i32;
            cv.fill(LIST_R + 3, LIST_Y, 2, track_h, th.line);
            cv.fill(LIST_R + 3, y, 2, h, th.dim);
        }
    }

    fn draw_bottom(&self, cv: &mut Canvas, font: &mut Font, th: &Theme) {
        cv.fill(0, BOTTOM_Y - 1, WIDTH as i32, 1, th.line);
        let y = BOTTOM_Y + 3;
        if let Some((msg, _)) = &self.message {
            font.draw_fit(cv, 8.0, y, msg, font::SMALL, false, th.fg, WIDTH as f32 - 16.0);
            return;
        }
        let mut x = 6.0f32;
        let hint = |cv: &mut Canvas, font: &mut Font, x: &mut f32, icon: Option<Button>, key: &str, label: &str| {
            if let Some(b) = icon {
                button_icon(cv, b, *x as i32, BOTTOM_Y + 2, 13);
                *x += 15.0;
            } else {
                *x += font.draw(cv, *x, y, key, font::SMALL, true, th.accent) + 3.0;
            }
            *x += font.draw(cv, *x, y, label, font::SMALL, false, th.dim) + 9.0;
        };
        if self.menu.is_some() {
            hint(cv, font, &mut x, Some(Button::Cross), "", "изменить");
            hint(cv, font, &mut x, None, "←→", "значение");
            hint(cv, font, &mut x, Some(Button::Circle), "", "закрыть");
            return;
        }
        hint(cv, font, &mut x, Some(Button::Cross), "", "играть");
        hint(cv, font, &mut x, Some(Button::Square), "", "пауза");
        hint(cv, font, &mut x, Some(Button::Triangle), "", "♥");
        if self.open_folder.is_some() {
            hint(cv, font, &mut x, Some(Button::Circle), "", "назад");
        }
        hint(cv, font, &mut x, None, "←→", "трек");
        hint(cv, font, &mut x, None, "L R", "±10с");
        hint(cv, font, &mut x, None, "SELECT", "вкладка");
        hint(cv, font, &mut x, None, "START", "меню");
    }

    fn draw_menu(&self, cv: &mut Canvas, font: &mut Font, th: &Theme, sel: usize) {
        let w = 280;
        let h = 30 + MENU.len() as i32 * 20;
        let x = (WIDTH as i32 - w) / 2;
        let y = (BOTTOM_Y - h) / 2 + 6;
        // Тень и рамка в стиле терминала.
        for yy in y..y + h {
            for xx in x..x + w {
                cv.blend(xx + 4, yy + 4, Color::rgb(0), 70);
            }
        }
        cv.fill(x, y, w, h, th.bg);
        cv.rect(x, y, w, h, th.accent);
        font.draw(cv, x as f32 + 12.0, y + 6, "Меню", font::NORMAL, true, th.accent);
        for (i, label) in MENU.iter().enumerate() {
            let ry = y + 26 + i as i32 * 20;
            let active = i == sel;
            if active {
                cv.fill(x + 6, ry - 2, w - 12, 19, th.sel);
            }
            let fg = if active { th.sel_fg } else { th.fg };
            font.draw(cv, x as f32 + 14.0, ry, if active { ">" } else { " " }, font::NORMAL, false, th.accent);
            font.draw(cv, x as f32 + 28.0, ry, label, font::NORMAL, false, fg);
            let v = self.menu_value(i);
            if !v.is_empty() {
                let s = format!("◀ {} ▶", v);
                let vw = font.width(&s, font::NORMAL);
                font.draw(
                    cv,
                    (x + w) as f32 - 14.0 - vw,
                    ry,
                    &s,
                    font::NORMAL,
                    false,
                    if active { th.accent } else { th.dim },
                );
            }
        }
        let _ = HEIGHT;
    }
}

fn folder_label(name: &str) -> &str {
    if name.is_empty() {
        "MUSIC"
    } else {
        name
    }
}

pub fn clock_str(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
