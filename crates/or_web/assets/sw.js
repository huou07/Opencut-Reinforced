/* OR's bounded application-shell service worker.
 *
 * The shell and small static assets are cached so a lost VPN link still draws the
 * app and says it is offline. Editing, media, exports and Assistant traffic stay
 * on the host: API requests are never answered from a cache.
 */
'use strict';

const VERSION = 'or-shell-20261220-4';
const SHELL_CACHE = `${VERSION}-shell`;
const MAX_SHELL_ENTRIES = 48;
const SHELL = [
  '/',
  '/index.html',
  '/app.css?v=20261220.2',
  '/app.js?v=20261220.2',
  '/js/files.js?v=20261220.2',
  '/js/assistant.js?v=20261220.2',
  '/js/export.js?v=20261220.2',
  '/js/scene3d.js?v=20261220.2',
  '/js/motion.js?v=20261220.2',
  '/manifest.webmanifest',
  '/offline.html',
  '/icons/or-logo.svg',
  '/icons/favicon-16.png',
  '/icons/favicon.png',
  '/icons/favicon-32.png',
  '/icons/icon-192.png',
  '/icons/icon-512.png',
  '/icons/icon-maskable-192.png',
  '/icons/icon-maskable-512.png',
  '/icons/apple-touch-icon.png',
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(SHELL_CACHE).then(async (cache) => {
      await Promise.all(
        SHELL.map(async (url) => {
          try {
            const response = await fetch(url, { cache: 'reload' });
            if (response.ok) await cache.put(url, response);
          } catch (_) {
            // One missing optional asset must not prevent the shell installing.
          }
        }),
      );
    }).then(() => self.skipWaiting()),
  );
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    caches.keys().then((keys) =>
      Promise.all(
        keys
          .filter((key) => key.startsWith('or-shell-') && key !== SHELL_CACHE)
          .map((key) => caches.delete(key)),
      ),
    ).then(() => self.clients.claim()),
  );
});

async function trimShell(cache) {
  const keys = await cache.keys();
  while (keys.length > MAX_SHELL_ENTRIES) {
    const victim = keys.shift();
    if (victim) await cache.delete(victim);
  }
}

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  // Live data is host-owned. Never answer an API, media or download request
  // from a cache; the page communicates offline and reconnect states itself.
  const lowerPath = url.pathname.toLowerCase();
  if (
    lowerPath.startsWith('/api/') ||
    lowerPath.startsWith('/export') ||
    /\.(mp4|mkv|mov|webm|m4a|mp3|wav|glb|zip)$/i.test(lowerPath)
  ) {
    return;
  }
  if (request.mode === 'navigate' || request.destination === 'document') {
    event.respondWith(
      fetch(request)
        .then(async (response) => {
          if (response.ok) {
            const cache = await caches.open(SHELL_CACHE);
            await cache.put('/', response.clone());
          }
          return response;
        })
        .catch(async () => {
          try {
            const cache = await caches.open(SHELL_CACHE);
            const cachedRoot = await cache.match('/', { ignoreVary: true });
            if (cachedRoot) return cachedRoot;
            const cachedOffline = await cache.match('/offline.html', { ignoreVary: true });
            if (cachedOffline) return cachedOffline;
          } catch (_) {}
          return new Response('<!doctype html><title>OR — offline</title><p>You are offline. Reconnect to the host to continue.</p>', { headers: { 'Content-Type': 'text/html; charset=utf-8' } });
        }),
    );
    return;
  }
  const immutable = url.searchParams.has('v');
  if (immutable) {
    event.respondWith(
      caches.match(request, { ignoreVary: true }).then((cached) => {
        if (cached) return cached;
        return fetch(request).then(async (response) => {
          if (response.ok) {
            const cache = await caches.open(SHELL_CACHE);
            await cache.put(request, response.clone());
            await trimShell(cache);
          }
          return response;
        });
      }),
    );
    return;
  }
  // Small same-origin shell resources (manifest, icons, unversioned modules)
  // are network-first with a bounded offline fallback. API and media requests
  // were already excluded above and never enter this cache.
  const path = url.pathname;
  const cacheable =
    path === '/' ||
    path === '/index.html' ||
    path === '/offline.html' ||
    path === '/manifest.webmanifest' ||
    path.startsWith('/icons/') ||
    /\.(css|js|mjs|svg|png|ico)$/i.test(path);
  if (!cacheable) return;
  event.respondWith(
    fetch(request)
      .then(async (response) => {
        if (response.ok) {
          const cache = await caches.open(SHELL_CACHE);
          await cache.put(request, response.clone());
          await trimShell(cache);
        }
        return response;
      })
      .catch(async () => {
        const cached = await caches.match(request, { ignoreVary: true });
        if (cached) return cached;
        if (path === '/offline.html' || request.mode === 'navigate' || request.destination === 'document') {
          return (await caches.match('/offline.html', { ignoreVary: true })) ||
            new Response('<!doctype html><title>OR — offline</title><p>You are offline. Reconnect to the host to continue.</p>', { headers: { 'Content-Type': 'text/html; charset=utf-8' } });
        }
        return Response.error();
      }),
  );
});

self.addEventListener('message', (event) => {
  if (event.data === 'SKIP_WAITING') self.skipWaiting();
});
