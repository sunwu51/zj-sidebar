// Assemble the Herdr release from the same native binaries used by Zellij.
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, renameSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { helpers, MOD, modFiles } from "../herdr/install.mjs";

const dist = resolve(process.argv[2] ?? "dist");
const repo = fileURLToPath(new URL("../", import.meta.url));
const name = "zjsb-herdr-mod";
const asset = name + ".zip";
const stage = mkdtempSync(join(dist, ".herdr-package-"));
try {
  const bundle = join(stage, name);
  mkdirSync(join(bundle, MOD), { recursive: true });
  mkdirSync(join(bundle, "helpers"));
  for (const file of ["README.md", "install.mjs", "sidebar-layout.mjs", "floating-shell.js", "project.svg", ...modFiles.map(f => join(MOD, f))]) {
    copyFileSync(join(repo, "herdr", file), join(bundle, file));
  }
  copyFileSync(join(repo, "LICENSE"), join(bundle, "LICENSE"));
  for (const file of Object.values(helpers)) copyFileSync(join(dist, file), join(bundle, "helpers", file));
  execFileSync("zip", ["-q", "-r", asset, name], { cwd: stage, stdio: "inherit" });
  renameSync(join(stage, asset), join(dist, asset));
  console.log(`Packaged ${join(dist, asset)}`);
} finally {
  rmSync(stage, { recursive: true, force: true });
}
