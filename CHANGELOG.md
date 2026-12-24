# Changelog

## 0.1.42 — Mandy's Character Studio UI and installer

- Renamed the user-facing product to **Mandy's Character Studio**; kept repository, DLL, and INI filenames unchanged for compatibility.
- Added a persistent English / Simplified Chinese panel language toggle.
- Added a double-click installer entry point with VODKA folder selection, while preserving the existing PowerShell parameters for scripted installs.
- Updated bilingual installation instructions.

All notable changes to Mandy's Character Studio (formerly MandyLove++) are documented here.

## 0.1.41

- Use one click recognizer for both mouse input paths. Single-click selects; only a completed double-click on the same card applies it. Navigation, drag and focus changes cancel click history.
- Add sidebar navigation, mouse-wheel pagination for outfits and models, and expand the model slots from six to 30 without changing the old slot IDs.
- Replace Set Default with My Outfits (nine slots). Saving a slot does not equip it. Switch Outfit keeps the original game outfit separately from panel presets.

## 0.1.40

- Prepare stable single-item previews in Lucia's native wardrobe. Apply can reuse the prepared composition only when the current model, archive, and exact clothing and appearance layers still match.
- A preview cannot commit an outfit or evict a live composition. Quick confirms, changed selections, and incomplete resources fall back to the existing Apply path without a new fixed delay. Shop purchases and full-outfit application are unchanged.
- Log wardrobe preparation hits and confirmation-to-dress time to make in-game comparisons possible. The preview-to-confirm approach was informed by Modmee Character Editor v0.42.0.

## 0.1.39

- Project confirmed wardrobe and shop cosmetic changes separately from garments. Color/helmet state changes retain unchanged hair layers; a new hairstyle includes any shared supporting layers. A single make-up or tattoo edit no longer clears unrelated cosmetics.
- Add an explicit **Apply selected model** button, keep double-click, and distinguish the current model, highlighted card, and outfit resource availability in the panel.
- Adapt salon delta and panel interaction ideas from Modmee Character Editor v0.42.0. The editor does not need to be installed.

## 0.1.38

- Classify the native salon layers observed on Lucia and Vicki as hairstyles instead of garments, so replacement models can apply these selections without retaining their previous hair underneath.
- Reject incomplete salon and model compositions instead of committing a missing hairstyle. The recorded multilayer salon style must keep every requested layer and its state.

## 0.1.37

- Discard stale pending Mandy commands from a previous VISE process at startup without changing the original save, wardrobe presets, custom model slots or other scripts' pending commands.

## 0.1.36 — 2026-12-21

Corresponds to internal build `alpha 3.06.76`.

### Changed

- Replaced the panel's **恢复默认** action with **切换衣服**. The button now toggles between the selected model's native garments and the player's currently worn garments instead of applying a one-way saved default.
- The first press captures the player's current garments and shows the model's native clothes; the next press restores the captured garments. Changing clothes manually replaces the captured player side on the next press.
- A saved **设为默认** outfit remains available as the persistent player-side fallback when the model's native clothes are already active at the start of a session.
- Hair, make-up, tattoos, eyewear, and accessories stay owned by the selected model; only the garment set is swapped.
- Added regression coverage for player → model → player, manual outfit recapture, fallback use, and identical/no-target errors.

## 0.1.35 — 2026-12-21

Corresponds to internal build `alpha 3.06.75`.

### Fixed

- Old save-game looks are no longer passed through solely because their
  physical body is complete. Fixed-model and custom-model native records must
  also retain at least one selected-model hair layer.
- A stale cached look with a complete body and clothes but no hair is now
  rejected and recomposed from the selected model baseline plus the original
  game outfit resources.
- Added a regression covering the old-save pass-through hole; the full
  236-test release suite passes.

## 0.1.34 — 2026-12-21

Corresponds to internal build `alpha 3.06.74`.

### Fixed

- Explicit native wardrobe Apply now commits on the next game tick. The
  preview-only 200 ms settle window no longer delays a click the player has
  already confirmed.
- Each explicit Apply is latest-wins: older delayed outfit applications,
  model/outfit retries, patch retries and in-flight work from the prior
  transaction are invalidated immediately instead of racing the new choice.
- One Apply click remains bound to the wardrobe's short follow-up burst. The
  native final garment layer can replace the first stage immediately without
  requiring a second click, then the inherited confirmation expires.
- Original Lucia wardrobe source files are requested once per exact outfit
  look before composition. A missing hairstyle can no longer be accepted as a
  complete body-and-garment composition, cached, or installed as a bald look.
- If an original outfit's hairstyle is still unavailable, the selected
  Mandy/Vicki/Bailey/custom model's own hair is restored from its model
  baseline while the requested clothes, make-up, brows, lashes and accessories
  continue to apply.

## 0.1.33 — 2026-12-21

Corresponds to internal build `alpha 3.06.73`.

### Fixed

- A second physical Apply click arriving while the previous wardrobe stage is
  still retrying is no longer consumed by that older stage.
