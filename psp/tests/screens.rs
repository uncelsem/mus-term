//! Снимки экрана на компьютере: проверка вёрстки без PSP.

use musterm::app::{self, App, Input, Status};
use musterm::font::Font;
use musterm::gfx::{Canvas, HEIGHT, WIDTH};
use musterm::library::{Kind, Library, Track};

fn track(folder: &str, artist: &str, title: &str, album: &str, ms: u32) -> Track {
    Track {
        path: format!("ms0:/MUSIC/{}/{} - {}.mp3", folder, artist, title),
        folder: folder.into(),
        file: format!("{} - {}.mp3", artist, title),
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        duration_ms: ms,
        size: 1000,
        kind: Kind::Mp3,
        tagged: true,
        cover: None,
    }
}

fn library() -> Library {
    let mut lib = Library::default();
    lib.roots_found.push("ms0:/MUSIC".into());
    let data = [
        ("Кино/Группа крови", "Кино", "Группа крови", "Группа крови", 286_000),
        ("Кино/Группа крови", "Кино", "Закрой за мной дверь, я ухожу", "Группа крови", 255_000),
        ("Кино/Группа крови", "Кино", "Война", "Группа крови", 233_000),
        ("Neon Coast", "Neon Coast", "City Lights", "Afterglow", 201_000),
        ("Neon Coast", "Neon Coast", "Midnight Run", "Afterglow", 245_000),
        ("Neon Coast", "Neon Coast", "Ocean Avenue", "Afterglow", 198_000),
        ("Daft Punk", "Daft Punk", "Something About Us", "Discovery", 232_000),
        ("Daft Punk", "Daft Punk", "Digital Love", "Discovery", 301_000),
        ("Земфира", "Земфира", "Хочешь?", "Прости меня моя любовь", 220_000),
        ("Земфира", "Земфира", "Искала", "Прости меня моя любовь", 248_000),
        ("Сплин", "Сплин", "Выхода нет", "Гранатовый альбом", 236_000),
        ("Сплин", "Сплин", "Моё сердце", "Гранатовый альбом", 270_000),
        ("", "", "track01", "", 0),
        ("Radiohead", "Radiohead", "Paranoid Android (very long title to see the ellipsis)", "OK Computer", 387_000),
    ];
    for (f, a, t, al, ms) in data {
        lib.tracks.push(track(f, a, t, al, ms));
    }
    lib
}

fn save(app: &mut App, font: &mut Font, name: &str, bars: &[f32]) {
    let mut px = vec![0u32; 512 * HEIGHT];
    {
        let mut cv = Canvas::new(&mut px, 512);
        app.draw(&mut cv, font, bars, Some((10, 14)));
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_DIR_SHOTS"));
    std::fs::create_dir_all(dir).unwrap();
    let file = std::fs::File::create(dir.join(name)).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), WIDTH as u32, HEIGHT as u32);
    enc.set_color(png::ColorType::Rgb);
    let mut w = enc.write_header().unwrap();
    let mut data = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let c = px[y * 512 + x];
            data.extend_from_slice(&[(c & 0xFF) as u8, (c >> 8) as u8, (c >> 16) as u8]);
        }
    }
    w.write_image_data(&data).unwrap();
}

fn press(app: &mut App, now: &mut u64, b: u32, st: &Status) -> Vec<app::Command> {
    *now += 50;
    let c = app.update(Input { buttons: b, lx: 128, ly: 128 }, *now, st.clone());
    *now += 50;
    app.update(Input { buttons: 0, lx: 128, ly: 128 }, *now, st.clone());
    c
}

#[test]
fn screens() {
    let mut font = Font::new();
    let mut app = App::new(library());
    let mut now = 1000;
    let st = Status::default();
    save(&mut app, &mut font, "01-start.png", &[0.0; 24]);

    press(&mut app, &mut now, app::DOWN, &st);
    press(&mut app, &mut now, app::DOWN, &st);
    let cmds = press(&mut app, &mut now, app::CROSS, &st);
    assert!(cmds.iter().any(|c| matches!(c, app::Command::Play { .. })), "{cmds:?}");
    let playing =
        Status { playing: true, pos_ms: 83_000, dur_ms: 245_000, rate: 44100, kbps: 320, ..Default::default() };
    press(&mut app, &mut now, app::TRIANGLE, &playing);
    let bars: Vec<f32> = (0..24).map(|i| (i as f32 * 0.7).sin().abs() * 0.8 + 0.1).collect();
    save(&mut app, &mut font, "02-playing.png", &bars);

    press(&mut app, &mut now, app::SELECT, &playing);
    save(&mut app, &mut font, "03-folders.png", &bars);
    press(&mut app, &mut now, app::CROSS, &playing);
    save(&mut app, &mut font, "04-folder-open.png", &bars);

    press(&mut app, &mut now, app::START, &playing);
    press(&mut app, &mut now, app::DOWN, &playing);
    press(&mut app, &mut now, app::DOWN, &playing);
    press(&mut app, &mut now, app::RIGHT, &playing);
    save(&mut app, &mut font, "05-menu.png", &bars);
    press(&mut app, &mut now, app::CIRCLE, &playing);
    press(&mut app, &mut now, app::SELECT, &playing);
    save(&mut app, &mut font, "06-liked-neon.png", &bars);

    let mut empty = App::new(Library::default());
    save(&mut empty, &mut font, "07-empty.png", &[0.0; 24]);
}
