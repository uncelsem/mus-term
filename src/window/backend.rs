//! Экран из ячеек для ratatui: интерфейс пишет в него, как в терминал, а окно
//! перерисовывает только изменившиеся строки.

use ratatui::backend::{Backend, ClearType, WindowSize};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Size};
use std::io;

pub struct GridBackend {
    pub cols: u16,
    pub rows: u16,
    pub cells: Vec<Cell>,
    /// Строки, которые надо перерисовать.
    pub dirty: Vec<bool>,
    pub cursor: Position,
    pub cursor_visible: bool,
    pub pixels: Size,
}

impl GridBackend {
    pub fn new(cols: u16, rows: u16) -> Self {
        let mut grid = Self {
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            dirty: Vec::new(),
            cursor: Position::ORIGIN,
            cursor_visible: false,
            pixels: Size::ZERO,
        };
        grid.resize(cols, rows);
        grid
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        self.cols = cols;
        self.rows = rows;
        self.cells = vec![Cell::EMPTY; usize::from(cols) * usize::from(rows)];
        self.dirty = vec![true; usize::from(rows)];
    }

    pub fn touch_all(&mut self) {
        self.dirty.fill(true);
    }

    /// Помечает строки от `top` до `bottom` (не включая).
    pub fn touch_rows(&mut self, top: u16, bottom: u16) {
        let bottom = usize::from(bottom).min(self.dirty.len());
        for flag in self.dirty.iter_mut().take(bottom).skip(usize::from(top)) {
            *flag = true;
        }
    }
}

impl Backend for GridBackend {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        for (x, y, cell) in content {
            if x < self.cols && y < self.rows {
                let index = usize::from(y) * usize::from(self.cols) + usize::from(x);
                self.cells[index] = cell.clone();
                self.dirty[usize::from(y)] = true;
            }
        }
        Ok(())
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        self.cursor_visible = false;
        Ok(())
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        self.cursor_visible = true;
        Ok(())
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        Ok(self.cursor)
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        self.cursor = position.into();
        Ok(())
    }

    fn clear(&mut self) -> io::Result<()> {
        self.cells.fill(Cell::EMPTY);
        self.touch_all();
        Ok(())
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        match clear_type {
            ClearType::All => self.clear(),
            _ => Ok(()),
        }
    }

    fn size(&self) -> io::Result<Size> {
        Ok(Size::new(self.cols, self.rows))
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        Ok(WindowSize {
            columns_rows: Size::new(self.cols, self.rows),
            pixels: self.pixels,
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
