const test = require("node:test");
const assert = require("node:assert/strict");
const { Queue } = require("../src/core/queue");
const { codes } = require("../src/core/errors");

const entry = (n) => ({ uri: `am:song:${n}`, catalog_id: String(n) });
const order = (q) => q.items.map((i) => i.catalog_id);

test("add appends with stable ids and bumps version", () => {
  const q = new Queue();
  assert.deepEqual(q.add([entry(1), entry(2)]), [1, 2]);
  assert.equal(q.version, 1);
  assert.deepEqual(q.add([entry(3)], 0), [3]);
  assert.deepEqual(order(q), ["3", "1", "2"]);
  assert.equal(q.version, 2);
});

test("add rejects out-of-range position", () => {
  const q = new Queue();
  assert.throws(() => q.add([entry(1)], 1), { code: codes.invalid_params });
  assert.equal(q.version, 0);
});

test("remove drops ids and rejects unknown ones atomically", () => {
  const q = new Queue();
  q.add([entry(1), entry(2), entry(3)]);
  assert.throws(() => q.remove([1, 99]), { code: codes.not_found });
  assert.equal(q.items.length, 3);
  q.remove([1, 3]);
  assert.deepEqual(order(q), ["2"]);
  assert.equal(q.version, 2);
});

test("move reorders and keeps ids", () => {
  const q = new Queue();
  q.add([entry(1), entry(2), entry(3)]);
  q.move(3, 0);
  assert.deepEqual(order(q), ["3", "1", "2"]);
  assert.deepEqual(q.items.map((i) => i.id), [3, 1, 2]);
  assert.throws(() => q.move(1, 3), { code: codes.invalid_params });
  assert.throws(() => q.move(42, 0), { code: codes.not_found });
});

test("ids are never reused after clear", () => {
  const q = new Queue();
  q.add([entry(1)]);
  q.clear();
  assert.deepEqual(q.add([entry(2)]), [2]);
  assert.equal(q.version, 3);
});

test("snapshot is a copy", () => {
  const q = new Queue();
  q.add([entry(1)]);
  const s = q.snapshot();
  s.items[0].title = "changed";
  assert.equal(q.items[0].title, undefined);
});
