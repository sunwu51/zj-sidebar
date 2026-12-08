# Git + Sessions for Herdr App

A native Herdr App sidebar, beside **Files** and **Changes**. It does not
create a split pane. It shows the focused terminal's folder, Git branch
(including ahead/behind), changed paths, and up to 40 recent Claude Code or
Codex sessions from that folder.

## Install from a release

Install [Herdr App](https://herdr.dev/download/) (the mod was tested on 0.1.20),
Git, and Node.js 18+. Start Herdr and leave it running. Make sure `herdr-app`
is on `PATH`, then use the command for your platform:

**macOS / Linux** (with `curl` and `unzip`)

```sh
curl -fsSL https://raw.githubusercontent.com/sunwu51/zj-sidebar/main/herdr/install-release.mjs | node --input-type=module
```

**Windows x64 (native PowerShell)** (with Windows `curl.exe` and `tar.exe`)

```powershell
irm https://raw.githubusercontent.com/sunwu51/zj-sidebar/main/herdr/install-release.mjs | node --input-type=module
```

The command downloads `zjsb-herdr-mod.zip`, checks it against `SHA256SUMS`,
and activates the layout. It requires a release with the Herdr ZIP; set the
`ZJSB_VERSION` environment variable to pin a specific tag instead of `latest`.
The ZIP includes a helper for your platform, so no Rust is required.
The Windows instructions do not cover Herdr's WSL mode. The root Zellij
installers cannot install this mod.

### Manual ZIP install

Download `zjsb-herdr-mod.zip` from
[GitHub Releases](https://github.com/sunwu51/zj-sidebar/releases), extract it,
and run in the extracted `zjsb-herdr-mod` directory:

```sh
node install.mjs --activate
```

## Build and install from source

Use a checkout that includes the `herdr/` directory. On macOS or Linux, with
the prerequisites above and Rust:

```sh
bash herdr/install.sh --activate
```

To skip compilation, pass `--helper /path/to/zjsb-helper` with a helper built
from this checkout.

## Layout and first use

Both installers add a personal **Herdr + Git Sidebar**
layout (`zjsb-main`) and a copy of the bundled tab bar with a third button.
It does not edit the shipped layout or the Files and Changes mods. Omit
`--activate` to install without switching. On the first install into a
running window, `--activate` clones the stock layout with its saved options
and sizes before adding the sidebar.

Click **Git + Sessions** next to **Files** and **Changes**, or choose
**Toggle Git + Sessions Sidebar** from the command palette. Switching tabs
or focused terminal panes updates the contents without creating a split.
To keep a custom layout unmodified, use `--mod-only` and the legacy
**Open Git + Sessions Split Pane** command instead.

### Floating shell

In **Herdr + Git Sidebar**, press `Ctrl+Shift+U` (`Cmd+Shift+U` on macOS) or
choose **Toggle Floating Shell** from the command palette. This opens the
machine's default shell in the focused terminal's current directory. If no
terminal directory is available, it uses the active space's folder. Click inside
the shell to give it keyboard focus, or drag the title bar to move it. Press the
shortcut again, click **Close**, or type `exit` to end the shell and close the
window.

The installer leaves existing shortcuts intact. If the default key is taken,
use the palette or add your preferred key to `layout:zjsb-main` in `keys.json`
with the action `zjsb-sheet-tabs.toggle-floating-shell`. Remove that entry when
uninstalling the layout.

### Text size

With **Herdr + Git Sidebar** active, go to **Settings → Look → Git + Sessions
text size** and choose **Small**, **Default**, or **Large**. It applies to the
sidebar, Git Log, diff code, and Recent Sessions independently of the terminal
font size. Herdr's window Zoom still scales everything. To add this setting to
an older installation, rerun the installer without `--mod-only`; it adds
the option to the personal layout without resetting the existing choices.

Click a row under **Changes** to see the working tree against HEAD in a
native side-by-side diff. The sidebar shows each file's added and removed
lines against that same base, including staged changes and new files.
Binary files have no line count. Counts that take too long to load are
omitted without disabling the diff.

The diff opens the full file with syntax colors from the same engine as the
Zellij version. The two columns stay equally wide and
scroll vertically together. Long lines do not wrap; each side has its own
horizontal scrollbar when needed. **Prev change / Next change** (`↑`/`↓`)
jump between runs of added or removed lines. Continuing past the last
change opens the next file at its first change; going back past the first
opens the previous file at its last change. **Prev file / Next file**
(`←`/`→`) switch files directly. In the Find field, arrows keep their
normal text-editing behavior. Staged changes and new or
deleted files are included. Very large files explicitly fall back to changed
hunks to keep the window responsive.

The diff opens at the first change. **Find** (`Cmd+F` on macOS, `Ctrl+F`
elsewhere) searches **Both**, **Left**, or **Right** and jumps between
matches. Each choice keeps its query while Find is open. Drag to select
text on either side, double-click to select a word or identifier, triple-click
to select a line, or Shift-click to extend the selection. Use **Copy
selection** or `Cmd/Ctrl+C`.

Click the **current branch ▾** for Pull (fast-forward, merge, or rebase),
Fetch, Push, Stash/Apply stash, and local branch actions. Pull and Push
require a configured upstream. In **Switch branch**, use **Remote** to
search fetched branches and check one out as a same-name local tracking
branch. An existing matching tracking branch is switched to without
resetting or fast-forwarding it; a different same-name local branch is left
alone. Run **Fetch** first if the remote branch is not listed.
**Commit…** opens a checklist and a
multiline message field. It commits the working-tree versions of the
checked files only; other staged files stay staged. It does not push.

Click **Git Log** to open a dialog over the current tab, with colored lanes
and a searchable branch dropdown. Choose all branches, the current branch, a local branch, or a
remote-tracking branch. The search looks through the chosen history, not
just the commits already on screen. Plain text searches commit messages;
combine fields with `&`, e.g.
`author:Lin & file:widget.ts & msg:'fix A&B'`. The `branch:` and `hash:`
fields also accept a branch name and a commit hash prefix, respectively.
Select a commit to see its changed files and click a file for the diff
against the first parent. Close the diff to return to the same Git Log
selection and filters. Close Git Log to return to the terminal.
Right-click a commit for **Compare with Local**, **Reset Current Branch to
Here**, Checkout Revision, New Branch, New Tag, Cherry-Pick, Revert, or copy
actions. Commit-level comparison lists tracked differences from that
snapshot to the current working tree; click a file to open its diff.
Reset defaults to **Mixed** (keep working files, reset the index). **Hard**
requires typing the target SHA prefix. Git writes require explicit
confirmation and are refused if the branch or HEAD changed after the
dialog loaded. Finish or abort an in-progress Git operation in the terminal.
Right-click a changed file to copy its path, open its file history, or
compare just its version at the commit with the working tree.

Click an **Agent sessions** entry to choose **Attach** or **Rename**.
**Attach** resumes it in a new tab in its original directory. If a
terminal that Herdr launched with that exact resume command is already open,
the click focuses it instead. Agent launches typed into an existing shell
aren't identified by their thread ID in this version.

**Recent** opens the newest 100 sessions across projects on the focused
machine. Search by title, project path or agent, select a row, and choose
**Attach** or **Rename**. Selecting a row alone does not launch the agent.
Rename uses the helper's native session metadata
path, without sending an agent message.

The list is drawn by Herdr's native GPUI views. Git and history are read in
separate background tasks, with cached results per folder. While the sidebar
is shown and the window is active, Git refreshes after about 6 seconds and history
after 20 seconds; slow commands lengthen that interval. Click **Refresh** to
read both immediately.

Browsing Git Log and diffs does not write to Git. In a remote space, Git
runs on that machine. Git views, Git actions and session history require a current `zjsb-helper` on its PATH
(or an absolute executable path passed as the view's `props.helper`).
Set `props.codex` or `props.claude` to use a custom agent executable.

Both integrations use the same helper source in `helper/`. This checkout
combines the Git views with the helper commands from zj-sidebar v0.7.2
(`0533b38`), including running-session discovery, tracking, archive, and
encoded rename. Both historical `rename` argument orders are accepted.
Herdr's UI does not yet expose tracking setup or session archive.

The Herdr installer installs a private copy and does not replace the helper
shipped with your installed Zellij release or change any agent hooks.
Tracking is opt-in; its runtime records live in `session-tracking/` beside
the helper executable, so separate installed copies do not share those records.

To go back to the shipped layout, run `herdr-app do layout.switch --name main`.
To uninstall, switch back first and close any Git dialogs or legacy mod panes,
and remove `layouts/zjsb-main.json`, `mods/zjsb-sheet-tabs` and
`mods/zjsb-project-panel` from your Herdr App folder.
