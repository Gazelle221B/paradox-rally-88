import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import { lstat, mkdir, mkdtemp, readFile, readdir, rm, symlink, truncate, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { packagePages, pathsOverlap } from '../tools/package-pages.mjs';
const digest = b => createHash('sha256').update(b).digest('hex');
const worker = 'snippets/wasm-bindgen-rayon-0123456789abcdef/src/workerHelpers.no-bundler.js';
async function fixture(t) {
  const root = await mkdtemp(join(tmpdir(), 'pr88-pages-'));
  t.after(() => rm(root, { recursive: true, force: true }));
  const dist = join(root,'dist'), assets = join(root,'pak'), release = join(root,'release.json'), output = join(root,'site');
  const put = async (name,b='fixture') => { const p=join(dist,name);await mkdir(dirname(p),{recursive:true});await writeFile(p,b); };
  await mkdir(assets);
  for (const name of ['style.css','menu.css','icon.svg','audio-worklet.js','pr88-sw.js']) await put(name);
  await put('index.html','<head><link href="./style.css"><link href="./menu.css"><script src="./pages-start.js"></script></head>');
  await put('pages-start.js',"import('./bridge.js'); new URL('pr88-sw.js', location.href)");
  await put('bridge.js',"import './pkg/pr88.js'; new URL('./audio-worklet.js', location.href)");
  await put('pkg/pr88.js',`import { startWorkers } from './${worker}'; new URL('pr88_bg.wasm', import.meta.url);`);
  await put('pkg/pr88_bg.wasm','wasm');await put('pkg/'+worker,'worker');
  await put('dev.js','private');await put('secret.txt','private');
  const rules={v:1,assets:[]};
  const save=()=>writeFile(release,JSON.stringify(rules));await save();
  return {root,dist,assets,release,output,put,rules,save};
}
test('only runtime files are included with hashes and rewritten references',async t=>{
  const f=await fixture(t);const result=await packagePages(f);
  const paths=await readdir(f.output,{recursive:true});
  assert.ok(!paths.includes('dev.js')&&!paths.includes('secret.txt'));
  const html=await readFile(join(f.output,'index.html'),'utf8');
  assert.ok(html.includes(result.manifestFile));
  const m=JSON.parse(await readFile(join(f.output,result.manifestFile),'utf8'));
  assert.equal(m.runtime.length,10);
  for(const row of m.runtime){const bytes=await readFile(join(f.output,row.file));assert.equal(digest(bytes),row.sha256);assert.equal(bytes.length,row.bytes);if(!['index.html','pr88-sw.js'].includes(row.name))assert.ok(row.file.includes(row.sha256));}
  const find=n=>m.runtime.find(r=>r.name===n).file;
  assert.ok((await readFile(join(f.output,'index.html'),'utf8')).includes(find('menu.css')));
  const glue=await readFile(join(f.output,find('pkg/pr88.js')),'utf8');
  assert.ok(glue.includes(find('pkg/pr88_bg.wasm').slice(4)));
  assert.ok(glue.includes(find('pkg/'+worker).slice(4)));
  assert.ok((await readFile(join(f.output,find('bridge.js')),'utf8')).includes(find('pkg/pr88.js')));
  assert.ok((await readFile(join(f.output,find('pages-start.js')),'utf8')).includes(find('bridge.js')));
  await assert.rejects(packagePages(f),/既にあります/);
});
test('pak requires an explicit approval matching the exact bytes',async t=>{
  const f=await fixture(t);const bytes=Buffer.from('fake pak');await writeFile(join(f.assets,'song-test.pak'),bytes);
  await assert.rejects(packagePages(f),/一覧に無い/);
  f.rules.assets.push({name:'song-test.pak',sha256:digest(bytes),bytes:bytes.length,checked:'2026-12-24',issue:'#48',initial:true});await f.save();
  const result=await packagePages(f);const [asset]=result.manifest.files;
  assert.equal(asset.name,'song-test');assert.equal(asset.source,'song-test.pak');
  assert.equal(digest(await readFile(join(f.output,asset.file))),asset.sha256);
});
test('invalid approval, content changes and size mismatch fail before creating output',async t=>{
  const f=await fixture(t);await writeFile(join(f.assets,'song-test.pak'),'fake');
  const row={name:'song-test.pak',sha256:'0'.repeat(64),bytes:4,checked:'2026-12-24',issue:'#48',initial:true};f.rules.assets=[row];await f.save();
  await assert.rejects(packagePages(f),/ハッシュ/);
  row.sha256=digest('fake');row.issue='';await f.save();await assert.rejects(packagePages(f),/権利/);
  row.issue='#48';row.bytes=5;await f.save();await assert.rejects(packagePages(f),/大きさ/);
  await assert.rejects(lstat(f.output),{code:'ENOENT'});
});
test('file size budgets reject oversized inputs without reading them',async t=>{
  const f=await fixture(t);await truncate(join(f.dist,'pkg/pr88_bg.wasm'),7_000_001);
  await assert.rejects(packagePages(f),/予算/);await assert.rejects(lstat(f.output),{code:'ENOENT'});
});
test('development wasm and overlapping output are rejected',async t=>{
 const f=await fixture(t);await assert.rejects(packagePages({...f,output:join(f.dist,'nested')}),/重な/);
 await f.put('pkg/pr88.js',`import './${worker}'; apply_tuning(`);
 await assert.rejects(packagePages(f),/開発用/);
});
test('linked runtime files and asset directories are never followed',async t=>{
 const f=await fixture(t);const outside=join(f.root,'outside');await mkdir(outside);await writeFile(join(outside,'payload'),'private');
 await rm(join(f.dist,'pkg'),{recursive:true});await symlink(outside,join(f.dist,'pkg'),'junction');
 await assert.rejects(packagePages(f),/通常/);
 await rm(join(f.dist,'pkg'));await mkdir(join(f.dist,'pkg'));await f.put('pkg/pr88.js',`import {x} from './${worker}';`);await f.put('pkg/pr88_bg.wasm','wasm');await f.put('pkg/'+worker,'worker');
 await rm(f.assets,{recursive:true});await symlink(outside,f.assets,'junction');
 await assert.rejects(packagePages(f),/通常/);
});
test('the combined runtime budget is checked after rewriting',async t=>{
  const f=await fixture(t);
  await f.put('style.css',Buffer.alloc(3_600_000));
  await f.put('icon.svg',Buffer.alloc(3_600_000));
  await assert.rejects(packagePages(f),/予算/);
  await assert.rejects(lstat(f.output),{code:'ENOENT'});
});
test('each song and the combined initial load have separate budgets',async t=>{
  const f=await fixture(t);
  const song=join(f.assets,'song-test.pak');await writeFile(song,'x');await truncate(song,12_000_001);
  f.rules.assets=[{name:'song-test.pak',sha256:'0'.repeat(64),bytes:12_000_001,checked:'2026-12-24',issue:'#48',initial:true}];await f.save();
  await assert.rejects(packagePages(f),/予算/);
  await rm(song);
  const data=Buffer.alloc(20_000_000), sha256=digest(data);
  f.rules.assets=[];
  for(const id of ['a','b','c']){
    const name='era-'+id+'.pak';await writeFile(join(f.assets,name),data);
    f.rules.assets.push({name,sha256,bytes:data.length,checked:'2026-12-24',issue:'#48',initial:true});
  }
  await f.save();await assert.rejects(packagePages(f),/予算/);
  await assert.rejects(lstat(f.output),{code:'ENOENT'});
});

test('path overlap follows component boundaries and different Windows volumes', () => {
  assert.equal(pathsOverlap('/work/input', '/work/input/output'), true);
  assert.equal(pathsOverlap('/work/input', '/work/..input'), false);
  assert.equal(pathsOverlap('/work/input', '/work/input2'), false);
  if (process.platform === 'win32') {
    assert.equal(pathsOverlap('D:/work/input', 'G:/work/output'), false);
    assert.equal(pathsOverlap('D:/work/input', 'd:/work/input/output'), true);
  }
});

test('CLI creates a release and emits its manifest summary', async t => {
  const f = await fixture(t);
  const child = spawnSync(process.execPath, [fileURLToPath(new URL('../tools/package-pages.mjs', import.meta.url)), f.output,
    '--dist', f.dist, '--assets', f.assets, '--release', f.release], { encoding: 'utf8' });
  assert.equal(child.status, 0, child.stderr);
  const result = JSON.parse(child.stdout);
  assert.equal(result.output, f.output);
  assert.ok((await lstat(join(f.output, result.manifestFile))).isFile());
});
