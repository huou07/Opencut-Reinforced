/* OR's bounded Flutter Web shell service worker.
 *
 * The compiled Flutter application shell and its static assets are cached so a
 * lost VPN link still draws the app and says it is offline. Editing, media,
 * exports, preview frames and Assistant traffic stay on the host: API requests
 * are never answered from a cache.
 */
'use strict';

const VERSION = 'or-flutter-shell-20261225-4';
const SHELL_CACHE = `${VERSION}-shell`;
const MAX_SHELL_ENTRIES = 96;
const SHELL = [
  '/',
  '/index.html',
  '/flutter_bootstrap.js',
  '/flutter.js',
  '/main.dart.js',
  '/manifest.json',
  '/offline.html',
  '/favicon.png',
  '/icons/favicon-16.png',
  '/icons/favicon-32.png',
  '/icons/favicon.png',
  '/icons/Icon-192.png',
  '/icons/Icon-512.png',
  '/icons/Icon-maskable-192.png',
  '/icons/Icon-maskable-512.png',
  '/icons/apple-touch-icon.png',
  '/canvaskit/canvaskit.js',
  '/canvaskit/canvaskit.wasm',
  '/canvaskit/chromium/canvaskit.js',
  '/canvaskit/chromium/canvaskit.wasm',
  '/assets/AssetManifest.bin',
  '/assets/AssetManifest.bin.json',
  '/assets/FontManifest.json',
  '/assets/fonts/MaterialIcons-Regular.otf',
  '/assets/fonts/fallback/Roboto-Regular.ttf',
  '/assets/shaders/ink_sparkle.frag',
  '/assets/shaders/stretch_effect.frag',
  '/assets/assets/agent_workspace/bundle.json',
  '/assets/assets/motion_starters/title-card.ormotion.json',
  '/assets/assets/motion_starters/name-bar.ormotion.json',
  '/assets/assets/motion_starters/end-card.ormotion.json',
  '/assets/assets/motion_starters/quote-card.ormotion.json',
];

self.addEventListener('install', (event) => {
  event.waitUntil(
    caches.open(SHELL_CACHE).then(async (cache) => {
      await Promise.all(
        SHELL.map(async (url) => {
          try {
            const response = await fetch(url);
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
          .filter((key) => key.startsWith('or-flutter-shell-') && key !== SHELL_CACHE)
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

function offlineResponse() {
  return new Response(
    '<!doctype html><title>OR — offline</title><meta name="viewport" content="width=device-width, initial-scale=1"><body style="margin:0;background:#090909;color:#f5f5f5;font-family:system-ui,sans-serif;display:grid;place-items:center;min-height:100vh"><div style="text-align:center;padding:24px"><h1>OR is offline</h1><p>Reconnect to the host to continue editing.</p></div></body>',
    { headers: { 'Content-Type': 'text/html; charset=utf-8' } },
  );
}

self.addEventListener('fetch', (event) => {
  const request = event.request;
  if (request.method !== 'GET') return;
  const url = new URL(request.url);
  if (url.origin !== self.location.origin) return;
  const path = url.pathname;
  const lowerPath = path.toLowerCase();
  if (
    lowerPath.startsWith('/api/') ||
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
            const cachedRoot =
              (await cache.match('/', { ignoreVary: true })) ||
              (await cache.match('/index.html', { ignoreVary: true }));
            if (cachedRoot) return cachedRoot;
            const cachedOffline = await cache.match('/offline.html', { ignoreVary: true });
            if (cachedOffline) return cachedOffline;
          } catch (_) {}
          return offlineResponse();
        }),
    );
    return;
  }
  const pathCacheable =
    path === '/' ||
    path === '/index.html' ||
    path === '/flutter_bootstrap.js' ||
    path === '/flutter.js' ||
    path === '/main.dart.js' ||
    path === '/manifest.json' ||
    path === '/offline.html' ||
    path.startsWith('/icons/') ||
    path.startsWith('/assets/') ||
    path.startsWith('/canvaskit/') ||
    /\.(js|mjs|css|json|svg|png|ico|wasm|ttf|otf|woff2?)$/i.test(path);
  if (!pathCacheable) return;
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
        return Response.error();
      }),
  );
});

self.addEventListener('message', (event) => {
  if (event.data === 'SKIP_WAITING') self.skipWaiting();
});
