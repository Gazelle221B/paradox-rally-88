// 戻るキーと、ハンドルを切らず最初のコーナーへ進んだときの試験。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const app = await serve({ folder: process.argv[2] });
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    const { page } = await open(query + '&mute&assist=off');
    const read = () => page.evaluate(() => window.observePr88());
    const phase = name => page.waitForFunction(phase => window.observePr88().phase === phase, name,
      { timeout: 18000 });
    await ready(page);
    await page.keyboard.down('ArrowUp');
    await phase('running');
    await page.waitForFunction(() => window.observePr88().dist > 10);
    await page.keyboard.press('r');
    for (const [cause, duration] of [['Reset', 120], ['Crash', 90]]) {
      await phase('blackout');
      const hit = await read();
      assert.equal(hit.mishap.cause, cause);
      assert.equal(hit.n, 0);
      assert.ok(hit.blackout > 0 && hit.blackout <= duration);
      assert.equal(hit.speed, 0);
      await shot(page, cause.toLowerCase());
      await phase('running');
      const back = await read();
      assert.ok(back.ticks - hit.ticks >= hit.blackout, '暗転した時間が計測に入っていない');
      assert.ok(back.mph >= 29.99 && back.mph < 35, '戻った速度が不正');
      assert.ok(back.dist >= hit.dist && back.dist < hit.dist + 5);
      console.log(cause, JSON.stringify({ at: hit.dist, remaining: hit.blackout, back: back.mph }));
    }
    await page.keyboard.up('ArrowUp');
  });
} finally {
  await app.close();
}