- Completion of an old retrying stage now consumes only the exact Wear edge
  that originally confirmed it; a newer click remains available for the
  wardrobe's final delayed record.
- Follow-up confirmations may bind to a terminal record for up to 15 seconds.
  The 2026-12-21 22:24 runtime log showed the final selected layer arriving
  10.206 seconds after the preserved Apply click on a slow instance.
- No-op/base-only wardrobe stages no longer spend the preserved confirmation,
  so the next record carrying the actual selected garment can still apply.

## 0.1.32 — 2026-12-21

Corresponds to internal build `alpha 3.06.72`.

### Fixed

- Native wardrobe intermediate records can no longer turn the shared base layers
  `e3213548` and `776b20b8` into a clothing patch. They remain available for
  store-preview detection but are excluded from clothing, appearance and tail
  delta calculations.
- Added the live-observed headgear components `46f4d9d2` and `eb02335a` to the
  Headwear slot. They now swap through the accessory category instead of being
  forced into the clothing tail as full-outfit garments.
- A motorcycle helmet that also changes the current hair state is counted by its
  two logical components rather than its three state pairs, so the delayed
  single-item confirmation window is no longer shortened to 1.5 seconds.
- Headwear classification now takes precedence over clothing classification in
  both guest-layer splitting and single-item merging.

## 0.1.31 — 2026-12-21

Corresponds to internal build `alpha 3.06.71`.

### Changed

- World and save loading now always gives clothing priority to the game's
  original outfit. A previously selected panel slot remains remembered in the
  UI, but is inactive until the player explicitly applies it again.
- The persisted default outfit is no longer auto-applied at startup or after a
  model rebuild; it is used only by the panel's explicit Restore Default action.
- Live model switches capture the currently visible original garments for the
  current session and restore them on the new model, without persisting them as
  a panel preset or leaking them into the next world load.
- Explicit clothing changes, native wardrobe changes, a new world, and panel
  Restore clear that session capture so newer choices cannot be overwritten by
  an older model-switch retry.

## 0.1.30 — 2026-12-21

Corresponds to internal build `alpha 3.06.70`.

### Fixed

- Unknown kind-1 runtime layers are now passed through to the original game
  instead of being sent through the Mod's single-item clothing composer. Only
  recognized original garments, hairstyles, beauty layers and accessories are
  mapped onto the selected model; game-owned non-clothing state is not cached,
  replaced or retried by MandyLove++.
- This closes the remaining indirect ownership path after the backpack-specific
  implementation was removed, while keeping original-Lucia clothes, glasses,
  shoes, hairstyles, make-up and accessories on their normal compatibility path.

## 0.1.29 — 2026-12-21

Corresponds to internal build `alpha 3.06.69`.

### Fixed

- Original-Lucia clothing and accessories now apply reliably when the player
  inspects a wardrobe preview for more than 200 ms before pressing Apply. The
  latest unconfirmed preview stays pending for up to 30 seconds instead of
  being discarded after the short wardrobe burst settles.
- Apply input now reads the `X` action from VODKA's `bindings.ini`, covering
  LARP's default keyboard `X` / `Space` mapping instead of checking only
  mouse-left, Enter and Space.
- Applied input no longer fails for controllers read through SDL3: the mod
  reads South/Cross and West/X directly from the SDL3 gamepads already loaded
  by VODKA, in addition to XInput.
- The Apply monitor ignores all game input while the MandyLove++ panel is open
  and de-duplicates simultaneous XInput/SDL confirmations.
- Fixed the wardrobe entry-sync guard consuming a freshly confirmed Apply as a
  stale entry echo after panel/model transitions.

### Removed

- Removed all MandyLove++ backpack/carried-layer ownership code: the hard-coded
  filing-hash matcher, runtime carried-layer set, transient re-attachment,
  cached-look invalidation, special filters and regression tests. Backpacks,
  straps, parachutes and mission props are no longer touched by the mod.

## 0.1.28 — 2026-12-20

Corresponds to internal build `alpha 3.06.68`.

### Fixed

- Restored the native-wardrobe missed-input fallback for complete multi-garment
  outfits. A record that carries the selected model's complete body plus two or
  more garment layers, or one full-body garment, can now apply even when the
  frontend Apply edge is missed.
- Single garments and accessories still require a fresh Apply input, so the
  wardrobe-exit jacket echo cannot overwrite the visible outfit.
- Moved mouse, keyboard and controller Apply sampling from the low-frame-rate
  game hook to a dedicated 4 ms input monitor. This prevents quick clicks from
  being consumed by the game before the wardrobe confirmation is recorded.
- The monitor remains inactive while Jason owns the local player and continues
  to ignore clicks made on the MandyLove++ panel itself.

## 0.1.27 — 2026-12-20

Corresponds to internal build `alpha 3.06.67`.

### Fixed

- Fixed carried backpack straps and mission props disappearing after a model
  switch, wardrobe preset, original-Lucia outfit or shop-item composition.
- Active game-carried layers are now kept as transient rendering state while
  remaining excluded from outfit presets, saved appearance baselines and
  permanent outfit caches.
