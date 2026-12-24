// W-1 (a) 自動運転。--five は4時代を回る5周。--assets で手元の車と街を検査。
// キーで開始したあとは、読み取りと画面の記録だけ。計算や時計を早送りしない。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const laps = process.argv.includes('--five') ? 5 : 1;
const sound = process.argv.includes('--sound');
const offline = process.argv.includes('--offline');
const index = process.argv.indexOf('--assets');
const assets = index === -1 ? undefined : process.argv[index + 1];
if (index !== -1 && (!assets || assets.startsWith('--'))) throw Error('--assets にフォルダを指定してください');
const app = await serve({ songs: assets });
try {
  await smoke(app.url, async ({ open, ready, shot, query }) => {
    const args = '&pilot=ideal&assist=easy&first88=off&laps=' + laps;
    const { page } = await open(query + args + (sound ? '' : '&mute'));
    const start = await ready(page);
    assert.equal(start.pilot, true, '開発版で実行してください');
    assert.equal(start.assist, 'easy');
    assert.equal(start.first88, false);
    if (assets) {
      await page.waitForFunction(() => window.observePr88().hi === true);
      const car = await page.evaluate(() => window.observePr88().carTriangles);
      assert.equal(car, 107872, '発進前の自車が #2 と一致しません');
    }
    await page.keyboard.press('Enter');
    if (assets && sound && start.songs.ids.length) {
      // 残りの曲は、走っている間に届く。通信を切る前に待つ。
      await page.waitForFunction(() => window.observePr88().songs.more?.done, undefined, { timeout: 60000 });
      const { more } = await page.evaluate(() => window.observePr88().songs);
      assert.deepEqual(more.errors, []);
      console.log('SONGS', more.ids.join(','), more.bytes);
    }
    const begin = performance.now();
    let heard = 0;
    for (let lap = 1; lap <= laps; lap++) {
      const onLap = async dist => {
        await page.waitForFunction(([lap, dist]) => {
          const s = window.observePr88();
          return s.phase === 'running' && s.lap === lap && s.dist > dist;
        }, [lap, dist], { timeout: 95000 });
      };
      await onLap(5);
      const entry = await page.evaluate(() => window.observePr88());
      assert.equal(entry.era, ['y1980', 'ancient', 'nearfut', 'ancient', 'farfut'][lap - 1]);
      if (assets) {
        assert.equal(entry.hi, true);
        assert.equal(entry.carTriangles, 107872, 'ワープ後の自車が #2 と一致しません');
        if (entry.era === 'ancient') assert.equal(entry.reflection, false);
        console.log('CAR', lap, entry.era, entry.carTriangles);
      }
      if (sound) {
        assert.equal(entry.audioState, 'running');
        assert.equal(entry.audioFailure, null);
        assert.ok(entry.heard > heard && entry.rate > 0, '音の位置が進まない');
        heard = entry.heard;
      }
      if (offline && lap === 1) {
        await page.context().setOffline(true);
        assert.equal(await page.evaluate(() => navigator.onLine), false);
      }
      if (process.env.PR88_EVIDENCE) {
        for (const dist of [300, 800, 1350, start.length - 100]) {
          await onLap(dist);
          await shot(page, 'lap-' + lap + '-' + Math.round(dist));
        }
      }
      await page.waitForFunction(lap => window.observePr88().gate?.lap === lap, lap, { timeout: 95000 });
      const s = await page.evaluate(() => window.observePr88());
      assert.equal(s.mishap, null);
      assert.equal(s.practice, false);
      if (sound) {
        assert.equal(s.audioFailure, null);
        assert.ok(s.heard > heard && s.audioDropped === 0);
        assert.equal(s.audioError, null);
      }
      assert.equal(s.gate.success, true);
      assert.equal(s.warped, (1 << lap) - 1);
      assert.equal(s.phase, lap === laps ? 'finished' : 'tunnel');
      console.log('LAP', JSON.stringify({ era: entry.era, ...s.gate, practice: s.practice, gaps: s.gaps }));
      await shot(page, 'lap-' + lap + '-gate');
    }
    await page.waitForFunction(() => window.observePr88().result);
    const s = await page.evaluate(() => window.observePr88());
    await shot(page, 'result');
    if (offline) assert.equal(await page.evaluate(() => navigator.onLine), false);
    const fps = (s.frame - start.frame) * 1000 / (performance.now() - begin);
    console.log('W-1 (a)', JSON.stringify({ fps, ...s }));
  });
} finally {
  await app.close();
}
