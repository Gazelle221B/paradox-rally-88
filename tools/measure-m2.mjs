// Local M2 timing evidence. Device timestamps measure the reported output clock.
// Physical speaker/display latency still needs an external recording.
import { writeFile } from 'node:fs/promises';
import { realpathSync } from 'node:fs';
import { pathToFileURL } from 'node:url';
import { quantile } from './measure-m1.mjs';

const finite = Number.isFinite;
const distribution = values => ({ n: values.length, median: quantile(values, .5),
  p95: quantile(values, .95), max: values.length ? Math.max(...values) : null });

// taken identifies the start of the callback at contextFrame. Timestamp contextTime
// identifies the context frame currently reaching the reported output device.
export function audibleTime(frame, timing) {
  if (![frame, timing?.taken, timing?.contextFrame, timing?.contextTime,
    timing?.performanceTime, timing?.rate].every(finite) || timing.rate <= 0 || timing.contextTime <= 0) return null;
  return timing.performanceTime + ((timing.contextFrame + frame - timing.taken) / timing.rate - timing.contextTime) * 1000;
}

// A cancelled flag alone cannot prove the GDD's same-beat round-trip exception.
export function linkExclusions(rows) {
  const cancelled = new Set(), groups = new Map();
  for (const e of rows) {
    if (e.interrupted || !finite(e.closedAt)) continue;
    const key = `${e.device}/${e.generation}/${e.closedAt}`;
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push(e);
  }
  for (const group of groups.values()) {
    group.sort((a,b) => a.commandFrame - b.commandFrame || a.id - b.id);
    if (group.length < 2 || group.some((e,i) => !e.cancelled || ![e.commandFrame,e.from,e.to].every(Number.isSafeInteger) ||
      e.commandFrame > e.closedAt || e.from === e.to || (i > 0 && e.from !== group[i-1].to))) continue;
    if (group.at(-1).to === group[0].from) for (const e of group) cancelled.add(e);
  }
  return cancelled;
}

