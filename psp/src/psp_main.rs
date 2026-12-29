//! Всё, что работает только на PSP: экран, кнопки, карта памяти и звук.

extern crate alloc;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

use musterm::app::{self, App, Command, Input, Status};
use musterm::font::Font;
use musterm::gfx::{Canvas, HEIGHT, WIDTH};
use musterm::library::{Entry, Fs, Kind, Library, DATA_DIR, ROOTS};
use musterm::mp3soft::SoftMp3;
use musterm::spectrum::{Spectrum, N as VIS_N};
use musterm::{cover, tags, Source};
use psp::sys;

psp::module!("mus-term", 1, 0);

// --- Карта памяти ---

fn cstr(path: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(path.len() + 1);
    v.extend_from_slice(path.as_bytes());
    v.push(0);
    v
}

struct PspFile {
    fd: sys::SceUid,
    size: u64,
}

impl PspFile {
    fn open(path: &str) -> Option<PspFile> {
        let p = cstr(path);
        let fd = unsafe { sys::sceIoOpen(p.as_ptr(), sys::IoOpenFlags::RD_ONLY, 0) };
        if fd.0 < 0 {
            return None;
        }
        let size = unsafe { sys::sceIoLseek(fd, 0, sys::IoWhence::End) };
        unsafe { sys::sceIoLseek(fd, 0, sys::IoWhence::Set) };
        Some(PspFile { fd, size: size.max(0) as u64 })
    }
}

impl Source for PspFile {
    fn len(&self) -> u64 {
        self.size
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> usize {
        unsafe {
            sys::sceIoLseek(self.fd, offset as i64, sys::IoWhence::Set);
            let n = sys::sceIoRead(self.fd, buf.as_mut_ptr() as *mut c_void, buf.len() as u32);
            n.max(0) as usize
        }
    }
}

impl Drop for PspFile {
    fn drop(&mut self) {
        unsafe { sys::sceIoClose(self.fd) };
    }
}

struct PspFs;

impl Fs for PspFs {
    fn list(&mut self, dir: &str) -> Option<Vec<Entry>> {
        let p = cstr(dir);
        let fd = unsafe { sys::sceIoDopen(p.as_ptr()) };
        if fd.0 < 0 {
            return None;
        }
        let mut out = Vec::new();
        loop {
            let mut ent: sys::SceIoDirent = unsafe { core::mem::zeroed() };
            let r = unsafe { sys::sceIoDread(fd, &mut ent) };
            if r <= 0 {
                break;
            }
            let len = ent.d_name.iter().position(|&b| b == 0).unwrap_or(ent.d_name.len());
            let raw = &ent.d_name[..len];
            if raw == b"." || raw == b".." {
                continue;
            }
            out.push(Entry {
                name: musterm::text::legacy(raw),
                is_dir: ent.d_stat.st_mode.bits() & 0x1000 != 0,
                size: ent.d_stat.st_size.max(0) as u64,
            });
        }
        unsafe { sys::sceIoDclose(fd) };
        Some(out)
    }

    fn open(&mut self, path: &str) -> Option<Box<dyn Source>> {
        PspFile::open(path).map(|f| Box::new(f) as Box<dyn Source>)
    }

    fn write(&mut self, path: &str, data: &[u8]) -> bool {
        let p = cstr(path);
        let flags = sys::IoOpenFlags::WR_ONLY | sys::IoOpenFlags::CREAT | sys::IoOpenFlags::TRUNC;
        let fd = unsafe { sys::sceIoOpen(p.as_ptr(), flags, 0o777) };
        if fd.0 < 0 {
            return false;
        }
        let n = unsafe { sys::sceIoWrite(fd, data.as_ptr() as *const c_void, data.len()) };
        unsafe { sys::sceIoClose(fd) };
        n as usize == data.len()
    }

