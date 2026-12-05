#[path = "terminal_probe.rs"]
mod probe;

use crate::core::art::CoverTexture;
use crate::core::types::{CoverMode, GlyphPalette, PlayerView, SourceTab};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use image::{ImageEncoder, RgbaImage};
use ratatui::layout::Rect;
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub use probe::{legacy_windows_console, probe};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphicsProtocol {
    Kitty,
    Sixel,
    ITerm2,
    /// Старая консоль Windows: картинка рисуется функциями GDI прямо в окно консоли.
    Gdi,
    #[default]
    None,
}

impl GraphicsProtocol {
    fn cycle_frames(self) -> u8 {
        if self == Self::Kitty { 96 } else { 72 }
    }

    fn phase(self, angle: f32) -> u8 {
        let frames = self.cycle_frames();
        (angle.rem_euclid(TAU) * f32::from(frames) / TAU).round() as u8 % frames
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TerminalCaps {
    protocol: GraphicsProtocol,
    cell: Option<(u16, u16)>,
    background: [u8; 3],
    reason: &'static str,
}

impl Default for TerminalCaps {
    fn default() -> Self {
        Self::unavailable("возможности терминала не определены", [0; 3])
    }
}

impl TerminalCaps {
    #[cfg(test)]
    pub(crate) fn sixel_for_test() -> Self {
        Self {
            protocol: GraphicsProtocol::Sixel,
            cell: Some((8, 17)),
            background: [0; 3],
            reason: "",
        }
    }

    fn unavailable(reason: &'static str, background: [u8; 3]) -> Self {
        Self {
            protocol: GraphicsProtocol::None,
            cell: None,
            background,
            reason,
        }
    }

    pub fn protocol(self) -> GraphicsProtocol {
        self.protocol
    }

    pub fn cell_size(self) -> Option<(u16, u16)> {
        self.cell
    }

    pub fn background(self) -> [u8; 3] {
        self.background
    }

    pub fn effective(self, palette: GlyphPalette) -> GlyphPalette {
        if palette == GlyphPalette::Pixel && self.protocol == GraphicsProtocol::None {
            GlyphPalette::HalfBlock
        } else {
            palette
        }
    }

    pub fn description(self) -> String {
        match self.protocol {
            GraphicsProtocol::Kitty => "Графика · Kitty".into(),
            GraphicsProtocol::Sixel => "Графика · Sixel".into(),
            GraphicsProtocol::ITerm2 => "Графика · iTerm2".into(),
            GraphicsProtocol::Gdi => "Графика · консоль Windows (GDI)".into(),
            GraphicsProtocol::None => format!("Графика · Pixel · {}", self.reason),
        }
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Surface {
    Cover,
    Compact,
    HandLeft,
    HandRight,
    Card(usize, usize),
    ScCard(usize),
}

pub enum RasterSource {
    Cover(Arc<CoverTexture>),
    Thumbnail(Arc<RgbaImage>),
}

pub struct PlacementRequest {
    pub surface: Surface,
    pub rect: Rect,
    pub texture_key: u64,
    pub source: RasterSource,
    pub mode: CoverMode,
    pub angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RasterKey {
    texture: u64,
    size: (u32, u32),
    mode: CoverMode,
    phase: u8,
}

impl RasterKey {
    fn cycle(self) -> Self {
        Self { phase: 0, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ImagePlacement {
    id: u32,
    rect: Rect,
    serial: u64,
}

struct Job {
    surface: Surface,
    serial: u64,
    epoch: u64,
    key: RasterKey,
    source: RasterSource,
    protocol: GraphicsProtocol,
    background: [u8; 3],
}

struct Ready {
    serial: u64,
    key: RasterKey,
    data: Vec<u8>,
}

struct Encoded {
    surface: Surface,
    serial: u64,
    ready: Option<Ready>,
}

impl Job {
    fn encode(self) -> Encoded {
        let (width, height) = self.key.size;
        let image = match self.source {
            RasterSource::Cover(texture) => texture.raster(
                width,
                height,
                self.key.mode,
                f32::from(self.key.phase) * TAU / f32::from(self.protocol.cycle_frames()),
            ),
            RasterSource::Thumbnail(image)
                if matches!(
                    self.protocol,
                    GraphicsProtocol::Sixel | GraphicsProtocol::Gdi
                ) =>
            {
                image::imageops::resize(
                    &*image,
                    width,
                    height,
                    image::imageops::FilterType::Triangle,
                )
            }
            RasterSource::Thumbnail(image) => (*image).clone(),
        };
        let ready = encode(self.protocol, image, self.key.mode, self.background)
            .ok()
            .map(|data| Ready {
                serial: self.serial,
                key: self.key,
                data,
            });
        Encoded {
            surface: self.surface,
            serial: self.serial,
            ready,
        }
    }
}

#[derive(Default)]
struct SurfaceState {
    ready: Option<Arc<Ready>>,
    cycle: Option<RasterKey>,
    frames: HashMap<u8, Arc<Ready>>,
    pending: Option<(u64, RasterKey)>,
    last_submit: Option<Instant>,
    last_used: u64,
    retry: Option<Instant>,
}

impl SurfaceState {
    fn cached_bytes(&self) -> usize {
        let displayed = self.ready.as_ref().filter(|ready| {
            self.frames
                .get(&ready.key.phase)
                .is_none_or(|frame| !Arc::ptr_eq(frame, ready))
        });
        self.frames
            .values()
            .map(|frame| frame.data.len())
            .sum::<usize>()
            + displayed.map_or(0, |ready| ready.data.len())
    }
}

/// Готовые картинки для терминала: текущая обложка, её кадры вращения и карточки на экране.
const CACHE_BYTES: usize = 16 * 1024 * 1024;

struct Encoder {
    covers: Sender<Job>,
    cards: Sender<Job>,
    results: Receiver<Encoded>,
    epoch: Arc<AtomicU64>,
}

impl Encoder {
    fn new() -> Self {
        let (covers, priority) = bounded(2);
        let (cards, gallery) = bounded(32);
        let (done, results) = unbounded();
        let epoch = Arc::new(AtomicU64::new(0));
        let current = Arc::clone(&epoch);
        std::thread::Builder::new()
            .name("terminal-raster".into())
            .spawn(move || {
                loop {
                    let job: Job = crossbeam_channel::select_biased! {
                        recv(priority) -> job => match job { Ok(job) => job, Err(_) => break },
                        recv(gallery) -> job => match job { Ok(job) => job, Err(_) => break },
                    };
                    if current.load(Ordering::Relaxed) == job.epoch
                        && done.send(job.encode()).is_err()
                    {
                        break;
                    }
                }
            })
            .expect("terminal raster worker");
        Self {
            covers,
            cards,
            results,
            epoch,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FrameContext {
    pub area: Rect,
    pub tab: SourceTab,
    pub view: PlayerView,
    pub ytm: bool,
    pub palette: GlyphPalette,
}

#[derive(Default)]
pub struct GraphicsManager {
    caps: TerminalCaps,
    encoder: Option<Encoder>,
    context: Option<FrameContext>,
    surfaces: HashMap<Surface, SurfaceState>,
    wanted: HashMap<Surface, ImagePlacement>,
    active: HashMap<Surface, ImagePlacement>,
    serial: u64,
    image_id: u32,
    frame: u64,
    enabled: bool,
    invalidated: bool,
    /// Картинки GDI, увеличенные до размера области: (serial кадра, размер, BGRA).
    scaled: HashMap<Surface, (u64, (u32, u32), Vec<u8>)>,
}

impl GraphicsManager {
    pub fn set_caps(&mut self, caps: TerminalCaps) {
        self.caps = caps;
    }

    pub fn caps(&self) -> TerminalCaps {
        self.caps
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn invalidate(&mut self) {
        self.invalidated = true;
        self.wanted.clear();
        if self.caps.protocol == GraphicsProtocol::Gdi {
            // В консоли Windows готовые кадры остаются верными: держим их, пока не
            // придут новые, чтобы картинка не пропадала и не мигала.
            for state in self.surfaces.values_mut() {
                state.pending = None;
                state.last_submit = None;
            }
        } else {
            self.surfaces.clear();
        }
        if let Some(encoder) = &self.encoder {
            encoder.epoch.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn resize(&mut self) {
        self.invalidate();
        // В старой консоли запасной размер ячейки не учитывает масштаб экрана:
        // берём его заново по окну, иначе после ресайза картинка мельчает.
        let cell = if self.caps.protocol == GraphicsProtocol::Gdi {
            probe::current_gdi_cell()
        } else {
            probe::platform_geometry().fallback
        };
        if let Some(cell) = cell {
            self.caps.cell = Some(cell);
        }
    }

    pub fn begin_frame(&mut self, context: FrameContext, modal: bool) {
        if self
            .context
            .replace(context)
            .is_some_and(|previous| previous != context)
        {
            self.invalidate();
        }
        self.enabled = !modal && self.caps.effective(context.palette) == GlyphPalette::Pixel;
        self.wanted.clear();
        self.frame += 1;
        if let Some(encoder) = &self.encoder {
            while let Ok(result) = encoder.results.try_recv() {
                let Some(state) = self.surfaces.get_mut(&result.surface) else {
                    continue;
                };
                let Some((serial, key)) = state.pending else {
                    continue;
                };
                if serial != result.serial {
                    continue;
                }
                state.pending = None;
                if state.cycle != Some(key.cycle()) {
                    continue;
                }
                if let Some(ready) = result.ready {
                    let ready = Arc::new(ready);
                    if key.mode != CoverMode::StaticGlow {
                        state.frames.insert(key.phase, Arc::clone(&ready));
                    }
                    state.ready = Some(ready);
                } else {
                    // Encoding errors can be retried without dropping the displayed frame.
                    state.retry = Some(Instant::now() + Duration::from_secs(2));
                }
            }
        }
        self.trim_cache();
    }

    fn trim_cache(&mut self) {
        let mut bytes = self
            .surfaces
            .values()
            .map(SurfaceState::cached_bytes)
            .sum::<usize>();
        while self.surfaces.len() > 96 || bytes > CACHE_BYTES {
            let oldest = self
                .surfaces
                .iter()
                .filter(|(_, state)| state.last_used + 1 < self.frame && state.pending.is_none())
                .min_by_key(|(_, state)| state.last_used)
                .map(|(surface, _)| *surface);
            if let Some(oldest) = oldest {
                bytes -= self.surfaces.remove(&oldest).unwrap().cached_bytes();
                continue;
            }
            let oldest_frame = self
                .surfaces
                .iter()
                .flat_map(|(surface, state)| {
                    state.frames.iter().filter_map(move |(phase, frame)| {
                        let displayed = state
                            .ready
                            .as_ref()
                            .is_some_and(|ready| Arc::ptr_eq(ready, frame));
                        (!displayed).then_some((frame.serial, *surface, *phase))
                    })
                })
                .min_by_key(|(serial, _, _)| *serial);
            let Some((_, surface, phase)) = oldest_frame else {
                break;
            };
            let evicted = self
                .surfaces
                .get_mut(&surface)
                .unwrap()
                .frames
                .remove(&phase)
                .unwrap();
            bytes -= evicted.data.len();
        }
    }

    fn interval(&self) -> Duration {
        Duration::from_millis(if self.caps.protocol == GraphicsProtocol::Kitty {
            42
        } else {
            58
        })
    }

    /// Returns true only when the caller can leave the rectangle blank.
    pub fn request(&mut self, request: PlacementRequest) -> bool {
        if !self.enabled || request.rect.is_empty() {
            return false;
        }
        let Some((cell_width, cell_height)) = self.caps.cell else {
            return false;
        };
        let protocol = self.caps.protocol;
        let width = u32::from(request.rect.width) * u32::from(cell_width);
        let height = u32::from(request.rect.height) * u32::from(cell_height);
        let size = if protocol == GraphicsProtocol::Sixel {
            if height < 6 {
                return false;
            }
            // A terminal paints Sixel bands in groups of six pixels.
            (width, sixel_height(height))
        } else {
            // Кадры вращения в GDI плавно увеличиваются при выводе: им хватает
            // небольшого размера (72 кадра помещаются в кэш), статичной — побольше.
            let animated = request.mode != CoverMode::StaticGlow;
            let limit = match protocol {
                GraphicsProtocol::Gdi if animated => 400,
                GraphicsProtocol::Gdi => 720,
                _ => 400,
            };
            if width.max(height) > limit {
                (
                    (width * limit / width.max(height)).max(1),
                    (height * limit / width.max(height)).max(1),
                )
            } else {
                (width, height)
            }
        };
        let animated = request.mode != CoverMode::StaticGlow;
        if size.0.saturating_mul(size.1) > 1_500_000
            && !(animated && protocol == GraphicsProtocol::Sixel)
        {
            return false;
        }
        let key = RasterKey {
            texture: request.texture_key,
            size,
            mode: request.mode,
            phase: if animated {
                protocol.phase(request.angle)
            } else {
                0
            },
        };
        let interval = self.interval();
        let now = Instant::now();
        let state = self.surfaces.entry(request.surface).or_default();
        state.last_used = self.frame;
        let cycle = key.cycle();
        if state.cycle != Some(cycle) {
            state.cycle = Some(cycle);
            state.frames.clear();
            state.last_submit = None;
            state.retry = None;
        }
        if let Some(cached) = state.frames.get(&key.phase) {
            state.ready = Some(Arc::clone(cached));
        } else if state.pending.is_none()
            && state.retry.is_none_or(|retry| now >= retry)
            && state.ready.as_ref().is_none_or(|ready| ready.key != key)
            && (!animated
                || state
                    .last_submit
                    .is_none_or(|last| now.duration_since(last) >= interval))
        {
            let encoder = self.encoder.get_or_insert_with(Encoder::new);
            self.serial += 1;
            let serial = self.serial;
            let job = Job {
                surface: request.surface,
                serial,
                epoch: encoder.epoch.load(Ordering::Relaxed),
                key,
                source: request.source,
                protocol,
                background: self.caps.background(),
            };
            let queue = if matches!(request.surface, Surface::Card(..) | Surface::ScCard(..)) {
                &encoder.cards
            } else {
                &encoder.covers
            };
            if queue.try_send(job).is_ok() {
                state.pending = Some((serial, key));
                state.last_submit = Some(now);
            }
        }
        let Some(ready) = &state.ready else {
            return false;
        };
        let previous = self.active.get(&request.surface);
        let same_cycle = ready.key.cycle() == cycle;
        let cover = matches!(request.surface, Surface::Cover | Surface::Compact);
        let cover_transition = cover && previous.is_some_and(|p| p.rect == request.rect);
        // GDI растягивает кадр на любую область: пока считается кадр нового размера
        // или новой обложки, показываем прежний, а не пустое место.
        let gdi_hold =
            protocol == GraphicsProtocol::Gdi && (cover || ready.key.texture == key.texture);
        if !gdi_hold && (ready.key.size != key.size || !(same_cycle || cover_transition)) {
            return false;
        }
        let id = previous
            .or_else(|| self.wanted.get(&request.surface))
            .map_or_else(
                || {
                    self.image_id = self.image_id.wrapping_add(1).max(1);
                    self.image_id
                },
                |placement| placement.id,
            );
        self.wanted.insert(
            request.surface,
            ImagePlacement {
                id,
                rect: request.rect,
                serial: ready.serial,
            },
        );
        true
    }

    fn requires_clear(&self) -> bool {
        matches!(
            self.caps.protocol,
            GraphicsProtocol::Sixel | GraphicsProtocol::ITerm2 | GraphicsProtocol::Gdi
        ) && !self.active.is_empty()
            && (self.invalidated
                || self.active.iter().any(|(surface, placement)| {
                    self.wanted
                        .get(surface)
                        .is_none_or(|next| next.rect != placement.rect)
                }))
    }

    /// On terminals without image deletion, clear and draw the text buffer again
    /// when a placement leaves its old rectangle.
    pub fn prepare_output(&mut self, mut writer: impl Write) -> io::Result<bool> {
        if self.caps.protocol == GraphicsProtocol::Gdi {
            // Вместо очистки всего экрана (она мигает) консоль перерисовывает текст
            // только там, где картинка была, но больше не стоит.
            let stale: Vec<Rect> = self
                .active
                .iter()
                .filter(|(surface, placement)| {
                    self.wanted
                        .get(surface)
                        .is_none_or(|next| next.rect != placement.rect)
                })
                .map(|(_, placement)| placement.rect)
                .collect();
            // Картинки в своём окне исчезают сами, консоль перерисовывать не нужно.
            if let (false, true, Some(cell)) = (stale.is_empty(), overlay::failed(), self.caps.cell)
            {
                let keep: Vec<Rect> = self.wanted.values().map(|p| p.rect).collect();
                gdi::repaint(&stale, &keep, cell);
            }
            self.active
                .retain(|surface, previous| self.wanted.get(surface) == Some(previous));
            self.invalidated = false;
            return Ok(false);
        }
        let clear = self.requires_clear();
        if self.caps.protocol == GraphicsProtocol::Kitty {
            if self.invalidated && !self.active.is_empty() {
                writer.write_all(KITTY_DELETE_ALL)?;
                self.active.clear();
            } else {
                for (surface, previous) in &self.active {
                    if self
                        .wanted
                        .get(surface)
                        .is_none_or(|next| next.id != previous.id || next.rect != previous.rect)
                    {
                        kitty_delete(&mut writer, previous.id)?;
                    }
                }
                self.active
                    .retain(|surface, previous| self.wanted.get(surface) == Some(previous));
            }
        } else if clear {
            self.active.clear();
        }
        self.invalidated = false;
        Ok(clear)
    }

    pub fn present(&mut self, mut writer: impl Write) -> io::Result<()> {
        if self.caps.protocol == GraphicsProtocol::Gdi {
            // Консоль сама перерисовывает текст и может затереть картинку:
            // выводим все картинки на каждом кадре.
            writer.flush()?;
            if let Some(cell) = self.caps.cell {
                self.scaled
                    .retain(|surface, _| self.wanted.contains_key(surface));
                let mut content = std::hash::DefaultHasher::new();
                // Сначала увеличиваем кадры до размера области (Windows сама растянула бы
                // их лесенкой), потом выводим все разом.
                let mut plain = Vec::new();
                for (surface, placement) in &self.wanted {
                    let Some(ready) = self.surfaces.get(surface).and_then(|s| s.ready.as_ref())
                    else {
                        continue;
                    };
                    let dest = (
                        u32::from(placement.rect.width) * u32::from(cell.0),
                        u32::from(placement.rect.height) * u32::from(cell.1),
                    );
                    std::hash::Hash::hash(&(placement.rect, ready.serial, dest), &mut content);
                    if dest.0 > ready.key.size.0 || dest.1 > ready.key.size.1 {
                        let entry = self
                            .scaled
                            .entry(*surface)
                            .or_insert_with(|| (u64::MAX, (0, 0), Vec::new()));
                        if entry.0 != ready.serial || entry.1 != dest {
                            upscale_bgra(&ready.data, ready.key.size, dest, &mut entry.2);
                            entry.0 = ready.serial;
                            entry.1 = dest;
                        }
                    } else {
                        self.scaled.remove(surface);
                        plain.push((*surface, placement.rect, ready.key.size));
                    }
                }
                let mut images: Vec<overlay::Image> = Vec::new();
                for (surface, placement) in &self.wanted {
                    if let Some((_, size, pixels)) = self.scaled.get(surface) {
                        images.push(overlay::Image {
                            rect: placement.rect,
                            size: *size,
                            pixels,
                        });
                    }
                }
                for (surface, rect, size) in plain {
                    if let Some(ready) = self.surfaces.get(&surface).and_then(|s| s.ready.as_ref())
                    {
                        images.push(overlay::Image {
                            rect,
                            size,
                            pixels: &ready.data,
                        });
                    }
                }
                let content = std::hash::Hasher::finish(&content) ^ images.len() as u64;
                if !overlay::present(&images, cell, content) {
                    // Консоль может затереть картинку: выводим её на каждом кадре.
                    for image in &images {
                        gdi::blit(image.rect, cell, image.size, image.pixels);
                    }
                }
            }
            self.active.clone_from(&self.wanted);
            return Ok(());
        }
        let mut changed = self
            .wanted
            .iter()
            .filter(|(surface, next)| self.active.get(surface) != Some(*next))
            .peekable();
        if changed.peek().is_none() {
            return writer.flush();
        }
        writer.write_all(b"\x1b7")?;
        for (surface, placement) in changed {
            let rect = placement.rect;
            let ready = self.surfaces[surface]
                .ready
                .as_ref()
                .expect("ready placement");
            write!(writer, "\x1b[{};{}H", rect.y + 1, rect.x + 1)?;
            match self.caps.protocol {
                GraphicsProtocol::Kitty => kitty(&mut writer, placement.id, rect, &ready.data)?,
                GraphicsProtocol::Sixel => writer.write_all(&ready.data)?,
                GraphicsProtocol::ITerm2 => iterm(&mut writer, rect, &ready.data)?,
                GraphicsProtocol::Gdi | GraphicsProtocol::None => {}
            }
        }
        writer.write_all(b"\x1b8")?;
        writer.flush()?;
        self.active.clone_from(&self.wanted);
        Ok(())
    }

    pub fn cleanup(&mut self, mut writer: impl Write) -> io::Result<()> {
        overlay::shutdown();
        self.invalidate();
        if self.prepare_output(&mut writer)? {
            writer.write_all(b"\x1b[2J")?;
        }
        writer.flush()
    }
}

pub fn erase_all(protocol: GraphicsProtocol, mut writer: impl Write) -> io::Result<()> {
    match protocol {
        GraphicsProtocol::Kitty => writer.write_all(KITTY_DELETE_ALL)?,
        GraphicsProtocol::Sixel | GraphicsProtocol::ITerm2 | GraphicsProtocol::Gdi => {
            writer.write_all(b"\x1b[2J")?
        }
        GraphicsProtocol::None => {}
    }
    writer.flush()
}

/// Билинейное увеличение картинки BGRA (`src` размером `from`) до размера `to`.
fn upscale_bgra(src: &[u8], from: (u32, u32), to: (u32, u32), out: &mut Vec<u8>) {
    let (sw, sh) = (from.0 as usize, from.1 as usize);
    let (dw, dh) = (to.0 as usize, to.1 as usize);
    out.clear();
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh * 4 {
        return;
    }
    out.resize(dw * dh * 4, 0);
    // Координаты в 1/256 пикселя, центры пикселей совпадают у обеих картинок.
    let axis = |d: usize, s: usize, n: usize| -> (usize, usize, u32) {
        let pos = ((2 * d + 1) * s * 256 / (2 * n)).saturating_sub(128);
        let i = (pos >> 8).min(s - 1);
        (i, (i + 1).min(s - 1), (pos & 255) as u32)
    };
    let xs: Vec<_> = (0..dw).map(|x| axis(x, sw, dw)).collect();
    for y in 0..dh {
        let (y0, y1, fy) = axis(y, sh, dh);
        let row0 = &src[y0 * sw * 4..(y0 + 1) * sw * 4];
        let row1 = &src[y1 * sw * 4..(y1 + 1) * sw * 4];
        let line = &mut out[y * dw * 4..(y + 1) * dw * 4];
        for (pixel, &(x0, x1, fx)) in line.chunks_exact_mut(4).zip(&xs) {
            for c in 0..4 {
                let top =
                    u32::from(row0[x0 * 4 + c]) * (256 - fx) + u32::from(row0[x1 * 4 + c]) * fx;
                let bottom =
                    u32::from(row1[x0 * 4 + c]) * (256 - fx) + u32::from(row1[x1 * 4 + c]) * fx;
                pixel[c] = ((top * (256 - fy) + bottom * fy + 32768) >> 16) as u8;
            }
        }
    }
}

const KITTY_DELETE_ALL: &[u8] = b"\x1b_Ga=d,d=A,q=2\x1b\\";

/// Рисование картинок прямо в окно старой консоли Windows.
#[cfg(windows)]
mod gdi {
    use ratatui::layout::Rect;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CombineRgn, CreateRectRgn, DIB_RGB_COLORS,
        DeleteObject, GetDC, HALFTONE, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW, RGN_DIFF, RGN_OR,
        RedrawWindow, ReleaseDC, SRCCOPY, SetBrushOrgEx, SetStretchBltMode, StretchDIBits,
    };
    use windows_sys::Win32::System::Console::GetConsoleWindow;

    fn pixels(rect: Rect, cell: (u16, u16)) -> (i32, i32, i32, i32) {
        let (cw, ch) = (i32::from(cell.0), i32::from(cell.1));
        (
            i32::from(rect.x) * cw,
            i32::from(rect.y) * ch,
            i32::from(rect.right()) * cw,
            i32::from(rect.bottom()) * ch,
        )
    }

    /// Консоль сразу перерисовывает свой текст в `stale` (кроме `keep`, где сейчас
    /// встанет новая картинка): остатки старой картинки исчезают без мигания экрана.
    pub(super) fn repaint(stale: &[Rect], keep: &[Rect], cell: (u16, u16)) {
        unsafe {
            let window = GetConsoleWindow();
            if window.is_null() {
                return;
            }
            let region = CreateRectRgn(0, 0, 0, 0);
            if region.is_null() {
                return;
            }
            for (list, mode) in [(stale, RGN_OR), (keep, RGN_DIFF)] {
                for rect in list {
                    let (l, t, r, b) = pixels(*rect, cell);
                    let part = CreateRectRgn(l, t, r, b);
                    if !part.is_null() {
                        CombineRgn(region, region, part, mode);
                        DeleteObject(part);
                    }
                }
            }
            RedrawWindow(
                window,
                std::ptr::null(),
                region,
                RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW,
            );
            DeleteObject(region);
        }
    }

    /// `pixels`: BGRA сверху вниз размером `size`; `rect` в ячейках, `cell` — ячейка в пикселях.
    pub(super) fn blit(rect: Rect, cell: (u16, u16), size: (u32, u32), pixels: &[u8]) {
        let (width, height) = (size.0 as i32, size.1 as i32);
        if width <= 0 || height <= 0 || pixels.len() < (size.0 * size.1 * 4) as usize {
            return;
        }
        let x = i32::from(rect.x) * i32::from(cell.0);
        let y = i32::from(rect.y) * i32::from(cell.1);
        // Картинка может быть меньше области: Windows растягивает её со сглаживанием.
        let dest_width = i32::from(rect.width) * i32::from(cell.0);
        let dest_height = i32::from(rect.height) * i32::from(cell.1);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Отрицательная высота: строки идут сверху вниз.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            ..Default::default()
        };
        // Окно и контекст принадлежат консоли; контекст возвращается сразу после рисования.
        unsafe {
            let window = GetConsoleWindow();
            if window.is_null() {
                return;
            }
            let dc = GetDC(window);
            if dc.is_null() {
                return;
            }
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
            StretchDIBits(
                dc,
                x,
                y,
                dest_width,
                dest_height,
                0,
                0,
                width,
                height,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(window, dc);
        }
    }
}

/// Прозрачное окно поверх старой консоли. Консоль перерисовывает свой текст в
/// отдельном потоке и стирает всё, что нарисовано прямо в её окне, — отсюда мигание.
/// Своё окно консоль не трогает: картинки лежат на нём и не мигают.
#[cfg(windows)]
mod overlay {
    use ratatui::layout::Rect;
    use std::cell::RefCell;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        ClientToScreen, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, HBITMAP, HDC, SelectObject,
    };
    use windows_sys::Win32::System::Console::GetConsoleWindow;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GW_HWNDPREV,
        GetClientRect, GetWindow, HWND_TOP, IsIconic, IsWindowVisible, MSG, PM_REMOVE,
        PeekMessageW, RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
        SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA,
        UpdateLayeredWindow, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT, WS_POPUP,
    };

    pub(super) struct Image<'a> {
        pub rect: Rect,
        pub size: (u32, u32),
        pub pixels: &'a [u8],
    }

    struct Window {
        hwnd: HWND,
        dc: HDC,
        bitmap: HBITMAP,
        bits: *mut u8,
        size: (i32, i32),
        origin: (i32, i32),
        content: u64,
        visible: bool,
    }

    enum Slot {
        Untried,
        Failed,
        Ready(Window),
    }

    thread_local! {
        static SLOT: RefCell<Slot> = const { RefCell::new(Slot::Untried) };
    }

    /// Окно не получилось (или сломалось): картинки рисуются прямо в консоль.
    pub(super) fn failed() -> bool {
        SLOT.with(|slot| matches!(*slot.borrow(), Slot::Failed))
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn create() -> Option<Window> {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("MusTermImages");
            let info = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            // Повторная регистрация того же класса не мешает созданию окна.
            RegisterClassExW(&info);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                DestroyWindow(hwnd);
                return None;
            }
            Some(Window {
                hwnd,
                dc,
                bitmap: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                size: (0, 0),
                origin: (i32::MIN, i32::MIN),
                content: 0,
                visible: false,
            })
        }
    }

    impl Window {
        unsafe fn resize(&mut self, size: (i32, i32)) -> bool {
            unsafe {
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: size.0,
                        biHeight: -size.1,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let bitmap = CreateDIBSection(
                    self.dc,
                    &info,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if bitmap.is_null() || bits.is_null() {
                    return false;
                }
                SelectObject(self.dc, bitmap);
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                self.bitmap = bitmap;
                self.bits = bits.cast();
                self.size = size;
                self.content = 0;
                true
            }
        }

        fn hide(&mut self) {
            if self.visible {
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.visible = false;
            }
        }

        /// Рисует картинки; false — окно сломалось и пора вернуться к старому способу.
        unsafe fn show(
            &mut self,
            console: HWND,
            images: &[Image],
            cell: (u16, u16),
            content: u64,
        ) -> bool {
            unsafe {
                let mut client = RECT::default();
                if GetClientRect(console, &mut client) == 0 {
                    return true;
                }
                let size = (client.right - client.left, client.bottom - client.top);
                if size.0 <= 0 || size.1 <= 0 {
                    self.hide();
                    return true;
                }
                let mut origin = POINT { x: 0, y: 0 };
                ClientToScreen(console, &mut origin);
                if size != self.size && !self.resize(size) {
                    return false;
                }
                let content = content ^ ((size.0 as u64) << 32 | size.1 as u64);
                let redraw = content != self.content;
                if redraw {
                    let (width, height) = (size.0 as usize, size.1 as usize);
                    let canvas = std::slice::from_raw_parts_mut(self.bits, width * height * 4);
                    // Пустые места полностью прозрачны: под ними виден текст консоли.
                    canvas.fill(0);
                    for image in images {
                        let x = usize::from(image.rect.x) * usize::from(cell.0);
                        let y = usize::from(image.rect.y) * usize::from(cell.1);
                        let (w, h) = (image.size.0 as usize, image.size.1 as usize);
                        if image.pixels.len() < w * h * 4 || x >= width || y >= height {
                            continue;
                        }
                        let visible_w = w.min(width - x);
                        for row in 0..h.min(height - y) {
                            let from = &image.pixels[row * w * 4..(row * w + visible_w) * 4];
                            let start = ((y + row) * width + x) * 4;
                            let to = &mut canvas[start..start + visible_w * 4];
                            to.copy_from_slice(from);
                            for pixel in to.chunks_exact_mut(4) {
                                pixel[3] = 255;
                            }
                        }
                    }
                }
                let moved = (origin.x, origin.y) != self.origin;
                if redraw || moved || !self.visible {
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let source = POINT { x: 0, y: 0 };
                    let extent = SIZE {
                        cx: size.0,
                        cy: size.1,
                    };
                    if UpdateLayeredWindow(
                        self.hwnd,
                        std::ptr::null_mut(),
                        &origin,
                        &extent,
                        self.dc,
                        &source,
                        0,
                        &blend,
                        ULW_ALPHA,
                    ) == 0
                    {
                        return false;
                    }
                    self.content = content;
                    self.origin = (origin.x, origin.y);
                }
                // Держим окно прямо над консолью: выше неё, но под чужими окнами.
                let above = GetWindow(console, GW_HWNDPREV);
                if !self.visible || above != self.hwnd {
                    let after = if above.is_null() { HWND_TOP } else { above };
                    SetWindowPos(
                        self.hwnd,
                        after,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOACTIVATE
                            | SWP_NOOWNERZORDER
                            | SWP_SHOWWINDOW,
                    );
                    self.visible = true;
                }
                true
            }
        }

        fn destroy(&mut self) {
            unsafe {
                DestroyWindow(self.hwnd);
                DeleteDC(self.dc);
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
            }
        }
    }

    /// Выводит картинки в своё окно. false — окна нет, рисовать надо прямо в консоль.
    pub(super) fn present(images: &[Image], cell: (u16, u16), content: u64) -> bool {
        SLOT.with(|slot| {
            let mut slot = slot.borrow_mut();
            if matches!(*slot, Slot::Untried) {
                *slot = match unsafe { create() } {
                    Some(window) => Slot::Ready(window),
                    None => Slot::Failed,
                };
            }
            let Slot::Ready(window) = &mut *slot else {
                return false;
            };
            unsafe {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, window.hwnd, 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                let console = GetConsoleWindow();
                if console.is_null() {
                    window.destroy();
                    *slot = Slot::Failed;
                    return false;
                }
                if images.is_empty() || IsIconic(console) != 0 || IsWindowVisible(console) == 0 {
                    window.hide();
                    return true;
                }
                if !window.show(console, images, cell, content) {
                    window.destroy();
                    *slot = Slot::Failed;
                    return false;
                }
            }
            true
        })
    }

    pub(super) fn shutdown() {
        SLOT.with(|slot| {
            let mut slot = slot.borrow_mut();
            if let Slot::Ready(window) = &mut *slot {
                window.destroy();
                *slot = Slot::Untried;
            }
        });
    }
}

#[cfg(not(windows))]
mod overlay {
    pub(super) struct Image<'a> {
        pub rect: ratatui::layout::Rect,
        pub size: (u32, u32),
        pub pixels: &'a [u8],
    }

    pub(super) fn failed() -> bool {
        true
    }

    pub(super) fn present(_images: &[Image], _cell: (u16, u16), _content: u64) -> bool {
        false
    }

    pub(super) fn shutdown() {}
}

#[cfg(not(windows))]
mod gdi {
    pub(super) fn repaint(
        _stale: &[ratatui::layout::Rect],
        _keep: &[ratatui::layout::Rect],
        _cell: (u16, u16),
    ) {
    }

    pub(super) fn blit(
        _rect: ratatui::layout::Rect,
        _cell: (u16, u16),
        _size: (u32, u32),
        _pixels: &[u8],
    ) {
    }
}

fn kitty_delete(mut writer: impl Write, id: u32) -> io::Result<()> {
    // Lowercase removes the placement. Uppercase also releases its image data.
    write!(
        writer,
        "\x1b_Ga=d,d=i,i={id},q=2\x1b\\\x1b_Ga=d,d=I,i={id},q=2\x1b\\"
    )
}

fn kitty(mut writer: impl Write, id: u32, rect: Rect, data: &[u8]) -> io::Result<()> {
    let chunks = data.chunks(4096);
    let count = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        let more = u8::from(index + 1 < count);
        if index == 0 {
            write!(
                writer,
                "\x1b_Ga=T,f=100,i={id},p={id},c={},r={},q=2,C=1,m={more};",
                rect.width, rect.height
            )?;
        } else {
            write!(writer, "\x1b_Gm={more};")?;
        }
        writer.write_all(chunk)?;
        writer.write_all(b"\x1b\\")?;
    }
    Ok(())
}

fn iterm(mut writer: impl Write, rect: Rect, data: &[u8]) -> io::Result<()> {
    write!(
        writer,
        "\x1b]1337;File=inline=1;width={};height={};preserveAspectRatio=0:",
        rect.width, rect.height
    )?;
    writer.write_all(data)?;
    writer.write_all(b"\x07")
}

fn sixel_height(height: u32) -> u32 {
    (height / 6) * 6
}

fn composite_background(image: &mut RgbaImage, background: [u8; 3]) {
    let background = background.map(u16::from);
    for pixel in image.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        if alpha < 255 {
            for (channel, background) in pixel.0[..3].iter_mut().zip(background) {
                *channel =
                    ((u16::from(*channel) * alpha + background * (255 - alpha) + 127) / 255) as u8;
            }
            pixel[3] = 255;
        }
    }
}

fn encode(
    protocol: GraphicsProtocol,
    mut image: RgbaImage,
    mode: CoverMode,
    background: [u8; 3],
) -> io::Result<Vec<u8>> {
    let (width, height) = image.dimensions();
    if protocol == GraphicsProtocol::Gdi {
        // Готовые пиксели BGRA для StretchDIBits; прозрачность смешана с фоном консоли.
        composite_background(&mut image, background);
        let mut pixels = image.into_raw();
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        return Ok(pixels);
    }
    if protocol == GraphicsProtocol::Sixel {
        use icy_sixel::{EncodeOptions, PixelAspectRatio, SixelImage};
        composite_background(&mut image, background);
        let options = EncodeOptions {
            max_colors: if mode == CoverMode::StaticGlow {
                64
            } else {
                32
            },
            diffusion: 0.0,
            ..Default::default()
        };
        let text = SixelImage::try_from_rgba(image.into_raw(), width as usize, height as usize)
            .and_then(|image| {
                image
                    .with_aspect_ratio(PixelAspectRatio::Square)
                    .encode_with(&options)
            })
            .map_err(io::Error::other)?;
        // Raster attributes already declare square pixels.
        let (_, payload) = text
            .split_once('q')
            .ok_or_else(|| io::Error::other("Sixel header"))?;
        let mut encoded = b"\x1bPq".to_vec();
        encoded.extend_from_slice(payload.as_bytes());
        return Ok(encoded);
    }
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    )
    .write_image(&image, width, height, image::ExtendedColorType::Rgba8)
    .map_err(io::Error::other)?;
    Ok(STANDARD.encode(png).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use crate::config::AppConfig;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    fn context() -> FrameContext {
        FrameContext {
            area: Rect::new(0, 0, 80, 24),
            tab: SourceTab::Local,
            view: PlayerView::Split,
            ytm: false,
            palette: GlyphPalette::Pixel,
        }
    }

    fn manager(protocol: GraphicsProtocol) -> GraphicsManager {
        let mut manager = GraphicsManager::default();
        manager.set_caps(TerminalCaps {
            protocol,
            cell: Some((8, 16)),
            background: [12; 3],
            reason: "",
        });
        manager.begin_frame(context(), false);
        manager
    }

    fn request(rect: Rect) -> PlacementRequest {
        PlacementRequest {
            surface: Surface::Cover,
            rect,
            texture_key: 10,
            source: RasterSource::Cover(Arc::new(CoverTexture::procedural(10))),
            mode: CoverMode::StaticGlow,
            angle: 0.0,
        }
    }

    fn control_worker(manager: &mut GraphicsManager) -> (Receiver<Job>, Sender<Encoded>) {
        let (covers, jobs) = unbounded();
        let (done, results) = unbounded();
        manager.encoder = Some(Encoder {
            covers,
            cards: unbounded().0,
            results,
            epoch: Arc::new(AtomicU64::new(0)),
        });
        (jobs, done)
    }

    #[test]
    fn an_animation_reuses_encoded_phases_and_holds_its_frame_on_a_slow_miss() {
        for protocol in [
            GraphicsProtocol::Kitty,
            GraphicsProtocol::Sixel,
            GraphicsProtocol::ITerm2,
        ] {
            for mode in [CoverMode::Disc, CoverMode::Spin3D] {
                let mut manager = manager(protocol);
                let (jobs, done) = control_worker(&mut manager);
                let rect = Rect::new(0, 0, 18, 8);
                let frame = |angle| PlacementRequest {
                    angle,
                    mode,
                    ..request(rect)
                };
                let step = TAU / f32::from(protocol.cycle_frames());
                assert_eq!(
                    (0..protocol.cycle_frames())
                        .map(|index| protocol.phase(f32::from(index) * step))
                        .collect::<Vec<_>>(),
                    (0..protocol.cycle_frames()).collect::<Vec<_>>()
                );
                assert!(!manager.request(frame(0.0)));
                let first = jobs.try_recv().unwrap();
                let first_serial = first.serial;
                done.send(first.encode()).unwrap();
                manager.begin_frame(context(), false);
                assert!(manager.request(frame(0.0)));
                let first_ready =
                    Arc::clone(manager.surfaces[&Surface::Cover].ready.as_ref().unwrap());
                manager.present(Vec::new()).unwrap();
                manager
                    .surfaces
                    .get_mut(&Surface::Cover)
                    .unwrap()
                    .last_submit = Some(Instant::now() - Duration::from_secs(3));
                assert!(manager.request(frame(step)));
                let second = jobs.try_recv().unwrap();
                let second_serial = second.serial;
                for _ in 0..4 {
                    manager.begin_frame(context(), false);
                    assert!(manager.request(frame(step)));
                    assert_eq!(manager.wanted[&Surface::Cover].serial, first_serial);
                    assert!(jobs.is_empty());
                }
                done.send(second.encode()).unwrap();
                manager.begin_frame(context(), false);
                assert!(manager.request(frame(step)));
                assert_eq!(manager.wanted[&Surface::Cover].serial, second_serial);
                let mut output = Vec::new();
                assert!(!manager.prepare_output(&mut output).unwrap());
                assert!(
                    output.is_empty(),
                    "updating a frame must not erase the old one first"
                );
                manager.present(&mut output).unwrap();
                manager.begin_frame(context(), false);
                assert!(manager.request(frame(-TAU)));
                let state = &manager.surfaces[&Surface::Cover];
                assert!(Arc::ptr_eq(state.ready.as_ref().unwrap(), &first_ready));
                assert!(jobs.is_empty() && state.pending.is_none());

                assert!(manager.request(PlacementRequest {
                    texture_key: 11,
                    ..frame(0.0)
                }));
                assert_eq!(jobs.try_recv().unwrap().key.texture, 11);
                assert!(manager.surfaces[&Surface::Cover].frames.is_empty());
            }
        }
    }

    #[test]
    fn sixel_present_stays_above_the_next_text_row_for_all_cover_modes() {
        let rect = Rect::new(4, 5, 12, 5);
        for mode in [CoverMode::Disc, CoverMode::Spin3D, CoverMode::StaticGlow] {
            let mut manager = manager(GraphicsProtocol::Sixel);
            manager.set_caps(TerminalCaps::sixel_for_test());
            manager.begin_frame(context(), false);
            let (jobs, results) = control_worker(&mut manager);
            let placement = || PlacementRequest {
                mode,
                ..request(rect)
            };
            assert!(!manager.request(placement()));
            let job = jobs.recv().unwrap();
            assert_eq!(job.key.size, (96, 84));
            let encoded = job.encode();
            let raster =
                icy_sixel::SixelImage::decode(&encoded.ready.as_ref().unwrap().data).unwrap();
            assert_eq!(raster.dimensions(), (96, 84));
            assert!(raster.dimensions().1.div_ceil(6) * 6 <= usize::from(rect.height) * 17);
            results.send(encoded).unwrap();
            manager.begin_frame(context(), false);
            assert!(manager.request(placement()));
            assert!(!manager.prepare_output(Vec::new()).unwrap());
            let mut output = Vec::new();
            manager.present(&mut output).unwrap();
            assert!(output.starts_with(b"\x1b7\x1b[6;5H\x1bPq"));
            assert!(output.ends_with(b"\x1b\\\x1b8"));
        }
    }

    #[test]
    fn sixel_animations_keep_the_full_rectangle() {
        let mut manager = manager(GraphicsProtocol::Sixel);
        let (jobs, _) = control_worker(&mut manager);
        let rect = Rect::new(0, 0, 240, 60);
        assert!(!manager.request(PlacementRequest {
            mode: CoverMode::Disc,
            ..request(rect)
        }));
        assert_eq!(jobs.try_recv().unwrap().key.size, (1920, 960));
    }

    #[test]
    fn native_zen_hands_keep_their_placements_and_clear_on_hide() {
        for protocol in [
            GraphicsProtocol::Kitty,
            GraphicsProtocol::Sixel,
            GraphicsProtocol::ITerm2,
        ] {
            let config = AppConfig::default();
            let (mut app, _, _) = App::for_test(config);
            app.config.glyph_palette = GlyphPalette::Pixel;
            app.config.cover_mode = CoverMode::StaticGlow;
            app.config.visualizer_mode = crate::core::types::VisualizerMode::Perimeter;
            app.graphics.set_caps(manager(protocol).caps());
            app.view_mode = PlayerView::CoverOnly;
            app.toggle_zen_hands();
            let (jobs, done) = control_worker(&mut app.graphics);
            let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();
            let mut draw = |app: &mut App| {
                terminal.draw(|frame| crate::ui::draw(frame, app)).unwrap();
            };
            draw(&mut app);
            let mut cover_rect = None;
            for job in jobs.try_iter() {
                if matches!(job.surface, Surface::HandLeft | Surface::HandRight) {
                    done.send(job.encode()).unwrap();
                } else {
                    cover_rect = Some((job.key.size.0 / 8, job.key.size.1 / 16));
                }
            }
            draw(&mut app);
            let left = app.graphics.wanted[&Surface::HandLeft].rect;
            let right = app.graphics.wanted[&Surface::HandRight].rect;
            assert_eq!(left.x, 0);
            assert_eq!(right.right(), 120);
            assert!(left.right() >= 8 && right.width >= 8);
            assert!((left.y * 2 + left.height).abs_diff(right.y * 2 + right.height) <= 1);
            let (cover_width, _) = cover_rect.unwrap();
            let cover_left = (120 - cover_width as u16) / 2;
            // The six-cell perimeter grows twelve columns to either side.
            assert_eq!(left.right() + 14, cover_left);
            assert_eq!(right.left(), cover_left + cover_width as u16 + 14);
            let mut output = Vec::new();
            assert!(!app.graphics.prepare_output(&mut output).unwrap());
            app.graphics.present(&mut output).unwrap();
            draw(&mut app);
            output.clear();
            assert!(!app.graphics.prepare_output(&mut output).unwrap());
            app.graphics.present(&mut output).unwrap();
            assert!(output.is_empty());

            app.show_help = true;
            draw(&mut app);
            assert!(app.graphics.wanted.is_empty());
            assert_eq!(
                app.graphics.prepare_output(Vec::new()).unwrap(),
                protocol != GraphicsProtocol::Kitty
            );
            assert!(app.graphics.active.is_empty());
            app.show_help = false;
            draw(&mut app);
            assert!(app.graphics.wanted.contains_key(&Surface::HandRight));
            app.graphics.present(Vec::new()).unwrap();
            app.toggle_zen_hands();
            draw(&mut app);
            assert!(!app.graphics.wanted.contains_key(&Surface::HandLeft));
            assert!(!app.graphics.wanted.contains_key(&Surface::HandRight));
            assert_eq!(
                app.graphics.prepare_output(Vec::new()).unwrap(),
                protocol != GraphicsProtocol::Kitty
            );
            assert!(app.graphics.active.is_empty());
        }
    }

    fn seed(manager: &mut GraphicsManager, rect: Rect) {
        let width = u32::from(rect.width) * 8;
        let height = u32::from(rect.height) * 16;
        let height = if manager.caps.protocol == GraphicsProtocol::Sixel {
            sixel_height(height)
        } else {
            height
        };
        let image = RgbaImage::from_pixel(width, height, image::Rgba([100, 50, 20, 255]));
        manager.surfaces.insert(
            Surface::Cover,
            SurfaceState {
                ready: Some(Arc::new(Ready {
                    serial: 1,
                    key: RasterKey {
                        texture: 10,
                        size: (width, height),
                        phase: 0,
                        mode: CoverMode::StaticGlow,
                    },
                    data: encode(
                        manager.caps.protocol,
                        image,
                        CoverMode::StaticGlow,
                        manager.caps.background(),
                    )
                    .unwrap(),
                })),
                ..Default::default()
            },
        );
    }

    #[test]
    fn protocol_sequences_are_framed_and_kitty_chunks_are_bounded() {
        let rect = Rect::new(3, 5, 6, 4);
        let mut bytes = vec![];
        kitty(&mut bytes, 42, rect, &vec![b'a'; 9000]).unwrap();
        let text = std::str::from_utf8(&bytes).unwrap();
        let chunks: Vec<_> = text.split_terminator("\x1b\\").collect();
        assert_eq!(chunks.len(), 3);
        assert!(chunks[0].starts_with("\x1b_Ga=T,f=100,i=42,p=42,c=6,r=4,q=2,C=1,m=1;"));
        assert!(chunks[1].starts_with("\x1b_Gm=1;"));
        assert!(chunks[2].starts_with("\x1b_Gm=0;"));
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| chunk.split_once(';').unwrap().1.len())
                .collect::<Vec<_>>(),
            [4096, 4096, 808]
        );
        bytes.clear();
        kitty_delete(&mut bytes, 42).unwrap();
        assert!(bytes.starts_with(b"\x1b_Ga=d,d=i,i=42,q=2\x1b\\"));
        assert_eq!(KITTY_DELETE_ALL, b"\x1b_Ga=d,d=A,q=2\x1b\\");
        bytes.clear();
        iterm(&mut bytes, rect, b"AAAA").unwrap();
        assert_eq!(
            bytes,
            b"\x1b]1337;File=inline=1;width=6;height=4;preserveAspectRatio=0:AAAA\x07"
        );
        let sixel = encode(
            GraphicsProtocol::Sixel,
            RgbaImage::from_pixel(9, 15, image::Rgba([20, 40, 60, 255])),
            CoverMode::StaticGlow,
            [12; 3],
        )
        .unwrap();
        assert!(sixel.starts_with(b"\x1bPq"));
        assert!(sixel.ends_with(b"\x1b\\"));
        // Sixel encodes in 6-pixel vertical bands, so height 15 pads to 18.
        assert_eq!(
            icy_sixel::SixelImage::decode(&sixel).unwrap().dimensions(),
            (9, 18)
        );
    }

    #[test]
    fn gdi_pixels_are_bgra_over_the_console_background() {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, image::Rgba([200, 100, 50, 255]));
        image.put_pixel(1, 0, image::Rgba([255, 255, 255, 0]));
        let pixels = encode(
            GraphicsProtocol::Gdi,
            image,
            CoverMode::StaticGlow,
            [12, 12, 12],
        )
        .unwrap();
        assert_eq!(pixels, [50, 100, 200, 255, 12, 12, 12, 255]);
    }

    #[test]
    fn sixel_composites_transparent_and_antialiased_pixels_over_terminal_background() {
        let background = [12; 3];
        let rgba = [[255, 0, 0, 0], [112, 62, 12, 128], [20, 40, 60, 255]];
        let image = RgbaImage::from_fn(3, 6, |x, _| image::Rgba(rgba[x as usize]));
        let mut composited = image.clone();
        composite_background(&mut composited, background);
        assert_eq!(composited.get_pixel(0, 0).0, [12, 12, 12, 255]);
        assert_eq!(composited.get_pixel(1, 0).0, [62, 37, 12, 255]);
        assert_eq!(composited.get_pixel(2, 0).0, rgba[2]);
        let encode_sixel =
            |image| encode(GraphicsProtocol::Sixel, image, CoverMode::Disc, background).unwrap();
        assert_eq!(encode_sixel(image), encode_sixel(composited));
    }

    #[test]
    fn kitty_and_iterm_png_keep_cover_and_hand_alpha() {
        let texture = CoverTexture::procedural(7);
        let images = [
            texture.raster(96, 72, CoverMode::Disc, 0.0),
            texture.raster(96, 72, CoverMode::Spin3D, 0.8),
            image::load_from_memory(include_bytes!("../../assets/hand_left.png"))
                .unwrap()
                .into_rgba8(),
            image::load_from_memory(include_bytes!("../../assets/hand_right.png"))
                .unwrap()
                .into_rgba8(),
        ];
        for image in images {
            assert!(image.pixels().any(|pixel| pixel[3] == 0));
            for protocol in [GraphicsProtocol::Kitty, GraphicsProtocol::ITerm2] {
                let data = encode(protocol, image.clone(), CoverMode::Disc, [12; 3]).unwrap();
                let png = STANDARD.decode(data).unwrap();
                let decoded = image::load_from_memory(&png).unwrap().into_rgba8();
                assert_eq!(decoded, image);
            }
        }
    }

    #[test]
    fn unchanged_static_rect_sends_nothing_even_when_angle_changes() {
        for protocol in [
            GraphicsProtocol::Kitty,
            GraphicsProtocol::Sixel,
            GraphicsProtocol::ITerm2,
        ] {
            let rect = Rect::new(3, 5, 8, 4);
            let mut manager = manager(protocol);
            seed(&mut manager, rect);
            assert!(manager.request(request(rect)));
            let mut output = vec![];
            assert!(!manager.prepare_output(&mut output).unwrap());
            manager.present(&mut output).unwrap();
            assert!(output.starts_with(b"\x1b7\x1b[6;4H"));
            assert!(output.ends_with(b"\x1b8"));

            output.clear();
            manager.begin_frame(context(), false);
            let mut input = request(rect);
            input.angle = 2.5;
            assert!(manager.request(input));
            assert!(!manager.prepare_output(&mut output).unwrap());
            manager.present(&mut output).unwrap();
            assert!(output.is_empty());
            assert!(manager.encoder.is_none());
        }
    }

    #[test]
    fn moving_and_hiding_placements_clear_old_pixels() {
        for protocol in [
            GraphicsProtocol::Kitty,
            GraphicsProtocol::Sixel,
            GraphicsProtocol::ITerm2,
        ] {
            let rect = Rect::new(3, 5, 8, 4);
            let mut manager = manager(protocol);
            let mut output = vec![];
            seed(&mut manager, rect);
            assert!(manager.request(request(rect)));
            manager.present(&mut output).unwrap();
            manager.begin_frame(context(), false);
            let shifted = Rect { y: 7, ..rect };
            assert!(manager.request(request(shifted)));
            output.clear();
            assert_eq!(
                manager.prepare_output(&mut output).unwrap(),
                protocol != GraphicsProtocol::Kitty
            );
            if protocol == GraphicsProtocol::Kitty {
                assert!(output.starts_with(b"\x1b_Ga=d,d=i,i=1"));
            }
            manager.present(&mut output).unwrap();
            assert_eq!(manager.active[&Surface::Cover].rect, shifted);

            manager.begin_frame(context(), true);
            assert!(!manager.request(request(shifted)));
            assert_eq!(
                manager.prepare_output(&mut output).unwrap(),
                protocol != GraphicsProtocol::Kitty
            );
            assert!(manager.active.is_empty());
            manager.begin_frame(context(), false);
            assert!(manager.request(request(shifted)));
        }
    }

    #[test]
    fn resize_palette_screen_and_exit_invalidate_the_placements() {
        let rect = Rect::new(3, 5, 8, 4);
        for action in 0..4 {
            let mut manager = manager(GraphicsProtocol::Kitty);
            let mut output = vec![];
            seed(&mut manager, rect);
            assert!(manager.request(request(rect)));
            manager.present(&mut output).unwrap();
            output.clear();
            match action {
                0 => manager.resize(),
                1 => manager.begin_frame(
                    FrameContext {
                        palette: GlyphPalette::Ascii,
                        ..context()
                    },
                    false,
                ),
                2 => manager.begin_frame(
                    FrameContext {
                        view: PlayerView::CoverOnly,
                        ..context()
                    },
                    false,
                ),
                _ => manager.cleanup(&mut output).unwrap(),
            }
            manager.prepare_output(&mut output).unwrap();
            assert_eq!(output, KITTY_DELETE_ALL);
            assert!(manager.surfaces.is_empty() && manager.active.is_empty());
        }
    }

    #[test]
    fn g_cycles_without_persisting_the_terminal_fallback() {
        let (mut app, _, _) = App::for_test(AppConfig::default());
        let press = |app: &mut App| {
            crate::ui::input::handle_event(
                app,
                Event::Key(KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT)),
            );
        };
        for (palette, name, label) in [
            (GlyphPalette::Ascii, "ASCII", "g:ascii"),
            (GlyphPalette::HalfBlock, "Pixel", "g:pixel"),
            // Без графики в терминале надпись честно показывает замену: HD → pixel.
            (GlyphPalette::Pixel, "HD", "g:hd→pixel"),
        ] {
            app.config.glyph_palette = palette;
            assert_eq!(palette.display_name(), name);
            assert_eq!(
                crate::ui::cover_pane::mode_buttons(&app, String::new())[2].0,
                label
            );
        }
        assert!(
            app.graphics
                .caps()
                .description()
                .starts_with("Графика · Pixel · ")
        );
        app.config = AppConfig::default();
        assert_eq!(app.config.glyph_palette, GlyphPalette::Ascii);
        press(&mut app);
        assert_eq!(app.config.glyph_palette, GlyphPalette::HalfBlock);
        press(&mut app);
        assert_eq!(
            app.graphics.caps().effective(app.config.glyph_palette),
            GlyphPalette::HalfBlock
        );
        let saved = serde_json::to_value(&app.config).unwrap();
        assert_eq!(saved["glyph_palette"], "Pixel");
        let restored: AppConfig = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.glyph_palette, GlyphPalette::Pixel);
        press(&mut app);
        assert_eq!(app.config.glyph_palette, GlyphPalette::Ascii);
    }

    #[test]
    fn gdi_spin_frame_at_400px_fits_the_frame_budget() {
        let texture = CoverTexture::procedural(7);
        for mode in [CoverMode::Spin3D, CoverMode::Disc] {
            let start = Instant::now();
            let image = texture.raster(400, 400, mode, 0.7);
            let data = encode(GraphicsProtocol::Gdi, image, mode, [12; 3]).unwrap();
            let elapsed = start.elapsed();
            eprintln!("{mode:?} 400px: {elapsed:?}");
            assert_eq!(data.len(), 400 * 400 * 4);
            let budget = if cfg!(debug_assertions) { 2000 } else { 60 };
            assert!(
                elapsed < Duration::from_millis(budget),
                "{mode:?}: {elapsed:?}"
            );
        }
    }

    #[test]
    fn gdi_upscale_is_smooth_and_keeps_corners() {
        // 2×1: чёрный и белый пиксель → 8×1 даёт плавный переход без ступенек.
        let src = [0, 0, 0, 255, 255, 255, 255, 255];
        let mut out = Vec::new();
        upscale_bgra(&src, (2, 1), (8, 1), &mut out);
        let row: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(row[0], 0);
        assert_eq!(row[7], 255);
        assert!(row.windows(2).all(|w| w[0] <= w[1]), "{row:?}");
        let distinct = row.iter().collect::<std::collections::HashSet<_>>().len();
        assert!(distinct >= 5, "переход плавный: {row:?}");
        assert!(out.chunks(4).all(|p| p[3] == 255));
        // Большое увеличение укладывается в бюджет кадра.
        let big = vec![128u8; 224 * 224 * 4];
        let start = Instant::now();
        upscale_bgra(&big, (224, 224), (900, 900), &mut out);
        let budget = if cfg!(debug_assertions) { 2000 } else { 40 };
        assert!(
            start.elapsed() < Duration::from_millis(budget),
            "{:?}",
            start.elapsed()
        );
        assert_eq!(out.len(), 900 * 900 * 4);
    }

    #[test]
    fn static_cover_encodes_within_the_worker_budget() {
        let texture = CoverTexture::procedural(7);
        let image = texture.raster(192, 192, CoverMode::StaticGlow, 0.0);
        for protocol in [
            GraphicsProtocol::Kitty,
            GraphicsProtocol::Sixel,
            GraphicsProtocol::ITerm2,
        ] {
            let image = image.clone();
            let start = Instant::now();
            let data = encode(protocol, image, CoverMode::StaticGlow, [12; 3]).unwrap();
            let elapsed = start.elapsed();
            eprintln!("{protocol:?}: {elapsed:?}, {} bytes", data.len());
            // Бюджет рассчитан на релизную сборку; отладочная на загруженной машине CI
            // кодирует в несколько раз медленнее.
            let budget = if cfg!(debug_assertions) { 500 } else { 167 };
            assert!(
                elapsed < Duration::from_millis(budget),
                "{protocol:?}: {elapsed:?}"
            );
        }
    }
}
