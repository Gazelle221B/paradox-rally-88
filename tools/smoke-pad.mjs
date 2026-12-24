// W-3 のブラウザ試験。差し替えるのは標準パッドの入力だけ。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const app = await serve();
try {
  await smoke(app.url, async ({ open, ready, query }) => {
    async function drive(options) {
      const { page } = await open(query + options);
      await ready(page);
      await page.evaluate(() => {
        const pad = {
          connected: true, mapping: 'standard', axes: [0, 0, 0, 0],
          buttons: Array.from({ length: 17 }, () => ({ value: 0 })),
        };
        navigator.getGamepads = () => [pad];
      });
      const pad = (steer, ...buttons) => page.evaluate(([x, down]) => {
        const p = navigator.getGamepads()[0];
        p.axes[0] = x;
        p.buttons.forEach((b, i) => { b.value = Number(down.includes(i)); });
      }, [steer, buttons]);
      const read = () => page.evaluate(() => window.observePr88());
      const wait = async count => {
        const before = await read();
        await page.waitForFunction(f => window.observePr88().frame >= f, before.frame + count);
        return read();
      };
      await page.keyboard.press('Enter');
      await page.waitForFunction(() => window.observePr88().phase === 'running');
      return { page, read, pad, wait };
    }

    const { page, read, pad, wait } = await drive('&first88=off');
    await page.waitForFunction(() => window.observePr88().taken > 0);
    await pad(-1, 7, 0);
    await page.waitForFunction(() => window.observePr88().steer === 1 && window.observePr88().slip > 0);
    await pad(0.05, 7, 0);
    await page.waitForFunction(() => window.observePr88().steer === 0);
    await pad(0, 9);
    await page.waitForFunction(() => window.observePr88().audioState === 'suspended', null, { timeout: 4000 });
    const paused = await read();
    assert.equal(paused.phase, 'paused');
    const held = await wait(16);
    assert.equal(held.phase, 'paused');
    assert.equal(held.taken, paused.taken);
    assert.equal(held.heard, paused.heard);
    assert.equal(held.ticks, paused.ticks);
    await pad(0);
    assert.equal((await wait(3)).phase, 'paused');
    await pad(0, 9);
    assert.equal((await wait(10)).phase, 'countdown');
    await pad(0, 7);
    await page.waitForFunction(() => window.observePr88().phase === 'running');
    const resumed = await wait(4);
    assert.equal(resumed.audioState, 'running');
    assert.ok(resumed.taken > paused.taken && resumed.ticks > paused.ticks);
    await page.close();
    console.log('W-3 走行中の舵、Start長押しと再開、音の停止と再開 合格');

    if (process.argv.includes('--public')) return;
    const retry = await drive('&mute&scene=gate-40&laps=1');
    await retry.page.waitForFunction(() => window.observePr88().result);
    await retry.pad(0, 9, 7);
    const fresh = await retry.wait(12);
    assert.equal(fresh.phase, 'countdown');
    assert.equal(fresh.warped, 0);
    await retry.pad(0, 7);
    await retry.page.waitForFunction(() => window.observePr88().phase === 'running');
    console.log('W-3 完走後にStartを押したまま再挑戦 合格');
  });
} finally {
  await app.close();
}
