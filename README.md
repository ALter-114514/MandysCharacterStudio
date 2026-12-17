# MandyLove++ 0.1.3

**An in-game character, wardrobe-preset, and custom-model manager for the Xbox build of GTA VI 1.0.2.1, hosted through VISE-compatible runtimes such as VODKA.**

**Author and maintainer:** [Alter (@ALter-114514)](https://github.com/ALter-114514)  
**Origin:** Based on the [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod) by Sweet-Victory  
**Repository:** https://github.com/ALter-114514/MandyLovePlusPlus

> **Modification statement**  
> MandyLove++ is a heavily modified derivative of the Protagonist Swap Mod. The MandyLove++ version published in this repository—and all subsequent updates here—is modified, assembled, and maintained by **Alter (@ALter-114514)**.

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or-later-blue.svg)](LICENSE)
[![Platform: Windows x64](https://img.shields.io/badge/platform-Windows%20x64-lightgrey.svg)](#requirements)
[![Game build: 1.0.2.1](https://img.shields.io/badge/game-1.0.2.1-orange.svg)](#requirements)

---

## English

### Features

- **Selectable protagonist models:** Mandy, original Lucia, Vicki, and Bailey.
- **Six custom-model slots:** scan and save an eligible female character already present in the game world, then reuse that saved appearance without keeping the source NPC nearby.
- **Wardrobe presets:** a curated catalogue of 300 complete female outfits, including casual, party, punk, luxury, and swimwear styles.
- **Original Lucia clothing compatibility:** original Lucia wardrobe items, hairstyles, makeup, and accessories are composed over the selected character model.
- **Live model switching:** switch models and outfits from an on-screen panel without restarting the game.
- **Persistent settings:** model locks, custom slots, default outfits, and wardrobe presets are stored as stable hashes rather than process addresses.
- **Hotkey:** press `=` to open or close the panel. VODKA's `F9` performance overlay and `F10` settings menu remain untouched.
- **Input isolation:** while the panel is open, mouse movement, camera look, attacks, and movement inputs are prevented from reaching the game.

### Requirements

| Component | Requirement |
|---|---|
| OS | Windows 10 or Windows 11, x64 |
| Game | Xbox version **1.0.2.1** (`game_scarlett_master.exe`) |
| Runtime | VODKA is the primary tested host. It requires VISE's Luau and native-menu bridge. |
| Build tools | Rust stable MSVC toolchain and Visual Studio 2022 Build Tools with the C++ workload |
| Git | Git for Windows, only for cloning and updating the repository |

No game files are included. You must own and install a legitimate copy of the game.

> **Important**
> - Back up your save files and VODKA configuration before installing.
> - This mod is intended for single-player use. Online use is untested and unsupported.
> - The mod contains mature character and wardrobe options. It is intended for adults only.
> - Do not combine it with another mod that replaces the same protagonist or model records.

### Install from a GitHub release

Download the latest ZIP from [Releases](https://github.com/ALter-114514/MandyLovePlusPlus/releases), extract it, and close the game and VODKA.

From PowerShell in the extracted folder:

```powershell
powershell -ExecutionPolicy Bypass -File .\install\install-vodka.ps1 -VodkaPath "C:\Games\Vodka"
```

Replace `C:\Games\Vodka` with the folder containing `vodka.exe`.

The installer:

1. Refuses to run while `vodka.exe` or `vodka-launcher.exe` is active.
2. Backs up an existing MandyLove++ installation under `Vodka\mod-backups\`.
3. Copies `mandy-love.dll` and the optional PDB to `Vodka\mods\`.
4. Copies `mandy_live_preview.luau` to `Vodka\scripts\`.
5. Preserves existing configuration and save files.

Manual VODKA installation:

1. Copy `bin\MandyLovePlusPlus\mandy-love.dll` to `Vodka\mods\mandy-love.dll`.
2. Copy `bin\MandyLovePlusPlus\mandy-love.pdb` to `Vodka\mods\mandy-love.pdb` if you want stack traces.
3. Copy `scripts\mandy_live_preview.luau` to `Vodka\scripts\mandy_live_preview.luau`.
4. Start VODKA and launch the game normally.

The Luau companion script is required. The model, wardrobe, and custom-slot functions do not work with the DLL alone.

### Build from source

#### 1. Install the toolchain

Install:

- [Rust](https://rustup.rs/) with the MSVC toolchain.
- [Git for Windows](https://git-scm.com/download/win).
- Visual Studio Build Tools 2022 and select **Desktop development with C++**.

Then verify:

```powershell
rustup default stable-msvc
rustc --version
cargo --version
git --version
```

#### 2. Clone and test

```powershell
git clone https://github.com/ALter-114514/MandyLovePlusPlus.git
cd MandyLovePlusPlus
cargo fmt --check
cargo test --release -- --test-threads=1
```

Expected result: all unit tests pass.

#### 3. Build the release

```powershell
cargo build --release
```

Outputs:

```text
target\release\protagonist_swap.dll
target\release\protagonist_swap.pdb
```

Rename `protagonist_swap.dll` to `mandy-love.dll` when installing it into VODKA.

#### 4. Validate the Luau companion

The repository's checked-in script is already validated before release. If you edit it, use a Luau parser or the VISE/VODKA script validator before installation.

### Use

1. Start VODKA and load a save after the world has finished loading.
2. Press `=` to open the MandyLove++ panel.
3. Open the **Models** tab to select Mandy, original Lucia, Vicki, Bailey, or a saved custom slot.
   - Single-click selects a card.
   - Double-click applies the selected model or outfit.
4. Open the **Wardrobe** tab to browse the complete outfit presets.
   - Double-click an outfit to apply it.
   - Use the panel's default-outfit controls to save the current appearance and restore it later.
5. To record a custom model:
   - Choose an empty custom slot.
   - Scan nearby eligible female characters.
   - Use the next-character control to select the desired NPC.
   - Confirm the slot.
   - The saved entry stores the model key, wardrobe filing hash, and look index; it can be requested again from that data.
6. Close the panel with `=` or Escape.

### Configuration and files

The mod creates `protagonist-swap.ini` and `protagonist-swap.log` in the mod directory.

- `protagonist-swap.ini` stores persistent model, preset, and default-outfit settings.
- `mandy-npcs.ini` stores the six custom-model slots.
- `protagonist-swap.log` records diagnostics and failed retries.
- Existing save files are not modified or replaced by this repository.

Back up `protagonist-swap.ini` and `mandy-npcs.ini` before changing models or removing the mod.

### Update and uninstall

#### Update

1. Close the game completely.
2. Download the new release or pull the latest source.
3. Run `install-vodka.ps1` again, or replace only `mandy-love.dll`, `mandy-love.pdb`, and `mandy_live_preview.luau`.
4. Keep your existing `protagonist-swap.ini` and `mandy-npcs.ini`.

#### Uninstall

1. Close the game.
2. Run:

```powershell
powershell -ExecutionPolicy Bypass -File .\install\uninstall-vodka.ps1 -VodkaPath "C:\Games\Vodka"
```

The uninstaller moves the mod files into a timestamped folder under `Vodka\mod-backups\`; it does not delete configuration or saves.

Manual uninstall:

- Remove `Vodka\mods\mandy-love.dll` and `Vodka\mods\mandy-love.pdb`.
- Remove `Vodka\scripts\mandy_live_preview.luau`.
- Optionally remove `protagonist-swap.ini`, `mandy-npcs.ini`, and `protagonist-swap.log` from `Vodka\mods\`.

### Troubleshooting

- **Panel does not open:** confirm `mandy_live_preview.luau` is in `Vodka\scripts`, VISE Luau is enabled, and the log reports a successful script bridge.
- **A model or outfit does not appear immediately:** wait a few seconds for streaming resources. The mod automatically retries pending model and original-outfit requests.
- **A custom model is missing a body:** keep the game's original model archive installed and capture the slot again with a fully loaded NPC.
- **The game crashes or models flicker:** remove other mods that modify protagonist models or outfit records, then retry with a clean VODKA configuration.
- **Collecting a log:** close the game after reproducing the issue and provide `protagonist-swap.log` plus `vise.log`.

### Origin, authorship, and subsequent modifications

- **Project author and maintainer:** Alter ([@ALter-114514](https://github.com/ALter-114514)).
- **Base project:** [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod) by Sweet-Victory.
- **MandyLove++ changes:** the character panel, Mandy-focused model flow, six custom slots, wardrobe-preset catalogue, bilingual documentation, and subsequent maintenance in this repository were created or updated by Alter.
- **Future updates:** changes published in this repository are maintained by Alter unless a release note explicitly states otherwise.
- **Not affiliated with Rockstar Games, Take-Two Interactive, VISE, VODKA, LARP, or the upstream authors.**

### Third-party references and credits

These projects are sources or references, not the authors of MandyLove++:

- **Sweet-Victory / Protagonist Swap Mod** — upstream codebase and hook architecture.
- **KLVS and Z-ROX contributors** — Z-ROX wardrobe tables, item classifications, port methods, and attribution terms. Required credit: **“KLVS and Z-ROX”**; see `NOTICE-Z-ROX.md`.
- **Modmee / Modmee Character Editor** — reference and port source for cross-character clothing-composition methods.
- **VISE, VODKA, and LARP contributors** — runtime, native-call, menu, and script-bridge environment.

### License

MandyLove++ is distributed under **GPL-3.0-or-later**. See `LICENSE` and `NOTICE-Z-ROX.md`.

Upstream portions retain their original copyrights and notices. Every redistributed copy or modified version must keep the applicable GPL notices and the **“KLVS and Z-ROX”** attribution required by `NOTICE-Z-ROX.md`.

---

## 中文

**MandyLove++ 0.1.3 是一个面向 GTA VI Xbox 1.0.2.1 版本、运行于 VODKA 等 VISE 兼容运行时的游戏内角色、衣柜预设与自定义模型管理 Mod。**

**项目作者与维护者：** [Alter（@ALter-114514）](https://github.com/ALter-114514)  
**项目来源：** 基于 Sweet-Victory 的 [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod) 修改  
**仓库地址：** https://github.com/ALter-114514/MandyLovePlusPlus

> **来源与后续修改说明**  
> MandyLove++ 是在 Protagonist Swap Mod 基础上进行大量修改的衍生项目。本仓库发布的 MandyLove++ 版本及后续更新均由 **Alter（@ALter-114514）** 修改、整合与维护。

### 功能

- **可选主角模型：** Mandy、原版露西亚、Vicki、Bailey。
- **六个自定义模型槽：** 扫描并保存游戏世界中原有的女性角色，之后即使原 NPC 不在附近，也可以从已保存数据重新加载。
- **衣柜预设：** 内置 300 套女性完整服装，包含休闲、派对、朋克、豪华和泳装等风格。
- **原版露西亚衣服兼容：** 原版露西亚的衣服、发型、妆容与饰品可以合成到当前选择的角色模型上。
- **实时切换：** 通过游戏内面板切换模型和服装，无需重启游戏。
- **持久化设置：** 模型选择、自定义槽、默认服装和衣柜预设使用稳定哈希保存，不保存进程地址。
- **面板按键：** 按 `=` 打开或关闭面板。VODKA 的 `F9` 帧率显示和 `F10` 设置菜单不受影响。
- **输入隔离：** 面板打开期间，鼠标移动、镜头、攻击和移动输入不会触发游戏人物动作。

### 环境要求

| 项目 | 要求 |
|---|---|
| 系统 | Windows 10 / Windows 11 x64 |
| 游戏 | Xbox 版本 **1.0.2.1**（`game_scarlett_master.exe`） |
| 运行时 | 主要测试环境为 VODKA，需要启用 VISE 的 Luau 与原生菜单桥接 |
| 编译工具 | Rust stable MSVC 工具链，以及带 C++ 工作负载的 Visual Studio 2022 Build Tools |
| Git | Git for Windows，仅克隆和更新仓库时需要 |

本仓库不包含任何游戏本体或游戏资源，你必须拥有合法安装的游戏。

> **注意**
> - 安装前请备份存档与 VODKA 配置。
> - 本 Mod 面向单人模式；线上模式未测试，不支持。
> - Mod 包含成人向角色外观与服装选项，仅限成年人使用。
> - 不要与其他修改同一主角记录或模型记录的 Mod 同时使用。

### 使用 GitHub Release 安装

从 [Releases](https://github.com/ALter-114514/MandyLovePlusPlus/releases) 下载最新 ZIP，解压后完全关闭游戏和 VODKA。

在解压目录打开 PowerShell：

```powershell
powershell -ExecutionPolicy Bypass -File .\install\install-vodka.ps1 -VodkaPath "C:\Games\Vodka"
```

请将 `C:\Games\Vodka` 替换为实际包含 `vodka.exe` 的目录。

安装脚本会：

1. 检测 `vodka.exe` 或 `vodka-launcher.exe`；运行中时拒绝覆盖。
2. 将旧版 MandyLove++ 文件备份到 `Vodka\mod-backups\`。
3. 将 `mandy-love.dll` 与可选 PDB 复制到 `Vodka\mods\`。
4. 将 `mandy_live_preview.luau` 复制到 `Vodka\scripts\`。
5. 保留已有配置和存档。

手动安装到 VODKA：

1. 将发布包中的 `bin\MandyLovePlusPlus\mandy-love.dll` 复制到 `Vodka\mods\mandy-love.dll`。
2. 如需调用栈信息，将 `mandy-love.pdb` 复制到 `Vodka\mods\mandy-love.pdb`。
3. 将 `scripts\mandy_live_preview.luau` 复制到 `Vodka\scripts\mandy_live_preview.luau`。
4. 启动 VODKA，再正常启动游戏。

Luau 伴随脚本必须安装；只放 DLL 时，模型切换、衣柜与自定义槽功能无法完整工作。

### 从源码构建

#### 1. 安装工具链

安装：

- [Rust](https://rustup.rs/) 和 MSVC 工具链。
- [Git for Windows](https://git-scm.com/download/win)。
- Visual Studio Build Tools 2022，并勾选 **使用 C++ 的桌面开发**。

确认环境：

```powershell
rustup default stable-msvc
rustc --version
cargo --version
git --version
```

#### 2. 克隆并运行测试

```powershell
git clone https://github.com/ALter-114514/MandyLovePlusPlus.git
cd MandyLovePlusPlus
cargo fmt --check
cargo test --release -- --test-threads=1
```

所有单元测试应全部通过。

#### 3. 构建发布版

```powershell
cargo build --release
```

生成文件：

```text
target\release\protagonist_swap.dll
target\release\protagonist_swap.pdb
```

安装到 VODKA 前，将 `protagonist_swap.dll` 重命名为 `mandy-love.dll`。

#### 4. 检查 Luau 脚本

仓库中的 `scripts\mandy_live_preview.luau` 已经过发布前验证。自行修改脚本后，应使用 Luau 解析器或 VISE/VODKA 脚本校验器检查，再安装。

### 使用方法

1. 启动 VODKA，读取存档，等待世界完成加载。
2. 按 `=` 打开 MandyLove++ 面板。
3. 在**模型**页选择 Mandy、原版露西亚、Vicki、Bailey 或已保存的自定义槽。
   - 单击为选中。
   - 双击应用所选的模型或服装。
4. 在**衣柜**页浏览整套服装预设。
   - 双击服装即可应用。
   - 可使用默认服装相关按钮保存当前外观，并在之后恢复。
5. 保存自定义模型：
   - 选择一个空的自定义槽。
   - 扫描附近符合条件的女性角色。
   - 使用“下一人”控制选择目标 NPC。
   - 确认保存。
   - 该槽会保存模型键、衣柜归档哈希和 look 编号，之后可按这些数据重新请求模型。
6. 按 `=` 或 Escape 关闭面板。

### 配置与文件

Mod 会在 Mod 目录生成 `protagonist-swap.ini` 与 `protagonist-swap.log`：

- `protagonist-swap.ini`：保存模型、预设和默认服装等持久设置。
- `mandy-npcs.ini`：保存六个自定义模型槽。
- `protagonist-swap.log`：记录运行与失败重试信息。
- 本仓库不会替换或修改你的游戏存档。

切换模型或卸载 Mod 前，建议备份 `protagonist-swap.ini` 和 `mandy-npcs.ini`。

### 更新与卸载

#### 更新

1. 完全关闭游戏。
2. 下载新 Release，或拉取最新源码并重新构建。
3. 再次运行 `install-vodka.ps1`，或只替换 `mandy-love.dll`、`mandy-love.pdb` 和 `mandy_live_preview.luau`。
4. 保留现有的 `protagonist-swap.ini` 与 `mandy-npcs.ini`。

#### 卸载

关闭游戏后运行：

```powershell
powershell -ExecutionPolicy Bypass -File .\install\uninstall-vodka.ps1 -VodkaPath "C:\Games\Vodka"
```

卸载脚本会把 Mod 文件移动到 `Vodka\mod-backups\` 下带时间戳的备份目录，不会删除配置和游戏存档。

手动卸载：

- 删除 `Vodka\mods\mandy-love.dll` 和 `Vodka\mods\mandy-love.pdb`。
- 删除 `Vodka\scripts\mandy_live_preview.luau`。
- 可选删除 `Vodka\mods\` 下的 `protagonist-swap.ini`、`mandy-npcs.ini` 和 `protagonist-swap.log`。

### 故障排查

- **面板打不开：** 确认 `mandy_live_preview.luau` 位于 `Vodka\scripts`，VISE Luau 已启用，并检查日志中的脚本桥接结果。
- **模型或服装没有立刻显示：** 等待数秒让流式资源加载。Mod 会自动重试模型和原版服装请求。
- **自定义模型没有身体：** 确认游戏原版模型档案完整，并在 NPC 完整显示时重新保存槽位。
- **闪退或模型闪烁：** 先移除其他修改主角模型或服装记录的 Mod，再使用干净的 VODKA 配置测试。
- **反馈日志：** 复现问题后关闭游戏，并提供 `protagonist-swap.log` 与 `vise.log`。

### 来源、作者与后续修改

- **项目作者与维护者：** Alter（[@ALter-114514](https://github.com/ALter-114514)）。
- **基础项目：** Sweet-Victory 的 [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod)。
- **MandyLove++ 后续修改：** 角色面板、Mandy 模型流程、六个自定义槽、300 套衣柜预设、双语文档以及本仓库后续维护由 Alter 完成。
- **后续更新：** 除非 Release 说明另有声明，本仓库后续更新均由 Alter 维护。
- **与 Rockstar Games、Take-Two Interactive、VISE、VODKA、LARP 及各上游作者无隶属关系。**

### 第三方来源与参考

以下项目是代码、表格或方法的来源与参考，并非 MandyLove++ 的作者：

- **Sweet-Victory / Protagonist Swap Mod**：上游代码与 Hook 架构。
- **KLVS and Z-ROX 贡献者**：Z-ROX 服装表、物品分类、移植方法与署名要求。必须保留署名 **“KLVS and Z-ROX”**；详见 `NOTICE-Z-ROX.md`。
- **Modmee / Modmee Character Editor**：跨角色服装合成方法的参考与移植来源。
- **VISE、VODKA、LARP 贡献者**：运行时、原生调用、菜单与脚本桥接环境。

### 许可证

MandyLove++ 采用 **GPL-3.0-or-later** 发布。详见 `LICENSE` 与 `NOTICE-Z-ROX.md`。

上游代码保留原有版权与说明。任何再分发或修改版本都必须保留适用的 GPL 声明，以及 `NOTICE-Z-ROX.md` 要求的 **“KLVS and Z-ROX”** 署名。
