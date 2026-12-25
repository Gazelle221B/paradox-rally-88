import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { judge, table, threeWithinTenMinutes } from '../tools/study-m5.mjs';

function race({ three = 20, linked = 30, warps = 4, laps = 5, finished = true, ticks = 3600, settings = {} } = {}) {
  return { v: 1, dropped_events: 0, reference: false, finished,
    settings: { scene: 'arcade', pilot: false, assist: 'Easy', car: 2, build: 'test', ...settings },
    laps: Array.from({ length: laps }, (_, i) => ({ lap: i + 1, era: 'y1980', hz: 60, band_width: 2, car_width: 2,
      clean: true, trial: {}, ghosts: [], objects: [], sections: [], elapsed_ticks: ticks,
      points: [{ dist: 0, tick: 0, n: 0 }, { dist: 20000, tick: ticks, n: 0 }],
      events: i || three === null ? [] : [
        { tick: three * 60, s: 1, type: 'traffic', links: 3, linked: 0, smashes: 0, pushes: 0 },
        { tick: (three + linked) * 60, s: 9, type: 'traffic', links: 0, smashes: 0, pushes: 0 }],
      gate: finished || i < laps - 1 ? { time: 60000, total: 300000, success: i < warps } : null })) };
}
const good = { laughed_after_link: true, reacted_to_lean: true, replayed_unasked: true, explained_difference: true, unintended_smashes: 0 };
function folder(t, players) {
  const root = mkdtempSync(join(tmpdir(), 'pr88-m5-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  players.forEach(({ races = [race(), race({ linked: 35 })], notes = good }, i) => {
    const dir = join(root, String(i + 1), 'reports');
    mkdirSync(dir, { recursive: true });
    races.forEach((r, n) => writeFileSync(join(dir, `m1-${1000 + n}-1-0.json`), JSON.stringify(r)));
    if (notes) writeFileSync(join(root, String(i + 1), 'notes.json'), JSON.stringify(notes));
  });
  return root;
}
test('nothing measured is never a pass', async t => {
  const out = await judge(folder(t, []));
  assert.equal(out.verdict, '未測定');
  assert.ok([...out.questions, ...out.numbers].every(q => q.passed === null && q.measured === 0));
  assert.match(table(out), /未測定/);
});
test('five complete sessions pass and keep machine numbers apart from reactions', async t => {
  const out = await judge(folder(t, Array.from({ length: 5 }, () => ({}))));
  assert.equal(out.verdict, '3問とも合格');
  assert.ok(out.numbers.every(n => n.passed === true));
  assert.deepEqual(out.reference.map(r => r.yes), [5, 5]);
  assert.equal(out.numbers[1].median, 4);
});
test('four players leave the verdict open even with enough laughs', async t => {
  const out = await judge(folder(t, Array.from({ length: 4 }, () => ({}))));
  assert.equal(out.verdict, '未測定');
  assert.equal(out.questions[0].yes, 4);
});
test('two of five reactions fail that question', async t => {
  const out = await judge(folder(t, [0, 1, 2, 3, 4].map(i => ({ notes: { ...good, reacted_to_lean: i < 2 } }))));
  assert.equal(out.verdict, '不合格の問いあり');
  assert.deepEqual(out.questions.map(q => q.passed), [true, false, true]);
});
test('reactions are not inferred from driving data', async t => {
  const out = await judge(folder(t, Array.from({ length: 5 }, () => ({ notes: null }))));
  assert.equal(out.verdict, '未測定');
  assert.equal(out.numbers[0].passed, true);
});
test('ten minutes count driving time across races', () => {
  assert.equal(threeWithinTenMinutes([race({ three: null }), race({ three: 20 })]), true);
  assert.equal(threeWithinTenMinutes([race({ three: null }), race({ three: null }), race({ three: 20 })]), false);
  assert.equal(threeWithinTenMinutes([]), null);
});
test('autopilot and unfinished races do not become results', async t => {
  const out = await judge(folder(t, [
    { races: [race({ settings: { pilot: true } })] },
    { races: [race(), race({ finished: false, laps: 2 })] }]));
  assert.equal(out.players[0].three_in_ten_minutes, null);
  assert.equal(out.players[0].first_race_three, null);
  assert.equal(out.players[1].linked_more_in_second, null);
});
test('misspelled or ambiguous notes stop the count', async t => {
  await assert.rejects(judge(folder(t, [{ notes: { laughed: true } }])), /知らない項目/);
  await assert.rejects(judge(folder(t, [{ notes: { reacted_to_lean: 'yes' } }])), /true/);
  await assert.rejects(judge(folder(t, [{ notes: { unintended_smashes: -1 } }])), /0以上/);
});