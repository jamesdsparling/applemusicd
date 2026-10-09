const { notFound, invalidParams } = require("./errors");

class Queue {
  constructor() {
    this.items = [];
    this.version = 0;
    this.nextId = 1;
  }

  bump() {
    this.version += 1;
    return this.version;
  }

  add(entries, position) {
    const at = position === undefined ? this.items.length : position;
    if (!Number.isInteger(at) || at < 0 || at > this.items.length)
      throw invalidParams(`position ${position} out of range 0..${this.items.length}`);
    const items = entries.map((e) => ({ ...e, id: this.nextId++ }));
    this.items.splice(at, 0, ...items);
    this.bump();
    return items.map((i) => i.id);
  }

  remove(ids) {
    for (const id of ids) if (this.indexOf(id) < 0) throw notFound(`no queue item ${id}`);
    const drop = new Set(ids);
    this.items = this.items.filter((i) => !drop.has(i.id));
    return this.bump();
  }

  move(id, to) {
    const from = this.indexOf(id);
    if (from < 0) throw notFound(`no queue item ${id}`);
    if (!Number.isInteger(to) || to < 0 || to >= this.items.length)
      throw invalidParams(`position ${to} out of range 0..${this.items.length - 1}`);
    const [item] = this.items.splice(from, 1);
    this.items.splice(to, 0, item);
    return this.bump();
  }

  reorder(items) {
    const ids = new Set(this.items.map((i) => i.id));
    if (items.length !== ids.size || !items.every((i) => ids.has(i.id))) throw new Error("reorder must keep the same items");
    this.items = [...items];
    return this.bump();
  }

  replace(entries) {
    this.items = entries.map((e) => ({ ...e, id: this.nextId++ }));
    return this.bump();
  }

  clear() {
    this.items = [];
    return this.bump();
  }

  indexOf(id) {
    return this.items.findIndex((i) => i.id === id);
  }

  get(id) {
    return this.items.find((i) => i.id === id);
  }

  at(index) {
    return this.items[index];
  }

  snapshot() {
    return { version: this.version, items: this.items.map((i) => ({ ...i })) };
  }
}

module.exports = { Queue };
