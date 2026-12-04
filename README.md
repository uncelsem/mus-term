<div align="center">

# mus-term

**Музыкальный плеер для терминала: твоя библиотека, SoundCloud, YouTube Music и радио в одном окне.**

[![Релиз](https://img.shields.io/github/v/release/uncelsem/mus-term?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7)](https://github.com/uncelsem/mus-term/releases/latest)
[![Сборка](https://img.shields.io/github/actions/workflow/status/uncelsem/mus-term/build.yml?branch=main&label=%D1%81%D0%B1%D0%BE%D1%80%D0%BA%D0%B0)](https://github.com/uncelsem/mus-term/actions/workflows/build.yml)
![Rust](https://img.shields.io/badge/Rust-2024-orange?logo=rust)
![Linux · macOS · Windows · Android](https://img.shields.io/badge/Linux%20%C2%B7%20macOS%20%C2%B7%20Windows%20%C2%B7%20Android-x86__64%20%C2%B7%20arm64-informational)
[![Лицензия MIT](https://img.shields.io/badge/%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-MIT-green)](LICENSE)

![mus-term: играет A Cruel Angel's Thesis, обложка вращается в 3D, вокруг визуализатор](assets/demo.gif)

</div>

Один бинарник на Rust без зависимостей от Python, ffmpeg или браузера. Обложки рисуются прямо в терминале (настоящими картинками в Kitty, WezTerm, iTerm2 и терминалах с Sixel), вокруг обложки играет визуализатор, текст песни идёт караоке, а интерфейс берёт цвета из темы твоего терминала.

## Установка

Одна команда ставит и обновляет плеер. Запуск — `music`.

**Linux** (Arch, Debian, Ubuntu, Fedora · x86_64 и aarch64) и **macOS** (Apple Silicon и Intel), в Терминале:

```sh
curl -fsSL https://raw.githubusercontent.com/uncelsem/mus-term/main/install.sh | sh
```

**Windows** (PowerShell):

```powershell
irm https://raw.githubusercontent.com/uncelsem/mus-term/main/install.ps1 | iex
```

**Android** (64-битные телефоны, Android 8+):

- **APK**: скачай [`mus-term.apk`](https://github.com/uncelsem/mus-term/releases/latest/download/mus-term.apk) и установи. Терминал встроен, плеер сам открывает папку «Музыка» телефона. Под экраном есть ряд кнопок: стрелки, ESC, пауза, ♥ и «Вставить». Щипок меняет размер шрифта.
- **Termux**: та же команда, что для Linux, ставит плеер в Termux. Для доступа к музыке телефона один раз выполни `termux-setup-storage`, потом запускай `music ~/storage/music`.

<details>
<summary>Другие способы: wget, CMD, пакет для Arch, сборка из исходников</summary>

Без `curl` (чистый Debian):

```sh
wget -qO- https://raw.githubusercontent.com/uncelsem/mus-term/main/install.sh | sh
```

Windows из CMD:

```cmd
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/uncelsem/mus-term/main/install.ps1 | iex"
```

Пакет для pacman прикладывается к релизам с вручную созданным тегом (например `v0.5.0`): скачай `mus-term-*-x86_64.pkg.tar.zst` со [страницы релизов](https://github.com/uncelsem/mus-term/releases) и поставь через `sudo pacman -U ./mus-term-*.pkg.tar.zst`.

Для сборки из исходников нужны Rust, а на Linux ещё `pkg-config` и заголовки ALSA:

- macOS: Xcode Command Line Tools (`xcode-select --install`) и [rustup](https://rustup.rs)
- Arch: `sudo pacman -S rust alsa-lib pkgconf`
- Debian / Ubuntu: `sudo apt install build-essential libasound2-dev pkg-config`
- Fedora: `sudo dnf install alsa-lib-devel pkgconf-pkg-config`

```sh
cargo build --release --locked
cp target/release/mus-term ~/.local/bin/music
```

</details>

На macOS скачивается универсальный бинарник для Apple Silicon и Intel: звук идёт через CoreAudio, ничего доустанавливать не нужно, `~/.local/bin` добавляется в `PATH` для zsh. Для HD-обложек на Mac подойдут iTerm2, WezTerm или Kitty, в стандартном Терминале обложки рисуются символами.

Linux-установщик кладёт плеер в `~/.local/bin/music`, при необходимости ставит звуковую библиотеку ALSA (спросит пароль `sudo`) и добавляет `~/.local/bin` в `PATH` для bash, zsh и fish. Windows-установщик кладёт `music.exe` в `%LOCALAPPDATA%\music-cli` и добавляет папку в `PATH`.

**Обновление** — та же команда. Новый релиз собирается автоматически после каждого изменения в `main`.

## Источники музыки

Переключаются цифрами `1`–`4` или кликом по вкладкам.

### `1` Локальная библиотека

- FLAC, WAV, ALAC, MP3, OGG, Opus, AAC/M4A в исходном качестве до 24 бит / 192 кГц, ресемплинг sinc. Вывод через ALSA / PipeWire / PulseAudio на Linux, CoreAudio на macOS, WASAPI (включая Exclusive) на Windows.
- Открой терминал в папке с музыкой и напиши `music`, или передай папку: `music ~/Music`, `music "D:\Music"`.
- Виды: `F1` все треки (без дублей), `F2` альбомы, `F3` исполнители, `F4` папки как плейлисты. `F5` играет открытую папку с подпапками, читаются `.m3u` и `.m3u8`.
- Сортировка `S` и `Shift+S`, поиск `/`.

### `4` SoundCloud

- Работает напрямую через API SoundCloud, без yt-dlp и аккаунта.
- При открытии показывает **популярное**: чарт Top 50 или Trending.
- Поиск по тексту `/` или вставка ссылки на трек, плейлист или профиль.
- Результаты — **сетка карточек с обложками**: `←` `→` по карточкам, `↑` `↓` по рядам, клик или `Enter` играет.
- **Плейлисты и альбомы**: результаты разделены на вкладки `F1 треки` и `F2 плейлисты`, у карточек плейлистов значок `▤` и число треков. Клик открывает плейлист в той же сетке (даже на сотни треков), `Backspace` или «← Назад» возвращает к результатам. Ссылка на профиль показывает и его плейлисты, и треки.
- **Сердечко на плейлисте** скачивает все его треки в папку `SoundCloud/<название плейлиста>` с прогрессом «сохраняю 12 из 60». Уже сохранённые треки пропускаются, так что прерванное сохранение можно продолжить.
- **Волна SoundCloud**: когда в очереди остаётся последний трек, mus-term подбирает похожие треки и играет дальше без остановки (при выключенном повторе).
- **Удаление**: нажатие на `♥` у сохранённого трека спрашивает «удалить?», второе нажатие удаляет файл из библиотеки.
- **Сердечко `♡` → `♥`**: клик по сердечку на карточке или рядом с названием в плеере (или клавиша `L`) сохраняет трек с названием, исполнителем и обложкой в папку `SoundCloud` внутри библиотеки, и он сразу появляется в локальных треках.
- Трек играет из локального кэша (до 1 ГБ, старое удаляется само) с полной перемоткой, следующий трек скачивается заранее.
- **SoundCloud и YouTube Music подстраховывают друг друга.** Если трек на SoundCloud защищён DRM или недоступен в регионе, mus-term находит эту же песню на YouTube Music (по названию, исполнителю и длительности) и играет её оттуда. Если поиск на SoundCloud ничего не нашёл, в той же сетке появляются результаты YouTube Music. Сердечко работает для всех: треки с YouTube сохраняются в папку `YouTube Music` рядом с `SoundCloud`.

### `2` YouTube Music

- Каталог с обложками: главная, навигатор, библиотека, лайки (`F1`–`F4`), поиск треков и альбомов.
- «Моя волна» (`M`) с бесконечным продолжением, стрим с перемоткой, скачивание трека (`D`).
- Вход в аккаунт в настройках (`O`): cookies из браузера или `cookies.txt`, либо OAuth по коду. Управление плейлистами и лайками — `F5`.
- Для части треков нужен [yt-dlp](https://github.com/yt-dlp/yt-dlp), плеер скачает его сам по `I`.

### `3` Интернет-радио

- 30 подобранных станций (Radio Paradise FLAC, SomaFM, Nightride FM, Radio Record, украинские Хіт FM, Kiss FM, Radio ROKS, Українське радіо и другие) и поиск по radio-browser.info.
- Название играющей песни из ICY-метаданных, избранные станции `B`.

## Внешний вид

- **Цвета темы терминала.** Интерфейс использует 16 цветов палитры терминала, поэтому mus-term выглядит родным в Catppuccin, Gruvbox, Nord, Dracula, светлых и тёмных темах.
- **Обложки:** цветной ASCII, пиксели `▀` или HD-картинка (Kitty, Sixel, iTerm2) — `G`. Режимы диск, 3D-ось и статика — `V`.
- **Визуализатор** вокруг обложки или столбиками — `E`. Цвета берутся из обложки трека.
- **Виды плеера** — `Tab`: Split → обложка и караоке → обложка и текст → только обложка. В Zen-режиме `H` показывает руки по краям обложки.
- **Плавный переход между треками** — `X`: выкл → 3 → 6 → 10 секунд. Конец трека затихает под начало следующего без провала громкости; работает в локальной библиотеке, SoundCloud и волне. По умолчанию выключен: треки идут бесшовно.
- **Текст песен:** `.lrc` рядом с файлом, встроенные теги или автоматический поиск на lrclib.net, подсветка текущего слова.

## Клавиши

| Клавиша | Действие |
|---|---|
| `Space` | пауза / продолжить |
| `←` `→` | перемотка ±10 с (в сетке SoundCloud и YouTube — выбор карточки) |
| `Shift+←` `Shift+→`, `N` `P` | предыдущий / следующий трек |
| `↑` `↓`, `J` `K`, колесо мыши | навигация по списку |
| `Enter`, клик | играть выбранное |
| `1` `2` `3` `4` | локальные / YouTube Music / радио / SoundCloud |
| `/` | поиск (`Esc` — выход из поиска) |
| `L`, клик по `♡` | сохранить трек или весь плейлист; `♥` ещё раз — удалить из библиотеки |
| `Delete` дважды | удалить выбранный трек с диска |
| `Backspace` | назад из открытого плейлиста SoundCloud |
| `D` | скачать трек YouTube Music |
| `B` | станция радио в избранное |
| `+` `-` | громкость |
| `Z` `R` | перемешивание / повтор |
| `X` | плавный переход: выкл / 3 / 6 / 10 с |
| `Tab`, `F` | сменить вид плеера (`Esc` — назад в Split) |
| `V` `G` `E` `H` | режим обложки / ASCII–пиксели–HD / визуализатор / руки |
| `O` | настройки: папка библиотеки, аудиовыход, WASAPI Exclusive на Windows |
| `?` | справка |
| `Q` | выход |

Клавиши работают и в русской раскладке.

## Частые проблемы

- **`curl: (22) … 404` при установке.** Ещё публикуется новый релиз: подожди пару минут и повтори команду.
- **`music: command not found` после установки.** Открой новый терминал: установщик добавил `~/.local/bin` в `PATH`. Или запусти напрямую `~/.local/bin/music`.
- **Нет звука на Linux.** Нужна библиотека ALSA (`alsa-lib` на Arch, `libasound2` на Debian). С PipeWire и PulseAudio она работает через их ALSA-мост. Аудиовыход выбирается в настройках `O`.
- **Обложки выглядят блоками.** HD-картинки работают в Kitty, WezTerm, iTerm2, foot, Konsole и других терминалах с Sixel; в остальных используется режим `▀`. Переключение — `G`.

## Благодарности

mus-term основан на [music-cli](https://github.com/noobsera13-hash/music-cli) от noobsera13-hash и распространяется по той же [лицензии MIT](LICENSE). Пакет для Arch сделан на основе вклада [Namilsk](https://github.com/Namilsk).
