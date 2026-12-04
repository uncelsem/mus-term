# mus-term

**mus-term** — музыкальный плеер для терминала на Rust: локальная Hi-Res библиотека, SoundCloud, YouTube Music и интернет-радио в одном бинарнике для Linux и Windows. Обложки рисуются прямо в терминале, рядом визуализатор и караоке-текст, а интерфейс сам подстраивается под цветовую тему твоего терминала.

![mus-term](assets/demo.gif)

## Установка одной командой

### Linux: Arch, Debian, Ubuntu, Fedora (x86_64 и aarch64)

```sh
curl -fsSL https://raw.githubusercontent.com/uncelsem/mus-term/main/install.sh | sh
```

Скрипт скачивает готовый бинарник из последнего релиза в `~/.local/bin/music`, при необходимости ставит звуковую библиотеку ALSA (`alsa-lib` на Arch, `libasound2` на Debian, спросит пароль `sudo`) и добавляет `~/.local/bin` в `PATH`. Если `curl` нет (чистый Debian), то же самое через `wget`:

```sh
wget -qO- https://raw.githubusercontent.com/uncelsem/mus-term/main/install.sh | sh
```

### Arch Linux (пакет pacman)

К релизам с тегом, созданным вручную (например `v0.5.0`), прикладывается пакет `mus-term-*-x86_64.pkg.tar.zst`: скачай его со [страницы релизов](https://github.com/uncelsem/mus-term/releases/latest) и установи через `sudo pacman -U ./mus-term-*.pkg.tar.zst`. Пакет основан на вкладе https://github.com/Namilsk.

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/uncelsem/mus-term/main/install.ps1 | iex
```

### Windows (CMD / Командная строка)

```cmd
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/uncelsem/mus-term/main/install.ps1 | iex"
```

Повторный запуск той же команды обновляет плеер до последней версии. Релиз публикуется автоматически после каждого изменения в ветке `main`.

После установки открывай любой терминал и пиши:

```sh
music
```

- Если открыть терминал прямо внутри папки с музыкой и написать `music`, плеер сразу откроет треки из этой папки.
- Можно передать папку явно: `music ~/Music` (Linux) или `music "D:\Music"` (Windows).
- `F1` «все треки» показывает музыку из всех папок библиотеки без дублей. Из копий выбирается та, что ближе к корню библиотеки.
- `F4` «плейлисты» открывает папки со всеми их треками. Раскладывай музыку по папкам в файловом менеджере.
- `F5` или «Играть папку» запускает открытую папку вместе с подпапками. `Backspace`, `..` и клик по пути ведут назад. Файлы `.m3u` и `.m3u8` открываются в режиме чтения.

### Сборка из исходников на Linux

Нужны `rust` (`cargo`), `pkg-config` и заголовочные файлы ALSA:
- Debian / Ubuntu: `sudo apt install build-essential libasound2-dev pkg-config`
- Fedora: `sudo dnf install alsa-lib-devel pkgconf-pkg-config`
- Arch: `sudo pacman -S alsa-lib pkgconf`

```sh
cargo build --release --locked
cp target/release/mus-term ~/.local/bin/music
```

## Возможности

- **Hi-Res локальный звук из коробки (один бинарник):** FLAC, WAV, ALAC, MP3, OGG, Opus, AAC/M4A, sinc-ресемплинг (`rubato`), на Linux вывод через ALSA / PipeWire / PulseAudio (F32/F64/I32/I16/U16), на Windows — WASAPI Shared + событийный **WASAPI Exclusive** с выбором ЦАП (`O`).
- **Обложки и визуализация:** `ASCII` (цветные символы), `Pixel` (`▀`) и `HD` (графика Kitty, Sixel или iTerm2 с переходом на Pixel, если терминал её не поддерживает). Режимы `диск` / `3d ось` / `статика` (`V`), анимация сборки частицами, FFT-визуализатор (Вокруг обложки → Столбики → Выкл, клавиша `E`). В режимах «статика» и «3d ось» спектр обрамляет обложку сплошными полосами с градиентом.
- **Вид плеера (`Tab` / `F`):** Split → Обложка + караоке → Обложка | текст → Чистая обложка → Split. Караоке поддерживает подсветку активного слова (`.lrc`, встроенные теги, автопоиск `lrclib.net` + кэш).
- **Стриминг:**
  - **YouTube Music (`2`):** полноэкранный каталог с обложками, поиск треков и альбомов, кнопка **«Моя волна»** с автопродолжением, быстрый запуск, стрим с перемоткой (HTTP Range + LRU), скачивание трека (`D`), автоустановка `yt-dlp` одной кнопкой (`I`), вход в аккаунт через Настройки (`O` — импорт cookies из браузера / `cookies.txt` или OAuth по коду) и управление коллекциями (`F5`).
  - **SoundCloud (`4`):** поиск треков и открытие ссылок на трек, плейлист или профиль прямо через API SoundCloud, без yt-dlp и других внешних программ. Трек скачивается в кэш (до 1 ГБ, старые файлы удаляются сами) и играет с полной перемоткой, следующий трек загружается заранее. **Сердечко `♥`** (клик по `♡` в списке или в плеере, клавиша `L`) сохраняет трек с тегами и обложкой в папку `SoundCloud` внутри библиотеки, и он сразу появляется в локальных треках.
  - **Интернет-радио (`3`):** 21 кураторская станция (включая Radio Paradise FLAC, SomaFM, Nightride FM, Radio Record) + поиск по `radio-browser.info`, ICY-метаданные, избранное (`B`).

- **Цвета из темы терминала:** интерфейс использует палитру терминала (16 ANSI-цветов), поэтому mus-term выглядит родным в Catppuccin, Gruvbox, Nord, Dracula, светлых и тёмных темах. Цвета обложек и визуализатора берутся из картинки трека.

## Основные клавиши

| Клавиша | Действие |
|---|---|
| `Space` | Пауза / Пуск |
| `←` / `→` | Перемотка −10с / +10с |
| `N` / `P` | Следующий / Предыдущий трек |
| `Tab` / `F` | Сменить вид плеера · `Esc` возвращает в Split |
| `V` / `G` / `E` | Режим обложки / ASCII → Pixel → HD / визуализатор |
| `H` / `Р` | Показать или скрыть руки в Zen с обложкой по центру |
| `1` / `2` / `3` / `4` | Локальные / YouTube Music / Радио / SoundCloud |
| `L` / клик по `♡` | Сохранить трек SoundCloud в библиотеку |
| `/` | Поиск · `S` / `Shift+S` — сортировка · `Z` / `R` — `⇄` / `↻` |
| `O` | Настройки (смена папки `C`, выбор ЦАП, WASAPI Shared/Exclusive `M`) |
| `?` / `Q` | Справка / Выход |

## Благодарности

mus-term основан на [music-cli](https://github.com/noobsera13-hash/music-cli) от noobsera13-hash (лицензия MIT). Пакет для Arch сделан на основе вклада [Namilsk](https://github.com/Namilsk).
