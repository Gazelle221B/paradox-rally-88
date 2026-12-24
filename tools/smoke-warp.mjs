// L-3 / W-9. Real audio-clock exits, observed through normal rendered frames.
import assert from 'node:assert/strict';
import { writeFile, lstat } from 'node:fs/promises';
import { realpathSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

export function parseArgs(args) {
  const out = { trials: 20, five: false, offline: false };
  for (let i = 0; i < args.length; i++) {
    const key = args[i];
    if (['--five', '--offline'].includes(key)) { out[key.slice(2)] = true; continue; }
    if (!['--assets', '--output', '--url', '--trials', '--dist'].includes(key) || !args[i + 1] || args[i + 1].startsWith('--'))
      throw Error('Unknown or missing option ' + key);
    out[key.slice(2)] = key === '--trials' ? Number(args[++i]) : args[++i];
  }
  if (!out.output || !Number.isInteger(out.trials) || out.trials < 1 || out.trials > 100)
    throw Error('--output and 1..100 trials required');
  if (out.offline && !out.five) throw Error('--offline requires --five');
  if (!out.assets && !out.url) throw Error('--assets or --url required');
  if (out.url) {
    const u = new URL(out.url);
    if (u.protocol !== 'http:' || !['127.0.0.1', 'localhost', '[::1]'].includes(u.hostname))
      throw Error('Use local server');
  }
  return out;
}
export function validateExit(row, expectedSuccess) {
  assert.ok(row && Number.isInteger(row.frame) && row.frame > 0, 'Missing audio exit frame');
  for (const key of ['heard', 'rate', 'generation', 'deviceGeneration', 'gaps', 'deltaMs'])
    assert.ok(Number.isFinite(row[key]), 'Missing ' + key);
  assert.ok(row.rate > 0 && row.deviceGeneration > 0, 'Audio device unavailable');
  assert.equal(row.success, expectedSuccess, 'Unexpected gate outcome');
  assert.equal(row.fallback, false, 'Audio deadline fallback used');
  assert.equal(row.gaps, 0, 'Audio gap at exit');
  assert.ok(Math.abs(row.deltaMs) <= 16.7, 'L-3 exceeds 16.7 ms: ' + row.deltaMs);
  const actual = (row.heard - row.frame) * 1000 / row.rate;
  assert.ok(Math.abs(actual - row.deltaMs) < 1e-7, 'Clock delta inconsistent');
  return row;
}
function healthy(s) {
  assert.equal(s.audioState, 'running');
  assert.equal(s.audioFailure, null);
  assert.equal(s.audioError, null);
  assert.equal(s.audioDropped, 0);
  assert.equal(s.gaps, 0);
  assert.ok(s.rate > 0 && s.heard > 0);
}
export async function run(options) {
  if (await lstat(options.output).catch(e => { if (e.code === 'ENOENT') return null; throw e; }))
    throw Error('Output already exists');
  const app = options.url ? null : await serve({ songs: options.assets, folder: options.dist });
  const report = { version: 1, mode: options.five ? 'five-laps' : 'near-gate', exits: [],
    offline: options.offline, passed: false, l3Eligible: !options.five && options.trials >= 20,
    limits: ['deltaMs compares the first road update with the corrected output-device clock.',
      'Browser requestAnimationFrame observation is after the game update. Physical display and speaker latency are unmeasured.',
      '--five produces four between-lap exits. Run default mode for the 20-exit L-3 requirement.'] };
  try {
    await smoke(options.url || app.url, async ({ open, ready, query }) => {
      const runs = options.five ? 1 : options.trials;
      for (let trial = 0; trial < runs; trial++) {
        const expected = trial % 2 === 0;
        const suffix = options.five ? '&pilot=ideal&seed=88&laps=5'
          : '&scene=' + (expected ? 'gate-40' : 'gate-30') + '&laps=2';
        const { page } = await open(query + '&assist=easy&first88=off' + suffix);
        try {
          const initial = await ready(page);
          await page.waitForFunction(() => {
            const s = window.observePr88();
            return s.hi === true && s.avatar === true && s.extraHi === true;
          }, undefined, { timeout: 60000 });
          report.readiness = await page.evaluate(() => {
            const s = window.observePr88();
            return { hi: s.hi, avatar: s.avatar, extraHi: s.extraHi, visual: s.visual };
          });
          const begin = await page.evaluate(() => {
            window.warpTrial = { exits: [], phases: [], errors: [] };
            let previous = '';
            function sample() {
              const s = window.observePr88();
              const trace = window.warpTrial;
              if (s.phase !== previous) {
                trace.phases.push({ phase: s.phase, frame: s.frame, at: performance.now(), lap: s.lap, warpDrawn: s.warpDrawn });
                previous = s.phase;
              }
              for (const row of s.warpExits || []) if (!trace.exits.some(r => r.id === row.id && r.generation === row.generation)) {
                trace.exits.push({ ...row, observedAt: performance.now(), observedFrame: s.frame, observedPhase: s.phase,
                  carTriangles: s.carTriangles, era: s.era, hi: s.hi, avatar: s.avatar, extraHi: s.extraHi, ancientScenery: s.ancientScenery });
              }
              if (s.audioError || s.audioDropped || s.gaps) trace.errors.push({ frame: s.frame, error: s.audioError, dropped: s.audioDropped, gaps: s.gaps });
              window.warpTrialRaf = requestAnimationFrame(sample);
            }
            window.warpTrialRaf = requestAnimationFrame(sample);
            return performance.now();
          });
          await page.keyboard.press('Enter');
          await page.waitForFunction(() => window.observePr88().phase === 'running' && window.observePr88().dist > 5,
            undefined, { timeout: 15000 });
          healthy(await page.evaluate(() => window.observePr88()));
          if (options.offline) {
            await page.context().setOffline(true);
            assert.equal(await page.evaluate(() => navigator.onLine), false);
          }
          if (options.five) await page.waitForFunction(() => window.observePr88().result, undefined, { timeout: 400000 });
          else await page.waitForFunction(() => window.warpTrial.exits.length > 0, undefined, { timeout: 25000 });
          const result = await page.evaluate(() => {
            cancelAnimationFrame(window.warpTrialRaf);
            return { trace: window.warpTrial, state: window.observePr88(), at: performance.now(), online: navigator.onLine };
          });
          healthy(result.state);
          assert.deepEqual(result.trace.errors, []);
          const rows = result.trace.exits;
          assert.equal(rows.length, options.five ? 4 : 1);
          assert.ok(result.trace.phases.some(p => p.phase === 'tunnel' && p.warpDrawn === true), 'Tunnel never drawn');
          if (options.offline) assert.equal(result.online, false);
          for (const row of rows) {
            validateExit(row, options.five || expected);
            assert.equal(row.observedPhase, 'running', 'First observed exit was not road');
            assert.equal(row.hi, true);
            assert.equal(row.avatar, true);
            assert.equal(row.extraHi, true);
            if (row.era === 'ancient') assert.equal(row.ancientScenery, true);
            assert.ok(row.carTriangles > 100000, 'Player car disappeared at exit');
            const data = { trial: trial + 1, ...row };
            report.exits.push(data);
            console.log('EXIT', JSON.stringify(data));
          }
          if (options.five) {
            assert.equal(result.state.warped, 31);
            assert.equal(result.state.phase, 'finished');
          }
          report.last = { adapter: initial.adapter, seconds: (result.at - begin) / 1000,
            phase: result.state.phase, warped: result.state.warped, online: result.online };
        } finally {
          report.lastObserved = await page.evaluate(() => {
            const s = window.observePr88?.();
            return s && { phase: s.phase, frame: s.frame, lap: s.lap, hi: s.hi, avatar: s.avatar,
              extraHi: s.extraHi, audioState: s.audioState, audioError: s.audioError, gaps: s.gaps,
              exits: s.warpExits?.length };
          }).catch(() => null);
          await page.close();
        }
      }
    });
    report.passed = true;
  } catch (error) {
    report.error = String(error?.stack || error);
    throw error;
  } finally {
    await app?.close();
    await writeFile(options.output, JSON.stringify(report, null, 2) + '\n', { flag: 'wx' });
  }
  return report;
}
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href)
  await run(parseArgs(process.argv.slice(2)));
