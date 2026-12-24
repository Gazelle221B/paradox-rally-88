// 標準の並び(standard)の先頭の接続済みゲームパッドを、毎フレーム読み取る。
// ボタンや軸の意味への変換は、本体(src/play/input.rs)で行う。

function axisValue(raw) {
  const value = Number(raw);
  return Number.isFinite(value) ? Math.max(-1, Math.min(1, value)) : 0;
}

function buttonValue(button) {
  const value = Number(button?.value);
  return Number.isFinite(value) ? Math.max(0, Math.min(1, value)) : 0;
}

export function readPad(navigator = globalThis.navigator) {
  if (!navigator || typeof navigator.getGamepads !== 'function') return null;
  const list = navigator.getGamepads();
  if (!list || typeof list.length !== 'number') return null;

  for (let i = 0; i < list.length; i++) {
    const pad = list[i];
    if (!pad || !pad.connected || pad.mapping !== 'standard') continue;

    const rawAxes = pad.axes ?? [];
    const axes = new Float32Array(rawAxes.length);
    for (let j = 0; j < rawAxes.length; j++) {
      axes[j] = axisValue(rawAxes[j]);
    }

    const rawButtons = pad.buttons ?? [];
    const buttons = new Float32Array(rawButtons.length);
    for (let j = 0; j < rawButtons.length; j++) {
      buttons[j] = buttonValue(rawButtons[j]);
    }

    return { axes, buttons };
  }

  return null;
}
