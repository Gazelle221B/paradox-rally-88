import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, writeFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { spawnSync } from 'node:child_process';
import { analyze, crossing, lineAt, quantile } from '../tools/measure-m1.mjs';
import { study } from '../tools/study-m1.mjs';

function report() {
  return { v: 1, dropped_events: 0, settings: { scene: 'cost', pilot: false, assist: 'Off', car: 2, build: 'test' }, finished: true,
    laps: Array.from({ length: 8 }, (_, i) => ({ lap: i + 1, era: 'y1980', hz: 60, band_width: 2, car_width: 2,
      clean: true, trial: { no_nitro: true, no_slipstream: true, no_drift: true, fixed_ghosts: true, ghosts_shown_only: !!(i % 2) },
      ghosts: [{ line: [[0, 0], [20, 0]] }], objects: [{ s: 10, n: 1, half_width: .3, kind: 'Barrier' }, { s: 15, n: 0, half_width: .3, kind: 'Sign(1)' }],
      points: [{ dist: 0, tick: 0, n: 0 }, { dist: 20000, tick: i % 2 ? 120 : 126, n: 0 }],
      sections: [{ id: 'B', start: 0, length: 20, corner: true }],
      events: i % 2 ? [] : [{ tick: 6, s: 1, type: 'traffic', links: 4, linked: 0, smashes: 0, pushes: 0 }, { tick: 66, s: 10, type: 'traffic', links: 0, broke: null, smashes: 0, pushes: 0 }],
      gate: { time: i % 2 ? 2000 : 2100, total: 16000, success: i !== 7 } })) };
}
test('crossings interpolate forward motion and retain the first crossing after reverse', () => {
  const p = [{ dist: 0, tick: 0 }, { dist: 10000, tick: 60 }, { dist: -20000, tick: 120 }, { dist: 20000, tick: 240 }];
  assert.equal(crossing(p, 5), 30);
  assert.equal(crossing(p, 15), 225);
  assert.equal(crossing(p, 30), null);
  assert.equal(crossing([], 0), null);
  assert.equal(lineAt([[0, 2], [20, 4]], 5), 2.5);
  assert.equal(lineAt([], 3), null);
});
test('median and central-half spread do not reorder observations', () => {
  const v = [9, 1, 3, 5];
  assert.equal(quantile(v, .5), 4);
  assert.equal(quantile(v, .75) - quantile(v, .25), 3.5);
  assert.deepEqual(v, [9, 1, 3, 5]);
  assert.equal(quantile([], .5), null);
});
test('cost discards warmup, measures sections and counts signs correctly', () => {
  const out = analyze([report()]);
  const cost = out.cost[0].sections.find(s => s.id === 'all');
  assert.equal(cost.chain.n, 2);
  assert.equal(cost.alone.n, 2);
  assert.ok(Math.abs(cost.cost_fraction - .05) < 1e-12);
  assert.equal(out.races[0].laps[0].sections[0].linked_seconds, 1);
  assert.equal(out.races[0].laps[0].linked, 1);
  assert.deepEqual(out.races[0].laps[0].overlaps, [1]);
  assert.equal(out.races[0].laps[7].miss, true);
  assert.equal(out.races[0].total, 16000);
});
test('accidents and broken chains are excluded, unmeasured stays unmeasured', () => {
  const r = report();
  r.laps[4].events.push({ tick: 9, s: 2, type: 'mishap' });
  r.laps[6].events.push({ tick: 9, s: 2, type: 'traffic', broke: 'Outside', links: 0 });
  const out = analyze([r]);
  assert.equal(out.cost[0].sections[0].chain.n, 0);
  assert.equal(out.cost[0].sections[0].verdict, '未測定');
  r.dropped_events = 1;
  assert.equal(analyze([r]).cost.length, 0);
  assert.equal(analyze([r]).warnings.length, 1);
});
test('cost requires all four links and excludes a reference race', () => {
  const r = report();
  r.laps[4].events[0].links = 3;
  assert.equal(analyze([r]).cost[0].sections[0].chain.n, 1);
  r.reference = true;
  assert.equal(analyze([r]).cost.length, 0);
});

