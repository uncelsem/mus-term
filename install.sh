#!/usr/bin/env sh
# mus-term installer for Linux (Arch, Debian/Ubuntu, Fedora, ChromeOS Linux, Puppy, Tiny Core and others),
# FreeBSD, macOS and Android (Termux)
# Usage: curl -fsSL https://raw.githubusercontent.com/uncelsem/mus-term/main/install.sh | sh

set -eu

OWNER="uncelsem"
REPO="mus-term"
BIN_DIR="${HOME}/.local/bin"
BIN_PATH="${BIN_DIR}/music"

OS="$(uname -s)"
ARCH="$(uname -m)"
# Termux on Android reports Linux: the Android build plays through AAudio and
# goes straight into Termux's own bin folder, which is already in PATH.
if [ "$(uname -o 2>/dev/null)" = "Android" ] || [ -n "${TERMUX_VERSION:-}" ]; then
    OS="Android"
    case "$ARCH" in
        aarch64|arm64) ASSET="music-android-aarch64" ;;
        armv7l|armv8l|arm) ASSET="music-android-armv7" ;;
        *)
            echo "Only ARM phones are supported on Android (found: $ARCH)." >&2
            exit 1
            ;;
    esac
    BIN_DIR="${PREFIX:-/data/data/com.termux/files/usr}/bin"
    BIN_PATH="${BIN_DIR}/music"
fi
case "$OS" in
    Android)
        ;;
    Darwin)
        # One universal binary runs on both Apple Silicon and Intel Macs.
        ASSET="music-macos-universal"
        ;;
    Linux)
        ;;
    FreeBSD)
        case "$ARCH" in
            amd64|x86_64) ASSET="music-freebsd-x86_64" ;;
            *)
                echo "Only 64-bit x86 is built for FreeBSD (found: $ARCH)." >&2
                echo "Build from source instead: cargo build --release --locked" >&2
                exit 1
                ;;
        esac
        ;;
    *)
        echo "Unsupported system: $OS. Build from source: cargo build --release --locked" >&2
        exit 1
        ;;
esac
[ "$OS" != "Linux" ] || case "$ARCH" in
    x86_64|amd64)
        ASSET="music-linux-x86_64"
        ;;
    aarch64|arm64)
        ASSET="music-linux-aarch64"
        ;;
    i386|i486|i586|i686|x86)
        ASSET="music-linux-i686"
        ;;
    armv7l|armv7|armv8l|armhf)
        # 32-bit ARM, for example Raspberry Pi OS 32-bit.
        ASSET="music-linux-armv7"
        ;;
    *)
        echo "Unsupported architecture: $ARCH" >&2
        echo "Build from source instead: cargo build --release --locked" >&2
        exit 1
        ;;
esac

# Обычная сборка требует glibc 2.35 или новее. Старым и крошечным системам (Puppy,
# Tiny Core, Alpine с musl, старые Debian/Ubuntu) нужна статическая: один файл без
# зависимостей. Компьютеры без SSE2 (Pentium III, Athlon) получают сборку i586.
STATIC=""
if [ "$OS" = "Linux" ]; then
    glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc //p')"
    major="${glibc%%.*}"
    minor="${glibc#*.}"
    minor="${minor%%.*}"
    if [ -z "$glibc" ] || [ "${major:-0}" -lt 2 ] 2>/dev/null \
        || { [ "${major:-0}" -eq 2 ] && [ "${minor:-0}" -lt 35 ]; } 2>/dev/null; then
        STATIC=1
    fi
    [ -n "${MUS_TERM_STATIC:-}" ] && STATIC=1
    case "$ASSET" in
        music-linux-i686)
            if [ -r /proc/cpuinfo ] && ! grep -qw sse2 /proc/cpuinfo; then
                ASSET="music-linux-i586-static"
            elif [ -n "$STATIC" ]; then
                ASSET="music-linux-i686-static"
            fi
            ;;
        music-linux-x86_64|music-linux-aarch64)
            [ -n "$STATIC" ] && ASSET="${ASSET}-static"
            ;;
    esac
fi

DOWNLOAD_URL="https://github.com/${OWNER}/${REPO}/releases/latest/download/${ASSET}"

as_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    else
        return 1
    fi
}

has_alsa() {
    if command -v ldconfig >/dev/null 2>&1 && ldconfig -p 2>/dev/null | grep -q 'libasound\.so\.2'; then
        return 0
    fi
    for dir in /usr/lib /usr/lib64 /usr/lib32 /usr/lib/x86_64-linux-gnu /usr/lib/aarch64-linux-gnu /usr/lib/i386-linux-gnu /usr/lib/arm-linux-gnueabihf /lib/x86_64-linux-gnu /lib/aarch64-linux-gnu /lib/i386-linux-gnu /lib/arm-linux-gnueabihf; do
        [ -e "$dir/libasound.so.2" ] && return 0
    done
    return 1
}

