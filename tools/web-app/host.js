const SLOW_TIMER_MS = 50;

function slowTimers() {
  const pageSetTimeout = globalThis.setTimeout;
  globalThis.setTimeout = (callback, delay = 0, ...args) =>
    pageSetTimeout(callback, Math.max(delay, SLOW_TIMER_MS), ...args);
}

function abortWrites() {
  const put = IDBObjectStore.prototype.put;
  IDBObjectStore.prototype.put = function (...args) {
    const request = put.apply(this, args);
    request.addEventListener("success", () => this.transaction.abort());
    return request;
  };
}

function edit(store, change) {
  const open = indexedDB.open("nsh_secure_storage");
  open.onsuccess = () => {
    const db = open.result;
    const transaction = db.transaction(store, "readwrite");
    transaction.oncomplete = () => db.close();
    change(transaction.objectStore(store));
  };
}

function damage(values) {
  values.openCursor().onsuccess = (event) => {
    const cursor = event.target.result;
    if (cursor === null) return;
    const record = new Uint8Array(cursor.value);
    record[record.length - 1] ^= 1;
    cursor.update(record);
    cursor.continue();
  };
}

export async function createHost() {
  return {
    call(name) {
      throw new Error(`no host function ${name}`);
    },
    post(name) {
      if (name === "page.reload") location.reload();
      if (name === "page.slow-timers") slowTimers();
      if (name === "page.abort-writes") abortWrites();
      if (name === "page.drop-key") edit("keys", (keys) => keys.clear());
      if (name === "page.damage-values") edit("values", damage);
    },
  };
}
