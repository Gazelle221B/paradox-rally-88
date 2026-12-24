// node tools/measure-m1.mjs report.json [...] > summary.json
// Inputs contain observations. Intended targets and the video diagnosis remain human annotations.
import { readFile } from 'node:fs/promises';
import { realpathSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export function quantile(values, q) {
  if (!values.length) return null;
  const a = [...values].sort((x, y) => x - y);
  const at = (a.length - 1) * q, lo = Math.floor(at);
  return a[lo] + (a[Math.ceil(at)] - a[lo]) * (at - lo);
}
function stats(a) {
  return { n: a.length, median: quantile(a, .5), iqr: a.length ? quantile(a, .75) - quantile(a, .25) : null };
}
// The first forward crossing is used even after a reset or a reverse section.
export function crossing(points, s) {
  const d = s * 1000;
  if (points.length && points[0].dist >= d) return points[0].tick;
  for (let i = 1; i < points.length; i++) {
    const a = points[i - 1], b = points[i];
    if (a.dist < d && b.dist >= d) return a.tick + (b.tick - a.tick) * (d - a.dist) / (b.dist - a.dist);
  }
  return null;
}
export function lineAt(line, s) {
  if (!line.length) return null;
  if (s <= line[0][0]) return line[0][1];
  for (let i = 1; i < line.length; i++) {
    const [x, a] = line[i - 1], [y, b] = line[i];
    if (s <= y) return y === x ? b : a + (b - a) * (s - x) / (y - x);
  }
  return line.at(-1)[1];
}
function bits(x) { let n = 0; for (let i = 0; i < 4; i++) n += !!(x & (1 << i)); return n; }
function held(events, begin, end, hz) {
  let links = 0, at = 0, ticks = 0;
  for (const e of events) {
    if (e.type !== 'traffic' || e.links === null || e.links === undefined) continue;
    if (links > 0) ticks += Math.max(0, Math.min(end, e.tick) - Math.max(begin, at));
    at = e.tick; links = e.links;
  }
  if (links > 0) ticks += Math.max(0, end - Math.max(begin, at));
  return ticks / hz;
}
function summarizeLap(lap) {
  const events = lap.events, points = lap.points, hz = lap.hz;
  const changes = events.filter(e => e.type === 'traffic' && e.links != null);
  const firstThree = changes.find(e => e.links >= 3);
  const sections = lap.sections.map(s => {
    const a = crossing(points, s.start), b = crossing(points, s.start + s.length);
    const valid = a !== null && b !== null && b >= a;
    const samples = points.filter(p => p.dist / 1000 >= s.start && p.dist / 1000 < s.start + s.length);
    return { id: s.id, corner: s.corner, seconds: valid ? (b - a) / hz : null,
      linked_seconds: valid ? held(events, a, b, hz) : null,
      linked_fraction: valid && b > a ? held(events, a, b, hz) * hz / (b - a) : null,
      breaks: events.filter(e => e.type === 'traffic' && e.broke && e.s >= s.start && e.s < s.start + s.length).length,
      lateral: lap.ghosts.map(g => {
        const differences = samples.map(p => { const n = lineAt(g.line, p.dist / 1000); return n === null ? null : Math.abs(n - p.n); }).filter(x => x !== null);
        return { ...stats(differences), outside_fraction: differences.length ? differences.filter(n => n > lap.band_width).length / differences.length : null };
      }) };
  });
  // 以前の未完走データには終了時刻が無い。保持が0秒だったとは判定しない。
  const end = lap.elapsed_ticks ?? points.at(-1)?.tick ?? null;
  return { lap: lap.lap, era: lap.era, complete: !!lap.gate, clean: lap.clean ?? null,
    max_links: changes.reduce((n, e) => Math.max(n, e.links), 0),
    first_three_seconds: firstThree ? firstThree.tick / hz : null,
    time: lap.gate?.time ?? null, miss: lap.gate ? !lap.gate.success : null,
    sections, linked_seconds: end == null ? null : held(events, 0, end, hz),
    linked: events.filter(e => e.type === 'traffic' && e.linked !== null && e.linked !== undefined).length,
    smashed: events.filter(e => e.type === 'traffic').reduce((n, e) => n + bits(e.smashes), 0),
    pushed: events.filter(e => e.type === 'traffic').reduce((n, e) => n + bits(e.pushes), 0),
    targets: events.filter(e => e.type === 'target').length,
    accidents: events.filter(e => e.type === 'mishap').length,
    breaks: events.filter(e => e.type === 'traffic' && e.broke).length,
    overlaps: lap.ghosts.map(g => lap.objects.filter(o => {
      const n = lineAt(g.line, o.s);
      return n !== null && !o.kind.startsWith('Sign') && Math.abs(n - o.n) <= o.half_width + lap.band_width;
    }).length) };
}

// Optional annotations are prepared before driving. targets use lap and zero-based ghost id.
// { races: [{ strategy: 'chain'|'smash'|'ignore', targets: [{lap:1,id:2}], video:'...' }] }
export function analyze(reports, annotations = { races: [] }) {
  const result = { v: 1, races: [], cost: [], annotations_needed: ['走る前に決めたスマッシュ対象との照合', '未達の原因を確認する録画', '連ねる・弾く・関わらないを事前に決めた各2レースの比較'], warnings: [] };
  const groups = new Map();
  // 初めて遊んだ人の1レース目かどうかは、計測係だけが指定できる。
  const firstRaces = new Map();
  for (const [raceIndex, report] of reports.entries()) {
    if (report.v !== 1 || !report.settings || !Array.isArray(report.laps)) throw Error('M1測定JSONの版か形が違います');
    if (report.dropped_events) result.warnings.push('出来事の欠落があるレースは代償の比較から除外しました');
    const summaries = report.laps.map(summarizeLap);
    const annotation = annotations.races?.[raceIndex];
    const firstThree = summaries.find(lap => lap.first_three_seconds !== null);
    const first = firstThree ? { lap: firstThree.lap, seconds_in_lap: firstThree.first_three_seconds } : null;
    let firstAttempt = null;
    if (annotation?.firstAttempt != null) {
      const id = annotation.firstAttempt;
      if (!Number.isInteger(id) || id < 1 || id > 5) throw Error('初回の試遊者は1〜5の番号で指定してください');
      if (report.settings.pilot !== false || report.settings.scene !== 'arcade' ||
          (report.settings.changes != null && report.settings.changes !== '{}') ||
          report.dropped_events || report.reference || report.settings.adjusted || !summaries.length) {
        result.warnings.push('初回の試遊から除外した記録があります。自動運転・試験場面・参考記録・欠落を確認してください');
      } else {
        if (firstRaces.has(id)) throw Error('同じ試遊者の初回が重複しています');
        firstRaces.set(id, first !== null);
        firstAttempt = id;
      }
    }
    const intended = annotation?.targets;
    let intent = null;
    if (Array.isArray(intended)) {
      if (intended.some(t => !Number.isInteger(t.lap) || t.lap < 1 || !Number.isInteger(t.id) || t.id < 0 || t.id > 3)) throw Error('狙いは周の番号と0〜3の過去車の番号で指定してください');
      const wanted = new Set(intended.map(t => `${t.lap}/${t.id}`));
      const hits = new Set(), links = new Set();
      let unintendedSmashes = 0;
      for (const lap of report.laps) for (const e of lap.events) {
        if (e.type !== 'traffic') continue;
        for (let id = 0; id < 4; id++) if (e.smashes & (1 << id)) {
          const key = `${lap.lap}/${id}`;
          if (wanted.has(key)) hits.add(key); else unintendedSmashes++;
        }
        if (e.linked != null && wanted.has(`${lap.lap}/${e.linked}`)) links.add(`${lap.lap}/${e.linked}`);
      }
      intent = { wanted: wanted.size, hit: hits.size, hit_fraction: wanted.size ? hits.size / wanted.size : null,
        unintended_smashes: unintendedSmashes, intended_targets_linked: links.size };
    }
    result.races.push({ settings: report.settings, reference: report.reference, finished: report.finished, laps: summaries,
      first_attempt: firstAttempt,
      warps: summaries.filter(lap => lap.miss === false).length,
      strategy: annotation?.strategy ?? null, video: annotation?.video ?? null, intent, first_three: first,
      total: report.finished ? report.laps.at(-1)?.gate?.total ?? null : null });
    if (report.settings.scene !== 'cost' || report.dropped_events || report.reference || report.settings.adjusted) continue;
    for (let i = 0; i < report.laps.length; i++) {
      const lap = report.laps[i], summary = summaries[i], trial = lap.trial;
      if (lap.lap <= 4 || !summary.complete || summary.accidents ||
          (!trial.ghosts_shown_only && (summary.breaks || summary.max_links < 4))) continue;
      if (!(trial.no_nitro && trial.no_slipstream && trial.no_drift && trial.fixed_ghosts)) continue;
      const key = JSON.stringify([report.settings.build, report.settings.pilot, report.settings.pilot_kind, report.settings.assist,
        report.settings.car, report.settings.changes, lap.era, lap.objects, lap.ghosts]);
      if (!groups.has(key)) groups.set(key, { settings: report.settings, era: lap.era, chain: [], alone: [] });
      groups.get(key)[trial.ghosts_shown_only ? 'alone' : 'chain'].push(summary);
    }
  }
  const reached = [...firstRaces.values()].filter(Boolean).length;
  result.first_attempts = { measured: firstRaces.size, reached_three: reached,
    passed: firstRaces.size === 5 ? reached >= 4 : null };
  for (const g of groups.values()) {
    const ids = [...new Set([...g.chain, ...g.alone].flatMap(l => l.sections.filter(s => s.corner).map(s => s.id)))];
    const compare = id => {
      const get = lap => id === 'all' ? (lap.sections.filter(s => s.corner).every(s => s.seconds !== null)
        ? lap.sections.filter(s => s.corner).reduce((n, s) => n + s.seconds, 0) : null) : lap.sections.find(s => s.id === id)?.seconds;
      const a = stats(g.chain.map(get).filter(x => x != null)), b = stats(g.alone.map(get).filter(x => x != null));
      const difference = a.median !== null && b.median !== null ? a.median - b.median : null;
      return { id, chain: a, alone: b, difference_seconds: difference,
        cost_fraction: difference !== null && b.median > 0 ? difference / b.median : null,
        verdict: difference === null ? '未測定' : Math.abs(difference) <= Math.max(a.iqr, b.iqr) ? '判別できない' : '差あり' };
    };
    result.cost.push({ settings: g.settings, era: g.era, sections: [...ids, 'all'].map(compare) });
  }
  return result;
}
if (process.argv[1] && import.meta.url === pathToFileURL(realpathSync(process.argv[1])).href) {
  try {
    if (process.argv.length < 3) throw Error('node tools/measure-m1.mjs report.json [...]');
    const paths = process.argv.slice(2);
    const annotationIndex = paths.indexOf('--annotations');
    let annotations;
    if (annotationIndex >= 0) {
      const pair = paths.splice(annotationIndex, 2);
      if (!pair[1]) throw Error('--annotations の後に事前メモのJSONを指定してください');
      annotations = JSON.parse(await readFile(pair[1], 'utf8'));
    }
    if (!paths.length) throw Error('測定JSONを指定してください');
    if (new Set(paths.map(p => realpathSync(p))).size !== paths.length) throw Error('同じ測定ファイルが重複しています');
    const reports = await Promise.all(paths.map(async p => JSON.parse(await readFile(p, 'utf8'))));
    process.stdout.write(JSON.stringify(analyze(reports, annotations), null, 2) + '\n');
  } catch (e) { process.stderr.write(e.message + '\n'); process.exitCode = 1; }
}
