import test from 'node:test';
import assert from 'node:assert/strict';
import { moveFocus, formatTime, warpCount, padIntent } from '../web/menu.js';

test('W-14 navigation wraps in both directions and handles no controls', () => {
  assert.equal(moveFocus(0, -1, 4), 3);
  assert.equal(moveFocus(3, 1, 4), 0);
  assert.equal(moveFocus(-1, 1, 4), 0);
  assert.equal(moveFocus(1, 1, 4), 2);
  assert.equal(moveFocus(0, 1, 0), -1);
});
test('result time includes minutes and leading zeroes without rounding', () => {
  assert.equal(formatTime(314764.9), '5:14.764');
  assert.equal(formatTime(9000), '0:09.000');
  assert.equal(formatTime(0), '0:00.000');
  for (const value of [NaN, Infinity, -1, undefined]) assert.equal(formatTime(value), '—');
});
test('warp success counts only the laps in this race', () => {
  assert.equal(warpCount(31, 5), 5);
  assert.equal(warpCount(21, 5), 3);
  assert.equal(warpCount(31, 2), 2);
  assert.equal(warpCount(0, 5), 0);
});
const pad = (indices, axes = [0, 0], objects = false) => ({
  buttons: Array.from({ length: 16 }, (_, i) => objects ? { value: +indices.includes(i) } : +indices.includes(i)),
  axes
});
test('W-14 D-pad and stick navigate, A/Start confirm and B returns', () => {
  for (const [button, intent] of [[12,'up'],[13,'down'],[14,'left'],[15,'right'],[0,'accept'],[9,'accept'],[1,'back']]) {
    assert.equal(padIntent(pad([button])).intent, intent);
    assert.equal(padIntent(pad([button], [0,0], true)).intent, intent);
  }
  assert.equal(padIntent(pad([], [0,.7])).intent, 'down');
  assert.equal(padIntent(pad([], [-.7,0])).intent, 'left');
  assert.equal(padIntent(pad([], [.1,-.1])).intent, null);
});
test('a held Start or stick cannot activate a second menu, release re-arms', () => {
  const first = padIntent(pad([9]));
  assert.equal(first.intent, 'accept');
  assert.equal(padIntent(pad([9]), first.state).intent, null);
  assert.equal(padIntent(pad([0,9]), first.state).intent, null);
  const released = padIntent(null, first.state);
  assert.equal(released.intent, null);
  assert.equal(padIntent(pad([9]), released.state).intent, 'accept');
  const down = padIntent(pad([], [0,1]));
  assert.equal(padIntent(pad([], [0,1]), down.state).intent, null);
});
