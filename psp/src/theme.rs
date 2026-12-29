//! Цветовые темы — те же, что в браузерной версии.

use crate::gfx::Color;

pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub fg: Color,
    pub dim: Color,
    pub accent: Color,
    pub sel: Color,
    pub sel_fg: Color,
    pub line: Color,
    pub heart: Color,
}

const fn c(rgb: u32) -> Color {
    Color::rgb(rgb)
}

pub const THEMES: [Theme; 5] = [
    Theme {
        name: "Терминал",
        bg: c(0x1c1b22),
        fg: c(0xd8d6e0),
        dim: c(0x6f6c7b),
        accent: c(0x4fc1c9),
        sel: c(0x3a3846),
        sel_fg: c(0xffffff),
        line: c(0x34323f),
        heart: c(0xff5c8a),
    },
    Theme {
        name: "Неон",
        bg: c(0x0d0221),
        fg: c(0xe9e2ff),
        dim: c(0x7a6aa0),
        accent: c(0xff2a6d),
        sel: c(0x2a1458),
        sel_fg: c(0xffffff),
        line: c(0x2a1458),
        heart: c(0xff2a6d),
    },
    Theme {
        name: "Матрица",
        bg: c(0x020a02),
        fg: c(0x86ff86),
        dim: c(0x2e7d32),
        accent: c(0x39ff14),
        sel: c(0x0f3a0f),
        sel_fg: c(0xd9ffd9),
        line: c(0x0f3a0f),
        heart: c(0xff5c8a),
    },
    Theme {
        name: "Янтарь",
        bg: c(0x140d00),
        fg: c(0xffcf73),
        dim: c(0x8a6a2a),
        accent: c(0xffb000),
        sel: c(0x3a2700),
        sel_fg: c(0xfff1d0),
        line: c(0x3a2700),
        heart: c(0xff6a3d),
    },
    Theme {
        name: "Светлая",
        bg: c(0xf4f2ec),
        fg: c(0x2b2a33),
        dim: c(0x8a8794),
        accent: c(0xc2185b),
        sel: c(0xe0dccf),
        sel_fg: c(0x000000),
        line: c(0xdcd8cc),
        heart: c(0xc2185b),
    },
];