test('only explicitly identified first races count towards the five-person trial', () => {
  const race = report();
  race.settings.scene = 'arcade';
  const missed = structuredClone(race);
  for (const lap of missed.laps) lap.events = [];
  const pilot = structuredClone(race);
  pilot.settings.pilot = true;
  const annotation = { races: [1, 2, 3, 4, 5].map(firstAttempt => ({ firstAttempt })) };
  const result = analyze([race, missed, race, race, race], annotation);
  assert.deepEqual(result.first_attempts, { measured: 5, reached_three: 4, passed: true });
  assert.deepEqual(result.races[0].first_three, { lap: 1, seconds_in_lap: 0.1 });
  assert.equal(result.races[1].first_three, null);
  assert.equal(analyze([race, missed, missed, race, race], annotation).first_attempts.passed, false);
  assert.equal(analyze([race, pilot, race, race, race], annotation).first_attempts.passed, null);
  assert.equal(analyze([race]).first_attempts.measured, 0);
  assert.throws(() => analyze([race, race], { races: [{ firstAttempt: 1 }, { firstAttempt: 1 }] }), /重複/);
  race.settings.changes = '{"周回":1}';
  assert.equal(analyze([race], { races: [{ firstAttempt: 1 }] }).first_attempts.measured, 0);
});
test('partial laps stop the chain clock at abandonment, not at the last event', () => {
  const race = report();
  race.settings.scene = 'arcade';
  race.finished = false;
  race.laps.length = 1;
  const lap = race.laps[0];
  lap.gate = null;
  lap.points = [];
  lap.events.length = 1;
  lap.elapsed_ticks = 126;
  const partial = analyze([race]).races[0];
  assert.equal(partial.laps[0].linked_seconds, 2);
  assert.equal(partial.laps[0].time, null);
  assert.equal(partial.total, null);
  assert.equal(partial.warps, 0);
  delete lap.elapsed_ticks;
  assert.equal(analyze([race]).races[0].laps[0].linked_seconds, null);
});
test('human and pilot runs, eras and changed setups have separate comparisons', () => {
  const a = report(), b = report();
  b.settings.pilot = true;
  const c = report(); c.laps.forEach(l => { l.era = 'ancient'; });
  assert.equal(analyze([a, b, c]).cost.length, 3);
  assert.equal(analyze([a, a]).cost[0].sections[0].chain.n, 4);
  a.finished = false;
  assert.equal(analyze([a]).races[0].total, null);
  assert.throws(() => analyze([{ v: 2 }]), /版/);
});
test('the five slots keep only the earliest attempt, even if the first race was abandoned', async t => {
  const root = mkdtempSync(join(tmpdir(), 'pr88-first-'));
  t.after(() => rmSync(root, { recursive: true }));
  const save = (id, name, data) => {
    const dir = join(root, String(id), 'reports');
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, name), JSON.stringify(data));
  };
  const empty = await study(root);
  assert.equal(empty.first_attempts.measured, 0);
  assert.equal(empty.warp_median, null);
  const race = report();
  race.settings.scene = 'arcade';
  race.laps.length = 5;
  const partial = structuredClone(race);
  partial.finished = false;
  partial.laps.length = 1;
  Object.assign(partial.laps[0], { gate: null, events: [], points: [], elapsed_ticks: 120 });
  save(1, 'm1-10000000-55-0.json', race);
  save(1, 'm1-9000000-55-0.json', partial);
  for (let id = 2; id <= 5; id++) {
    race.laps[id - 1].gate.success = false;
    save(id, 'pr88-m1-' + id + '.json', race);
  }
  const result = await study(root);
  assert.equal(result.players[0].status, '未達');
  assert.equal(result.players[0].warps, null);
  assert.deepEqual(result.first_attempts, { measured: 5, reached_three: 4, passed: true });
  assert.equal(result.warp_median, null);
  save(1, 'pr88-m1-7.json', race);
  assert.equal((await study(root)).warp_median, 2);
  race.settings.pilot = true;
  save(1, 'pr88-m1-6.json', race);
  const excluded = await study(root);
  assert.equal(excluded.first_attempts.measured, 4);
  assert.equal(excluded.players[0].status, '集計対象外');
  assert.equal(excluded.first_attempts.passed, null);
  save(1, 'renamed.json', race);
  await assert.rejects(study(root), /元の名前/);
});
test('only a supplied pre-drive annotation establishes intent', () => {
  const r = report();
  r.laps[0].events.push({ type: 'traffic', tick: 30, s: 5, smashes: 5, linked: 1 });
  assert.equal(analyze([r]).races[0].intent, null);
  const out = analyze([r], { races: [{ strategy: 'smash', targets: [{ lap: 1, id: 0 }, { lap: 1, id: 1 }] }] });
  assert.deepEqual(out.races[0].intent, { wanted: 2, hit: 1, hit_fraction: .5, unintended_smashes: 1, intended_targets_linked: 2 });
  assert.equal(out.races[0].strategy, 'smash');
  assert.throws(() => analyze([r], { races: [{ targets: [{ lap: 1, id: 9 }] }] }), /0〜3/);
});
test('equal times and zero variation cannot establish a cost difference', () => {
  const r = report();
  for (const lap of r.laps) lap.points[1].tick = 120;
  const comparison = analyze([r]).cost[0].sections.at(-1);
  assert.equal(comparison.difference_seconds, 0);
  assert.equal(comparison.verdict, '判別できない');
});
test('the executable CLI emits parseable JSON', () => {
  const dir = mkdtempSync(join(tmpdir(), 'pr88-measure-'));
  try {
    const path = join(dir, 'report.json');
    writeFileSync(path, JSON.stringify(report()));
    const child = spawnSync(process.execPath, [fileURLToPath(new URL('../tools/measure-m1.mjs', import.meta.url)), path], { encoding: 'utf8' });
    assert.equal(child.status, 0, child.stderr);
    assert.equal(JSON.parse(child.stdout).races[0].laps.length, 8);
  } finally { rmSync(dir, { recursive: true }); }
});