# The player outputs sound through ALSA (PipeWire and PulseAudio provide an ALSA bridge).
install_alsa() {
    echo "Installing the ALSA sound library (needs sudo)..."
    if command -v pacman >/dev/null 2>&1; then
        as_root pacman -S --needed --noconfirm alsa-lib
    elif command -v apt-get >/dev/null 2>&1; then
        as_root apt-get update -qq
        as_root apt-get install -y libasound2t64 || as_root apt-get install -y libasound2
    elif command -v dnf >/dev/null 2>&1; then
        as_root dnf install -y alsa-lib
    elif command -v zypper >/dev/null 2>&1; then
        as_root zypper --non-interactive install libasound2
    else
        return 1
    fi
}

echo "Installing mus-term (${OS} ${ARCH})..."
# macOS plays through CoreAudio; Linux needs the ALSA library.
# The static build carries ALSA inside.
NEEDS_ALSA=""
case "$ASSET" in
    music-linux-*-static) ;;
    music-linux-*) NEEDS_ALSA=1 ;;
esac
if [ "$OS" = "FreeBSD" ] && ! pkg info -e alsa-lib >/dev/null 2>&1; then
    echo "Installing alsa-lib and its OSS bridge (needs root)..."
    as_root pkg install -y alsa-lib alsa-plugins || \
        echo "Warning: install them yourself: pkg install alsa-lib alsa-plugins" >&2
fi
if [ -n "$NEEDS_ALSA" ] && ! has_alsa; then
    install_alsa || {
        echo "Warning: could not install the ALSA library (libasound.so.2)." >&2
        echo "Install it with your package manager: alsa-lib (Arch) or libasound2 (Debian)." >&2
    }
fi

mkdir -p "$BIN_DIR"
TMP_FILE="${BIN_PATH}.tmp"
trap 'rm -f "$TMP_FILE"' EXIT
fetch() {
    if command -v curl >/dev/null 2>&1; then
        curl -fL --progress-bar "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$2" "$1"
    else
        echo "Error: curl or wget is required." >&2
        exit 1
    fi
}

fetch_text() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$1"
    else
        wget -qO- "$1"
    fi
}

if ! fetch "$DOWNLOAD_URL" "$TMP_FILE"; then
    # The newest release can miss a platform (for example when no macOS
    # machine was free to build it): take the file from the latest release
    # that has it.
    echo "The latest release has no ${ASSET}, looking in earlier releases..."
    FALLBACK_URL="$(fetch_text "https://api.github.com/repos/${OWNER}/${REPO}/releases?per_page=20" \
        | grep -o "\"browser_download_url\": *\"[^\"]*/${ASSET}\"" \
        | head -n 1 \
        | sed 's/.*"\(https[^"]*\)"$/\1/')"
    if [ -z "$FALLBACK_URL" ] || ! fetch "$FALLBACK_URL" "$TMP_FILE"; then
        echo "Error: could not download ${ASSET}. Try again in a few minutes." >&2
        exit 1
    fi
fi

chmod +x "$TMP_FILE"
if [ "$OS" = "Darwin" ]; then
    xattr -d com.apple.quarantine "$TMP_FILE" 2>/dev/null || true
fi
mv -f "$TMP_FILE" "$BIN_PATH"
trap - EXIT

echo ""
echo "Done! mus-term installed to: ${BIN_PATH}"
if [ "$OS" = "Android" ]; then
    echo "To play music from the phone, allow storage access once: termux-setup-storage"
    echo "Then run: music ~/storage/music"
    exit 0
fi

case ":${PATH}:" in
    *":${BIN_DIR}:"*)
        echo "Run: music"
        ;;
    *)
        LINE='export PATH="$HOME/.local/bin:$PATH"'
        # zsh is the default shell on macOS: create ~/.zshrc there if it is missing.
        if [ "$OS" = "Darwin" ] && [ ! -f "$HOME/.zshrc" ]; then
            touch "$HOME/.zshrc"
        fi
        # Without an rc file there is nowhere to add PATH: create the one for the login shell.
        case "${SHELL:-}" in
            */bash) [ -f "$HOME/.bashrc" ] || touch "$HOME/.bashrc" ;;
            */zsh) [ -f "$HOME/.zshrc" ] || touch "$HOME/.zshrc" ;;
        esac
        # Look for a real PATH assignment: a comment or a condition that mentions
        # .local/bin does not put the folder on PATH.
        for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
            if [ -f "$rc" ] && ! grep -qsE '^[^#]*PATH=.*\.local/bin' "$rc"; then
                printf '\n# Added by mus-term installer\n%s\n' "$LINE" >> "$rc"
                echo "Added ~/.local/bin to PATH in $rc"
            fi
        done
        if [ -d "$HOME/.config/fish" ] && command -v fish >/dev/null 2>&1; then
            fish -c 'fish_add_path -U ~/.local/bin' >/dev/null 2>&1 || true
        fi
        echo ""
        echo "This terminal still has the old PATH. Run this once, then: music"
        case "${SHELL:-}" in
            */zsh) echo "    source ~/.zshrc" ;;
            */fish) echo "    exec fish" ;;
            *) echo "    source ~/.bashrc" ;;
        esac
        echo "(new terminals will find music by themselves; or run it right now: ${BIN_PATH})"
        ;;
esac
