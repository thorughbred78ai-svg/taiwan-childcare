/* taiwan-childcare service worker (v1.3.0 PWA)
   App shell: precached. Same-origin API GET: stale-while-revalidate.
   Cross-origin (map tiles / CDN): network only, never cached here.
   Offline data may be stale: the UI/API timestamps remain authoritative;
   missing or cannot-judge data is never presented as safe. */
"use strict";
const VERSION = "1.3.0";
const SHELL_CACHE = "taiwan-childcare-shell-" + VERSION;
const API_CACHE = "taiwan-childcare-api-" + VERSION;
const SHELL = [
  "/",
  "/offline.html",
  "/manifest.webmanifest",
  "/icons/icon-192.png",
  "/icons/icon-512.png",
  "/icons/icon-maskable-512.png",
  "/icons/apple-touch-icon.png"
];

self.addEventListener("install", (event) => {
  event.waitUntil((async () => {
    const cache = await caches.open(SHELL_CACHE);
    await cache.addAll(SHELL);
    // Best-effort first-visit API cache so offline works right after
    // install; failures never block installation (cannot_judge offline).
    const api = await caches.open(API_CACHE);
    await Promise.allSettled([
      api.add("/api/summary"),
      api.add("/api/institutions?limit=200")
    ]);
    await self.skipWaiting();
  })());
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(
        keys.filter((k) => k !== SHELL_CACHE && k !== API_CACHE)
            .map((k) => caches.delete(k))
      ))
      .then(() => self.clients.claim())
  );
});

function offlineApiResponse() {
  return new Response(JSON.stringify({
    ok: false,
    status: "cannot_judge",
    offline: true,
    error_zh: "目前離線且無可用快取，無法判讀；請恢復連線後再試。",
    error_en: "Offline with no usable cache: cannot judge. Reconnect and try again."
  }), {
    status: 503,
    headers: { "Content-Type": "application/json; charset=utf-8" }
  });
}

async function staleWhileRevalidate(request, cacheName) {
  const cache = await caches.open(cacheName);
  const cached = await cache.match(request);
  const network = fetch(request).then((response) => {
    if (response && response.ok) {
      cache.put(request, response.clone());
    }
    return response;
  }).catch(() => null);
  if (cached) {
    // Refresh in the background; serve the cached copy now (may be stale).
    network.catch(() => null);
    return cached;
  }
  const response = await network;
  if (response) return response;
  return null;
}

self.addEventListener("fetch", (event) => {
  const request = event.request;
  if (request.method !== "GET") return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return; // tiles/CDN: network only

  if (request.mode === "navigate") {
    event.respondWith((async () => {
      try {
        const response = await fetch(request);
        const cache = await caches.open(SHELL_CACHE);
        cache.put("/", response.clone());
        return response;
      } catch (e) {
        const cache = await caches.open(SHELL_CACHE);
        return (await cache.match("/")) ||
               (await cache.match("/offline.html")) ||
               new Response("Offline / 離線", { status: 503 });
      }
    })());
    return;
  }

  if (url.pathname.startsWith("/api/")) {
    // Push status must never be served stale as if push were enabled.
    if (url.pathname === "/api/push/status") return;
    event.respondWith((async () => {
      const response = await staleWhileRevalidate(request, API_CACHE);
      return response || offlineApiResponse();
    })());
    return;
  }

  // App-shell assets and other same-origin GETs.
  event.respondWith((async () => {
    const response = await staleWhileRevalidate(request, SHELL_CACHE);
    if (response) return response;
    const cache = await caches.open(SHELL_CACHE);
    return (await cache.match("/offline.html")) ||
           new Response("Offline / 離線", { status: 503 });
  })());
});

self.addEventListener("push", (event) => {
  let title = "台灣托育幼兒園查詢 / Taiwan Childcare";
  let body = "有新的通知。/ You have a new notification.";
  let url = "/";
  try {
    if (event.data) {
      const data = event.data.json();
      if (data.title) title = String(data.title);
      if (data.body) body = String(data.body);
      if (data.url) url = String(data.url);
    }
  } catch (e) {
    try { if (event.data) body = event.data.text() || body; } catch (e2) { /* keep default */ }
  }
  event.waitUntil(self.registration.showNotification(title, {
    body: body,
    icon: "/icons/icon-192.png",
    badge: "/icons/icon-192.png",
    data: { url: url }
  }));
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const target = (event.notification.data && event.notification.data.url) || "/";
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true })
      .then((clients) => {
        for (const client of clients) {
          if ("focus" in client) {
            if ("navigate" in client) client.navigate(target).catch(() => null);
            return client.focus();
          }
        }
        return self.clients.openWindow(target);
      })
  );
});

/* Best-effort resubscribe; if VAPID is not configured the server reports
   cannot_judge and nothing is faked. */
self.addEventListener("pushsubscriptionchange", (event) => {
  event.waitUntil((async () => {
    try {
      const r = await fetch("/api/push/status");
      const j = await r.json();
      if (!j.enabled || !j.vapid_public_key) return;
      const key = urlBase64ToUint8Array(j.vapid_public_key);
      const sub = await self.registration.pushManager.subscribe({
        userVisibleOnly: true,
        applicationServerKey: key
      });
      await fetch("/api/push/subscribe", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(sub)
      });
    } catch (e) { /* honest no-op: subscription is not claimed */ }
  })());
});

function urlBase64ToUint8Array(base64String) {
  const padding = "=".repeat((4 - (base64String.length % 4)) % 4);
  const base64 = (base64String + padding).replace(/-/g, "+").replace(/_/g, "/");
  const raw = atob(base64);
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}
