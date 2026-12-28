# Mandy's Character Studio

*Formerly MandyLove++ — runtime filenames remain unchanged so existing installs and configuration continue to work.*

**GTA VI Xbox 1.0.2.1 · VODKA / VISE · Character model, wardrobe and saved-NPC appearance manager by Alter**

[**Download v0.1.63**](https://github.com/ALter-114514/MandysCharacterStudio/releases/download/v0.1.63/MandysCharacterStudio-v0.1.63.zip) · [Release notes](https://github.com/ALter-114514/MandysCharacterStudio/releases/tag/v0.1.63) · [中文快速开始](#中文) · [Issues](https://github.com/ALter-114514/MandysCharacterStudio/issues)

<a href="assets/media/cover.jpg">
  <img src="assets/media/cover.jpg" alt="Mandy's Character Studio cover" width="100%">
</a>

### Live demo / 实机演示

![Live character and outfit switching demo](assets/media/demo.gif)

### Feature gallery / 功能截图

| Character & outfit switching | Custom NPC slots |
| --- | --- |
| ![Model switching panel](assets/media/05-model-switch-panel.jpg) | ![Custom NPC slot panel](assets/media/08-custom-slot-panel.jpg) |

| Outfit presets | Original wardrobe & appearance support |
| --- | --- |
| ![Mod outfit catalogue](assets/media/03-mod-outfit-catalog.jpg) | ![Hair customization](assets/media/10-hair-customization.jpg) |

[Open the full screenshot index](assets/media/screenshots-overview.jpg) · [Media guide and source timecodes](assets/media/README.md)

## Quick start / 快速开始

**English**

1. Close the game and VODKA completely.
2. Download and extract `MandysCharacterStudio-v0.1.63.zip`.
3. Run `install\Install-Mandy.bat` and select the folder containing `vodka.exe`.
4. Start VODKA and launch the game normally. Press `=` to open the panel.

**简体中文**

1. 完全关闭游戏和 VODKA。
2. 下载并解压 `MandysCharacterStudio-v0.1.63.zip`。
3. 双击 `install\Install-Mandy.bat`，选择包含 `vodka.exe` 的 VODKA 目录。
4. 正常启动 VODKA 和游戏，按 `=` 打开面板。

> **Compatibility / 兼容性：** GTA VI Xbox build **1.0.2.1**, VODKA with VISE Luau and native-menu bridge. Back up your saves and VODKA configuration before updating.

> **SHA-256:** Published with the [v0.1.63 release](https://github.com/ALter-114514/MandysCharacterStudio/releases/tag/v0.1.63).

### Why use it / 主要功能

- Switch the playable protagonist between **Mandy, original Lucia, Vicki and Bailey**, with **30 custom-model slots**.
- Browse **300 complete outfit presets**, mix clothing components from them, and save up to **9 player outfit presets** without restarting the game.
- Use original Lucia clothing, hairstyles, make-up, nails, eyewear and accessories with compatible replacement models.
- One-click installer with backups, bilingual **English / 简体中文** interface, character profiles, and no backpack or carried-item hooks.

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or-later-blue.svg)](LICENSE)
[![Platform: Windows x64](https://img.shields.io/badge/platform-Windows%20x64-lightgrey.svg)](#requirements)
[![Game build: 1.0.2.1](https://img.shields.io/badge/game-1.0.2.1-orange.svg)](#requirements)

---

## English

### At a glance

| | |
|---|---|
| **Game build** | GTA VI Xbox build **1.0.2.1** only |
| **Runtime** | VODKA with VISE Luau and native-menu bridge |
| **Panel** | Press `=`; English / Simplified Chinese |
| **Current version** | v0.1.63 |
| **Published release** | v0.1.63 |

### Features

- **Selectable protagonist models:** Mandy, original Lucia, Vicki, and Bailey.
- **30 custom-model slots:** scan and save an eligible female character already present in the game world. Existing saved slots are kept.
- **Wardrobe presets:** a catalogue of 300 complete outfit records, with casual, party, punk, luxury, and swimwear styles.
- **Component Mix & Match:** choose whole outfit, top, outerwear, bottom, one-piece, shoes, or socks, then mix a single component onto the current outfit. Missing components are labelled before anything changes; hairstyle, make-up, model identity, and unrelated layers stay intact.
- **Original Lucia wardrobe support:** clothing, hairstyles, makeup, and accessories can be applied to replacement models; compatibility varies by item and model.
- **Original-outfit priority:** every world/save load starts with the game's original clothing. A panel preset appears only after an explicit Apply, and live model switches preserve the current session's original garments.
- **Live model switching:** switch models and outfits from an on-screen panel without restarting the game.
- **Bidirectional clothing toggle:** the **切换衣服** button swaps between the selected model's native clothes and the player's currently worn clothes without changing the saved player outfit or the model's hair, make-up, and accessories.
- **Character profiles and sharing:** five independent built-in profile slots, `.mcsprofile` import/export, offline `MCS1.` share codes, and local configuration backup/restore.
- **Persistent settings:** model locks, custom slots, fallback outfits, wardrobe presets, favorites, recent history, and profiles are stored as stable hashes rather than process addresses.
- **Hotkey:** press `=` to open or close the panel. VODKA's `F9` performance overlay and `F10` settings menu remain untouched.
- **Panel input isolation:** the mod blocks game input while the panel is open; behavior depends on the host runtime and should be reported if it fails.
- **No backpack/carried-item logic:** Mandy's Character Studio does not track, preserve, re-attach, or compose game-owned backpack, strap, parachute, or mission-prop layers; those remain entirely under the original game logic.

### What's new in v0.1.63

- **Independent original-look memory:** Mandy, original Lucia, Vicki, Bailey, and all 30 custom slots now save separate original-game clothing, hairstyles, make-up, nails, tattoos, and removable accessories.
- **Save before switching, restore after switching:** a model switch first records the current look under the model being left, then restores only the target model's own remembered original look. A model used for the first time starts with its native outfit instead of inheriting another model's appearance.
- **Complete player-look recovery:** the protected player look now includes clothing plus portable appearance layers. On load, the mod recovers the player's remaining layers from the serialized save look while removing the selected model's native garments.
- **Unclassified garment preservation:** original garments that are missing from the static clothing tables are retained and rebuilt through the full composer instead of being discarded.
- **Custom-slot cleanup:** overwriting or deleting a custom character slot also removes any original-look memory left by the previous occupant.

### v0.1.61 highlights

- **Component Mix & Match:** the new **Mix & Match** page isolates one garment slot at a time, reuses the validated fast-loading composition pipeline, and lets the finished combination be saved from **My Outfits**.
- **Availability-safe previews:** each curated card reports whether it contains the active part; missing parts cannot be applied by double-click or by the Apply button.
- **One-piece conflict handling:** switching between a dress/jumpsuit and separate tops or bottoms removes only the conflicting upper/lower layers while keeping independent outerwear, shoes, and socks.
- **Fixed Mandy and Vicki compatibility:** both built-in models now use the same live-composed playable-ped path as custom slots. Native Lucia outfits, accessories, eyewear, salon hairstyles, event dialogue, voice, lip-sync, and option responses stay compatible without borrowing an NPC model record.
- **Character profiles and recovery:** adds Mandy, Lucia, Vicki, Bailey, and current-custom profiles; `.mcsprofile` import/export and `MCS1.` share codes; outfit favorites and recent history; protected original-save clothing; one-click Full Restore; local diagnostics export; and configuration backup/restore.
- **Panel and stability fixes:** removes the scene-safety gate, improves single-click/double-click and wheel paging behavior, extends delayed native Apply confirmation for wardrobe and salon actions, and keeps pending clothing retries alive through transient player-owner changes.

### v0.1.60 highlights

- **Safe multi-record complete-model switching:** Mandy, Vicki, Bailey, and custom complete-body models can be switched live in one session without restoring a still-live borrowed record or crashing the game.
- **Fast, validated clothing toggles:** native outfit validation ignores the composer's persistent shared base layer, eliminating the false mismatch that previously made valid outfit switches retry indefinitely.
- **Pre-composed toggle targets:** while the wardrobe panel is open, the exact next clothing-toggle target is prepared in the background so the first click applies faster.
- **Normalized garment-set checks:** native looks, saved-outfit caches, and both toggle directions use the same validated garment comparison.
- **Release documentation:** added the 20-second demo GIF, two 16:9 covers, a GitHub social preview, and 14 categorized screenshots.

### Known compatibility limits

- English outfit descriptions are translated where known; character names and some source labels remain unchanged.
- Cross-model original hair, nails, cosmetics, accessories, and some clothing records are not guaranteed to work identically on every model. The game build and selected model affect results.
- The target is the Xbox game build running on Windows through VODKA/VISE; this is not an install for an Xbox console or a general-purpose PC build. Online use is untested.
- Compatibility varies by model and item; use the release notes and report reproducible failures with the runtime log.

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

Download [**MandysCharacterStudio-v0.1.63.zip**](https://github.com/ALter-114514/MandysCharacterStudio/releases/download/v0.1.63/MandysCharacterStudio-v0.1.63.zip). It contains the tested DLL, debug symbols, both required Luau companion scripts, bilingual documentation, installer, and release media. To build from source instead, follow the steps below.

After extracting the package, close the game and VODKA, then double-click `install\Install-Mandy.bat`. Choose the VODKA folder—the one containing `vodka.exe`—in the folder picker. No command-line path needs to be copied or edited.

The installer refuses to overwrite files while VODKA or the game is active, backs up existing runtime files under `Vodka\mod-backups\`, verifies the copied DLL, and preserves configuration and saves.

For command-line or automated installs, the PowerShell entry point remains available:

```powershell
powershell -ExecutionPolicy Bypass -File .\install\install-vodka.ps1 -VodkaPath "C:\Games\Vodka"
```

Replace `C:\Games\Vodka` with the folder containing `vodka.exe`.

Manual VODKA installation:

1. Copy `bin\MandyLovePlusPlus\mandy-love.dll` to `Vodka\mods\mandy-love.dll`.
2. Copy `bin\MandyLovePlusPlus\mandy-love.pdb` to `Vodka\mods\mandy-love.pdb` if you want stack traces.
3. Copy `scripts\mandy_live_preview.luau` to `Vodka\scripts\mandy_live_preview.luau`.
4. Copy `scripts\protagonist_voice.luau` to `Vodka\scripts\protagonist_voice.luau`.
5. Start VODKA and launch the game normally.

Both Luau companion scripts are required. The model, wardrobe, custom-slot, and event-dialogue functions do not work correctly with the DLL alone.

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
git clone https://github.com/ALter-114514/MandysCharacterStudio.git
cd MandysCharacterStudio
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
2. Press `=` to open the Mandy's Character Studio panel.
3. Open the **Models** tab to select Mandy, original Lucia, Vicki, Bailey, or a saved custom slot.
   - Single-click selects a card.
   - Double-click the card or click **应用所选模型** (Apply selected model).
4. Open **Wardrobe** to browse complete outfit presets. Use the wheel or page buttons in Wardrobe and Models.
   - Single-click selects; double-click the same card or click **穿戴所选** to apply. Navigation never applies a card.
   - **切换衣服** swaps between the current model's own clothes and the player's original game outfit in the current session. If a panel preset is showing, it restores the captured original outfit first.
   - **我的套装** opens nine separate player outfit slots. Select a slot and click **保存当前穿搭**; saving does not change the equipped outfit. Saving to a filled slot replaces only that slot.
5. Open **Mix & Match** to combine curated garments by component.
   - Choose **Whole Outfit**, **Top**, **Outerwear**, **Bottom**, **One-piece**, **Shoes**, or **Socks**.
   - Cards marked **Missing part** do not contain the selected slot and cannot be applied.
   - Single-click selects a card; double-click or **Apply Part** changes only that component. Previously mixed parts remain until changed again.
   - Open **My Outfits** and click **Save Current Outfit** to preserve the final mix as a player preset.
6. To record a custom model:
   - Choose an empty custom slot.
   - Scan nearby eligible female characters.
   - Use the next-character control to select the desired NPC.
   - Confirm the slot.
   - The saved entry stores the model key, wardrobe filing hash, and look index; it can be requested again from that data.
7. Close the panel with `=` or Escape.

### Configuration and files

The mod keeps its runtime data under `Vodka\mods\`.

- `protagonist-swap.ini` stores persistent model, outfit, preset, favorite, recent-history, and protected-original-clothing state.
- `mandy-npcs.ini` stores up to 30 custom-model slots and their stable resource hashes.
- `mandy-model-cache.ini` is a rebuildable cache for verified model looks; the installer backs it up during updates.
- `character-profiles\` stores saved `.mcsprofile` files; exported share files go under `character-profiles\exports\`.
- `settings-backups\` stores configuration snapshots created by the panel's backup action.
- `protagonist-swap.log` records diagnostics and failed retries.
- Existing save files are not modified or replaced by this repository.

Back up `protagonist-swap.ini`, `mandy-npcs.ini`, and `character-profiles\` before changing models or removing the mod. Do not copy game saves into profile files or share codes.

### Update and uninstall

#### Update

1. Close the game completely.
2. Download the new release or pull the latest source.
3. Run `install-vodka.ps1` again, or replace `mandy-love.dll`, `mandy-love.pdb`, `mandy_live_preview.luau`, and `protagonist_voice.luau` with the files from the new package.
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
- Remove `Vodka\scripts\protagonist_voice.luau`.
- Optionally remove `protagonist-swap.ini`, `mandy-npcs.ini`, and `protagonist-swap.log` from `Vodka\mods\`.

### Troubleshooting

- **Panel does not open:** confirm `mandy_live_preview.luau` and `protagonist_voice.luau` are in `Vodka\scripts`, VISE Luau is enabled, and the log reports a successful script bridge.
- **World-event dialogue or voice is missing:** verify that `protagonist_voice.luau` is installed, then reproduce once and attach both `protagonist-swap.log` and `vise.log`.
- **A model or outfit does not appear immediately:** wait a few seconds for streaming resources. The mod automatically retries pending model and original-outfit requests.
- **A hairstyle, nail style, accessory, or original outfit does not apply:** compatibility can vary by model and item. Reproduce it once, then attach `protagonist-swap.log` to an issue rather than assuming every record is supported.
- **A custom model is missing a body:** keep the game's original model archive installed and capture the slot again with a fully loaded NPC.
- **The game crashes or models flicker:** remove other mods that modify protagonist models or outfit records, then retry with a clean VODKA configuration.
- **Collecting a log:** close the game after reproducing the issue and provide `protagonist-swap.log` plus `vise.log`. Include the game build, VODKA/VISE version, selected model, and the exact action that failed.

### Origin, authorship, and subsequent modifications

- **Project author and maintainer:** Alter ([@ALter-114514](https://github.com/ALter-114514)).
- **Base project:** [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod) by Sweet-Victory.
- **Mandy's Character Studio changes:** the character panel, Mandy-focused model flow, custom slots, wardrobe-preset catalogue, bilingual documentation, and subsequent maintenance in this repository were created or updated by Alter.
- **Future updates:** changes published in this repository are maintained by Alter unless a release note explicitly states otherwise.
- **Not affiliated with Rockstar Games, Take-Two Interactive, VISE, VODKA, LARP, or the upstream authors.**

### Third-party references and credits

These projects are sources or references, not the authors of Mandy's Character Studio:

- **Sweet-Victory / Protagonist Swap Mod** — upstream codebase and hook architecture.
- **KLVS and Z-ROX contributors** — Z-ROX wardrobe tables, item classifications, port methods, and attribution terms. Required credit: **“KLVS and Z-ROX”**; see `NOTICE-Z-ROX.md`.
- **Modmee / Modmee Character Editor** — reference and port source for cross-character clothing-composition methods.
- **VISE, VODKA, and LARP contributors** — runtime, native-call, menu, and script-bridge environment.

### License

Mandy's Character Studio is distributed under **GPL-3.0-or-later**. See `LICENSE` and `NOTICE-Z-ROX.md`.

Upstream portions retain their original copyrights and notices. Every redistributed copy or modified version must keep the applicable GPL notices and the **“KLVS and Z-ROX”** attribution required by `NOTICE-Z-ROX.md`.

---

## 中文

**当前版本：v0.1.63 · 公开发布版：v0.1.63**

Mandy's Character Studio 是用于 **GTA VI Xbox 版 1.0.2.1**、通过 **VODKA 等兼容 VISE 的运行时**加载的游戏内主角、服装和自定义 NPC 外观管理 Mod。

[发布包](https://github.com/ALter-114514/MandysCharacterStudio/releases) · [问题反馈](https://github.com/ALter-114514/MandysCharacterStudio/issues) · [源码仓库](https://github.com/ALter-114514/MandysCharacterStudio)

**作者与维护者：** [Alter（@ALter-114514）](https://github.com/ALter-114514) · **项目来源：** 基于 Sweet-Victory 的 [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod) 修改

> **发布版：** **v0.1.63** 发布包包含已测试 DLL、调试符号、两个必需的 Luau 配套脚本、双语文档、Windows 安装器和发布素材。

> **语言：** 文档与游戏内面板均支持英文和简体中文。点击面板左侧的语言按钮即可切换，选择会保存。

### 功能概览

| | |
|---|---|
| **游戏版本** | 仅 GTA VI Xbox 版 **1.0.2.1** |
| **运行时** | VODKA + VISE Luau 与原生菜单桥接 |
| **面板** | 按 `=` 打开；支持英文 / 简体中文 |
| **当前版本** | v0.1.63 |
| **公开发布版** | v0.1.63 |

### 功能

- **可选主角模型：** Mandy、原版露西亚、Vicki、Bailey。
- **30 个自定义模型槽：** 扫描并保存游戏世界中原有的女性角色，保留原来已保存的槽位。
- **服装预设：** 300 条完整套装记录，包含休闲、派对、朋克、豪华和泳装等风格。
- **服装组件混搭：** 可按整套、上衣、外套、下装、连体装、鞋子、袜子单独替换，把不同服装的部位组合到当前穿搭上。面板会先标记缺少该部件的服装，模型身份、发型、妆容和其他未选部位保持不变。
- **原版露西亚衣柜支持：** 可将原版服装、发型、妆容和饰品应用到替换模型；兼容性会因服装记录和模型不同而变化。
- **原版服装优先：** 每次进入世界或读档都以游戏当前原版服装为准；面板预设只有主动点击应用后才显示，实时切换模型时会保留当前会话的原版服装。
- **实时切换：** 通过游戏内面板切换模型和服装，无需重启游戏。
- **双向切换衣服：** “切换衣服”按钮会在当前模型自带衣服与玩家当前衣服之间互换，不覆盖玩家已保存的服装，也不改动模型的发型、妆容与饰品。
- **角色档案与分享：** 5 个独立角色档案槽、`.mcsprofile` 导入/导出、离线 `MCS1.` 分享码，以及本地配置备份/恢复。
- **持久化设置：** 模型选择、自定义槽、备用服装、衣柜预设、收藏、最近使用与角色档案均使用稳定哈希保存，不保存进程地址。
- **面板按键：** 按 `=` 打开或关闭面板。VODKA 的 `F9` 帧率显示和 `F10` 设置菜单不受影响。
- **面板输入隔离：** 面板打开时 Mod 会阻止游戏输入；效果取决于运行时，如失效请反馈。
- **不处理背包/携带物：** Mandy's Character Studio 不跟踪、不保存、不重新附加也不合成游戏自带的背包、背带、降落伞或任务道具外观层，这些内容完全交回游戏原逻辑处理。

### v0.1.63 更新内容

- **每个角色独立保存原版外观：** Mandy、原版露西亚、Vicki、Bailey 和 30 个自定义槽现在分别保存各自的原版衣服、发型、妆容、指甲、纹身和可拆卸饰品。
- **切换前保存，切换后恢复：** 切换模型时先保存离开角色的当前外观，再只恢复目标角色自己的原版外观记忆。首次使用的模型会从自身原版服装开始，不再继承上一个模型的外观。
- **完整恢复玩家外观：** 保护记录现在同时包含原版衣服与可移植外观层。读档时会从游戏序列化外观中恢复玩家保留的层，并剔除当前模型自带的服装。
- **保留未分类原版服装：** 静态服装表未收录的原版衣服也会保留，并通过完整合成流程重新应用，不再被丢弃。
- **自定义槽清理：** 覆盖或删除自定义角色槽时，会同时清除上一个角色在该槽留下的原版外观记录。

### v0.1.61 更新内容

- **服装组件混搭：** 新增“组件混搭”分页，每次只替换选定部位，复用现有的快速合成、缓存校验、自动重试和进度提示；混搭结果可在“我的套装”中保存。
- **部件可用性校验：** 每张服装卡片都会按解析后的真实部件显示状态；缺少当前部件的服装会标记“缺部件”，双击和“穿戴部件”按钮都不会提交错误请求。
- **连体装冲突处理：** 连体装与上衣/下装互斥切换时，只移除冲突的上半身或下半身层，保留独立外套、鞋子和袜子。
- **固定 Mandy 与 Vicki 兼容修复：** 两者现在都与自定义槽一样，通过实时的主角模型合成路径加载，不再借用 NPC 模型记录；原版露西亚衣服、饰品、眼镜、理发店发型，以及世界事件的对话、语音、口型和选项响应均可正常兼容。
- **角色档案与恢复：** 新增 Mandy、露西亚、Vicki、Bailey 和当前自定义模型档案；支持 `.mcsprofile` 导入/导出、`MCS1.` 分享码、服装收藏与最近使用、原版存档服装保护、一键完整恢复、诊断日志导出，以及配置备份/恢复。
- **面板与稳定性：** 删除场景安全门禁，优化单击选中/双击应用与滚轮翻页，延长衣柜和理发店原生应用确认窗口，并在主角归属短暂变化时保留待处理的服装请求。

### v0.1.60 更新内容

- **安全的多记录完整模型热切换：** Mandy、Vicki、Bailey 与自定义完整身体模型可以在同一游戏会话中实时切换，不再恢复仍在使用的借出模型记录，也不会因此闪退。
- **快速且经过校验的换装切换：** 原生服装校验会忽略合成器常驻的共享基础层，修复合法换装被误判为缺失并无限重试的问题。
- **后台预热切换目标：** 打开衣柜面板后，Mod 会在后台预先准备下一次“切换衣服”的精确目标，减少首次点击的等待时间。
- **统一服装集合校验：** 原生外观缓存、保存服装缓存与双向切换统一采用归一化服装集合比较。
- **发布素材：** 新增 20 秒演示 GIF、两张 16:9 封面、GitHub 社交预览图与 14 张分类截图。

### 已知兼容性限制

- 英文界面会翻译已知服装描述；角色名和部分来源标签保留原名。
- 跨模型的原版发型、指甲、妆容、饰品和部分服装记录不保证在所有模型上表现一致，效果取决于游戏版本与当前模型。
- 本项目是在 Windows 上通过 VODKA/VISE 运行的 Xbox 游戏版本；不是安装到 Xbox 主机的 Mod，也不是通用 PC 版。线上模式未经测试。
- 兼容性会因模型和具体资源不同而变化；如遇到可复现问题，请附运行时日志反馈。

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

请下载 [**MandysCharacterStudio-v0.1.63.zip**](https://github.com/ALter-114514/MandysCharacterStudio/releases/download/v0.1.63/MandysCharacterStudio-v0.1.63.zip)。压缩包包含已测试 DLL、调试符号、两个必需的 Luau 配套脚本、双语文档、安装器和发布素材。也可以按下文自行从源码构建。

解压安装包后，先完全关闭游戏与 VODKA，再双击 `install\Install-Mandy.bat`。在弹出的目录选择器中选取包含 `vodka.exe` 的 VODKA 文件夹；不必复制或手动输入路径。

安装器会在 VODKA 或游戏仍运行时拒绝覆盖；将旧运行文件备份到 `Vodka\mod-backups\`；复制文件并验证 DLL；保留已有配置与存档。

命令行或自动化安装仍可使用原 PowerShell 入口：

```powershell
powershell -ExecutionPolicy Bypass -File .\install\install-vodka.ps1 -VodkaPath "C:\Games\Vodka"
```

请将 `C:\Games\Vodka` 替换为实际包含 `vodka.exe` 的目录。

手动安装到 VODKA：

1. 将发布包中的 `bin\MandyLovePlusPlus\mandy-love.dll` 复制到 `Vodka\mods\mandy-love.dll`。
2. 如需调用栈信息，将 `mandy-love.pdb` 复制到 `Vodka\mods\mandy-love.pdb`。
3. 将 `scripts\mandy_live_preview.luau` 复制到 `Vodka\scripts\mandy_live_preview.luau`。
4. 将 `scripts\protagonist_voice.luau` 复制到 `Vodka\scripts\protagonist_voice.luau`。
5. 启动 VODKA，再正常启动游戏。

两个 Luau 伴随脚本都必须安装；只放 DLL 时，模型切换、衣柜、自定义槽或事件对话无法完整工作。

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
git clone https://github.com/ALter-114514/MandysCharacterStudio.git
cd MandysCharacterStudio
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
2. 按 `=` 打开 Mandy's Character Studio 面板。
3. 在**模型**页选择 Mandy、原版露西亚、Vicki、Bailey 或已保存的自定义槽。
   - 单击为选中。
   - 双击模型卡片，或点击 **应用所选模型**。
4. 在**整套服装**页浏览预设；服装页与人物模型页都可用滚轮或按钮翻页。
   - 单击选中，双击同一卡片或点击「穿戴所选」才应用；翻页不会应用服装。
   - 「切换衣服」在模型自带衣服和玩家当前会话的原版穿搭之间互换。身上是面板预设时，优先切回之前保留的原版穿搭。
   - 「我的套装」有 9 个独立槽位。选槽后点「保存当前穿搭」不会改变身上的衣服；保存到已有套装的槽位只覆盖该槽。
5. 打开「组件混搭」按部件组合服装：
   - 先选择「整套」「上衣」「外套」「下装」「连体装」「鞋子」或「袜子」。
   - 标记「缺部件」的服装不包含当前部位，无法应用。
   - 单击选中，双击或点击「穿戴部件」只替换该部位；已混搭的其他部位会继续保留。
   - 点击「我的套装」→「保存当前穿搭」，可把最终混搭保存成玩家预设。
6. 保存自定义模型：
   - 选择一个空的自定义槽。
   - 扫描附近符合条件的女性角色。
   - 使用“下一人”控制选择目标 NPC。
   - 确认保存。
   - 该槽会保存模型键、衣柜归档哈希和 look 编号，之后可按这些数据重新请求模型。
7. 按 `=` 或 Escape 关闭面板。

### 配置与文件

Mod 的运行数据保存在 `Vodka\mods\`：

- `protagonist-swap.ini`：保存模型、服装预设、收藏、最近使用记录和原版服装保护状态等持久设置。
- `mandy-npcs.ini`：保存最多 30 个自定义模型槽及其稳定资源哈希。
- `mandy-model-cache.ini`：可重新生成的模型外观校验缓存；安装器更新时会自动备份。
- `character-profiles\`：保存 `.mcsprofile` 角色档案；导出的分享文件位于其 `exports\` 子目录。
- `settings-backups\`：保存面板中手动导出的配置快照。
- `protagonist-swap.log`：记录运行与失败重试信息。
- 本仓库不会替换或修改你的游戏存档。

切换模型或卸载 Mod 前，建议备份 `protagonist-swap.ini`、`mandy-npcs.ini` 和 `character-profiles\`。角色档案与分享码不会包含游戏存档。

### 更新与卸载

#### 更新

1. 完全关闭游戏。
2. 下载新 Release，或拉取最新源码并重新构建。
3. 再次运行 `install-vodka.ps1`，或使用新版文件替换 `mandy-love.dll`、`mandy-love.pdb`、`mandy_live_preview.luau` 和 `protagonist_voice.luau`。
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
- 删除 `Vodka\scripts\protagonist_voice.luau`。
- 可选删除 `Vodka\mods\` 下的 `protagonist-swap.ini`、`mandy-npcs.ini` 和 `protagonist-swap.log`。

### 故障排查

- **面板打不开：** 确认 `mandy_live_preview.luau` 与 `protagonist_voice.luau` 都位于 `Vodka\scripts`，VISE Luau 已启用，并检查日志中的脚本桥接结果。
- **世界事件没有对话或语音：** 确认已安装 `protagonist_voice.luau`，复现一次后同时附上 `protagonist-swap.log` 和 `vise.log`。
- **模型或服装没有立刻显示：** 等待数秒让流式资源加载。Mod 会自动重试模型和原版服装请求。
- **发型、指甲、饰品或原版套装未应用：** 兼容性会因模型和资源记录而异。复现后附上 `protagonist-swap.log` 提交反馈，不要默认所有记录都受支持。
- **自定义模型没有身体：** 确认游戏原版模型档案完整，并在 NPC 完整显示时重新保存槽位。
- **闪退或模型闪烁：** 先移除其他修改主角模型或服装记录的 Mod，再使用干净的 VODKA 配置测试。
- **反馈日志：** 复现后关闭游戏，提供 `protagonist-swap.log`、`vise.log`、游戏版本、VODKA/VISE 版本、所选模型和失败操作步骤。

### 来源、作者与后续修改

- **项目作者与维护者：** Alter（[@ALter-114514](https://github.com/ALter-114514)）。
- **基础项目：** Sweet-Victory 的 [Protagonist Swap Mod](https://github.com/Sweet-Victory/protagonist-swap-mod)。
- **Mandy's Character Studio 后续修改：** 角色面板、Mandy 模型流程、自定义槽、300 套衣柜预设、双语文档以及本仓库后续维护由 Alter 完成。
- **后续更新：** 除非 Release 说明另有声明，本仓库后续更新均由 Alter 维护。
- **与 Rockstar Games、Take-Two Interactive、VISE、VODKA、LARP 及各上游作者无隶属关系。**

### 第三方来源与参考

以下项目是代码、表格或方法的来源与参考，并非 Mandy's Character Studio 的作者：

- **Sweet-Victory / Protagonist Swap Mod**：上游代码与 Hook 架构。
- **KLVS and Z-ROX 贡献者**：Z-ROX 服装表、物品分类、移植方法与署名要求。必须保留署名 **“KLVS and Z-ROX”**；详见 `NOTICE-Z-ROX.md`。
- **Modmee / Modmee Character Editor**：跨角色服装合成方法的参考与移植来源。
- **VISE、VODKA、LARP 贡献者**：运行时、原生调用、菜单与脚本桥接环境。

### 许可证

Mandy's Character Studio 采用 **GPL-3.0-or-later** 发布。详见 `LICENSE` 与 `NOTICE-Z-ROX.md`。

上游代码保留原有版权与说明。任何再分发或修改版本都必须保留适用的 GPL 声明，以及 `NOTICE-Z-ROX.md` 要求的 **“KLVS and Z-ROX”** 署名。
