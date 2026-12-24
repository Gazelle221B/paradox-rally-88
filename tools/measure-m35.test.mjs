import test from 'node:test';
import assert from 'node:assert/strict';
import { analyze, parseArgs } from './measure-m35.mjs';

test('missing metrics stay unmeasured and invalid options are rejected', () => {
  const result = analyze([], 'standard');
  assert.equal(result.frameTarget.passed, null);
  assert.equal(result.gpuMs.mean, null);
  assert.equal(result.counts.mainDraws.passed, null);
  const base = ['--url', 'http://127.0.0.1:7392/', '--output', 'G:/report.json'];
  assert.equal(parseArgs(base).seconds, 30);
  for (const extra of [['--seconds', 'NaN'], ['--variants', 'unknown'], ['--seconds', '601'], ['--variants', 'standard,standard']]) {
    assert.throws(() => parseArgs([...base, ...extra]));
  }
  assert.throws(() => parseArgs(['--url', 'https://example.org/', '--output', 'G:/report.json']));
});

test('frame-limit and simulated CPU runs must be explicit', () => {
  const base = ['--url', 'http://127.0.0.1:7392/', '--output', 'result.json'];
  assert.equal(parseArgs(base).uncapped, false);
  assert.equal(parseArgs([...base, '--uncapped']).uncapped, true);
  assert.equal(parseArgs([...base, '--cpu-rate', '4']).cpuRate, 4);
  assert.throws(() => parseArgs([...base, '--cpu-rate', '0']));
});

test('frame thresholds, GPU timings and absent memory counters stay independent', () => {
  const rows = Array.from({ length: 120 }, () => ({ intervalMs: 16, cpuMs: 3, gpuPassMs: [1, 2, 3, 4],
    gpuStagesMs: [2, 3, 4, 1], draws: 400, mainDraws: 220, triangles: 900000, wasmBytes: 400000000 }));
  const normal = analyze(rows, 'standard');
  assert.equal(normal.frameTarget.passed, true);
  assert.equal(normal.fps.average, 62.5);
  assert.equal(normal.fps.minimum, 62.5);
  assert.equal(normal.gpuMs.mean, 10);
  assert.equal(normal.gpuStagesMs[1].p95, 3);
  assert.equal(normal.counts.draws.passed, true);
  assert.equal(normal.bytes.texture.passed, null);
  assert.equal(analyze(rows, 'light').counts.draws.passed, false);
  assert.equal(analyze(rows.map(r => ({ ...r, intervalMs: 20 })), 'standard').frameTarget.passed, false);
  assert.equal(analyze(rows.map(r => ({ ...r, intervalMs: 20 })), 'light').frameTarget.passed, true);
  assert.equal(analyze([{ intervalMs: 10, gpuPassMs: [0, 0, 0, 0] }], 'standard').gpuMs.mean, null);
});
