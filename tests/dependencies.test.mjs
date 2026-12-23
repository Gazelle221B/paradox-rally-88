// 依存の決まり(docs/TDD.md の「版」と「部品」)を、固定した版の一覧で確かめる。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const read = name => readFile(new URL(`../${name}`, import.meta.url), 'utf8');

const crates = (await read('Cargo.lock')).split('[[package]]').slice(1).map(block => ({
  name: block.match(/^name = "(.+)"$/m)[1],
  uses: [...(block.match(/^dependencies = \[([^\]]*)\]/m)?.[1] ?? '').matchAll(/^ "([^" ]+)/gm)].map(m => m[1]),
}));

function only(name, allowed) {
  const crate = crates.find(c => c.name === name);
  assert.ok(crate, `${name} が Cargo.lock に無い`);
  assert.deepEqual(crate.uses.filter(d => !allowed.includes(d)), [], `${name} が使ってよい物は ${allowed.join('、')} だけ`);
}

test('走りの計算と音は、互いも、描画も、機器も使わない', () => {
  only('rally', ['libm', 'serde', 'serde_json']);
  only('sound', ['lewton', 'serde_json', 'rustfft']);
});

test('入れないと決めた crate が、間接にも入っていない', () => {
  const refused = ['rapier3d', 'hecs', 'rkyv', 'egui', 'gilrs', 'wasm-opt'];
  assert.deepEqual(crates.map(c => c.name).filter(n => refused.includes(n)), []);
});

test('外枠の依存に、通信の部品が入っていない', async () => {
  const { packages } = JSON.parse(await read('package-lock.json'));
  const names = Object.keys(packages).map(path => path.split('node_modules/').at(-1));
  const refused = /^(ws|@tik-choco\/mist(lib|lib-web|sign|vault))$/;
  assert.deepEqual(names.filter(n => refused.test(n)), []);
});
