// Скины Winamp 2 (.wsz): распаковка, детали окна и сборка окна плеера и рамки
// плейлиста по классической раскладке — так же, как в приложении mus-term.

export const WIDTH = 275;
export const HEIGHT = 116;
export const EQ_SHOWN = 87;
export const PL = { top: 20, bottom: 38, left: 12, right: 20 };

const SHEETS = [
  "main", "titlebar", "cbuttons", "numbers", "nums_ex", "text", "posbar", "volume",
  "balance", "playpaus", "monoster", "shufrep", "pledit", "eqmain",
];

/** Файлы zip-архива: имя в нижнем регистре без папок → байты. */
export async function unzip(buffer) {
  const b = new Uint8Array(buffer);
  const view = new DataView(buffer);
  let eocd = -1;
  for (let i = b.length - 22; i >= Math.max(0, b.length - 65557); i--) {
    if (view.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
  }
  if (eocd < 0) throw new Error("это не zip-архив");
  const count = view.getUint16(eocd + 10, true);
  let at = view.getUint32(eocd + 16, true);
  const files = new Map();
  const decoder = new TextDecoder("latin1");
  for (let n = 0; n < count && view.getUint32(at, true) === 0x02014b50; n++) {
    const method = view.getUint16(at + 10, true);
    const compSize = view.getUint32(at + 20, true);
    const nameLen = view.getUint16(at + 28, true);
    const extraLen = view.getUint16(at + 30, true);
    const commentLen = view.getUint16(at + 32, true);
    const local = view.getUint32(at + 42, true);
    const name = decoder.decode(b.subarray(at + 46, at + 46 + nameLen));
    at += 46 + nameLen + extraLen + commentLen;
    const base = name.split(/[\\/]/).pop().toLowerCase();
    if (!base || files.has(base)) continue;
    const dataAt = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true);
    const raw = b.subarray(dataAt, dataAt + compSize);
    if (method === 0) files.set(base, raw.slice());
    else if (method === 8) {
      try {
        const stream = new Blob([raw]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
        files.set(base, new Uint8Array(await new Response(stream).arrayBuffer()));
      } catch {
        /* файл не распаковался: без него */
      }
    }
  }
  return files;
}

function parseColor(text) {
  const m = /#?([0-9a-f]{6})/i.exec(text || "");
  return m ? "#" + m[1].toLowerCase() : null;
}

/** Загружает скин из байтов .wsz. */
export async function loadSkin(buffer, name) {
  const files = await unzip(buffer);
  const sheets = {};
  await Promise.all(SHEETS.map(async (sheet) => {
    const data = files.get(sheet + ".bmp");
    if (!data) return;
    try {
      sheets[sheet] = await createImageBitmap(new Blob([data], { type: "image/bmp" }));
    } catch {
      /* картинка не читается */
    }
  }));
  if (!sheets.main) throw new Error("в архиве нет main.bmp — это не скин Winamp");
  const vis = [];
  const viscolor = files.get("viscolor.txt");
  if (viscolor) {
    for (const line of new TextDecoder("latin1").decode(viscolor).split(/\r?\n/)) {
      const m = /^\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/.exec(line);
      if (m) vis.push(`rgb(${m[1]},${m[2]},${m[3]})`);
    }
  }
  const colors = { normal: "#00ff00", current: "#ffffff", normalBg: "#000000", selectedBg: "#0000ff", font: "" };
  const pledit = files.get("pledit.txt");
  if (pledit) {
    for (const line of new TextDecoder("latin1").decode(pledit).split(/\r?\n/)) {
      const eq = line.indexOf("=");
      if (eq < 0) continue;
      const key = line.slice(0, eq).trim().toLowerCase();
      const value = line.slice(eq + 1).trim();
      if (key === "normal") colors.normal = parseColor(value) || colors.normal;
      else if (key === "current") colors.current = parseColor(value) || colors.current;
      else if (key === "normalbg") colors.normalBg = parseColor(value) || colors.normalBg;
      else if (key === "selectedbg") colors.selectedBg = parseColor(value) || colors.selectedBg;
      else if (key === "font") colors.font = value;
    }
  }
  return { name, sheets, vis, colors };
}

function draw(ctx, skin, sheet, sx, sy, w, h, dx, dy) {
  const image = skin.sheets[sheet];
  if (!image) return;
  // Части листа за его краем пропускаем: у старых скинов листы бывают короче.
  const cw = Math.min(w, image.width - sx);
  const ch = Math.min(h, image.height - sy);
  if (cw <= 0 || ch <= 0) return;
  ctx.drawImage(image, sx, sy, cw, ch, dx, dy, cw, ch);
}

const CYRILLIC = {
  а: "a", б: "b", в: "v", г: "g", д: "d", е: "e", ё: "e", ж: "zh", з: "z", и: "i", й: "y",
  к: "k", л: "l", м: "m", н: "n", о: "o", п: "p", р: "r", с: "s", т: "t", у: "u", ф: "f",
  х: "h", ц: "c", ч: "ch", ш: "sh", щ: "sch", ъ: "", ы: "y", ь: "", э: "e", ю: "yu", я: "ya",
  і: "i", ї: "yi", є: "ye", ґ: "g",
};

/** Кириллица и прочее, чего нет в шрифте Winamp, — латиницей. */
export function transliterate(text) {
  let out = "";
  for (const c of text) {
    const lower = c.toLowerCase();
    if (lower in CYRILLIC) out += CYRILLIC[lower];
    else out += c.charCodeAt(0) < 128 ? c : " ";
  }
  return out;
}

function glyph(c) {
  c = c.toLowerCase();
  if (c >= "a" && c <= "z") return [c.charCodeAt(0) - 97, 0];
  if (c >= "0" && c <= "9") return [c.charCodeAt(0) - 48, 1];
  const map = {
    '"': [26, 0], "@": [27, 0], ".": [11, 1], ":": [12, 1], "(": [13, 1], "<": [13, 1],
    "{": [13, 1], ")": [14, 1], ">": [14, 1], "}": [14, 1], "-": [15, 1], "~": [15, 1],
    "'": [16, 1], "`": [16, 1], "!": [17, 1], _: [18, 1], "+": [19, 1], "\\": [20, 1],
    "/": [21, 1], "|": [21, 1], "[": [22, 1], "]": [23, 1], "^": [24, 1], "&": [25, 1],
    "%": [26, 1], ",": [27, 1], ";": [27, 1], "=": [28, 1], $: [29, 1], "#": [30, 1],
    "?": [3, 2], "*": [4, 2],
  };
  return map[c] || [30, 0];
}

export function drawText(ctx, skin, text, x, y, chars) {
  const list = [...text];
  for (let i = 0; i < chars; i++) {
    const [col, row] = glyph(list[i] ?? " ");
    draw(ctx, skin, "text", col * 5, row * 6, 5, 6, x + i * 5, y);
  }
}

/** Окно плеера 275×116 по состоянию `s`. */
export function composeMain(ctx, skin, s) {
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = "#000";
  ctx.fillRect(0, 0, WIDTH, HEIGHT);
  draw(ctx, skin, "main", 0, 0, WIDTH, HEIGHT, 0, 0);
  draw(ctx, skin, "titlebar", 27, 0, WIDTH, 14, 0, 0);
  const indicator = s.transport === "playing" ? 0 : s.transport === "paused" ? 9 : 18;
  draw(ctx, skin, "playpaus", indicator, 0, 9, 9, 26, 28);
  if (s.transport !== "stopped") {
    const sheet = skin.sheets.numbers ? "numbers" : "nums_ex";
    const minutes = Math.min(99, Math.floor(s.seconds / 60));
    const seconds = Math.floor(s.seconds) % 60;
    [[Math.floor(minutes / 10), 48], [minutes % 10, 60], [Math.floor(seconds / 10), 78], [seconds % 10, 90]]
      .forEach(([digit, x]) => draw(ctx, skin, sheet, digit * 9, 0, 9, 13, x, 26));
  }
  let title = transliterate(s.title);
  if ([...title].length > 31) {
    const padded = [...`${title}  ***  `];
    const shift = s.scroll % padded.length;
    title = padded.concat(padded).slice(shift, shift + 31).join("");
  }
  drawText(ctx, skin, title, 111, 27, 31);
  if (s.kbps) drawText(ctx, skin, String(Math.min(999, s.kbps)).padStart(3), 111, 43, 3);
  if (s.khz) drawText(ctx, skin, String(Math.min(99, s.khz)).padStart(2), 156, 43, 2);
  const [stereoRow, monoRow] = s.stereo === true ? [0, 12] : s.stereo === false ? [12, 0] : [12, 12];
  draw(ctx, skin, "monoster", 0, stereoRow, 29, 12, 239, 41);
  draw(ctx, skin, "monoster", 29, monoRow, 27, 12, 212, 41);
  // Спектр цветами viscolor.txt.
  const peak = skin.vis[23] || "#fff";
  s.bars.forEach((height, bar) => {
    const x0 = 24 + bar * 4;
    height = Math.min(16, height);
    for (let level = 0; level < height; level++) {
      const row = 15 - level;
      ctx.fillStyle = skin.vis[2 + row] || "#0f0";
      ctx.fillRect(x0, 43 + row, 3, 1);
    }
    if (height > 0 && height < 16) {
      ctx.fillStyle = peak;
      ctx.fillRect(x0, 43 + 15 - height, 3, 1);
    }
  });
  const volume = Math.max(0, Math.min(1000, s.volume));
  draw(ctx, skin, "volume", 0, Math.round((volume * 27) / 1000) * 15, 68, 13, 107, 57);
  if (skin.sheets.volume && skin.sheets.volume.height >= 433) {
    draw(ctx, skin, "volume", 15, 422, 14, 11, 107 + Math.floor((volume * 54) / 1000), 58);
  }
  draw(ctx, skin, "balance", 9, 0, 38, 13, 177, 57);
  if (skin.sheets.balance && skin.sheets.balance.height >= 433) {
    draw(ctx, skin, "balance", 15, 422, 14, 11, 189, 58);
  }
  draw(ctx, skin, "posbar", 0, 0, 248, 10, 16, 72);
  if (s.position != null) {
    draw(ctx, skin, "posbar", 248, 0, 29, 10, 16 + Math.floor((Math.min(1000, s.position) * 219) / 1000), 72);
  }
  for (const [sx, w, h, dx, dy] of [
    [0, 23, 18, 16, 88], [23, 23, 18, 39, 88], [46, 23, 18, 62, 88],
    [69, 23, 18, 85, 88], [92, 22, 18, 108, 88], [114, 22, 16, 136, 89],
  ]) draw(ctx, skin, "cbuttons", sx, 0, w, h, dx, dy);
  draw(ctx, skin, "shufrep", 28, s.shuffle ? 30 : 0, 47, 15, 164, 89);
  draw(ctx, skin, "shufrep", 0, s.repeat ? 30 : 0, 28, 15, 210, 89);
  draw(ctx, skin, "shufrep", 0, 61, 23, 12, 219, 58);
  draw(ctx, skin, "shufrep", 23, 61, 23, 12, 242, 58);
}

/** Кнопки окна плеера: [x, y, w, h, действие]. */
export const MAIN_BUTTONS = [
  [16, 72, 248, 10, "seek"],
  [107, 57, 68, 13, "volume"],
  [16, 88, 23, 18, "prev"],
  [39, 88, 23, 18, "play"],
  [62, 88, 23, 18, "pause"],
  [85, 88, 23, 18, "stop"],
  [108, 88, 22, 18, "next"],
  [136, 89, 22, 16, "open"],
  [164, 89, 47, 15, "shuffle"],
  [210, 89, 28, 15, "repeat"],
  [264, 3, 9, 9, "close"],
];

/** Продолжение картинки скина под окном плеера (верх eqmain.bmp). */
export function composeBackdrop(ctx, skin) {
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = skin.colors.normalBg;
  ctx.fillRect(0, 0, WIDTH, EQ_SHOWN);
  draw(ctx, skin, "eqmain", 0, 0, WIDTH, EQ_SHOWN, 0, 0);
}

/** Рамка плейлиста размером w×h пикселей скина. */
export function composePlaylist(ctx, skin, w, h, look) {
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = skin.colors.normalBg;
  ctx.fillRect(0, 0, w, h);
  const put = (sx, sy, sw, sh, dx, dy) => draw(ctx, skin, "pledit", sx, sy, sw, sh, dx, dy);
  for (let y = PL.top; y < h - PL.bottom; y += 29) {
    put(0, 42, PL.left, 29, 0, y);
    put(31, 42, PL.right, 29, w - PL.right, y);
  }
  for (let x = 25; x < w - 25; x += 25) put(127, 0, 25, PL.top, x, 0);
  if (w >= 150) put(26, 0, 100, PL.top, Math.floor((w - 100) / 2), 0);
  put(0, 0, 25, PL.top, 0, 0);
  put(153, 0, 25, PL.top, w - 25, 0);
  const base = h - PL.bottom;
  for (let x = 0; x < w; x += 25) put(179, 0, 25, PL.bottom, x, base);
  if (w >= 125 + 150 + 75) put(205, 0, 75, PL.bottom, w - 150 - 75, base);
  put(0, 72, 125, PL.bottom, 0, base);
  put(126, 72, 150, PL.bottom, Math.max(0, w - 150), base);
  drawText(ctx, skin, look.time, Math.max(0, w - 150) + 7, base + 10, Math.min(17, look.time.length));
  const track = Math.max(0, h - PL.top - PL.bottom - 18);
  put(52, 53, 8, 18, w - 15, PL.top + Math.floor((track * look.scroll) / 1000));
}

/** Кнопки низа плейлиста для окна w×h. */
export function playlistButtons(w, h) {
  const base = h - PL.bottom;
  const right = Math.max(0, w - 150);
  return [
    [13, base + 7, 24, 18, "open"],
    [42, base + 7, 24, 18, "files"],
    [71, base + 7, 24, 18, "search"],
    [100, base + 7, 24, 18, "sort"],
    [right + 105, base + 7, 24, 18, "help"],
    [right + 6, base + 22, 8, 8, "prev"],
    [right + 14, base + 22, 8, 8, "play"],
    [right + 22, base + 22, 8, 8, "pause"],
    [right + 30, base + 22, 8, 8, "stop"],
    [right + 38, base + 22, 8, 8, "next"],
  ];
}
