# Changelog

## 0.1.85 — Switching models back restores the outfit that was being worn

- Actually dress the game with a model's remembered original outfit after switching back. The
  snapshot used to be composed and stored in mod state without being sent to the ped, so the
  character stayed in the destination model's native clothes.
- Keep the remembered-outfit retry armed when the first application is refused while the restored
  model's files settle, instead of clearing the snapshot and giving up.
- Treat native outfits accepted on the original Lucia model (and through composed fallbacks) as
  player-owned clothing again, clearing stale panel-outfit state before the next model switch.
- Add regression tests for the dress step and for failed-application retry ownership.

## 0.1.84 — Mixed outfits no longer block original game clothes

- End the one-shot startup original-layers recovery guard whenever the player makes an explicit
  panel, mix-and-match, preset or model choice, so a mix outfit that added layers can no longer
  cause later original Lucia outfits to be rejected as "unconfirmed subsets".
- Expire the startup recovery guard after 60 seconds as a safety net; it previously stayed armed
  for the whole session when no native Wear input was detected and trapped the game in a repeated
  dress loop.
- Clear panel-outfit ownership when a native wardrobe, shop or story outfit is actually accepted,
  so model switches and later presets remember the player's real original outfit again.
- Add regression tests for explicit-action release, guard expiry and native-outfit settlement.

## 0.1.83 — Preserve original nails and tattoos

- Store original-game fingernails, toenails and tattoos as player-owned grooming that persists
  across model switches and game restarts.
- Merge the saved grooming into model-switch compositions immediately instead of rebuilding from
  the destination model's defaults and leaving the player's choices behind.
- Distinguish fingernails from toenails and replace each nail slot independently, so changing one
  no longer removes the other.
- Preserve every selected tattoo. Applying a hairstyle, make-up item, outfit or original look no
  longer clears unrelated tattoos.
- Protect nail layers from garment tail replacement and classify nails, tattoos and their
  sub-pages separately in the appearance catalogue.

## 0.1.82 — Device-aware gamepad controls

- Detect connected controllers through SDL3's gamepad name and type APIs, with XInput as an Xbox
  fallback. Identify Xbox, PlayStation and Nintendo Switch families.
- Show native button labels in wheel and compact-panel prompts: Xbox `A/B/X`, PlayStation
  `×/○/□`, and Nintendo `B/A/Y`, with matching open-panel chords.
- Make both left and right sticks drive wheel and list navigation in addition to the D-pad.
- Preserve normalized controller action handling: South confirms, East goes back, West toggles
  favorite, and the left-shoulder/left-trigger/South chord opens or closes the panel.

## 0.1.81 — Truly transparent wheel canvas

- Use a layered-window color key for wheel mode so every pixel outside the ring sectors, center
  circle and separate hint card is fully transparent. The game is no longer dimmed or covered by
  a full-screen background or mask.
- Remove the full-screen gradient, matte vertical bands and wheel shadow from the painted wheel.
- Remove the vertical frost bands from the hint card so the entire wheel presentation contains no
  striped backdrop.
- Remove the horizontal highlight line from the center circle. The hub is now a clean complete
  glass circle containing only the current category name.
- Keep list mode unchanged and preserve the existing wheel interaction logic, gap hit testing and
  pointer-following focus.

## 0.1.80 — Pointer-following wheel focus

- Move the wheel focus to the sector under the mouse as soon as the pointer moves, instead of
  waiting for a click before showing the selected highlight.
- Keep wheel sectors fixed while the pointer moves inside the current group, preventing the
  highlight target from rotating under the cursor. The wheel advances to the next group only when
  keyboard, gamepad or mouse-wheel navigation crosses a group boundary.
- Preserve click behavior: entering a sector changes the highlight, while confirming or
  double-clicking still performs the selected action.
- Ignore pointer movement in the enlarged gaps and center hub so it cannot steal the current
  focus accidentally.

## 0.1.79 — Continuous wheel browsing

- Remove Previous Page and Next Page entries from wheel mode. The list panel keeps its paged
  workflow, while the wheel now browses the complete filtered catalogue continuously.
- Left/right arrows and the mouse wheel move through the full outfit or mix-and-match collection
  in place; the visible wheel sectors rotate with the active selection.
- Scale the wheel from five to eight large sectors according to the number of entries instead of
  fixing every wheel at five sectors.
- Increase angular sector separation from 7 to 11 degrees and the hub-to-ring gap from 30 to
  38 pixels. Sector hit testing rejects clicks inside the enlarged gaps.
- Limit sector label width to the actual chord available inside each wedge, preventing text from
  crossing into adjacent sectors when eight sectors are shown.

## 0.1.78 — Full-screen pure radial wheels

- Remove the hybrid right-hand list. The wheel now uses one pure radial ring at a time, with a
  maximum of five large selectable sectors.
- Add a root wheel for choosing feature wheels. Selecting a category replaces the root wheel with
  that feature's wheel; choosing another category, submenu or page replaces it again.
