use crate::core::types::{IconSet, RepeatMode};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

pub struct ControlIcons {
    repeat: [String; 3],
    volume: [&'static str; 3],
    shuffle: [String; 2],
    pub previous: String,
    pub play: String,
    pub pause: String,
    pub next: String,
}

impl ControlIcons {
    /// Значки набора `set` с заменами из текущего скина.
    pub fn for_set(set: IconSet) -> Self {
        use crate::ui::theme::{Icon, icon_or};
        let (repeat, volume, shuffle, previous, play, next) = match set {
            IconSet::Unicode => (
                ["↻", "↻", "①"],
                ["◀×", "◀)", "◀))"],
                ["⇉", "⤨"],
                "|◀",
                "▶",
                "▶|",
            ),
            IconSet::Ascii => (
                ["-", "R", "1"],
                ["<x", "<)", "<))"],
                ["--", "X"],
                "|<",
                ">",
                ">|",
            ),
        };
        Self {
            repeat: [
                icon_or(Icon::RepeatOff, repeat[0]),
                icon_or(Icon::RepeatAll, repeat[1]),
                icon_or(Icon::RepeatOne, repeat[2]),
            ],
            volume,
            shuffle: [
                icon_or(Icon::ShuffleOff, shuffle[0]),
                icon_or(Icon::ShuffleOn, shuffle[1]),
            ],
            previous: icon_or(Icon::Previous, previous),
            play: icon_or(Icon::Play, play),
            pause: icon_or(Icon::Pause, "||"),
            next: icon_or(Icon::Next, next),
        }
    }

    pub fn repeat(&self, repeat: RepeatMode) -> &str {
        match repeat {
            RepeatMode::Off => &self.repeat[0],
            RepeatMode::All => &self.repeat[1],
            RepeatMode::One => &self.repeat[2],
        }
    }

    pub fn shuffle(&self, shuffle: bool) -> &str {
        &self.shuffle[usize::from(shuffle)]
    }

    pub fn volume(&self, percent: u32) -> String {
        let icon = match percent {
            0 => self.volume[0],
            1..=49 => self.volume[1],
            _ => self.volume[2],
        };
        format!("{icon} {percent}%")
    }

    pub fn aux_widths(&self) -> [u16; 3] {
        let shuffle = self.shuffle.iter().map(|s| cells(s)).max().unwrap_or(0);
        let repeat = self.repeat.iter().map(|s| cells(s)).max().unwrap_or(0);
        [shuffle, repeat, cells(&self.volume(100))]
    }
}

pub fn cells(s: &str) -> u16 {
    s.width().try_into().unwrap_or(u16::MAX)
}

pub fn fit_cells(s: &str, width: u16) -> &str {
    if s.width() <= usize::from(width) {
        return s;
    }
    let mut remaining = usize::from(width);
    for (index, grapheme) in s.grapheme_indices(true) {
        let Some(rest) = remaining.checked_sub(grapheme.width()) else {
            return &s[..index];
        };
        remaining = rest;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_sets_cover_each_control_state() {
        let unicode = ControlIcons::for_set(IconSet::Unicode);
        let ascii = ControlIcons::for_set(IconSet::Ascii);
        let modes = [RepeatMode::Off, RepeatMode::All, RepeatMode::One];
        assert_eq!(modes.map(|mode| unicode.repeat(mode)), ["↻", "↻", "①"]);
        assert_eq!(modes.map(|mode| ascii.repeat(mode)), ["-", "R", "1"]);
        assert_eq!(
            [false, true].map(|state| unicode.shuffle(state)),
            ["⇉", "⤨"]
        );
        assert_eq!([false, true].map(|state| ascii.shuffle(state)), ["--", "X"]);
        assert_eq!(
            [0, 25, 100].map(|pct| unicode.volume(pct)),
            ["◀× 0%", "◀) 25%", "◀)) 100%"]
        );
        assert_eq!(
            [0, 25, 100].map(|pct| ascii.volume(pct)),
            ["<x 0%", "<) 25%", "<)) 100%"]
        );
        assert!(
            [&ascii.previous, &ascii.play, &ascii.next]
                .iter()
                .all(|icon| icon.is_ascii())
        );
    }

    #[test]
    fn layout_reserves_cells_for_every_control_state_including_100_percent() {
        for set in [IconSet::Unicode, IconSet::Ascii] {
            let icons = ControlIcons::for_set(set);
            let [shuffle, repeat, volume] = icons.aux_widths();
            assert_eq!(volume, 8);
            assert_eq!(repeat, 1);
            assert_eq!(shuffle, if set == IconSet::Ascii { 2 } else { 1 });
            for pct in 0..=100 {
                assert!(cells(&icons.volume(pct)) <= volume);
            }
        }
        assert_eq!(cells("a界е\u{301}"), 4);
        assert_eq!(fit_cells("a界е\u{301}z", 4), "a界е\u{301}");
        assert_eq!(fit_cells("a界е\u{301}z", 2), "a");
    }
}
