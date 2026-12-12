// node --test scripts/updater-manifest.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { buildManifest, collectArtifacts } from "./updater-manifest.mjs";

const base = "https://github.com/owner/deskcheck/releases/download/v0.2.0";
const release = (artifacts) => ({ version: "0.2.0", baseUrl: base, pubDate: "2026-12-11T00:00:00.000Z", artifacts });

const all = [
  { name: "Deskcheck_0.2.0_universal.app.tar.gz", signature: "mac-sig\n" },
  { name: "Deskcheck_0.2.0_x64-setup.exe", signature: "nsis-sig" },
  { name: "Deskcheck_0.2.0_x64_en-US.msi", signature: "msi-sig" },
  { name: "Deskcheck_0.2.0_amd64.AppImage", signature: "appimage-sig" },
  { name: "Deskcheck_0.2.0_amd64.deb", signature: "deb-sig" },
];

test("one universal macOS archive serves both architectures", () => {
  const { platforms } = buildManifest(release(all));
  const mac = { signature: "mac-sig", url: `${base}/Deskcheck_0.2.0_universal.app.tar.gz` };
  assert.deepEqual(platforms["darwin-aarch64"], mac);
  assert.deepEqual(platforms["darwin-x86_64"], mac);
  assert.deepEqual(platforms["darwin-aarch64-app"], mac);
});

test("Windows updates through the NSIS installer unless installed from the MSI", () => {
  const { platforms } = buildManifest(release(all));
  assert.equal(platforms["windows-x86_64"].url, `${base}/Deskcheck_0.2.0_x64-setup.exe`);
  assert.equal(platforms["windows-x86_64-nsis"].signature, "nsis-sig");
  assert.equal(platforms["windows-x86_64-msi"].url, `${base}/Deskcheck_0.2.0_x64_en-US.msi`);
});

test("Linux updates the AppImage, and the .deb with a .deb", () => {
  const { platforms } = buildManifest(release(all));
  assert.equal(platforms["linux-x86_64"].url, `${base}/Deskcheck_0.2.0_amd64.AppImage`);
  assert.equal(platforms["linux-x86_64-appimage"].signature, "appimage-sig");
  assert.equal(platforms["linux-x86_64-deb"].url, `${base}/Deskcheck_0.2.0_amd64.deb`);
});

test("has the fields the updater plugin expects", () => {
  const manifest = buildManifest({ ...release(all), notes: "Fixes." });
  assert.deepEqual(Object.keys(manifest), ["version", "notes", "pub_date", "platforms"]);
  assert.equal(manifest.version, "0.2.0");
  assert.equal(manifest.notes, "Fixes.");
});

test("leaves out platforms that weren't built", () => {
  const { platforms } = buildManifest(release(all.slice(0, 2)));
  assert.deepEqual(Object.keys(platforms).sort(), [
    "darwin-aarch64",
    "darwin-aarch64-app",
    "darwin-x86_64",
    "darwin-x86_64-app",
    "windows-x86_64",
    "windows-x86_64-nsis",
  ]);
});

test("refuses an empty feed, an empty signature, ambiguous files and a bad version", () => {
  assert.throws(() => buildManifest(release([])), /No updater artifacts/);
  assert.throws(() => buildManifest(release([{ name: "a.msi", signature: " " }])), /empty/);
  assert.throws(
    () =>
      buildManifest(
        release([
          { name: "a.msi", signature: "x" },
          { name: "b.msi", signature: "y" },
        ]),
      ),
    /More than one/,
  );
  assert.throws(() => buildManifest({ ...release(all), version: "latest" }), /not a version/);
});

test("escapes file names in URLs", () => {
  const { platforms } = buildManifest(release([{ name: "Desk check.msi", signature: "s" }]));
  assert.equal(platforms["windows-x86_64-msi"].url, `${base}/Desk%20check.msi`);
});

test("pairs signatures with artifacts that are on the release", () => {
  const dir = mkdtempSync(join(tmpdir(), "deskcheck-manifest-"));
  try {
    writeFileSync(join(dir, "Deskcheck_0.2.0_x64-setup.exe.sig"), "nsis-sig");
    writeFileSync(join(dir, "Deskcheck_0.1.0_x64-setup.exe.sig"), "stale");
    writeFileSync(join(dir, "notes.txt"), "ignored");
    const artifacts = collectArtifacts(dir, ["Deskcheck_0.2.0_x64-setup.exe", "Deskcheck_0.2.0_x64-setup.exe.sig"]);
    assert.deepEqual(artifacts, [{ name: "Deskcheck_0.2.0_x64-setup.exe", signature: "nsis-sig" }]);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
