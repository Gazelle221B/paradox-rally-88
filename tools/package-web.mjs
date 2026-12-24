// dist/ を、下の一覧のファイルだけで作り直す。
import { build } from 'esbuild';
import { realpathSync } from 'node:fs';
import { lstat, mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));

export async function packageWeb({ pkg = join(root, 'web/pkg'), dist = join(root, 'dist') } = {}) {
  // 作り直せるのは、このリポジトリの dist/ と、試験用 pkg/ の隣の dist/ だけ。
  dist = resolve(dist);
  if (dist !== join(root, 'dist') && dist !== join(dirname(resolve(pkg)), 'dist')) {
    throw Error('出力先が dist/ ではない');
  }
  const previous = await lstat(dist).catch(error => {
    if (error.code !== 'ENOENT') throw error;
  });
  if (previous && !previous.isDirectory()) throw Error('dist/ が通常のフォルダではない');
  const files = new Map();
  for (const name of ['index.html', 'style.css', 'icon.svg', 'manifest.json', 'pr88-sw.js', 'audio-worklet.js']) {
    files.set(name, await readFile(join(root, 'web', name)));
  }

  const { outputFiles } = await build({
    absWorkingDir: root, entryPoints: ['web/pages-start.js', 'web/bridge.js'], outdir: 'dist', write: false,
    bundle: true, format: 'esm', target: 'es2022', charset: 'utf8', external: ['./bridge.js', './pkg/pr88.js'],
  });
  for (const { path, contents } of outputFiles) files.set(basename(path), contents);

  const glue = await readFile(join(pkg, 'pr88.js'), 'utf8').catch(() => {
    throw Error(`${pkg} に pr88.js が無い。先に ./tools/build-web.ps1 を動かす`);
  });
  // スレッドを始めるファイルは、フォルダの名前にハッシュが入る。古い物が残っていても写さない。
  const threads = [...glue.matchAll(/from '\.\/(snippets\/wasm-bindgen-rayon-[0-9a-f]+\/src\/workerHelpers\.no-bundler\.js)'/g)];
  if (threads.length !== 1) throw Error('pr88.js が読むスレッドのファイルが、1つに決まらない');
  files.set('pkg/pr88.js', glue);
  for (const name of ['pr88_bg.wasm', threads[0][1]]) files.set('pkg/' + name, await readFile(join(pkg, name)));

  await rm(dist, { recursive: true, force: true });
  for (const [name, bytes] of files) {
    await mkdir(dirname(join(dist, name)), { recursive: true });
    await writeFile(join(dist, name), bytes);
  }
  return files;
}

// リンクをたどった先のフォルダで動かしても合うように、実際のパスで比べる。
if (import.meta.filename === realpathSync(process.argv[1])) {
  const files = await packageWeb();
  console.log(`dist/ ${files.size} ファイル、wasm ${(files.get('pkg/pr88_bg.wasm').length / 2 ** 20).toFixed(2)} MiB`);
}
