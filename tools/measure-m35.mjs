// 手元の開発版を Chrome で測る。画像と計測結果は Git の外へ保存する。
import { mkdir, writeFile } from 'node:fs/promises';
import { realpathSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { quantile } from './measure-m1.mjs';

const finite = Number.isFinite;
export const variants = [
  { id: 'standard', quality: 'standard' },
  { id: 'light', quality: 'light' },
  { id: 'no-mirror', quality: 'standard', mirror: '0' },
  { id: 'no-msaa', quality: 'standard', msaa: '0' },
  { id: 'no-blur', quality: 'standard', blur: '0' },
];
export function distribution(values) {
  const a = values.filter(finite);
  return { n: a.length, mean: a.length ? a.reduce((x, y) => x + y, 0) / a.length : null,
    median: quantile(a, .5), p95: quantile(a, .95), max: a.length ? Math.max(...a) : null };
}
export function analyze(rows, quality) {
  const light = quality === 'light';
  const metric = key => distribution(rows.map(r => r[key]));
  const interval = metric('intervalMs');
  const elapsed = rows.reduce((sum, r) => sum + (finite(r.intervalMs) && r.intervalMs > 0 ? r.intervalMs : 0), 0);
  const positive = rows.filter(r => finite(r.intervalMs) && r.intervalMs > 0);
  const max = key => metric(key).max;
  const limit = light ? 33.3 : 16.7;
  const budget = (key, ceiling) => ({ max: max(key), limit: ceiling,
    passed: rows.length && rows.every(r => finite(r[key])) ? max(key) <= ceiling : null });
  const gpuRows = rows.filter(r => Array.isArray(r.gpuPassMs) && r.gpuPassMs.some(x => x > 0));
  const stages = ['shadow', 'mirror', 'main', 'post'].map((name, i) => ({ name,
    ...distribution(rows.map(r => r.gpuStagesMs?.[i])) }));
  return { frames: rows.length, intervalMs: interval,
    fps: { average: elapsed > 0 ? positive.length * 1000 / elapsed : null,
      minimum: interval.max > 0 ? 1000 / interval.max : null },
    frameTarget: { ms: limit, passed: rows.length >= 120 && rows.every(r => finite(r.intervalMs) && r.intervalMs > 0) ? interval.p95 <= limit : null },
    cpuMs: metric('cpuMs'), updateMs: metric('updateMs'), pictureMs: metric('pictureMs'), commandsMs: metric('commandsMs'),
    gpuMs: distribution(gpuRows.map(r => r.gpuPassMs.reduce((s, x) => s + x, 0))), gpuStagesMs: stages,
    gpuPassMs: Array.from({ length: Math.max(0, ...gpuRows.map(r => r.gpuPassMs.length)) }, (_, i) => distribution(gpuRows.map(r => r.gpuPassMs[i]))),
    counts: { draws: budget('draws', light ? 350 : 600), mainDraws: budget('mainDraws', light ? 200 : 250),
      triangles: budget('triangles', light ? 500_000 : 1_500_000) },
    bytes: { wasm: budget('wasmBytes', 1024 ** 3), texture: budget('textureBytes', (light ? 96 : 256) * 1_000_000),
      geometry: budget('geometryBytes', (light ? 48 : 64) * 1_000_000), target: metric('targetBytes'), gpu: metric('gpuBytes') },
  };
}
export function parseArgs(args) {
  const out = { uncapped: false, cpuRate: 1, seconds: 30, variants: variants.map(v => v.id), shots: null, timeout: 180 };
  for (let i = 0; i < args.length; i++) {
    const key = args[i];
    if (key === '--uncapped') { out.uncapped = true; continue; }
    if (key === '--cpu-rate' && ['1', '4'].includes(args[i + 1])) { out.cpuRate = Number(args[++i]); continue; }
    if (!['--url', '--output', '--shots', '--seconds', '--variants', '--timeout'].includes(key) || !args[i + 1]) throw Error('Unknown or missing option ' + key);
    const value = args[++i];
    if (key === '--variants') out.variants = value.split(',');
    else if (['--seconds', '--timeout'].includes(key)) out[key.slice(2)] = Number(value);
    else out[key.slice(2)] = value;
  }
  if (!out.url || !out.output || !finite(out.seconds) || out.seconds < 2 || out.seconds > 600 ||
      !finite(out.timeout) || out.timeout < out.seconds || out.timeout > 3600 ||
      out.variants.some(v => !variants.some(x => x.id === v)) || new Set(out.variants).size !== out.variants.length) {
    throw Error('node tools/measure-m35.mjs --url http://127.0.0.1:7392/ --output <G:/report.json> [--seconds 30] [--uncapped] [--cpu-rate 4] [--shots <G:/screens>] [--variants standard,light,no-mirror,no-msaa,no-blur]');
  }
  const url = new URL(out.url);
  if (!['127.0.0.1', 'localhost', '[::1]'].includes(url.hostname) || url.protocol !== 'http:') throw Error('Use the local development server');
  return out;
}

export async function measure(options) {
  const { chromium } = await import('playwright-core');
  const root = new URL(options.url);
  const problems = [];
  const browser = await chromium.launch({ channel: 'chrome', args: ['--enable-gpu', '--no-proxy-server',
    ...(options.uncapped ? ['--disable-frame-rate-limit'] : []),
    `--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE ${root.hostname}`] });
  const report = { version: 1, uncapped: options.uncapped, cpuRate: options.cpuRate, url: root.href, date: new Date().toISOString(), runs: [], images: [],
    limits: ['Measured GPU times can lag the drawn frame. No physical display latency measurement.',
      'R-6 requires a separate explicitly selected integrated GPU run. Light quality alone does not prove it.',
      'R-7 and R-10 require human visual review. R-9 requires production time records.',
      'Zero transfer sizes can mean cache or unavailable timing. They are not file size evidence.'] };
  try {
    for (const variant of variants.filter(v => options.variants.includes(v.id))) {
      const width = variant.quality === 'light' ? 1280 : 1920, height = variant.quality === 'light' ? 720 : 1080;
      const context = await browser.newContext({ viewport: { width, height }, deviceScaleFactor: 1 });
      context.on('request', req => {
        const u = new URL(req.url());
        if (!['data:', 'blob:'].includes(u.protocol) && u.origin !== root.origin) problems.push('Outside origin ' + u.href);
      });
      context.on('weberror', e => problems.push(String(e.error())));
      const page = await context.newPage();
      if (options.cpuRate === 4) {
        const session = await context.newCDPSession(page);
        await session.send('Emulation.setCPUThrottlingRate', { rate: 4 });
      }
      page.on('console', m => { if (m.type() === 'error') problems.push(m.text()); });
      await page.addInitScript(() => {
        const watch = () => {
          const s = window.observePr88?.();
          if (s?.frame > 0 && !window.m35FirstFrame) window.m35FirstFrame = performance.now();
          if (s?.night === true && s?.hi === true && !window.m35HiReady) window.m35HiReady = performance.now();
          if (!(window.m35FirstFrame && (window.m35HiReady || location.search.includes('quality=light')))) requestAnimationFrame(watch);
        };
        requestAnimationFrame(watch);
      });
      page.on('response', r => { if (r.status() >= 400) problems.push('HTTP ' + r.status() + ' ' + r.url()); });
      const urlFor = (view, photo = false) => {
        const u = new URL(root); u.search = '';
        for (const [k, v] of Object.entries({ scene: 'gate-40', mute: '1', quality: variant.quality,
          instrument: 'on', workers: '2', first88: 'off', ...variant, view })) if (k !== 'id') u.searchParams.set(k, v);
        if (photo) u.searchParams.set('photo', '60');
        return u.href;
      };
      try {
        await page.goto(urlFor('drive'));
        await page.waitForFunction(() => window.observePr88?.().frame > 5, null, { timeout: 90000 });
        const first = await page.evaluate(() => ({ at: performance.now(), ...window.observePr88() }));
        if (!first.adapter || /swiftshader|llvmpipe|basic render/i.test(first.adapter)) throw Error('Hardware GPU required ' + first.adapter);
        await page.keyboard.down('w');
        if (await page.evaluate(() => window.observePr88().phase === 'ready')) await page.keyboard.press('Enter');
        await page.waitForFunction(standard => { const s = window.observePr88(); return s.night === true && (!standard || s.hi === true); }, variant.quality === 'standard', { timeout: 90000 });
        const { firstDrawMs, hiReadyMs } = await page.evaluate(() => ({ firstDrawMs: window.m35FirstFrame ?? null, hiReadyMs: window.m35HiReady ?? null }));
        const resolution = await page.locator('canvas#game').evaluate(c => ({ width: c.width, height: c.height, cssWidth: c.clientWidth, cssHeight: c.clientHeight, dpr: devicePixelRatio }));
        if (resolution.width !== width || resolution.height !== height) throw Error('Unexpected canvas resolution ' + JSON.stringify(resolution));
        const result = await page.evaluate(({ seconds, timeout, standard }) => new Promise(resolve => {
          const rows = [], began = performance.now();
          let previous = -1, duration = 0, retryAt = -10000, restarts = 0, rejected = 0, retryPending = false;
          const fields = ['frame', 'phase', 'night', 'hi', 'reflection', 'dist', 'intervalMs', 'cpuMs', 'updateMs', 'pictureMs', 'commandsMs',
            'draws', 'mainDraws', 'carTriangles', 'triangles', 'wasmBytes', 'gpuPassMs', 'gpuStagesMs', 'gpuBytes', 'textureBytes', 'geometryBytes', 'targetBytes'];
          function tick() {
            const now = performance.now(), s = window.observePr88();
            if (s.frame !== previous) {
              previous = s.frame;
              if (s.night === true && (!standard || s.hi === true) && s.phase === 'running' && s.intervalMs > 0 && now - retryAt > 1200) {
                const r = { at: now }; for (const key of fields) if (s[key] !== undefined) r[key] = s[key];
                rows.push(r); duration += s.intervalMs / 1000;
              } else rejected++;
              const key = (name, code) => { for (const type of ['keydown', 'keyup']) window.dispatchEvent(new KeyboardEvent(type, { key: name, code, bubbles: true })); };
              if (retryPending && s.phase === 'paused') {
                key('r', 'KeyR'); retryPending = false; restarts++;
              } else if (!retryPending && (s.result || ['tunnel', 'blackout', 'finished'].includes(s.phase) ||
                (s.night === false && s.phase === 'running')) && now - retryAt > 2000) {
                if (s.phase === 'finished') { key('Enter', 'Enter'); restarts++; }
                else { key('Escape', 'Escape'); retryPending = true; }
                retryAt = now;
              }
            }
            if (duration >= seconds || now - began >= timeout * 1000) resolve({ rows, seconds: duration, wallSeconds: (now - began) / 1000,
              restarts, rejected, complete: duration >= seconds });
            else requestAnimationFrame(tick);
          }
          requestAnimationFrame(tick);
        }), { seconds: options.seconds, timeout: options.timeout, standard: variant.quality === 'standard' });
        await page.keyboard.up('w');
        const resources = await page.evaluate(() => performance.getEntriesByType('resource').map(r => ({
          name: new URL(r.name).pathname, durationMs: r.duration, transferBytes: r.transferSize, encodedBytes: r.encodedBodySize,
          decodedBytes: r.decodedBodySize, startMs: r.startTime, endMs: r.responseEnd })));
        const assets = resources.filter(r => /\.pak$/.test(r.name));
        const download = { resources: resources.length, assets: assets.length,
          encodedBytes: assets.reduce((sum, r) => sum + r.encodedBytes, 0),
          transferBytes: assets.reduce((sum, r) => sum + r.transferBytes, 0),
          largestAssetBytes: assets.length ? Math.max(...assets.map(r => r.encodedBytes)) : null,
          lastAssetMs: assets.length ? Math.max(...assets.map(r => r.endMs)) : null,
          sizeAvailable: assets.length > 0 && assets.every(r => r.encodedBytes > 0) };
        const run = { variant, resolution, adapter: first.adapter, firstDrawMs, hiReadyMs, resources, download,
          visualLoad: first.visualLoad, ...result, summary: analyze(result.rows, variant.quality) };
        report.runs.push(run);
        console.log(variant.id, JSON.stringify({ frames: run.summary.frames, seconds: result.seconds, complete: result.complete,
          intervalP95: run.summary.intervalMs.p95, fps: run.summary.fps, gpuP95: run.summary.gpuMs.p95 }));
        if (options.shots) {
          await mkdir(options.shots, { recursive: true });
          for (const view of variant.id === 'standard' ? ['drive', 'front', 'side'] : ['drive']) {
            await page.goto(urlFor(view, true));
            await page.waitForFunction(standard => { const s = window.observePr88?.(); return s?.frame > 5 && s.night === true && (!standard || s.hi === true); }, variant.quality === 'standard', { timeout: 90000 });
            const path = join(resolve(options.shots), variant.id + '-' + view + '.png');
            const state = await page.evaluate(() => window.observePr88());
            const expected = variant.quality === 'light' ? 36269 : 107872;
            if (state.carTriangles !== expected) throw Error('Unexpected car geometry for ' + view + ': ' + state.carTriangles);
            await page.screenshot({ path, animations: 'disabled' });
            report.images.push({ variant: variant.id, view, path, state });
          }
        }
      } catch (error) {
        problems.push(variant.id + ': ' + (error.stack || error.message));
      } finally { await context.close(); }
    }
  } finally { await browser.close(); }
  report.problems = problems;
  await writeFile(options.output, JSON.stringify(report, null, 2) + '\n', { flag: 'wx' });
  if (problems.length || report.runs.some(r => !r.complete)) throw Error('Measurement incomplete. See report ' + options.output);
  return report;
}
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try { await measure(parseArgs(process.argv.slice(2))); }
  catch (e) { console.error(e.stack || e); process.exitCode = 1; }
}
