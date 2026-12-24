// 2回目の Fun Test(M5 の判断)。機械の記録と、係の人の観察メモを並べて、範囲の表と比べる。
// 人の反応は、メモに書かれたものだけを数える。5人そろうまで合否を出さない。
import { realpathSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { analyze, quantile } from './measure-m1.mjs';
import { reportFiles, study } from './study-m1.mjs';

const PLAYERS = 5;
const TEN_MINUTES = 600;
const YES_NO = ['laughed_after_link', 'reacted_to_lean', 'replayed_unasked', 'explained_difference'];

async function readNotes(file) {
  let text;
  try {
    text = await readFile(file, 'utf8');
  } catch (error) {
    if (error.code === 'ENOENT') return {};
    throw error;
  }
  const notes = JSON.parse(text.replace(/^\uFEFF/, ''));
  for (const key of Object.keys(notes)) {
    if (![...YES_NO, 'unintended_smashes', 'memo'].includes(key)) throw Error(`${file}: 知らない項目 ${key}`);
  }
  for (const key of YES_NO) {
    if (![true, false, null, undefined].includes(notes[key])) throw Error(`${file}: ${key} は true、false、null のどれかにしてください`);
  }
  const smashes = notes.unintended_smashes;
  if (smashes != null && !(Number.isInteger(smashes) && smashes >= 0)) throw Error(`${file}: unintended_smashes は0以上の整数か null にしてください`);
  return notes;
}
function played(report) {
  const { settings } = report;
  return settings.pilot === false && settings.scene === 'arcade' && !settings.adjusted
    && (settings.changes == null || settings.changes === '{}')
    && !report.reference && !report.dropped_events && report.laps.length > 0;
}
const seconds = lap => lap.elapsed_ticks == null ? null : lap.elapsed_ticks / lap.hz;

// 走っていた時間だけを足して、10分のうちに3台つながったかを見る。カウントや結果画面の時間は入らない。
export function threeWithinTenMinutes(reports) {
  let before = 0;
  for (const report of reports) {
    const { laps } = analyze([report]).races[0];
    for (const [i, lap] of laps.entries()) {
      if (lap.first_three_seconds !== null) return before + lap.first_three_seconds <= TEN_MINUTES;
      const time = seconds(report.laps[i]);
      if (time === null) return null;
      before += time;
      if (before > TEN_MINUTES) return false;
    }
  }
  return reports.length ? false : null;
}
// 最後まで走った2レースだけを比べる。途中でやめたレースは、走った長さが違う。
function linkedGrew(reports) {
  const [first, second] = reports;
  if (![first, second].every(r => r?.finished && r.laps.length === 5)) return null;
  const [a, b] = analyze([first, second]).races.map(race => race.laps.reduce((n, lap) => n + lap.linked_seconds, 0));
  return b > a;
}
function count(label, values, need) {
  const known = values.filter(v => v !== null);
  const yes = known.filter(Boolean).length;
  return { label, yes, measured: known.length, need, passed: known.length === PLAYERS ? yes >= need : null };
}
function middle(label, values, ok, need) {
  const known = values.filter(v => v !== null);
  const median = known.length === PLAYERS ? quantile(known, .5) : null;
  return { label, median, measured: known.length, need, passed: median === null ? null : ok(median) };
}
export async function judge(root) {
  const first = await study(root);
  const players = [];
  for (let id = 1; id <= PLAYERS; id++) {
    const dir = join(root, String(id), 'reports');
    const files = await reportFiles(dir);
    const all = await Promise.all(files.map(async f => JSON.parse(await readFile(join(dir, f), 'utf8'))));
    // 数えられないレースが混ざると、何レース目かも、合計の時間も分からなくなる。
    const usable = all.every(played);
    const notes = await readNotes(join(root, String(id), 'notes.json'));
    const machine = first.players[id - 1];
    players.push({ id, races: all.length, usable,
      ...Object.fromEntries(YES_NO.map(key => [key, notes[key] ?? null])),
      unintended_smashes: notes.unintended_smashes ?? null,
      first_race_three: machine.first_three === undefined ? null : machine.first_three !== null,
      first_race_warps: machine.warps ?? null,
      three_in_ten_minutes: usable ? threeWithinTenMinutes(all) : null,
      linked_more_in_second: usable ? linkedGrew(all) : null });
  }
  const of = key => players.map(p => p[key]);
  const questions = [
    count('連ねて歌わせることが、説明なしでも笑えて熱い(最初の連結から60秒以内の声か笑い)', of('laughed_after_link'), 3),
    count('相棒が乗り出した瞬間に、声か笑いが出る', of('reacted_to_lean'), 3),
    count('ワープの落差で、もう1回走りたくなる(頼まれずに走り直した)', of('replayed_unasked'), 3)];
  const numbers = [
    count('10分のうちに OVERDRIVE へ入る', of('three_in_ten_minutes'), 4),
    middle('1レース目のワープの成功(中央値)', of('first_race_warps'), n => n >= 3, '3周以上'),
    count('連結とスマッシュの違いを自分の言葉で言える', of('explained_difference'), 3),
    middle('狙っていないスマッシュ(1レースあたり、中央値)', of('unintended_smashes'), n => n <= 1, '1回以下')];
  const results = questions.map(q => q.passed);
  const verdict = results.includes(null) ? '未測定' : results.every(Boolean) ? '3問とも合格' : '不合格の問いあり';
  return { verdict, questions, numbers,
    reference: [count('1レース目に3台連結(M1 の完了条件)', of('first_race_three'), 4),
      { label: '2レース目に連結の時間が増えた人', yes: of('linked_more_in_second').filter(Boolean).length,
        measured: of('linked_more_in_second').filter(v => v !== null).length }],
    players, warnings: first.warnings };
}
export function table(result) {
  const word = passed => passed === null ? '未測定' : passed ? '合格' : '不合格';
  const row = r => `| ${r.label} | ${'median' in r ? r.median ?? '—' : `${r.yes}人`}(${r.measured}人測定) | ${typeof r.need === 'number' ? `5人中${r.need}人` : r.need ?? '参考'} | ${'passed' in r ? word(r.passed) : '—'} |`;
  const head = '| 見るもの | 結果 | 合格の線 | 判定 |\n|---|---|---|---|';
  return [`**${result.verdict}**`, '', head, ...result.questions.map(row), '', head,
    ...result.numbers.map(row), ...result.reference.map(row),
    ...(result.warnings.length ? ['', ...result.warnings.map(w => `- ${w}`)] : [])].join('\n');
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    const args = process.argv.slice(2), json = args.includes('--json');
    const [root, extra] = args.filter(a => a !== '--json');
    if (!root || extra) throw Error('node tools/study-m5.mjs local/study-m5 [--json]');
    const result = await judge(root);
    console.log(json ? JSON.stringify(result, null, 2) : table(result));
  } catch (e) {
    console.error(e.message);
    process.exitCode = 1;
  }
}