- Added both observed game filing-hash variants (`0x79928467`, `0xAC77EA31`) and
  the current carried-item record (`0x38C6B1C7:0x8792206E`).
- Cached live-model looks are invalidated when the active carried-layer set
  changes, preventing stale straps after the game-owned item is removed.
- Added regressions proving carried layers survive transient composition while
  staying out of persisted outfit appearance.

## 0.1.26 — 2026-12-20

Corresponds to internal build `alpha 3.06.66`.

### Fixed

- Fixed headwear, face-cover, eyewear and other one-item wardrobe changes being
  discarded when their native record arrived after the 1500 ms confirmation
  window. Observed accessory records arrived 0.37-2.65 seconds after Wear.
- One-item raw-record deltas now use a four-second confirmation window. Complete
  saved outfits keep the shorter window, and one physical Wear edge still
  confirms only one wardrobe burst.
- Quick mouse, keyboard and controller clicks released between game frames are
  now detected from `GetAsyncKeyState`'s press-since-last-poll bit. Space and
  gamepad A were added alongside Enter, mouse-left and gamepad X.
- Added regressions for the 2.654-second accessory delay, complete-outfit
  isolation, and quick-click edge detection.

## 0.1.25 — 2026-12-20

Corresponds to internal build `alpha 3.06.65`.

### Fixed

- Fixed original-Lucia clothing being ignored on Mandy, Vicki and Bailey. Their
  complete wardrobe records can arrive around one second after the native Wear
  input; the previous 750 ms confirmation window classified those valid records
  as category navigation and discarded them.
- Extended the dedicated-Wear confirmation window to 1500 ms while retaining the
  one-click/one-record consumption rule, so a single Apply cannot confirm later
  wardrobe navigation bursts.
- Added a regression covering original-Lucia garments over all three fixed-model
  bodies and a delayed-record confirmation case.

## 0.1.24 — 2026-12-20

Corresponds to internal build `alpha 3.06.64`.

### Fixed

- Separated the decoded body profiles for Mandy, Vicki, Bailey, Lucia and
  recorded custom models. A model switch or original-Lucia outfit no longer
  mixes another complete model's head, eyes, torso or limbs into the selected
  body.
- Complete original-Lucia wardrobe records now pass through with Lucia's shared
  upper/lower body meshes instead of being reduced to a hair-and-clothes-only
  look.
- Preserved shared teeth and body-skin material layers while removing stale
  model-specific geometry, preventing missing faces, floating hair/clothes and
  the "Mandy looks like the previous model" failure after outfit changes.
- Added a regression test that starts with mixed Mandy, Vicki and Bailey body
  layers and verifies normalization keeps only the selected model's complete
  physical identity.

## 0.1.23 — 2026-12-20

Corresponds to internal build `alpha 3.06.63`.

- Keeps the `=` panel available when a verified Lucia model transaction
  temporarily makes local-player ownership unresolved.
- Still refuses the panel and all actions for explicit Jason ownership or when
  Jason was the last confirmed local lead.
- Discards clicks queued during the unresolved model-transaction window so they
  cannot apply later to a different character or outfit state.

## 0.1.22 — 2026-12-20

Corresponds to internal build `alpha 3.06.62`.

### Fixed

- Browsing native wardrobe categories can no longer apply a complete character record without
  pressing the dedicated Wear/Apply action. This removes spontaneous outfit changes while the
  player is only previewing original Lucia clothing.
- One physical Enter, mouse-left, or gamepad-X confirmation is now consumed by one wardrobe
  transaction. The same click can no longer confirm several later intermediate records and make
  tops, trousers, shoes, or accessories swap between unrelated selections.
- Confirmed wardrobe retries no longer leave their earlier click available for the next selection
  burst. Deliberate removals still work when the player supplies a new confirmation.
- The runtime version now reports `MandyLove++ 0.1.22 (alpha 3.06.62)`.

## 0.1.21 — 2026-12-20

Corresponds to internal build `alpha 3.06.61`.

### Fixed

- Native wardrobe Apply now recognises the mouse's left-button confirmation as well as
  Enter/gamepad X. Clicks made on the MandyLove++ overlay are explicitly ignored so they cannot
  confirm a background wardrobe preview.
- A shorter intermediate wardrobe echo can no longer overwrite a complete outfit emitted earlier
  in the same Apply burst. This prevents selected tops, trousers and accessories from disappearing
  and removes the need to press Apply repeatedly.
- The accepted complete native wardrobe record now installs its runtime baseline without being
  rolled back merely because an internal wardrobe stage advanced the outfit generation. Model
  ownership and genuinely newer deferred transactions are still rejected.
- Added regression coverage for shorter same-burst records and deliberate clothing removal through
  a new confirmation edge.

## 0.1.20 — 2026-12-20

Corresponds to internal build `alpha 3.06.60`.

### Fixed

- Explicit model clicks now bind the pending live-model transaction to the exact Lucia ped that
  was valid when the panel action began. Clearing cached record ownership during the model reset
  can no longer make the synchronous dress call silently exit before the game receives it.