    fn mkdir(&mut self, path: &str) {
        let p = cstr(path);
        unsafe { sys::sceIoMkdir(p.as_ptr(), 0o777) };
    }
}

// --- Звук: отдельный поток с высоким приоритетом ---

const BLOCK: usize = 1152;

#[repr(C, align(64))]
struct Aligned<const N: usize>([u8; N]);

struct Shared {
    /// Номер последней команды основного потока и номер выполненной.
    cmd_seq: AtomicU32,
    cmd_done: AtomicU32,
    cmd: UnsafeCell<Cmd>,
    state: AtomicU32,
    pos_ms: AtomicU32,
    dur_ms: AtomicU32,
    finished: AtomicU32,
    failed: AtomicU32,
    rate: AtomicU32,
    kbps: AtomicU32,
    vis: UnsafeCell<[i16; VIS_N]>,
}

unsafe impl Sync for Shared {}

#[derive(Clone)]
enum Cmd {
    None,
    Play { path: String, kind: Kind, start_ms: u32 },
    Toggle,
    Seek(u32),
    Stop,
}

const STOPPED: u32 = 0;
const PLAYING: u32 = 1;
const PAUSED: u32 = 2;

static SHARED: Shared = Shared {
    cmd_seq: AtomicU32::new(0),
    cmd_done: AtomicU32::new(0),
    cmd: UnsafeCell::new(Cmd::None),
    state: AtomicU32::new(STOPPED),
    pos_ms: AtomicU32::new(0),
    dur_ms: AtomicU32::new(0),
    finished: AtomicU32::new(0),
    failed: AtomicU32::new(0),
    rate: AtomicU32::new(0),
    kbps: AtomicU32::new(0),
    vis: UnsafeCell::new([0; VIS_N]),
};

fn send(cmd: Cmd) {
    // Ждём, пока звуковой поток заберёт прошлую команду (обычно мгновенно).
    for _ in 0..200 {
        if SHARED.cmd_done.load(Ordering::Acquire) == SHARED.cmd_seq.load(Ordering::Acquire) {
            break;
        }
        unsafe { sys::sceKernelDelayThread(1000) };
    }
    unsafe { *SHARED.cmd.get() = cmd };
    SHARED.cmd_seq.fetch_add(1, Ordering::Release);
}

fn status() -> Status {
    let st = SHARED.state.load(Ordering::Acquire);
    Status {
        playing: st != STOPPED,
        paused: st == PAUSED,
        pos_ms: SHARED.pos_ms.load(Ordering::Relaxed),
        dur_ms: SHARED.dur_ms.load(Ordering::Relaxed),
        finished: SHARED.finished.load(Ordering::Acquire),
        failed: SHARED.failed.load(Ordering::Acquire),
        rate: SHARED.rate.load(Ordering::Relaxed),
        kbps: SHARED.kbps.load(Ordering::Relaxed),
    }
}

static mut MP3_BUF: Aligned<{ 16 * 1024 }> = Aligned([0; 16 * 1024]);
static mut PCM_BUF: Aligned<{ 16 * 1152 }> = Aligned([0; 16 * 1152]);

enum Decoder {
    Mp3 { file: PspFile, handle: sys::Mp3Handle, channels: u32 },
    Wav { file: PspFile, info: tags::WavInfo, pos: u32 },
    Soft { file: PspFile, mp3: SoftMp3 },
}

/// Программному декодеру нужен быстрый процессор, остальному хватает обычной частоты.
fn set_clock(fast: bool) {
    unsafe {
        if fast {
            sys::scePowerSetClockFrequency(333, 333, 166);
        } else {
            sys::scePowerSetClockFrequency(222, 222, 111);
        }
    }
}

struct Engine {
    dec: Option<Decoder>,
    path: String,
    kind: Kind,
    /// С какой секунды начался текущий кусок (после перемотки).
    base_ms: u32,
    frames: u64,
    rate: u32,
    src_rate: u32,
    out: [i16; BLOCK * 2],
    fill: usize,
    mp3_ready: bool,
}

fn frequency(rate: u32) -> Option<sys::AudioOutputFrequency> {
    use sys::AudioOutputFrequency as F;
    Some(match rate {
        48000 => F::Khz48,
        44100 => F::Khz44_1,
        32000 => F::Khz32,
        24000 => F::Khz24,
        22050 => F::Khz22_05,
        16000 => F::Khz16,
        12000 => F::Khz12,
        11025 => F::Khz11_025,
        8000 => F::Khz8,
        _ => return None,
    })
}

impl Engine {
    fn new() -> Engine {
        Engine {
            dec: None,
            path: String::new(),
            kind: Kind::Mp3,
            base_ms: 0,
            frames: 0,
            rate: 44100,
            src_rate: 0,
            out: [0; BLOCK * 2],
            fill: 0,
            mp3_ready: false,
        }
    }

