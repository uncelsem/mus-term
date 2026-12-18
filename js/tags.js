// Теги аудиофайлов: название, исполнитель, альбом, длительность и обложка.
// ID3v2 (MP3), Vorbis comment (FLAC, Ogg, Opus) и iTunes (M4A/MP4).

const latin1 = new TextDecoder("latin1");
const utf8 = new TextDecoder("utf-8");
const utf16le = new TextDecoder("utf-16le");
const utf16be = new TextDecoder("utf-16be");
const cp1251 = new TextDecoder("windows-1251");

const ascii = (b, at, n) => latin1.decode(b.subarray(at, at + n));
const be32 = (b, at) => ((b[at] << 24) >>> 0) + (b[at + 1] << 16) + (b[at + 2] << 8) + b[at + 3];
const le32 = (b, at) => b[at] + (b[at + 1] << 8) + (b[at + 2] << 16) + ((b[at + 3] << 24) >>> 0);
const syncsafe = (b, at) => (b[at] << 21) | (b[at + 1] << 14) | (b[at + 2] << 7) | b[at + 3];

async function bytes(file, start, end) {
  return new Uint8Array(await file.slice(start, end).arrayBuffer());
}

/** Название по имени файла: «Исполнитель - Название.mp3». */
export function fromName(name) {
  const base = name.replace(/\.[^.]+$/, "").replace(/_/g, " ").trim();
  const parts = base.split(/\s+[-–—]\s+/);
  if (parts.length >= 2) {
    const artist = parts.shift().replace(/^\d+[.\s-]*/, "").trim();
    return { artist, title: parts.join(" - ").trim() };
  }
  return { artist: "", title: base.replace(/^\d+[.\s-]+/, "").trim() || base };
}

/** Теги без обложки — для списка. */
export async function readTags(file) {
  try {
    const head = await bytes(file, 0, 128 * 1024);
    if (ascii(head, 0, 3) === "ID3") return id3(head, false);
    if (ascii(head, 0, 4) === "fLaC") return flac(head, false);
    if (ascii(head, 4, 4) === "ftyp") return await mp4(file, false);
    if (ascii(head, 0, 4) === "OggS") return ogg(head);
  } catch {
    /* повреждённый файл: остаётся имя */
  }
  return {};
}

/** Обложка из тегов: Blob картинки или null. */
export async function readCover(file) {
  try {
    const head = await bytes(file, 0, 10);
    if (ascii(head, 0, 3) === "ID3") {
      const size = syncsafe(head, 6) + 10;
      return id3(await bytes(file, 0, size), true).cover || null;
    }
    if (ascii(head, 0, 4) === "fLaC") {
      return flac(await bytes(file, 0, Math.min(file.size, 16 * 1024 * 1024)), true).cover || null;
    }
    if (ascii(head, 4, 4) === "ftyp") return (await mp4(file, true)).cover || null;
  } catch {
    /* без обложки */
  }
  return null;
}

// --- ID3v2 ---

function decodeText(enc, data) {
  let text;
  if (enc === 1) {
    if (data[0] === 0xff && data[1] === 0xfe) text = utf16le.decode(data.subarray(2));
    else if (data[0] === 0xfe && data[1] === 0xff) text = utf16be.decode(data.subarray(2));
    else text = utf16le.decode(data);
  } else if (enc === 2) text = utf16be.decode(data);
  else if (enc === 3) text = utf8.decode(data);
  else {
    // «Latin-1» в русских MP3 почти всегда на деле cp1251.
    let high = 0;
    for (const b of data) if (b >= 0xc0) high++;
    text = high > data.length / 4 ? cp1251.decode(data) : latin1.decode(data);
  }
  return text.replace(/\0+$/, "").split("\0")[0].trim();
}

function terminator(data, at, enc) {
  if (enc === 1 || enc === 2) {
    for (let i = at; i + 1 < data.length; i += 2) if (data[i] === 0 && data[i + 1] === 0) return [i, i + 2];
  } else {
    for (let i = at; i < data.length; i++) if (data[i] === 0) return [i, i + 1];
  }
  return [data.length, data.length];
}