- Deferred and retried model commits must still target that same ped. A story switch to Jason or a
  replacement local ped remains rejected, while the verified Lucia transaction can finish through
  a transient `None` ownership state.
- A completed model transaction now releases original Lucia clothing and barber hair/color
  requests instead of leaving an unfinished model target that blocks them.
- Synchronized the runtime version, package version and README version so the log identifies the
  installed build correctly.

## 0.1.19 — 2026-12-18

Corresponds to internal build `alpha 3.06.59`.

### Fixed

- Clothing presets now preserve the player's current hairstyle, brows, lashes, make-up, tattoos
  and accessories for every fixed model, including Mandy. Applying Mandy's native outfit 2 no
  longer replaces selected gold hair with the outfit source's black hair.
- Fixed the Vicki model identity race recorded in the 2026-12-18 video. An explicit live-model
  transaction is now the only model path while queued; the legacy native-model fallback can no
  longer run in the same frame and replace the pending Vicki commit with Mandy.
- Native clothing presets now use the selected-model composer for Mandy, Vicki, Bailey, Lucia and
  custom slots. Clothing and anatomy come from the preset, while model identity and player-selected
  appearance stay owned by the active character.

## 0.1.18 — 2026-12-18

Corresponds to internal build `alpha 3.06.58`.

### Fixed

- The `=` hotkey no longer opens the MandyLove++ panel at all while Jason owns the local player or
  while a story handoff leaves local-lead ownership unresolved. The previous build rejected the
  action but still opened the overlay for one game tick, which appeared as repeated panel flashing
  in the 2026-12-18 test recording.
- The open gate is checked before `set_open(true)`, so no overlay window, modal input guard or panel
  action can be published on Jason's frame.
- Closing an already-open panel remains allowed, ensuring a handoff to Jason cannot trap the
  overlay on screen.

## 0.1.17 — 2026-12-18

Corresponds to internal build `alpha 3.06.57`.

### Fixed

- Closed the remaining Jason isolation hole exposed by the 2026-12-18 runtime log. The previous
  build could log a rejected panel action, then still execute a queued Mandy outfit or Vicki model
  switch against Jason because an unresolved local-lead state (`None`) was treated as permission.
- Local-lead ownership is now fail-closed: only an explicit Lucia owner may execute direct dress,
  model switching, wardrobe presets, delayed retries, startup repair, or panel actions.
- The every-frame pipeline stops before consuming any Lucia work when Jason or an unresolved lead
  owns the local ped. Enter/X wardrobe confirmations are also ignored during that window.
- Switching away from Lucia cancels queued outfit, patch, model, startup, naked, and skin retries
  once, so they cannot wake later and overwrite Jason. Returning to Lucia starts from a clean queue.
- Local-player outfit hooks now leave the game's original Jason ped untouched even when a stale
  borrowed Lucia model record is still cached.
- The panel re-checks local-lead ownership at action-consumption time, and direct dressing also
  rejects an exact Jason ped record as a second defensive boundary.

## 0.1.16 — 2026-12-18

Corresponds to internal build `alpha 3.06.56`.

### Changed

- Removed every MandyLove++ behavior that cached, composed, transferred, replaced, or restored a
  game-owned carried layer. A carried layer now returns to the game before any outfit logic runs
  and is excluded from appearance baselines, wardrobe snapshots, patches, and outfit-owned state.
- Ordinary single-item clothing, glasses, accessories, wardrobe presets, and original-Lucia
  outfits remain on their existing paths. Only game-owned carried layers are made completely
  opaque to the mod.
- Added a regression test proving a carried layer is bypassed and cannot enter the player's
  appearance baseline or original-outfit projection. The full suite now has 209 tests.

## 0.1.15 — 2026-12-18

Corresponds to internal build `alpha 3.06.55`.

### Fixed

- Fully isolated Jason from MandyLove++. The runtime log showed that the modal panel was always
  bound to `LEADS[0]` (Lucia), even while Jason owned the local-player ped. A model click therefore
  issued a Lucia direct-dress request against Jason's live ped and produced simultaneous
  `Lucia ...` and `Jason wears ...` routing.
- The panel now opens and executes only while Lucia is the active local player. If Jason becomes
  active, the panel closes, queued panel clicks are discarded, and a status message explains that
  Jason's model and clothing remain under the original game.
- Direct dress requests now verify both the owning lead and the active local player before calling
  the game. Jason build and outfit hooks return before composition or runtime-state changes.
- Startup initialization, body repair, and panel resource prefetch are deferred until Lucia is the
  active local player, so a story switch to Jason cannot consume Lucia retries or apply a delayed
  model selection.
- Added a regression test for Jason exclusion. The release suite now has 208 passing tests.

## 0.1.14 — 2026-12-18

Corresponds to internal build `alpha 3.06.54`.

### Fixed

- Fixed a complete wardrobe outfit being replaced by a jacket-only exit echo after leaving the
  wardrobe. A record that carries the selected model's complete body no longer bypasses the Wear
  confirmation unless it also contains a complete garment payload: at least two garment layers,
  or one full-body garment.
