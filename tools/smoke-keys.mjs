// W-2 と S-17 を通しで試す。W を押したまま、100msごとに A / D / 離すを選ぶ。
// ゲームの自動運転、初回補助、ニトロ、ブレーキは使わない。人が走った記録には数えない。
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const entries = JSON.parse(await readFile(new URL('../data/tuning.json', import.meta.url), 'utf8'));
const value = name => entries.find(row => row.name === name).value;
const wheelbase = value('前後の車輪の間');
const angle = value('最大の舵角') * Math.PI / 180;
const reduction = 1 - value('キーボードの舵・88 mph での範囲') / 100;
const interval = Math.round(value('計算の刻み') / 10);

function direction(s) {
  // 車の向きと中心からのずれを、道の曲率に加えて戻す。細かい修正は補助に任せる。
  const r = 1.5 / Math.max(5, s.speed);
  const k = s.curvature * Math.cos(s.psi) / (1 - s.n * s.curvature)
    - r * r * s.n - 2 * r * Math.sin(s.psi);
  const wheel = Math.atan(wheelbase * k) / (angle * (1 - reduction * Math.min(1, s.mph / 88)));
  return Math.abs(wheel) < 0.14 ? null : wheel > 0 ? 'a' : 'd';
}

const app = await serve();
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    for (const era of ['y1980', 'ancient']) {
      const { page } = await open(query + '&laps=1&assist=easy&first88=off&mute&era=' + era);
      const start = await ready(page);
      assert.equal(start.era, era);
      assert.equal(start.laps, 1);
      assert.equal(start.first88, false);
      assert.equal(start.pilot, false);
      assert.equal(start.assist, 'easy');
      await page.keyboard.down('w');
      await page.waitForFunction(() => window.observePr88().phase === 'running', undefined, { timeout: 10000 });
      let on = null, changes = 0, offset = 0;
      for (let next = interval; ; next += interval) {
        const handle = await page.waitForFunction(t => {
          const s = window.observePr88();
          return (s.ticks >= t || s.phase !== 'running') && s;
        }, next, { timeout: 5000 });
        const s = await handle.jsonValue();
        await handle.dispose();
        assert.equal(s.mishap, null);
        assert.equal(s.gauge, start.gauge);
        assert.equal(s.slip, 0);
        if (s.gate) {
          assert.equal(s.phase, 'finished');
          assert.equal(s.gate.success, true);
          assert.equal(s.practice, false);
          assert.ok(changes > 0, '左右のキーを送っていない');
          assert.equal(s.warped, 1);
          await shot(page, era + '-keys');
          console.log('W-2 / S-17', JSON.stringify({ era, changes, offset, ...s.gate, practice: s.practice }));
          break;
        }
        assert.equal(s.phase, 'running');
        assert.ok(s.ticks < 5400, '90秒以内にゴールしなかった');
        offset = Math.max(offset, Math.abs(s.n));
        const key = direction(s);
        if (on !== key) {
          if (on) await page.keyboard.up(on);
          if (key) await page.keyboard.down(key);
          on = key;
          changes++;
        }
        // フレームが飛んでも、過ぎた入力をまとめて送り直さない。
        next = Math.floor(s.ticks / interval) * interval;
      }
      await page.keyboard.up('w');
      if (on) await page.keyboard.up(on);
      await page.close();
    }
  });
} finally {
  await app.close();
}
