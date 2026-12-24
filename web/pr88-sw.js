// GitHub Pages は、共有メモリに要る見出しを付けられない。ページとワーカーの応答に、ここで足す。
// 自分のパスの外と、Range つきの要求には触らない。
const root = new URL(self.registration.scope);
const pages = [root.pathname, root.pathname + 'index.html'];
const workers = ['worker', 'sharedworker', 'audioworklet'];

// tools/serve.mjs と同じ値。ワーカーが、ページの CSP を引き継ぐとは限らないので、両方に付ける。
const isolation = {
  'Cross-Origin-Embedder-Policy': 'require-corp',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'Content-Security-Policy': "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; " +
    "connect-src 'self'; style-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
};

self.addEventListener('install', event => event.waitUntil(self.skipWaiting()));
self.addEventListener('activate', event => event.waitUntil(self.clients.claim()));

self.addEventListener('fetch', event => {
  const { request } = event;
  if (request.method !== 'GET' || request.headers.has('Range')) return;
  const url = new URL(request.url);
  if (url.origin !== root.origin || !url.pathname.startsWith(root.pathname)) return;
  if (request.mode === 'navigate') {
    if (pages.includes(url.pathname)) {
      event.respondWith(revalidate(request, { ...isolation, 'Cross-Origin-Opener-Policy': 'same-origin' }));
    }
  } else if (workers.includes(request.destination)) {
    event.respondWith(revalidate(request, isolation));
  } else if (/\.(js|wasm|json|css)$/.test(url.pathname)) {
    event.respondWith(revalidate(request, {}));
  }
});

// 新しい版と古い版のファイルが混ざらないように、毎回、回線で確かめ直す。
async function revalidate(request, added) {
  const response = await fetch(request, { cache: 'no-cache' });
  if (!response.ok || response.redirected || response.status === 206) return response;
  const headers = new Headers(response.headers);
  // ページのメモリの控えは、上の指定では消えない。次も確かめ直すように、応答のほうにも書く。
  headers.set('Cache-Control', 'no-cache');
  for (const [name, value] of Object.entries(added)) headers.set(name, value);
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}