    fn close(&mut self) {
        if let Some(Decoder::Mp3 { handle, .. }) = self.dec.take() {
            unsafe { sys::sceMp3ReleaseMp3Handle(handle) };
        }
        self.dec = None;
        self.fill = 0;
    }

    fn set_rate(&mut self, rate: u32) -> bool {
        if self.src_rate == rate {
            return true;
        }
        let Some(freq) = frequency(rate) else { return false };
        unsafe {
            if self.src_rate != 0 {
                // Канал можно отпустить только когда доиграл весь звук.
                for _ in 0..100 {
                    if sys::sceAudioOutput2GetRestSample() <= 0 {
                        break;
                    }
                    sys::sceKernelDelayThread(5000);
                }
                sys::sceAudioSRCChRelease();
            }
            if sys::sceAudioSRCChReserve(BLOCK as i32, freq, 2) < 0 {
                self.src_rate = 0;
                return false;
            }
        }
        self.src_rate = rate;
        true
    }

    fn open(&mut self, path: &str, kind: Kind, start_ms: u32) -> bool {
        self.close();
        self.path = String::from(path);
        self.kind = kind;
        let Some(mut file) = PspFile::open(path) else { return false };
        match kind {
            Kind::Wav => {
                let Some(info) = tags::wav_info(&mut file) else { return false };
                let frame = info.channels as u64 * 2;
                let skip = (start_ms as u64 * info.sample_rate as u64 / 1000 * frame).min(info.data_len as u64) as u32;
                let skip = skip - skip % frame as u32;
                self.rate = info.sample_rate;
                SHARED.dur_ms.store(info.duration_ms, Ordering::Relaxed);
                SHARED.kbps.store(info.sample_rate * info.channels as u32 * 16 / 1000, Ordering::Relaxed);
                self.dec = Some(Decoder::Wav { file, info, pos: skip });
            }
            Kind::Mp3 => {
                let Some(info) = tags::mp3_info(&mut file) else { return false };
                let mut start = info.seek_offset(start_ms);
                if start_ms > 0 {
                    let probe = file.read_vec(start as u64, 8192);
                    start += tags::find_frame(&probe).unwrap_or(0) as u32;
                }
                SHARED.dur_ms.store(info.duration_ms, Ordering::Relaxed);
                SHARED.kbps.store(info.bitrate_kbps, Ordering::Relaxed);
                // Аппаратный декодер бережёт батарею, но понимает только 44,1 кГц.
                let hardware = if self.mp3_ready && info.sample_rate == 44100 {
                    Self::open_hw(&mut file, start, info.audio_end)
                } else {
                    None
                };
                match hardware {
                    Some((handle, channels)) => {
                        self.rate = 44100;
                        self.dec = Some(Decoder::Mp3 { file, handle, channels });
                        set_clock(false);
                    }
                    None => {
                        self.rate = info.sample_rate;
                        self.dec = Some(Decoder::Soft { file, mp3: SoftMp3::new(start as u64, info.audio_end as u64) });
                        set_clock(true);
                    }
                }
            }
        }
        if !self.set_rate(self.rate) {
            self.close();
            return false;
        }
        self.base_ms = start_ms;
        self.frames = 0;
        SHARED.rate.store(self.rate, Ordering::Relaxed);
        SHARED.pos_ms.store(start_ms, Ordering::Relaxed);
        true
    }