- Expand the radial panel to the full current game resolution and calculate the hub, inner ring
  and outer ring from the shorter screen edge. The wheel scales on 720p, 1080p and larger displays.
- Increase the gap between sectors to seven degrees and keep a 30-pixel radial separation from the
  center hub, so adjacent choices no longer meet at thin edges.
- Keep only the current wheel's category name in the center. Clicking the center or pressing
  Escape/B returns to the wheel selector; `=` still closes the panel immediately.
- Keep the status and control guide in a separate non-interactive frosted card at the bottom right.

## 0.1.77 — Frosted-glass single-ring wheel

- Replace the wheel's nested rings with one large ring of five category sectors: Wardrobe,
  Models, Mix & Match, Profiles and Settings. Saved Outfits remains available inside Wardrobe.
- Move the current section's selectable entries into a separate frosted-glass list. Only the
  selected list row uses the warm focus accent; the wheel categories stay visually subordinate.
- Give the wheel window a cool translucent frosted-glass treatment with matte surface bands,
  soft reflections, visible borders and increased game-background visibility.
- Reduce the center hub to the current category name only, removing page counts, duplicate
  section titles, current-item text, saved-state text and control hints from the hub.
- Move status and key/gamepad instructions into a separate glass card at the bottom right; it is
  non-interactive and cannot steal focus or clicks.

## 0.1.76 — Direct custom-slot workflow

- Clicking an empty custom-model slot now opens Apply & Slot Management and queues an automatic
  scan for eligible female characters within 12 metres.
- Candidate scanning is decoupled from the destination slot. The management page can open a
  30-slot selector, and the confirmed candidate can be saved into any chosen slot; occupied
  destinations still require the existing second overwrite confirmation.
- Custom-slot rows show a small green status dot when a character is saved and a red dot when the
  slot is empty. The same indicators appear in both the list and radial-wheel interfaces.
- Save-destination selection keeps the original scan source intact, so choosing another slot does
  not discard the current candidate.

## 0.1.75 — Selectable list or radial-wheel panel presentation

- Add a Settings tab with List Panel and Radial Wheel choices, persisted as `ui_style` in
  `protagonist-swap.ini`.
- Add a centered 760×760 circular wheel presentation: six top-level tabs on the outer ring,
  current-page choices on the inner ring, and a central hub showing category, focused item,
  status and control hints.
- Support mouse sector selection, mouse-wheel focus movement, keyboard bindings, XInput/SDL3
  D-pad/left stick, A/Enter confirm, B/Esc cancel and the existing favorites/language shortcuts
  in wheel mode.
- The `=` shortcut opens and closes either presentation. Switching presentation saves the choice
  and closes the panel so it reopens in the selected size and layout.

## 0.1.74 — Favorite shortcut for outfits and mix-and-match selections

- Add `F` while the panel is open to favorite/unfavorite the currently selected outfit in the
  Outfits or Mix tab.
- Map controller West/X (`Square` on PlayStation) to the same favorite action, shown in the
  footer as `F / X 收藏` or `F / X Fav`.
- Ignore favorite shortcuts on Models, Saved Outfits and Profiles pages with a clear instruction,
  preventing unrelated selections from being modified.

## 0.1.73 — Gamepad panel shortcut and full controller navigation

- Toggle the panel with `L1 + L2 + A` through both XInput (left bumper + left trigger + A)
  and SDL3 (left shoulder + left trigger + A) controller APIs.
- Keep D-pad/left-stick navigation, A confirm and B cancel active while the panel is open.
- Require the shortcut’s A button and trigger to be released after opening before normal
  navigation resumes, preventing the held opening chord from activating the first row.
- Show gamepad mappings in the footer as `Enter / A`, `Esc / B` and `L1+L2+A Gamepad`.

## 0.1.72 — Context-linked navigation across panel selections

- Choosing a mix-and-match part now opens the matching outfit catalogue immediately and focuses
  the first outfit that contains that part, with the active part kept in the catalogue header.
- A second separate single click on a selected outfit, saved outfit slot, model slot or profile
  opens its linked action page instead of requiring Back navigation through the menu tree.
- Fast double-clicks preserve the existing direct-apply behavior: clothing, saved outfits and
  profiles apply immediately, while model slots apply saved models or open management for empty
  slots. Status text now explains the single-click and double-click behavior.

## 0.1.71 — Slot-scoped overwrite and delete confirmation

- Show the selected custom slot in the management header and include its number in every scan,
  save, apply and delete row so the destination is never ambiguous.
- Saving over an occupied slot now requires a second click on “Confirm Overwrite” within eight
  seconds. The first click changes nothing; the armed state names the exact slot and row title.
- Deleting a saved slot now requires a second click on “Confirm Delete” within eight seconds. The
  first click does not close the panel, delete data or switch models.
- Switching tabs, submenus, selected models or scan candidates clears both confirmations. Expired
  confirmations also clear their armed button state automatically.

## 0.1.70 — Clear custom-slot workflow and restrained console panel motion

