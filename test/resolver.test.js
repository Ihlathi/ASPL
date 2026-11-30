const assert = require("node:assert/strict");
const { test } = require("node:test");
const { resolvePlugins, validateManifest } = require("../loader/resolver");

function plugin(id, dependencies = []) {
  return { dir: id, manifest: { id, version: "1", dependencies } };
}

test("validates manifest fields and normalizes styles and window defaults", () => {
  const manifest = { id: "test", version: "1" };
  assert.deepEqual(validateManifest(manifest), {
    ...manifest,
    dependencies: [],
    styles: [],
    windows: ["hub.html"]
  });
  assert.deepEqual(validateManifest({ ...manifest, styles: "one.css" }).styles, ["one.css"]);
  const fields = {
    name: "Test", main: "main.js", renderer: "renderer.js",
    styles: ["one.css", "two.css"], windows: ["extra.html"], dependencies: ["base"]
  };
  assert.deepEqual(validateManifest({ ...manifest, ...fields }), { ...manifest, ...fields });

  for (const invalid of [
    null, [], {}, { id: "test" }, { version: "1" }, { ...manifest, id: 1 },
    { ...manifest, version: null }, { ...manifest, name: false },
    { ...manifest, main: [] }, { ...manifest, renderer: 7 },
    { ...manifest, styles: ["one.css", false] }, { ...manifest, styles: {} },
    { ...manifest, windows: "hub.html" }, { ...manifest, windows: [1] },
    { ...manifest, dependencies: "dep" }, { ...manifest, dependencies: [null] }
  ]) {
    assert.throws(() => validateManifest(invalid), TypeError);
  }
});

test("orders multi-level dependencies before the plugins that need them", () => {
  const { plugins, errors } = resolvePlugins([
    plugin("a-consumer", ["b-middle", "z-base"]),
    plugin("b-middle", ["z-base"]),
    plugin("z-base")
  ]);
  assert.deepEqual(plugins.map(({ id }) => id), ["z-base", "b-middle", "a-consumer"]);
  assert.deepEqual(errors, []);
});

test("breaks dependency ties deterministically regardless of discovery order", () => {
  const candidates = [plugin("a", ["c", "b"]), plugin("c"), plugin("b"), plugin("d")];
  const first = resolvePlugins(candidates);
  const second = resolvePlugins([...candidates].reverse().map(({ dir, manifest }) => ({
    dir, manifest: { ...manifest, dependencies: [...manifest.dependencies].reverse() }
  })));
  assert.deepEqual(first.plugins.map(({ id }) => id), ["b", "c", "a", "d"]);
  assert.deepEqual(second.plugins.map(({ id }) => id), ["b", "c", "a", "d"]);
});

test("skips missing and invalid dependencies and their transitive dependents", () => {
  const { plugins, errors } = resolvePlugins([
    plugin("affected", ["broken"]), plugin("broken", ["missing"]),
    { dir: "invalid", manifest: { id: "invalid" } },
    plugin("needs-invalid", ["invalid"]), plugin("good")
  ]);
  assert.deepEqual(plugins.map(({ id }) => id), ["good"]);
  assert.match(errors.join("\n"), /missing/i);
  assert.match(errors.join("\n"), /broken/i);
  assert.match(errors.join("\n"), /affected/i);
  assert.match(errors.join("\n"), /invalid/i);
});

test("reports cycles and skips their dependents while keeping unrelated plugins", () => {
  const { plugins, errors } = resolvePlugins([
    plugin("a", ["b"]), plugin("b", ["a"]), plugin("dependent", ["b"]),
    plugin("self", ["self"]), plugin("good")
  ]);
  assert.deepEqual(plugins.map(({ id }) => id), ["good"]);
  assert.match(errors.join("\n"), /cycle.*a.*b.*a/i);
  assert.match(errors.join("\n"), /cycle.*self.*self/i);
  assert.match(errors.join("\n"), /dependent/i);
});

test("reports a cycle longer than the JavaScript call stack", () => {
  const length = 10_000;
  const candidates = Array.from({ length }, (_, index) =>
    plugin(`chain-${index}`, [`chain-${(index + 1) % length}`])
  );
  const { plugins, errors } = resolvePlugins([...candidates, plugin("good")]);
  assert.deepEqual(plugins.map(({ id }) => id), ["good"]);
  assert.match(errors[0], /cycle.*chain-0 -> chain-1/i);
});

test("rejects both copies of a duplicate ID and skips consumers of that ID", () => {
  const duplicate = { ...plugin("duplicate"), dir: "another-directory" };
  const { plugins, errors } = resolvePlugins([
    plugin("duplicate"), duplicate, plugin("consumer", ["duplicate"]), plugin("good")
  ]);
  assert.deepEqual(plugins.map(({ id }) => id), ["good"]);
  assert.match(errors.join("\n"), /duplicate/i);
  assert.match(errors.join("\n"), /consumer/i);
});
