// W-5・W-7・W-12。使い捨てのブラウザでキーボード、保存、別タブ、再読込を往復する。
import assert from 'node:assert/strict';
import { performance } from 'node:perf_hooks';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const app = await serve({ folder: process.argv[2] });
try {
  await smoke(app.url, async ({ open, ready, shot, query }) => {
    const visit = () => open(query + '&mute');
    const { page } = await visit();
    const first = await ready(page);
    assert.equal(first.phase, 'ready');
    assert.equal(first.saveReadOnly, false);
    assert.equal(first.assist, 'easy');
    assert.equal(first.gentle, false);
    assert.equal(first.audioSyncMs, 0);
    assert.deepEqual(first.ghosts.map(g => g.miss !== null), [false, true, false, false]);
    await page.keyboard.press('h');
    await page.keyboard.press('l');
    await page.keyboard.press('k');
    await page.waitForFunction(() => {
      const s = window.observePr88();
      return s.phase === 'ready' && s.assist === 'normal' && s.gentle && s.audioSyncMs === 10;
    });
    await shot(page, 'settings');
    // 2つ目のタブを開く前に、最後の設定の書き込みが終わるのを待つ。
    await page.waitForFunction(async () => {
      const db = await new Promise((ok, fail) => {
        const req = indexedDB.open('pr88');
        req.onsuccess = () => ok(req.result);
        req.onerror = () => fail(req.error);
      });
      try {
        const value = await new Promise((ok, fail) => {
          const req = db.transaction('kv').objectStore('kv').get('settings');
          req.onsuccess = () => ok(req.result);
          req.onerror = () => fail(req.error);
        });
        return value && JSON.parse(new TextDecoder().decode(value)).audioSyncMs === 10;
      } finally {
        db.close();
      }
    });

    const { page: second } = await visit();
    const other = await ready(second);
    assert.ok(other.saveReadOnly && other.gentle && other.assist === 'normal');
    assert.equal(other.audioSyncMs, 10);
    assert.match(await second.locator('#save-notice').innerText(), /別のタブ/);
    await second.keyboard.press('l');
    await second.keyboard.press('0');
    await second.waitForFunction(() => !window.observePr88().gentle && window.observePr88().audioSyncMs === 0);
    await second.close();
    await page.close();

    const { page: next } = await visit();
    const restored = await ready(next);
    assert.equal(restored.saveReadOnly, false);
    assert.ok(restored.gentle && restored.assist === 'normal');
    assert.equal(restored.audioSyncMs, 10);
    const phase = name => next.waitForFunction(want => window.observePr88().phase === want, name);
    await next.keyboard.press('Enter');
    await phase('running');
    await next.keyboard.press('k');
    await next.keyboard.press('Escape');
    await phase('paused');
    assert.equal(await next.evaluate(() => window.observePr88().audioSyncMs), 10);
    await next.keyboard.press('j');
    await next.keyboard.press('j');
    await next.waitForFunction(() => window.observePr88().audioSyncMs === -10);
    await shot(next, 'pause');
    const start = performance.now();
    await next.keyboard.press('r');
    await phase('countdown');
    // 入力を受け取った直後に状態だけ変わる。カウントを描いたフレームまで含める。
    await next.evaluate(() => new Promise(resolve => requestAnimationFrame(() => resolve())));
    const ms = performance.now() - start;
    assert.ok(ms < 1500, 'リトライからカウントまでが1.5秒以上');
    await next.keyboard.press('Escape');
    await phase('paused');
    await next.keyboard.press('q');
    await phase('ready');
    const back = await next.evaluate(() => window.observePr88());
    assert.equal(back.lap, 1);
    assert.equal(back.records, 0);
    assert.equal(back.audioSyncMs, -10);
    assert.equal(back.bestMillis, null);
    assert.equal(back.completed, false);
    console.log(JSON.stringify({ adapter: first.adapter, secondTabReadOnly: other.saveReadOnly,
      restored: [restored.assist, restored.gentle, restored.audioSyncMs], retryMs: Math.round(ms), back: back.phase }));
  });
} finally {
  await app.close();
}