- Make custom-slot management explicit: rename controls to Scan Nearby, Next Candidate, Confirm Save,
  Apply Slot and Delete Slot; show the active candidate as `index/count · distance · style` beside
  Next Candidate and show each control's prerequisite in the row detail.
- Keep scan feedback visible while scanning and after cycling candidates, and tell the player when
  there are no other candidates instead of silently changing hidden state.
- Reduce visual noise: remove per-row icon tiles, nested outlines, separate footer card, page badge,
  top-navigation containers and boxed keycaps. Use one accent bar, one flat row highlight and one
  consistent inline icon language.
- Reduce list density from 12 to 10 taller rows with more breathing room while retaining the
  top-right panel height and all submenus.
- Add 190 ms ease-out focus and screen transitions for keyboard/mouse navigation, tab changes,
  submenu/page changes and panel opening. Rapid input replaces the previous transition instead of
  waiting for it to finish.

## 0.1.69 — Minus hotkey for bilingual panel language switching

- Toggle and persist the panel language with the main keyboard `-` key or Numpad Subtract while
  the panel is open. The shortcut never closes the panel or activates the focused row.
- Show the new shortcut on its own bottom hint row in both languages: `- 语言 / Language`.
- Extend the compact panel and footer by 26 pixels so the extra hint row remains inside a clear
  status region without crowding the list or window border.

## 0.1.68 — Distinct panel surface, stronger focus and icon-led navigation

- Give the compact panel an opaque dark surface, a visible warm-gold outer frame, an inner
  outline and separate header, navigation, list and footer regions so it reads as an independent
  window over the game instead of blending into the scene.
- Rebuild visual hierarchy: bold studio title, compact icon tabs, a gold context row, page badge,
  framed list, distinct semantic icons and a dedicated status/controls footer.
- Remove alternating purple row strips. Normal rows use neutral dividers, hover uses a subtle
  neutral surface, and keyboard focus uses a full warm-gold border, solid focus surface, left
  accent bar and gold icon tile. The currently equipped state remains a separate green marker.
- Add vector icons to top-level tabs and every list item, plus keycap-style navigation hints for
  selection, category switching, scrolling, apply, close and panel toggle.
- Keep all existing input hit areas, submenu behavior, custom-model groups and modal input
  isolation unchanged.

## 0.1.67 — Taller hierarchical list and visible custom-model groups

- Increase the compact top-right panel to 430 × 650 and show 12 rows at once.
- Split every top-level tab into smaller submenus instead of combining browsing, state and action
  entries in one long list. Every submenu has an explicit Back row.
- Expose all thirty custom-model slots through three fixed submenus: 1–10, 11–20 and 21–30.
  Built-in models, model application/slot management and restore/diagnostics are separate pages.
- Split wardrobe browsing into native, curated, favorites, recent and action submenus; split
  mix-and-match into parts, outfits and action pages; split saved outfits and profiles into list and
  action pages.

## 0.1.66 — Compact top-right list panel with keyboard and gamepad navigation

- Replace the large card-grid panel with a 430 × 520 compact list anchored to the top-right.
- Keep every existing page available through a flat tab strip and scrollable rows; row states show
  active, owned, not loaded, saved, empty and unavailable states without card containers.
- Move list focus with the keyboard movement bindings from `Vodka\bindings.ini` or the configured
  gamepad movement controls. Confirm applies/activates; cancel closes; `=` still opens and closes.
- Support XInput and SDL3 controllers, including D-pad and left-stick navigation with repeat.
- Preserve modal input isolation, mouse selection/double-click compatibility and the existing 300
  outfit catalogue, 30 custom slots, profiles, mix-and-match and native compatibility actions.

## 0.1.65 — Restore saved clothes after switching models

- Clear every current composed-look retry after the game accepts a new model commit, including a
  retry for the same look pointer. A leftover same-look retry used to block the saved
  original-outfit restoration queue, so A → B → A restored A's body but left the previous outfit.
- Queue the target model's saved original outfit as a dedicated post-commit continuation instead
  of routing it through the speculative wardrobe-retry guard.
- Accept both the classic `vodka.exe` and the renamed `vodka-continued.exe` in the installer,
  delayed installer and uninstaller.

## 0.1.64 — Keep legs and body complete after sleep/wake

- Detect the mixed complete-body look produced by a sleep/wake cycle and rebuild it around the
  selected model's own head, torso and lower body before handing it back to the game.
- Refresh the selected model and outfit through the streaming bridge when that mixed-body
  signature appears, because a time skip can recycle the world without firing the usual session
  hook.
- Force one delayed local re-application for the repaired wake look so a stale pending retry can
  no longer suppress the second pass after model resources finish binding.
- Refuse any mod-driven local dress request that is missing the selected model's complete
  head/body/legs instead of showing clothes and hair without the lower body.
- Save pre-switch original outfits from the visible body of the model being left, never from the
  newly selected model or its composition cache.
