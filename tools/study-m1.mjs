// 初見専用の5枠。先頭のファイルが参考記録でも2回目と入れ替えない。
import { realpathSync } from 'node:fs';
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { analyze, quantile } from './measure-m1.mjs';

// 測定した順に並べる。
export async function reportFiles(directory) {
  let files;
  try {
    files = await readdir(directory);
  } catch (error) {
    if (error.code === 'ENOENT') return [];
    throw error;
  }
  const reports = [];
  for (const file of files) {
    const native = /^m1-(\d+)-\d+-(\d+)\.json$/.exec(file);
    const web = /^pr88-m1-(\d+)\.json$/.exec(file);
    if (native) reports.push({ file, time: BigInt(native[1]), serial: Number(native[2]) });
    else if (web) reports.push({ file, time: BigInt(web[1]) * 1000000n, serial: 0 });
    else if (file.endsWith('.json')) throw Error('計測ファイルの元の名前を確認してください ' + file);
  }
  reports.sort((a, b) => a.time === b.time ? a.serial - b.serial : a.time < b.time ? -1 : 1);
  return reports.map(r => r.file);
}

export async function study(root) {
  const players = [], reports = [], races = [], warps = [];
  const seen = new Set();
  for (let id = 1; id <= 5; id++) {
    const dir = join(root, String(id), 'reports');
    const [file] = await reportFiles(dir);
    if (!file) {
      players.push({ id, status: '未測定' });
      continue;
    }
    const path = realpathSync(join(dir, file));
    if (seen.has(path)) throw Error('同じ計測を2人分には使えません');
    seen.add(path);
    const report = JSON.parse(await readFile(path, 'utf8'));
    reports.push(report);
    races.push({ firstAttempt: id });
    players.push({ id, file });
  }
  const result = analyze(reports, { races });
  for (const [i, race] of result.races.entries()) {
    const player = players[races[i].firstAttempt - 1];
    if (!race.first_attempt) {
      player.status = '集計対象外';
      continue;
    }
    player.status = race.first_three ? '3台連結' : '未達';
    player.first_three = race.first_three;
    player.warps = race.finished && race.laps.length === 5 ? race.warps : null;
    if (player.warps !== null) warps.push(player.warps);
  }
  return { players, first_attempts: result.first_attempts,
    warp_median: warps.length === 5 ? quantile(warps, .5) : null, warnings: result.warnings };
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    if (process.argv.length !== 3) throw Error('node tools/study-m1.mjs local/study');
    console.log(JSON.stringify(await study(process.argv[2]), null, 2));
  } catch (e) {
    console.error(e.message);
    process.exitCode = 1;
  }
}
