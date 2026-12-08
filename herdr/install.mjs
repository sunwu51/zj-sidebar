import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, realpathSync, renameSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { installSidebar } from "./sidebar-layout.mjs";

export const MOD = "zjsb-project-panel";
export const modFiles = ["data.js", "diff-data.js", "ui.js", "git-ui.js", "git-actions-ui.js", "sessions-ui.js", "main.js", "mod.json"];
export const helpers = {
  "darwin:arm64": "zjsb-helper-aarch64-apple-darwin",
  "darwin:x64": "zjsb-helper-x86_64-apple-darwin",
  "linux:arm64": "zjsb-helper-aarch64-unknown-linux-musl",
  "linux:x64": "zjsb-helper-x86_64-unknown-linux-musl",
  "win32:x64": "zjsb-helper-x86_64-pc-windows-msvc.exe",
};

export function installMod(appDir, modDir, helper) {
  const destination = join(appDir, "mods", MOD);
  mkdirSync(appDir, { recursive: true });
  const stage = mkdtempSync(join(appDir, ".zjsb-mod-"));
  try {
    const executable = join("bin", helper.endsWith(".exe") ? "zjsb-helper.exe" : "zjsb-helper");
    mkdirSync(join(stage, "bin"));
    copyFileSync(helper, join(stage, executable));
    if (process.platform !== "win32") chmodSync(join(stage, executable), 0o755);
    for (const file of modFiles) copyFileSync(join(modDir, file), join(stage, file));

    mkdirSync(join(appDir, "mods"), { recursive: true });
    if (!existsSync(destination)) renameSync(stage, destination);
    else {
      mkdirSync(join(destination, "bin"), { recursive: true });
      // Do not remove other files in an existing mod installation.
      for (const file of [executable, ...modFiles]) renameSync(join(stage, file), join(destination, file));
    }
    return destination;
  } finally {
    rmSync(stage, { recursive: true, force: true });
  }
}

function main(args) {
  const usage = "Usage: node install.mjs [--activate | --mod-only]";
  if (args.length === 1 && ["-h", "--help"].includes(args[0])) return console.log(usage);
  if (args.length > 1 || (args.length && !["--activate", "--mod-only"].includes(args[0]))) throw new Error(usage);

  const [mode] = args;
  const platform = `${process.platform}:${process.arch}`;
  const filename = helpers[platform];
  if (!filename) throw new Error(`No bundled helper for ${platform}. Run with Node.js for a supported platform and architecture.`);
  const here = fileURLToPath(new URL(".", import.meta.url));
  const helper = join(here, "helpers", filename);
  if (!existsSync(helper)) throw new Error(`Missing ${filename}. Extract the entire zjsb-herdr-mod.zip, or use herdr/install.sh to build from source.`);

  const appDir = resolve(process.env.HERDR_APP_HOME || join(process.env.XDG_CONFIG_HOME || join(homedir(), ".config"), "herdr-app"));
  const modDir = join(here, MOD);
  execFileSync("herdr-app", ["check", modDir], { stdio: "inherit", env: { ...process.env, HERDR_APP_HOME: appDir } });
  console.log(`Installed ${installMod(appDir, modDir, helper)}`);
  if (mode === "--mod-only") console.log("For a custom layout, choose 'Open Git + Sessions Split Pane' from the Herdr command palette.");
  else installSidebar(appDir, mode === "--activate");
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.code === "ENOENT" && error.path === "herdr-app"
      ? "Install Herdr App and make sure herdr-app is on PATH (open a new terminal after installing)."
      : error.message);
    process.exitCode = 1;
  }
}
