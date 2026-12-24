// 試験 W-5(外枠の保存往復)・W-6(保存の破損と失敗)・W-7(2つの窓):
// 作り物の IndexedDB と Web Locks で web/save.js を確かめる。
import assert from 'node:assert/strict';
import test from 'node:test';
import { openSave } from '../web/save.js';

const tick = () => new Promise(resolve => queueMicrotask(resolve));

function createFakeIndexedDB({
  initialStores = null,
  version = 0,
  failOpen = null,
  failRead = null,
  failWrite = null,
  failTransaction = false,
  corruptKeys = new Set(),
} = {}) {
  const stores = new Map();
  if (initialStores) {
    for (const [name, entries] of Object.entries(initialStores)) {
      stores.set(name, new Map(entries));
    }
  }
  const state = {
    version,
    stores,
    failOpen,
    failRead,
    failWrite,
    failTransaction,
    corruptKeys,
    opens: [],
    transactions: [],
    connections: [],
  };

  function makeConnection() {
    let closed = false;
    const db = {
      onversionchange: null,
      onclose: null,
      get closed() { return closed; },
      objectStoreNames: {
        contains: name => state.stores.has(name),
      },
      createObjectStore(name) {
        if (!state.stores.has(name)) state.stores.set(name, new Map());
      },
      close() {
        closed = true;
      },
      triggerVersionChange() {
        db.onversionchange?.();
      },
      triggerClose() {
        closed = true;
        db.onclose?.();
      },
      transaction(storeName, mode = 'readonly') {
        if (closed) throw new Error('InvalidStateError: connection is closing');
        if (state.failTransaction) throw new Error('TransactionError');
        if (!state.stores.has(storeName)) throw new Error('NotFoundError');

        const record = { storeName, mode, puts: 0, aborted: false, committed: false };
        state.transactions.push(record);

        const backing = state.stores.get(storeName);
        const staged = mode === 'readwrite' ? new Map(backing) : null;
        let finished = false;
        let pendingOps = 0;

        const tx = {
          oncomplete: null,
          onerror: null,
          onabort: null,
          abort() {
            if (finished) return;
            finished = true;
            record.aborted = true;
            queueMicrotask(() => tx.onabort?.());
          },
          objectStore(name) {
            if (name !== storeName) throw new Error('NotFoundError');
            return {
              openCursor() {
                if (state.failRead === 'throw') throw new Error('CursorOpenError');
                const req = { result: null, onsuccess: null, onerror: null };
                const entries = [...backing.entries()];
                let index = 0;

                const step = () => {
                  queueMicrotask(() => {
                    if (finished) return;
                    if (state.failRead === 'cursorError' && index === 1) {
                      finished = true;
                      record.aborted = true;
                      req.onerror?.();
                      tx.onerror?.();
                      tx.onabort?.();
                      return;
                    }
                    if (index >= entries.length) {
                      req.result = null;
                      req.onsuccess?.();
                      if (!finished) {
                        finished = true;
                        record.committed = true;
                        tx.oncomplete?.();
                      }
                      return;
                    }
                    const [key, value] = entries[index++];
                    const cursor = {
                      key,
                      get value() {
                        if (state.corruptKeys.has(key)) throw new Error('DataCloneError');
                        return value;
                      },
                      continue() {
                        step();
                      },
                    };
                    req.result = cursor;
                    req.onsuccess?.();
                  });
                };
                step();
                return req;
              },
              put(value, key) {
                if (mode !== 'readwrite') throw new Error('ReadOnlyError');
                if (finished) throw new Error('TransactionInactiveError');
                if (ArrayBuffer.isView(value) && typeof SharedArrayBuffer !== 'undefined' &&
                    value.buffer instanceof SharedArrayBuffer) {
                  throw new Error('DataCloneError: SharedArrayBuffer cannot be cloned');
                }
                record.puts++;
                if (state.failWrite?.type === 'throw' && record.puts === state.failWrite.at) {
                  throw new Error('QuotaExceededError');
                }
                const req = { onsuccess: null, onerror: null };
                const putIndex = record.puts;
                pendingOps++;
                queueMicrotask(() => {
                  pendingOps--;
                  if (finished) return;
                  if (state.failWrite?.type === 'error' && putIndex === state.failWrite.at) {
                    finished = true;
                    record.aborted = true;
                    req.onerror?.();
                    tx.onerror?.();
                    tx.onabort?.();
                    return;
                  }
                  staged.set(key, value);
                  req.onsuccess?.();
                  if (pendingOps === 0 && !finished) {
                    finished = true;
                    record.committed = true;
                    backing.clear();
                    for (const [k, v] of staged) backing.set(k, v);
                    tx.oncomplete?.();
                  }
                });
                return req;
              },
            };
          },
        };
        return tx;
      },
    };
    state.connections.push(db);
    return db;
  }

  const indexedDB = {
    open(name, requestedVersion) {
      state.opens.push({ name, version: requestedVersion });
      if (state.failOpen === 'throw') throw new Error('SecurityError');
      const req = { result: null, transaction: { abort() {} }, onupgradeneeded: null, onsuccess: null, onerror: null, onblocked: null };
      queueMicrotask(() => {
        if (state.failOpen === 'error') {
          req.onerror?.();
          return;
        }
        if (state.failOpen === 'blocked') {
          req.onblocked?.();
          return;
        }
        const db = makeConnection();
        req.result = db;
        if (state.failOpen === 'missingStore') {
          state.version = requestedVersion;
          req.onsuccess?.();
          return;
        }
        if (requestedVersion > state.version) {
          state.version = requestedVersion;
          req.onupgradeneeded?.();
        }
        req.onsuccess?.();
      });
      return req;
    },
  };

  return { indexedDB, state };
}

