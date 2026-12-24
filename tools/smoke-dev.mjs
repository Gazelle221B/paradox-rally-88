// M0 の調整画面。画面の入力だけで手触りを変え、ファイルも往復させる。
// 公開版の組み立て後は --public を付け、同じ引数が効かないことを確かめる。
import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { smoke } from './browser-fixture.mjs';
import { serve } from './serve.mjs';

const release = process.argv.includes('--public');
const app = await serve();
try {
  await smoke(app.url, async ({ open, ready, shot, query }) => {
    const extra = release ? '&pilot=human&seed=66&scene=gate-30&era=ancient&laps=1&assist=off&measure=click' : '';
    const { page } = await open(query + '&dev&mute&first88=off' + extra);
    const read = () => page.evaluate(() => window.observePr88());
    const initial = await ready(page);
    assert.equal(initial.phase, 'ready');
    assert.equal(initial.links, 0);
    assert.equal(initial.overdrive, false);
    assert.ok(initial.intervalMs > 0 && initial.cpuMs >= 0 && initial.draws > 0 && initial.triangles > 0);
    assert.ok(initial.gpuBytes > 0);
    assert.ok(initial.gpuMs === null || (initial.gpuMs > 0 && initial.gpuPassMs.length === 6));
    const panel = page.locator('.dev-panel');
    if (release) {
      assert.equal(await panel.count(), 0);
      assert.equal(initial.era, 'y1980');
      assert.equal(initial.laps, 5);
      assert.equal(initial.assist, 'easy');
      assert.equal(initial.first88, true);
      assert.equal(initial.pilot, false);
      assert.equal(initial.dist, 0);
      assert.deepEqual(await page.evaluate(async () => {
        const { Game } = await import('./pkg/pr88.js');
        return ['tuning', 'tune', 'apply_tuning', 'changes'].filter(k => k in Game.prototype);
      }), []);
      await page.keyboard.down('w');
      await page.waitForFunction(() => window.observePr88().dist > 4);
      assert.equal((await read()).era, 'y1980');
      console.log('公開用で調整画面・変更用の関数なし。試験用の引数は無効。手動で発進。');
      return;
    }

    assert.equal(initial.first88, false);
    const table = JSON.parse(await readFile(new URL('../data/tuning.json', import.meta.url)));
    assert.equal(await panel.locator('.dev-item').count(), table.length);
    const filter = panel.getByLabel('調整値の絞り込み');
    const field = name => panel.getByLabel(name + ' 数値', { exact: true });
    const button = name => panel.getByRole('button', { name, exact: true });
    const file = panel.locator('input[type=file]');
    const log = panel.getByRole('status');
    const load = async (contents, success) => {
      await file.setInputFiles({ name: 'tune.json', mimeType: 'application/json', buffer: Buffer.from(contents) });
      await log.filter({ hasText: success ? '読み込み完了' : '読み込み失敗' }).waitFor();
    };
    const set = async (name, number) => {
      await filter.fill(name);
      await field(name).fill(String(number));
      await field(name).press('Enter');
    };
    assert.ok(await field('計算の刻み').isDisabled());
    await set('成功の出口の速度', 50);
    assert.ok(Math.abs((await read()).mph - 50) < 1e-6);
    assert.equal((await read()).phase, 'ready', '数値欄の Enter で発進した');
    await set('加速', 4);
    await panel.getByLabel('加速 スライダー', { exact: true }).press('End');
    assert.equal(await field('加速').inputValue(), '12');
    await set('加速', 4);
    await button('変更のみ').click();
    await filter.fill('');
    assert.equal(await panel.locator('.dev-item:visible').count(), 2);
    const download = page.waitForEvent('download');
    await button('書き出し').click();
    const saved = await download;
    const bytes = await readFile(await saved.path());
    assert.deepEqual(JSON.parse(bytes), { '成功の出口の速度': 50, '加速': 4 });
    if (process.env.PR88_EVIDENCE) {
      await mkdir(process.env.PR88_EVIDENCE, { recursive: true });
      await saved.saveAs(join(process.env.PR88_EVIDENCE, 'tune.json'));
    }
    await button('すべて戻す').click();
    assert.equal(await panel.locator('.dev-item:visible').count(), 0);
    await load(bytes, true);
    await load('{"加速":11,"ゲージ":999}', false);
    assert.equal(await field('加速').inputValue(), '4');
    assert.equal(await panel.locator('.dev-item:visible').count(), 2);
    await set('加速', 90);
    assert.equal(await field('加速').inputValue(), '4');
    await load(bytes, true);
    await button('変更のみ').click();
    await filter.fill('加速');
    await filter.press('Escape');
    await page.waitForFunction(() => window.observePr88().frame > 55);
    await shot(page, 'tune');
    await page.keyboard.down('w');
    await page.waitForFunction(() => window.observePr88().ticks > 4);
    const after = async s => {
      await page.waitForFunction(t => window.observePr88().ticks >= t + 14, s.ticks);
      return read();
    };
    const acceleration = (a, b) => 60 * (b.speed - a.speed) / (b.ticks - a.ticks);
    const a = await read();
    const low = acceleration(a, await after(a));
    await set('加速', 12);
    const b = await read();
    const c = await after(b);
    const high = acceleration(b, c);
    assert.ok(low > 0 && high > low * 1.5, '変更前後の加速 ' + JSON.stringify({ low, high }));
    assert.ok(c.practice && c.dist > a.dist && c.ticks > a.ticks);
    await page.keyboard.up('w');
    await page.keyboard.press('Escape');
    await page.waitForFunction(() => window.observePr88().phase === 'paused');
    const paused = await read();
    await set('幅をつなぐ距離', 5);
    await page.waitForFunction(f => window.observePr88().frame > f + 8, paused.frame);
    assert.equal((await read()).ticks, paused.ticks);
    assert.equal((await read()).phase, 'paused');
    assert.equal(await field('幅をつなぐ距離').inputValue(), '5');
    await button('畳む').click();
    assert.ok(await panel.locator('.dev-body').isHidden());
    await button('開く').click();
    await button('すべて戻す').click();
    assert.ok((await read()).practice);
    const copy = await open('?mute&dev');
    await copy.page.locator('.dev-panel').waitFor();
    assert.equal(await copy.page.evaluate(() => typeof window.observePr88), 'undefined');
    assert.equal(await copy.page.getByLabel('加速 数値', { exact: true }).inputValue(), '7.5');
    console.log('調整・往復・不正値・一時停止・初期化 合格', JSON.stringify({
      entries: table.length, low, high, gpuMs: c.gpuMs, gpuPassMs: c.gpuPassMs,
      cpuMs: c.cpuMs, draws: c.draws, triangles: c.triangles, gpuBytes: c.gpuBytes,
    }));
  });
} finally {
  await app.close();
}
