// Настройки — в localStorage, скин и папка с музыкой — в IndexedDB.

export function loadJSON(key, fallback) {
  try {
    const value = localStorage.getItem(key);
    return value ? JSON.parse(value) : fallback;
  } catch {
    return fallback;
  }
}

export function saveJSON(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* хранилище недоступно (приватный режим) */
  }
}

export const loadSettings = () => loadJSON("mt.settings", {});
export const saveSettings = (value) => saveJSON("mt.settings", value);

let db = null;
function open() {
  if (db) return db;
  db = new Promise((resolve, reject) => {
    const request = indexedDB.open("mus-term", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("kv");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  return db;
}

export async function idbGet(key) {
  const base = await open();
  return new Promise((resolve, reject) => {
    const request = base.transaction("kv").objectStore("kv").get(key);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

export async function idbSet(key, value) {
  const base = await open();
  return new Promise((resolve, reject) => {
    const tx = base.transaction("kv", "readwrite");
    tx.objectStore("kv").put(value, key);
    tx.oncomplete = () => resolve();
    tx.onerror = () => reject(tx.error);
  });
}
