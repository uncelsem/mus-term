// mus-term в браузере: своя музыка из папки, интернет-радио и скины Winamp.
// Ничего не устанавливается и не загружается на сервер: файлы играют прямо с диска.

import { readTags, readCover, fromName } from "./tags.js";
import * as wa from "./skin.js";
import * as radio from "./radio.js";
import * as store from "./store.js";

const $ = (id) => document.getElementById(id);
const AUDIO_EXT = /\.(mp3|flac|ogg|oga|opus|m4a|mp4|aac|wav|webm|weba|aif|aiff|caf)$/i;

// --- Состояние ---

const saved = store.loadSettings();
const state = {
  tab: saved.tab || "local",
  tracks: [],
  stations: [],
  radioView: "top",
  favorites: store.loadJSON("mt.favorites", []),
  likes: new Set(store.loadJSON("mt.likes", [])),
  query: "",
  sort: saved.sort || "artist",
  sortDir: saved.sortDir || 1,
  sel: 0,
  view: [],
  current: null, // { kind: "local", track } | { kind: "radio", station }
  context: [],
  history: [],
  volume: saved.volume ?? 0.85,
  shuffle: !!saved.shuffle,
  repeat: saved.repeat || "off",
  theme: saved.theme || "terminal",
  skin: null,
  folder: null,
};

const local = $("audio-local");
const live = $("audio-radio");
let coverUrl = null;
let objectUrl = null;

function persist() {
  store.saveSettings({
    tab: state.tab, sort: state.sort, sortDir: state.sortDir, volume: state.volume,
    shuffle: state.shuffle, repeat: state.repeat, theme: state.theme,
  });
}

let statusTimer = 0;
function status(text, ms = 5000) {
  $("status").textContent = text ? "! " + text : "";
  clearTimeout(statusTimer);
  if (text && ms) statusTimer = setTimeout(() => ($("status").textContent = ""), ms);
}

const clock = (s) => {
  if (!isFinite(s) || s < 0) return "0:00";
  s = Math.floor(s);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
};
const likeKey = (t) => `${t.artist}|${t.title}`.toLowerCase();

// --- Темы ---

const THEMES = {
  terminal: { name: "Терминал", bg: "#1c1b22", fg: "#d8d6e0", dim: "#6f6c7b", accent: "#4fc1c9", sel: "#3a3846", selFg: "#ffffff", line: "#34323f" },
  neon: { name: "Неон", bg: "#0d0221", fg: "#e9e2ff", dim: "#7a6aa0", accent: "#ff2a6d", sel: "#2a1458", selFg: "#ffffff", line: "#2a1458" },
  matrix: { name: "Матрица", bg: "#020a02", fg: "#86ff86", dim: "#2e7d32", accent: "#39ff14", sel: "#0f3a0f", selFg: "#d9ffd9", line: "#0f3a0f" },
  amber: { name: "Янтарь", bg: "#140d00", fg: "#ffcf73", dim: "#8a6a2a", accent: "#ffb000", sel: "#3a2700", selFg: "#fff1d0", line: "#3a2700" },
  light: { name: "Светлая", bg: "#f4f2ec", fg: "#2b2a33", dim: "#8a8794", accent: "#c2185b", sel: "#e0dccf", selFg: "#000000", line: "#dcd8cc" },
};

function applyColors(c) {
  const root = document.documentElement.style;
  root.setProperty("--bg", c.bg);
  root.setProperty("--fg", c.fg);
  root.setProperty("--dim", c.dim);
  root.setProperty("--accent", c.accent);
  root.setProperty("--sel", c.sel);
  root.setProperty("--sel-fg", c.selFg);
  root.setProperty("--line", c.line);
  root.setProperty("--current", c.current || c.accent);
  document.querySelector('meta[name="theme-color"]').content = c.bg;
}

function setTheme(name) {
  if (name === "winamp" && !state.skin) name = "terminal";
  state.theme = name;
  persist();
  if (name === "winamp") {
    const c = state.skin.colors;
    applyColors({ bg: c.normalBg, fg: c.normal, dim: mixHex(c.normal, c.normalBg, 0.55), accent: c.current, sel: c.selectedBg, selFg: c.normal, line: mixHex(c.normal, c.normalBg, 0.35), current: c.current });
    enterWinamp();
  } else {
    applyColors(THEMES[name] || THEMES.terminal);
    leaveWinamp();
  }
  renderSkinList();
  drawCover();
}

function mixHex(a, b, t) {
  const p = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const [x, y] = [p(a), p(b)];
  return "#" + x.map((v, i) => Math.round(v * t + y[i] * (1 - t)).toString(16).padStart(2, "0")).join("");
}

function themeOrder() {
  return [...Object.keys(THEMES), ...(state.skin ? ["winamp"] : [])];
}

function nextTheme() {
  const order = themeOrder();
  setTheme(order[(order.indexOf(state.theme) + 1) % order.length]);
  status("Скин: " + (state.theme === "winamp" ? "Winamp: " + state.skin.name : THEMES[state.theme].name), 2500);
}

function renderSkinList() {
  const list = $("skin-list");
  list.replaceChildren();
  for (const key of themeOrder()) {
    const b = document.createElement("button");
    b.textContent = key === "winamp" ? "Winamp: " + state.skin.name : THEMES[key].name;
    b.classList.toggle("on", key === state.theme);
    b.onclick = () => setTheme(key);
    list.append(b);
  }
}

async function importSkin(file) {
  try {
    const bytes = await file.arrayBuffer();
    const name = file.name.replace(/\.(wsz|zip)$/i, "");
    state.skin = await wa.loadSkin(bytes, name);
    await store.idbSet("skin", { name, bytes });
    setTheme("winamp");
    status(`Скин «Winamp: ${name}» загружен и включён`);
  } catch (e) {
    status("Скин не загрузился: " + e.message);
  }
}

// --- Библиотека ---

function addFiles(files) {
  const audio = [...files].filter((f) => AUDIO_EXT.test(f.name));
  const skins = [...files].filter((f) => /\.wsz$/i.test(f.name));
  if (skins.length) importSkin(skins[0]);
  if (!audio.length) {
    if (!skins.length) status("Аудиофайлов не нашлось");
    return;
  }
  const known = new Set(state.tracks.map((t) => t.path));
  let added = 0;
  for (const file of audio) {
    const path = file.webkitRelativePath || file._path || file.name;
    if (known.has(path)) continue;
    const guess = fromName(file.name);
    state.tracks.push({
      id: state.tracks.length + 1,
      file,
      path,
      name: file.name,
      title: guess.title,
      artist: guess.artist,
      album: "",
      track: undefined,
      duration: undefined,
      ext: file.name.split(".").pop().toUpperCase(),
    });
    added++;
  }
  status(`Добавлено треков: ${added}`);
  if (state.tab !== "local") setTab("local");
  refresh();
  scanTags();
}

