function isNonblankString(value) {
  return typeof value === "string" && value.trim().length > 0;
}

function isStringArray(value) {
  return Array.isArray(value) && value.every(isNonblankString);
}

function validateManifest(manifest) {
  if (!manifest || typeof manifest !== "object" || Array.isArray(manifest)) {
    throw new TypeError("Manifest must be a JSON object");
  }

  for (const field of ["id", "version", "name", "main", "renderer"]) {
    if (manifest[field] === undefined && field !== "id" && field !== "version") continue;
    if (!isNonblankString(manifest[field])) {
      throw new TypeError(`${field} must be a nonblank string`);
    }
  }

  for (const field of ["dependencies", "windows"]) {
    if (manifest[field] !== undefined && !isStringArray(manifest[field])) {
      throw new TypeError(`${field} must be an array of nonblank strings`);
    }
  }

  const styles = isNonblankString(manifest.styles) ? [manifest.styles] : manifest.styles;
  if (styles !== undefined && !isStringArray(styles)) {
    throw new TypeError("styles must be a nonblank string or an array of nonblank strings");
  }

  return {
    ...manifest,
    dependencies: [...new Set(manifest.dependencies)].sort(),
    styles: styles ?? [],
    windows: manifest.windows ?? ["hub.html"]
  };
}

function resolvePlugins(candidates) {
  const errors = [];
  const byId = new Map();
  const duplicates = new Set();

  for (const { dir, manifest } of candidates) {
    try {
      const plugin = { ...validateManifest(manifest), dir };
      if (byId.has(plugin.id)) {
        duplicates.add(plugin.id);
      } else {
        byId.set(plugin.id, plugin);
      }
    } catch (err) {
      errors.push(`Invalid manifest in ${dir}: ${err.message}`);
    }
  }

  for (const id of [...duplicates].sort()) {
    errors.push(`Duplicate plugin ID "${id}"`);
    byId.delete(id);
  }

  const plugins = [];
  const states = new Map();
  const stack = [];

  function enter(plugin) {
    states.set(plugin.id, "visiting");
    stack.push({ plugin, nextDependency: 0, valid: true });
  }

  for (const id of [...byId.keys()].sort()) {
    if (states.has(id)) continue;
    enter(byId.get(id));

    while (stack.length > 0) {
      const frame = stack[stack.length - 1];
      const { plugin } = frame;
      const dependency = plugin.dependencies[frame.nextDependency];
      if (dependency === undefined) {
        stack.pop();
        states.set(plugin.id, frame.valid);
        if (frame.valid) plugins.push(plugin);
        continue;
      }

      const dependencyState = states.get(dependency);
      if (dependencyState === undefined && byId.has(dependency)) {
        enter(byId.get(dependency));
        continue;
      }

      frame.nextDependency++;
      if (dependencyState === true) continue;
      frame.valid = false;
      if (dependencyState === "visiting") {
        const cycleStart = stack.findIndex(({ plugin }) => plugin.id === dependency);
        const cycle = stack.slice(cycleStart).map(({ plugin }) => plugin.id);
        cycle.push(dependency);
        errors.push(`Dependency cycle: ${cycle.join(" -> ")}`);
      } else if (dependencyState === false) {
        errors.push(`Plugin "${plugin.id}" skipped because dependency "${dependency}" cannot load`);
      } else {
        errors.push(`Plugin "${plugin.id}" has a missing or invalid dependency "${dependency}"`);
      }
    }
  }

  return { plugins, errors };
}

module.exports = { validateManifest, resolvePlugins };