export function analyzeM2(report) {
  if (report.v !== 1 || !Array.isArray(report.beats) || !Array.isArray(report.links) ||
      !finite(report.seconds) || report.seconds <= 0) throw Error('M2 measurement shape is invalid');
  const seen = new Set(), beats = [], exclusions = {};
  for (const b of report.beats) {
    const key = `${b.device}/${b.generation}/${b.frame}`;
    if (seen.has(key)) continue;
    seen.add(key);
    const reason = b.exclude || (!finite(b.presentedAt) || !finite(b.audibleAt) ? 'missing-clock' : null);
    if (reason) exclusions[reason] = (exclusions[reason] || 0) + 1;
    else beats.push({ ...b, errorMs: b.presentedAt - b.audibleAt });
  }
  const excluded = Object.values(exclusions).reduce((a,b) => a + b, 0);
  const within = beats.filter(b => Math.abs(b.errorMs) <= 16.7).length;
  const fraction = beats.length ? within / beats.length : null;
  // Only the three interruptions in the GDD can reduce the denominator.
  // An unavailable or stale clock gives no evidence that the beat was on time.
  const interruptedBeats = (exclusions.gap || 0) + (exclusions.pause || 0) + (exclusions.device || 0);
  const eligible = seen.size - interruptedBeats;
  const confirmedFraction = eligible ? within / eligible : null;
  const minutes = [];
  for (let minute = 0; minute < Math.ceil((report.seconds - .1) / 60); minute++) {
    const errors = beats.filter(b => b.elapsed >= minute * 60 && b.elapsed < (minute + 1) * 60).map(b => b.errorMs);
    minutes.push({ minute, ...distribution(errors) });
  }
  const elapsed = report.beats.map(b => b.elapsed).filter(finite).sort((a,b) => a-b);
  const longestUnobserved = elapsed.length ? Math.max(elapsed[0], report.seconds - elapsed.at(-1),
    ...elapsed.slice(1).map((at,i) => at-elapsed[i])) : report.seconds;
  const missingCoverage = report.seconds >= 600 && (beats.length < report.seconds * 80 / 60 * .95 ||
    minutes.some(m => m.n === 0) || longestUnobserved > 5);
  const cancelled = linkExclusions(report.links);
  const interrupted = report.links.filter(e => e.interrupted);
  const links = report.links.filter(e => !cancelled.has(e) && !e.interrupted);
  const complete = links.filter(e => [e.commandFrame,e.responseFrame,e.rate,e.limitFrames].every(finite) && e.rate > 0 && e.limitFrames > 0);
  const incomplete = links.filter(e => !complete.includes(e));
  const failed = complete.filter(e => e.responseFrame < e.commandFrame || e.responseFrame - e.commandFrame > e.limitFrames);
  const generationMs = complete.map(e => (e.responseFrame - e.commandFrame) * 1000 / e.rate);
  const drawnMs = complete.filter(e => finite(e.heardAt) && finite(e.requestAt)).map(e =>
    e.heardAt - e.requestAt - (e.responseFrame - e.commandFrame) * 1000 / e.rate);
  const deviceMs = complete.filter(e => finite(e.audibleAt) && finite(e.requestAt)).map(e =>
    e.audibleAt - e.requestAt - (e.responseFrame - e.commandFrame) * 1000 / e.rate);
  const hasBoth = complete.some(e => e.kind === 'increase') && complete.some(e => e.kind === 'decrease');
  // L-1(i) is the mixer's beat deadline. L-1(ii) also needs the output
  // timestamp for every link. A missing observation cannot certify a device.
  const overTarget = deviceMs.filter(ms => ms > 100).length;
  const withinDeviceTarget = overTarget ? false :
    !hasBoth || deviceMs.length !== links.length || deviceMs.some(ms => ms < 0) ? null : true;
  const invalidCancellationFlags = links.filter(e => e.cancelled).length;
  const producer = {};
  for (const kind of ['normal', 'lab']) {
    const p = report.producer?.[kind];
    producer[kind] = p && [p.frames,p.computeMs,p.maxChunkMs,report.rate].every(finite) && p.frames > 0 && report.rate > 0
      ? { ...p, realTimeFraction: p.computeMs / (1000 * (finite(p.audioSeconds) && p.audioSeconds > 0 ? p.audioSeconds : p.frames / report.rate)) } : null;
  }
  const gapCount = report.gaps;
  return { v: 1, seconds: report.seconds, slow: !!report.slow,
    L1: { passed: failed.length || incomplete.length || invalidCancellationFlags ? false : !hasBoth ? null : true,
      changes: links.length, completed: complete.length, cancelled: cancelled.size, interrupted: interrupted.length,
      exclusions: { sameBeatRoundTrip: cancelled.size, interrupted: interrupted.length },
      invalidCancellationFlags, incomplete,
      failures: failed, generationMs: distribution(generationMs), reportedDeviceDelayMs: distribution(deviceMs),
      withinDeviceTarget, overTarget, missingDeviceTimes: links.length - deviceMs.length,
      nearestPictureDelayMs: distribution(drawnMs),
      pictureMinusAudioMs: distribution(complete.filter(e => finite(e.heardAt) && finite(e.audibleAt)).map(e => e.heardAt-e.audibleAt)) },
    L2: { passed: report.seconds < 600 || !seen.size || missingCoverage ? null :
      excluded / seen.size > .01 ? false : confirmedFraction >= .95,
      beats: seen.size, included: beats.length, excluded, exclusions,
      eligible, within, confirmedFraction,
      withinFrameFraction: fraction, absoluteErrorMs: distribution(beats.map(b => Math.abs(b.errorMs))), minutes,
      missingCoverage, longestUnobservedSeconds: longestUnobserved },
    L4: { passed: !producer.normal || !producer.lab || !finite(gapCount) ? null :
      producer.lab.realTimeFraction <= .25 && gapCount === 0,
      producer, gaps: finite(gapCount) ? gapCount : null,
      fallbackRequired: !!report.slow && finite(gapCount) && gapCount > 0 },
    limits: ['Device-reported timing only. Physical speaker and display latency is unmeasured.',
      'Short runs validate collection but cannot pass the ten-minute criterion.'] };
}