let scanning = false;
async function scanTags() {
  if (scanning) return;
  scanning = true;
  let changed = 0;
  let last = performance.now();
  for (const t of state.tracks) {
    if (t.tagged) continue;
    t.tagged = true;
    const tags = await readTags(t.file);
    if (tags.title) t.title = tags.title;
    if (tags.artist) t.artist = tags.artist;
    if (tags.album) t.album = tags.album;
    if (tags.track) t.track = tags.track;
    if (tags.duration) t.duration = tags.duration;
    if (tags.khz) t.khz = tags.khz;
    if (tags.channels) t.channels = tags.channels;
    changed++;
    if (performance.now() - last > 400) {
      refresh(true);
      last = performance.now();
      await new Promise((r) => setTimeout(r, 0));
    }
  }
  scanning = false;
  if (changed) refresh(true);
}

async function collectHandle(dir, prefix, out) {
  for await (const entry of dir.values()) {
    if (entry.kind === "directory") await collectHandle(entry, prefix + entry.name + "/", out);
    else if (AUDIO_EXT.test(entry.name)) {
      const file = await entry.getFile();
      file._path = prefix + entry.name;
      out.push(file);
    }
  }
}

async function loadFolder(handle) {
  state.folder = handle;
  status(`Читаю папку «${handle.name}»…`, 0);
  const files = [];
  try {
    await collectHandle(handle, handle.name + "/", files);
  } catch (e) {
    status("Папка не читается: " + e.message);
    return;
  }
  addFiles(files);
}

async function openFolder() {
  if (window.showDirectoryPicker) {
    try {
      const handle = await window.showDirectoryPicker({ id: "music", mode: "read" });
      await store.idbSet("folder", handle);
      await loadFolder(handle);
    } catch (e) {
      if (e.name !== "AbortError") $("dir-input").click();
    }
  } else {
    $("dir-input").click();
  }
}

async function restoreFolder() {
  const handle = await store.idbGet("folder").catch(() => null);
  if (!handle || !handle.queryPermission) return;
  state.folder = handle;
  if ((await handle.queryPermission({ mode: "read" })) === "granted") loadFolder(handle);
  else renderActions();
}

async function reopenFolder() {
  const handle = state.folder;
  if (!handle) return openFolder();
  if ((await handle.requestPermission({ mode: "read" })) === "granted") loadFolder(handle);
}

// --- Список ---

const SORTS = {
  artist: { label: "артист", key: (t) => [t.artist.toLowerCase(), t.album.toLowerCase(), t.track || 0, t.title.toLowerCase()] },
  album: { label: "альбом", key: (t) => [t.album.toLowerCase(), t.track || 0, t.title.toLowerCase()] },
  title: { label: "название", key: (t) => [t.title.toLowerCase()] },
  added: { label: "добавлено", key: (t) => [t.id] },
};

function compareKeys(a, b) {
  for (let i = 0; i < a.length; i++) {
    if (a[i] < b[i]) return -1;
    if (a[i] > b[i]) return 1;
  }
  return 0;
}

function computeView() {
  const q = state.query.trim().toLowerCase();
  if (state.tab === "radio") {
    const list = state.radioView === "fav" ? state.favorites : state.stations;
    return q && state.radioView === "fav"
      ? list.filter((s) => `${s.name} ${s.tags} ${s.country}`.toLowerCase().includes(q))
      : list;
  }
  let list = state.tab === "liked" ? state.tracks.filter((t) => state.likes.has(likeKey(t))) : state.tracks;
  if (q) list = list.filter((t) => `${t.artist} ${t.title} ${t.album} ${t.name}`.toLowerCase().includes(q));
  const sort = SORTS[state.sort];
  const keyed = list.map((t) => [sort.key(t), t]);
  keyed.sort((a, b) => compareKeys(a[0], b[0]) * state.sortDir);
  return keyed.map((k) => k[1]);
}

let rowHeight = 22;
function measureRow() {
  const probe = document.createElement("div");
  probe.className = "row";
  probe.style.visibility = "hidden";
  probe.textContent = "x";
  $("list").append(probe);
  rowHeight = probe.getBoundingClientRect().height || 22;
  probe.remove();
}

function refresh(keepScroll) {
  const current = state.view[state.sel];
  state.view = computeView();
  if (keepScroll && current) {
    const i = state.view.indexOf(current);
    if (i >= 0) state.sel = i;
  }
  state.sel = Math.max(0, Math.min(state.sel, state.view.length - 1));
  $("list-spacer").style.height = state.view.length * rowHeight + "px";
  $("sort-btn").hidden = state.tab === "radio";
  $("sort-btn").textContent = `сорт: ${SORTS[state.sort].label} ${state.sortDir > 0 ? "↑" : "↓"}`;
  $("search").placeholder = state.tab === "radio" ? "/ поиск станций (название, жанр, страна)…" : "/ поиск в списке...";
  renderActions();
  renderEmpty();
  renderRows();
  renderMiniTabs();
}

function renderActions() {
  const box = $("actions");
  box.replaceChildren();
  const button = (text, fn, on) => {
    const b = document.createElement("button");
    b.textContent = text;
    b.onclick = fn;
    if (on !== undefined) b.className = "chip" + (on ? " on" : "");
    box.append(b);
    return b;
  };
  if (state.tab === "local") {
    if (state.folder && !state.tracks.length) button(`↻ открыть «${state.folder.name}» снова`, reopenFolder);
    button("+ папка", openFolder);
    button("+ файлы", () => $("file-input").click());
    if (state.tracks.length) {
      const info = document.createElement("span");
      info.textContent = `${state.tracks.length} треков`;
      box.append(info);
    }
  } else if (state.tab === "radio") {
    button("популярные", () => { state.radioView = "top"; state.query = ""; $("search").value = ""; loadStations(); }, state.radioView === "top");
    button(`★ избранные (${state.favorites.length})`, () => { state.radioView = "fav"; refresh(); }, state.radioView === "fav");
    if (state.radioView === "search") button("результаты поиска", () => {}, true);
  }
}