    fn open_hw(file: &mut PspFile, start: u32, end: u32) -> Option<(sys::Mp3Handle, u32)> {
        let mut args = sys::SceMp3InitArg {
            mp3_stream_start: start,
            unk1: 0,
            mp3_stream_end: end,
            unk2: 0,
            mp3_buf: core::ptr::addr_of_mut!(MP3_BUF) as *mut c_void,
            mp3_buf_size: 16 * 1024,
            pcm_buf: core::ptr::addr_of_mut!(PCM_BUF) as *mut c_void,
            pcm_buf_size: 16 * 1152,
        };
        let handle = unsafe { sys::sceMp3ReserveMp3Handle(&mut args) };
        if handle < 0 {
            return None;
        }
        let handle = sys::Mp3Handle(handle);
        Self::feed(file, handle);
        if unsafe { sys::sceMp3Init(handle) } < 0 {
            unsafe { sys::sceMp3ReleaseMp3Handle(handle) };
            return None;
        }
        unsafe { sys::sceMp3SetLoopNum(handle, 0) };
        let channels = unsafe { sys::sceMp3GetMp3ChannelNum(handle) }.clamp(1, 2) as u32;
        Some((handle, channels))
    }

    /// Подкладывает декодеру MP3 следующий кусок файла.
    fn feed(file: &mut PspFile, handle: sys::Mp3Handle) -> bool {
        unsafe {
            if sys::sceMp3CheckStreamDataNeeded(handle) <= 0 {
                return true;
            }
            let mut dst: *mut u8 = core::ptr::null_mut();
            let mut to_write: i32 = 0;
            let mut pos: i32 = 0;
            if sys::sceMp3GetInfoToAddStreamData(handle, &mut dst, &mut to_write, &mut pos) < 0 {
                return false;
            }
            let mut n = 0;
            if to_write > 0 && !dst.is_null() {
                let buf = core::slice::from_raw_parts_mut(dst, to_write as usize);
                n = file.read_at(pos as u32 as u64, buf);
            }
            sys::sceMp3NotifyAddStreamData(handle, n as i32) >= 0
        }
    }

    /// Следующая порция звука в `out`. false — трек закончился или сломан.
    fn decode(&mut self) -> Result<bool, ()> {
        match self.dec.as_mut() {
            None => Ok(false),
            Some(Decoder::Wav { file, info, pos }) => {
                let frame = info.channels as usize * 2;
                let want = (BLOCK - self.fill) * frame;
                let left = (info.data_len - *pos) as usize;
                if left < frame {
                    return Ok(false);
                }
                let mut buf = vec![0u8; want.min(left)];
                let n = file.read_at(info.data_offset as u64 + *pos as u64, &mut buf);
                if n < frame {
                    return Ok(false);
                }
                *pos += (n - n % frame) as u32;
                for f in buf[..n - n % frame].chunks_exact(frame) {
                    let l = i16::from_le_bytes([f[0], f[1]]);
                    let r = if frame == 4 { i16::from_le_bytes([f[2], f[3]]) } else { l };
                    self.out[self.fill * 2] = l;
                    self.out[self.fill * 2 + 1] = r;
                    self.fill += 1;
                }
                Ok(true)
            }
            Some(Decoder::Soft { file, mp3 }) => {
                let frame = match mp3.next_frame(file) {
                    Some(p) => p.to_vec(),
                    None => return Ok(false),
                };
                let ch = mp3.channels.clamp(1, 2);
                let mut i = 0;
                while i + ch <= frame.len() {
                    if self.fill == BLOCK {
                        self.flush();
                    }
                    let l = frame[i];
                    let r = if ch == 2 { frame[i + 1] } else { l };
                    self.out[self.fill * 2] = l;
                    self.out[self.fill * 2 + 1] = r;
                    self.fill += 1;
                    i += ch;
                }
                Ok(true)
            }
            Some(Decoder::Mp3 { file, handle, channels }) => {
                if !Self::feed(file, *handle) {
                    return Err(());
                }
                let mut pcm: *mut i16 = core::ptr::null_mut();
                let bytes = unsafe { sys::sceMp3Decode(*handle, &mut pcm) };
                if bytes < 0 {
                    // Конец потока тоже приходит ошибкой, если файл обрезан.
                    return if self.frames > 0 { Ok(false) } else { Err(()) };
                }
                if bytes == 0 || pcm.is_null() {
                    return Ok(false);
                }
                // Декодер отдаёт столько каналов, сколько в файле.
                let ch = *channels as usize;
                let samples = bytes as usize / 2;
                let data = unsafe { core::slice::from_raw_parts(pcm, samples) };
                let mut i = 0;
                while i + ch <= samples {
                    if self.fill == BLOCK {
                        self.flush();
                    }
                    let l = data[i];
                    let r = if ch == 2 { data[i + 1] } else { l };
                    self.out[self.fill * 2] = l;
                    self.out[self.fill * 2 + 1] = r;
                    self.fill += 1;
                    i += ch;
                }
                Ok(true)
            }
        }
    }

