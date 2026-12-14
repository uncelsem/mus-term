// Каталог интернет-радио radio-browser.info: открытый, без ключей, разрешён браузерам.

const SERVERS = ["de1", "de2", "fi1", "nl1", "at1"].map((s) => `https://${s}.api.radio-browser.info`);
let busy = 0;

export const loading = () => busy > 0;

async function api(path) {
  busy++;
  try {
    let last;
    for (const server of SERVERS) {
      try {
        const response = await fetch(server + path);
        if (response.ok) return await response.json();
        last = new Error(String(response.status));
      } catch (e) {
        last = e;
      }
    }
    throw last;
  } finally {
    busy--;
  }
}

function station(s) {
  const url = s.url_resolved || s.url;
  return {
    id: s.stationuuid,
    name: (s.name || "").trim() || url,
    url,
    https: url.startsWith("https:"),
    favicon: s.favicon && s.favicon.startsWith("https:") ? s.favicon : "",
    country: s.countrycode || "",
    tags: s.tags || "",
    codec: (s.codec || "").replace("UNKNOWN", ""),
    bitrate: s.bitrate || 0,
  };
}

function prepare(list) {
  const seen = new Set();
  const out = [];
  for (const raw of list) {
    const s = station(raw);
    const key = s.name.toLowerCase();
    if (!s.url || seen.has(key)) continue;
    seen.add(key);
    out.push(s);
  }
  // Станции по https играют на любой странице: они первыми.
  return out.sort((a, b) => Number(b.https) - Number(a.https));
}

const COMMON = "hidebroken=true&limit=200&order=clickcount&reverse=true";

export async function top() {
  return prepare(await api(`/json/stations/search?${COMMON}`));
}

export async function search(query) {
  const q = encodeURIComponent(query);
  const [byName, byTag] = await Promise.all([
    api(`/json/stations/search?name=${q}&${COMMON}`).catch(() => []),
    api(`/json/stations/search?tag=${q}&${COMMON}`).catch(() => []),
  ]);
  let byCountry = [];
  if (byName.length + byTag.length < 20) {
    byCountry = await api(`/json/stations/search?country=${q}&${COMMON}`).catch(() => []);
  }
  return prepare([...byName, ...byTag, ...byCountry]);
}