- Clear a character's older saved clothes when that character is visibly wearing its native
  outfit, so switching away and back cannot revive a stale original-outfit record.

## 0.1.63 — Independent original-game look memory per character

- Migrate the single `lucia_original_outfit` record into independent entries for Lucia, Mandy,
  Vicki, Bailey and all thirty custom model slots.
- Persist each model's own original-game clothes, hair, make-up, nails, tattoos and removable
  accessories in `lucia_original_outfit_<model>` fields.
- Before switching models, save the current look under the model being left; after switching,
  restore only the target model's own remembered original look.
- A first-time model with no saved record starts from its native outfit instead of inheriting the
  previous model's clothes.
- Rebuild remembered original looks through the full composer so unclassified native garments are
  preserved, and clear a custom slot's old original look when that slot is overwritten or deleted.

## 0.1.62 — Preserve the complete saved player look

- Upgrade `lucia_original_outfit` from garment-only data to the player's clothing plus portable
  appearance layers, including hair, make-up, nails, tattoos and removable accessories.
- After the selected model becomes readable at startup, inspect the first serialized kind-3 save
  look, subtract that model's own appearance and native garments, and merge only the player's
  remaining layers into the protected look.
- Keep a valid legacy clothing record when recovery produces no new garments, while allowing
  player make-up and accessories from the current save to fill the missing appearance categories.
- Accept partial serialized save looks (for example the observed 28-piece Mandy save record)
  using the resident source model as the identity baseline, and retain unclassified native
  wardrobe garments that are absent from the static Z-ROX clothing tables.
- Re-apply the recovered full look before model-default clothing can replace it, and preserve the
  recovered appearance when later confirmed native wardrobe actions update only garments.

## 0.1.61 — Component Mix & Match, stability, recovery and character profiles

- Remove the scene-safety gate. Character selection, preset outfits, saved player outfits and
  profile actions now execute directly instead of being rejected as “安全模式”.
- Add one-click **Full Restore** for original Lucia. It clears Mod-owned model/composer state and
  rebuilds native Lucia without deleting saved clothing presets or custom model slots.
- Add local **Export Diagnostics**. Reports include settings, Mod logs and both Luau workers, but
  deliberately exclude saves, account identifiers and game archives.
- Protect the player's genuine game-owned outfit in a separate `lucia_original_outfit` record.
  If the game serializes a panel/model appearance into a save, the first authoritative load
  request restores the protected native clothing instead of carrying that panel look forward.
  Explicit native wardrobe Apply updates the protection record; Mod-generated looks do not.
- Capture the save's first authoritative kind-3 outfit before the selected complete model has
  published its `wearing()` state. Previously that false state could skip the raw save outfit,
  leave `lucia_original_outfit = off`, and rebuild the character with its built-in clothes after
  restarting the game.
- Add persisted outfit favorites and a newest-first recent history. The wardrobe sidebar can
  switch between All, Favorites and Recent with the same single-click selection, double-click
  apply, wheel paging and resource prefetch behavior as the full catalogue.
- Add configuration export and latest-backup restore on the My Outfits page. Restore validates the
  file and requires a second confirmation click within eight seconds; it never touches game saves.
- Add a **Character Profiles** page with five independent slots: Mandy, original Lucia, Vicki,
  Bailey and the current custom-model slot. Each profile stores model/body choices, outfit
  selection, all 18 outfit presets, default outfit, favorites and recent history as stable hashes.
- Add `.mcsprofile` file export, native Windows file-picker import and offline `MCS1.` clipboard
  share codes.
  Codes use bounded binary fields, Base64URL encoding and a FNV-1a integrity checksum; malformed,
  truncated, wrong-role or out-of-range profiles are rejected before the current settings change.
- Profile imports and pasted codes require a second confirmation click within 20 seconds. Applying
  a profile uses the existing appearance pipeline and never includes game saves, account data,
  runtime pointers or the save-specific native-outfit protection record.
- Roll the runtime back to the verified `alpha 3.06.86` baseline captured in the 15:09:51
  pre-update snapshot. The companion `protagonist_voice.luau` and the main Luau worker are
  restored from that snapshot.
- Replace the voice worker's destructive action-point reset with a passive observer. Body and
  outfit swaps keep the game-provided playable identity, so event scripts own their voice,
  subtitles, lip-sync and option responses without interference from the Mod.
- Re-publish the playable Lucia/Jason identity to the action-point presentation layer after a
  complete-body rebuild. Mandy/Vicki/Bailey/custom peds keep the game's character hash, while
  action-point reactions and dialogue now receive the appearance and character-voice binding
  expected by event scripts. The Mod still never clears the event's dialogue context.
- Normalize every game-script request to `_SET_PLAYER_ACTION_POINT_APPEARANCE` and
  `_SET_PLAYER_ACTION_POINT_CHARACTER_VOICE` for the local player to the current playable
  Lucia/Jason identity. This covers world random events, side missions and main-story action
  points through their shared native surface instead of fixing one event script.
