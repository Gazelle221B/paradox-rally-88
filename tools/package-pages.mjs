// Assemble a new, local release directory. This tool never deploys it.
import { realpathSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { lstat, mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { dirname, isAbsolute, join, parse, relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { PAIRS } from '../web/shelf.js';

const root = resolve(import.meta.dirname, '..');
const MB = 1_000_000;
const hash = bytes => createHash('sha256').update(bytes).digest('hex');
const hashed = (name, bytes) => {
  const p = parse(name);
  return (p.dir ? p.dir + '/' : '') + p.name + '.' + hash(bytes) + p.ext;
};
async function regular(path, directory = false) {
  path = resolve(path);
  const parents = [];
  for (let p = path; ; p = dirname(p)) {
    parents.unshift(p);
    if (p === dirname(p)) break;
  }
  for (const p of parents) {
    const info = await lstat(p);
    if (info.isSymbolicLink() || (p !== path || directory ? !info.isDirectory() : !info.isFile())) {
      throw Error('通常のファイルかフォルダではありません ' + p);
    }
  }
  return lstat(path);
}
async function bytesAt(base, name, limit) {
  const path = join(base, name);
  const stat = await regular(path);
  if (stat.size > limit) throw Error('大きさの予算を超えました ' + name);
  return readFile(path);
}
function assetBudget(name) {
  if (name === 'core.pak') return 2 * MB;
  if (name.endsWith('-hi.pak')) return 48 * MB;
  if (name === 'companion.pak' || name.startsWith('song-')) return 12 * MB;
  if (name.startsWith('era-')) return 24 * MB;
  if (name.startsWith('car-')) return 10 * MB;
  if (name.startsWith('buddy-')) return 5 * MB;
  throw Error('pak の種類が不明です ' + name);
}

export function pathsOverlap(a, b) {
  const outside = p => isAbsolute(p) || p === '..' || p.startsWith('../') || p.startsWith('..\\');
  return !outside(relative(a, b)) || !outside(relative(b, a));
}

export async function packagePages({ dist = join(root, 'dist'), assets = join(root, 'local/pak'),
  release = join(root, 'data/release.json'), bgm, output } = {}) {
  if (!output) throw Error('新しい出力先を指定してください');
  dist = resolve(dist); assets = resolve(assets); output = resolve(output);
  await regular(dist, true);
  await regular(dirname(output), true);
  if (await lstat(output).catch(e => { if (e.code !== 'ENOENT') throw e; })) throw Error('出力先は既にあります');
  for (const input of [dist, assets, ...(bgm ? [resolve(bgm)] : [])]) {
    if (pathsOverlap(input, output)) throw Error('入力と出力が重なっています');
  }
  await regular(release);
  const rules = JSON.parse((await readFile(release, 'utf8')).replace(/^\uFEFF/, ''));
  if (rules.v !== 1 || !Array.isArray(rules.assets)) throw Error('配布一覧の版か形が不正です');
  const files = new Map(), names = new Map(), records = [];
  const add = (name, bytes, stable = false) => {
    const file = stable ? name : hashed(name, bytes);
    if (files.has(file)) throw Error('ファイル名が重複しています ' + name);
    files.set(file, bytes); names.set(name, file);
    return { name, file, bytes: bytes.length, sha256: hash(bytes) };
  };
  const approved = new Set();
  for (const row of rules.assets) {
    if (!/^(core|companion|(?:song|era|car|buddy)-[a-z0-9-]+)\.pak$/.test(row.name) || approved.has(row.name) ||
        !/^[a-f0-9]{64}$/.test(row.sha256) || !Number.isSafeInteger(row.bytes) || row.bytes <= 0 ||
        !/^\d{4}-\d{2}-\d{2}$/.test(row.checked) || !/^#[1-9]\d*$/.test(row.issue) || typeof row.initial !== 'boolean') {
      throw Error('権利の確認・ハッシュ・大きさの記入が不正です');
    }
    approved.add(row.name);
    const bytes = await bytesAt(assets, row.name, assetBudget(row.name));
    if (bytes.length !== row.bytes || hash(bytes) !== row.sha256) throw Error('pak のハッシュか大きさが一致しません ' + row.name);
    const record = add('assets/' + row.name, bytes);
    records.push({ ...record, name: row.name.slice(0, -4), source: row.name, initial: row.initial });
  }
  // 本体は、この組でしか読まない。片方だけだと、配ったのに画面に出ない。
  const listed = name => approved.has(name + '.pak');
  for (const [a, b] of [...PAIRS, ...PAIRS.map(pair => pair.map(id => id + '-hi')), ['song-eighties', 'song-ancient']]) {
    if (listed(a) !== listed(b)) throw Error(`2つで1組の pak が片方しかありません ${a}, ${b}`);
  }
  for (const name of approved) {
    if (name.endsWith('-hi.pak') && !approved.has(name.replace('-hi.pak', '.pak'))) throw Error('詳細な pak の基本の pak がありません ' + name);
  }
  if (listed('era-ancient') && !listed('car-2')) throw Error('古代と相棒には、車と街の pak も要ります');
  // A stray pak is an error even though it would not be copied.
  const assetStat = await lstat(assets).catch(e => { if (e.code !== 'ENOENT') throw e; });
  if (assetStat) {
    await regular(assets, true);
    for (const entry of await readdir(assets, { withFileTypes: true })) {
      if (entry.isSymbolicLink() || entry.isDirectory()) throw Error('pak の置き場にリンクかサブフォルダがあります');
      if (entry.name.endsWith('.pak') && !approved.has(entry.name)) throw Error('配布一覧に無い pak ' + entry.name);
    }
  }
  const runtime = [];
  const emit = async (name, rewrite = false, stable = false) => {
    let bytes = await bytesAt(dist, name, 7 * MB);
    if (rewrite) {
      let source = bytes.toString('utf8');
      for (const [old, next] of [...names].sort((a,b) => b[0].length - a[0].length)) {
        const from = relative(dirname(name), old).replaceAll('\\', '/');
        const to = relative(dirname(name), next).replaceAll('\\', '/');
        // Only literal references are changed. Generated wasm names use bare relative paths.
        source = source.replaceAll('./' + from, './' + to);
        if (!from.startsWith('..')) source = source.replaceAll("'" + from + "'", "'" + to + "'").replaceAll('"' + from + '"', '"' + to + '"');
      }
      bytes = Buffer.from(source);
    }
    runtime.push(add(name, bytes, stable));
  };
  const glue = (await bytesAt(dist, 'pkg/pr88.js', 7 * MB)).toString('utf8');
  if (glue.includes('apply_tuning(')) throw Error('開発用ビルドは配れません');
  const matches = [...glue.matchAll(/from\s+['"]\.\/(snippets\/wasm-bindgen-rayon-[0-9a-f]+\/src\/workerHelpers\.no-bundler\.js)['"]/g)];
  if (matches.length !== 1) throw Error('スレッドのファイルが1つに決まりません');
  await emit('pkg/pr88_bg.wasm');
  await emit('pkg/' + matches[0][1]);
  await emit('pkg/pr88.js', true);
  for (const name of ['audio-worklet.js', 'icon.svg', 'style.css', 'menu.css']) await emit(name);
  await emit('bridge.js', true);
  await emit('pages-start.js', true);
  await emit('pr88-sw.js', true, true);
  await emit('notices.txt', false, true);
  const extra = [];
  if (bgm) {
    const bgmPath = resolve(bgm);
    if (!bgmPath.toLowerCase().endsWith('.ogg')) throw Error('BGM は .ogg ファイルにしてください');
    const approvedExtra = Array.isArray(rules.extra) ? rules.extra.find(row => row.name === 'bgm.ogg') : null;
    if (!approvedExtra || !/^[a-f0-9]{64}$/.test(approvedExtra.sha256) ||
        !Number.isSafeInteger(approvedExtra.bytes) || approvedExtra.bytes <= 0 ||
        !/^\d{4}-\d{2}-\d{2}$/.test(approvedExtra.checked) || !/^#[1-9]\d*$/.test(approvedExtra.issue)) {
      throw Error('data/release.json の extra で bgm.ogg の権利確認が必要です');
    }
    const stat = await regular(bgmPath);
    if (stat.size <= 0 || stat.size > 6 * MB) throw Error('BGM の大きさが予算を超えました');
    const bgmBytes = await readFile(bgmPath);
    if (bgmBytes.length !== approvedExtra.bytes || hash(bgmBytes) !== approvedExtra.sha256) {
      throw Error('bgm.ogg のハッシュか大きさが一致しません');
    }
    extra.push(add('bgm.ogg', bgmBytes, true));
  }
  const manifest = { v: 1, files: records, runtime, ...(extra.length ? { extra } : {}) };
  const manifestRecord = add('manifest.json', Buffer.from(JSON.stringify(manifest) + '\n'));
  let html = (await bytesAt(dist, 'index.html', 7 * MB)).toString('utf8');
  if (!html.includes('</head>')) throw Error('HTML の head がありません');
  for (const [old,next] of names) html = html.replaceAll('./' + old, './' + next);
  html = html.replace('</head>', '<meta name="pr88-manifest" content="./' + manifestRecord.file + '">\n</head>');
  add('index.html', Buffer.from(html), true);
  const extraNames = new Set(extra.map(row => row.file));
  const runtimeBytes = [...files].filter(([name]) => !name.startsWith('assets/') && !extraNames.has(name)).reduce((sum,[,b]) => sum + b.length, 0);
  const totalBytes = [...files.values()].reduce((sum,b) => sum + b.length, 0);
  const initialBytes = runtimeBytes + records.filter(r => r.initial).reduce((sum,r) => sum + r.bytes, 0);
  if (runtimeBytes > 7 * MB || initialBytes > 60 * MB || totalBytes > 700 * MB) throw Error('大きさの予算を超えました');
  // All validation finishes before reserving a fresh output directory.
  await mkdir(output);
  for (const [name, bytes] of files) {
    await mkdir(dirname(join(output, name)), { recursive: true });
    await writeFile(join(output, name), bytes, { flag: 'wx' });
  }
  await writeFile(join(output, '.nojekyll'), '', { flag: 'wx' });
  return { manifest, manifestFile: manifestRecord.file, runtimeBytes, initialBytes, totalBytes };
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    const [, , output, ...args] = process.argv;
    const options = { output };
    while (args.length) {
      const key = args.shift();
      if (!['--dist', '--assets', '--release', '--bgm'].includes(key) || !args.length) throw Error('不明な引数');
      options[key.slice(2)] = args.shift();
    }
    const result = await packagePages(options);
    console.log(JSON.stringify({ output: resolve(output), ...result }));
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
