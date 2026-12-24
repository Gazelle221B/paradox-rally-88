// 開発版の実曲で、画面の印、トンネル中のポーズ、次の曲の入りを確かめる。
import assert from 'node:assert/strict';
import { setTimeout as delay } from 'node:timers/promises';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const [folder, songs] = process.argv.slice(2);
if (!folder || !songs) throw Error('node tools/smoke-m2.mjs <dist> <pak のフォルダ>');
const app = await serve({ folder, songs });
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    const { page } = await open(query + '&measure=m2&pilot=ideal&first88=off');
    const initial = await ready(page);
    assert.deepEqual(initial.songs.ids, ['eighties', 'ancient'], initial.songs.error);
    assert.ok(initial.pilot, '開発版で試してください');
    const read = () => page.evaluate(() => window.observePr88());
    const until = fn => page.waitForFunction(fn, undefined, { timeout: 100000 });
    await page.keyboard.press('Enter');
    await until(() => {
      const s = window.observePr88();
      return s.liveOverdrive && s.vocalStage >= 3 && s.links >= 3;
    });
    await shot(page, 'm2-overdrive');
    await until(() => {
      const s = window.observePr88();
      return s.phase === 'tunnel' && s.bandPosition > 0.6 && s.bandPosition < 0.9;
    });
    const gate = await read();
    await shot(page, 'm2-warp');
    await page.keyboard.press('Escape');
    await until(() => {
      const s = window.observePr88();
      return s.phase === 'paused' && s.audioState === 'suspended';
    });
    const stopped = await read();
    assert.notEqual(stopped.marksGeneration, gate.marksGeneration);
    await delay(710); // ワーカーが休んでから、曲の入れ替えの途中へ戻る。
    await page.keyboard.press('Enter');
    await until(() => {
      const s = window.observePr88();
      return s.phase === 'tunnel' && s.bandPosition > 0.5 && s.audioState === 'running';
    });
    const resumed = await read();
    assert.equal(resumed.marksGeneration, stopped.marksGeneration);
    await until(() => {
      const s = window.observePr88();
      return s.phase === 'running' && s.lap === 2 && s.vocalStage === 2;
    });
    const next = await read();
    assert.equal(next.bandPosition, 0);
    assert.equal(next.era, 'ancient');
    assert.equal(next.gaps, 0);
    assert.ok(next.producer.lab.frames > 0);
    await shot(page, 'm2-vocal');
    console.log(JSON.stringify({
      songs: initial.songs, adapter: initial.adapter, rate: next.rate,
      blend: gate.bandPosition, generation: [gate.marksGeneration, resumed.marksGeneration],
      era: next.era, stage: next.vocalStage, gaps: next.gaps,
    }));
  });
} finally {
  await app.close();
}