- Keep `ENTITY::GET_ENTITY_MODEL` and `PED::IS_PED_MODEL` untouched for shops, vending machines
  and ordinary interactions. Hook both `_SET_PLAYER_ACTION_POINT_CONTEXT_NAME` and
  `_SET_PLAYER_ACTION_POINT_DIALOGUE_CONTEXT`, matching the full or short interactive-event names
  and their known hashes. Only that scope activates compatibility queries. During the scope,
  local-player model queries return the current playable character's complete native model key
  (Lucia or Jason), including the upper 32 bits stored by the game. The alias is disabled when the
  context ends or a non-PSP context takes over.
- Record compact diagnostic observations for action-point presentation, context-name,
  dialogue-context and model-alias calls so the exact event-script entry path can be verified from
  the Mod log without changing normal interactions.
- Resolve the first action-point native argument as the `Ped` handle the game actually passes,
  instead of treating it as player index `0`. This makes PSP context matching, dialogue-context
  matching and model-query aliasing reach the real local-player calls.
- Accept interactive action-point context records from the event's NPC Ped handles as well as the
  local player. The compatibility alias remains restricted to local-player model queries.
- Keep a submitted native wardrobe/accessory retry alive during a transient unresolved-owner
  frame instead of silently cancelling it. The worker still validates the exact captured Ped and
  generation before applying, preventing the “原版衣服换不上、饰品戴不上” failure.
- Capture SDL controller Apply edges while the local owner is briefly unresolved, and accept the
  delayed native look record for up to two seconds after the click. This fixes salon hairstyles,
  delayed wardrobe records and accessory applications without carrying a stale click forward.
- Route fixed Mandy and Vicki selections through the same live-composed playable-ped startup as
  saved custom slots instead of borrowing their NPC records. This keeps the local player's
  playable identity intact for action-point dialogue while preserving native outfit confirmation,
  accessories and salon hairstyle edits.
- Add a dedicated **Mix & Match** panel page for the 300 curated outfits. Whole outfit, top,
  outerwear, bottom, one-piece, shoes and socks can be replaced independently while the current
  model identity, hairstyle, make-up and all unrelated garments stay unchanged.
- Read component availability from the decoded catalogue before accepting a click. Cards missing
  the active part are labelled **Missing part**, double-click cannot apply them, and the Apply
  button stays disabled instead of entering an invalid composition.
- Reuse the existing composition cache, generation checks, bounded retries, progress display and
  outfit saving pipeline for every mixed result. Successive part changes retain the previously
  selected components, and the final combination can be saved from **My Outfits**.
- Treat one-piece garments as occupying the upper/lower layout: switching between a dress or
  jumpsuit and separate tops/bottoms removes only the conflicting garment layers, while retaining
  independent outerwear, shoes and socks.
- Keep the Mix & Match page bilingual, mouse-wheel paged, hover-prefetched and isolated from the
  ordinary complete-outfit page, which continues to apply complete outfits.

## 0.1.60 — Fast, validated hot clothing switching

- Ignore the native composer's persistent shared outfit base layer (`0x283dec85`) when validating
  a clothing toggle. The composer legitimately retains this layer even when the target outfit does
  not list it; the old exact comparison treated a valid switch as missing appearance and retried
  indefinitely.
- Use the normalized garment-set comparison for native-look caching, saved-outfit cache validation
  and both sides of the clothing toggle, so switching back to model-native clothes applies instead
  of waiting for a later model rebuild.
- While the wardrobe panel is open, pre-compose the exact next clothing-toggle target in the
  background. The first click can reuse the prepared composer record instead of waiting for a new
  outfit record to register after the click.

## 0.1.59 — Safe multi-record complete-model hot switching

- Allow one live session to retain several borrowed character records. Switching from Mandy to
  Vicki/Bailey/custom now writes and builds the new selected record immediately instead of
  postponing it until the next save load or cutscene.
- Never restore an older borrowed record while its complete-body ped may still be alive. Previous
  records remain intact until a session boundary, preventing the Mandy-to-Vicki live-switch crash
  that originally caused complete-model switches to be deferred.
- Reuse an existing borrow when switching back to a previously selected model, preserving the
  original restoration table captured on the first borrow instead of reading already-lent values.
- Restore every inactive borrowed record at a new session boundary while keeping only the selected
  model's current borrow.
- Make the preview-confirm action apply the confirmed fixed model immediately, and remove UI text
  that incorrectly required a save reload after switching models.

## 0.1.58 — Exact source Look readiness before composition

- Add a C++ exact-look residency query that resolves the selected model, Outfit hash and 16-byte
  look identity, then asks the game loader whether that exact pair is ready. Aggregate
  `loaded=3/4` counts are no longer enough to start composition.
- Wait before composing cached Mandy/Vicki/Bailey/custom model layers when the exact source look is
  still streaming. The `04-15-28` recording showed a cached Mandy look repeatedly composing into
  the same unreadable address for over 30 seconds while one of four retained Mandy Outfits was
  still unloaded.