function renderEmpty() {
  const empty = $("empty");
  empty.replaceChildren();
  if (state.view.length) return;
  if (state.tab === "local" && !state.tracks.length) {
    empty.append("Здесь будет твоя музыка.\n\nОткрой папку с музыкой (");
    const b = document.createElement("button");
    b.textContent = "o";
    b.onclick = openFolder;
    empty.append(b, ") или перетащи файлы и папки в окно.\nФайлы остаются на компьютере: браузер играет их прямо с диска.");
  } else if (state.tab === "liked") {
    empty.textContent = state.likes.size
      ? "Любимые треки появятся, когда откроешь папку с ними."
      : "Здесь будут любимые треки.\nНажми l или ♡ у играющего трека.";
  } else if (state.tab === "radio") {
    empty.textContent = state.radioView === "fav"
      ? "Избранных станций пока нет.\nВыбери станцию и нажми l или ★."
      : radio.loading() ? "Загружаю станции…" : "Ничего не нашлось.";
  } else {
    empty.textContent = "Ничего не нашлось.";
  }
}

const pool = [];

// --- Сенсорный экран ---
// Режим включается от первого касания пальцем и выключается от мыши:
// на ноутбуке с тачскрином работает и то и другое.
let touchMode = false;
function setTouch(on) {
  if (on === touchMode) return;
  touchMode = on;
  document.body.classList.toggle("touch", on);
  measureRow();
  refresh(true);
}
window.addEventListener("pointerdown", (e) => {
  if (e.pointerType === "touch" || e.pointerType === "pen") setTouch(true);
  else if (e.pointerType === "mouse") setTouch(false);
}, { capture: true, passive: true });

/** Свайп и касание: fn получает dx, dy и признак простого касания. */
function gesture(el, handlers) {
  let start = null;
  el.addEventListener("pointerdown", (e) => {
    if (e.pointerType === "mouse" && e.button !== 0) return;
    start = { x: e.clientX, y: e.clientY, t: performance.now(), id: e.pointerId };
    handlers.down?.(e);
  });
  el.addEventListener("pointermove", (e) => {
    if (!start || e.pointerId !== start.id) return;
    handlers.move?.(e.clientX - start.x, e.clientY - start.y, e);
  });
  const end = (e, cancel) => {
    if (!start || e.pointerId !== start.id) return;
    const dx = e.clientX - start.x;
    const dy = e.clientY - start.y;
    const quick = performance.now() - start.t < 600;
    start = null;
    if (cancel) return handlers.cancel?.();
    const ax = Math.abs(dx), ay = Math.abs(dy);
    if (ax < 10 && ay < 10) handlers.tap?.(e);
    else if (ax > 50 && ax > ay * 1.5 && quick) handlers.swipeX?.(dx);
    else if (ay > 60 && ay > ax * 1.5) handlers.swipeY?.(dy);
    handlers.up?.(dx, dy);
  };
  el.addEventListener("pointerup", (e) => end(e, false));
  el.addEventListener("pointercancel", (e) => end(e, true));
}

/** Строка списка: касание включает, долгое касание ставит ♥ (★ для станции). */
function rowPointer(row) {
  let timer = 0;
  let held = false;
  let start = null;
  row.addEventListener("pointerdown", (e) => {
    if (e.pointerType === "mouse") return;
    held = false;
    start = { x: e.clientX, y: e.clientY };
    clearTimeout(timer);
    timer = setTimeout(() => {
      held = true;
      row.classList.add("held");
      navigator.vibrate?.(25);
      likeItem(state.view[+row.dataset.index]);
      setTimeout(() => row.classList.remove("held"), 250);
    }, 550);
  });
  const cancel = () => clearTimeout(timer);
  row.addEventListener("pointermove", (e) => {
    if (start && Math.hypot(e.clientX - start.x, e.clientY - start.y) > 8) cancel();
  });
  row.addEventListener("pointerup", cancel);
  row.addEventListener("pointercancel", cancel);
  row.addEventListener("contextmenu", (e) => { if (touchMode) e.preventDefault(); });
  row.addEventListener("click", (e) => {
    const i = +row.dataset.index;
    if (held) { held = false; return; }
    if (e.target.classList.contains("heart") && touchMode) return likeItem(state.view[i]);
    // Пальцем трек включается одним касанием, мышью — двойным щелчком.
    if (touchMode) activate(i);
    else select(i);
  });
}

function likeItem(item) {
  if (!item) return;
  if (state.tab === "radio") return toggleFavorite(item);
  toggleLikeTrack(item);
}
function renderRows() {
  const list = $("list");
  const top = list.scrollTop;
  const first = Math.max(0, Math.floor(top / rowHeight) - 5);
  const last = Math.min(state.view.length, Math.ceil((top + list.clientHeight) / rowHeight) + 5);
  let used = 0;
  for (let i = first; i < last; i++) {
    let row = pool[used];
    if (!row) {
      row = document.createElement("div");
      row.className = "row";
      row.innerHTML = '<span class="mark"></span><span class="main"></span><span class="info"></span><span class="heart"></span>';
      rowPointer(row);
      row.addEventListener("dblclick", () => activate(+row.dataset.index));
      pool.push(row);
      list.append(row);
    }
    used++;
    fillRow(row, state.view[i], i);
  }
  for (let i = used; i < pool.length; i++) pool[i].hidden = true;
}

function fillRow(row, item, i) {
  row.hidden = false;
  row.dataset.index = i;
  row.style.top = i * rowHeight + "px";
  const [mark, main, info, heart] = row.children;
  const playing = state.current && (state.current.track === item || state.current.station === item);
  row.classList.toggle("sel", i === state.sel);
  row.classList.toggle("playing", !!playing);
  mark.textContent = playing ? (isPaused() ? "‖" : "▶") : i === state.sel ? ">" : "";
  if (state.tab === "radio") {
    main.textContent = item.name;
    info.textContent = [item.country, item.codec, item.bitrate ? item.bitrate + "k" : ""].filter(Boolean).join("  ");
    const fav = state.favorites.some((f) => f.id === item.id);
    heart.textContent = fav ? "★" : touchMode ? "☆" : "";
    heart.classList.toggle("can", !fav);
    row.classList.toggle("off", !item.https);
  } else {
    main.textContent = item.artist ? `${item.artist} — ${item.title}` : item.title;
    info.textContent = `${item.ext}  ${item.duration ? clock(item.duration) : "    "}`;
    const liked = state.likes.has(likeKey(item));
    heart.textContent = liked ? "♥" : touchMode ? "♡" : "";
    heart.classList.toggle("can", !liked);
    row.classList.remove("off");
  }
}

