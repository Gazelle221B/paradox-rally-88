// ページの入口。共有メモリを使える状態(分離)にしてから、本体を始める。
// 手元のサーバーは分離の見出しを自分で付けるので、Service Worker を登録しない。
import text from '../data/text/ja.json';

const words = text.shell;
const loading = document.getElementById('loading');
const progress = document.getElementById('progress');
const retry = document.getElementById('retry');
const root = new URL('./', location.href);
const worker = new URL('pr88-sw.js', root);
const flag = 'pr88IsolationReload';

progress.textContent = words.loading;
retry.textContent = words.retry;
retry.onclick = () => {
  history.replaceState(null, '');
  location.reload();
};

function explain(message, error) {
  if (error) console.error(error);
  loading.hidden = false;
  progress.textContent = message;
  retry.hidden = false;
  retry.focus();
}

async function register() {
  const registration = await navigator.serviceWorker.register(worker, { scope: root.href, updateViaCache: 'none' });
  if (!registration.active) await navigator.serviceWorker.ready;
}

async function isolate() {
  if (window.top !== window) return explain(words.embedded);
  // COOP でページの組が替わると、history.state は消えることがある。Service Worker を
  // 通った読み込み直しでも分離できないなら、もう一度やり直しても変わらない。
  const reloaded = navigator.serviceWorker?.controller?.scriptURL === worker.href &&
    performance.getEntriesByType('navigation')[0]?.type === 'reload';
  if (!navigator.serviceWorker || history.state?.[flag] || reloaded) return explain(words.notIsolated);

  progress.textContent = words.isolating;
  let timer;
  try {
    await Promise.race([register(), new Promise((_, reject) => {
      timer = setTimeout(() => reject(Error('Service Worker の準備が時間切れ')), 30000);
    })]);
    history.replaceState({ [flag]: true }, '');
    location.reload();
  } catch (error) {
    explain(words.notIsolated, error);
  } finally {
    clearTimeout(timer);
  }
}

async function start() {
  if (!navigator.gpu) return explain(words.noWebgpu);
  if (!window.crossOriginIsolated) return isolate();
  if (history.state?.[flag]) history.replaceState(null, '');
  const { play } = await import('./bridge.js');
  await play(error => explain(words.stopped, error));
}

start().catch(error => explain(words.failed, error));