- The 2026-12-18 runtime case where the correct 52-layer outfit was followed by the single decoded
  biker jacket `315c9c28` is covered by a regression test. The late jacket can now be applied only
  after a fresh dedicated Wear action.
- Complete multi-garment native outfits remain eligible for the missed-Enter/X fallback, preserving
  the Mandy original-outfit fix from 0.1.13. The release suite now has 207 passing tests.

## 0.1.13 — 2026-12-18

Corresponds to internal build `alpha 3.06.53`.

### Fixed

- Fixed the latest Mandy/original-clothes mismatch. The model requested by a panel click is now
  tracked separately from the model the game has actually accepted and displayed. A refused
  Vicki/Bailey submission can no longer make the still-visible Mandy body appear to be the
  selected model when original Lucia clothing is composed.
- Live model identity is now published only after the matching outfit runtime commit is accepted
  by the game. Direct, cached and deferred model applications all use the same acceptance point,
  so a pending or failed switch is never reported as visible state.
- A complete native wardrobe record that already contains the selected model's head, body, skin
  and teeth is treated as the final Apply payload even when the separate Enter/X poller did not
  observe mouse input. This fixes Mandy's 41-layer original outfit being discarded as a preview.
- The first two automatic wardrobe category-navigation records remain guarded and cannot bypass
  the Apply check merely because they also contain a complete model body.
- Added regression coverage for target-versus-visible model state, accepted-commit publication,
  and complete-record wardrobe confirmation. The release suite now has 206 passing tests.

## 0.1.12 — 2026-12-18

Corresponds to internal build `alpha 3.06.52`.

### Fixed

- Applying a native Mandy outfit from the panel now remains authoritative when the game echoes
  the previous wardrobe look a few seconds later. Previously the selected outfit was successfully
  put on, then replaced by the stale look until another model switch cleared the runtime state.
- A fresh panel-selected native look is protected by model-generation and a short expiry. Ordinary
  game echoes can no longer release that protection and immediately overwrite the new outfit.
- Confirmed native wardrobe actions, new explicit outfit actions, model switches, and session
  resets still release the protection at their existing owner boundaries.
- Added regression coverage for stale-look priority, expiry, model-generation invalidation, and
  external echo cleanup. The release suite now has 205 passing tests.

## 0.1.11 — 2026-12-18

Corresponds to internal build `alpha 3.06.51`.

### Fixed

- Returning to original Lucia no longer requires another model switch before Lucia's original
  clothes can be applied. The first live switch was validating Lucia's 30-layer native record
  against Mandy's `806b7d17`/`2d338191` body drawables, so it was incorrectly classified as a
  partial model and all original-clothes work waited forever.
- Lucia is now validated against her own decoded body layers, shared skin and teeth. A
  clothes-and-teeth fragment still fails the check, preserving the incomplete-model protection.
- Native wardrobe exit detection now distinguishes a stale base echo from a real garment
  removal or replacement. Strict subsets and records introducing a new layer are treated as
  player actions instead of being discarded as navigation.
- Added regression tests from the 2026-12-18 runtime log. The release suite now has 202 passing
  tests.

## 0.1.10 — 2026-12-18

Corresponds to internal build `alpha 3.06.50`.

### Fixed

- Reverted the short-lived one-slot fast-preview path from 0.1.9. Feeding an intermediate
  wardrobe look back to the game on the same tick made the native Apply transaction finish too
  early, so the following complete-record stages could alternate outfits or appear not to apply.
- Restored the single 200 ms coalescing transaction for every native wardrobe burst. Complete
  saved outfits, native presets and one-slot clothing edits again share the path that waits for
  the final record before dressing the ped.

## 0.1.9 — 2026-12-18

Corresponds to internal build `alpha 3.06.49`.

### Fixed

- Safe one-slot wardrobe edits now preview on the next game tick instead of waiting for the
  complete-outfit settle window. Changing a top, trousers, shoes or accessory is visible while the
  wardrobe menu is still open.
- The wardrobe entry guard still suppresses the first two automatic navigation records, and
  multi-layer saved outfits still use the debounced transaction that prevents repeated Apply
  clicks and partial outfits.
- Added a regression test for both timing paths. The release suite now has 201 passing tests.

## 0.1.8 — 2026-12-18

Corresponds to internal build `alpha 3.06.48`.

### Fixed

- A complete native wardrobe record is now compared against the model that is actually selected,
  instead of rejecting every record containing any of Lucia's own body layers. Selecting original
  Lucia can therefore keep the game's original look ID and apply the native outfit directly.
- Lucia body layers remain forbidden when Mandy, Vicki, Bailey, or a recorded custom model is
  selected. Their original-Lucia outfits still compose only the portable garments and appearance
  over the selected model, preventing Lucia's head, body, or skin from replacing that model.
- Added regression coverage that accepts a complete Lucia record only for the Lucia selection and
  keeps it rejected for Mandy, while clothing-only and mixed-body records continue through the
  composer.