function createFakeLocks({ failMode = null } = {}) {
  const held = new Set();
  const requests = [];

  const locks = {
    request(name, options, callback) {
      requests.push({ name, options });
      if (failMode === 'throw') throw new Error('SecurityError');
      if (failMode === 'reject') return Promise.reject(new Error('SecurityError'));
      if (failMode === 'noCallback') return Promise.resolve();

      return (async () => {
        // 先に閉じた窓の解放マイクロタスクが走ってから空きを確認する。
        await tick();
        if (options?.ifAvailable && held.has(name)) {
          return callback(null);
        }
        held.add(name);
        try {
          return await callback({ name, mode: 'exclusive' });
        } finally {
          held.delete(name);
        }
      })();
    },
  };

  return { locks, held, requests };
}

function createFakeStorage({ grant = true, failMode = null } = {}) {
  let calls = 0;
  const storage = {
    persist() {
      calls++;
      if (failMode === 'throw') throw new Error('StorageError');
      if (failMode === 'reject') return Promise.reject(new Error('StorageError'));
      return Promise.resolve(grant);
    },
  };
  return { storage, get calls() { return calls; } };
}

function bytesOf(text) {
  return new TextEncoder().encode(text);
}

test('W-5 外枠: pr88 v1 kv へ全件1トランザクションで書き込み、バイト列のまま復元できる', async () => {
  const { indexedDB, state } = createFakeIndexedDB();
  const { locks, requests } = createFakeLocks();
  const messages = [];
  const env = { indexedDB, navigator: { locks } };

  const save = await openSave(msg => messages.push(msg), env);
  assert.equal(save.readOnly, false);
  assert.deepEqual(messages, []);
  assert.deepEqual(state.opens, [{ name: 'pr88', version: 1 }]);
  assert.deepEqual(requests, [{ name: 'pr88.owner', options: { ifAvailable: true } }]);
  assert.equal(state.stores.has('kv'), true);

  // 空配列はトランザクションを開かずに成功する。
  assert.equal(await save.write([]), true);
  assert.equal(state.transactions.length, 0);

  // 任意のバイナリ、空バイト列、部分ビュー(subarray)、SharedArrayBuffer 由来の Uint8Array もそのまま書ける。
  const rawBinary = new Uint8Array([0, 1, 127, 128, 255]);
  const whole = new Uint8Array([10, 20, 30, 40, 50]);
  const sliceView = whole.subarray(1, 4);
  const shared = new SharedArrayBuffer(3);
  new Uint8Array(shared).set([9, 8, 7]);
  const entries = [
    ['settings', bytesOf('{"v":1}')],
    ['profile', new Uint8Array(0)],
    ['run/1980/ghost', rawBinary],
    ['run/1980/guest/0', new Uint8Array(shared)],
    ['run/1980/guest/1', sliceView],
  ];
  const writing = save.write(entries);
  // 書き込み完了前に呼び出し側の配列を書き換えても、保存内容が壊れない。
  whole[1] = 99;
  assert.equal(await writing, true);

  // 一度の write は全件1つの readwrite トランザクションに収まる。
  const writes = state.transactions.filter(tx => tx.mode === 'readwrite');
  assert.equal(writes.length, 1);
  assert.equal(writes[0].storeName, 'kv');
  assert.equal(writes[0].puts, 5);
  assert.equal(writes[0].committed, true);
  save.close();

  // 開き直して Boot.restore(key, Uint8Array) に同じバイト列が渡ることを確かめる。
  const reopened = await openSave(msg => messages.push(msg), env);
  const restored = new Map();
  const boot = {
    restore(key, bytes) {
      assert.ok(bytes instanceof Uint8Array);
      assert.ok(bytes.buffer instanceof ArrayBuffer);
      restored.set(key, Array.from(bytes));
    },
  };
  assert.equal(await reopened.restore(boot), true);
  assert.deepEqual(restored.get('settings'), Array.from(bytesOf('{"v":1}')));
  assert.deepEqual(restored.get('profile'), []);
  assert.deepEqual(restored.get('run/1980/ghost'), [0, 1, 127, 128, 255]);
  assert.deepEqual(restored.get('run/1980/guest/0'), [9, 8, 7]);
  assert.deepEqual(restored.get('run/1980/guest/1'), [20, 30, 40]);
  assert.deepEqual(messages, []);
  reopened.close();
});