    /// Отправляет накопленный блок на выход (ждёт, пока освободится место).
    fn flush(&mut self) {
        if self.fill == 0 {
            return;
        }
        for v in self.out[self.fill * 2..].iter_mut() {
            *v = 0;
        }
        // Последние сэмплы — визуализатору.
        unsafe {
            let vis = &mut *SHARED.vis.get();
            for (k, v) in vis.iter_mut().enumerate() {
                let j = (k * BLOCK / VIS_N).min(BLOCK - 1);
                *v = ((self.out[j * 2] as i32 + self.out[j * 2 + 1] as i32) / 2) as i16;
            }
        }
        unsafe { sys::sceAudioSRCOutputBlocking(sys::AUDIO_VOLUME_MAX as i32, self.out.as_mut_ptr() as *mut c_void) };
        self.frames += self.fill as u64;
        self.fill = 0;
        let ms = self.base_ms as u64 + self.frames * 1000 / self.rate.max(1) as u64;
        SHARED.pos_ms.store(ms as u32, Ordering::Relaxed);
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::None => {}
            Cmd::Play { path, kind, start_ms } => {
                if self.open(&path, kind, start_ms) {
                    SHARED.state.store(PLAYING, Ordering::Release);
                } else {
                    SHARED.state.store(STOPPED, Ordering::Release);
                    SHARED.failed.fetch_add(1, Ordering::AcqRel);
                }
            }
            Cmd::Toggle => {
                let st = SHARED.state.load(Ordering::Acquire);
                if st == PLAYING {
                    SHARED.state.store(PAUSED, Ordering::Release);
                } else if st == PAUSED {
                    SHARED.state.store(PLAYING, Ordering::Release);
                } else if !self.path.is_empty() {
                    let path = self.path.clone();
                    self.handle(Cmd::Play { path, kind: self.kind, start_ms: 0 });
                }
            }
            Cmd::Seek(ms) => {
                if self.dec.is_some() {
                    let paused = SHARED.state.load(Ordering::Acquire) == PAUSED;
                    let path = self.path.clone();
                    if self.open(&path, self.kind, ms) {
                        SHARED.state.store(if paused { PAUSED } else { PLAYING }, Ordering::Release);
                    }
                }
            }
            Cmd::Stop => {
                self.close();
                SHARED.state.store(STOPPED, Ordering::Release);
                SHARED.pos_ms.store(0, Ordering::Relaxed);
            }
        }
    }
}

unsafe extern "C" fn audio_thread(_args: usize, _argp: *mut c_void) -> i32 {
    let mut engine = Box::new(Engine::new());
    // Аппаратный декодер MP3: модули прошивки грузятся один раз.
    unsafe {
        sys::sceUtilityLoadModule(sys::Module::AvCodec);
        sys::sceUtilityLoadModule(sys::Module::AvMp3);
        engine.mp3_ready = sys::sceMp3InitResource() >= 0;
    }
    loop {
        let seq = SHARED.cmd_seq.load(Ordering::Acquire);
        if seq != SHARED.cmd_done.load(Ordering::Acquire) {
            let cmd = unsafe { core::mem::replace(&mut *SHARED.cmd.get(), Cmd::None) };
            SHARED.cmd_done.store(seq, Ordering::Release);
            engine.handle(cmd);
        }
        if SHARED.state.load(Ordering::Acquire) != PLAYING {
            unsafe { sys::sceKernelDelayThread(10_000) };
            continue;
        }
        match engine.decode() {
            Ok(true) => {
                if engine.fill == BLOCK {
                    engine.flush();
                }
            }
            Ok(false) => {
                engine.flush();
                engine.close();
                SHARED.state.store(STOPPED, Ordering::Release);
                SHARED.finished.fetch_add(1, Ordering::AcqRel);
            }
            Err(()) => {
                engine.close();
                SHARED.state.store(STOPPED, Ordering::Release);
                SHARED.failed.fetch_add(1, Ordering::AcqRel);
            }
        }
    }
}

