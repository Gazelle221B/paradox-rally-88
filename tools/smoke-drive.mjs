// W-2。実際にキーを押し、動いた結果を読み取る。試験用に車を書き換える入口は使わない。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const app = await serve({ folder: process.argv[2] });
try {
  await smoke(app.url, async ({ open, ready, shot, query }) => {
    const { page } = await open(query + '&mute');
    const read = () => page.evaluate(() => window.observePr88());
    const until = condition => page.waitForFunction(condition, undefined, { timeout: 12000 });
    const key = page.keyboard;
    assert.equal((await ready(page)).phase, 'ready');
    await shot(page, 'ready');

    await key.down('w');
    await until(() => window.observePr88().phase === 'countdown');
    await shot(page, 'countdown');
    await until(() => window.observePr88().dist > 3);
    const start = await read();
    assert.ok(start.speed > 0 && start.ticks > 0);
    await key.down('ArrowLeft');
    await until(() => window.observePr88().steer > 0 && window.observePr88().psi > 0.025);
    await key.up('ArrowLeft');
    await key.down('d');
    await until(() => window.observePr88().steer < 0 && window.observePr88().psi < 0.01);
    await key.up('d');
    const turn = await read();
    assert.ok(turn.n > 0.1, '左に10 cm以上動いていない');
    assert.ok(turn.dist > start.dist);
    await key.press('Shift');
    await until(() => window.observePr88().nitro > 0);
    const boost = await read();
    assert.equal(boost.gauge, start.gauge - 1);
    await key.up('w');
    await key.down('s');
    await until(() => window.observePr88().speed === 0 && window.observePr88().phase === 'running');
    const stop = await read();
    assert.ok(stop.dist > boost.dist);
    await key.up('s');
    await shot(page, 'stop');

    await key.press('Escape');
    await until(() => window.observePr88().phase === 'paused');
    const paused = await read();
    await page.waitForFunction(f => window.observePr88().frame >= f + 10, paused.frame);
    assert.equal((await read()).ticks, paused.ticks);
    await key.press('Escape');
    await until(() => window.observePr88().phase === 'countdown');
    await page.waitForFunction(ticks => {
      const result = window.observePr88();
      return result.ticks > ticks && result.phase === 'running';
    }, paused.ticks);
    console.log('W-2 合格', JSON.stringify({ start: start.dist, turn: turn.n, nitro: boost.nitro, stop: stop.dist }));
  });
} finally {
  await app.close();
}