function select(i, scroll) {
  state.sel = Math.max(0, Math.min(i, state.view.length - 1));
  if (scroll) {
    const list = $("list");
    const y = state.sel * rowHeight;
    if (y < list.scrollTop) list.scrollTop = y;
    else if (y + rowHeight > list.scrollTop + list.clientHeight) list.scrollTop = y + rowHeight - list.clientHeight;
  }
  renderRows();
}

function activate(i) {
  const item = state.view[i];
  if (!item) return;
  state.sel = i;
  state.context = state.view.slice();
  if (state.tab === "radio") playStation(item);
  else playTrack(item);
}

function setTab(tab) {
  state.tab = tab;
  state.sel = 0;
  state.query = "";
  $("search").value = "";
  $("list").scrollTop = 0;
  document.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.tab === tab));
  persist();
  if (tab === "radio" && !state.stations.length && state.radioView !== "fav") loadStations();
  refresh();
}

function renderMiniTabs() {
  const box = document.querySelector(".tabs-mini");
  if (!box) return;
  box.querySelectorAll("button").forEach((b) => b.classList.toggle("active", b.dataset.tab === state.tab));
}

// --- Радио ---

async function loadStations(query) {
  state.radioView = query ? "search" : state.radioView === "fav" ? "fav" : "top";
  refresh();
  try {
    state.stations = query ? await radio.search(query) : await radio.top();
    state.sel = 0;
    $("list").scrollTop = 0;
  } catch {
    status("Каталог радиостанций сейчас недоступен");
  }
  refresh();
}

function toggleFavorite(station) {
  const i = state.favorites.findIndex((f) => f.id === station.id);
  if (i >= 0) state.favorites.splice(i, 1);
  else state.favorites.push(station);
  store.saveJSON("mt.favorites", state.favorites);
  status(i >= 0 ? `«${station.name}» убрана из избранного` : `★ «${station.name}» в избранном`, 2500);
  refresh(true);
  updateNow();
}

// --- Воспроизведение ---

let audioCtx = null;
let analyser = null;
function ensureAnalyser() {
  if (audioCtx || !window.AudioContext) return;
  try {
    audioCtx = new AudioContext();
    analyser = audioCtx.createAnalyser();
    analyser.fftSize = 2048;
    analyser.smoothingTimeConstant = 0.72;
    audioCtx.createMediaElementSource(local).connect(analyser);
    analyser.connect(audioCtx.destination);
  } catch {
    analyser = null;
  }
}

function isPaused() {
  if (!state.current) return true;
  return (state.current.kind === "radio" ? live : local).paused;
}

async function playTrack(track) {
  live.pause();
  live.removeAttribute("src");
  ensureAnalyser();
  audioCtx?.resume();
  if (objectUrl) URL.revokeObjectURL(objectUrl);
  objectUrl = URL.createObjectURL(track.file);
  local.src = objectUrl;
  local.volume = state.volume;
  if (state.current?.track) state.history.push(state.current.track);
  state.current = { kind: "local", track };
  try {
    await local.play();
  } catch (e) {
    if (e.name !== "AbortError") status(`Браузер не может играть ${track.ext}: ${track.name}`);
  }
  updateNow();
  loadCover(track);
  renderRows();
}

function playStation(station) {
  local.pause();
  state.current = { kind: "radio", station };
  const url = station.https ? station.url : station.url.replace(/^http:/, "https:");
  live.src = url;
  live.volume = state.volume;
  live.play().catch(() => status(`«${station.name}» не открывается в браузере (нужен https)`));
  setCover(null, station.favicon);
  updateNow();
  renderRows();
}

function togglePlay() {
  if (!state.current) {
    if (state.view.length) activate(state.sel);
    return;
  }
  const el = state.current.kind === "radio" ? live : local;
  if (el.paused) {
    audioCtx?.resume();
    el.play().catch(() => {});
  } else el.pause();
}

function stop() {
  const el = state.current?.kind === "radio" ? live : local;
  el.pause();
  if (state.current?.kind !== "radio") local.currentTime = 0;
}

function step(dir) {
  const cur = state.current;
  if (!cur) return activate(state.sel);
  const list = state.context.length ? state.context : state.view;
  const item = cur.track || cur.station;
  if (dir < 0 && cur.kind === "local" && local.currentTime > 4) {
    local.currentTime = 0;
    return;
  }
  let next;
  if (state.shuffle && list.length > 1) {
    do next = list[Math.floor(Math.random() * list.length)];
    while (next === item);
  } else {
    const i = list.indexOf(item);
    let j = i + dir;
    if (j >= list.length || j < 0) {
      if (state.repeat === "all" || dir < 0) j = (j + list.length) % list.length;
      else return stop();
    }
    next = list[j];
  }
  if (!next) return;
  const viewIndex = state.view.indexOf(next);
  if (viewIndex >= 0) select(viewIndex, true);
  if (cur.kind === "radio") playStation(next);
  else playTrack(next);
}

function seek(delta) {
  if (state.current?.kind !== "local" || !isFinite(local.duration)) return;
  local.currentTime = Math.max(0, Math.min(local.duration - 0.5, local.currentTime + delta));
}

function setVolume(v) {
  state.volume = Math.max(0, Math.min(1, v));
  local.volume = live.volume = state.volume;
  $("volume").value = Math.round(state.volume * 100);
  $("vol-label").textContent = `◀)) ${Math.round(state.volume * 100)}%`;
  persist();
}

function toggleLike() {
  const cur = state.current;
  if (!cur) return;
  if (cur.kind === "radio") return toggleFavorite(cur.station);
  toggleLikeTrack(cur.track);
}

function toggleLikeTrack(track) {
  const key = likeKey(track);
  const had = state.likes.has(key);
  if (had) state.likes.delete(key);
  else state.likes.add(key);
  store.saveJSON("mt.likes", [...state.likes]);
  if (touchMode) status(had ? `♡ «${track.title}» убран из любимых` : `♥ «${track.title}» в любимых`, 2000);
  updateNow();
  refresh(true);
}