function id3(b, wantCover) {
  const version = b[3];
  const flags = b[5];
  const end = Math.min(b.length, syncsafe(b, 6) + 10);
  let at = 10;
  if (flags & 0x40 && version >= 3) at += version === 4 ? syncsafe(b, 10) : be32(b, 10) + 4;
  const tags = {};
  const idLen = version === 2 ? 3 : 4;
  const headLen = version === 2 ? 6 : 10;
  while (at + headLen <= end) {
    const id = ascii(b, at, idLen);
    if (!/^[A-Z0-9]+$/.test(id)) break;
    let size;
    if (version === 2) size = (b[at + 3] << 16) | (b[at + 4] << 8) | b[at + 5];
    else if (version === 4) size = syncsafe(b, at + 4);
    else size = be32(b, at + 4);
    const start = at + headLen;
    if (size <= 0 || start + size > b.length) {
      if (start + size > end) break;
      at = start + Math.max(size, 0);
      continue;
    }
    const data = b.subarray(start, start + size);
    const text = () => decodeText(data[0], data.subarray(1));
    switch (id) {
      case "TIT2": case "TT2": tags.title = text(); break;
      case "TPE1": case "TP1": tags.artist = text(); break;
      case "TPE2": case "TP2": tags.albumArtist = text(); break;
      case "TALB": case "TAL": tags.album = text(); break;
      case "TRCK": case "TRK": tags.track = parseInt(text(), 10) || undefined; break;
      case "TLEN": case "TLE": { const ms = parseInt(text(), 10); if (ms > 0) tags.duration = ms / 1000; break; }
      case "APIC":
        if (wantCover && !tags.cover) {
          const enc = data[0];
          const [mimeEnd] = terminator(data, 1, 0);
          const mime = ascii(data, 1, mimeEnd - 1) || "image/jpeg";
          const [, descEnd] = terminator(data, mimeEnd + 2, enc);
          tags.cover = new Blob([data.slice(descEnd)], { type: mime.includes("/") ? mime : "image/" + mime });
        }
        break;
      case "PIC":
        if (wantCover && !tags.cover) {
          const enc = data[0];
          const format = ascii(data, 1, 3).toLowerCase();
          const [, descEnd] = terminator(data, 5, enc);
          tags.cover = new Blob([data.slice(descEnd)], { type: format === "png" ? "image/png" : "image/jpeg" });
        }
        break;
    }
    at = start + size;
  }
  if (!tags.artist && tags.albumArtist) tags.artist = tags.albumArtist;
  return tags;
}

// --- Vorbis comment (FLAC, Ogg Vorbis, Opus) ---

function vorbisComments(b, at, tags) {
  const vendor = le32(b, at);
  at += 4 + vendor;
  const count = le32(b, at);
  at += 4;
  for (let i = 0; i < count && at + 4 <= b.length; i++) {
    const len = le32(b, at);
    at += 4;
    const entry = utf8.decode(b.subarray(at, at + len));
    at += len;
    const eq = entry.indexOf("=");
    if (eq < 0) continue;
    const key = entry.slice(0, eq).toUpperCase();
    const value = entry.slice(eq + 1).trim();
    if (key === "TITLE") tags.title ??= value;
    else if (key === "ARTIST") tags.artist ??= value;
    else if (key === "ALBUMARTIST") tags.albumArtist ??= value;
    else if (key === "ALBUM") tags.album ??= value;
    else if (key === "TRACKNUMBER") tags.track ??= parseInt(value, 10) || undefined;
  }
  if (!tags.artist && tags.albumArtist) tags.artist = tags.albumArtist;
}

