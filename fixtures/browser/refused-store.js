// The browser refuses the first and the fifth call, and its disk is full.
const first = IDBFactory.prototype.open;
let calls = 0;
IDBFactory.prototype.open = function (...name) {
  calls += 1;
  if (calls === 1 || calls === 5) throw new DOMException("no storage", "SecurityError");
  return first.apply(this, name);
};
const { put } = IDBObjectStore.prototype;
IDBObjectStore.prototype.put = function (...what) {
  const asked = put.apply(this, what);
  asked.onsuccess = () => this.transaction.abort();
  return asked;
};