fn start_audio() {
    unsafe {
        let id = sys::sceKernelCreateThread(
            b"mus-term audio\0".as_ptr(),
            audio_thread,
            0x12,
            0x10000,
            sys::ThreadAttributes::USER,
            core::ptr::null_mut(),
        );
        if id.0 >= 0 {
            sys::sceKernelStartThread(id, 0, core::ptr::null_mut());
        }
    }
}

// --- Экран ---

const STRIDE: usize = 512;
const FRAME_BYTES: usize = STRIDE * HEIGHT * 4;
const VRAM: usize = 0x4400_0000; // без кэша: то, что записано, сразу видно экрану

struct Display {
    back: usize,
}

impl Display {
    fn new() -> Display {
        unsafe {
            sys::sceDisplaySetMode(sys::DisplayMode::Lcd, WIDTH, HEIGHT);
            sys::sceDisplaySetFrameBuf(
                VRAM as *const u8,
                STRIDE,
                sys::DisplayPixelFormat::Psm8888,
                sys::DisplaySetBufSync::NextFrame,
            );
        }
        Display { back: 1 }
    }

    fn present(&mut self, frame: &[u32]) {
        let addr = VRAM + self.back * FRAME_BYTES;
        unsafe {
            core::ptr::copy_nonoverlapping(frame.as_ptr(), addr as *mut u32, STRIDE * HEIGHT);
            sys::sceDisplaySetFrameBuf(
                addr as *const u8,
                STRIDE,
                sys::DisplayPixelFormat::Psm8888,
                sys::DisplaySetBufSync::NextFrame,
            );
        }
        self.back ^= 1;
    }
}

// --- Главный цикл ---

fn now_ms() -> u64 {
    (unsafe { sys::sceKernelGetSystemTimeWide() } / 1000) as u64
}

fn load_library(fs: &mut PspFs) -> Library {
    let mut lib = Library::scan(fs, &ROOTS);
    if let Some(cache) = fs.read(&alloc::format!("{}/cache.txt", DATA_DIR)) {
        lib.apply_cache(&String::from_utf8_lossy(&cache));
    }
    if let Some(likes) = fs.read(&alloc::format!("{}/likes.txt", DATA_DIR)) {
        lib.load_likes(&String::from_utf8_lossy(&likes));
    }
    lib
}