- Delay panel native presets until the selected Mandy source look is ready, and request the exact
  model outfit again instead of building an invalid look from stale pieces.

## 0.1.57 — Confirmed original wardrobe permanently replaces a panel preset

- Release the fixed panel-preset lock after an explicit confirmed native-wardrobe Apply actually
  succeeds, including when that Apply completes through the C++ persistent worker. Leaving the
  wardrobe or rebuilding the selected model can no longer restore the previous panel preset over
  the original game clothes.
- Keep the existing confirmation rules: only a real Wear/Apply edge releases the preset; delayed
  wardrobe echoes and preview navigation remain unable to do so.
- Preserve the accepted native look as the new user outfit before clearing stale delayed state.

## 0.1.56 — Real 0–100% Naked loading progress

- Add the top-centre loading progress card to Naked enable and restore actions. Progress follows
  real work boundaries: anatomy-owner resources count `ready/8` from 8–55%, complete appearance
  composition advances to 68–85%, game/C++ confirmation waits at 95%, and acceptance finishes at
  100%.
- Keep background Naked resource prewarming silent; the progress card appears only after the
  player explicitly clicks Naked.
- Show Naked-specific completion and timeout messages instead of the generic clothing text.

## 0.1.55 — Composer address-reuse safety, richer persistent apply coverage and Naked prewarm

- Protect every live composer address from pool eviction, including pending outfit commits, Rust
  retries, pending registrations, wardrobe transactions and the C++ worker's exact source look.
  All references are invalidated together when a composer state is released, eliminating stale
  address reuse that could show a different model's outfit after the game recycled the allocation.
- Route refused Naked looks and refused settled native-wardrobe transactions through the C++
  persistent apply queue. The 03-56 recording showed both paths still falling back to slower Rust
  retries or direct calls outside C++.
- Prewarm the eight Naked anatomy-owner model outfits once the world is stable. In the recording
  the first Naked request needed about 21 seconds to stream those sources; prewarming while the
  player is already in the world makes the action immediate instead of starting an 8-model load.
- Preserve Naked state when the C++ worker is accepted and release it cleanly on timeout, without
  recording the naked look as the ordinary saved outfit.

## 0.1.54 — Session-safe C++ residency, repeat model switching and appearance continuity

- Refresh every stale C++ model+Outfit handle after the game rebuilds a session or recycles its
  streaming request manager. A table entry is no longer treated as proof of residency: the native
  layer checks the game's loaded state and re-requests the exact pair after a bounded grace
  period. This fixes the `loaded=6 → loaded=0` Naked and original-outfit failure in the
  `03-32-18` recording.
- Keep processing model selections, Naked source preparation and the C++ apply worker while the
  game temporarily exposes an unresolved ped record during a live-model transaction. A second
  click now supersedes the first model instead of being discarded, while outfit-only actions stay
  blocked until ownership resolves.
- Preserve an unreadable live-model composer record for the existing eight-second registration
  window instead of destroying and rebuilding it on every retry. Selected model source looks are
  also retained through the C++ loader, removing the repeated unreadable Vicki/Bailey/custom
  composition loop.
- Cache each model's latest accepted hair/make-up/accessory appearance and refresh that cache after
  native presets and outfit commits. Switching back to Mandy now restores Mandy's player-selected
  hairstyle instead of reviving the other model's look or Mandy's default source hair.
- Fix the zero source-key path in the outfit toggle and reduce repetitive native-loader log noise.

## 0.1.53 — C++ native outfit residency and persistent apply worker

- Move the hot model+Outfit ownership path into a native C++20 module. Mandy's native wardrobe
  source, Lucia's original wardrobe source, dynamic guest sources and anatomy-owner models are now
  retained through the verified 1.0.2.1 request API instead of depending on a nearby NPC or a
  one-frame transient look pointer.
- Add a persistent C++ clothing transaction worker. A first dress refusal no longer drops the
  selected look: the worker retries the exact same 16-byte look every 16 ms for up to 15 seconds,
  survives panel focus changes and frame-rate spikes, and completes as soon as the game accepts it.
- Validate the local-player pointer, model generation and outfit generation before every native
  retry. A story handoff or a newer model/clothing/panel choice cancels the old job, preventing a
  stale Lucia transaction from being applied to Jason or replacing a newer selection.
- Keep source resources resident for Mandy's native presets, the saved player outfits, original
  Lucia clothes, guest catalogue outfits and the complete dancer-style Naked body. This removes the
  cold-source pattern seen in the 03:06:50 recording where outfit 4, Vicki street 01 and native
  outfit 1 each had to be selected again.
- Replace raw game-memory reads in the C++ loader with guarded `ReadProcessMemory` validation for
  the model, Outfit list, count, data table and every entry, and retain the checked executable
  prologues before any game call is allowed.

## 0.1.52 — Reliable Naked anatomy and original-outfit loading

