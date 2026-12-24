// 試験 W-3: 作り物の navigator.getGamepads で、web/pad.js を確かめる。
import assert from 'node:assert/strict';
import test from 'node:test';
import { readPad } from '../web/pad.js';

function makePad({ connected = true, mapping = 'standard', axes = [0, 0, 0, 0], buttons = [] } = {}) {
  return {
    connected,
    mapping,
    axes,
    buttons: buttons.map(v => (typeof v === 'object' && v !== null ? v : { pressed: v >= 0.5, value: v })),
  };
}

function fakeNavigator(pads) {
  return { getGamepads: () => pads };
}

test('標準の接続済みパッドから、軸とボタンの value を Float32Array で読む', () => {
  const buttons = Array(16).fill(0);
  buttons[0] = 1;     // A (ドリフト)
  buttons[2] = 1;     // X (ニトロ)
  buttons[6] = 0.25;  // LT (ブレーキ)
  buttons[7] = 0.75;  // RT (アクセル)
  buttons[9] = 1;     // Start (ポーズ)
  buttons[10] = 1;    // 左スティック押し込み (クラクション)

  const pad = readPad(fakeNavigator([
    makePad({ axes: [-0.5, 0.25, 0, 1], buttons }),
  ]));

  assert.ok(pad);
  assert.ok(pad.axes instanceof Float32Array);
  assert.ok(pad.buttons instanceof Float32Array);
  assert.deepEqual(Array.from(pad.axes), [-0.5, 0.25, 0, 1]);
  assert.equal(pad.buttons[0], 1);
  assert.equal(pad.buttons[2], 1);
  assert.equal(pad.buttons[6], 0.25);
  assert.equal(pad.buttons[7], 0.75);
  assert.equal(pad.buttons[9], 1);
  assert.equal(pad.buttons[10], 1);
});

test('先頭の標準かつ接続済みの1台だけを選び、null・切断・非標準を飛ばす', () => {
  const pad = readPad(fakeNavigator([
    null,
    makePad({ connected: false, mapping: 'standard', axes: [1] }),
    makePad({ connected: true, mapping: '', axes: [-1] }),
    makePad({ connected: true, mapping: 'xr-standard', axes: [0.9] }),
    makePad({ connected: true, mapping: 'standard', axes: [-0.25], buttons: [0, 0, 1] }),
    makePad({ connected: true, mapping: 'standard', axes: [0.75], buttons: [1] }),
  ]));

  assert.ok(pad);
  assert.deepEqual(Array.from(pad.axes), [-0.25]);
  assert.deepEqual(Array.from(pad.buttons), [0, 0, 1]);
});

test('非標準だけ、未接続、抜いた後、API が無い場合は null を返す', () => {
  assert.equal(readPad(null), null);
  assert.equal(readPad({}), null);
  assert.equal(readPad(fakeNavigator(null)), null);
  assert.equal(readPad(fakeNavigator([])), null);
  assert.equal(readPad(fakeNavigator([makePad({ mapping: '' })])), null);
  assert.equal(readPad(fakeNavigator([makePad({ connected: false })])), null);

  // 接続中 → 抜いたときの変化
  const live = makePad({ axes: [-0.5], buttons: [1] });
  const nav = fakeNavigator([live]);
  assert.ok(readPad(nav));
  live.connected = false;
  assert.equal(readPad(nav), null);
});

test('NaN や無限大、範囲外の値は安全な数へ直す', () => {
  const pad = readPad(fakeNavigator([
    makePad({
      axes: [NaN, Infinity, -Infinity, 1.5, -2.0],
      buttons: [
        { value: NaN },
        { value: Infinity },
        { value: -Infinity },
        { value: 1.5 },
        { value: -0.5 },
        { pressed: true }, // value 欠落
        null,
      ],
    }),
  ]));

  assert.ok(pad);
  assert.deepEqual(Array.from(pad.axes), [0, 0, 0, 1, -1]);
  assert.deepEqual(Array.from(pad.buttons), [0, 0, 0, 1, 0, 0, 0]);
});

test('毎フレーム呼んで、値の変化と長押しをそのまま取れる', () => {
  const axes = [0, 0];
  const buttons = [{ value: 0 }, { value: 0 }];
  const nav = fakeNavigator([{ connected: true, mapping: 'standard', axes, buttons }]);

  const f1 = readPad(nav);
  axes[0] = -0.75;
  buttons[0].value = 1;
  const f2 = readPad(nav);
  const f3 = readPad(nav); // 長押し(値の変化なし)
  buttons[0].value = 0;
  const f4 = readPad(nav);

  assert.deepEqual(Array.from(f1.axes), [0, 0]);
  assert.equal(f1.buttons[0], 0);
  assert.deepEqual(Array.from(f2.axes), [-0.75, 0]);
  assert.equal(f2.buttons[0], 1);
  assert.deepEqual(Array.from(f3.axes), [-0.75, 0]);
  assert.equal(f3.buttons[0], 1);
  assert.equal(f4.buttons[0], 0);
});