## 0.1.7 — 2026-12-18

Corresponds to internal build `alpha 3.06.47`.

### Fixed

- Native wardrobe and model-source appearances now share a per-session one-shot guard for the
  game's `LOAD_LOOK` path. The exact same model number and 16-byte look is submitted to that
  loader only once per world session; later refreshes use the safe VISE streaming request.
- Fixed and custom models now retain their already-resolved complete source layers for the world
  session. Wardrobe bursts no longer re-enter the game loader and re-read the selected model on
  every intermediate stage.
- Cached live-model switches, model-card prefetches, native outfit prefetches, and native clothing
  matches all use the same source-look guard. A prefetch can no longer consume the one safe
  `LOAD_LOOK` call and leave the subsequent model application to call it a second time.
- Session reset clears both the source-look request ledger and resolved-layer cache together with
  the existing model caches, so the next world session can request each exact look once again.

The release suite now has 200 passing tests.

## 0.1.6 — 2026-12-18

Corresponds to internal build `alpha 3.06.46`.

### Fixed

- Switching control to Jason can no longer resolve the local player as Lucia unconditionally. The
  dress hook now matches the ped's actual record first, with a borrowed Mandy/Lucia record used
  only as a fallback. This prevents Jason from being replaced by the Lucia/Mandy model during a
  story-control switch.
- Lucia/Mandy's persistent default outfit, wardrobe preset, and preset transition state are now
  owned exclusively by lead 0. Startup rebuilds, every-frame preset transitions, direct
  default/preset calls, and "set default" now reject Jason instead of applying Lucia's appearance
  to him. This also removes the path that discarded Jason's currently carried kind-1 backpack or
  strap appearance while Lucia's default outfit was being composed.
- Saved default clothing is now prefetched from its exact Mandy native source look as soon as
  a world session starts and again when the selected model is first built. Previously that source
  archive was not requested until the 2.5-second startup settle had expired, leaving clothing
  meshes and textures in the critical path while the save outfit was appearing. The safe VISE
  model/outfit request path is used, retried at most once per 900 ms if the source model is still
  streaming, and stopped permanently once the source files have been requested. The bounded
  prefetch ends immediately when the default outfit commits, the wardrobe opens, an explicit
  outfit/model choice is made, or the startup handoff is cancelled.
- Loading a save whose visible outfit is one of original Lucia's outfits no longer races the
  configured default outfit. The save outfit is composed to a complete model-body result first,
  remains visible until that transaction finishes, and no longer clears the pending default
  rebuild. Once the persistent default owns the transaction, older save-outfit and local
  re-apply work is cancelled so hair, make-up, accessories or garments cannot flip back later.
- Entering the native wardrobe no longer wakes the still-pending startup default-outfit rebuild.
  The previous run showed the correct world outfit, then re-applied the default outfit just as
  the wardrobe emitted its first saved record.
- The two complete records automatically emitted while opening the wardrobe and its clothing
  page are now held as hidden navigation bases for at most four seconds. They no longer replace
  the correct world outfit. Once the short guard expires, explicit complete saved outfits remain
  fully usable.
- The same two-record gate now also arms after a panel, preset, default-outfit or model choice in
  the world. Complete fixed-model wardrobe records can no longer bypass the stale-record marker
  before the first real selection reaches the body-less wardrobe path.
- The entry-sync lifetime now covers two minutes of normal world play, so walking away for more
  than the former 12-second window before opening a wardrobe cannot re-enable the stale records.
- Native wardrobe bursts settle after 200 ms instead of 280 ms, and the record-not-ready retry
  after a real Apply now runs on the next 16 ms game tick instead of the previous 48 ms cadence.
  Missing-body and not-yet-composed native stages use the same cadence, reducing the visible apply
  pause without changing the short burst that contains the game's final selected item.
- A complete native-wardrobe record is now checked for a usable outfit token before the
  synchronous dress call. Records whose archive is still binding go directly to the safe
  self-composed fallback, removing an avoidable refused call and the repeated
  `outfit record ... was not found` path from the log.
- The diagnostic log now keeps one append handle open for the process instead of opening and
  closing the file for every line. This removes avoidable game-thread I/O during the fast outfit,
  wardrobe and model retry paths.
- Every-frame outfit availability checks no longer clone the complete saved outfit. Native-slot
  import polling also takes its frame counter before acquiring the preset lock.
- Native wardrobe retries now preserve the exact composed look after the first refused bind.
  Previously every 16 ms retry rebuilt a different look and repeated the outfit-record/file-bind
  path, which caused the repeated `record not found` diagnostics and contributed to the visible
  delay when applying clothes. A changed wardrobe stage still invalidates the saved look
  immediately, so a newer selection can never replay an older outfit.
- Native `record not found` is now preflighted before passing a copied wardrobe record to the
  dress routine. This removes the misleading missing-record/refused pair and falls back to the
  self-composed record on the same tick.
- The full audit also annotated all game-function `transmute` boundaries with their exact ABI
  signatures and removed redundant casts, conversions and duplicate retry branches.

