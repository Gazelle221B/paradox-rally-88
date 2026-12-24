// 手元のサーバー。127.0.0.1 だけで聞く。 npm run serve
import { realpathSync } from 'node:fs';
import { access, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('../dist/', import.meta.url));

const types = {
  '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8', '.svg': 'image/svg+xml', '.wasm': 'application/wasm',
};

// web/pr88-sw.js と同じ値。ずれは tests/serve.test.mjs が見つける。
const isolation = {
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Cross-Origin-Embedder-Policy': 'require-corp',
  'Cross-Origin-Resource-Policy': 'same-origin',
  'Content-Security-Policy': "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self' blob:; " +
    "connect-src 'self'; style-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
  'Cache-Control': 'no-cache',
};

export async function serve({ folder = dist, port = 0, path = '/', headers = isolation, beforeSend } = {}) {
  await access(join(folder, 'index.html')).catch(() => {
    throw Error(`${folder} に index.html が無い。先に ./tools/build-web.ps1 を動かす`);
  });
  const server = createServer(async (request, response) => {
    const refuse = status => response.writeHead(status).end();
    // ほかの名前で来た要求は断る。外のページが、名前の引き先を替えて読みに来るのを防ぐ。
    if (request.headers.host !== `127.0.0.1:${server.address().port}`) return refuse(403);
    if (request.method !== 'GET' && request.method !== 'HEAD') return refuse(405);
    const [pathname] = request.url.split('?');
    const name = pathname === path ? 'index.html' : pathname.slice(path.length);
    const type = /^assets\/[a-z0-9-]+(?:\.[a-f0-9]{64})?\.pak$/.test(name)
      ? 'application/octet-stream' : types[extname(name)];
    if (!pathname.startsWith(path) || !type || !/^[\w./-]+$/.test(name) || name.includes('..')) return refuse(404);
    const bytes = await readFile(join(folder, name)).catch(() => null);
    if (!bytes) return refuse(404);
    if (beforeSend) await beforeSend(name);
    response.writeHead(200, { ...headers, 'Content-Type': type, 'Content-Length': bytes.length });
    response.end(request.method === 'HEAD' ? undefined : bytes);
  });
  await new Promise((resolve, reject) => server.once('error', reject).listen(port, '127.0.0.1', resolve));
  return {
    url: `http://127.0.0.1:${server.address().port}${path}`,
    close() {
      server.closeAllConnections();
      return new Promise(resolve => server.close(resolve));
    },
  };
}

// リンクをたどった先のフォルダで動かしても合うように、実際のパスで比べる。
if (import.meta.filename === realpathSync(process.argv[1])) {
  console.log((await serve({ port: 7388 })).url);
}