local.addEventListener("ended", () => {
  if (state.repeat === "one") {
    local.currentTime = 0;
    local.play();
  } else step(1);
});
local.addEventListener("loadedmetadata", () => {
  const t = state.current?.track;
  if (t && isFinite(local.duration)) {
    t.duration = local.duration;
    if (t.file.size && local.duration > 0) t.kbps = Math.round((t.file.size * 8) / local.duration / 1000);
    renderRows();
  }
});
for (const el of [local, live]) {
  el.addEventListener("play", () => { updateNow(); renderRows(); });
  el.addEventListener("pause", () => { updateNow(); renderRows(); });
  el.addEventListener("error", () => {
    if (el.getAttribute("src") && state.current) status(el === live ? "Станция не отвечает" : "Файл не воспроизводится в этом браузере");
  });
}
local.addEventListener("timeupdate", updateProgress);

function updateProgress() {
  const radioOn = state.current?.kind === "radio";
  const pos = radioOn ? live.currentTime : local.currentTime;
  const dur = radioOn ? NaN : local.duration;
  $("pos").textContent = clock(pos);
  $("dur").textContent = radioOn ? "эфир" : clock(dur);
  if (!dragging) $("progress").value = isFinite(dur) && dur > 0 ? Math.round((pos / dur) * 1000) : 0;
  $("progress").disabled = radioOn;
  $("mini-progress").firstChild.style.width = (radioOn ? 0 : isFinite(dur) && dur > 0 ? (pos / dur) * 100 : 0) + "%";
  if ("setPositionState" in (navigator.mediaSession || {}) && isFinite(dur) && dur > 0) {
    try { navigator.mediaSession.setPositionState({ duration: dur, position: Math.min(pos, dur), playbackRate: 1 }); } catch { /* */ }
  }
}

function updateNow() {
  const cur = state.current;
  const paused = isPaused();
  $("play-btn").textContent = cur && !paused ? "‖" : "▶";
  $("shuffle-btn").classList.toggle("on", state.shuffle);
  $("repeat-btn").classList.toggle("on", state.repeat !== "off");
  $("repeat-btn").textContent = state.repeat === "one" ? "↻1" : "↻";
  let title = "ничего не играет";
  let artist = matchMedia("(max-width: 760px)").matches ? "выбери трек в списке" : "выбери трек справа";
  let liked = false;
  if (cur?.kind === "local") {
    title = cur.track.title;
    artist = [cur.track.artist, cur.track.album].filter(Boolean).join(" · ");
    liked = state.likes.has(likeKey(cur.track));
  } else if (cur?.kind === "radio") {
    title = cur.station.name;
    artist = ["радио", cur.station.country, cur.station.tags.split(",").slice(0, 3).join(", ")].filter(Boolean).join(" · ");
    liked = state.favorites.some((f) => f.id === cur.station.id);
  }
  $("np-title").textContent = title;
  $("np-artist").textContent = artist;
  $("like-btn").textContent = cur?.kind === "radio" ? (liked ? "★" : "☆") : liked ? "♥" : "♡";
  $("like-btn").classList.toggle("on", liked);
  $("mini-title").textContent = title;
  $("mini-artist").textContent = cur ? artist || " " : "коснись трека в списке";
  $("mini-play").textContent = cur && !paused ? "‖" : "▶";
  $("mini-like").textContent = $("like-btn").textContent;
  $("mini-like").classList.toggle("on", liked);
  document.title = cur ? `${title} — mus-term` : "mus-term";
  updateProgress();
  mediaSession(title, artist);
}

// --- Обложка ---

async function loadCover(track) {
  const blob = await readCover(track.file);
  if (state.current?.track !== track) return;
  setCover(blob);
}

function setCover(blob, url) {
  if (coverUrl) URL.revokeObjectURL(coverUrl);
  coverUrl = blob ? URL.createObjectURL(blob) : null;
  const img = $("cover-img");
  const src = coverUrl || url;
  const mini = $("mini-img");
  if (src) {
    img.onload = () => (img.hidden = mini.hidden = false);
    img.onerror = () => (img.hidden = mini.hidden = true);
    img.src = mini.src = src;
  } else {
    img.hidden = mini.hidden = true;
    img.removeAttribute("src");
    mini.removeAttribute("src");
  }
  drawCover();
  mediaSession($("np-title").textContent, $("np-artist").textContent);
}

function hash(text) {
  let h = 2166136261;
  for (const c of text) h = Math.imul(h ^ c.codePointAt(0), 16777619);
  return h >>> 0;
}

/** Обложка без картинки: вихрь цветов по названию альбома. */
function drawCover() {
  const canvas = $("cover-art");
  const ctx = canvas.getContext("2d");
  const cur = state.current;
  const seed = hash(cur?.track ? cur.track.album || cur.track.artist || cur.track.title : cur?.station?.name || "mus-term");
  const hue = seed % 360;
  const hue2 = (hue + 120 + (seed >> 9) % 90) % 360;
  const { width: w, height: h } = canvas;
  const g = ctx.createConicGradient ? ctx.createConicGradient((seed % 628) / 100, w / 2, h / 2) : ctx.createLinearGradient(0, 0, w, h);
  g.addColorStop(0, `hsl(${hue} 70% 55%)`);
  g.addColorStop(0.5, `hsl(${hue2} 75% 45%)`);
  g.addColorStop(1, `hsl(${hue} 70% 55%)`);
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, w, h);
  const r = ctx.createRadialGradient(w / 2, h / 2, 0, w / 2, h / 2, w * 0.7);
  r.addColorStop(0, "rgb(255 255 255 / .25)");
  r.addColorStop(1, "rgb(0 0 0 / .35)");
  ctx.fillStyle = r;
  ctx.fillRect(0, 0, w, h);
  $("mini-art").getContext("2d").drawImage(canvas, 0, 0, 96, 96);
}

function mediaSession(title, artist) {
  if (!("mediaSession" in navigator)) return;
  const cur = state.current;
  const artwork = coverUrl ? [{ src: coverUrl }] : cur?.station?.favicon ? [{ src: cur.station.favicon }] : [{ src: "icon-512.png", sizes: "512x512" }];
  try {
    navigator.mediaSession.metadata = new MediaMetadata({ title, artist, album: cur?.track?.album || "", artwork });
    navigator.mediaSession.playbackState = cur ? (isPaused() ? "paused" : "playing") : "none";
  } catch { /* */ }
}

if ("mediaSession" in navigator) {
  const on = (action, fn) => { try { navigator.mediaSession.setActionHandler(action, fn); } catch { /* */ } };
  on("play", togglePlay);
  on("pause", togglePlay);
  on("previoustrack", () => step(-1));
  on("nexttrack", () => step(1));
  on("seekbackward", () => seek(-10));
  on("seekforward", () => seek(10));
  on("seekto", (e) => { if (state.current?.kind === "local") local.currentTime = e.seekTime; });
}

