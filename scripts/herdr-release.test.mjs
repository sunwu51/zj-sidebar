import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { helpers, installMod, MOD, modFiles } from "../herdr/install.mjs";

const pack = fileURLToPath(new URL("./package-herdr.mjs", import.meta.url));
const source = fileURLToPath(new URL(`../herdr/${MOD}`, import.meta.url));
const name = "zjsb-herdr-mod";
const asset = name + ".zip";

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), "zjsb release "));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test("Herdr release includes the runtime mod and all standalone release helpers verbatim", t => {
  const dir = fixture(t);
  for (const helper of Object.values(helpers)) writeFileSync(join(dir, helper), `fixture for ${helper}`);
  writeFileSync(join(dir, "zj-sidebar.wasm"), "Zellij stays separate");

  execFileSync(process.execPath, [pack, dir]);
  execFileSync("unzip", ["-q", join(dir, asset), "-d", dir]);
  const bundle = join(dir, name);
  assert.deepEqual(readdirSync(join(bundle, MOD)).sort(), [...modFiles].sort());
  for (const file of modFiles) assert.deepEqual(readFileSync(join(bundle, MOD, file)), readFileSync(join(source, file)));
  assert.deepEqual(readdirSync(join(bundle, "helpers")).sort(), Object.values(helpers).sort());
  for (const helper of Object.values(helpers)) {
    assert.deepEqual(readFileSync(join(bundle, "helpers", helper)), readFileSync(join(dir, helper)));
  }
  assert.ok(existsSync(join(bundle, "project.svg")));
  assert.ok(existsSync(join(bundle, "floating-shell.js")));
  assert.ok(existsSync(join(bundle, "README.md")));
  assert.ok(existsSync(join(bundle, "LICENSE")));
  assert.ok(!existsSync(join(bundle, "zj-sidebar.wasm")));
  assert.equal(readFileSync(join(dir, "zj-sidebar.wasm"), "utf8"), "Zellij stays separate");
  assert.match(execFileSync(process.execPath, [join(bundle, "install.mjs"), "--help"], { encoding: "utf8" }), /^Usage:/);
  const linked = join(dir, "extracted-via-link");
  symlinkSync(bundle, linked, "junction");
  assert.match(execFileSync(process.execPath, [join(linked, "install.mjs"), "--help"], { encoding: "utf8" }), /^Usage:/);
});

test("packaging fails rather than publishing a bundle missing a platform helper", t => {
  const dir = fixture(t);
  const result = spawnSync(process.execPath, [pack, dir], { encoding: "utf8" });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /zjsb-helper-/);
  assert.deepEqual(readdirSync(dir), []);
});

test("Herdr install stages a private helper with the expected Windows or Unix binary name", t => {
  const dir = fixture(t);
  for (const platform of ["win32:x64", "linux:x64"]) {
    const helper = join(dir, helpers[platform]);
    const appDir = join(dir, platform.replace(":", "-"));
    const bin = platform.startsWith("win32") ? "zjsb-helper.exe" : "zjsb-helper";
    writeFileSync(helper, "old binary");
    const dest = installMod(appDir, source, helper);
    assert.equal(dest, join(appDir, "mods", MOD));
    assert.equal(readFileSync(join(dest, "bin", bin), "utf8"), "old binary");
    if (process.platform !== "win32") assert.ok(statSync(join(dest, "bin", bin)).mode & 0o100);
    writeFileSync(join(dest, "keep.txt"), "user file");

    writeFileSync(helper, "new binary");
    installMod(appDir, source, helper);
    assert.equal(readFileSync(join(dest, "bin", bin), "utf8"), "new binary");
    assert.equal(readFileSync(join(dest, "keep.txt"), "utf8"), "user file");
    assert.deepEqual(readdirSync(appDir), ["mods"]);
  }
});

test("one-line Herdr installer runs only an archive that passes the published checksum", t => {
  const dir = fixture(t);
  const bundle = join(dir, name);
  const scratch = join(dir, "scratch");
  mkdirSync(bundle);
  mkdirSync(scratch);
  writeFileSync(join(bundle, "install.mjs"), 'console.log("Installer mode:", process.argv[2]);');
  execFileSync("zip", ["-q", "-r", asset, name], { cwd: dir });
  const hash = createHash("sha256").update(readFileSync(join(dir, asset))).digest("hex");
  const input = readFileSync(new URL("../herdr/install-release.mjs", import.meta.url), "utf8");
  const env = { ...process.env, ZJSB_BASE_URL: pathToFileURL(dir).href, TMPDIR: scratch, TEMP: scratch, TMP: scratch };
  const bootstrap = () => spawnSync(process.execPath, ["--input-type=module"], { input, encoding: "utf8", env });
  const sums = join(dir, "SHA256SUMS");

  writeFileSync(sums, `${hash}  ${asset}\n`);
  const ok = bootstrap();
  assert.equal(ok.status, 0, ok.stderr);
  assert.match(ok.stdout, /Installer mode: --activate/);
  assert.deepEqual(readdirSync(scratch), []);

  writeFileSync(sums, `${"0".repeat(64)}  ${asset}\n`);
  const badHash = bootstrap();
  assert.equal(badHash.status, 1);
  assert.match(badHash.stderr, /Checksum mismatch/);
  assert.doesNotMatch(badHash.stdout, /Installer mode:/);
  assert.deepEqual(readdirSync(scratch), []);

  writeFileSync(sums, `${hash}  zj-sidebar.wasm\n`);
  const oldRelease = bootstrap();
  assert.equal(oldRelease.status, 1);
  assert.match(oldRelease.stderr, /does not list zjsb-herdr-mod\.zip/);
  assert.doesNotMatch(oldRelease.stdout, /Installer mode:/);
  assert.deepEqual(readdirSync(scratch), []);
});