test('W-5 外枠: 書き込み途中で失敗したら1トランザクション全体を取り消し、通知は1回だけ', async () => {
  const { indexedDB, state } = createFakeIndexedDB({
    version: 1,
    initialStores: { kv: [['profile', bytesOf('old')]] },
  });
  const { locks } = createFakeLocks();
  const messages = [];
  const save = await openSave(msg => messages.push(msg), { indexedDB, navigator: { locks } });

  // 2件目で非同期エラー(容量不足など)が起きても、1件目ごとロールバックされる。
  state.failWrite = { type: 'error', at: 2 };
  assert.equal(await save.write([
    ['profile', bytesOf('new')],
    ['run/1980/ghost', bytesOf('ghost')],
  ]), false);
  assert.equal(messages.length, 1);
  assert.match(messages[0], /保存/);
  assert.deepEqual(Array.from(state.stores.get('kv').get('profile')), Array.from(bytesOf('old')));
  assert.equal(state.stores.get('kv').has('run/1980/ghost'), false);

  // 2回目の失敗(同期例外)でも通知を増やさず、ロールバックを保つ。
  state.failWrite = { type: 'throw', at: 2 };
  assert.equal(await save.write([
    ['profile', bytesOf('newer')],
    ['run/1980/ghost', bytesOf('ghost2')],
  ]), false);
  assert.equal(messages.length, 1);
  assert.deepEqual(Array.from(state.stores.get('kv').get('profile')), Array.from(bytesOf('old')));

  // 不正な配列要素が混ざっている場合は1件も書かない。
  state.failWrite = null;
  assert.equal(await save.write([
    ['profile', bytesOf('partial')],
    ['bad', 'not-bytes'],
  ]), false);
  assert.deepEqual(Array.from(state.stores.get('kv').get('profile')), Array.from(bytesOf('old')));
  assert.equal(messages.length, 1);
  save.close();
});

