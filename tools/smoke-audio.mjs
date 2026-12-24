// 音の時計と手動ポーズ。実際のタブ非表示は smoke-tabs.mjs で試す。
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

let lag = 0;
let delayed = 0;
const app = await serve({
  folder: process.argv[2],
  beforeSend(name) {
    if (name === 'audio-worklet.js' && lag) {
      delayed++;
      return delay(lag);
    }
  },
});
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
      assert.equal(after.heard, before.heard, '停止した音の位置を補間で進めた');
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
      const resumed = await read();
      assert.ok(resumed.taken > before.taken, 'キーを押しても音の位置が進まない');
      assert.equal(resumed.gaps, before.gaps, 'ポーズからの再開で音が途切れた');
    }

    // Escape のポーズは、非表示の試験とは別に毎回確認する。
    // 音のワーカーが長い休みに入ったあと、タイミングを変えて再開する。
    for (const hold of [450, 710, 997]) {
      await page.keyboard.press('Escape');
      await until(() => {
        const s = window.observePr88();
        return s.phase === 'paused' && s.audioState === 'suspended';
      });
      const paused = await remainsPaused();
      if (hold === 450) await shot(page, 'audio-paused');
      await delay(hold);
      await resumeAfterKey(paused);
    }
    console.log('キーで止めて3拍で再開 合格');

    await shot(page, 'audio-resumed');
    console.log('音の結果', JSON.stringify(await read()));
    await page.close();

    // 音の用意に1秒掛かっても、1まで進んだカウントを3からやり直さない。
    lag = 1000;
    const slow = (await open(query)).page;
    await ready(slow);
    const report = slow.evaluate(() => new Promise(resolve => {
      const started = performance.now();
      const counts = [];
      function check() {
        const s = window.observePr88();
        if (s.phase === 'countdown') counts.push(s.countTicks);
        const elapsed = performance.now() - started;
        if (s.phase === 'running' || elapsed > 3000) resolve({ counts, elapsed, phase: s.phase });
        else requestAnimationFrame(check);
      }
      check();
    }));
    await slow.keyboard.press('Enter');
    const { counts, elapsed, phase } = await report;
    assert.equal(delayed, 1, 'Worklet の応答を遅らせていない');
    assert.equal(phase, 'running');
    assert.ok(counts.length > 4 && counts.every((v, i) => i === 0 || v <= counts[i - 1]), counts);
    assert.ok(elapsed > 1200 && elapsed < 1850, '発進まで ' + elapsed + ' ms');
    await slow.waitForFunction(() => window.observePr88().heard > 0 && window.observePr88().beat > 0);
    console.log('音の準備を1秒遅らせた場合の発進と音の合流 合格', Math.round(elapsed), 'ms');
  });
} finally {
  await app.close();
}
