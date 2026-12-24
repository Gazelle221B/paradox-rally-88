// 保存の出し入れと、持ち主の決め方。
// 版の判定・書込禁止キー・旧版の変換・検証・自己ベストの決定は本体(Rust)が行うため、
// 外枠は鍵(文字列)とバイト列(Uint8Array)だけを扱う。

const DB_NAME = 'pr88';
const DB_VERSION = 1;
const STORE_NAME = 'kv';
const LOCK_NAME = 'pr88.owner';

const MESSAGES = {
  otherTab: '別のタブで開いているため、このタブでは記録を保存しません。',
  unavailable: 'このブラウザでは記録を保存できません。このまま遊べます。',
  readFailed: '記録を読み込めませんでした。このまま遊べます。',
  writeFailed: '記録を保存できませんでした。このまま遊べます。',
};

function readProp(target, key) {
  if (target == null) return { ok: true, value: undefined };
  try {
    return { ok: true, value: target[key] };
  } catch {
    return { ok: false, value: undefined };
  }
}

// SharedArrayBuffer 由来の Uint8Array や別領域の ArrayBuffer も、
// IndexedDB にそのまま書ける通常の Uint8Array へ写して返す。
function toBytes(value) {
  if (ArrayBuffer.isView(value)) {
    const copy = new Uint8Array(value.byteLength);
    copy.set(new Uint8Array(value.buffer, value.byteOffset, value.byteLength));
    return copy;
  }
  if (value instanceof ArrayBuffer || Object.prototype.toString.call(value) === '[object ArrayBuffer]') {
    const copy = new Uint8Array(value.byteLength);
    copy.set(new Uint8Array(value));
    return copy;
  }
  return null;
}

function acquireLock(locks, onLost) {
  if (typeof locks?.request !== 'function') {
    return Promise.resolve({ owner: false, failed: true, release: null });
  }
  return new Promise(resolve => {
    let settled = false;
    const finish = result => {
      if (settled) return;
      settled = true;
      resolve(result);
    };
    try {
      const pending = locks.request(LOCK_NAME, { ifAvailable: true }, lock => {
        if (!lock) {
          finish({ owner: false, failed: false, release: null });
          return;
        }
        let release = null;
        const held = new Promise(done => { release = done; });
        finish({ owner: true, failed: false, release });
        return held;
      });
      Promise.resolve(pending).then(
        () => finish({ owner: false, failed: true, release: null }),
        () => {
          if (settled) onLost();
          else finish({ owner: false, failed: true, release: null });
        },
      );
    } catch {
      finish({ owner: false, failed: true, release: null });
    }
  });
}

function openDatabase(idb) {
  if (!idb || typeof idb.open !== 'function') {
    return Promise.resolve(null);
  }
  return new Promise(resolve => {
    let settled = false;
    const finish = db => {
      if (settled) {
        if (db) {
          try { db.close(); } catch {}
        }
        return;
      }
      settled = true;
      resolve(db);
    };
    let req;
    try {
      req = idb.open(DB_NAME, DB_VERSION);
    } catch {
      finish(null);
      return;
    }
    if (!req) {
      finish(null);
      return;
    }
    req.onupgradeneeded = () => {
      try {
        const db = req.result;
        if (!db.objectStoreNames.contains(STORE_NAME)) {
          db.createObjectStore(STORE_NAME);
        }
      } catch {
        try { req.transaction?.abort?.(); } catch {}
      }
    };
    req.onsuccess = () => {
      const db = req.result ?? null;
      if (!db || !db.objectStoreNames?.contains?.(STORE_NAME)) {
        if (db) {
          try { db.close(); } catch {}
        }
        finish(null);
        return;
      }
      finish(db);
    };
    req.onerror = () => finish(null);
    req.onblocked = () => finish(null);
  });
}

function readAllEntries(db) {
  return new Promise(resolve => {
    let settled = false;
    const rows = [];
    const finish = ok => {
      if (settled) return;
      settled = true;
      resolve({ ok, rows });
    };
    let tx;
    try {
      tx = db.transaction(STORE_NAME, 'readonly');
    } catch {
      finish(false);
      return;
    }
    let req;
    try {
      const store = tx.objectStore(STORE_NAME);
      req = store.openCursor();
    } catch {
      try { tx.abort?.(); } catch {}
      finish(false);
      return;
    }
    if (!req) {
      finish(false);
      return;
    }
    req.onsuccess = () => {
      let cursor;
      try {
        cursor = req.result;
      } catch {
        finish(false);
        return;
      }
      if (!cursor) return;
      try {
        const key = cursor.key;
        const bytes = toBytes(cursor.value);
        if (typeof key === 'string' && bytes !== null) {
          rows.push([key, bytes]);
        }
      } catch {
        // 壊れた1件は読み飛ばし、ほかの鍵を読み続ける。
      }
      try {
        cursor.continue();
      } catch {
        finish(false);
      }
    };
    req.onerror = () => finish(false);
    tx.oncomplete = () => finish(true);
    tx.onerror = () => finish(false);
    tx.onabort = () => finish(false);
  });
}