test('W-7: 2つ目の窓は読むだけで書かず、1つ目を閉じたあとに開いた窓は書ける', async () => {
  const { indexedDB, state } = createFakeIndexedDB();
  const { locks } = createFakeLocks();
  const firstStorage = createFakeStorage({ grant: true });
  const secondStorage = createFakeStorage({ grant: true });

  const msg1 = [];
  const win1 = await openSave(m => msg1.push(m), {
    indexedDB, navigator: { locks, storage: firstStorage.storage },
  });
  assert.equal(win1.readOnly, false);
  assert.deepEqual(msg1, []);
  assert.equal(await win1.write([['settings', bytesOf('win1')]]), true);

  // 2つ目の窓は他タブ占有で読み取り専用になり、1回だけ日本語で知らせる。
  const msg2 = [];
  const win2 = await openSave(m => msg2.push(m), {
    indexedDB, navigator: { locks, storage: secondStorage.storage },
  });
  assert.equal(win2.readOnly, true);
  assert.equal(msg2.length, 1);
  assert.match(msg2[0], /タブ|保存/);

  // 2つ目の窓も既存データの復元(読み取り)はできる。
  const restoredByWin2 = [];
  assert.equal(await win2.restore({
    restore: (key, bytes) => restoredByWin2.push([key, new TextDecoder().decode(bytes)]),
  }), true);
  assert.deepEqual(restoredByWin2, [['settings', 'win1']]);

  // 2つ目の窓は書き込みも永続化依頼も行わない。
  const txCountBefore = state.transactions.length;
  assert.equal(await win2.write([['settings', bytesOf('win2')]]), false);
  assert.equal(await win2.persist(), false);
  assert.equal(state.transactions.length, txCountBefore);
  assert.equal(secondStorage.calls, 0);
  assert.equal(msg2.length, 1);
  assert.equal(new TextDecoder().decode(state.stores.get('kv').get('settings')), 'win1');

  // 1つ目の窓を閉じても、既に開いていた2つ目の窓は読み取り専用のまま。
  win1.close();
  assert.equal(win2.readOnly, true);
  assert.equal(await win2.write([['settings', bytesOf('win2-late')]]), false);

  // 1つ目を閉じたあとに新しく開いた3つ目の窓は、持ち主を引き継いで書ける。
  const msg3 = [];
  const win3 = await openSave(m => msg3.push(m), { indexedDB, navigator: { locks } });
  assert.equal(win3.readOnly, false);
  assert.deepEqual(msg3, []);
  assert.equal(await win3.write([['settings', bytesOf('win3')]]), true);
  assert.equal(new TextDecoder().decode(state.stores.get('kv').get('settings')), 'win3');

  win2.close();
  win3.close();
});

test('W-7: 同時に2つの窓を開いた場合も、書き込めるのは1つだけ', async () => {
  const { indexedDB } = createFakeIndexedDB();
  const { locks } = createFakeLocks();
  const env = { indexedDB, navigator: { locks } };
  const msgsA = [];
  const msgsB = [];

  const [a, b] = await Promise.all([
    openSave(m => msgsA.push(m), env),
    openSave(m => msgsB.push(m), env),
  ]);

  assert.equal(Number(!a.readOnly) + Number(!b.readOnly), 1);
  assert.equal(msgsA.length + msgsB.length, 1);
  a.close();
  b.close();
});

test('close 後は読み書き・永続化を一切行わず、二重 close も安全', async () => {
  const { indexedDB, state } = createFakeIndexedDB();
  const { locks, held } = createFakeLocks();
  const fakeStorage = createFakeStorage({ grant: true });
  const messages = [];

  const save = await openSave(m => messages.push(m), {
    indexedDB, navigator: { locks, storage: fakeStorage.storage },
  });
  assert.equal(held.has('pr88.owner'), true);
  assert.equal(await save.write([['settings', bytesOf('ok')]]), true);

  save.close();
  save.close();
  await tick();

  assert.equal(save.readOnly, true);
  assert.equal(held.has('pr88.owner'), false);
  assert.equal(state.connections[0].closed, true);

  const txBefore = state.transactions.length;
  let bootCalls = 0;
  assert.equal(await save.restore({ restore() { bootCalls++; } }), false);
  assert.equal(await save.write([['settings', bytesOf('after-close')]]), false);
  assert.equal(await save.persist(), false);
  assert.equal(bootCalls, 0);
  assert.equal(state.transactions.length, txBefore);
  assert.equal(fakeStorage.calls, 0);
  assert.deepEqual(messages, []);
});

