// 画面に出す3つの判定。ふだんと同じ固定刻みでゲートを通り、通過速度と成否を記録する。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const settings = JSON.parse(await readFile(new URL('../data/tuning.json', import.meta.url), 'utf8'));
const penalty = settings.find(row => row.name === '未達の罰・時間').value * 1000;
// 手元の音声パックを指定した回は、実際に出力した掛け声も確かめる。
const songs = process.argv[3];
const app = await serve({ folder: process.argv[2], songs });
try {
  await smoke(app.url, async ({ open, ready, shot, query }) => {
    for (const [era, expected] of [['y1980', [88.77, 87.61, 97.87]], ['ancient', [88.52, 87.17, 97.51]]]) {
      for (const [index, scene] of ['gate-40', 'gate-30', 'nitro-110'].entries()) {
        const name = era + '-' + scene;
        const last = index === 2;
        const { page } = await open(query + (songs ? '' : '&mute') + '&assist=off&first88=off&scene=' + scene +
          '&era=' + era + '&laps=' + (last ? 1 : 2));
        const start = await ready(page);
        if (songs) assert.ok(start.songs.calls.loaded);
        assert.equal(start.era, era);
        assert.equal(start.shownMph, index === 0 ? 40 : 30);
        await page.keyboard.press('Enter');
        if (index === 0) await shot(page, era + '-count');
        await page.waitForFunction(() => window.observePr88().mph > 80);
        await shot(page, name + '-approach');
        await page.waitForFunction(() => window.observePr88().gate !== null);
        const state = await page.evaluate(() => window.observePr88());
        const gate = state.gate;
        assert.equal(gate.lap, 1);
        assert.equal(gate.success, index !== 1);
        assert.equal(state.warped, Number(gate.success));
        assert.ok(Math.abs(gate.mph - expected[index]) < 0.1, JSON.stringify(gate));
        assert.equal(state.phase, last ? 'finished' : 'tunnel');
        assert.equal(state.clockMillis, gate.totalMillis);
        assert.equal(gate.totalMillis - Math.round(gate.seconds * 1000), gate.success ? 0 : penalty);
        await shot(page, name);
        if (songs) {
          const expectedCue = last ? 'finish' : gate.success ? 'warp' : 'miss';
          await page.waitForFunction(name => window.observePr88().heardCalls.some(c => c.cue === name),
            expectedCue, { timeout: 4000 });
          const after = await page.evaluate(() => window.observePr88());
          const calls = after.heardCalls.map(c => c.cue).filter(c => ['warp', 'miss', 'finish'].includes(c));
          assert.deepEqual(calls, [expectedCue]);
          assert.equal(after.companion.lean, 0);
          assert.equal(after.companion.live, false);
          console.log(name, expectedCue);
        }
        if (last) {
          await page.waitForFunction(() => window.observePr88().result);
          await shot(page, era + '-finish');
          await page.keyboard.press('Enter');
          await page.waitForFunction(() => window.observePr88().phase === 'countdown');
          assert.equal(await page.evaluate(() => window.observePr88().warped), 0);
        } else {
          await page.waitForFunction(() => window.observePr88().phase === 'running');
          const next = await page.evaluate(() => window.observePr88());
          assert.equal(next.lap, 2);
          assert.notEqual(next.era, era);
        }
        console.log(name, JSON.stringify(gate));
        await page.close();
      }
    }
  });
} finally {
  await app.close();
}