function writeAllEntries(db, pairs) {
  return new Promise(resolve => {
    let settled = false;
    const finish = ok => {
      if (settled) return;
      settled = true;
      resolve(ok);
    };
    let tx;
    try {
      tx = db.transaction(STORE_NAME, 'readwrite');
    } catch {
      finish(false);
      return;
    }
    tx.oncomplete = () => finish(true);
    tx.onerror = () => finish(false);
    tx.onabort = () => finish(false);
    try {
      const store = tx.objectStore(STORE_NAME);
      for (const [key, bytes] of pairs) {
        const req = store.put(bytes, key);
        if (req) {
          req.onerror = () => {
            try { tx.abort?.(); } catch {}
            finish(false);
          };
        }
      }
    } catch {
      try { tx.abort?.(); } catch {}
      finish(false);
    }
  });
}

export async function openSave(notify, env = globalThis) {
  let notified = false;
  const warn = message => {
    if (notified || typeof notify !== 'function') return;
    notified = true;
    try {
      notify(message);
    } catch {
      // 通知の失敗で走行を止めない。
    }
  };

  let closed = false;
  let owner = false;
  let release = null;
  let db = null;
  let persistPromise = null;

  const navProp = readProp(env, 'navigator');
  const locksProp = navProp.ok ? readProp(navProp.value, 'locks') : { ok: false, value: undefined };
  const lock = locksProp.ok
    ? await acquireLock(locksProp.value, () => {
      if (closed) return;
      owner = false;
      release = null;
      warn(MESSAGES.writeFailed);
    })
    : { owner: false, failed: true, release: null };

  owner = lock.owner;
  release = lock.release;
  if (lock.failed) {
    warn(MESSAGES.unavailable);
  } else if (!owner) {
    warn(MESSAGES.otherTab);
  }

  const idbProp = readProp(env, 'indexedDB');
  db = idbProp.ok ? await openDatabase(idbProp.value) : null;
  if (!db) {
    if (release) {
      const done = release;
      release = null;
      try { done(); } catch {}
    }
    owner = false;
    warn(MESSAGES.unavailable);
  } else {
    db.onversionchange = () => {
      const conn = db;
      db = null;
      try { conn?.close(); } catch {}
    };
    db.onclose = () => {
      db = null;
    };
  }

  return {
    get readOnly() {
      return closed || !owner || !db;
    },

    async restore(boot) {
      if (closed || !db || !boot || typeof boot.restore !== 'function') {
        return false;
      }
      const { ok, rows } = await readAllEntries(db);
      if (closed) return false;
      for (const [key, bytes] of rows) {
        if (closed) return false;
        try {
          await boot.restore(key, bytes);
        } catch (error) {
          // 壊れた1件の復元失敗でほかの鍵や走行を止めない。
          warn(typeof error?.message === 'string' ? error.message : MESSAGES.readFailed);
        }
      }
      if (!ok) {
        // 一覧を最後まで読めないと、未確認の新しい版や自己ベストを上書きし得る。
        owner = false;
        release?.();
        release = null;
        warn(MESSAGES.readFailed);
        return false;
      }
      return true;
    },

    async write(entries) {
      if (closed || !owner) return false;
      if (!db) {
        warn(MESSAGES.writeFailed);
        return false;
      }
      if (!Array.isArray(entries)) {
        warn(MESSAGES.writeFailed);
        return false;
      }
      if (entries.length === 0) return true;

      const pairs = [];
      for (const entry of entries) {
        if (!Array.isArray(entry) || entry.length < 2) {
          warn(MESSAGES.writeFailed);
          return false;
        }
        const [key, value] = entry;
        const bytes = toBytes(value);
        if (typeof key !== 'string' || bytes === null) {
          warn(MESSAGES.writeFailed);
          return false;
        }
        pairs.push([key, bytes]);
      }

      const ok = await writeAllEntries(db, pairs);
      if (!ok && !closed) {
        warn(MESSAGES.writeFailed);
      }
      return ok;
    },

    async persist() {
      if (closed || !owner || !db) return false;
      if (persistPromise) return persistPromise;
      const latestNav = readProp(env, 'navigator');
      const storageProp = latestNav.ok ? readProp(latestNav.value, 'storage') : { ok: false, value: undefined };
      const storage = storageProp.ok ? storageProp.value : null;
      if (!storage || typeof storage.persist !== 'function') {
        persistPromise = Promise.resolve(false);
        return persistPromise;
      }
      persistPromise = Promise.resolve()
        .then(() => storage.persist())
        .then(Boolean)
        .catch(() => false);
      return persistPromise;
    },

    close() {
      if (closed) return;
      closed = true;
      owner = false;
      if (db) {
        const conn = db;
        db = null;
        try { conn.close(); } catch {}
      }
      if (release) {
        const done = release;
        release = null;
        try { done(); } catch {}
      }
    },
  };
}