// --- Визуализатор и окно Winamp ---

const bins = new Uint8Array(1024);
let fakePhase = 0;
function spectrum(count) {
  const out = new Array(count).fill(0);
  const cur = state.current;
  if (!cur || isPaused()) return out;
  if (cur.kind === "local" && analyser) {
    analyser.getByteFrequencyData(bins);
    const n = analyser.frequencyBinCount;
    for (let i = 0; i < count; i++) {
      // Полосы по логарифмической шкале частот, от 40 Гц до 16 кГц.
      const rate = audioCtx.sampleRate;
      const f0 = 40 * Math.pow(16000 / 40, i / count);
      const f1 = 40 * Math.pow(16000 / 40, (i + 1) / count);
      const a = Math.floor((f0 / rate) * 2 * n);
      const b = Math.max(a + 1, Math.floor((f1 / rate) * 2 * n));
      let max = 0;
      for (let j = a; j < b && j < n; j++) max = Math.max(max, bins[j]);
      out[i] = max / 255;
    }
  } else {
    // Радио из других сайтов браузер не даёт разобрать на частоты: спокойная волна.
    fakePhase += 0.06;
    for (let i = 0; i < count; i++) out[i] = 0.25 + 0.2 * Math.sin(fakePhase + i * 0.5) * Math.sin(fakePhase * 0.7 + i * 0.13);
  }
  return out;
}

function drawVis() {
  const canvas = $("vis");
  const rect = canvas.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  if (canvas.width !== Math.round(rect.width * dpr) || canvas.height !== Math.round(rect.height * dpr)) {
    canvas.width = Math.round(rect.width * dpr);
    canvas.height = Math.round(rect.height * dpr);
  }
  const ctx = canvas.getContext("2d");
  const { width: w, height: h } = canvas;
  ctx.clearRect(0, 0, w, h);
  const count = Math.max(12, Math.min(48, Math.floor(rect.width / 9)));
  const bars = spectrum(count);
  const style = getComputedStyle(document.documentElement);
  ctx.fillStyle = style.getPropertyValue("--accent");
  const bw = w / count;
  bars.forEach((v, i) => {
    const bh = Math.max(dpr, v * h);
    ctx.fillRect(i * bw + bw * 0.15, h - bh, bw * 0.7, bh);
  });
}

let desk = null; // { scale, frameKey }
function enterWinamp() {
  document.body.classList.add("winamp");
  $("desk").hidden = false;
  const inner = $("wa-inner");
  if (!inner.contains($("list-pane"))) {
    const tabs = document.createElement("div");
    tabs.className = "tabs-mini";
    for (const [tab, label] of [["local", "1 лок"], ["radio", "2 радио"], ["liked", "3 ♥"]]) {
      const b = document.createElement("button");
      b.dataset.tab = tab;
      b.textContent = label;
      b.onclick = () => setTab(tab);
      tabs.append(b);
    }
    $("list-pane").prepend(tabs);
    inner.append($("list-pane"));
  }
  desk = { scale: 0, frameKey: "" };
  layoutDesk();
  renderMiniTabs();
}

function leaveWinamp() {
  if (!desk) return;
  document.body.classList.remove("winamp");
  $("desk").hidden = true;
  document.querySelector(".tabs-mini")?.remove();
  $("main").append($("list-pane"));
  desk = null;
  measureRow();
  refresh(true);
}

function layoutDesk() {
  if (!desk) return;
  const main = $("main").getBoundingClientRect();
  let scale = 1;
  for (const s of [4, 3.5, 3, 2.5, 2, 1.5, 1]) {
    if (wa.WIDTH * s <= main.width * 0.98 && (wa.HEIGHT + wa.EQ_SHOWN) * s <= main.height * 0.56) { scale = s; break; }
  }
  if (wa.WIDTH * scale > main.width) scale = main.width / wa.WIDTH;
  desk.scale = scale;
  const w = wa.WIDTH * scale;
  for (const [id, h] of [["wa-main", wa.HEIGHT], ["wa-backdrop", wa.EQ_SHOWN]]) {
    $(id).style.width = w + "px";
    $(id).style.height = h * scale + "px";
  }
  $("wa-playlist").style.width = w + "px";
  const inner = $("wa-inner");
  inner.style.left = wa.PL.left * scale + "px";
  inner.style.right = wa.PL.right * scale + "px";
  inner.style.top = wa.PL.top * scale + "px";
  inner.style.bottom = wa.PL.bottom * scale + "px";
  inner.style.fontSize = Math.max(12, Math.min(18, 6.4 * scale)) + "px";
  inner.style.background = state.skin.colors.normalBg;
  inner.style.color = state.skin.colors.normal;
  const back = $("wa-backdrop").getContext("2d");
  wa.composeBackdrop(back, state.skin);
  desk.frameKey = "";
  measureRow();
  refresh(true);
}

function waState() {
  const cur = state.current;
  const paused = isPaused();
  const el = cur?.kind === "radio" ? live : local;
  const track = cur?.track;
  const dur = cur?.kind === "local" ? local.duration : NaN;
  return {
    transport: !cur ? "stopped" : paused ? (el.currentTime > 0 ? "paused" : "stopped") : "playing",
    seconds: el.currentTime || 0,
    title: track ? (track.artist ? `${track.artist} - ${track.title}` : track.title) : cur?.station?.name || "mus-term",
    scroll: Math.floor(performance.now() / 250),
    kbps: track?.kbps || cur?.station?.bitrate || 0,
    khz: track?.khz || (cur ? 44 : 0),
    stereo: track?.channels ? track.channels >= 2 : cur ? true : undefined,
    volume: Math.round(state.volume * 1000),
    position: isFinite(dur) && dur > 0 ? Math.round((el.currentTime / dur) * 1000) : null,
    shuffle: state.shuffle,
    repeat: state.repeat !== "off",
    bars: spectrum(19).map((v) => Math.round(Math.min(1, v * 1.15) * 16)),
  };
}