fn psp_main() {
    psp::enable_home_button();
    let mut fs = PspFs;
    fs.mkdir("ms0:/PSP/COMMON");
    fs.mkdir(DATA_DIR);

    unsafe {
        sys::sceCtrlSetSamplingCycle(0);
        sys::sceCtrlSetSamplingMode(sys::CtrlMode::Analog);
    }
    let mut display = Display::new();
    let mut frame = vec![0u32; STRIDE * HEIGHT];
    let mut font = Font::new();

    // Пока ищем музыку — заставка, чтобы экран не был чёрным.
    {
        let mut cv = Canvas::new(&mut frame, STRIDE);
        let th = &musterm::theme::THEMES[0];
        cv.clear(th.bg);
        font.draw(&mut cv, 190.0, 120, "mus-term", musterm::font::BIG, true, th.accent);
        font.draw(&mut cv, 160.0, 142, "ищу музыку на карте…", musterm::font::SMALL, false, th.dim);
        display.present(&frame);
        unsafe { sys::sceDisplayWaitVblankStart() };
    }

    start_audio();
    let lib = load_library(&mut fs);
    let mut app = App::new(lib);
    if let Some(s) = fs.read(&alloc::format!("{}/settings.txt", DATA_DIR)) {
        app.load_settings(&String::from_utf8_lossy(&s));
    }

    let mut spectrum = Spectrum::new();
    let mut last_rebuild = now_ms();
    let mut tags_dirty = false;
    let mut last_info = 0u64;

    loop {
        let now = now_ms();

        let mut pad = sys::SceCtrlData::default();
        unsafe { sys::sceCtrlReadBufferPositive(&mut pad, 1) };
        let input = Input { buttons: pad.buttons.bits(), lx: pad.lx, ly: pad.ly };

        let st = status();
        if st.playing && !st.paused {
            // Пока играет музыка, PSP не засыпает сама (экран гаснуть может).
            unsafe { sys::scePowerTick(sys::PowerTick::Suspend) };
        }
        for cmd in app.update(input, now, st) {
            match cmd {
                Command::Play { track, start_ms } => {
                    let t = &app.lib.tracks[track];
                    send(Cmd::Play { path: t.path.clone(), kind: t.kind, start_ms });
                    fs.write(&alloc::format!("{}/settings.txt", DATA_DIR), app.settings_text().as_bytes());
                }
                Command::TogglePause => send(Cmd::Toggle),
                Command::Seek(ms) => send(Cmd::Seek(ms)),
                Command::Stop => send(Cmd::Stop),
                Command::LoadCover(i) => {
                    let img = app.lib.cover_bytes(&mut fs, i).and_then(|b| cover::decode(&b, app::COVER));
                    app.set_cover(i, img);
                }
                Command::SaveLikes => {
                    fs.write(&alloc::format!("{}/likes.txt", DATA_DIR), app.lib.likes_text().as_bytes());
                }
                Command::SaveSettings => {
                    fs.write(&alloc::format!("{}/settings.txt", DATA_DIR), app.settings_text().as_bytes());
                }
                Command::Rescan => {
                    let likes = core::mem::take(&mut app.lib.likes);
                    let mut lib = load_library(&mut fs);
                    lib.likes = likes;
                    app.replace_library(lib);
                    let n = app.lib.tracks.len();
                    app.say(alloc::format!("Найдено треков: {}", n));
                }
            }
        }

        // Теги читаем понемногу, чтобы кнопки не тормозили.
        let scanning = if !app.lib.tags_done() {
            // Не дольше ~12 мс за кадр: карта памяти медленная, а кнопки должны отвечать.
            let mut done = false;
            let t0 = now_ms();
            while !done && now_ms() - t0 < 12 {
                done = app.lib.scan_tags_step(&mut fs, 1);
            }
            tags_dirty = true;
            if done {
                fs.write(&alloc::format!("{}/cache.txt", DATA_DIR), app.lib.cache_text().as_bytes());
            }
            Some(app.lib.tags_progress())
        } else {
            None
        };
        if tags_dirty && (scanning.is_none() || now - last_rebuild > 1500) {
            app.rebuild();
            last_rebuild = now;
            tags_dirty = scanning.is_some();
        }

        if now - last_info > 10_000 || last_info == 0 {
            last_info = now;
            let p = unsafe { sys::scePowerGetBatteryLifePercent() };
            app.battery = (p >= 0).then_some(p);
            let mut t = sys::ScePspDateTime::default();
            if unsafe { sys::sceRtcGetCurrentClockLocalTime(&mut t) } >= 0 {
                app.clock = Some((t.hour as u8, t.minutes as u8));
            }
        }

        let st = status();
        let bars: Vec<f32> = if st.playing && !st.paused {
            let samples = unsafe { *SHARED.vis.get() };
            spectrum.bands(&samples, st.rate, 24).to_vec()
        } else {
            spectrum.decay().to_vec()
        };
        if bars.len() != 24 {
            spectrum.bands(&[], 44100, 24);
        }
        {
            let mut cv = Canvas::new(&mut frame, STRIDE);
            let bars = if bars.len() == 24 { bars } else { vec![0.0; 24] };
            app.draw(&mut cv, &mut font, &bars, scanning);
        }
        display.present(&frame);
        unsafe {
            sys::sceDisplayWaitVblankStart();
            sys::sceDisplayWaitVblankStart();
        }
    }
}