- Hold each anatomy-owner ped **together with its outfit** through the verified 1.0.2.1
  model-request API, matching Modmee/Z-ROX. A bare `REQUEST_MODEL` kept ped meshes resident but
  did not retain the wardrobe outfits that provide the nipple, lower-anatomy and pubic-hair
  layers, so Naked repeatedly timed out without composing a complete body.
- Retain Lucia's exact source outfit while original clothes are being composed. This keeps the
  hairstyle, garments and accessories resident even when Lucia's NPC is not nearby.
- Keep a freshly composed look for an eight-second verification window instead of destroying it on the
  first unreadable `look_pieces` call. Original outfits and Naked now retry the exact owned look
  while archive registration completes, avoiding failed loads and repeated expensive recomposition.
- Extend automatic Naked preparation to 30 seconds and release a completed Naked look cleanly if
  the game refuses it instead of leaving a stale enabled flag with ordinary clothes still visible.
- Fix the runtime version string so it follows `Cargo.toml` instead of reporting the old 0.1.46 label.

## 0.1.51 — Complete dancer-style Naked body

- Rebuild Naked from the selected model's stable body/appearance layers instead of filtering
  the current worn snapshot. The old path failed with "naked could not be prepared" whenever a
  preset or previous naked cache no longer contained a classified garment to remove.
- Add complete female dancer/nudist anatomy: skin colour, upper nipple geometry, matching lower
  anatomy and pubic hair. Exact body-to-anatomy matches and nearest-tone fallbacks cover Lucia,
  Mandy, Vicki, Bailey and recorded NPC models.
- Request the required anatomy-owner models one at a time through the streaming bridge and keep
  retrying automatically until the complete look can be composed; the player no longer has to
  click Naked repeatedly while resources load.
- Hold the game's verified lower-anatomy content tag while Naked is active and release it when
  Naked ends, the model changes, an explicit outfit is chosen or the plugin shuts down.

## 0.1.50 — Salon hairstyles across every model family

- Import all 183 adult-NPC hair-slot hashes from Modmee Character Editor's game capture.
  Sixty-six of those native hairstyles were previously unknown to every local hair table.
- Recognise NPC-only native hair on recorded custom models, so switching to a shop hairstyle
  replaces the old cut instead of leaving it layered underneath.
- Add a cross-model regression covering Lucia, Mandy, Vicki, Bailey and an NPC-only custom
  hairstyle. Each model family keeps its hair colour, make-up, accessories and clothes while
  the confirmed salon cut replaces only the previous hairstyle.

## 0.1.49 — Complete salon hairstyle catalogue

- Import all 232 game shop hairstyle hashes from Modmee Character Editor's exported wardrobe
  catalogue, so cuts missing from Z-ROX and the guest-outfit tables are recognised as hair.
- Fix the barber case where selecting **Wavy High Ponytail & Braids** (`0x0532d9d4`) changed only
  the hair colour: the cut had been appended as an unknown garment, growing the look from 45 to 46
  pieces while leaving the previous hairstyle visible.
- A confirmed salon cut now replaces the old hairstyle as one appearance edit while preserving
  the current hair colour, make-up, accessories and clothes. Added a regression covering the
  exact recorded cut and a sorted/count check for the complete catalogue table.

## 0.1.48 — Recoverable model switching and explicit-only wardrobe apply

- Reject and immediately release composer look pointers whose records cannot be read. The old
  one-frame retry kept dead pointers such as Vicki/custom-slot compositions alive for minutes,
  leaving the live-model transaction pending, freezing the progress card and blocking the panel.
- Release a failed live-model target when its bounded retry window expires, so an unsuccessful
  model switch can never permanently prevent `=` from opening the panel again.
- Add a bounded, generation-tagged retry for composed Mandy native outfits instead of retaining
  an unreadable look pointer. Native outfits can rebuild on the next game tick when the composer
  needs a fresh state.
- Require a fresh Wear/Apply input for every native wardrobe, shop and salon selection. Complete
  multi-garment previews are no longer auto-committed without Apply, and an old Apply edge only
  has a 250 ms grace for the matching delayed record. Selecting another outfit, hat, glasses or
  hairstyle cannot inherit the previous confirmation.
- Restore normal hat/glasses/hair preview handling after model switches by keeping the visible
  model and outfit baseline intact when a switch fails or is superseded.

## 0.1.47 — Preset model handoff, missing-source loading and progress overlay

- Treat selecting the fixed model that is already visibly active as an idempotent choice. It no
  longer resets the runtime, discards the cached composition and spends several seconds rebuilding
  the same Mandy model after a panel outfit was applied.
- Capture the visible outfit even when it came from a fixed Mandy preset, so switching to another
  model carries the selected clothes instead of reverting to that model's native outfit.
- Extend the guest-outfit source-model retry budget from 48 ticks (under one second) to 360 ticks
  (about six seconds). Delights and Joh stage looks can finish activating and streaming instead of
  stopping with missing tops, bottoms or shoes.
