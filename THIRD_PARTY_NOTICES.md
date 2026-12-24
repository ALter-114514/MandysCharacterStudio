# Third-Party Notices

Mandy's Character Studio (formerly MandyLove++) is authored and maintained by **Alter (@ALter-114514)**. The projects below are upstream sources, references, or runtime dependencies; they are not presented as authors of Mandy's Character Studio.

## Protagonist Swap Mod

- Author/project: **Sweet-Victory**
- URL: https://github.com/Sweet-Victory/protagonist-swap-mod
- Role: Upstream codebase and hook architecture from which Mandy's Character Studio was derived.
- License: GPL-3.0-or-later.

## Z-ROX and Modmee Character Editor

- Required attribution: **KLVS and Z-ROX**
- Z-ROX notice in this repository: `NOTICE-Z-ROX.md`
- Modmee Character Editor: https://github.com/Modmee/modmee-character-editor
- Role: Z-ROX clothing/appearance tables, item classification data, and reference/port methods for cross-character clothing composition.
- v0.42.0 (`a6400e9`): `source/src/salon.inc` informed the separate cosmetic-delta path; the editor's character page informed the active/selected indicators and explicit apply control. No Modmee DLL, UI artwork or assets are bundled.
- `source/src/creator.inc` and `source/src/wardrobe_delivery.hpp` informed the separate preparation and confirmation flow in 0.1.40. The Rust implementation uses Mandy's Character Studio's own wardrobe transaction and composer cache.
- The editor's grouped navigation, compact header and saved cards informed the 0.1.41 panel layout. Mandy's Character Studio draws its own Win32 controls and does not include Modmee's UI artwork or assets.
- License: GPL-3.0-or-later/GPL-3.0 as stated in the applicable upstream notices.

The additional attribution term in `NOTICE-Z-ROX.md` must be preserved in every copy, port, translation, adaptation, or derivative work.

## VISE, VODKA, and LARP

- VODKA: https://github.com/skuza-oss/vodka
- LARP: https://github.com/larpcity/larp
- Role: VISE-compatible runtime, native-call, menu, and Luau script-bridge environment.
- Their own licenses and notices remain in effect.

## Game trademarks

Rockstar Games and Take-Two Interactive are trademarks of their respective owners. Mandy's Character Studio is not affiliated with or endorsed by them. No game executable, game archive, or extracted proprietary asset is distributed in this repository.
