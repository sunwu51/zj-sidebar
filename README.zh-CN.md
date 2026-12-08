# zj-sidebar

[English](README.md)

一个 [zellij](https://zellij.dev) 插件，适合同时在很多项目里跑 Claude Code / Codex 的人。

可以选择 [Zellij 插件](#zellij) 或 [Herdr App 原生 Git + 会话侧栏](#herdr-app)，两者独立安装。

- **左侧竖向标签栏**，按**工作目录分组**；点击分组标题折叠/展开，点击标签切换。
- **右侧 Git + 会话面板**（点击或快捷键呼出）：
  - 上半：目录名、分支（领先/落后）、改动文件及 `+新增 -删除` 行数；在文件上按 `Enter` 会在浮层里打开**左右对比的 diff**——带语法高亮，显示整个文件，没有改动的部分折叠起来（可一次展开 50 行或全部展开），能在文件内搜索，也能用鼠标选中文字（自动复制到剪贴板）；
  - **提交**（按 `c`，或点改动行右侧的 `commit ▸`）：仿 IDEA 的提交对话框，改动文件带复选框（默认全选），可选「修改上一次提交（amend，自动填入上次的提交信息）」和「提交后 push」，提交信息可多行（`Alt+Enter` 换行）；只提交勾选的文件，新增和删除的文件也包括在内；
  - 点击分支（或按 `b`）弹出**仿 IntelliJ IDEA 的分支面板**：输入即可过滤本地/远程分支（打开时会在后台自动 fetch）；每个分支可以：checkout（远程分支会创建同名本地跟踪分支）、基于它新建分支、checkout 并 rebase、把当前分支 rebase 到它 / 把它 merge 进当前分支、push、重命名、删除；另有更新项目（pull）、push、fetch、stash/unstash，以及继续/中止正在进行的 merge、rebase；
  - 下半：该目录下的 **Claude Code 与 Codex 历史会话**（最近的在前），按 `Enter` 或点击会话打开操作菜单。**Rename** 可原地修改会话名称。选 **Attach** 时：
    - 已在某个 pane 里运行（标记 `●`）→ 直接跳过去；
    - 当前 shell 空闲 → 在当前窗口输入 `claude --resume <id>` / `codex resume <id>`；
    - 否则 → 在同目录新开一个 tab。
- **Git Log 窗口**（分支行右侧的 `log ▸`、面板里按 `l`，或在 shell 里按 `Alt+Shift+g`）：所有分支的提交树，每行有 hash、引用、提交信息、作者、时间（提交之间有连接行，泳道的线是连续的）；右侧是选中提交改动的文件和完整提交信息，在文件上按 `Enter` 查看该提交的 diff。**搜索框**（`/`）支持字段语法：`branch:master & author:frank & file:Foo.java & msg:'内容'`；直接输入纯文本则按提交信息搜索。在提交上按 `Enter`（或 `m`；终端支持时也可右键）弹出 IDEA 的常用操作：复制 hash、checkout 该版本、新建分支/标签、cherry-pick、revert、reset（soft/mixed/hard/keep）、撤销提交、修改提交信息、从此处交互式 rebase、push 到此处；在文件上按 `m`：查看 diff、与本地对比、文件历史、从该版本取回。所有会改动文件、历史或远程的操作（stash、pull、push、merge、rebase、cherry-pick、revert、reset、撤销提交、删除分支……）都会先确认；git 命令失败时（push 被拒、远程连不上……）会弹窗显示完整的错误信息，直到你关闭。
- **Zellij 0.46 起**：黄色 `!` 标记需要处理的标签页，折叠的分组也会标记被隐藏的标签页。
- 支持 **Linux、macOS、Windows**（zellij ≥ 0.45）。

![screenshot](docs/screenshot.png)

Git Log 窗口，以及用字段搜索（`author:carol & file:search.ts`）：

![git log](docs/git-log.png)

![git log search](docs/git-log-search.png)

diff 浮层（语法高亮；没有改动的部分被折叠，`[↓ 14] [↑ 14] [all]` 用来展开）：

![diff](docs/diff.png)

*（截图里是一个虚构的演示仓库。）*

## 安装

### Zellij

需要 [zellij](https://zellij.dev/documentation/installation) 0.45 或更新版本，以及 `git`。`!` 标记依赖 Zellij 0.46 的注意力跟踪和标签标记，这两项默认开启。

**Linux / macOS**

```sh
curl -fsSL https://raw.githubusercontent.com/sunwu51/zj-sidebar/main/install.sh | bash
```

**Windows（PowerShell）**

```powershell
irm https://raw.githubusercontent.com/sunwu51/zj-sidebar/main/install.ps1 | iex
```

想同时写入 pwsh 目录跟踪钩子，先下载脚本再运行 `./install.ps1 -PatchProfile`。想从源码构建：`./install.sh --from-source` / `./install.ps1 -FromSource`（需要 Rust）。

安装脚本只放三样东西，**不会修改你的 `config.kdl`**：

| 文件 | 位置 |
|---|---|
| 插件 `zj-sidebar.wasm` | `<zellij 配置目录>/plugins/` |
| 布局 `sidebar.kdl` | `<zellij 配置目录>/layouts/` |
| 辅助程序 `zjsb-helper` | `~/.local/share/zj-sidebar/`（Windows：`%LOCALAPPDATA%\zj-sidebar\`） |

然后：

```sh
zellij --layout sidebar            # 试用（新会话用 `zellij -n sidebar`）
```

设为默认，在 `config.kdl` 加一行：

```kdl
default_layout "sidebar"
```

**首次启动**：侧边栏会向 zellij 申请权限，点一下侧边栏，按 `y`。（全新的 zellij 还会弹自己的首次向导，按 `Esc`。从 0.1.x 升级后会再申请一次，用于"复制 hash"的剪贴板权限。）

#### 示例配置

[`examples/config.kdl`](examples/config.kdl) 把下面这些写在了一个文件里（默认布局、面板键 `Alt+d`、悬浮 shell 键 `Alt+j`）。它只是在 zellij 默认配置上追加，可以直接当作你的 `config.kdl`，或合并进已有的配置。

#### 可选：面板快捷键

点击左侧栏底部的 `≡ git · sessions`，或绑定快捷键（安装脚本会打印带你真实路径的这一行），写在 `keybinds { shared_except "locked" { … } }` 里：

```kdl
bind "Alt d" { MessagePlugin "file:~/.config/zellij/plugins/zj-sidebar.wasm" { name "toggle_panel"; }; }
bind "Alt g" { MessagePlugin "file:~/.config/zellij/plugins/zj-sidebar.wasm" { name "focus_panel"; }; }
bind "Alt Shift g" { MessagePlugin "file:~/.config/zellij/plugins/zj-sidebar.wasm" { name "git_log"; }; }
bind "Alt k" { MessagePlugin "file:~/.config/zellij/plugins/zj-sidebar.wasm" { name "recent_sessions"; }; }
```

`toggle_panel` 打开/关闭面板；`focus_panel` 把键盘焦点从 shell 移到面板（面板没开就先打开），再按一次回到 shell，面板保持打开；`git_log` 直接为当前 shell 所在仓库打开 Git Log 窗口。 `recent_sessions` 打开一个浮动窗口，按时间列出**所有目录**最近的 Claude Code / Codex 会话（`CX 目录名 会话名`；按 `Enter` 或点击打开菜单，**Attach** 跳到已有窗格或在新标签页恢复，**Rename** 修改会话名称；`/` 过滤）。

macOS 上 `Alt` 需要终端开启 “Option 当 Alt/Meta”（kitty：`macos_option_as_alt yes`；iTerm2：Profiles → Keys → Left Option = Esc+；Terminal.app：Use Option as Meta key；Alacritty：`option_as_alt = "Both"`）。

### Herdr App

安装 [Herdr App](https://herdr.dev/download/) 并保持运行，确保 `herdr-app`、Git 和 Node.js 18+ 在 `PATH` 上。

**macOS / Linux**（需要 `curl` 和 `unzip`）

```sh
curl -fsSL https://raw.githubusercontent.com/sunwu51/zj-sidebar/main/herdr/install-release.mjs | node --input-type=module
```

**Windows x64（原生 PowerShell）**（使用 Windows 的 `curl.exe` 和 `tar.exe`）

```powershell
irm https://raw.githubusercontent.com/sunwu51/zj-sidebar/main/herdr/install-release.mjs | node --input-type=module
```

命令会从 [GitHub Releases](https://github.com/sunwu51/zj-sidebar/releases) 下载并校验 `zjsb-herdr-mod.zip`。装好后，点击右上角 **Files / Changes** 旁边的 **Git + Sessions**。

ZIP 自带匹配的原生 helper，不需要 Rust 或 Zellij。仓库根目录的 `install.sh` / `install.ps1` **只装 Zellij 版**。Windows 命令暂不涵盖 Herdr 的 WSL 模式。没有 ZIP 的旧 Release 只包含 Zellij 版；手动解压安装和源码安装见 [Herdr 指南](herdr/README.md)。

## 使用（Zellij）

### 可选：Codex / Claude Code 会话目录跟踪

点击侧栏底部 **⚙ session tracking**，选择 **Enable Claude Code** 或 **Enable Codex**。
同一窗口也提供版本和配置状态、**Repair**、**Remove**、**Refresh status**。
安装不是必选项；只有点击 Enable / Repair / Remove 才会改动 agent 配置。

- helper 把上报 hooks 合并进当前用户的 Claude Code `settings.json` 或 Codex `hooks.json`，保留其他设置及 hooks；修改前在配置旁保存 `.zjsb-<pid>-<时间>.bak` 备份。
- 支持 `CLAUDE_CONFIG_DIR` / `CODEX_HOME`；这些路径取自 helper 运行环境（从侧栏操作时是 Zellij 的环境）。每个远程主机或独立配置目录需要分别启用。
- **Codex 安装后需要在 `/hooks` 中审阅并信任**；Claude Code 请重新加载 hooks 或重启。窗口收到上报后显示 `report received`；这表示曾收到上报，不代表所有切换路径均已验证。配置被禁用或改坏时使用 Repair；Repair 不会擅自开启用户禁用的全局 hooks。
- hooks 只记录 agent 类型、进程身份、会话 ID、有效目录及更新时间，保存在 helper 旁的 `session-tracking/`；不保存提示词或回复。上报失败不会阻止 agent 工作。

普通终端按自身工作目录归类；agent 按识别到的当前会话目录归类。切换到其他项目的会话后，该 tab 移到对应目录组；切回来则移回。退出 agent 后恢复终端目录。左侧栏约每 2 秒刷新一次；目录组按路径排序，tab 在组内按 Zellij 当前顺序排列，点击通过稳定 tab ID 定位，避免序号变化造成错位。

**未安装 hooks 时**：优先尝试 Claude Code 的本地进程会话记录，再尝试显式 `resume UUID` 的会话元数据，最后使用终端工作目录。启动参数不能反映后来的应用内切换，历史元数据也未必是恢复后实际采用的目录，因此这只是尽力识别。Codex 的部分启动路径会延后到首次提问才触发 hook；尚未上报时采用上述回退。

Claude 的 agent view / 后台会话可能由独立 daemon 托管，不在终端的子进程树内。此时 helper 会读取官方 `claude agents --json`，用终端当前显示的会话名唯一匹配存活会话，再读取它的目录。这也适用于 Git/会话面板的 Attach。关闭终端标题更新、手动覆盖 pane 标题或存在同名会话时，这条绑定可能无法确认，会保留进程识别的回退结果；不会按名称相似程度或最近修改时间猜测。Windows 的 `\\?\C:\...` 和 `C:\...`（以及 UNC 对应形式）统一为同一分组路径。

已确认的会话目录会同步给其他 tab 的侧栏实例，切换 tab 不必重新等待轮询。较旧的查询响应不会覆盖较新的目录快照。诊断各实例的缓存可运行 `zellij --session <会话名> pipe --name tracking_status -- snapshot`（只读）。

也可以在终端直接管理（将 `zjsb-helper` 替换为安装的完整路径；Windows 文件名为 `zjsb-helper.exe`）：

```text
zjsb-helper tracking status
zjsb-helper tracking install claude
zjsb-helper tracking install codex
zjsb-helper tracking repair codex
zjsb-helper tracking uninstall claude
zjsb-helper tracking uninstall codex
```

Remove 只移除本插件添加的 hook，不还原整份备份，避免覆盖安装后用户修改的设置。

| | |
|---|---|
| 左侧栏 | 点分组标题折叠；点一行切换；`+ new tab` 在当前目录新开；滚轮滚动 |
| 面板 | 文件和会话是两个独立的列表，各有自己的光标、滚动和计数（文件摘要旁是 `3/18`，SESSIONS 旁是 `5/50`）：`j`/`k`/`↑`/`↓` 只在当前列表内移动，到头就停，`Tab` 切换列表，`Enter` 或再点选中行打开（文件 → diff 浮层，会话 → Attach 或 Rename），`g`/`G` 第一个/最后一个，`r` 刷新，`c` 提交，`b` 分支面板，`l` Git Log 窗口，`f` fetch，`q`/`Esc` 关闭；在 shell 里按 `Alt+g` 跳进面板、再按一次跳回（见上面的快捷键） |
| 提交对话框 | 直接输入提交信息（`Alt+Enter` 或行尾 `\` 再按 `Enter` 换行，`Enter` 提交），`Tab` 切到文件/选项列表：`↑`/`↓` 移动，`Space`（或点击）勾选文件 / amend / push，`a` 全选/全不选；`Ctrl+U` 一键清空提交信息；`Esc` 关闭并保留草稿；git 拒绝时（如 hook 失败）对话框保持打开并显示错误 |
| 分支面板 | 直接输入过滤，`↑`/`↓` 移动，`Enter`/`→`（或点击）打开该分支的操作菜单（每项有字母快捷键，如 `c` = checkout），`Backspace` 删除过滤字符，`Esc` 清空过滤/关闭；在右侧面板里它占据面板主体区域 |
| Git Log 窗口 | `j`/`k` 移动，`Enter`/`m` = 该提交的操作菜单（第一项 `f` 显示改动文件），`l`/`Tab`/`→` 进入文件列表，在文件上 `Enter` = diff，`m` = 文件操作，`h`/`←` 返回；`c` 提交，`b` 分支面板，`/` 搜索（语法 `branch:master & author:frank & file:Foo.java & msg:'内容' & hash:ab12`，各条件同时满足；`file:` 匹配任意目录下的同名文件，`branch:` 可填分支/标签/范围；直接输入纯文本 = `msg:`；`Enter` 应用，`Esc` 清除），`a` 切换全部分支/当前分支，`y` 复制 hash/路径，`f` fetch，`r` 刷新，`q`/`Esc` 逐级返回（过滤 → 文件历史 → 分支范围）直到关闭；双击提交进入其文件列表 |
| diff 浮层 | `j`/`k` 滚动，`space`/`b` 翻页，`n`/`p`（或 `}`/`{`）跳到下/上一处 diff——标题栏显示 `diff 2/5`，并有可点击的 `[▲ prev] [▼ next]`；默认显示整个文件，打开时定位到第一处改动，`]`/`[`（或 `Tab`/`Shift+Tab`）下/上一个改动文件，`h`/`l` 横向滚动，`g`/`G` 顶部/底部，鼠标拖动选中某一侧的文字（松开即复制到剪贴板，也可按 `y`；`Esc` 取消选中；zellij 占用了鼠标，终端自带的选择在这个窗口里不起作用），`/` 在当前文件内搜索（左右两侧都搜；`Enter` 跳到下一个匹配，`n`/`N` 下/上一个，`Esc` 清除），`C` 把未改动的部分折叠起来（保留 3 行上下文），`u`/`d`/`a` 把下一处折叠块向上/向下展开 50 行/全部展开（也可点击 `[↑ 50]` `[↓ 50]` `[all]`），`E` 全部展开，`q`/`Esc` 关闭 |
| `CC`/`CX` 后的 `●` | 该会话正在当前 zellij 会话的某个 pane 中运行 |


Codex 的 Archive 使用原生归档接口，也会归档子会话，可用 `codex unarchive <id>` 恢复。Claude Code 的 Hide from sidebar 保留聊天记录，在 `~/.claude/projects/<项目>/.zjsb-hidden/<会话ID>` 保存隐藏标记，右侧面板和最近会话列表都会跳过它。删除该标记并刷新即可重新显示。

### 配置

不配置也能用。要改的话，在 `config.kdl` 里定义别名，并让布局和快捷键都改用别名（二者必须使用**相同**的位置和设置，否则 zellij 视为不同插件）：

```kdl
plugins {
    zjsb location="file:~/.config/zellij/plugins/zj-sidebar.wasm" {
        panel_width "44"            // 右侧面板列宽
        // helper "/path/to/zjsb-helper"
        // claude_cmd "claude"      // 恢复 Claude 会话用的命令
        // codex_cmd "codex"
    }
}
```

左侧栏宽度是 `layouts/sidebar.kdl` 里的 `size=32`。

## Windows 注意

PowerShell 的 `cd` 不会改变进程工作目录，而 zellij 读的正是进程工作目录。没有下面这段（放在 `$PROFILE` 末尾）时，标签会一直按 shell *启动时*的目录分组。`install.ps1 -PatchProfile` 会帮你加：

```powershell
if ($env:ZELLIJ) {
    $global:__zellijOrigPrompt = $function:prompt
    function global:prompt {
        $loc = $ExecutionContext.SessionState.Path.CurrentFileSystemLocation
        if ($loc) { [Environment]::CurrentDirectory = $loc.ProviderPath }
        & $global:__zellijOrigPrompt
    }
}
```

Linux/macOS 上的 bash/zsh/fish 不需要。

更多可选配置（主题、默认 shell、`Ctrl+X Ctrl+E` 编辑命令行、`Ctrl+Q`/`Ctrl+S` 冲突等）见 [docs/extras.md](docs/extras.md)（英文）。

## 原理

- 一个 wasm 插件，四种模式：`tabs`（侧边栏，每个 tab 一个实例，折叠状态通过插件消息同步）、`panel`（在当前 pane 旁打开），以及 `diff` 和 `log`（下面两个浮层）。
- Claude 会话读自 `~/.claude/projects/<目录>/*.jsonl`（标题取自定义/AI 标题，否则最后一条提问；时间取最后一条消息，而不是文件修改时间）。
- Codex 的会话列表在 `~/.codex/state_<n>.sqlite`，wasm 插件读不了，所以用一个小型原生程序（`helper/`）列出 `codex resume` 会显示的线程（未归档、来源为 `cli`/`vscode`）。同一个 helper 还负责 16 MiB 内存限制的 wasm 沙箱做不了的事：diff 浮层的语法高亮（见下）。
- “运行中”检测：helper 遍历每个 pane 的 shell 子进程。Claude 用 `~/.claude/sessions/<pid>.json`；Codex 用命令行里的 `codex resume <id>`（直接敲 `codex` 启动的识别不到）。
- “空闲”＝ pane 的前台进程是 shell。
- diff 浮层是同一个插件的第三种模式（`diff`），以浮动 pane 打开；它执行 `git diff HEAD -U99999999 -- <文件>`（整个文件作为上下文，默认只展开每处改动前后 3 行，其余折叠）（未跟踪文件用 `--no-index` 对比 `/dev/null`；某个提交则是 `git diff <父提交> <提交>`），把删除/新增行对齐成左右两列。代码的语法高亮由本机的 helper（`zjsb-helper highlight`，它自己用 git 读取文件改动前后两个版本）完成，用 [syntect](https://github.com/trishume/syntect) 和 [two-face](https://github.com/CosmicHorrorDev/two-face) 自带的语法（bat 的那套：Java、Kotlin、TypeScript/TSX、JavaScript、Python、Rust、Go、C/C++/C#、Swift、Ruby、PHP、Scala、Lua、SQL、shell、TOML/YAML/JSON、HTML/CSS/Vue、Markdown、Makefile、Dockerfile 等，按文件扩展名选择），颜色用终端自己的 16 色。放在插件外面做，是因为 zellij 会停掉内存超过 16 MiB 的 wasm 插件，而光是编译 TypeScript 的语法就要它的五倍。每个版本只高亮前 8000 行；任一版本超过 2 MB（或 helper 运行不了）时，浮层显示普通的 `-U3` diff，不能展开上下文，也没有颜色。
- Git Log 窗口是第四种模式（`log`）：对所有分支执行 `git log --date-order`，由插件自己排布提交树的泳道（每个提交一行）。Git 操作逐条执行 git 命令，并设置 `GIT_TERMINAL_PROMPT=0`、`GIT_EDITOR=true`，不会卡在等待输入上；checkout 被本地改动挡住时，提供 IDEA 的 *smart checkout*（stash → checkout → unstash）或强制 checkout；删除未合并的分支会先确认再 `-D`。交互式 rebase 在浮动终端 pane 中打开。

## 常见问题

- **侧边栏提示权限 / 没反应**：点它，按 `y`。
- **diff 没有颜色、不能展开，并提示 `large file: changes only`**：文件的任一版本超过 2 MB，或者找不到/运行不了 helper（见下一条）；退回到普通的 `-U3` diff。
- **diff 浮层里复制不进剪贴板，或提示 "Clipboard copy failed"**：插件通过 zellij 复制，zellij 用 OSC 52 序列请求终端写剪贴板；终端必须允许（浏览器里的终端如 xterm.js 需要自己处理这个序列）。
- **没有 Codex 会话、没有 `●`**：helper 不在插件查找的位置或没有执行权限；手动运行 `zjsb-helper codex "$PWD"` 排查，或用别名设置 `helper`。
- **macOS 上 Alt+d 没反应**：开启 Option 当 Alt，或直接点按钮。
- **Windows 上目录分组不对**：加上面的 profile 钩子。
- **zellij 升级后插件加载失败**：插件是针对 zellij 次版本（这里是 0.45）编译的，请重装匹配的版本。

## 开发

```sh
cargo build --release                      # 插件 -> target/wasm32-wasip1/release/zj-sidebar.wasm
cargo build --release --manifest-path helper/Cargo.toml --target "$(rustc -vV | sed -n 's/^host: //p')"
bash scripts/helper-smoke-test.sh helper/target/<host>/release/zjsb-helper   # Linux/macOS
rustc --test --edition 2024 src/diffparse.rs -o /tmp/dp && /tmp/dp               # diff 解析单元测试
rustc --test --edition 2024 src/gitlog.rs -o /tmp/gl && /tmp/gl                   # log/分支解析、搜索语法与提交树布局测试
cargo test --release --target "$(rustc -vV | sed -n 's/^host: //p')"      # 在本机跑全部插件单元测试
```

发布：推送 `vX.Y.Z` 标签，工作流会发布 Zellij 的 `zj-sidebar.wasm` 和 Herdr 的 `zjsb-herdr-mod.zip`。ZIP 内含同次构建的各平台 helper（Windows x64、Linux x64/arm64 静态 musl、macOS x64/arm64）；独立 helper 文件继续保留，兼容原有 Zellij 安装器。`SHA256SUMS` 覆盖两个插件文件及独立 helper。

## 许可证

MIT
