import { focused, hc, notify, openOverlay, panes, run, spaces } from "herdr";

const SHELL_MOD = "zjsb-floating-shell";

async function core(args) {
  const result = await hc(args);
  if (result.code !== 0) throw new Error((result.stderr || result.stdout).trim());
  return result.stdout;
}

export async function toggleFloatingShell(current) {
  try {
    if (current) {
      const result = await hc(["get", "--json", current]);
      const terminal = result.code === 0 ? JSON.parse(result.stdout) : null;
      if (terminal?.state === "live" && terminal.labels?.mod === SHELL_MOD) {
        run("terminal.kill", { terminal: current });
        return null;
      }
    }
    current = null;
    const active = focused();
    const space = spaces().find(s => s.id === active?.space) ?? spaces().find(s => s.active);
    const pane = panes().find(p => p.pane === active?.pane && p.terminal);
    const terminal = active?.terminal ?? pane?.terminal;
    const cwd = active?.cwd || pane?.cwd || space?.folder;
    if (!cwd) throw new Error("No working directory is available in this space.");
    const machine = terminal ? terminal.split("/").slice(0, -1).join("/") : space?.machine;
    const args = ["run", "--bg", "--json", "--rm", "--no-parent", "--label", `mod=${SHELL_MOD}`, "--cwd", cwd];
    if (machine) args.push("--on", machine);
    const { address } = JSON.parse(await core(args));
    if (!address) throw new Error("Herdr did not return a terminal address.");
    try {
      // Herdr gives terminal dialogs keyboard focus on open.
      openOverlay({
        kind: "dialog", modal: true, width: 0.7, height: 0.66,
        layout: { type: "column", children: [
          { type: "block", size: { px: 34 }, content: {
            mod: "zjsb-project-panel", props: { view: "floating-shell-title", address, cwd },
          } },
          { type: "block", content: { terminal: address } },
        ] },
      });
      return address;
    } catch (error) {
      run("terminal.kill", { terminal: address });
      throw error;
    }
  } catch (error) {
    notify({ title: "Floating shell", body: String(error), level: "error" });
    return current;
  }
}