function flac(b, wantCover) {
  const tags = {};
  let at = 4;
  for (;;) {
    if (at + 4 > b.length) break;
    const last = b[at] & 0x80;
    const type = b[at] & 0x7f;
    const len = (b[at + 1] << 16) | (b[at + 2] << 8) | b[at + 3];
    const start = at + 4;
    if (type === 0 && start + 18 <= b.length) {
      const rate = (b[start + 10] << 12) | (b[start + 11] << 4) | (b[start + 12] >> 4);
      const samples = (b[start + 13] & 0x0f) * 2 ** 32 + be32(b, start + 14);
      if (rate > 0 && samples > 0) tags.duration = samples / rate;
      tags.khz = Math.round(rate / 1000);
      tags.channels = ((b[start + 12] >> 1) & 7) + 1;
    } else if (type === 4 && start + len <= b.length) {
      vorbisComments(b, start, tags);
    } else if (type === 6 && wantCover && !tags.cover && start + len <= b.length) {
      let p = start + 4;
      const mimeLen = be32(b, p);
      const mime = ascii(b, p + 4, mimeLen);
      p += 4 + mimeLen;
      p += 4 + be32(b, p);
      p += 16;
      const dataLen = be32(b, p);
      tags.cover = new Blob([b.slice(p + 4, p + 4 + dataLen)], { type: mime || "image/jpeg" });
    }
    if (last) break;
    at = start + len;
  }
  return tags;
}

function ogg(b) {
  const tags = {};
  const text = latin1.decode(b);
  let at = text.indexOf("\x03vorbis");
  if (at >= 0) vorbisComments(b, at + 7, tags);
  else if ((at = text.indexOf("OpusTags")) >= 0) vorbisComments(b, at + 8, tags);
  return tags;
}

// --- MP4 / M4A ---

async function mp4(file, wantCover) {
  // Ищем moov среди атомов верхнего уровня (он бывает и в конце файла).
  let at = 0;
  let moov = null;
  while (at + 8 <= file.size) {
    const head = await bytes(file, at, at + 16);
    let size = be32(head, 0);
    const type = ascii(head, 4, 4);
    let headLen = 8;
    if (size === 1) {
      size = be32(head, 8) * 2 ** 32 + be32(head, 12);
      headLen = 16;
    } else if (size === 0) size = file.size - at;
    if (size < headLen) break;
    if (type === "moov") {
      if (size > 64 * 1024 * 1024) break;
      moov = await bytes(file, at + headLen, at + size);
      break;
    }
    at += size;
  }
  const tags = {};
  if (!moov) return tags;
  const walk = (b, from, to, path) => {
    let p = from;
    while (p + 8 <= to) {
      const size = be32(b, p);
      const type = ascii(b, p + 4, 4);
      if (size < 8 || p + size > to) break;
      const body = p + 8;
      if (type === "mvhd") {
        const v = b[body];
        const scale = be32(b, body + (v === 1 ? 20 : 12));
        const dur = v === 1 ? be32(b, body + 24) * 2 ** 32 + be32(b, body + 28) : be32(b, body + 16);
        if (scale > 0) tags.duration = dur / scale;
      } else if (type === "udta" || type === "ilst" || type === "trak" || type === "mdia") {
        walk(b, body, p + size, type);
      } else if (type === "meta") {
        walk(b, body + 4, p + size, type);
      } else if (path === "ilst") {
        // Внутри — атом data: 8 байт заголовка, 4 типа, 4 языка, потом значение.
        const d = body;
        if (ascii(b, d + 4, 4) !== "data") { p += size; continue; }
        const dataSize = be32(b, d);
        const kind = be32(b, d + 8);
        const value = b.subarray(d + 16, d + dataSize);
        const str = () => utf8.decode(value).trim();
        if (type === "\xa9nam") tags.title = str();
        else if (type === "\xa9ART") tags.artist = str();
        else if (type === "aART") tags.albumArtist = str();
        else if (type === "\xa9alb") tags.album = str();
        else if (type === "trkn" && value.length >= 4) tags.track = (value[2] << 8) | value[3];
        else if (type === "covr" && wantCover && !tags.cover) {
          tags.cover = new Blob([value.slice()], { type: kind === 14 ? "image/png" : "image/jpeg" });
        }
      }
      p += size;
    }
  };
  walk(moov, 0, moov.length, "moov");
  if (!tags.artist && tags.albumArtist) tags.artist = tags.albumArtist;
  return tags;
}
