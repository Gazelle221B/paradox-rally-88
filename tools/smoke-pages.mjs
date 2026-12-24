// 起動試験 W-1 の (b) と W-9。 node tools/smoke-pages.mjs [URL]
// URL が無ければ、dist/ を、配布版と同じ条件(サブパス、分離の見出しなし)で開く。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { servePages } from './serve-pages.mjs';

const app = process.argv[2] ? { url: process.argv[2], close() {} } : await servePages();
try {
  assert.match(app.url, /^https?:\/\/[^?#]+\/$/, 'URL は、/ で終わるページのフォルダを渡す');
  const state = await smoke(app.url, async ({ open, ready, shot, query }) => {
    const visit = await open(query);
    const { page } = visit;
    const state = await ready(page);
    await page.waitForTimeout(1500);
    assert.equal(visit.navigations, 2, '初回は、開いてから1回だけ読み込み直す');
    const worker = await page.evaluate(async () => ({
      scope: (await navigator.serviceWorker.getRegistration()).scope,
      script: navigator.serviceWorker.controller.scriptURL,
    }));
    assert.deepEqual(worker, { scope: app.url, script: app.url + 'pr88-sw.js' });
    await shot(page, 'pages-1320');

    await page.reload();
    await ready(page);
    assert.equal(visit.navigations, 3, '2回目からは、読み込み直さない');

    // 強制の読み込み直し(Ctrl+Shift+R)は、Service Worker を通らない。1回で分離に戻る。
    const devtools = await page.context().newCDPSession(page);
    const isolated = page.waitForResponse(r => r.request().isNavigationRequest() && r.fromServiceWorker(), { timeout: 60000 });
    await devtools.send('Page.reload', { ignoreCache: true });
    await isolated;
    await ready(page);
    assert.equal(visit.navigations, 5, '強制の読み込み直しのあと、1回だけ読み込み直す');
    assert.equal(new URL(page.url()).search, query, '起動の引数が残る');
    // キーで本物の AudioContext を開き、Service Worker の下でも音が流れるかを見る。
    await page.keyboard.press('Enter');
    await page.waitForFunction(() => {
      const s = window.observePr88();
      return s.audioState === 'running' && s.heard > 0 && s.phase === 'running';
    }, undefined, { timeout: 15000 });
    const audio = await page.evaluate(() => window.observePr88());
    assert.ok(page.workers().length >= audio.workers + 1, '音のワーカーが無い');
    await page.waitForFunction(before => window.observePr88().heard > before + 4096, audio.heard);
    console.log('W-1 (b) 音の進行を確認', audio.rate, 'Hz', audio.heard);
    return state;
  });
  console.log('W-1 (b) の起動と W-9 合格', JSON.stringify(state));
} finally {
  await app.close();
}
