// 画面から観測した現在位置だけを使い、押すキーを選ぶ。走行状態への書き込みはしない。
import { readFile } from 'node:fs/promises';

const entries = JSON.parse(await readFile(new URL('../data/tuning.json', import.meta.url), 'utf8'));
const value = name => entries.find(row => row.name === name).value;
const wheelbase = value('前後の車輪の間');
const angle = value('最大の舵角') * Math.PI / 180;
const reduction = 1 - value('キーボードの舵・88 mph での範囲') / 100;
export const interval = Math.round(value('計算の刻み') / 20);

export function direction(s) {
  // 尾根と落下には中心寄りの障害物がある。80年代は左、古代は右へ少し寄せて通る。
  const lane = s.dist > 425 && s.dist < 955 ? (s.era === 'ancient' ? -1.15 : 1.15) : 0;
  const r = 2.1 / Math.max(5, s.speed);
  const k = s.curvature * Math.cos(s.psi) / (1 - s.n * s.curvature)
    - r * r * (s.n - lane) - 2 * r * Math.sin(s.psi);
  const wheel = Math.atan(wheelbase * k) / (angle * (1 - reduction * Math.min(1, s.mph / 88)));
  return Math.abs(wheel) < 0.14 ? null : wheel > 0 ? 'a' : 'd';
}
