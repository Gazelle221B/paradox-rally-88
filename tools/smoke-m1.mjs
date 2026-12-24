// 開発用のWeb版で、入力からレース終了、測定の保存、やり直しまで実時間で通す。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { performance } from 'node:perf_hooks';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';
import { analyze } from './measure-m1.mjs';

const app = await serve({ folder: process.argv[2] });
const laps = process.argv.includes('--five') ? 5 : 1;
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    const { page } = await open(query + '&mute&measure=m1&pilot=ideal&first88=off&laps=' + laps);
    const start = await ready(page);
    assert.ok(start.pilot, '開発用のWebビルドで実行してください');
    const receipt = page.waitForEvent('download', { timeout: 120000 * laps });
    await page.keyboard.press('Enter');
    const read = () => page.evaluate(() => window.observePr88());
    for (let lap = 1; lap <= laps; lap++) {
      await page.waitForFunction(i => {
        const s = window.observePr88();
        return s.lap === i && s.links >= 3 && s.overdrive;
      }, lap, { timeout: 100000 });
      const state = await read();
      assert.equal(state.era, ['y1980', 'ancient', 'nearfut', 'ancient', 'farfut'][lap - 1]);
      assert.equal(state.records, lap - 1);
      assert.equal(state.ghosts.filter(g => g.source !== null).length, lap - 1);
      await shot(page, 'overdrive-' + lap);
    }
    const download = await receipt;
    assert.match(download.suggestedFilename(), /^pr88-m1-\d+\.json$/);
    const report = JSON.parse(await readFile(await download.path(), 'utf8'));
    const result = analyze([report]);
    const record = result.races[0];
    assert.ok(report.finished && report.settings.pilot);
    assert.equal(report.dropped_events, 0);
    assert.equal(record.laps.length, laps);
    assert.equal(result.first_attempts.measured, 0);
    assert.ok(record.laps.every(l => l.complete && l.max_links === 4));
    await page.waitForFunction(() => window.observePr88().result);
    const finish = await read();
    assert.equal(finish.bestMillis, null);
    assert.equal(finish.completed, false);
    assert.equal(finish.millis, record.total);
    await shot(page, 'result');
    const begin = performance.now();
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => window.observePr88().phase === 'countdown');
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => resolve())));
    const retry = Math.round(performance.now() - begin);
    assert.ok(retry < 3000);
    const again = await read();
    assert.equal(again.lap, 1);
    assert.equal(again.records, 0);
    console.log(JSON.stringify({ adapter: finish.adapter, retryMs: retry, totalMs: record.total,
      maxLinks: record.laps.map(l => l.max_links), firstThree: record.first_three,
      reference: report.reference, eventsLost: report.dropped_events }));
  });
} finally {
  await app.close();
}
