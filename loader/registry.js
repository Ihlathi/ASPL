function createRegistry(warn = console.warn) {
  const apis = new Map();

  function validateKey(key) {
    if (typeof key === "string" && key.trim().length > 0) return true;
    warn("ASPL API keys must be nonblank strings");
    return false;
  }

  return {
    provide(key, api) {
      if (!validateKey(key)) return false;
      if (api === undefined) {
        warn(`ASPL API "${key}" must have a defined value`);
        return false;
      }
      if (apis.has(key)) {
        warn(`ASPL API "${key}" is already registered`);
        return false;
      }
      apis.set(key, api);
      return true;
    },
    use(key) {
      return validateKey(key) ? apis.get(key) : undefined;
    }
  };
}

module.exports = { createRegistry };