function drawDesk() {
  const skin = state.skin;
  wa.composeMain($("wa-main").getContext("2d"), skin, waState());
  const box = $("wa-playlist").getBoundingClientRect();
  const w = wa.WIDTH;
  const h = Math.max(wa.PL.top + wa.PL.bottom + 29, Math.round(box.height / desk.scale));
  const list = $("list");
  const max = list.scrollHeight - list.clientHeight;
  const scroll = max > 0 ? Math.round((list.scrollTop / max) * 1000) : 0;
  const cur = state.current;
  const time = cur?.kind === "local" ? `${clock(local.currentTime)}/${clock(local.duration)}` : cur ? clock(live.currentTime) : "";
  const key = `${h}|${scroll}|${time}`;
  if (key !== desk.frameKey) {
    const frame = $("wa-frame");
    if (frame.width !== w || frame.height !== h) {
      frame.width = w;
      frame.height = h;
    }
    wa.composePlaylist(frame.getContext("2d"), skin, w, h, { scroll, time });
    desk.frameKey = key;
  }
}

function waHit(canvas, buttons, event) {
  const rect = canvas.getBoundingClientRect();
  const x = ((event.clientX - rect.left) / rect.width) * canvas.width;
  const y = ((event.clientY - rect.top) / rect.height) * canvas.height;
  const hit = buttons.find(([bx, by, bw, bh]) => x >= bx && x < bx + bw && y >= by && y < by + bh);
  return hit ? { action: hit[4], x, y, button: hit } : null;
}

function waAction(action) {
  switch (action) {
    case "prev": return step(-1);
    case "next": return step(1);
    case "play": return isPaused() ? togglePlay() : state.current?.kind === "local" && (local.currentTime = 0);
    case "pause": return togglePlay();
    case "stop": return stop();
    case "open": return openFolder();
    case "files": return $("file-input").click();
    case "search": return $("search").focus();
    case "sort": return cycleSort();
    case "help": return openModal("help");
    case "shuffle": return toggleShuffle();
    case "repeat": return cycleRepeat();
    case "close": return setTheme("terminal");
  }
}

function waDrag(hit, event) {
  const [bx, , bw] = hit.button;
  const value = Math.max(0, Math.min(1, (hit.x - bx - 7) / (bw - 14)));
  if (hit.action === "seek" && state.current?.kind === "local" && isFinite(local.duration)) {
    local.currentTime = value * local.duration;
  } else if (hit.action === "volume") setVolume(value);
  event.preventDefault();
}

$("wa-main").addEventListener("pointerdown", (event) => {
  const hit = waHit($("wa-main"), wa.MAIN_BUTTONS, event);
  if (!hit) return;
  if (hit.action === "seek" || hit.action === "volume") {
    const canvas = $("wa-main");
    canvas.setPointerCapture(event.pointerId);
    waDrag(hit, event);
    const move = (e) => {
      const rect = canvas.getBoundingClientRect();
      waDrag({ ...hit, x: ((e.clientX - rect.left) / rect.width) * canvas.width }, e);
    };
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", () => canvas.removeEventListener("pointermove", move), { once: true });
  } else waAction(hit.action);
});
$("wa-frame").parentElement.addEventListener("pointerdown", (event) => {
  if (event.target !== $("wa-frame")) return;
  const frame = $("wa-frame");
  const hit = waHit(frame, wa.playlistButtons(frame.width, frame.height), event);
  if (hit) waAction(hit.action);
});

// --- Кадры ---

let lastFrame = 0;
function frame(now) {
  requestAnimationFrame(frame);
  const playing = state.current && !isPaused();
  // Пока ничего не играет, кадры редкие: браузер почти не тратит батарею.
  if (now - lastFrame < (playing ? 33 : 500)) return;
  lastFrame = now;
  if (state.current?.kind === "radio") updateProgress();
  if (desk && state.skin) drawDesk();
  else drawVis();
}

// --- Управление ---

function toggleShuffle() {
  state.shuffle = !state.shuffle;
  persist();
  updateNow();
  status(state.shuffle ? "Перемешивание включено" : "Перемешивание выключено", 2000);
}

function cycleRepeat() {
  state.repeat = { off: "all", all: "one", one: "off" }[state.repeat];
  persist();
  updateNow();
  status({ off: "Повтор выключен", all: "Повтор списка", one: "Повтор трека" }[state.repeat], 2000);
}

function cycleSort(reverse) {
  if (reverse) state.sortDir = -state.sortDir;
  else {
    const keys = Object.keys(SORTS);
    state.sort = keys[(keys.indexOf(state.sort) + 1) % keys.length];
    state.sortDir = 1;
  }
  persist();
  refresh(true);
}

function openModal(id) {
  if (id === "skins") renderSkinList();
  $(id).hidden = false;
  $(id).querySelector("button")?.focus();
}
document.querySelectorAll(".modal").forEach((m) => {
  m.addEventListener("click", (e) => { if (e.target === m || e.target.classList.contains("close")) m.hidden = true; });
});

$("controls").addEventListener("click", (e) => {
  const act = e.target.closest("button")?.dataset.act;
  if (act === "back") seek(-10);
  else if (act === "fwd") seek(10);
  else if (act === "prev") step(-1);
  else if (act === "next") step(1);
  else if (act === "play") togglePlay();
});
$("modes").addEventListener("click", (e) => {
  const act = e.target.closest("button")?.dataset.act;
  if (act === "shuffle") toggleShuffle();
  else if (act === "repeat") cycleRepeat();
  else if (act === "like") toggleLike();
});
// Обложка: касание — пауза, свайп влево/вправо — следующий/предыдущий.
gesture($("cover-box"), {
  tap: togglePlay,
  swipeX: (dx) => step(dx < 0 ? 1 : -1),
});

// Мини-плеер на телефоне и полный плеер поверх списка.
function openPlayer(open) {
  document.body.classList.toggle("player-open", open);
  if (open) history.state?.player || history.pushState({ player: true }, "");
  else if (history.state?.player) history.back();
}
window.addEventListener("popstate", () => document.body.classList.remove("player-open"));
$("player-close").onclick = () => openPlayer(false);
$("mini-play").onclick = (e) => { e.stopPropagation(); togglePlay(); };
$("mini-next").onclick = (e) => { e.stopPropagation(); step(1); };
$("mini-like").onclick = (e) => { e.stopPropagation(); toggleLike(); };
gesture($("mini"), {
  tap: (e) => { if (!e.target.closest("button")) openPlayer(true); },
  swipeX: (dx) => step(dx < 0 ? 1 : -1),
  swipeY: (dy) => { if (dy < 0) openPlayer(true); },
});
// Полный плеер закрывается движением вниз, как шторка.
{
  const player = $("player");
  let pull = false;
  gesture(player, {
    down: (e) => { pull = document.body.classList.contains("player-open") && !e.target.closest("input, #cover-box"); },
    move: (dx, dy) => {
      if (!pull || dy <= 0 || Math.abs(dx) > dy) return;
      player.classList.add("dragging");
      player.style.transform = `translateY(${dy}px)`;
    },
    up: (dx, dy) => {
      player.classList.remove("dragging");
      player.style.transform = "";
      if (pull && dy > 110 && dy > Math.abs(dx)) openPlayer(false);
      pull = false;
    },
    cancel: () => { pull = false; player.classList.remove("dragging"); player.style.transform = ""; },
  });
}

