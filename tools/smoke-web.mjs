// 起動試験 W-1 の (a) と W-9。手元のサーバーで開く。 node tools/smoke-web.mjs [フォルダ。既定は dist/]
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const app = await serve({ folder: process.argv[2] });
try {
  const state = await smoke(app.url, async ({ open, ready, shot, query }) => {
    const { page } = await open(query);
    const state = await ready(page);
    assert.deepEqual([state.width, state.height], [1320, 743], 'canvas の大きさ');
    await shot(page, 'web-1320');

    await page.setViewportSize({ width: 800, height: 600 });
    await page.waitForFunction(() => {
      const { width, height } = window.observePr88();
      return width === 800 && height === 600;
    }, undefined, { timeout: 5000 });
    await shot(page, 'web-800');

    const plain = (await open('')).page;
    await plain.locator('#loading').waitFor({ state: 'hidden', timeout: 60000 });
    assert.equal(await plain.evaluate(() => typeof window.observePr88), 'undefined', '引数が無いのに、読み取りの口がある');
    return state;
  });
  console.log('W-1 (a) の起動と W-9 合格', JSON.stringify(state));
} finally {
  await app.close();
}
