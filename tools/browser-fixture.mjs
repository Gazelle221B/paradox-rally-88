// 起動試験の土台。使い捨ての Chrome で開き、ページの誤りと、外への接続を集める。
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { chromium } from 'playwright-core';

// どの機械でも必ず通る数。既定の数(コアの数から決まる)と違えば、引数が効いたことも分かる。
const workers = 2;

export async function smoke(address, work) {
  const base = new URL(address);
  const problems = [];
  const browser = await chromium.launch({
    channel: 'chrome',
    args: ['--enable-gpu', '--no-proxy-server', `--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE ${base.hostname}`],
  });
  try {
    const context = await browser.newContext({ viewport: { width: 1320, height: 743 }, locale: 'ja-JP' });
    const outside = raw => {
      const url = new URL(raw);
      return !['data:', 'blob:'].includes(url.protocol) && !(url.origin === base.origin && url.pathname.startsWith(base.pathname));
    };
    context.on('request', request => { if (outside(request.url())) problems.push('外への要求 ' + request.url()); });
    context.on('response', response => { if (response.status() >= 400) problems.push(`HTTP ${response.status()} ${response.url()}`); });
    context.on('requestfailed', request => {
      // 分離のための読み込み直しは、途中のファイルを取り消す。同じファイルは、直後にもう一度読まれる。
      const reason = request.failure()?.errorText;
      if (reason !== 'net::ERR_ABORTED') problems.push(`${reason} ${request.url()}`);
    });
    context.on('weberror', error => problems.push('ページの誤り ' + error.error()));
    context.on('console', message => { if (message.type() === 'error') problems.push('コンソール ' + message.text()); });
    await context.addInitScript(() => {
      window.RTCPeerConnection = class { constructor() { console.error('外への接続 WebRTC'); } };
    });

    async function open(query) {
      const page = await context.newPage();
      page.on('websocket', socket => problems.push('外への接続 ' + socket.url()));
      const visit = { page, navigations: 0 };
      page.on('request', request => {
        if (request.isNavigationRequest() && request.frame() === page.mainFrame()) visit.navigations++;
      });
      await page.goto(base.href + query);
      return visit;
    }

    // 起動して、フレームが進み続けるところまで見る。
    async function ready(page) {
      await page.waitForFunction(() => window.observePr88?.().frame > 4 || document.querySelector('#retry')?.hidden === false,
        undefined, { timeout: 60000 });
      if (await page.locator('#retry').isVisible()) throw Error(await page.locator('#progress').innerText());
      const { frame } = await page.evaluate(() => window.observePr88());
      await page.waitForFunction(before => window.observePr88().frame > before + 10, frame, { timeout: 10000 });
      const state = await page.evaluate(() => window.observePr88());
      assert.equal(state.isolated, true, '分離されていない');
      assert.equal(state.workers, workers, '本体のスレッドの数');
      assert.ok(page.workers().length >= workers, `動いているワーカーは ${page.workers().length}`);
      assert.ok(state.adapter, 'GPU の名前が無い');
      assert.doesNotMatch(state.adapter, /swiftshader|llvmpipe|basic render/i, 'GPU を使っていない');
      assert.ok(state.wasmBytes > 0, 'wasm のメモリの大きさが無い');
      assert.equal(await page.locator('#loading').isVisible(), false, '読み込み中の画面が残っている');
      return state;
    }

    // PR に貼る画面。PR88_EVIDENCE にフォルダを書いたときだけ残す。
    async function shot(page, name) {
      if (!process.env.PR88_EVIDENCE) return;
      await mkdir(process.env.PR88_EVIDENCE, { recursive: true });
      await page.screenshot({ path: join(process.env.PR88_EVIDENCE, name + '.png') });
    }

    const result = await work({ open, ready, shot, query: `?instrument=on&workers=${workers}` });
    assert.deepEqual(problems, []);
    return result;
  } catch (error) {
    if (problems.length) console.error(problems.join('\n'));
    throw error;
  } finally {
    await browser.close();
  }
}