### Verification

- 194 Rust release unit tests passed.

## 0.1.5 — 2026-12-18

Corresponds to internal build `alpha 3.06.40`.

### Fixed

- Native wardrobe layers absent from the decoded clothing tables are no longer discarded after
  model/appearance separation. Different shoes, jackets and other original items now retain
  distinct hashes instead of all collapsing to the same small layer set.
- After the one-time stale wardrobe entry has been consumed, a later request that is a subset of
  that entry is treated as a real user action (including removing garments). Previously every
  such request was labelled a base reset and ignored, so repeated "wear" clicks could produce no
  visible change or runtime request at all.
- Native wardrobe records that already contain the complete selected fixed-model body are now
  passed through before entering the 280 ms burst coalescer. The previous ordering made the game
  preview an item successfully while the original Apply transaction had already been replaced,
  so repeated "wear" clicks could appear to do nothing.
- A pending wardrobe burst now keeps its original deadline even after a failed composition retry.
  Replacing the payload resets the retry allowance without postponing the settled request again.
- Added explicit diagnostics for stale, empty, already-satisfied, composed and refused native
  wardrobe requests so a future runtime log identifies the exact stage rather than showing only
  an unchanged preview.
- Native wardrobe bursts now retain one outfit generation across all of their intermediate game
  requests. Previously each stage advanced the generation and invalidated the transaction queued
  by the first stage, which made one Apply click appear to do nothing until it was repeated.
- Every explicit wardrobe, preset, default-outfit or body action now cancels older asynchronous
  work while retaining completed composition caches, so repeated clicks remain fast and an older
  unloaded outfit cannot wake up over the newest choice.
- Store previews, story/save requests and other external outfit owners now discard an unfinished
  native-wardrobe transaction immediately instead of allowing it to arrive later and overwrite the
  new clothing state.
- Deferred runtime commits are generation- and look-tagged. A stale retry, an old callback or an
  already accepted direct look can no longer consume or overwrite a newer transaction.
- Runtime commits now capture the model and outfit generations that created them. A composition
  that finishes after the player selects a newer item, preset or model is discarded before it can
  alter the visible baseline, player appearance cache or model-switch cache.
- Shop and wardrobe patch composition now reports a distinct superseded result. It no longer
  queues a retry, dresses a stale fallback or installs runtime state for a request that has already
  been replaced while the composer was busy.
- Deferred commit installation now propagates the runtime generation check and also validates the
  patch request sequence. A stale patch can no longer report success merely because its wrapper
  happened to share the current model and outfit generations.
- A settled native-wardrobe stage now cancels an older original-Lucia rebuild retry, preventing a
  late rebuild from waking up and replacing the garment selected in the current wardrobe.
- Automatic retry success notices now appear only when the accepted look still owns the current
  pending commit. A superseded request no longer shows a false “applied” message.
- Cached live models now validate the model archive separately from the composed outfit's filing
  hash. Borrowed player clothing can no longer make a valid model cache look stale or reuse an
  archive from a different model.
- Live model caching and direct composition now capture their request generations and re-check
  them after file lookup and composition. A delayed result cannot arm stale model intent or
  replace a newer wardrobe, preset, shop or model choice.
- A delayed game outfit echo from the model visible before a switch can no longer become the
  selected model's player appearance or authoritative visible-look cache. Only looks carrying the
  selected model's complete identity may update those baselines.
- Cached model identity publication is now transactional. A cache entry is read and validated
  first; `look`, `filed`, model metadata and the per-model cache are only written after both the
  model and outfit generations still match, with the previous identity restored if a newer click
  wins during synchronization.
- Store-preview ownership now includes the patch request sequence, so previewing a look and then
  purchasing the same look through a newer request cannot leave the purchase marked as
  transient. Preview, purchase and repeated navigation therefore share one consistent ownership
  model.
- Repaired the Luau companion's model-request branch. A stray `end` after a Luau if-expression
  made the released script fail to parse, which disabled the model/preview command bridge even
  though the DLL tests passed.

### Verification

- 178 Rust release unit tests passed.
- `mandy_live_preview.luau` passes the official Luau 0.750 parser in `--only-parse` mode.

## 0.1.4 — 2026-12-17

Corresponds to internal build `alpha 3.06.37`.

### Fixed

- Audited original wardrobe/look records, panel presets, default-outfit restore, and live model
  switching as one state machine instead of isolated actions.
- Visible world clothing now wins over the selected model's source outfit, so saving a default,
  changing a partial outfit, or reapplying a preset cannot silently capture the model's native
  clothes instead of what the player sees.
- Hair, make-up, tattoos, eyewear, hats, face covers, and other accessories are preserved or
  replaced by category consistently across native outfits, panel presets, and model switches.
- Native-outfit shortcuts now require both the requested garments and the current appearance to
  match. A matching clothing set can no longer restore an older hairstyle or remove new accessories.
- Model switching clears cross-model outfit snapshots, base-skin flags, and stale skin-look state.
  Switching away and back can reuse the target model's current cache, while re-clicking the model
  already on screen rebuilds it from its native appearance.