test('W-6 外枠: 壊れた値・非文字列鍵・取得例外・Boot.restore 例外を飛ばし、正常な鍵を復元する', async () => {
  const ab = bytesOf('array-buffer').buffer;
  const { indexedDB } = createFakeIndexedDB({
    version: 1,
    initialStores: {
      kv: [
        ['settings', bytesOf('good-settings')],
        ['corrupt-object', { broken: true }],
        ['corrupt-string', 'plain-text'],
        [42, bytesOf('non-string-key')],
        ['corrupt-getter', bytesOf('unreadable')],
        ['profile', bytesOf('throws-in-boot')],
        ['legacy-ab', ab],
        ['run/1980/ghost', bytesOf('good-ghost')],
      ],
    },
    corruptKeys: new Set(['corrupt-getter']),
  });
  const messages = [];
  const save = await openSave(m => messages.push(m), { indexedDB, navigator: createFakeLocks() });

  const delivered = [];
  const boot = {
    restore(key, bytes) {
      assert.ok(bytes instanceof Uint8Array);
      if (key === 'profile') throw new Error('corrupt payload in rust');
      delivered.push([key, new TextDecoder().decode(bytes)]);
    },
  };

  assert.equal(await save.restore(boot), true);
  assert.deepEqual(delivered, [
    ['settings', 'good-settings'],
    ['legacy-ab', 'array-buffer'],
    ['run/1980/ghost', 'good-ghost'],
  ]);
  assert.deepEqual(messages, ['corrupt payload in rust']);
  save.close();
});

test('W-6 外枠: 読み込みトランザクション失敗時も走行を止めず、通知は1回だけ', async () => {
  const { indexedDB } = createFakeIndexedDB({
    version: 1,
    initialStores: {
      kv: [
        ['settings', bytesOf('first-ok')],
        ['profile', bytesOf('second-fails')],
      ],
    },
    failRead: 'cursorError',
  });
  const messages = [];
  const save = await openSave(m => messages.push(m), { indexedDB, navigator: createFakeLocks() });

  const delivered = [];
  assert.equal(await save.restore({
    restore: (key, bytes) => delivered.push([key, new TextDecoder().decode(bytes)]),
  }), false);
  assert.deepEqual(delivered, [['settings', 'first-ok']]);
  assert.equal(save.readOnly, true);
  assert.equal(await save.write([['profile', bytesOf('new')]]), false);
  assert.equal(messages.length, 1);

  // 2回目の読み込み失敗でも通知は増えない。
  assert.equal(await save.restore({ restore() {} }), false);
  assert.equal(messages.length, 1);
  save.close();
});

