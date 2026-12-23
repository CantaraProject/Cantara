// Lets the web build start without a network.
//
// The library is kept by the application itself, in the browser's database.
// What is left for this file is the application: the page, the WebAssembly,
// the styles and the scripts it loads. They are kept as they are fetched, and
// handed out when the network does not answer.
//
// `dx` copies the `public` folder beside the page. It has to lie there and
// under this name: a service worker reaches only what is below its own address.
// Registered in `src/components/offline_app.rs`.

const CACHE = 'cantara-app-1';
const SCOPE = new URL(self.registration.scope);

// Pages the Cantara server makes itself, and its API. None of them is the
// application, and an old answer from them would be a wrong one.
const OF_THE_SERVER = /^(api|auth|authorize|device|healthz|invite|login|readyz|register)(\/|$)/;

// Where the notation and PDF libraries come from. Their addresses carry a
// version.
const LIBRARIES = 'https://cdn.jsdelivr.net';

/// The part of an address below the application's own, or null outside it.
function below(url) {
  return url.origin === SCOPE.origin && url.pathname.startsWith(SCOPE.pathname)
    ? url.pathname.slice(SCOPE.pathname.length)
    : null;
}

/// Whether something the page loads belongs to the application.
function isPart(url) {
  if (url.origin === LIBRARIES) {
    return true;
  }
  const path = below(url);
  return path !== null && !OF_THE_SERVER.test(path);
}

/// Fetches the page every address of the application begins with. A new page
/// means a new version of it, whose files have other names; the old ones go.
async function refreshPage() {
  const response = await fetch(SCOPE.href, { cache: 'no-cache' });
  if (!response.ok || response.redirected) {
    return;
  }
  const cache = await caches.open(CACHE);
  const known = await cache.match(SCOPE.href);
  if (known && (await known.text()) !== (await response.clone().text())) {
    await Promise.all((await cache.keys()).map((request) => cache.delete(request)));
  }
  await cache.put(SCOPE.href, response);
}

self.addEventListener('install', (event) => {
  self.skipWaiting();
  event.waitUntil(refreshPage());
});

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const old = (await caches.keys()).filter((name) => name.startsWith('cantara-app-') && name !== CACHE);
      await Promise.all(old.map((name) => caches.delete(name)));
      await self.clients.claim();
    })(),
  );
});

// What the page had loaded before this was there to see it.
self.addEventListener('message', (event) => {
  const loaded = event.data && event.data.loaded;
  if (!Array.isArray(loaded)) {
    return;
  }
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE);
      for (const address of loaded) {
        const url = new URL(address);
        if (isPart(url) && !(await cache.match(address))) {
          const mode = url.origin === SCOPE.origin ? 'same-origin' : 'no-cors';
          const response = await fetch(address, { mode }).catch(() => null);
          if (response && (response.ok || response.type === 'opaque')) {
            await cache.put(address, response);
          }
        }
      }
      if (event.source) {
        event.source.postMessage({ kept: true });
      }
    })(),
  );
});

async function page(request) {
  try {
    return await fetch(request);
  } catch (error) {
    const kept = await caches.match(SCOPE.href);
    if (kept) {
      return kept;
    }
    throw error;
  }
}

async function file(request, url) {
  const cache = await caches.open(CACHE);
  // A name with the hash of its content in it never means anything else.
  if (url.pathname.includes('-dxh')) {
    const kept = await cache.match(request);
    if (kept) {
      return kept;
    }
  }
  try {
    const response = await fetch(request);
    // A file that is gone is answered with the page by some hosts, and that
    // must not be kept under the file's name.
    const isPage = (response.headers.get('content-type') || '').startsWith('text/html');
    if ((response.status === 200 && !isPage) || response.type === 'opaque') {
      await cache.put(request, response.clone()).catch(() => {});
    }
    return response;
  } catch (error) {
    const kept = await cache.match(request);
    if (kept) {
      return kept;
    }
    throw error;
  }
}

self.addEventListener('fetch', (event) => {
  const { request } = event;
  const url = new URL(request.url);
  // A piece of a file is not the file.
  if (request.method !== 'GET' || request.headers.has('range') || !isPart(url)) {
    return;
  }
  if (request.mode === 'navigate') {
    event.waitUntil(refreshPage().catch(() => {}));
    event.respondWith(page(request));
  } else {
    event.respondWith(file(request, url));
  }
});
