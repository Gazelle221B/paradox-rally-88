// W-2 と S-17 を通しで試す。W を押したまま、50msごとに A / D / 離すを選ぶ。
// ゲームの自動運転、ニトロ、ブレーキは使わない。1周ずつの試験では初回補助も切る。
// --five は標準の設定で保存を試す。どちらも人が走った記録には数えない。
import assert from 'node:assert/strict';
import { direction, interval } from './key-steering.mjs';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

async function driveLap(page, lap, start) {
  await page.waitForFunction(i => {
    const s = window.observePr88();
    return s.phase === 'running' && s.lap === i;
  }, lap, { timeout: 10000 });
  // ゲートを越えると、トンネル内で表示が次の時代に切り替わる。
  const era = await page.evaluate(() => window.observePr88().era);
  let on = null, changes = 0, offset = 0, gauge = start.gauge, maxLinks = 0;
  for (let next = interval; ; next += interval) {
    const handle = await page.waitForFunction(t => {
      const s = window.observePr88();
      return (s.ticks >= t || s.phase !== 'running') && s;
    }, next, { timeout: 5000 });
    const s = await handle.jsonValue();
    await handle.dispose();
    // S-17 は無事故で1周。W-5 は事故のある周も含め、保存された値を実際の通過時刻と照合する。
    if (start.laps === 1) assert.equal(s.mishap, null);
    if (s.phase === 'blackout') {
      if (on) await page.keyboard.up(on);
      on = null;
      await page.waitForFunction(() => window.observePr88().phase === 'running', undefined, { timeout: 5000 });
      continue;
    }
    // 連結でゲージは増える。キーを押さない限りニトロは発動も消費もしない。
    assert.equal(s.nitro, 0);
    if (s.gate?.lap !== lap || s.gate.success) assert.ok(s.gauge >= gauge);
    gauge = s.gauge;
    maxLinks = Math.max(maxLinks, s.links);
    assert.equal(s.slip, 0);
    if (s.gate?.lap === lap) {
      assert.equal(s.phase, lap === start.laps ? 'finished' : 'tunnel');
      assert.equal(s.practice, false);
      assert.ok(changes > 0, '左右のキーを送っていない');
      assert.equal(!!(s.warped & (1 << (lap - 1))), s.gate.success);
      if (start.laps === 1) {
        assert.equal(s.gate.success, true);
        assert.ok(maxLinks >= 3 && gauge > start.gauge, '連結でゲージが増えていない');
      }
      const mishap = s.mishap?.lap === lap ? s.mishap.cause : null;
      console.log('W-2', JSON.stringify({ era, changes, offset, maxLinks, gauge, mishap, ...s.gate, practice: s.practice }));
      if (on) await page.keyboard.up(on);
      return { era, end: s };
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
}

// W-5。標準の5周を走り終え、各時代の保存値をブラウザから読み直す。
async function verifySave(page, ready, finish, times) {
  await page.waitForFunction(() => window.observePr88().result);
  assert.ok(finish.completed && finish.newBest);
  await page.reload();
  const restored = await ready(page);
  assert.ok(restored.completed && restored.gentle && !restored.first88);
  assert.equal(restored.bestMillis, times.y1980);
  assert.equal(restored.saveReadOnly, false);
  const saved = await page.evaluate(async () => {
    const db = await new Promise((ok, fail) => {
      const req = indexedDB.open('pr88');
      req.onsuccess = () => ok(req.result);
      req.onerror = () => fail(req.error);
    });
    try {
      const kv = db.transaction('kv').objectStore('kv');
      const get = key => new Promise((ok, fail) => {
        const req = kv.get(key);
        req.onsuccess = () => ok(req.result);
        req.onerror = () => fail(req.error);
      });
      const [bytes, modern, ancient] = await Promise.all([
        get('profile'), get('run/y1980/ghost'), get('run/ancient/ghost')]);
      return { profile: JSON.parse(new TextDecoder().decode(bytes)), sizes: [modern.byteLength, ancient.byteLength] };
    } finally { db.close(); }
  });
  assert.deepEqual(saved.profile.best, times);
  assert.equal(saved.profile.totals['y1980,ancient,nearfut,ancient,farfut'], finish.millis);
  assert.ok(saved.sizes.every(length => length > 0));
  console.log('W-5', JSON.stringify(saved));
}

const five = process.argv.includes('--five');
const app = await serve({ folder: process.argv.slice(2).find(v => !v.startsWith('--')) });
try {
  await smoke(app.url, async ({ open, ready, query, shot }) => {
    for (const era of five ? ['y1980'] : ['y1980', 'ancient']) {
      const { page } = await open(query + '&mute' + (five ? '' : '&laps=1&assist=easy&first88=off&era=' + era));
      const start = await ready(page);
      assert.equal(start.era, era);
      assert.equal(start.laps, five ? 5 : 1);
      assert.equal(start.first88, five);
      assert.equal(start.pilot, false);
      assert.equal(start.assist, 'easy');
      if (five) await page.keyboard.press('l');
      await page.keyboard.down('w');
      const times = {};
      for (let lap = 1; lap <= start.laps; lap++) {
        const { era: lapEra, end } = await driveLap(page, lap, start);
        assert.equal(lapEra, five ? ['y1980', 'ancient', 'nearfut', 'ancient', 'farfut'][lap - 1] : era);
        const ms = Math.round(end.gate.seconds * 1000);
        times[lapEra] = Math.min(times[lapEra] ?? Infinity, ms);
        if (lap === start.laps) {
          await page.keyboard.up('w');
          await shot(page, era + '-keys');
          if (five) await verifySave(page, ready, end, times);
        }
      }
      await page.close();
    }
  });
} finally {
  await app.close();
}