export function parseArgs(args) {
  const options = { seconds: 600, slow: false };
  for (let i = 0; i < args.length; i++) {
    const arg = args[i];
    if (arg === '--slow') options.slow = true;
    else if (arg === '--songs') {
      options.songs = args[++i];
      if (!options.songs || options.songs.startsWith('--')) throw Error('Missing song directory');
    }
    else if (arg === '--seconds') options.seconds = Number(args[++i]);
    else if (arg === '--output') options.output = args[++i];
    else if (arg.startsWith('--')) throw Error('Unknown option ' + arg);
    else if (!options.folder) options.folder = arg;
    else throw Error('Unexpected argument ' + arg);
  }
  if (!options.folder || !options.output || !finite(options.seconds) || options.seconds < 1 || options.seconds > 7200)
    throw Error('node tools/measure-m2.mjs <dist> --output <evidence.json> [--songs <folder>] [--seconds 600] [--slow]');
  return options;
}

export async function measure(options) {
  const { smoke } = await import('./browser-fixture.mjs');
  const { serve } = await import('./serve.mjs');
  const app = await serve({ folder: options.folder, songs: options.songs });
  let report;
  try {
    await smoke(app.url, async ({ open, ready, query }) => {
      const { page } = await open(query + '&measure=m2&pilot=ideal&first88=off');
      const initial = await ready(page);
      if (initial.songs?.ids?.join(',') !== 'eighties,ancient') {
        throw Error(initial.songs?.error ?? 'M2 の計測には手元の2曲が必要です');
      }
      if (options.slow) {
        const cdp = await page.context().newCDPSession(page);
        await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 });
      }
      await page.keyboard.press('Enter');
      report = await page.evaluate(seconds => new Promise(resolve => {
        const began = performance.now();
        const out = { v: 1, seconds: 0, beats: [], links: [], producer: null, gaps: 0, gapEvents: [], rate: 0, retries: 0 };
        const beatSeen = new Set(), linkRows = new Map();
        let lastTiming, lastDevice, oldGaps = 0, lastProducer, retry = false;
        const totals = { normal: { frames: 0, computeMs: 0, maxChunkMs: 0, audioSeconds: 0 }, lab: { frames: 0, computeMs: 0, maxChunkMs: 0, audioSeconds: 0 } };
        function tick() {
          const now = performance.now(), s = window.observePr88();
          const t = s.audioTiming;
          const device = s.audioGeneration, generation = s.marksGeneration;
          const changed = lastDevice !== undefined && lastDevice !== device;
          // A newly opened device can already have run out of frames when
          // its counter is first seen. Record where, even before the first beat.
          const gap = Math.max(0, (s.gaps || 0) - (changed ? 0 : oldGaps));
          if (gap) out.gapEvents.push({ elapsed: (now - began) / 1000, count: gap, device, generation,
            phase: s.phase, lap: s.lap, taken: s.taken, written: s.written, bandPosition: s.bandPosition });
          out.gaps += gap; oldGaps = s.gaps || 0;
          out.rate = s.rate || t?.rate || out.rate;
          const rows = s.musicBeats || (s.beatFrame != null ? [{ frame: s.beatFrame }] : []);
          for (const b of rows) {
            const frame = b.frame ?? b.beatFrame;
            const key = `${device}/${b.generation ?? generation}/${frame}`;
            if (beatSeen.has(key)) continue;
            beatSeen.add(key);
            const valid = t && [t.taken,t.contextFrame,t.contextTime,t.performanceTime,t.rate].every(Number.isFinite) && t.rate > 0 && t.contextTime > 0;
            const audibleAt = valid ? t.performanceTime + ((t.contextFrame + frame - t.taken) / t.rate - t.contextTime) * 1000 : null;
            const presentedAt = b.presentedAt ?? now;
            const exclude = b.exclude || (changed ? 'device' : gap ? 'gap' :
              s.phase === 'paused' || b.paused ? 'pause' : !valid ? 'missing-clock' :
              (Number.isFinite(b.gaps) && b.gaps !== t.gaps) || (lastTiming && t.gaps !== lastTiming.gaps) ? 'gap' :
                now - t.performanceTime > 250 || t.performanceTime > now + 1 ? 'stale-clock' : null);
            out.beats.push({ id: b.id, frame, device, generation: b.generation ?? generation, presentedAt, audibleAt,
              elapsed: (presentedAt - began) / 1000, exclude });
          }
          for (const e of s.musicLinks || []) {
            const key = `${device}/${e.generation ?? generation}/${e.id}`;
            const previous = linkRows.get(key);
            const timingGaps = previous?.timingGaps ?? t?.gaps;
            const valid = t && [t.taken,t.contextFrame,t.contextTime,t.performanceTime,t.rate].every(Number.isFinite) &&
              t.rate > 0 && t.contextTime > 0 && now - t.performanceTime <= 250 &&
              t.performanceTime <= now + 1 && Number.isFinite(e.responseFrame) &&
              !e.interrupted && (e.generation ?? generation) === generation && timingGaps === t.gaps &&
              !changed && (!lastTiming || t.gaps === lastTiming.gaps);
            const audibleAt = previous?.audibleAt ?? (valid ? t.performanceTime +
              ((t.contextFrame + e.responseFrame - t.taken) / t.rate - t.contextTime) * 1000 : null);
            linkRows.set(key, { ...e, device, audibleAt, timingGaps });
          }
          if (s.producer) {
            for (const kind of ['normal','lab']) {
              const p = s.producer[kind], prev = changed ? null : lastProducer?.[kind];
              if (!p) continue;
              totals[kind].audioSeconds += Math.max(0, p.frames - (prev?.frames || 0)) / out.rate;
              for (const name of ['frames','computeMs']) totals[kind][name] += Math.max(0, p[name] - (prev?.[name] || 0));
              totals[kind].maxChunkMs = Math.max(totals[kind].maxChunkMs, p.maxChunkMs || 0);
            }
            lastProducer = s.producer; out.producer = totals;
          }
          // Use the game's normal retry action. A key pair leaves its held-key state clear.
          if (s.result && !retry) {
            retry = true; out.retries++;
            window.dispatchEvent(new KeyboardEvent('keydown', { key:'Enter',code:'Enter',bubbles:true }));
            window.dispatchEvent(new KeyboardEvent('keyup', { key:'Enter',code:'Enter',bubbles:true }));
          }
          if (!s.result) retry = false;
          lastDevice = device; lastTiming = t;
          out.seconds = (now - began) / 1000;
          if (out.seconds >= seconds) { out.links = [...linkRows.values()]; resolve(out); }
          else requestAnimationFrame(tick);
        }
        requestAnimationFrame(tick);
      }), options.seconds);
      report.slow = options.slow;
      report.songs = initial.songs;
      report.audioSyncMs = initial.audioSyncMs;
      report.wasmBytes = initial.wasmBytes;
      report.adapter = await page.evaluate(() => window.observePr88().adapter);
    });
  } finally { await app.close(); }
  const summary = analyzeM2(report);
  await writeFile(options.output, JSON.stringify({ ...report, summary }, null, 2) + '\n', { flag: 'wx' });
  return summary;
}

if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try { console.log(JSON.stringify(await measure(parseArgs(process.argv.slice(2))), null, 2)); }
  catch (error) { console.error(error.stack || error.message); process.exitCode = 1; }
}
