// 組み立てた配布物を非公開の配布物のリポジトリへ積み、公開リポジトリの pages.yml で Pages へ配る。ユーザーの承認のあとに、人が動かす。
//   node tools/deploy-pages.mjs <組み立てたフォルダ> --repo <所有者/名前>            確かめるだけ。何も送らない
//   node tools/deploy-pages.mjs <組み立てたフォルダ> --repo <所有者/名前> --publish  積んで配る
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { realpathSync } from 'node:fs';
import { cp, mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const root = resolve(import.meta.dirname, '..');
const CODE = 'paradox-rally-88';

// 一覧に無いファイル、壊れたファイル、権利の確認が済んでいない pak があれば止まる。
export async function checkSite(site, rules) {
  const html = await readFile(join(site, 'index.html'), 'utf8');
  const name = html.match(/name="pr88-manifest" content="\.\/(manifest\.([a-f0-9]{64})\.json)"/);
  if (!name) throw Error('配布一覧の印がありません。package-pages.mjs で組み立ててください');
  const digest = bytes => createHash('sha256').update(bytes).digest('hex');
  const raw = await readFile(join(site, name[1]));
  if (digest(raw) !== name[2]) throw Error('配布一覧が一致しません');
  const { files, runtime, extra = [] } = JSON.parse(raw);
  const known = new Set(['index.html', '.nojekyll', name[1]]);
  for (const row of [...files, ...runtime, ...extra]) {
    if (digest(await readFile(join(site, row.file))) !== row.sha256) throw Error('中身が配布一覧と一致しません ' + row.file);
    known.add(row.file);
  }
  for (const entry of await readdir(site, { recursive: true, withFileTypes: true })) {
    const path = join(entry.parentPath, entry.name).slice(resolve(site).length + 1).replaceAll('\\', '/');
    if (!entry.isDirectory() && (!entry.isFile() || !known.has(path))) throw Error('配布一覧に無いファイル ' + path);
  }
  for (const row of files) {
    if (!rules.assets.some(ok => ok.name === row.source && ok.sha256 === row.sha256)) {
      throw Error('data/release.json で権利の確認が済んでいない pak ' + row.source);
    }
  }
  const approvedExtra = Array.isArray(rules.extra) ? rules.extra : [];
  for (const row of extra) {
    if (row.file !== 'bgm.ogg' || !approvedExtra.some(ok => ok.name === row.file && ok.sha256 === row.sha256)) {
      throw Error('data/release.json で権利の確認が済んでいない extra ' + row.file);
    }
  }
  return { files: known.size, assets: files.length };
}

async function main() {
  const [, , folder, ...args] = process.argv;
  const at = args.indexOf('--repo'), repo = at < 0 ? '' : args[at + 1];
  if (!folder || !/^[\w.-]+\/[\w.-]+$/.test(repo ?? '')) throw Error('<組み立てたフォルダ> --repo <所有者/名前> [--publish]');
  if (repo.split('/')[1].toLowerCase() === CODE) throw Error('コードのリポジトリには配布物を積まない');
  const run = (command, list, cwd = root) => execFileSync(command, list, { cwd, encoding: 'utf8' }).trim();
  const site = resolve(folder);
  // 手元で書き換えただけの一覧は信じない。main に入った物と比べる。
  run('git', ['fetch', '--quiet', 'origin', 'main']);
  const rules = JSON.parse(run('git', ['show', 'origin/main:data/release.json']).replace(/^\uFEFF/, ''));
  const result = await checkSite(site, rules);
  const info = JSON.parse(run('gh', ['repo', 'view', repo, '--json', 'visibility,defaultBranchRef']));
  if (info.visibility !== 'PRIVATE') throw Error('配布物のリポジトリは非公開にしてください');
  const branch = info.defaultBranchRef?.name || 'main';
  console.log(`確認済み: ${result.files} ファイル、pak ${result.assets} 個 → ${repo} (${branch})`);
  if (!args.includes('--publish')) return console.log('何も送っていません。承認のあとに --publish を付けてください。');

  const temp = await mkdtemp(join(tmpdir(), 'pr88-deploy-'));
  try {
    const clone = join(temp, 'repo');
    run('gh', ['repo', 'clone', repo, clone, '--', '--depth', '1', '--quiet']);
    await rm(join(clone, 'site'), { recursive: true, force: true });
    await rm(join(clone, '.github'), { recursive: true, force: true });
    await cp(site, join(clone, 'site'), { recursive: true });
    run('git', ['config', 'core.autocrlf', 'false'], clone);
    const authorName = (() => { try { return run('git', ['config', 'user.name']); } catch { return ''; } })();
    const authorEmail = (() => { try { return run('git', ['config', 'user.email']); } catch { return ''; } })();
    if (authorName) run('git', ['config', 'user.name', authorName], clone);
    if (authorEmail) run('git', ['config', 'user.email', authorEmail], clone);
    run('git', ['add', '--all', '--force'], clone);
    if (run('git', ['status', '--porcelain'], clone)) {
      run('git', ['commit', '--quiet', '-m', '配布物 ' + run('git', ['rev-parse', '--short', 'HEAD'])], clone);
      run('git', ['push', '--quiet', 'origin', 'HEAD:' + branch], clone);
    }
    const sha = run('git', ['rev-parse', 'HEAD'], clone);
    const pagesRepo = `${repo.split('/')[0]}/${CODE}`;
    run('gh', ['workflow', 'run', 'pages.yml', '--repo', pagesRepo, '--ref', 'main', '-f', 'sha=' + sha]);
    console.log(`配る作業を始めました。${sha}\n結果: gh run list --repo ${pagesRepo} --workflow pages.yml`);
  } finally {
    await rm(temp, { recursive: true, force: true });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  main().catch(error => { console.error(error.message); process.exitCode = 1; });
}
