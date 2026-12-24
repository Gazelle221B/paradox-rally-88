// 配布物に入る部品のライセンスを集める。 node tools/notices.mjs <出力先>
import { execFileSync } from 'node:child_process';
import { readdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

const output = process.argv[2];
if (!output) throw Error('出力先を指定してください');
const { packages, resolve } = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked',
  '--filter-platform', 'wasm32-unknown-unknown'], { encoding: 'utf8', maxBuffer: 1 << 28, cwd: join(import.meta.dirname, '..') }));
const byId = new Map(packages.map(p => [p.id, p])), nodes = new Map(resolve.nodes.map(n => [n.id, n]));
// 本体から、試験用とビルド用を除いてたどる。
const seen = new Set(), queue = [packages.find(p => p.name === 'pr88' && !p.source).id];
while (queue.length) {
  const id = queue.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some(k => k.kind === null)) queue.push(dep.pkg);
}
const list = [...seen].map(id => byId.get(id)).filter(p => p.source).sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
const texts = new Map(), missing = [];
for (const p of list) {
  if (!p.license) throw Error('ライセンスの記載がありません ' + p.name);
  const folder = dirname(p.manifest_path);
  const files = (await readdir(folder)).filter(name => /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(name) && !/\.(rs|toml)$/.test(name)).sort();
  let count = 0;
  for (const name of files) {
    const text = (await readFile(join(folder, name), 'utf8').catch(() => '')).replaceAll('\r\n', '\n').trim();
    if (!text) continue;
    count++;
    texts.set(text, [...(texts.get(text) ?? []), `${p.name} ${p.version}`]);
  }
  if (!count) missing.push(p.name);
}
let out = 'PARADOX RALLY 88 - third-party notices\n\n';
out += 'This game includes the Rust standard library (MIT OR Apache-2.0, https://github.com/rust-lang/rust) and these crates:\n\n';
for (const p of list) out += `${p.name} ${p.version} - ${p.license}${p.repository ? ' - ' + p.repository : ''}${missing.includes(p.name) && p.authors.length ? ' - ' + p.authors.join(', ') : ''}\n`;
for (const [text, users] of texts) out += `\n${'='.repeat(72)}\n${users.join(', ')}\n${'='.repeat(72)}\n\n${text}\n`;
await writeFile(output, out);
console.log(`ライセンスの一覧 ${list.length} 部品、本文 ${texts.size} 種類、本文の無い部品: ${missing.join(', ') || 'なし'}`);
