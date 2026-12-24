// 開発版で、表示を見てニトロを使い、狙った1台だけを弾く。入力はすべてキーボードから。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { smoke } from './browser-fixture.mjs';
import { direction, interval } from './key-steering.mjs';
import { analyze } from './measure-m1.mjs';
import { serve } from './serve.mjs';

// 手元の音声パックを指定した回は、実際に出力した掛け声も確かめる。
const songs = process.argv[3];
const app = await serve({ folder: process.argv[2], songs });
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    const { page } = await open(query + (songs ? '' : '&mute') + '&measure=m1');
    const start = await ready(page);
    if (songs) assert.ok(start.songs.calls.loaded);
    assert.equal(start.pilot, false);
    assert.equal(start.gauge, 1);
    const wanted = 0;
    let on = null, pressed = false, targeted = false;
    await page.keyboard.down('w');
    await page.waitForFunction(() => window.observePr88().phase === 'running');
    for (let next = interval; ; ) {
      const handle = await page.waitForFunction(t => {
        const s = window.observePr88();
        return s.ticks >= t && s;
      }, next, { timeout: 5000 });
      const s = await handle.jsonValue();
      await handle.dispose();
      assert.ok(s.ticks < 1200 && !s.mishap, '1台目に当たる前に時間切れか事故');
      const key = direction(s);
      if (on !== key) {
        if (on) await page.keyboard.up(on);
        if (key) await page.keyboard.down(key);
        on = key;
      }
      if (!pressed && s.target?.[0] === wanted) {
        assert.equal(s.target[1], false);
        await page.keyboard.press('Shift');
        pressed = true;
      }
      const state = s.ghosts[wanted].state;
      if (state === 'Target' && !targeted) {
        assert.ok(pressed && s.nitro > 0);
        assert.equal(s.gauge, 0);
        targeted = true;
        await shot(page, 'target');
      }
      if (state === 'Gone') {
        assert.ok(targeted);
        assert.equal(s.gauge, 1);
        assert.equal(s.ghosts.filter(g => g.state === 'Gone').length, 1);
        break;
      }
      next = s.ticks + interval;
    }
    if (on) await page.keyboard.up(on);
    await page.keyboard.up('w');
    if (songs) {
      await page.waitForFunction(() => window.observePr88().heardCalls.some(c => c.cue === 'smash'),
        undefined, { timeout: 4000 });
    }
    await shot(page, 'smash');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => window.observePr88().phase === 'paused');
    const receipt = page.waitForEvent('download');
    await page.keyboard.press('q');
    const file = await receipt;
    const report = JSON.parse(await readFile(await file.path(), 'utf8'));
    assert.equal(report.finished, false);
    assert.equal(report.dropped_events, 0);
    const result = analyze([report], { races: [{ targets: [{ lap: 1, id: wanted }] }] });
    const { intent, laps } = result.races[0];
    assert.equal(intent.hit, 1);
    assert.equal(intent.unintended_smashes, 0);
    assert.equal(laps[0].smashed, 1);
    assert.equal(laps[0].targets, 1);
    assert.equal(laps[0].complete, false);
    assert.equal(result.first_attempts.measured, 0);
    await page.waitForFunction(() => window.observePr88().phase === 'ready');
    console.log('SMASH', JSON.stringify(intent));
    if (songs) {
      await page.close();
      const crash = (await open(query + '&assist=off&first88=off')).page;
      await ready(crash);
      await crash.keyboard.down('w');
      await crash.waitForFunction(() => window.observePr88().mishap?.cause === 'Crash', undefined, { timeout: 30000 });
      const impact = await crash.evaluate(() => window.observePr88());
      assert.equal(impact.phase, 'blackout');
      assert.equal(impact.companion.lean, 0);
      assert.equal(impact.companion.live, false);
      assert.ok(impact.companion.scatter > 0 && impact.companion.startled);
      await crash.keyboard.up('w');
      await crash.waitForFunction(() => window.observePr88().heardCalls.some(c => c.cue === 'scatter'),
        undefined, { timeout: 4000 });
      await shot(crash, 'm3-scatter');
      console.log('CRASH', JSON.stringify(impact.companion));
    }
  });
} finally {
  await app.close();
}
