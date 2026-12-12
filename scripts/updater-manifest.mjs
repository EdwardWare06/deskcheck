// Writes latest.json, the update feed the app reads (tauri-plugin-updater's
// "static JSON" format), from a release's updater artifacts and their .sig
// files.
//
//   node scripts/updater-manifest.mjs --version 0.2.0 --base-url <url> --sigs <dir> \
//     --assets <file with one asset name per line> [--notes <file>] --out latest.json
//
// The release workflow runs this after every platform job has uploaded its
// files, so the feed only ever names files that exist. Platforms that failed
// to build are left out; the app treats a missing platform as "no update".

import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

/**
 * Which updater targets each artifact serves, by file name suffix. The plugin
 * looks for `{os}-{arch}-{installer}` first (so an app installed from the
 * .msi or the .deb updates with the same kind of package), then `{os}-{arch}`.
 * The macOS build is universal, so one archive serves both architectures.
 */
const TARGETS = [
  { suffix: ".app.tar.gz", targets: ["darwin-aarch64", "darwin-x86_64", "darwin-aarch64-app", "darwin-x86_64-app"] },
  { suffix: "-setup.exe", targets: ["windows-x86_64", "windows-x86_64-nsis"] },
  { suffix: ".msi", targets: ["windows-x86_64-msi"] },
  { suffix: ".AppImage", targets: ["linux-x86_64", "linux-x86_64-appimage"] },
  { suffix: ".deb", targets: ["linux-x86_64-deb"] },
];

/**
 * @param {object} release
 * @param {string} release.version  without the leading "v"
 * @param {string} release.baseUrl  where the release's assets are downloaded from, without a trailing slash
 * @param {string} release.pubDate  RFC 3339
 * @param {string} [release.notes]
 * @param {Array<{ name: string, signature: string }>} release.artifacts  updater artifacts and the contents of their .sig files
 */
export function buildManifest({ version, baseUrl, pubDate, notes = "", artifacts }) {
  if (!/^\d+\.\d+\.\d+/.test(version)) throw new Error(`"${version}" is not a version like 1.2.3`);
  const platforms = {};
  for (const { suffix, targets } of TARGETS) {
    const matches = artifacts.filter((a) => a.name.endsWith(suffix));
    if (matches.length > 1) {
      throw new Error(`More than one ${suffix} artifact: ${matches.map((a) => a.name).join(", ")}`);
    }
    const [artifact] = matches;
    if (!artifact) continue;
    const signature = artifact.signature.trim();
    if (!signature) throw new Error(`The signature for ${artifact.name} is empty`);
    const url = `${baseUrl}/${encodeURIComponent(artifact.name)}`;
    for (const target of targets) platforms[target] = { signature, url };
  }
  if (Object.keys(platforms).length === 0) throw new Error("No updater artifacts found");
  return { version, notes, pub_date: pubDate, platforms };
}

/**
 * Pairs each `<name>.sig` in `sigDir` with its artifact, keeping only those
 * whose artifact is among `assetNames` (the files actually on the release).
 */
export function collectArtifacts(sigDir, assetNames) {
  const assets = new Set(assetNames);
  return readdirSync(sigDir)
    .filter((f) => f.endsWith(".sig"))
    .map((f) => ({ name: f.slice(0, -".sig".length), signature: readFileSync(join(sigDir, f), "utf8") }))
    .filter((a) => assets.has(a.name));
}

function main() {
  const { values } = parseArgs({
    options: {
      version: { type: "string" },
      "base-url": { type: "string" },
      sigs: { type: "string" },
      assets: { type: "string" },
      notes: { type: "string" },
      out: { type: "string" },
    },
  });
  for (const name of ["version", "base-url", "sigs", "assets", "out"]) {
    if (!values[name]) throw new Error(`--${name} is required`);
  }
  const assetNames = readFileSync(values.assets, "utf8").split(/\r?\n/).filter(Boolean);
  const manifest = buildManifest({
    version: values.version.replace(/^v/, ""),
    baseUrl: values["base-url"].replace(/\/+$/, ""),
    pubDate: new Date().toISOString(),
    notes: values.notes ? readFileSync(values.notes, "utf8").trim() : "",
    artifacts: collectArtifacts(values.sigs, assetNames),
  });
  writeFileSync(values.out, `${JSON.stringify(manifest, null, 2)}\n`);
  console.log(`Wrote ${values.out} for ${manifest.version}: ${Object.keys(manifest.platforms).join(", ")}`);
}

// Run as a script, not when imported by the tests.
if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  main();
}
