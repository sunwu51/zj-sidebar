// Bootstrap the published plugin. Piped to `node --input-type=module` as well
// as runnable from disk; no imports from the checkout are needed.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const asset = "zjsb-herdr-mod.zip";
const windows = process.platform === "win32";
const version = process.env.ZJSB_VERSION || "latest";
const releases = "https://github.com/sunwu51/zj-sidebar/releases";
const base = (process.env.ZJSB_BASE_URL || `${releases}/${version === "latest" ? "latest/download" : `download/${encodeURIComponent(version)}`}`).replace(/\/+$/, "");
const run = (file, args) => execFileSync(file, args, { stdio: "inherit" });

function download(file, dest) {
  try {
    run(windows ? "curl.exe" : "curl", ["-fsSL", "--proto-redir", "=https", "--retry", "2", "--max-time", "120",
      "-o", dest, "--", `${base}/${file}`]);
  } catch {
    throw new Error(`Could not download ${file} from ${base}. Choose a release that includes ${asset} and SHA256SUMS.`);
  }
}

function install() {
  const stage = mkdtempSync(join(tmpdir(), "zjsb-herdr-release-"));
  try {
    const sums = join(stage, "SHA256SUMS");
    const zip = join(stage, asset);
    download("SHA256SUMS", sums);
    const expected = readFileSync(sums, "utf8").match(/^([0-9a-f]{64})[\t ]+\*?zjsb-herdr-mod\.zip\r?$/im)?.[1];
    if (!expected) throw new Error(`This release does not list ${asset} in SHA256SUMS. Choose a release with the Herdr mod.`);
    download(asset, zip);
    const actual = createHash("sha256").update(readFileSync(zip)).digest("hex");
    if (actual !== expected.toLowerCase()) throw new Error(`Checksum mismatch for ${asset}. Nothing was installed; retry or pin ZJSB_VERSION.`);

    if (windows) {
      const tar = join(process.env.SystemRoot || "C:\\Windows", "System32", "tar.exe");
      run(tar, ["-xf", zip, "-C", stage]);
    } else run("unzip", ["-q", zip, "-d", stage]);
    run(process.execPath, [join(stage, "zjsb-herdr-mod", "install.mjs"), "--activate"]);
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

try {
  install();
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
}
