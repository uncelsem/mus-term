// Плеер открывается и без интернета: файлы страницы хранятся в кэше браузера
// и обновляются в фоне при каждом запуске.
const CACHE = "mus-term-e7a928ff";
const FILES = [
  "./", "index.html", "style.css", "js/app.js", "js/tags.js", "js/skin.js", "js/radio.js",
  "js/store.js", "fonts/DejaVuSansMono.ttf", "fonts/DejaVuSansMono-Bold.ttf",
  "icon-192.png", "icon-512.png", "favicon.png", "manifest.webmanifest",
];

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)).then(() => self.skipWaiting()));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const url = new URL(event.request.url);
  if (event.request.method !== "GET" || url.origin !== location.origin) return;
  event.respondWith(
    caches.open(CACHE).then(async (cache) => {
      const cached = await cache.match(event.request);
      const fresh = fetch(event.request)
        .then((response) => {
          if (response.ok) cache.put(event.request, response.clone());
          return response;
        })
        .catch(() => cached);
      return cached || fresh;
    }),
  );
});
