const assert = require("node:assert/strict");
const { test } = require("node:test");
const { createRegistry } = require("../loader/registry");

test("shares API values by key without overwriting a registered API", () => {
  const warnings = [];
  const { provide, use } = createRegistry((msg) => warnings.push(msg));
  const api = { answer: () => 42 };
  assert.equal(use("missing"), undefined);
  assert.equal(provide("__proto__", api), true);
  assert.equal(use("__proto__"), api);
  assert.equal(provide("__proto__", "replacement"), false);
  assert.equal(use("__proto__").answer(), 42);
  assert.equal(provide("false", false), true);
  assert.equal(use("false"), false);
  assert.equal(provide("null", null), true);
  assert.equal(use("null"), null);
  assert.equal(warnings.length, 1);
});

test("warns on invalid input and keeps registry instances independent", () => {
  const warnings = [];
  const first = createRegistry((msg) => warnings.push(msg));
  const second = createRegistry();
  assert.equal(first.provide("", {}), false);
  assert.equal(first.provide("  ", {}), false);
  assert.equal(first.provide(4, {}), false);
  assert.equal(first.provide("api", undefined), false);
  assert.equal(first.use(null), undefined);
  assert.equal(warnings.length, 5);
  assert.equal(first.provide("api", 1), true);
  assert.equal(second.use("api"), undefined);
});
