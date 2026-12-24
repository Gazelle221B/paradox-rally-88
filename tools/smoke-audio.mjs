// 音の時計と手動ポーズ。実際のタブ非表示は smoke-tabs.mjs で試す。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const app = await serve({ folder: process.argv[2] });
try {
  await smoke(app.url, async ({ open, ready, shot, query }) => {
    const { page } = await open(query + '&measure=click&pilot=ideal&first88=off');
    await ready(page);
    const read = () => page.evaluate(() => window.observePr88());
    const until = condition => page.waitForFunction(condition, undefined, { timeout: 15000 });
    await page.keyboard.press('Enter');
    await until(() => {
      const s = window.observePr88();
      return s.phase === 'running' && s.audioState === 'running' && s.taken > 0 && s.heard > 0;
    });
    const start = await read();
    await page.waitForFunction(taken => window.observePr88().taken > taken + 2048, start.taken);
    const flowing = await read();
    assert.ok(flowing.heard > start.heard, '聞こえている位置が進まない');
    assert.ok(page.workers().length >= 3, '計算用2本と音用1本のワーカーが必要');
    console.log('音の時計', JSON.stringify(flowing));

    async function remainsPaused() {
      const before = await read();
      await page.waitForFunction(frame => window.observePr88().frame >= frame + 20, before.frame);
      const after = await read();
      assert.equal(after.phase, 'paused');
      assert.equal(after.ticks, before.ticks, 'ポーズ中に走行の時計が動いた');
      assert.equal(after.taken, before.taken, '停止した音の位置が動いた');
      return after;
    }

    async function resumeAfterKey(before) {
      const when = performance.now();
      await page.keyboard.press('Enter');
      await until(() => window.observePr88().phase === 'countdown');
      assert.equal((await read()).ticks, before.ticks, 'カウントの前に走り出した');
      await until(() => {
        const s = window.observePr88();
        return s.phase === 'running' && s.audioState === 'running';
      });
      assert.ok(performance.now() - when >= 1100, '135 BPM の3拍を数える前に再開した');
      await page.waitForFunction(ticks => window.observePr88().ticks > ticks, before.ticks);
      assert.ok((await read()).taken > before.taken, 'キーを押しても音の位置が進まない');
    }

    // Escape のポーズは、非表示の試験とは別に毎回確認する。
    await page.keyboard.press('Escape');
    await until(() => {
      const s = window.observePr88();
      return s.phase === 'paused' && s.audioState === 'suspended';
    });
    const paused = await remainsPaused();
    await shot(page, 'audio-paused');
    await resumeAfterKey(paused);
    console.log('キーで止めて3拍で再開 合格');

    await shot(page, 'audio-resumed');
    console.log('音の結果', JSON.stringify(await read()));
  });
} finally {
  await app.close();
}
