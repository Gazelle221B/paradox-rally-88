// 手元のサーバー。127.0.0.1 だけで聞く。 npm run serve
import { realpathSync } from 'node:fs';
import { access, lstat, readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('../dist/', import.meta.url));

const types = {
  '.html': 'text/html; charset=utf-8', '.css': 'text/css; charset=utf-8', '.js': 'text/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8', '.svg': 'image/svg+xml', '.wasm': 'application/wasm',
  '.txt': 'text/plain; charset=utf-8',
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

export async function serve({ folder = dist, port = 0, path = '/', headers = isolation, beforeSend, songs } = {}) {
  await access(join(folder, 'index.html')).catch(() => {
    throw Error(`${folder} に index.html が無い。先に ./tools/build-web.ps1 を動かす`);
  });
  // 手元の曲、掛け声、描画素材を指定した場所から読む。dist と配布一覧はそのまま。
  const local = new Map();
  if (songs) {
    const index = await readFile(join(folder, 'index.html'), 'utf8');
    if (!index.includes('</head>') || index.includes('name="pr88-manifest"')) {
      throw Error('手元でビルドした dist を指定してください');
    }
    let tags = '';
    for (const file of ['song-eighties.pak', 'song-ancient.pak']) {
      const input = join(songs, file);
      const stat = await lstat(input).catch(error => { if (error.code === 'ENOENT') return null; throw error; });
      if (!stat) continue;
      if (!stat.isFile() || stat.size > 12_000_000 || stat.size === 0) throw Error('曲のファイルを確認してください ' + file);
      local.set('assets/' + file, await readFile(input));
    }
    const songCount = ['song-eighties.pak', 'song-ancient.pak'].filter(file => local.has('assets/' + file)).length;
    if (songCount === 1) throw Error('曲は2曲とも指定してください');
    if (songCount === 2) {
      tags += '<meta name="pr88-local-songs" content="1">';
      // 後から読む曲とジュークボックス用の全曲は、ある分だけ配る。
      const extra = [];
      for (const id of [
        'nearfuture', 'modern', 'future',
        'hinrg', 'eighties-ja', 'hinrg-ja', 'citypop', 'citypop-ja', 'aor', 'aor-ja',
        'ancient2',
        'nearfuture-ja', 'synthwave', 'synthwave-ja', 'vaporwave', 'vaporwave-ja',
        'ukgarage', 'eurobeat', 'futurefunk', 'jerseyclub',
        'electroclash', 'happyhardcore', 'ambientjungle',
        'medieval', 'earlymodern',
      ]) {
        const input = join(songs, `song-${id}.pak`);
        const stat = await lstat(input).catch(error => { if (error.code === 'ENOENT') return null; throw error; });
        if (!stat) continue;
        if (!stat.isFile() || stat.size > 12_000_000 || stat.size === 0) throw Error('曲のファイルを確認してください ' + id);
        local.set(`assets/song-${id}.pak`, await readFile(input));
        extra.push(id);
      }
      if (extra.length) tags += `<meta name="pr88-local-extra" content="${extra.join(',')}">`;
    }
    // 声は手元だけ。配布用の一覧には加えない。
    const companion = join(songs, 'companion.pak');
    const stat = await lstat(companion).catch(error => { if (error.code === 'ENOENT') return null; throw error; });
    if (stat) {
      if (!stat.isFile() || stat.size > 12_000_000 || stat.size === 0) throw Error('相棒のファイルを確認してください');
      local.set('assets/companion.pak', await readFile(companion));
      tags += '<meta name="pr88-local-calls" content="1">';
    }
    const bundles = [
      ['night', ['car-2', 'era-1980']],
      ['expedition', ['era-ancient', 'buddy-default']],
    ];
    for (const [tag, ids] of bundles) for (const suffix of ['', '-hi']) {
      const pair = ids.map(id => id + suffix + '.pak');
      let count = 0;
      for (const file of pair) {
        const input = join(songs, file);
        const stat = await lstat(input).catch(error => { if (error.code === 'ENOENT') return null; throw error; });
        if (!stat) continue;
        if (!stat.isFile() || stat.size <= 0 || stat.size > 48 * 1024 * 1024) throw Error('景色のファイルを確認してください ' + file);
        local.set('assets/' + file, await readFile(input));
        count++;
      }
      if (count === 1) throw Error(tag === 'night' ? '車と景色は両方指定してください' : '古代と相棒は両方指定してください');
      if (count === 2) tags += `<meta name="pr88-local-${tag}${suffix}" content="1">`;
    }
    if (local.has('assets/era-ancient.pak') && !local.has('assets/car-2.pak')) throw Error('先に車と街を指定してください');
    if (local.has('assets/era-ancient-hi.pak') && !local.has('assets/era-ancient.pak')) throw Error('古代と相棒の基本データがありません');
    local.set('index.html', Buffer.from(index.replace('</head>', tags + '</head>')));
  }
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
    const bytes = local.get(name) ?? await readFile(join(folder, name)).catch(() => null);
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
  const args = process.argv.slice(2);
  if (args.length && (args.length !== 2 || args[0] !== '--songs' || !args[1])) {
    throw Error('node tools/serve.mjs [--songs <pak のフォルダ>]');
  }
  console.log((await serve({ port: 7388, songs: args[1] })).url);
}