test('開けない・ロック失敗・API 欠如・getter 例外・notify 例外でも止まらず動作する', async () => {
  // 1. IndexedDB が無い環境(env 省略の既定 globalThis も含む)
  const missingMsg = [];
  const noIdb = await openSave(m => missingMsg.push(m), {});
  assert.equal(noIdb.readOnly, true);
  assert.equal(missingMsg.length, 1);
  assert.equal(await noIdb.restore({ restore() {} }), false);
  assert.equal(await noIdb.write([['k', bytesOf('v')]]), false);
  assert.equal(await noIdb.persist(), false);
  assert.equal(missingMsg.length, 1);
  noIdb.close();

  const defaultMsgs = [];
  const defaultEnv = await openSave(m => defaultMsgs.push(m));
  assert.equal(defaultEnv.readOnly, true);
  assert.equal(defaultMsgs.length, 1);
  defaultEnv.close();

  // 2. IndexedDB open 失敗(onerror / throw / blocked / kv 欠落)ではロックも解放される
  for (const failOpen of ['error', 'throw', 'blocked', 'missingStore']) {
    const { indexedDB } = createFakeIndexedDB({ failOpen });
    const { locks, held } = createFakeLocks();
    const msgs = [];
    const save = await openSave(m => msgs.push(m), { indexedDB, navigator: { locks } });
    await tick();
    assert.equal(save.readOnly, true, failOpen);
    assert.equal(held.has('pr88.owner'), false, `${failOpen} でロックを解放する`);
    assert.equal(msgs.length, 1, failOpen);
    save.close();
  }

  // 3. Web Locks が失敗(reject / throw)しても、既存の記録は読めて書き込みだけ止める
  for (const failMode of ['reject', 'throw', 'noCallback']) {
    const { indexedDB } = createFakeIndexedDB({
      version: 1,
      initialStores: { kv: [['settings', bytesOf('readable')]] },
    });
    const { locks } = createFakeLocks({ failMode });
    const msgs = [];
    const save = await openSave(m => msgs.push(m), { indexedDB, navigator: { locks } });
    assert.equal(save.readOnly, true, failMode);
    assert.equal(msgs.length, 1, failMode);
    const seen = [];
    assert.equal(await save.restore({
      restore: (k, b) => seen.push([k, new TextDecoder().decode(b)]),
    }), true);
    assert.deepEqual(seen, [['settings', 'readable']]);
    assert.equal(await save.write([['settings', bytesOf('nope')]]), false);
    assert.equal(msgs.length, 1);
    save.close();
  }

  // 4. ロック失敗かつ IndexedDB も開けない場合でも通知は1回だけ
  const bothMsgs = [];
  const { indexedDB: brokenIdb } = createFakeIndexedDB({ failOpen: 'error' });
  const { locks: brokenLocks } = createFakeLocks({ failMode: 'reject' });
  const both = await openSave(m => bothMsgs.push(m), {
    indexedDB: brokenIdb, navigator: { locks: brokenLocks },
  });
  assert.equal(both.readOnly, true);
  assert.equal(bothMsgs.length, 1);
  both.close();

  // 5. getter が SecurityError を投げる環境や notify が例外を投げる場合も落ちない
  const hostileEnv = {
    get indexedDB() { throw new Error('SecurityError'); },
    get navigator() { throw new Error('SecurityError'); },
  };
  let notifyCalls = 0;
  const hostile = await openSave(() => {
    notifyCalls++;
    throw new Error('UI error');
  }, hostileEnv);
  assert.equal(hostile.readOnly, true);
  assert.equal(notifyCalls, 1);
  assert.equal(await hostile.write([['k', bytesOf('v')]]), false);
  hostile.close();

  // 6. 接続が途中で閉じた(onversionchange)あとの書き込みも落ちずに1回だけ知らせる
  const { indexedDB: liveIdb, state: liveState } = createFakeIndexedDB();
  const closeMsgs = [];
  const unlocked = await openSave(() => {}, { indexedDB: liveIdb });
  assert.equal(unlocked.readOnly, true);
  assert.equal(await unlocked.write([['profile', bytesOf('new')]]), false);
  unlocked.close();
  const live = await openSave(m => closeMsgs.push(m), { indexedDB: liveIdb, navigator: createFakeLocks() });
  assert.equal(live.readOnly, false);
  liveState.connections.at(-1).triggerVersionChange();
  assert.equal(live.readOnly, true);
  assert.equal(await live.write([['settings', bytesOf('after-vc')]]), false);
  assert.equal(closeMsgs.length, 1);
  live.close();
});

test('persist は起動時に呼ばず、明示呼び出しで1度だけ依頼し、拒否や失敗でも何も変えない', async () => {
  // 許可された場合: 初回だけ storage.persist を呼ぶ
  const { indexedDB } = createFakeIndexedDB();
  const { locks } = createFakeLocks();
  const granted = createFakeStorage({ grant: true });
  const msgs = [];
  const save = await openSave(m => msgs.push(m), {
    indexedDB, navigator: { locks, storage: granted.storage },
  });
  assert.equal(granted.calls, 0);
  const [r1, r2] = await Promise.all([save.persist(), save.persist()]);
  assert.equal(r1, true);
  assert.equal(r2, true);
  assert.equal(granted.calls, 1);
  assert.equal(await save.persist(), true);
  assert.equal(granted.calls, 1);
  assert.deepEqual(msgs, []);
  save.close();

  // 断られた場合・例外・API 欠如でも通知せず書き込み可能のまま
  for (const opt of [{ grant: false }, { failMode: 'reject' }, { failMode: 'throw' }, null]) {
    const { indexedDB: idb } = createFakeIndexedDB();
    const { locks: lks } = createFakeLocks();
    const fake = opt ? createFakeStorage(opt) : null;
    const warnMsgs = [];
    const handle = await openSave(m => warnMsgs.push(m), {
      indexedDB: idb,
      navigator: { locks: lks, ...(fake ? { storage: fake.storage } : {}) },
    });
    assert.equal(await handle.persist(), false);
    assert.deepEqual(warnMsgs, []);
    assert.equal(handle.readOnly, false);
    assert.equal(await handle.write([['settings', bytesOf('still-ok')]]), true);
    handle.close();
  }
});
