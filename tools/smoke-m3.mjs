// 画面と同じ回の姿勢、ミキサーが実際に再生した印、止めた画面を調べる。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const [folder, songs, mode = 'both'] = process.argv.slice(2);
if (!folder || !['both', 'voice', 'music', 'bare'].includes(mode)) {
  throw Error('node tools/smoke-m3.mjs <dist> <pak folder> [both|voice|music|bare]');
}
const voice = mode === 'voice' || mode === 'both';
const music = mode === 'music' || mode === 'both';
const app = await serve({ folder, songs: mode === 'bare' ? undefined : songs });
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    const { page } = await open(query + '&measure=m2&pilot=ideal&seed=88&first88=off&laps=2');
    const boot = await ready(page);
    assert.ok(boot.pilot, '開発版で試してください');
    assert.equal(boot.songs.calls.loaded, voice, JSON.stringify(boot.songs));
    assert.deepEqual(boot.songs.ids, music ? ['eighties', 'ancient'] : [], boot.songs.error);
    const read = () => page.evaluate(() => window.observePr88());
    const until = fn => page.waitForFunction(fn, undefined, { timeout: 85000 });
    assert.equal(boot.companion.lean, 0);
    assert.ok(!boot.companion.live);
    await page.keyboard.press('Enter');
    await until(() => window.observePr88().phase === 'running');
    await page.evaluate(() => {
      const r = window.motionTest = { frames: 0, open: 0, exposed: 0, sheets: 0, turns: 0, zoom: 0,
        voiceMouth: 0, sungMouth: 0, calls: [], liveErrors: 0, pips: 0 };
      function watch() {
        const s = window.observePr88();
        const p = s.companion;
        r.frames++;
        r.open += Number(p.window);
        if (p.live !== (s.phase === 'running' && s.liveOverdrive)) r.liveErrors++;
        if (s.phase === 'blackout' && p.lean !== 0) r.exposed++;
        if (s.phase === 'running' && p.live && p.lean > 0.9) r.pips++;
        r.zoom = Math.max(r.zoom, p.zoom);
        r.sheets = Math.max(r.sheets, p.sheets);
        if (p.turn > 0.45) r.turns++;
        if (s.vocalStage >= 2) r.sungMouth = Math.max(r.sungMouth, p.mouth);
        if (s.vocalStage === 0) r.voiceMouth = Math.max(r.voiceMouth, p.mouth);
        for (const { cue } of s.heardCalls) if (!r.calls.includes(cue)) r.calls.push(cue);
        if (!r.done) requestAnimationFrame(watch);
      }
      watch();
    });
    await until(() => {
      const s = window.observePr88();
      return s.companion.lean > 0.95 && s.companion.live && s.companion.sheets && s.companion.turn > 0.4;
    });
    const singing = await read();
    await shot(page, 'm3-' + mode + '-live');
    await page.keyboard.press('Escape');
    await until(() => window.observePr88().phase === 'paused');
    const pause = await read();
    assert.equal(pause.companion.live, false);
    await page.waitForFunction(last => window.observePr88().frame >= last + 10, pause.frame, { timeout: 10000 });
    const held = await read();
    assert.deepEqual(held.companion, pause.companion);
    await shot(page, 'm3-' + mode + '-paused');
    await page.keyboard.press('Enter');
    await until(() => window.observePr88().phase === 'running' && window.observePr88().companion.live);
    const after = await read();
    if (mode === 'both') {
      await until(() => {
        const s = window.observePr88();
        return s.phase === 'running' && s.lap === 2;
      });
      const next = await read();
      assert.equal(next.era, 'ancient');
      assert.equal(next.companion.lean, 0);
      assert.equal(next.companion.live, false);
      assert.equal(next.gaps, 0);
      console.log(JSON.stringify(next.heardCalls));
    }
    const trace = await page.evaluate(() => {
      window.motionTest.done = true;
      return window.motionTest;
    });
    console.log(JSON.stringify({ mode, songs: boot.songs, rate: after.rate, adapter: boot.adapter, gaps: after.gaps,
      liveGpuMs: singing.liveGpuMs, before: singing.companion, after: after.companion, trace }));
    assert.equal(trace.liveErrors, 0);
    assert.equal(trace.exposed, 0);
    assert.ok(trace.turns && trace.pips && trace.sheets && trace.zoom > 0.7 && trace.open);
    if (music) assert.ok(trace.sungMouth > 0.02);
    if (voice) {
      assert.ok(trace.voiceMouth > 0.08);
      assert.ok(trace.calls.includes('left'));
      if (mode === 'both') {
        assert.ok(trace.calls.includes('right'));
        assert.ok(trace.calls.includes('drive'));
        assert.ok(trace.calls.includes('full'));
        assert.ok(trace.calls.includes('warp'));
      }
      assert.ok(trace.calls.includes('paper'));
    } else {
      assert.deepEqual(trace.calls, []);
    }
    await page.keyboard.press('Escape');
    await until(() => window.observePr88().phase === 'paused');
    await page.keyboard.press('r');
    await until(() => window.observePr88().phase === 'countdown');
    const fresh = await read();
    assert.equal(fresh.companion.lean, 0);
    assert.equal(fresh.companion.sheets, 0);
    assert.equal(fresh.companion.live, false);
    assert.deepEqual(fresh.heardCalls, []);
  });
} finally {
  await app.close();
}