- Reapplying the already selected player wardrobe slot now performs the action immediately instead
  of being ignored by the settings-change detector.
- Persisted write failures now roll back preset/model/default-outfit selection state and surface a
  failure instead of reporting a save that did not happen.
- Hand-edited `lucia_preset = mandy_N` now wins over `lucia_look` regardless of line order; a custom
  model selection cannot remain locked to a stale fixed preset after reload.
- Composer look buffers, source-look buffers, and save/restore look copies are bounded and released.
  The previous per-eviction and per-model-switch heap leaks were removed.

### Verification

- 129 Rust release unit tests passed.
- External PE inspection confirmed that the game's wardrobe burst enters through the wrapper call
  at `game+0x19e4ec8`; unrelated direct `APPLY_OUTFIT` callers remain synchronous and are not
  debounced.

## 0.1.3 — 2026-12-17

Corresponds to internal build `alpha 3.06.36`.

### Fixed

- Complete native wardrobe records on fixed models are passed through unchanged instead of being
  re-composed under a new look id. This stops the game's dressing sequence from repeatedly
  bouncing between its submitted record and a stale preview, so one “Apply” press commits the
  selected outfit instead of appearing to require three presses.
- Native wardrobe requests are coalesced over a 280 ms settle window. The game's intermediate
  base reset and final garment layer are treated as one click, so only the completed request is
  composed and applied.
- Entering the native wardrobe after a panel outfit change now keeps the outfit visible in the
  world instead of letting the wardrobe's stale saved record replace it. Single-garment changes
  are projected onto that visible outfit, while complete saved outfits still replace the whole set.
- Previously unclassified original outfit layers `283dec85` and `edbb4cec` are retained as outfit
  layers through every wardrobe stage instead of being absorbed into the model's appearance
  baseline and dropped on the next request.
- Clothing-only originals, custom models, store deltas and live cross-model compositions keep the
  existing body-preserving composer path.

### Verification

- 118 Rust release unit tests passed.
- Luau companion script static validation passed.

## 0.1.2 — 2026-12-17

Corresponds to internal build `alpha 3.06.35`.

### Fixed

- Original wardrobe outfit changes are no longer mistaken for hidden store-preview deltas when
  they share most of their appearance layers with another wardrobe request. Selecting an outfit
  in the original wardrobe now composes its complete authoritative layer set instead of deleting
  the previous jacket/top and presenting only partial garments.
- Hidden store bases are identified by their complete base signature rather than a loose
  similarity score. The first preview no longer overwrites the visible outfit, and only the
  immediately preceding preview is compared.
- Store navigation such as A → B → A now applies the reverse slot delta correctly.
- Failed store-preview compositions no longer advance the remembered raw baseline.
- Original-outfit appearance tracking commits only after composition or an exact cache hit
  succeeds, preventing a busy/failed compose from changing cleanup state for an unseen outfit.

### Verification

- 115 Rust release unit tests passed.
- Luau companion script static validation passed.

## 0.1.1 — 2026-12-17

Corresponds to internal build `alpha 3.06.34`.

### Fixed

- Shoe-shop kind-3 previews now extract the changed slot from the hidden base outfit instead of
  replacing the outfit the player is visibly wearing.
- Original Lucia outfit changes now remove transient appearance layers from the previous outfit,
  preventing old shirts, crop tops, formal layers, and backpack straps from sticking to later
  outfits.
- Selected model hair, face, skin, and body layers remain protected when transient outfit layers
  are replaced.
- Duplicate raw outfit echoes are recognized only while their controlled local re-application is
  pending, so returning to the same outfit later still works.

### Verification

- 113 Rust release unit tests passed.
- Luau companion script static validation passed.

## 0.1.0 — 2026-12-17

Initial public GitHub release, corresponding to internal build `alpha 3.06.33`.

### Added

- Public bilingual English/Chinese installation and build documentation.
- MandyLove++ project identity and author attribution for Alter (@ALter-114514).
- Safe VODKA install and uninstall scripts.
- GPL-3.0-or-later license text and consolidated third-party notices.
- Runtime revalidation of retained model and outfit requests after streaming or save-transition eviction.
- Persistent offline loading for the six saved custom-model slots.
- Generation-tagged retry queue for original Lucia outfits when the selected model is still loading.
- Bounded exponential backoff for failed live-model streaming.

### Fixed

- Custom models returning zero decoded pieces after the 3.06.32 prefetch regression.
- Bailey prefetching the wrong look and falling back to the legacy direct-switch path.
- Original Lucia outfits applying only clothes, hair, and teeth when body meshes were not resident.
- Original outfits being overwritten by a same-frame model or default-outfit retry.
- Stale pending outfit retries surviving a newer panel selection.
- Component-pack sources receiving unavailable `REQUEST_MODEL` requests.
- Panel selection rejecting an unloaded custom model before the dynamic request could run.

### Verification

- 107 Rust release unit tests passed.
- Luau companion script passed static validation with zero errors and zero warnings.