- Add a click-through 0–100% progress card at the top centre of the screen for model switches,
  panel outfits, native wardrobe changes and original Lucia clothing. Percentages follow real
  resource, composition and game-confirmation stages; 100% is held briefly before hiding.
- Clear the progress card on superseded, refused or timed-out requests so it cannot remain on
  screen as a false loading state.

## 0.1.46 — Barber records, custom model cache and switch latency

- Preserve every currently worn garment when the game sends a hair, make-up, nail or accessory
  record with no clothing layers. Barber/cosmetic changes no longer replace the outfit with a
  clothes-less composition.
- Persist each custom model's exact look record and full component/state table to
  `mandy-model-cache.ini`. Switching away and back no longer depends on the game retaining a
  transient source-look pointer, and the cache survives a game restart.
- Rebuild or reuse a cached model composition from its saved layer table when the previous
  composer pointer has been reclaimed, then attempt the switch immediately instead of always
  waiting for a delayed reload.
- Allow one-frame composer registration and validate the exact body, garments and hairstyle before
  applying a deferred look. This removes the repeatable Mandy native-outfit 2/8 no-op cases.
- Stop the settings watcher from launching a second copy of a panel-owned model switch. The
  duplicate request previously cancelled the first pending commit about one second later and
  added an extra streaming wait.

## 0.1.45 — Preset appearance guard and wardrobe performance

- Clear an old native-wardrobe Wear confirmation whenever a panel/model outfit action begins.
  Delayed Lucia wardrobe echoes can no longer be mistaken for a new Apply and replace Mandy's
  chosen hairstyle after a native outfit preset.
- Require a fresh native Wear edge before a panel preset yields to the game's wardrobe. This
  keeps the selected model's current hair, make-up and accessories until the player explicitly
  confirms another native outfit.
- Leave Naked mode on every explicit outfit action, so a stale naked-retry flag cannot intercept
  later clothing or leave newly switched models visually clothes-less.
- Skip a complete native wardrobe rebuild when every rendered body, appearance and garment pair
  already matches the visible ped.
- Reuse complete original-outfit compositions by stable content instead of including the previous
  look pointer, allowing repeated Apply actions to hit the existing composer cache.
- Delay speculative wardrobe warming until navigation has been idle for 420 ms instead of
  composing every outfit crossed during a fast scroll.
- Stop publishing unsupported direct outfit requests for component-pack sources, and change the
  Luau worker to retry invalid zero handles only twice before backing off. This removes the
  120 ms native-request/log storm that delayed subsequent outfit and model switches.

## 0.1.44 — Panel-open crash hotfix

- Remove the unverified `VISE::_LOAD_OUTFIT_COLLECTION` and
  `MISC::_REQUEST_OUTFIT_FROM_MODEL` calls introduced in 0.1.43. A component-pack request could
  leave an asynchronous native task behind and terminate VODKA shortly afterwards while the
  character panel was opening.
- Keep the verified `VISE::_REQUEST_MODEL_OUTFIT` path for playable models and retain zero-handle
  validation, resident-model waiting, retry throttling and load-command coalescing.
- Restrict the modal input guard to the verified per-control disable API. Opening the panel no
  longer mutates player control or firing state while a borrowed complete body is active.
- Add focused panel-opening trace messages and a dedicated `protagonist-swap-panic.log` panic hook
  so a future Rust panic records its exact source instead of terminating silently.

## 0.1.43 — Compatibility reliability and streaming requests

- Validate the complete component:state pair for every hairstyle layer instead of accepting a
  disabled/empty state with the same component hash. Original outfits, My Outfits, native outfits
  and catalogue outfits now all reject incomplete hair compositions for Mandy, Vicki, Bailey,
  Lucia and custom slots.
- Recover the selected model's source hairstyle when a transient clothing-only record omits all
  hair layers, and allow an already frozen hairless appearance baseline to repair itself without
  overriding an intentional player-chosen hairstyle.
- Keep queued outfit/model retries during the game's transient ped-record reset. Previously the
  unknown ownership state was incorrectly treated as a Jason handoff and cancelled the retry,
  producing the observed 0.4–3 s delay after an otherwise valid Apply.
- Continue a panel transaction during that brief handoff only when it carries the exact validated
  Lucia ped pointer; confirmed Jason ownership remains blocked.
- Fix the Luau streaming companion treating an unset 16-byte NUL native handle as success. Model
  outfit requests now wait for the model to be resident before requesting its look, and pending
  model loads no longer release their own streaming reference every retry.
- Replace the invalid `_REQUEST_OUTFIT_COLLECTION(collection)` call with VISE's outfit-collection
  loader for component-pack sources, and reduce model/outfit retry intervals from 4 s/800 ms to
  250 ms/120 ms.
- Coalesce identical model/outfit load commands for 80 ms before the Rust bridge writes them to
  disk, avoiding the same temporary-file/rename cycle on every game frame while a resource waits.
- Rename “Mandy 原版套装” to “原版套装 / Native Outfit”, since those slots are applied to the
  currently selected model rather than switching the model back to Mandy.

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
