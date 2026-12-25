// 起動試験 W-1 の (b) と W-9。 node tools/smoke-pages.mjs [URL か、組み立てたフォルダ]
// URL でなければ、そのフォルダ(無ければ dist/)を、配布版と同じ条件(サブパス、分離の見出しなし)で開く。
import assert from 'node:assert/strict';
import { smoke } from './browser-fixture.mjs';
import { servePages } from './serve-pages.mjs';

const target = process.argv[2];
const app = /^https?:/.test(target) ? { url: target, close() {} } : await servePages({ folder: target });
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
    // 配布一覧にある pak が、最後まで届いて使われるかを見る。
    const listed = await page.evaluate(async () => {
      const meta = document.querySelector('meta[name="pr88-manifest"]');
      return meta ? (await (await fetch(meta.content)).json()).files.map(row => row.name) : [];
    });
    if (listed.length) {
      await page.waitForFunction(names => {
        const s = window.observePr88();
        const songTotal = names.filter(n => n.startsWith('song-')).length;
        const more = songTotal - s.songs.ids.length;
        const expectedLoaded = Math.min(songTotal, 10);
        return (!names.includes('car-2-hi') || s.visualLoad.hi) &&
          (more < 1 || s.songs.more?.done) &&
          (songTotal === 0 || s.songsLoaded >= expectedLoaded);
      }, listed, { timeout: 120000 });
      const got = await page.evaluate(() => window.observePr88());
      assert.equal(got.visualLoad.loaded, listed.includes('car-2'), '車と街');
      assert.equal(Boolean(got.visualLoad.expedition), listed.includes('era-ancient'), '古代と相棒');
      assert.equal(got.songs.calls.loaded, listed.includes('companion'), '相棒の声');
      assert.equal(got.songs.error, null);
      assert.deepEqual(got.songs.more?.errors ?? [], []);
      const listedSongs = listed.filter(n => n.startsWith('song-')).length;
      assert.equal(got.songs.ids.length + (got.songs.more?.ids.length ?? 0), Math.min(listedSongs, 10), '常駐曲数');
      assert.equal(got.songsLoaded, Math.min(listedSongs, 10), '復号完了数');
      assert.equal(got.songs.more?.available?.length ?? 0, Math.max(0, listedSongs - 2), '配布一覧の全曲');
      assert.ok(got.wasmBytes < 1_750_000_000, `WASM メモリが上限に近すぎる: ${got.wasmBytes}`);
      console.log('配布一覧の pak', listed.length, '個を確認', JSON.stringify(got.visualLoad), 'songsLoaded=', got.songsLoaded, 'wasmBytes=', got.wasmBytes);
    }
    return state;
  });
  console.log('W-1 (b) の起動と W-9 合格', JSON.stringify(state));
} finally {
  await app.close();
}