$("volume").addEventListener("input", (e) => setVolume(e.target.value / 100));
let dragging = false;
$("progress").addEventListener("input", () => { dragging = true; });
$("progress").addEventListener("change", (e) => {
  dragging = false;
  if (state.current?.kind === "local" && isFinite(local.duration)) local.currentTime = (e.target.value / 1000) * local.duration;
});
document.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setTab(b.dataset.tab)));
$("skin-btn").onclick = () => openModal("skins");
$("help-btn").onclick = () => openModal("help");
$("wsz-btn").onclick = () => $("wsz-input").click();
$("wsz-input").onchange = (e) => { if (e.target.files[0]) importSkin(e.target.files[0]); e.target.value = ""; };
$("file-input").onchange = (e) => { addFiles(e.target.files); e.target.value = ""; };
$("dir-input").onchange = (e) => { addFiles(e.target.files); e.target.value = ""; };
$("sort-btn").onclick = (e) => cycleSort(e.shiftKey);
$("list").addEventListener("scroll", renderRows, { passive: true });

let searchTimer = 0;
$("search").addEventListener("input", (e) => {
  state.query = e.target.value;
  if (state.tab === "radio" && state.radioView !== "fav") {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => (state.query.trim() ? loadStations(state.query.trim()) : loadStations()), 450);
  } else {
    state.sel = 0;
    $("list").scrollTop = 0;
    refresh();
  }
});

document.addEventListener("keydown", (e) => {
  const inSearch = e.target === $("search");
  const modal = document.querySelector(".modal:not([hidden])");
  if (modal) {
    if (e.key === "Escape") modal.hidden = true;
    return;
  }
  if (inSearch) {
    if (e.key === "Escape") { $("search").blur(); if (!state.query) return; }
    else if (e.key === "Enter") { $("search").blur(); activate(state.sel); }
    else if (e.key === "ArrowDown") { select(state.sel + 1, true); e.preventDefault(); }
    else if (e.key === "ArrowUp") { select(state.sel - 1, true); e.preventDefault(); }
    return;
  }
  if (e.target.tagName === "INPUT" && e.target.type !== "range") return;
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const page = Math.max(1, Math.floor($("list").clientHeight / rowHeight) - 1);
  const keys = {
    Space: togglePlay, ArrowLeft: () => seek(-10), ArrowRight: () => seek(10),
    ArrowDown: () => select(state.sel + 1, true), ArrowUp: () => select(state.sel - 1, true),
    PageDown: () => select(state.sel + page, true), PageUp: () => select(state.sel - page, true),
    Home: () => select(0, true), End: () => select(state.view.length - 1, true),
    Enter: () => activate(state.sel),
    KeyN: () => step(1), KeyP: () => step(-1), KeyS: toggleShuffle, KeyR: cycleRepeat,
    KeyL: () => (state.tab === "radio" && state.view[state.sel] && state.current?.station !== state.view[state.sel] ? toggleFavorite(state.view[state.sel]) : toggleLike()),
    KeyO: openFolder, KeyT: nextTheme,
    Slash: () => $("search").focus(), Period: () => $("search").focus(),
    Equal: () => setVolume(state.volume + 0.05), NumpadAdd: () => setVolume(state.volume + 0.05),
    Minus: () => setVolume(state.volume - 0.05), NumpadSubtract: () => setVolume(state.volume - 0.05),
    Digit1: () => setTab("local"), Digit2: () => setTab("radio"), Digit3: () => setTab("liked"),
  };
  if (e.key === "?") { openModal("help"); e.preventDefault(); return; }
  const fn = keys[e.code];
  if (fn) {
    if (e.code === "Slash" || e.code === "Period") e.preventDefault();
    fn();
    if (e.code === "Space" || e.code.startsWith("Arrow") || e.code.startsWith("Page")) e.preventDefault();
  }
});

// Перетаскивание файлов, папок и скинов в окно.
let dragDepth = 0;
window.addEventListener("dragenter", (e) => { if (e.dataTransfer?.types.includes("Files")) { dragDepth++; $("drop").hidden = false; } });
window.addEventListener("dragleave", () => { if (--dragDepth <= 0) { dragDepth = 0; $("drop").hidden = true; } });
window.addEventListener("dragover", (e) => e.preventDefault());
window.addEventListener("drop", async (e) => {
  e.preventDefault();
  dragDepth = 0;
  $("drop").hidden = true;
  const entries = [...e.dataTransfer.items].map((i) => i.webkitGetAsEntry?.()).filter(Boolean);
  if (!entries.length) return addFiles(e.dataTransfer.files);
  const files = [];
  const walk = async (entry, prefix) => {
    if (entry.isFile) {
      const file = await new Promise((res, rej) => entry.file(res, rej)).catch(() => null);
      if (file) { file._path = prefix + file.name; files.push(file); }
    } else if (entry.isDirectory) {
      const reader = entry.createReader();
      for (;;) {
        const batch = await new Promise((res) => reader.readEntries(res, () => res([])));
        if (!batch.length) break;
        for (const child of batch) await walk(child, prefix + entry.name + "/");
      }
    }
  };
  for (const entry of entries) await walk(entry, "");
  addFiles(files);
});

window.addEventListener("resize", () => {
  if (desk) layoutDesk();
  renderRows();
});

// --- Запуск ---

async function start() {
  if (matchMedia("(any-pointer: coarse)").matches && !matchMedia("(any-pointer: fine)").matches) {
    touchMode = true;
    document.body.classList.add("touch");
  }
  measureRow();
  setVolume(state.volume);
  document.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.tab === state.tab));
  const skin = await store.idbGet("skin").catch(() => null);
  if (skin) {
    try { state.skin = await wa.loadSkin(skin.bytes, skin.name); } catch { /* */ }
  }
  setTheme(state.theme);
  updateNow();
  refresh();
  if (state.tab === "radio") loadStations();
  restoreFolder();
  requestAnimationFrame(frame);
  if ("serviceWorker" in navigator && location.protocol === "https:") {
    navigator.serviceWorker.register("sw.js").catch(() => {});
  }
}

start();
