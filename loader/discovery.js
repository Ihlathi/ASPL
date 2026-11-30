const fs = require("fs");
const path = require("path");

function readPluginManifests(pluginsDir, log) {
  let entries;
  try {
    fs.mkdirSync(pluginsDir, { recursive: true });
    entries = fs.readdirSync(pluginsDir, { withFileTypes: true });
  } catch (err) {
    log(`Cannot read plugin directory ${pluginsDir}: ${err.message}`);
    return [];
  }

  const candidates = [];
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const dir = path.join(pluginsDir, entry.name);
    const file = path.join(dir, "manifest.json");
    try {
      candidates.push({ dir, manifest: JSON.parse(fs.readFileSync(file, "utf8")) });
    } catch (err) {
      if (err.code !== "ENOENT") log(`Cannot read manifest ${file}: ${err.message}`);
    }
  }
  return candidates;
}

module.exports = { readPluginManifests };
