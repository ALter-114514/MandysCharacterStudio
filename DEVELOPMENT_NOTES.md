Development notes for Mandy's Character Studio 0.1.41 (formerly MandyLove++, internal alpha 3.06.81), authored by Alter and based on the Protagonist Swap Mod by Sweet-Victory (https://github.com/Sweet-Victory/protagonist-swap-mod). It provides selectable Mandy / original Lucia / Vicki / Bailey models, wardrobe presets, 30 custom models and nine player outfit slots.

Alpha 3.06.81 makes hook and window messages share one typed press/release recognizer. Cards are the only targets that use double-click to apply. Changing page, tab, panel session or focus invalidates the gesture; exact slot IDs are carried in explicit requests. Player outfit slot saves write portable garment hashes without changing equipped clothes or the active model. The outfit toggle keeps a separate session capture of the original game outfit and does not let an applied panel preset overwrite it.

Alpha 3.06.80 adapts Modmee v0.42.0's preview/confirm separation for native wardrobe deltas. A settled, unconfirmed candidate may compose once on the game thread if there is capacity. Only one unpublished preview state may be retained, without dress, an extra loader request, or a persistent write. Apply rebuilds the plan from the current visible outfit, checks the exact ordered layers, archive and model generation, and validates the prepared result before promoting it. The existing retry path handles a cold, changed, incomplete, or evicted preview. To measure in game, look for `native wardrobe preview warmup` and `Apply-to-dress` in `mods/protagonist-swap.log`.

Alpha 3.06.79 adapts Modmee v0.42.0's salon delta approach to the existing Rust outfit transaction. Identified cosmetics do not consume a garment slot or use anonymous tail displacement, hair variants retain unchanged support meshes, and a new hairstyle includes its shared components. Exact make-up/tattoo edits no longer reset the entire category. The existing preview/persistence and current-model generation rules remain in place. The panel separates the selected card from the active model, adds a visible apply button, and describes whether outfit resources are ready rather than implying ownership.

Alpha 3.06.76 replaces the panel's one-way Restore Default action with a session two-way **切换衣服** toggle. The first press captures only the currently visible garment set as the player's side and applies the selected model's own native garments; the second press restores the captured garments. A manual outfit change becomes the new player side and switches to the model's native clothes on the next press. The persisted **设为默认** outfit remains as a fallback when the session starts in the model's native clothes, while model hair, make-up, tattoos, eyewear and accessories remain untouched. Model/session resets clear the transient pair. The release suite covers bidirectional swapping, manual recapture, fallback use, and error cases; all 237 tests pass.

Alpha 3.06.75 closes the remaining old-save cache reuse path. New session creation already cleared the Mod-side model and composition caches, but a fixed/custom selected model could still pass a complete native save record straight through when it had a valid body and clothes but no hair. Pass-through now requires the selected model's hair presence as well; otherwise the old look is rejected and rebuilt through the original-outfit composer using source files and the current model baseline. The complete 236-test release suite passes.

Alpha 3.06.74 removes the artificial wait from explicit native wardrobe Apply. The 200 ms settle window is now used only for passive previews; a confirmed Wear edge is due on the next game tick. A second explicit click advances the outfit generation and cancels older pending commits/retries so the newest request wins. The physical click remains bound to the same bounded wardrobe burst so the native final garment stage can immediately replace the first stage without another click. Original Lucia outfit source files are requested once per exact look before composition, and a body-and-garment result that silently omitted the requested hair is rejected and never cached. If the source hairstyle is still unavailable, the selected model's native hair is restored from its model baseline while the requested clothes and portable cosmetics still apply. The complete 235-test release suite passes.

Alpha 3.06.73 fixes the remaining original-clothes Apply failure shown in the 2026-12-21 22:24 runtime log on a slow VISE instance. The second physical Apply click arrived while the previous wardrobe stage was still retrying; the old code consumed that newer click as part of the old stage, then discarded the terminal record that arrived 10.206 seconds later with the final selected garment layer `e8b29e92`. Each candidate now remembers the exact Wear timestamp that first confirmed it, successful stages consume only that timestamp, and a newer click survives for the next delayed stage. Follow-up confirmations generated while an already confirmed stage is retrying receive a 15-second binding window. Base-only/no-op stages no longer spend the preserved click. The complete 232-test release suite passes.

Alpha 3.06.72 fixes the 2026-12-21 21:24-21:51 live wardrobe failures. The intermediate native record inserted `e3213548` and `776b20b8`, which were shared presentation base layers, into the "new clothing" delta; excluding them from every wardrobe diff and tail calculation prevents the hidden menu base from being composed over the visible outfit. The headgear pair `46f4d9d2:9c783318` / `eb02335a:44e21c90` was also observed swapping while sunglasses stayed unchanged; both are now classified as Headwear instead of falling through the clothing-tail path. Finally, a helmet plus its hair-state switch now counts as two logical components rather than three state pairs, retaining the four-second accessory confirmation window. The complete 230-test release suite passes.

Alpha 3.06.71 changes clothing priority to the game's original outfit. The stored `lucia_preset` slot remains visible as a remembered selection, but a session-local active flag starts false on every world/save load and is set only by an explicit panel Apply. The persisted `lucia_default_outfit` no longer auto-overrides startup or model rebuilds and is reserved for the explicit Restore Default button. Live model switches capture the currently visible original garments in a session-only field, restore them onto the rebuilt model, and clear the capture on explicit clothing changes or a new session. This keeps original clothes authoritative without losing them during model changes. The complete 225-test release suite passes.

Alpha 3.06.70 closes the last indirect ownership path left after the explicit backpack implementation was removed. A kind-1 record whose component is not a recognized original garment, hairstyle, beauty layer or accessory is no longer sent through the single-item composer, cached, replaced or retried; it returns to the game untouched. Known original-Lucia clothing and accessories keep the normal live composition path. This keeps game-owned non-clothing state outside MandyLove++ and adds a regression covering known garments/accessories versus unknown runtime layers. The complete 223-test release suite passes.

Alpha 3.06.69 fixes the remaining original-Lucia clothing/accessory apply failures observed in the 2026-12-20 recording and runtime log. Two independent faults were responsible: the 4 ms sampler never checked the keyboard `X` key that LARP maps to controller X, and unconfirmed wardrobe previews were discarded after the 200 ms burst settle even when the player pressed Apply seconds later. Pending previews now survive for 30 seconds (refreshed by newer selections), Apply keys are parsed from VODKA's `bindings.ini`, and SDL3 gamepad South/Cross plus West/X are polled on the game thread in addition to XInput. A confirmed Apply can no longer be mistaken for a stale wardrobe entry echo. All backpack/carried-layer tracking, filtering, re-attachment and cache invalidation were removed; those game-owned layers are completely outside MandyLove++ again. Both new policy regressions and the complete 222-test release suite pass.

Alpha 3.06.68 fixes original-Lucia clothes and accessories not applying after alpha 3.06.67. Runtime records showed that 0.1.27 had reverted to requiring a fresh Wear edge for every native record, while the low-FPS game hook could miss short mouse clicks after the game consumed GetAsyncKeyState's press bit. The complete-body plus complete-multi-garment safety fallback from alpha 3.06.54 is restored, without allowing a single-jacket exit echo to pass. Wear input is now sampled on a dedicated 4 ms thread, remains ignored while Jason owns the local player, and excludes clicks on the MandyLove++ panel. Single garments and accessories use the same reliable input edge plus the four-second delayed-record window. All 222 release tests pass.

Alpha 3.06.67 fixes carried backpack straps disappearing after a model or outfit rebuild. The previous game-carried-layer opt-out correctly kept those layers out of saved presets, but it also removed them from the runtime visible snapshot, so the next composer request had no strap to preserve. Carried layers are now tracked in a separate transient runtime set and re-appended to model switches, shop patches, native/saved/guest outfit compositions, and original-Lucia clothing. They still never enter persisted appearance, outfit caches or presets. The matcher includes the three filing hashes observed in runtime logs, and cached model looks are invalidated when the active carried set changes so removed items do not stick. The release suite now has 222 passing tests.

Alpha 3.06.66 fixes headwear, face-cover and eyewear not applying from the native wardrobe. Runtime records proved that one-item accessory replacements can arrive 0.37-2.65 seconds after the Wear action, while the previous 1500 ms window expired first. Tiny one-item raw-record deltas now receive a four-second confirmation window; complete saved outfits retain the shorter 1500 ms window and the one-edge/one-burst rule. The input poller also reads `GetAsyncKeyState`'s press-since-last-poll bit and accepts Enter, Space, mouse-left, and gamepad A/X, so a quick click released between game frames is no longer lost. Regression coverage checks the 2.654-second accessory delay, full-outfit isolation, and quick-click edge detection.

Alpha 3.06.65 fixes original-Lucia clothing on the three fixed replacement models. The native wardrobe only attaches its dedicated Wear edge to a record that can complete up to roughly one second later; alpha 3.06.64 used a 750 ms lead and discarded the valid Mandy, Vicki and Bailey records as category navigation. The lead is now 1500 ms, the one-edge/one-burst consumption remains intact, and regression coverage verifies both the delayed confirmation and complete body preservation for all three fixed models.

Alpha 3.06.64 isolates complete model identities by their decoded body profiles instead of applying Mandy's body normalizer to every selected character. Mandy, Vicki, Bailey, Lucia and recorded custom models now retain their own head, eyes and upper/lower body meshes while sharing only the common teeth and skin-material layers. Any complete body from another model is rejected and stripped before a composition is cached or installed, preventing mixed faces, missing heads and wrong-character outfits after model switches. Lucia's shared Mandy/Lucia upper and lower meshes are explicitly accepted so complete original-Lucia wardrobe records pass through rather than being rejected as contaminated. The new mixed-body regression and the full 217-test release suite pass.

Alpha 3.06.58 fixes the remaining panel-flash behavior in the 2026-12-18 recording. With Jason active, pressing `=` repeatedly produced `preset panel: opened with =` followed 0.1-1.0 seconds later by `panel: rejected because Jason is the active local player`. Direct outfit/model work was already blocked, but the overlay window and modal input guard were still published before the next game tick could close them. The `=` toggle now checks local-lead ownership before it changes the OPEN state. Jason and unresolved ownership return immediately, so no overlay, input guard or queued action is created; closing an already-open panel remains allowed for safe handoff.

Alpha 3.06.57 closes the residual Jason isolation hole found in the 2026-12-18 log. Alpha 3.06.55 rejected an action when Jason's ownership was explicit, but treated an unresolved local-lead state as permission. The log showed rejections at 15:37 followed by a Mandy native outfit and Vicki model switch against the same local ped at 15:38. Ownership is now fail-closed: only `Some(0)` permits Lucia work, while both explicit Jason (`Some(1)`) and unresolved ownership (`None`) block it. The every-frame pipeline exits before consuming queued Lucia work, and wardrobe confirmation is not recorded while the local owner is unsafe. Entering Jason cancels all Lucia delayed outfit, model, startup, skin and naked retries once; the modal action is rechecked at consumption time. Local-player outfit hooks and direct dressing also reject Jason, including a stale borrowed-record case. The Jason exclusion regression remains in the 209-test release suite.

Alpha 3.06.56 removes MandyLove++ from the ownership path of game-carried appearance layers. The layer is recognized by its game filing hash, returned to the original game before naked/preset/selected-model logic, and filtered from visible-outfit snapshots, model and game appearance baselines, outfit patches, outfit-owned cleanup, and original-Lucia appearance projection. This is a complete runtime opt-out: MandyLove neither transfers nor restores those layers and never stores them in an outfit cache. Ordinary single-item clothes, glasses, accessories, presets, and original-Lucia outfits are unchanged. A focused regression test covers the bypass; all 209 tests pass.

Alpha 3.06.55 closes the Jason routing hole observed in the 2026-12-18 runtime log. The modal panel was still hard-bound to `LEADS[0]`, so a model click made while Jason owned the local-player ped emitted a Lucia direct-dress transaction against Jason; the log showed `Lucia: dressing the local player ped` immediately followed by Jason's own `left as it is` hook. Panel actions are now accepted only when Lucia is the active local player, and queued actions are discarded when Jason owns the ped. Direct dress requests require both the correct owner and the active ped owner before entering the game's dress routine. Jason's outfit and build hooks return before model composition or runtime-state mutation. First-install initialization, Mandy body repair, and panel prefetch also wait for Lucia, preventing a delayed Lucia retry from consuming its state or changing Jason after a story switch. Jason deliberately receives the game's original model, clothes, hair and accessories. The focused Jason-exclusion regression passes; all 208 release tests pass.

Alpha 3.06.54 fixes the 2026-12-18 wardrobe-exit override. The selected model's complete body is not by itself proof that a native record is a complete saved outfit: leaving the native wardrobe can replay a single decoded biker jacket (`315c9c28`) carrying all body and appearance layers. That record previously bypassed the dedicated Wear check, retried asynchronously and replaced the already-visible 52-layer outfit, leaving only the jacket after exit. The missed-input fallback now requires both a complete selected-model body and a complete garment payload (two or more clothing layers, or one `Full` garment). A single jacket must be freshly confirmed with Enter/X. Multi-garment Mandy native outfits still pass through when the poller misses the key. A focused regression test reproduces the jacket-only record; all 207 release tests pass.

Alpha 3.06.53 separates a requested live model from the model the game has actually accepted. A refused Vicki/Bailey submission no longer leaves the system believing that model is visible, so original Lucia clothing cannot be composed around Mandy while claiming to target another character. Model identity is published transactionally only after the matching dress commit succeeds. Complete native wardrobe records containing the selected model's head, body, skin and teeth are also treated as final Apply payloads when the separate Enter/X poller misses mouse input; Mandy's 41-layer original outfit is no longer discarded as a navigation preview. The two automatic wardrobe entry records remain guarded. All 206 release tests pass.

Alpha 3.06.48 fixes the complete-record gate for the original-Lucia selection. The previous gate rejected every complete native record containing one of Lucia's body components, even when Lucia herself was the selected model. The gate now receives the selected model id: a complete Lucia record may preserve its original game look id for direct application, while Mandy, Vicki, Bailey, and custom-model selections continue to reject Lucia's physical body and compose only portable garments and appearance. Regression tests cover the Lucia pass-through, Mandy rejection, clothing-only input, and mixed foreign-body input.

Alpha 3.06.47 fixes the `0xC0000005` crash recorded after a native wardrobe appearance change on a live fixed model. The matching PDB showed `LOCKED`-to-game `LOAD_LOOK` traffic returning through `full_look_for`, `current_composition_layers`, and the wardrobe tick. The game loader is one-shot-safe, but selected-model composition, model prefetch, native-clothing matching, and cached live-model switches could each request the same exact model/look independently. A per-world-session ledger now keys the direct loader by model number plus the complete 16-byte look; only the first request reaches `LOAD_LOOK`, while every later refresh remains on the VISE streaming request path. Resolved complete source layers are also retained by model id, number, archive filing hash, and exact look, so wardrobe bursts reuse the already-read head, body, skin, appearance and clothing layers instead of re-entering the loader. The request ledger and layer cache are cleared with the other session-owned model caches, and focused tests prove that the first exact request wins, later duplicates are rejected, and a new world session re-arms the request. All 200 release tests pass.

Alpha 3.06.46 closes the remaining native-wardrobe retry loop found in the runtime log. A failed outfit commit now retains the exact self-composed look until its outfit record and files become available; it no longer recomposes a different look every 16 ms. Any later stage of the native wardrobe burst still clears that saved look, preserving the one-transaction ownership guarantee. Copied native wardrobe records are token-preflighted before the dress call, so the historical `record not found` diagnostic no longer leads to a pointless synchronous attempt before the composed fallback. The full audit also added explicit ABI types to every game-function transmute and removed redundant casts, conversions and an identical retry branch. All 194 release tests pass.

Alpha 3.06.45 fixes lead ownership during local-player appearance routing. The game can make Jason the local player during a story-control switch, but the dress hook previously forced every local ped through `LEADS[0]` (Lucia). Record resolution now gives the ped's exact lead record priority and uses a borrowed Mandy/Lucia record only as a fallback, so Jason remains Jason while live/custom Lucia models still route correctly. Lucia/Mandy's persisted default outfit and wardrobe-preset state are also gated to lead 0 in startup, direct application, every-frame transition detection, and saving. Jason can no longer execute the global Lucia default/preset composition path. This removes the path that could replace his body and drop the currently carried kind-1 bag/strap appearance. The mod does not write save-game inventory data. The release suite now has 193 passing tests.

Alpha 3.06.44 prefetches the persistent default outfit's exact Mandy native source look at world-session entry and again when the selected model is first built. Before this change the source archive was requested only after the 2.5-second model-settle delay, so reading a save could display a valid model while some garments, shoes or accessories were still absent from the source archive and entered the composer's retry path. The fix uses the VISE `_REQUEST_MODEL_OUTFIT` command and retries it at most once per 900 ms while the source model is still streaming. The retry is bounded to 16 requests, stops immediately on a default commit, wardrobe entry, explicit outfit/model choice or startup-cancel transition, and marks itself complete after the model becomes resident. The game's one-shot direct `ask_files` loader is then called once per session, which alpha 3.06.23 proved unsafe to repeat. The source slot is resolved from stable clothing hashes rather than a nearby NPC or runtime address. The release suite now has 192 passing tests.

Alpha 3.06.43 fixes the save-load handoff between an outfit already stored on the player and the user's persistent `lucia_default_outfit`. The incoming original-Lucia outfit is composed around the selected model's complete head/body/skin identity first. If that composition is still pending, the configured default waits instead of starting a second asynchronous rebuild; when the save outfit is accepted, it remains a visible fallback but no longer clears the default retry. The transition to the persistent default atomically cancels older save-outfit retries and local re-applications. Opening the native wardrobe or making any explicit panel choice also ends this startup handoff. The release suite has 183 passing tests.

Alpha 3.06.42 fixes the remaining native-wardrobe entry race. The runtime log showed that the world outfit was correct, but the startup default rebuild or a prior panel choice was still represented by the wardrobe's stale save record when it emitted its first complete records; those records produced different outfits before the player clicked Apply. Native wardrobe activity now cancels the stale startup rebuild and opens a four-second/two-record navigation gate. The gate also arms from the panel entry-sync marker, so complete fixed-model records cannot bypass it on the wardrobe page or clothing-selection page. The entry marker remains valid through two minutes of ordinary world play and is consumed by the next native local request, rather than expiring while the player explores. Both automatic entry records stay off the ped, while the first real garment delta and every later complete saved outfit continue through the normal composer and exact Apply path. The native burst settle window is reduced from 280 ms to 200 ms, and missing-body, refused, not-yet-composed and missing outfit-record stages are retried on a 16 ms game tick. The release suite has 181 passing tests.
Build: cargo build --release (Rust, windows-sys 0.61.2 only). The output target\release\protagonist_swap.dll is the mod: winmm.dll beside larp.exe, mandy-love.asi in VISE's plugins folder, or mandy-love.dll in Darner's mods folder.
Alpha 3.06.40 completes the asynchronous outfit-state audit. Native wardrobe stages now keep one outfit generation; explicit clothing choices clear all older deferred work but retain composition caches; store/story/save requests explicitly cancel an unfinished wardrobe burst; and deferred commits are matched by model generation, outfit generation and patch sequence plus exact look identity. Runtime commits capture their creating generations, patch composition has a distinct superseded result, stale retry commits are never queued, and retry success UI requires the accepted look to own the current commit. Live-model caches now separate the model archive filing hash from the composed outfit filing hash, re-check their request generations after file lookup and composition, and refuse to absorb a delayed pre-switch game echo unless it carries the selected model's complete identity. Cached identity publication is transactional, and store-preview ownership is tied to the exact patch request sequence so previewing and then purchasing the same look cannot suppress persistence. The Luau model-request branch was also repaired and now passes the official Luau 0.750 parser. The release suite has 178 passing tests.
Alpha 3.06.38 fixes a native wardrobe Apply regression. Complete records that already carry the
selected fixed model's body now pass directly to the game before debounce composition; this
preserves the look identity the wardrobe transaction expects and prevents repeated Apply clicks
from leaving the preview unchanged. Pending bursts keep one settle deadline across failed composer
retries, and every terminal/refused request path now writes a concise diagnostic. All 130 release
unit tests pass.

Alpha 3.06.37 is a full cross-entry state audit. Current visible clothing is now the source for
default-outfit capture and portable preset composition; model-native source clothing is only a
fallback while the selected model is loading. Panel presets, original Lucia outfits, shop deltas
and native wardrobe changes all commit their clothing and appearance baselines together. Restoring
a saved default or wardrobe preset now reuses a cached look only when both its model identity and
its current hair/make-up/accessory set still match, preventing old hairstyles or accessories from
returning. Model switches clear `naked_back`, `user_back`, base-skin markers and per-look retries;
the target model cache remains available for A -> B -> A switching, while clicking the same model
again explicitly refreshes it. Re-applying the active player wardrobe slot is immediate. Persistent
selection methods return failures and roll back atomics when their INI write fails. Preset look
resolution is order-independent after reload. Composer states now own and drop their 16-byte look
boxes on eviction, writable native look records reuse stable per-lead buffers, and `ask_files` uses
a stack work object. This removes the prior unbounded `Box::leak` paths in repeated wardrobe/model
switching. Static PE inspection confirmed that the wardrobe's multi-stage calls all pass through
`game+0x19e4ec8`, while the other five direct `APPLY_OUTFIT` call sites are synchronous internal
builds and remain outside the debounce path. All 129 release unit tests pass.

Alpha 3.06.36 fixes the native wardrobe's multi-stage Apply flow. One click emits a base reset,
an intermediate look, and the completed layer set within roughly 160-180 ms. The mod now coalesces
that burst over 280 ms and applies only the settled result, while complete fixed-model records are
also eligible for unchanged pass-through. Entering the wardrobe after a panel outfit change keeps
the world outfit visible and projects only real single-garment deltas over it, so stale pink saved
data cannot replace a white world outfit. The late original layers `283dec85` and `edbb4cec` are
classified as outfit layers throughout the merge. Clothing-only records, custom models, shop
deltas and live cross-model compositions keep the existing composer path. All 118 release unit
tests pass.

Alpha 3.06.35 fixes original-wardrobe looks being mistaken for shop deltas after the 19:16-19:17
runtime log. The 0.1.1 history compared a new wardrobe request with any similar older snapshot,
removed `b274ea8b` and applied only `edbb4cec` + `bcb9eef9`, leaving the visible jacket/top and
trousers inconsistent. Shop previews now require the complete hidden tropical-base signature;
normal wardrobe records take the complete authoritative composition path. Subsequent shop
previews compare only with the immediately previous preview, so A -> B -> A reverse changes work,
and failed previews never advance the raw baseline. Appearance tracking is committed only after
the composer or an exact cache hit succeeds. All 115 release unit tests pass.

Alpha 3.06.34 fixes single-item shop previews and sticky original-Lucia outfit layers observed in
the 16:17-16:29 runtime log. Shoe-store kind-3 snapshots are compared with a bounded history of
native snapshots; when only a small slot delta changed, that delta is composed over the currently
visible outfit instead of exposing the hidden store base. Original Lucia outfit appearance is now
tracked separately from the selected model baseline. When an authoritative outfit changes, old
outfit-owned appearance layers are removed and native model layers are restored where needed.
This prevents tropical shirts, crop tops, formal jackets and backpack straps from remaining on
later outfits. Raw echoes are recognized only while their controlled local re-application is
pending, so returning to the same outfit later still works. All 113 release unit tests pass.

Alpha 3.06.33 fixes the regressions observed in the 3.06.32 runtime log. Prefetching all ten
model cards at once overwhelmed the game's outfit streaming and could leave custom models with
zero decoded pieces; it also warmed Bailey with the previous character's look index. Model
prefetch is now limited to the stable hovered/selected card and uses the target card's own look
index. Wardrobe prefetch is bounded to a four-slot window around the selection. The Luau bridge
now checks `HAS_MODEL_LOADED`, re-acquires a model after streaming/save eviction, and refreshes an
outfit after an eviction instead of trusting permanent session flags. Saved custom slots therefore
load from their stored model key without requiring the scanned NPC to be nearby.

Fixed and custom model loads now use both `_REQUEST_MODEL_OUTFIT` and `ask_files`, with a 32 ms
live retry. Explicit fixed-model clicks remain on the composed-model path while files stream;
they cannot fall back to the legacy `put_on`/`take` route that broke Bailey. If an original Lucia
outfit arrives before the selected model is resident, its piece list is copied and retried for
the same model generation. Successful original-outfit requests use a 96 ms bind/re-apply window
to prevent the clothes-only/hair-and-teeth state. Selecting a saved custom slot no longer
requires the model to be resident first; the persisted row proceeds into the request/retry path.
Failed live-model streaming uses bounded backoff and stops after about eight seconds instead of
rewriting the bridge forever, and component-pack sources no longer receive unavailable model
requests. Source garment requests are still published last. All 107 release unit tests and the
Luau validator pass.

Alpha 3.06.32 moves resource streaming ahead of the user's apply click. While the panel is open,
the mod prefetches the hovered/selected wardrobe slot, warm-loads the visible page one throttled
item at a time, preloads Mandy's native looks, and warms the protagonist-page model cards. Source
outfit requests are now published after current-model resolution, and a user apply always writes a
fresh source request, so a later model request or unblock command cannot overwrite the one that is
actually needed. Already resident model looks no longer trigger duplicate `ask_files` calls.
The Luau control lock performs a full transition only on open/close and reapplies the verified
player group per frame, reducing per-frame control calls from 147 to 49 (about 53 native calls
including player/firing lookups). All 103 release unit tests pass.

Alpha 3.06.31 fixes the frozen cursor introduced by 3.06.30. Physical mouse movement is passed
through so the Windows pointer moves normally across the panel; only left/right/middle buttons,
wheel input and unrelated game keys are intercepted. Camera look remains suspended by the
corrected game control hashes and foreground isolation, while left-button events still travel
through the private single/double-click queue and cannot attack. Closing the panel still clears
OPEN first, immediately releases the guards and restores game controls. All 100 release tests
pass.

Alpha 3.06.30 fixes modal panel input leakage. While the panel is open, private WH_MOUSE_LL and
WH_KEYBOARD_LL guards consume physical mouse and keyboard input before it can reach the game;
left-button press/release is routed through a private queue so single-click selection and
double-click apply still work without firing or attacking. Camera movement, buttons, and
wheel input are swallowed only while OPEN is true. Closing the panel clears OPEN first, making
hook callbacks pass input through immediately, then unhooks both guards and sends the game-side
unblock command. The Luau control lock now hashes lower-case control names (the previous
upper-case hashes matched no game action), the command bridge is serialized so a stale
panel_open=true request cannot overwrite the close/unblock request, and unblock is retried and
also runs on script unload. All 100 release unit tests pass.

Alpha 3.06.29 fixes model-native headwear that could not be removed, single-item shop changes
that alternated between a preset and the player's original outfit, and preset-load latency.
`src/model_accessories.inc` contains 2,401 decoded female headwear hashes split into hats,
eyewear, facewear and earwear. These hashes are classified as
appearance, never model identity, and a complete wardrobe/shop request removes absent headwear
from the saved appearance baseline. Kind-1 dropped/equipped items are composed over the active
model/outfit instead of being handed to the underlying game ped. A duplicate raw shop callback
now preserves its pending local reapplication, while distinct requests that compose to the same
look still receive their own one-shot reapply. The panel prefetches the highlighted source look,
and source streaming/file requests are de-duplicated instead of being republished on every retry.
All 98 release unit tests pass.

Alpha 3.06.7 validates the cached model look's filed hash when a session reloads. A Vicki
selection could keep the old Mandy look pointer while `other == Vicki`, so the stale cache was
accepted and the default outfit composed Mandy's body layers again. A mismatched look now forces
`take(key)` to reload Vicki/Bailey/Mandy's own look, and fixed non-Lucia models resolve their
composition body from the selected model's source look even during the reload transition.

Alpha 3.06.6 resolves a live/custom model's body and appearance directly from the selected model's
source look on every player-clothes merge. It no longer reads a potentially stale `merge_base` or
the actual live ped's record (which can still be Mandy under `lucia_body = theirs`), so switching
to Vicki, Bailey or a recorded custom model and then choosing Lucia's original clothes keeps the
selected model's head/skin/body while replacing only the garments.

Alpha 3.06.5 fixes live-selected models reverting to Mandy when the game wardrobe changes
clothes. With `lucia_body = theirs`, the local player's real record is still the complete model
built at session start (usually Mandy). The local-player branch now routes wardrobe requests
through the live-selected fixed or custom model while `live_model_applied` is set (or a custom
model is selected), instead of letting the game apply them directly to Mandy's record. Native
wardrobe handling remains untouched when no live model switch is active.

Alpha 3.06.4 prefers an exact native outfit already owned by the selected model before calling
the composer. Mandy's eighth native look contains exactly Lucia's default garment set
(dfbf3156, 0f041bfd, a285e721) together with Mandy's complete native head, skin, body and a
valid outfit record/token. The same exact garment-set lookup also handles game wardrobe requests,
so original player clothes no longer need to be rebuilt from raw component hashes when a matching
native look exists. The 3.06.3 post-make overwrite of bytes 4..8 was removed because that field
is the composer's sorted-component content key; changing it made OUTFIT_RECORD_OF return null.

Alpha 3.06.3 writes the selected model's filing hash into the produced look's 12-byte record
(bytes 4..8) after `make`. Alpha 3.06.2 proved the destination field was correct but the
composer still emitted its own generated hash (0x7d3be650) in the look handed to the game, so the
game continued to load Mandy's body from the wrong archive. This build also keeps the selected
model's appearance rule and contains no post-3.06 model-swap or vehicle code.

Alpha 3.06.2 forces the game composer's wardrobe field to the selected model's filing hash on
every composition. The previous code wrote that field only when it was empty; the game can
pre-fill it with the source outfit's value, so a Lucia-clothes merge over Mandy was filed under
Lucia's archive and Mandy's skin/body materials failed to load. This build also keeps the
alpha 3.06.1 appearance rule (the selected model keeps its own head/skin/hair; the Lucia clothing
record supplies garments only) and contains no post-3.06 model-swap or vehicle code.

Alpha 3.06 restores the exact alpha 2.99 rule for the player's own / Lucia's clothes on a selected
model. Non-Mandy complete models (Vicki, Bailey, original Lucia and every recorded custom model)
keep their complete current appearance — head, face, skin, hair, make-up and accessories — and
the game clothing record supplies garment slots only. Alpha 3.00-3.05 had accidentally applied the
record's partial `requested_appearance` to every model, which could replace a non-Mandy model's
head and skin with missing or foreign layers and produce the black face/hands screenshot.
Genuine fixed Mandy keeps the previous requested-beauty behavior. The rule is now a tested pure
helper (`restored_clothes_appearance`), alongside the 3.05 native-order and source-loading fixes.

Alpha 3.05 fixes the remaining "selected model + player clothes = black face / missing arms and
skin" failure. The 04:57 alpha 3.04 log was on Vicki: the native look had 35 pieces, while the
default-outfit rebuild produced 32. Vicki's three native garments were removed, but Mandy's three
saved player garments were silently dropped, and several Vicki head/body layers were moved after
her body meshes. Two causes were fixed together:

1. Player-clothes merges now preserve the selected model's complete non-garment layer order from
   the game instead of sorting identity before appearance. Vicki's early head/skin layers therefore
   stay before her body meshes.
2. Before composing a saved player outfit on another model, the mod finds the matching native Mandy
   preset slot, requests Mandy's model and look files, and waits until the composed look contains
   every saved garment plus every body-identity layer. A composer result missing either set is
   rejected and retried instead of being applied or cached.

The same inherited-order and completeness rules apply to the player's default outfit, game wardrobe
clothes, saved wardrobe presets, native outfits and catalogue outfits. A 65th regression test
verifies Vicki's exact native head-before-body sequence when a player garment is appended.

Alpha 3.04 fixes the reported "any selected model wears the player's own clothes and loses the
head, torso, arms and legs" state. The 04:45 run proved that selecting the model alone was fine;
only the player-clothes merge produced a floating head/hair and clothing set. The shared female
head/body skin layer `adb206b7` was present in every model's native look but was missing from the
body-identity split. The merge moved it from its native position before the body meshes to the
end of the appearance list, so the composer let that late material-only layer replace the skin
rendering. `adb206b7` is now pinned into the physical identity base for Mandy, Vicki, Bailey,
original Lucia and recorded custom models. Player clothes can replace only garments while the
shared skin stays in its native identity sequence. A 64th regression test covers all four fixed
models and checks the merged order directly.

Alpha 3.03 fixes the restart-only black head / eyes-and-teeth state that required manually choosing
the model again. The 04:23 log showed the complete Bailey model finishing at 04:23:22.317 and the
saved default outfit being composed only 78 ms later at 04:23:22.395. The game refused that first
dress request and accepted it 2.8 seconds later, after the premature composition had already
captured an unbound face material. Automatic startup clothing is now held until the first selected
model build settles (2.5 seconds after that build, with a 4-second session fallback), then rebuilt
from the complete target model plus the saved outfit and applied once. No process address is
persisted, and no manual model reselect is needed after a restart.

Alpha 3.02 fixes permanently unloaded component-pack outfits and the ineffective modal input lock.
The catalogue's Delights/Joh/NINE1NINE/HC sources such as `hc_stripper_delights` are component
packs, not playable ped models: REQUEST_MODEL on their Murmur key can never resolve. Every guest
load command now also carries the look and lower-case joaat32 collection hash. Luau requests
`VISE::_REQUEST_MODEL_OUTFIT(model, look)` and `MISC::_REQUEST_OUTFIT_COLLECTION(collection)`,
logging the results and retaining successful requests. Ped-model sources still use REQUEST_MODEL.

The previous input block passed numeric 0..31 control IDs even though this game's
DISABLE_CONTROL_ACTION expects joaat control hashes (`INPUT_LOOK_LR`, `INPUT_ATTACK`, etc.). It now
computes real hashes with `vise.joaat` and applies them to player, camera and frontend input groups
every tick while the panel is open. SET_PLAYER_CONTROL uses PLAYER_ID's returned value, and first
native failures are logged instead of being silently ignored.

Alpha 3.01 fixes the reported "Mandy selected, Mandy original outfit chosen, but Bailey's fourth
model/look appears" bug. The runtime log showed the selected Mandy outfit producing look
0xbc59ffc5, the exact look previously logged for Bailey model 3611. `live_model_applied` had made
`wearing()` return true without refreshing the ordinary `other` model cache, so `put_on()` reused
Bailey's model number and its two-look count while the UI correctly named Mandy.

Every live fixed/custom model application now refreshes the selected key, model number, record,
chapter/filing hash and look count. Direct Mandy native looks re-resolve the current model key
through `take()` before `put_on()`, so the latest model choice can never consume the previous
character's cached look. The ordinary look-count scan is shared between `take()` and cache sync.

Alpha 3.00 audits the combined outfit/model state machine. Every mutating panel choice now cancels
all deferred guest, composition, wardrobe/default, skin and naked retries as one transaction, so
an old unloaded outfit cannot overwrite a newer model or clothing choice. Leaving a fixed preset
sets an explicit transition marker so the every-frame detector cannot restore the previous user
outfit over the selected model/default. Custom/recorded models are consistently treated as
non-Mandy, including wardrobe slots and native preset composition.

Game-submitted composed outfits for a live/custom model always pass through the stable model
identity merge first; a clothing-only record can no longer bypass that merge and remove the head
or body. Shared composition cache entries are accepted only when the selected model's required
head/body identity is present, so partial composer results are retried rather than cached forever.
The game's own hair/make-up changes are accepted as requested player appearance while preset
source beauty remains excluded for non-Mandy models.

Dynamic guest acquisition is now visible: once a validated outfit composition exists, the slot is
marked obtained even if the game temporarily refuses its first dress request, and a non-activating
3-second toast shows “获得了：来源 · 名称”. The panel labels are simplified to “整套服装 /
人物模型”, “Mandy 原版套装”, “我的/可收集服装”, “未获得 · 点击加载” and “已获得 · 可直接换装”.
The inert body-fat/training module and its per-frame tick were removed, dead preview code was
deleted, and repeated composition/cache/retry paths were consolidated.

Alpha 2.99 fixes the "wearing a preset then putting on the player's own clothes removes the
selected model's head/face" regression. Returning to game clothes (the game's wardrobe, a story
outfit, or the panel's default outfit) now always rebuilds from the selected model's stable
physical identity and the player's independent appearance baseline. Vicki, Bailey, original
Lucia and every recorded custom model are explicitly treated as non-Mandy, so a clothing-only
game record cannot replace their head/hair with missing or foreign Mandy layers. The default
outfit path also no longer carries transient guest body/anatomy layers into the player's outfit.

Alpha 2.98 removes the body-fat/training tab and all of its painting and hit-testing code from the
panel, leaving only the wardrobe and protagonist-model tabs. The panel now uses a darker header,
clearer tabs and cards, selected-state highlights, five colour-coded action buttons and a separate
status strip. Opening it sends `block_input` to the Luau companion; while open, the companion
disables player control, firing, movement, camera/look and action inputs and reapplies that lock
each script frame. Closing or choosing a panel action releases the lock. The single-slot VISE
bridge no longer sends a periodic lock heartbeat that could overwrite a clothing/model command,
and any later action automatically clears the lock even if a separate unblock command was lost.

Alpha 2.97 fixes the "after one unloaded outfit nothing loads again" hard failure. The 03:43
session log contained exactly 64 composer allocations (13 guest + 42 pending retries + 3 native +
5 live models + 1 default). `MAX_MERGE_STATES` was 64 and compose() never recycled a state, so all
later clothing/models silently returned no look forever. Composer state handles are now paired
with their produced looks; at the cap the oldest state not used by the current outfit, wardrobe
cache or naked cache is cleared/released and its cache entries removed before a fresh state is
allocated. Unlimited browsing no longer exhausts the session composer.
Every deliberate panel action now cancels the previous guest/merge retry and saved-outfit cache,
so an old unloaded outfit cannot overwrite a newer clothes or model choice.
The player's own hair/make-up/accessory baseline is stored separately from source beauty layers.
This prevents appearance accumulation (29→36 layers in the 03:43 log), and updates when the game's
wardrobe or barber applies a real new look. Non-Mandy models keep that own baseline unchanged
when Mandy preset clothing is applied.
Alpha 2.96 fixes the live-model branch's "Mandy" flag. When Vicki, Bailey, original Lucia or a
player-recorded custom appearance used Mandy's native/guest preset clothes, the stable-body path
incorrectly behaved like fixed Mandy and replaced the current hairstyle and make-up with the
preset source's beauty layers. The source beauty layers now apply only to genuine fixed Mandy.
Every other model and custom appearance replaces clothes only and retains its current hair,
make-up, tattoos and accessories.
Alpha 2.95 fixes the remaining resource and dialogue failures seen in the 03:22 test session.
`mandy_live_preview.luau` now handles `load` commands and keeps one `STREAMING::REQUEST_MODEL`
reference per stable model key for the session. Guest outfits request their source model even when
the source NPC is absent, Mandy's native presets request Mandy's model and corresponding look, and
the six custom slots request and retain their recorded model. Moving away from NightOneNight or
919 therefore cannot unload a model already used by the panel. Retry intervals are wall-clock
100 ms for composed looks and 500 ms for source streaming, bounded to 8 s and 24 s respectively.
The old NightOneNight log showed `source model 0`; that path could never make progress because no
REQUEST_MODEL call was ever made.
Composed clothing no longer rebuilds from the previous composed output. A stable physical body
baseline is stored separately from hair/make-up and clothing, preventing the 35/39/46/72-layer
growth observed on Bailey and preventing Mandy's body normalization from replacing a custom
model's body. Mandy's nine native presets now request Mandy's source look before composition, so
they work on Vicki, Bailey and Lucia instead of being composed without loaded assets and refused.
The protagonist voice script no longer overwrites Lucia/Jason with the unrelated `cal`/`abel`
story-NPC voices. It preserves the native playable voice derived from the lent identity, clears
stale action-point dialogue/voice context when the live model or identity changes, and never
reapplies ambient voice while a scripted speech or conversation is playing. This restores event
subtitles, voice and lip-sync for the replaced protagonist.
Alpha 2.94 repairs the clothing and model panel as one coherent path. The previous `dress_player`
rejected an already-composed outfit whenever the transient cached record did not equal the local
player model, so the panel printed "applied" while the visible clothes did not change. The mod now
hands the composed look directly to the game for the actual local player ped, reports refusal only
when the game itself refuses it, and retries the same composed look without rebuilding.
The clothes panel gains a visible "设为默认服装" button. The current visible clothing is captured
as stable `component:variant` hashes in `lucia_default_outfit`; "恢复默认服装" rebuilds and applies
them immediately, including after a restart. On first use of the upgraded panel, the current
outfit is captured once when no default exists yet.
The protagonist page now shows only Mandy, original Lucia, Vicki and Bailey as fixed models plus
six player-defined slots. The old photo01-photo18 catalogue and all hard-coded bartender/crowd
offsets are gone. Select an empty slot, click "查找附近", use "下一人" to inspect a nearby woman,
then "确认保存"; the exact verified female ped model/look is stored in `mandy-npcs.ini` and applied
immediately. "立即套用" applies any saved slot without restarting, and "删除槽位" removes its INI
entry, clears mod-side cached references and asks `mandy_live_preview.luau` to call
`STREAMING::SET_MODEL_AS_NO_LONGER_NEEDED` for the saved model. The script cannot free a model the
game itself is still displaying, so this releases only the mod's request/cache ownership.
Live model cards compose the full target appearance through the game composer on the current safe
player skeleton. This deliberately avoids mutating an NPC model record while a ped is alive, which
was the cause of the Mandy-to-Vicki crash. A fixed model name saved this way is rebuilt as that
complete model on the next normal load; there is no unsafe hot-swap and no flash/crash path.
Alpha 2.92 moves live NPC preview off the overlay/every-frame hooks. Clicking a protagonist card
now publishes a stable model key through VISE's documented custom-menu command bridge, and the
companion `mandy_live_preview.luau` script requests the model and creates the ped inside
`vise.on_tick`. This avoids the direct internal-entry call that crashed with exception
`0x80000003`. The preview is created in front of the player, is removed when another card is
clicked or the panel closes, and confirmation still changes only the normal protagonist selection;
the save, wardrobe, cosmetics, tattoos and fitness data remain untouched until confirmation.
Alpha 2.93 fixes the confirmed-model path: base-game pedestrian records keep their native
`+0x170/+0x174` face/head identity and prototype words instead of borrowing Lucia's identity,
which prevented the face/head mesh from being built. Confirming a new model now persists the INI
write atomically and reports failure without changing the live selection. The saved model is
shown as the current choice when the panel opens and clicking it only previews it, so it does not
ask for confirmation again. The closed-panel Windows hint and the Luau left-side notices are
disabled completely; only the modal panel opened with `=` is shown.
Changed from upstream (2026-12-08): the roster holds Mandy alone (src\roster.rs), Lucia starts as Mandy and "swap places" starts on (src\settings.rs), and the F5 menu is removed (src\ui.rs, src\iat.rs deleted; src\lib.rs, src\wears.rs).
GPL-3.0-or-later.
Also changed: src\lib.rs exports vise_plugin_init / vise_plugin_shutdown (VISE C ABI 1.1, winmm.def) so VISE loads it as a plugin on any runner, and a per-process mutex keeps a second copy off.
Also changed (2026-12-08): Mandy wears Lucia's outfits with her own face, hair and body (src\wears.rs clothes_merged, setting lucia_clothes in src\settings.rs, on by default). Which pieces are clothes comes from src\zrox.rs, the Z-ROX item tables (credit: KLVS and Z-ROX, GPL-3.0-or-later; see NOTICE-Z-ROX.md), taken from the Modmee Character Editor (https://github.com/Modmee/modmee-character-editor, GPL-3.0), whose way of putting one character's clothes on another is ported here.
Also changed (2026-12-08): Mandy's Naked switch uses the Z-ROX clothing tables as in the Modmee Character Editor's Naked switch. The modal on-screen panel exposes it as a visible button. The naked look is asked again every fifth frame while the game refuses it (its files loading). Asking its files ahead from the every-frame hook hung the game (2026-12-09): the loader does not take a composed look.
Also changed (2026-12-15): wardrobe compositions are reused when the exact body-and-clothes input is seen
again, failed compositions back off for five seconds, failed composer states are released immediately,
and a made look gets one delayed re-dress instead of two. This removes repeated full-character rebuilds
while browsing and buying clothes.
Also changed (2026-12-15): turning "Naked" off with the visible panel button restores the final outfit actually applied to the
local player's ped, including a shop outfit or a made Lucia's-clothes look. The saved look is frozen while
Naked is on and cleared when a new game session starts.
Also changed (2026-12-15): the mod wardrobe has 18 slots. Slots 1-9 are automatically imported from
Mandy's nine native looks as `filed hash | component:variant` hashes; slots 10-18 belong to the player.
Mandy's nine native outfits are additive: a persistent on-screen hint says to press `=` for the
mod-side list, and that list never intercepts, replaces, renames, or rewrites any of the game's 11
original "Saved outfits" rows. The player's existing preset is kept in separate storage and is never
consumed by the native imports. Native imports run one look at a time so importing does not hold the
game composer for a long block. `F9` and `F10` remain Vodka's performance overlay and settings menu.
The hint window is created hidden and appears only after the game has presented frames. Vodka
selects the first visible top-level window as its presentation target, so showing a helper window
earlier would make the game render into that helper instead of its own main window.
Also changed (2026-12-15, alpha 2.48): the panel is modal and mouse-driven. Clicking a slot only
selects it; the game composer is not called until "Apply selected outfit" is clicked, so browsing
never starts a long synchronous outfit load. While open, the panel owns the foreground window and
Vodka stops feeding game controls, eliminating conflicts with S, R, N, Escape and the arrow keys.
The visible buttons are Apply, Save, Clear, Naked, Restore and Close; `=` only opens the panel.
Also changed (2026-12-15, alpha 2.49): the on-screen hint hides itself after three seconds. The `=`
edge is polled by the overlay window's own 25 ms Windows timer, so reopening the panel no longer
depends on a game frame observing the key. Naked now has priority over Mandy/wardrobe presets;
otherwise the next outfit request could immediately replace the successfully applied naked look.
If the naked look is still loading, the panel reports that state instead of silently doing nothing.
Also changed (2026-12-15): applying an outfit closes the modal panel immediately so the game
returns to its normal frame rate while loading. Wardrobe retries use wall-clock delays instead of
waiting for a fixed number of game frames. Mandy's nine native slots now select the original
runtime looks directly instead of rebuilding identical outfits through the synchronous composer;
player slots 10-18 still use the hash-backed composer cache.
The current panel now shows only Mandy's nine native outfits. The unused player-wardrobe rows and
the Save/Clear buttons are removed from the UI, while their existing INI values are left untouched.
A single click selects a native outfit; a left-button double-click selects and applies it in one
step. The remaining visible buttons are Apply, Naked, Restore and Close.
Also changed (2026-12-15, alpha 2.50): clicking Apply or double-clicking a native slot now asks the
game to dress the current player on that game frame instead of waiting for the next settings-file
scan. The selected native look is stored as Lucia's current look, but `lucia_preset` is written as
`user`, so applying a Mandy outfit no longer leaves a permanent preset lock. After a restart, the
game's original saved-outfit wardrobe remains selectable and can change the visible clothes.
Also changed (2026-12-15): Lucia's makeup and tattoos are retained when her outfit is put on Mandy.
Only Z-ROX appearance sub-pages 11-17 (makeup) and 20-23 (face, chest, back and stomach tattoos) are
carried over. They are layered above Mandy's native face, hair, skin and body, while ordinary clothing
is still applied last. Makeup and tattoos already present on Mandy are kept when the incoming outfit
does not occupy that appearance layer. The merge log records the makeup/tattoo counts and hashes.

Also changed (2026-12-15, alpha 2.51): the `=` wardrobe now has a third section with 50 guest
women's looks: 15 Vicki, 10 Mona Lisa, 8 Roxy, 7 Bae-Luxe and 10 Club Delights/Joh/NINE1NINE
dancer looks. The panel keeps Mandy's nine native outfits and pages the combined 59 entries at 12
per page. Guest entries store stable source model keys and look indices, never process addresses.
Applying one asks for the source clothing files only after the user clicks Apply or double-clicks
the slot; it composes Mandy's current face, hair, skin and body layers first and appends only source
components from Z-ROX's wearable tables. Source heads, hair, eyes, teeth and bodies are not used.
The application closes the modal before composing, shows its result in the on-screen status hint,
and keeps the game's own saved-outfit wardrobe unchanged.

Also changed (2026-12-15, alpha 2.52): guest outfits that the game refuses on the first direct
dress request are now reported as pending and retried every 180 ms for twelve attempts without
rebuilding the character. Naked now restores the shared female bare-skin colour layer `4ddc4266`,
which preserves the normal chest details that Mandy's clothing-free identity layer does not carry.

Also changed (2026-12-15, alpha 2.53): the guest catalogue grows from 50 to 100 looks. The second
batch adds swimwear, revealing and sexy looks, luxury evening wear, cool clubwear and Delights /
Joh / NINE1NINE dancer outfits. The combined panel has 109 entries (9 native Mandy looks and 100
guest looks), paged at 12 per page across 10 pages. Applying a guest look records its stable slot
for the current game session; pressing `=` again opens directly on that look's page and selection
instead of returning to the native page. Applying a Mandy-native or user wardrobe presets, or
choosing Restore, clears that guest-position memory.

Also changed (2026-12-15, alpha 2.54): Naked now also restores the independent `nipples` geometry
layer used by the game's Delights / Joh / NINE1NINE dancer models (`768f20fb:560bfb65`, the
`bodynipplesgen_fr1_*` accessory slot). Alpha 2.52 only restored the bare-skin colour layer, so
Mandy could still differ from the dancer models around the chest.

Also changed (2026-12-15, alpha 2.55): applying a clothing look no longer freezes Mandy's previous
hair, make-up, tattoos or accessories. Only Mandy's physical identity (head, eyes, teeth, upper and
lower body, bare-skin colour and female chest geometry) remains fixed. A wardrobe, barber,
cosmetics or accessories change supplies a new appearance layer, which replaces the old
non-clothing appearance while the selected clothing remains last in composer order. This lets
cross-character outfits coexist with independently selected hair, make-up, tattoos, glasses,
earrings, necklaces, watches and other accessories instead of restoring the old Mandy appearance.

Also changed (2026-12-15, alpha 2.57): a whole guest outfit now carries the source look's hair,
brows, lashes and the make-up layers recognised by Z-ROX. The source head, eyes, teeth, skin, body,
tattoos and accessories are still excluded, so Mandy keeps her own face and body identity. Split
Top/Bottom/Feet/Socks/Full modes deliberately keep the current hairstyle and make-up while mixing
garments across characters. The new hair and make-up remain ordinary appearance layers and can be
changed later through the game's barber and cosmetics interfaces.

Also changed (2026-12-15, alpha 2.58): the guest catalogue grows from 100 to 150 looks. The final
batch adds broad everyday streetwear, sportswear, swimwear, casual layered outfits, luxury dresses
and more dancer-stage looks sourced from San4San, Kolt, Kingfishers, Guardia and Final Chapter
women. Their stable component:state records are embedded in the DLL and are sorted by the numeric
source key used by the runtime lookup, so a source pedestrian does not need to be streamed before
an outfit can be selected. The combined panel has 159 entries (9 native Mandy looks and 150 guest
looks), paged at 12 per page across 14 pages.

Also changed (2026-12-15, alpha 2.58): the bare identity now restores the shared female bare-skin
layer and the actual dancer nipple/areola geometry state `768f20fb:44e21c90`. The prior
`768f20fb:560bfb65` value was the component category, not a renderable geometry state. Topless
source looks add that same anatomy layer when their exported look does not contain it explicitly.

Also changed (2026-12-15, alpha 2.59): applying a guest look in Whole/整套 mode now removes every
old garment correctly. Mandy's own decoded tops, bottoms and footwear were added to the clothing
classification, and Z-ROX's garment table is used as a second guard when a drawable has no detailed
slot mapping. This fixes outfits such as Bae-Luxe `紧身裙 + 黑色裤袜` where the new boots appeared
but Mandy's old white cropped top, swimwear bottom and denim shorts were still kept as appearance
layers. Bracelets, necklaces, watches, tattoos, make-up and hair remains independent; jewellery and
other accessories are deliberately not removed with the old clothes.

Also changed (2026-12-15, alpha 2.60): after a guest outfit is composed, its complete clothing
state is recorded as the look now worn. The next selection therefore replaces the previous guest
top, bottom, footwear and hosiery instead of repeatedly starting from Mandy's original white top
and denim shorts. Apply and double-click now hide the panel immediately while preserving the queued
action for the game thread, and a composed look that the game initially refuses is retried on the
next frame instead of after 180 ms. Every outfit the game applies to the local player also refreshes
this baseline, including the game wardrobe, shops, story outfits, hair, cosmetics and accessories.

Also changed (2026-12-15, alpha 2.61): garment classification is now generated from every decoded
`parts.json` source used by the 150-look catalogue, not from a hand-maintained subset. The table
covers 787 stable component hashes: 294 tops, 225 bottoms, 213 footwear, 13 hosiery, 20 full-body
garments and 22 outerwear pieces. Outerwear belongs to the Top mode, and hosiery remains available
through the separate Socks mode. A catalogue-wide regression test now requires every one of the 150
guest looks to contain at least one classified garment, covering San4San, Kolt, Kingfishers, Guardia
and Final Chapter outfits as well as the earlier Vicki, Mona Lisa, Roxy, Bae-Luxe and dancer looks.
The first application of a never-cached source still has to load and compose its game assets, but
the panel no longer waits on its own animation or on a fixed retry delay; double-click and Apply
submit to the game thread on the next rendered frame and hide the panel immediately.

Also changed (2026-12-15, alpha 2.63): the panel now exposes complete outfits only. The Top,
Bottom, Feet, Socks and Full split buttons and their hit regions are removed; every selection is
applied as a whole outfit and carries the source hair and make-up. Every card reports its resource
state: Mandy's native looks are always marked as owned and loaded, while guest looks turn green as
soon as their source model is resident or after that exact preset has been applied successfully in
the current session. Remaining entries show a red "not loaded" state instead of pretending that a
partial garment can be applied.

Also changed (2026-12-15, alpha 2.64): a guest outfit that the game refuses on the first dress
request now retries the exact composed runtime look automatically on the next game frames. The
retry no longer depends on `merge_current` matching after the game's own dress hook has run, and
the old 1.5-second cutscene repair can no longer replace the fast retry. Choosing another outfit,
a Mandy-native look, Naked or Restore cancels the older pending request, so a stale look cannot
appear later.

Also changed (2026-12-15, alpha 2.65): the complete-body experiment is now system-complete for
Lucia. With `lucia_body = theirs`, Lucia is constructed from Mandy's own model, skeleton, height
and body while her model record temporarily receives Lucia's playable identity, voice/subtitle
identity, brawling style and verified prototype data block. The health bar, health, stamina and
focus therefore use Lucia's systems instead of Mandy's NPC defaults. Twenty-one record words are
saved before the borrow, every write is checked, a failed write is rolled back, and all original
Mandy values are restored exactly when the mode is changed back to `own`, the mod is disabled, or
Lucia is no longer being built from Mandy's body. This also protects ordinary Mandy story peds from
keeping Lucia's identity.

Also changed (2026-12-15, alpha 2.66): fixed an immediate crash after the hooks were installed.
The one-second restoration worker checked `wearing()` before checking whether any record had been
borrowed at all. On a fresh session that method can invoke the game's model lookup and look loader,
which are only legal on the game thread. The worker now skips empty slots first and decides whether
a borrow remains active from atomic state alone; it never calls game routines from the worker.

Also changed (2026-12-15, alpha 2.67): fixed outfit changes in complete-body mode. The dress hook
used to replace every composed look on Mandy's model with the selected native look again, even
though the game had accepted the new outfit. This made the mod panel and the wardrobe report a
successful change while the visible clothes stayed the same. The local player now keeps every
intentional composed look after BUILD_PED has installed Mandy's complete body; other Mandy peds
still use the fixed character look.

Also changed (2026-12-15, alpha 2.68): the guest catalogue grows from 150 to 300 complete looks.
The appended batch contains 150 non-repeated special female styles: 66 looks from named story
characters, the three dancer models and the sex robot, plus 84 distinctive Latina crowd looks
selected for swimwear, cocktail and evening wear, clubwear, lingerie layering and revealing street
styles. Every appended source look was checked against its decoded clothing slots and has an upper
and lower garment, a dress, or another complete full-body outfit. The first 150 entries keep their
original order, so existing pages and habits remain stable; the new entries occupy pages after
them. Static component:state data is generated from the decoded packs, with numeric source-key and
source-look uniqueness enforced while the catalogue is built.

Also changed (2026-12-15, alpha 2.69): Mandy now has a persistent estimated-body-fat and training system on
the second page of the `=` panel. Visible buttons start or stop training, choose fat-loss, balanced,
muscle or endurance mode, choose low, moderate or high intensity, and choose 1x, 5x or 20x test
speed. The page tracks estimated body-fat percentage, muscle, cardio, strength, calories, session time, total
training time and session count. Values advance only while the game is actually running and training
is explicitly started; a long frame stall can add at most five seconds at once.

Training history and the retired body-shape selector are stored by stable names in `mandy-fitness.ini` next
to `mandy-love.dll`. No runtime pointer or address is stored, so ASLR and restarting the game do not
invalidate the data. Those values were estimates and were not the native Fitness state shown by the
in-game phone.

Also changed (2026-12-15, alpha 2.70): retired the alpha 2.69 cross-character body selector. The
five external body meshes carried their source characters' material remaps, which also changed how
Mandy's skin and ethnicity looked. Every merge path now removes all foreign upper/lower body
drawables and appends Mandy's original `806b7d17:44e21c90` and `2d338191:44e21c90` pair. Head,
pale-skin colour, chest anatomy, hair, make-up, tattoos, accessories and clothing stay independent.
An affected current look is detected and rebuilt once per session automatically. The fitness page
also has a visible "restore Mandy's native body and skin" button. All body-fat and training values
are explicitly labelled as mod estimates rather than native game Fitness values. Existing
`mandy-fitness.ini` training history is preserved and any old non-natural `shape` value is migrated
to `natural`.

Also changed (2026-12-15, alpha 2.71): the `=` panel has a third visible page, `主角模型`
(Protagonist model), with mouse controls for Mandy, original Lucia and Vicki. The choice writes
`lucia` and `lucia_body` automatically. Lucia herself uses her native model; Mandy and Vicki use
their complete independent models and skeletons while retaining Lucia's identity, voice, combat,
health, stamina and focus systems. A complete-model change is deliberately applied on the next
player build: load the latest save or re-enter the world. The selection never deletes wardrobe
presets, make-up, tattoos, game saves or `mandy-fitness.ini` data. Mandy's body-repair path is now
limited to Mandy, so Vicki's body and skin are never rewritten to Mandy's materials.

Also changed (2026-12-15, alpha 2.72): the `主角模型` page now has ten mouse-selectable complete
models in two rows. Seven decoded `hc_cs_*` special characters with `fr1_cau` female heads were
added: Rita, Marissa Tercio, Erin Henshaw, Courtney Maypole, Bailey Moore, Debora and Firewitch.
Each one has a complete static catalogue look 0. Selecting a character resets the look index to
0, so a look chosen for the previous model cannot leak into the next one. The selection writes
the stable name plus `lucia_body = theirs`; loading the latest save preserves wardrobe presets,
make-up, tattoos, game saves and fitness data while applying the complete model.

Also changed (2026-12-15, alpha 2.73): clothing is now portable across Mandy, original Lucia,
Vicki and all seven special models. Non-Mandy models always keep their own physical identity and
the player's current hair, make-up, tattoos and accessories while the selected garment layers are
composed above them. A source outfit's hair can no longer replace Vicki's or Lucia's scalp and
leave them bald. Mandy's nine native-hash outfits can now be applied to every selected model,
instead of asking for the selected model's own look by Mandy's look number. Player wardrobe slots
also transfer only their saved garments, so a slot created for one model works on the others.
Changing a model clears old composed looks, body layers, retry queues and caches immediately,
including when switching back to original Lucia. The first successful load of each catalogue
outfit in a session shows `已获得服装：分类 · 名称`; the existing on-screen hint automatically
hides after three seconds.

Also changed (2026-12-15, alpha 2.74): complete-model changes are now session-safe. Selecting a
different character still saves immediately, but its model record is not restored and replaced
while a complete-body ped from the previous character is still alive in the current world. The
mod safely keeps or falls back to the current body and asks for the latest save to be loaded
again. The previous character's 21 borrowed record words are released at the new session
boundary before the selected model is constructed, preventing the Mandy-to-Vicki live-world
switch from crashing after the Vicki body build.

Also changed (2026-12-15, alpha 2.75): fixed Mandy-native presets and player wardrobe slots
making every complete model except Mandy appear naked. Each decoded character now keeps its own
head, eyes, teeth, upper body and lower body hashes while borrowed garment layers are composed
above them. Cross-model compositions also use the destination model's filing hash instead of the
source outfit's Mandy/Vicki filing hash, so the game can resolve the selected model's body archive.
This applies to Mandy's nine native presets, portable player presets and the 300-outfit guest
catalogue. A new regression test checks Bailey's complete body is retained when Mandy clothing is
applied.

Also changed (2026-12-15, alpha 2.76): removed Rita, Marissa Tercio, Erin Henshaw, Courtney Maypole,
Debora and Firewitch from the selectable protagonist page. The final list is Mandy, original Lucia,
Vicki and Bailey Moore. Bailey keeps all five decoded physical identity layers (head, eyes, teeth,
upper body/hands and lower body/feet) while Mandy's native clothes, player wardrobe presets and guest
catalogue garments are composed over that body. Cross-model compositions use Bailey's own filing hash
instead of Mandy's, which prevents the body archive from being dropped and showing as a naked ped.

Also changed (2026-12-15, alpha 2.77): shop and wardrobe preview peds now keep the outfit composed by
the game while the complete model is active. Previously a composed outfit of kind 3 was mistaken for
the model's fixed ordinary look and replaced immediately, so the shop showed "正在穿着" while the
visible clothes stayed on the first outfit. Accessories of kind 1, shop/wardrobe compositions of kind
3 and the model's own kind-4 filing hash are now explicitly left to the game; ordinary looks that
would otherwise build the wrong character are still replaced. A regression test covers all four cases.

Also changed (2026-12-15, alpha 2.78): six locally decoded adult female models were added to the
`主角模型` page after their real-material previews were checked. The new selectable models are
Cassie and Jenna from Cellerica, the Kingfishers and Kolt street-women models, Final Chapter and
Delights. Mandy, original Lucia, Vicki and Bailey remain unchanged, giving ten selectable complete
models in total. Each new model keeps its own head, eyes, teeth, upper body and lower body while
still accepting Mandy-native, player and guest wardrobe presets. Model selection, saves, fitness,
make-up, tattoos, accessories and the voice bridge remain persistent.

Also changed (2026-12-15, alpha 2.79): complete-model construction now keeps a private copy of the
selected model's own ordinary look and validates the live look's filing hash before handing it to
the game. A session could rewrite the shared look buffer with the previous Mandy/Lucia outfit after
the character was selected; the new model then received that model's body components on a different
skeleton, causing the head, hair and neck to separate from the body. When the live look is filed for
another model, BUILD_PED now falls back to the selected character's model-matched look. Outfits the
game composes under the selected model's own filing hash continue to be preserved.

Also changed (2026-12-15, alpha 2.80): the six added pedestrian, Cellerica and dancer models now use
a compact complete-body record borrow. They receive Lucia's playable identity, brawling style and
prototype/stat block, while face tint, head-blend, anatomy and other NPC-specific record words remain
their own. The previous 21-word test-28 borrow was verified for Mandy, Vicki and Bailey's story heads
but made some base-game NPC faces black or incomplete. Mandy, Vicki and Bailey keep the full verified
borrow unchanged.

Also changed (2026-12-15, alpha 2.81): the pedestrian safe borrow is reduced to the two fields that
are required for player identity and brawling. Cassie's live record showed that `0x1c0`, although it
carries the prototype/stat block on story heads, is also part of ordinary NPC face/body construction:
borrowing it left the clothing and teeth visible while the complete body and head disappeared. The
six added pedestrian/Cellerica/dancer models now keep that word and their native health/stamina/focus
prototype values, restoring a visible complete model. A model selected before it is resident is also
retried automatically once the game's model table gains the key instead of remaining permanently in
the NOT_FOUND state.

Also changed (2026-12-15, alpha 2.82): Final Chapter is no longer offered as a protagonist model.
Guardia replaces it on the ten-card protagonist page and starts directly in the checked
image-selected outfit 38 (`e60746cf`): mint mini dress, cat-eye shades, blonde bun, necklace,
smart watch and the model's complete native face/body identity. The previous `finalchapter`
setting value remains a migration alias for Guardia, while Final Chapter guest clothing remains in
the catalogue.

Also changed (2026-12-15, alpha 2.83): the Kingfishers protagonist card now uses the blonde
woman queued outside the 919 club. Her default is the locally decoded
`hc_sexy_young_latinos` outfit 3 (`efe10acb`): long wavy blonde hair, silver high-waisted mini
dress and heels. The original `g_f_m_kingfishers_00` guest clothing remains in the catalogue under
its own source key, so replacing the card does not remove those ten outfits.

Also changed (2026-12-15, alpha 2.84): the remaining three image-selected protagonist cards now
use verified complete female models instead of their older Cellerica/pedestrian identities.
Cassie starts as `g_f_m_polillanegra_00` outfit 9 (`d75b9df4`), Jenna as
`hc_stripper_delights` outfit 19 (`8bfa45c3`), and Kolt as `cs_bailey_moore` outfit 0
(`89884195`). Their body identity tables and model keys changed with the cards. The original
Cellerica, Kolt and other guest clothing rows remain in the catalogue, so no clothing preset was
removed.

Also changed (2026-12-16, alpha 2.87): only complete pedestrian models can now appear on the
`主角模型` page. Earlier cards after the first four mixed `hc_*` clothing/head component packs into
the complete-model selector; those keys are not complete peds, so the game rejected them or kept
the previous lead and the UI appeared to fall back to Lucia. Jenna, Delights and the remaining
cards now use verified complete model keys with look 0, while Cassie, Kingfishers, Kolt and Guardia
keep their checked native looks. Selecting a complete model that is not present in the game's
model table is now refused with an on-screen explanation; the current body is kept instead of
silently falling back to Lucia.

Also changed (2026-12-16, alpha 2.88-2.89): the 15 protagonist cards after Mandy, Lucia, Vicki and
Bailey were removed because their guessed identities did not match the supplied photographs. The
page now keeps the photographs in their original order, records a nearby complete ped only after
checking its live entity, generation, model, wardrobe and exact look, and never persists a runtime
pointer. The tattooed 919 bartender was recorded at 1.77 metres from the player. Photo 18 is a
yellow trial candidate found in the same live interior with the bartender's exact skin tone,
body-shape preset and an almost identical height scale; it is not presented as verified until the
user records it in game.

Also changed (2026-12-16, alpha 2.90): fixed the missing face on complete pedestrian models. Such
records keep the same hash at `+0x170` (model/head identity) and `+0x174` (playable identity). The
previous NPC-safe borrow replaced only `+0x174` with Lucia's identity, leaving a mismatched pair;
the body, hair, eye layers, teeth and clothes still appeared, while the game omitted the face/head
base mesh. Pedestrian models now lend `+0x170`, `+0x174` and the brawling word together, while
keeping `+0x1c0` and all prototype/face-blend values native. Story heads Mandy, Vicki and Bailey
keep their verified 21-word lend.

Also changed (2026-12-16, alpha 2.91): clicking a protagonist card now creates that native complete
ped beside the player in the current world, with its verified model and exact look, so the result can
be inspected immediately without changing the protagonist, save data, wardrobe presets, makeup,
tattoos, fitness data, or searching for the source NPC again. The preview entity is excluded from
the outfit/build hooks. Press `=` again and choose `确认使用` to save the selection; `取消预览并关闭`
destroys the preview and leaves the current protagonist unchanged. Missing or unverified resources
produce an explicit error instead of silently substituting Lucia.

Also changed (2026-12-16, alpha 3.06.8): applying one of Lucia's original game outfits now uses one
portable merge path for Lucia, Mandy, Vicki, Bailey and all six recorded custom model slots. The
selected model's head, eyes, teeth, skin and body remain its own; the original outfit supplies its
garments plus Lucia's hairstyle, brows, lashes, make-up, tattoos and accessories. Hair/make-up
categories replace the current model's same category without duplicating layers on retries, while
unrelated model accessories are kept. The old native-clothing shortcut is bypassed for this path
because it returned a complete source-model look and silently discarded Lucia's requested hair and
make-up.

Saving a custom model into any of the six slots now resets the previous model runtime and applies
the newly recorded model immediately. If a default outfit exists, it is composed on that saved
model in the same action and retried with backend resource loading, so the new slot is immediately
usable with Lucia's original wardrobe without reselecting it.

Switching back to Lucia from the panel now clears the previous guest model's cached filing hash
before composing her live appearance and persists `lucia = lucia` with `lucia_body = own`. If the
current world still contains a body borrowed from Mandy/Vicki, the UI says so explicitly: the
current session can restore Lucia's appearance immediately, but complete original Lucia phone,
story, animation and gameplay systems require returning to the main menu and loading the latest
save. On the next player build no guest body is borrowed and the original Lucia record is used.

Also changed (2026-12-16, alpha 3.06.9): outfit/model switching now takes the fast path again.
Logs of 3.06.8 showed that original Lucia outfit records exported roughly 50 native appearance
layers, most of which were model-local face/material bookkeeping rather than usable hair, make-up
or accessories. Carrying all of them inflated compositions from about 35-39 pieces to 59-64.
The portable filter now transfers only known hair/brows/lashes, Z-ROX make-up, tattoos and real
wearable accessories; a captured 50-layer slow case is covered by a regression test and shrinks to
at most 12 portable layers.

Successful composer looks are no longer erased on every model click inside the same world session.
The caches are keyed by the complete model/layer/filing signature and are now reused when switching
back, while a new game session still releases and clears every runtime look. Refused-dress retries
were shortened from 100 to 40 ms (guest source 500 to 200 ms, startup/dependency retry 350 to 150 ms,
resource waits 0.4-2 s to 0.2-0.7 s). All completeness checks remain in place.

Also changed (2026-12-16, alpha 3.06.10): repeated model clicks now hit a direct complete-look
cache. A successful live model entry keeps its composer look, destination filing hash, selected
body base and appearance layers; switching back restores that state without writing the dynamic
request bridge, reloading the model look or invoking the composer. Entries are invalidated when the
game evicts their 64-slot composer state, when a custom slot is replaced/deleted, and whenever a new
world session starts. The filed value is revalidated against the selected model before reuse.

Retry windows were halved again (normal 40 to 16 ms, guest source 200 to 80 ms, startup/dependency
150 to 60 ms, refused dress 80 to 30 ms, resource waits 200/700 to 80/250 ms); the negative cache
dropped from 5 s to 1 s and the total guest retry duration was preserved by doubling its count.

Also changed (2026-12-16, alpha 3.06.11): fixed a model-switch cache leak found in 3.06.10 logs.
The direct complete-model cache restored the composed layers but left `Lead.look` pointing at the
previous model. Because `clothes_merged` includes that native look in its cache key, a player's
original Lucia outfit could hit the previously selected model's cached clothes. Live model entries
now retain their own `model_look`; both normal application and cache hits update `look` and
`body_look`, keeping all player-clothing caches scoped to the selected model.

The protagonist page now matches the wardrobe card interaction: one left click selects and
highlights a fixed/custom model without queuing an action or closing the panel; a left double-click
applies the selected saved model and closes it. Explicit action buttons such as Apply, Confirm and
Delete retain single-click behavior.

Also changed (2026-12-16, alpha 3.06.12): a fresh installation now performs a one-shot first-frame
bootstrap. When the settings file did not exist at startup, the first in-world frame with a valid
local player releases every composer state and runtime look cache, clears native clothing matches
and saved outfit caches, and publishes a `reset_cache` command so the VISE worker drops its retained
model/outfit references. It persists Mandy + look 0 and immediately dresses the player in Mandy's
native initial outfit (retrying the normal merge queue if the first request is refused). Existing
installations are untouched, and the bootstrap flag is consumed once so later sessions keep the
player's saved choices.

Also changed (2026-12-16, alpha 3.06.13): removed a stale early `if double_click { return; }` in
the protagonist page that swallowed every `WM_LBUTTONDBLCLK`. Single clicks still only select;
the double-click event now queues a fixed/saved-custom model application and closes the panel.
Ordinary action buttons ignore their second DBLCLK message so Search/Confirm/Delete still execute
exactly once from the normal single-click notification.

Also changed (2026-12-16, alpha 3.06.14): fixed missing head/body after a cached model switch.
The 18:23:24 run switched Mandy -> Bailey -> custom -> Vicki and hit the direct Vicki cache, which
skipped `ask_files`; the model's mesh archive had been streamed out and only hair/dress/teeth were
visible. Live entries now store their native model number. Cache hits re-publish the retention
request, call `ask_files(model_number, model_look)`, and wait 160 ms before dressing through the
normal 16 ms retry queue. The composed look itself is still reused without invoking the composer.

Also changed (2026-12-16, alpha 3.06.15): fixed every original Lucia clothing/accessory trigger
missing the selected model's head and body. `clothes_merged` was composing selected-model body
components under the incoming Lucia outfit's filing hash (observed `0x3963a26b`, `0x633e3a99`,
`0xa067abde` instead of Vicki `0x13ee48c8`). The composer returned a hash list, but the game loaded
meshes from the wrong archive. Composition and its signature now use `destination_filed` derived
from the selected model; the source outfit filing is identification only. Accessory-only original
outfits also no longer bail out because their garment list is empty.

Also changed (2026-12-16, alpha 3.06.16): fixed cross-model state leaks between panel presets,
Lucia's original wardrobe and delayed cutscene/map outfit replays. Clothing actions no longer
clear the selected custom slot; fixed and custom model selections update their model key, live
flag and `other_record` together; and original clothes always compose over the currently selected
model, including a model chosen while loading the world. A per-selection model generation now tags
made looks and retry queues, so a delayed hook from the previous model cannot pass through as the
current look or overwrite a newer model choice. Explicit model clicks rebuild the target's runtime
state (reusing the content-signature composer cache), which also makes switching back to original
Lucia reliable after borrowed-body play. Decoded custom rows keep every body component from their
own catalogue row instead of relying only on fixed story-character tables, and the remembered
appearance baseline excludes body layers belonging to other models. A cutscene/map clone dressed
with a freshly composed look now also queues that look for the local player, preventing the clone
and the playable ped from drifting to different models or outfits. Added regression coverage for
the exact custom01/custom02 rows, generation invalidation, selected-model routing and atomic
preset-plus-custom selection.

Also changed (2026-12-16, alpha 3.06.17): fixed the immediate startup crash in 3.06.16 when a
custom slot was saved as the active model. The 19:45–19:46 run loaded custom slot 2, built the
first player ped, and exited immediately after `built in the other look`. 3.06.16 cleared the old
model look as intended, but `worn()` then returned `Some(0)` during the startup merge hold and
`build_entered` handed that null look pointer to the game. `worn()` now returns `None` when no
nonzero replacement exists, and `build_entered` defensively ignores any zero look, leaving the
game's original look in place until the settled custom-model rebuild. Added a regression test
that zero fallbacks can never be returned as game look pointers.

Also changed (2026-12-16, alpha 3.06.18): fixed the 20:08 reload loop that repeatedly dressed the
same composed look about twice a second, alternating saved/default clothes and making models or
garments flash and appear incomplete. A synchronous outfit hook fired by the mod's own
`dress_player` call is now recognised as an echo instead of a new game request; local retries are
not queued for an outfit the game is already applying, and a pending retry is discarded once a
newer default/preset look has succeeded. The game's initial save-outfit request also no longer
cancels the configured default rebuild while the selected model is settling, so loading a save
finishes on the saved default outfit instead of stopping on a partial interim look. Jason is
also fully excluded from Lucia's six custom model slots, so only the local lead can enter that
loading path.

The remembered player appearance now keeps every non-body, non-garment layer, including
model-native hair, make-up, glasses, sunglasses and free accessories, while still rejecting known
body layers from previous models. Original-outfit conversion additionally preserves Z-ROX
appearance-catalogue accessories that are not present in the wearable or makeup sub-tables. This
restores hair, make-up and eyewear when switching between presets, models and Lucia's original
wardrobe, without re-importing another model's head or body.

Also changed (2026-12-16, alpha 3.06.19): fixed original Lucia wardrobe clothes still disappearing
on Mandy, Vicki, custom models and the other selectable models. The 21:16-21:18 runtime log showed
that original outfit records contained valid layer hashes such as `b274ea8b`, `d2240e19`,
`f800af82`, `6e374980`, `ecac6fce`, `85271ebb`, `315c9c28`, `f6b914eb`, `41102f7b`,
`5d6a4f8c`, `644087ce`, `df8dae75`, `e07ed10b`, `fbc14c6e` and `f3a281f3`; most were not in the
decoded clothing tables, so the portable filter discarded them and only one layer (or none)
reached the composer. The mod now records the session-start model's native body/appearance
baseline and removes only that presentation from incoming outfits. Every remaining non-body layer
is passed to the composer in its original record order, preserving both known and previously
undecoded Lucia clothes, shoes, jewellery and accessories without importing Mandy's or Vicki's
face/body layers onto another model.

The runtime outfit-record cache for exact native clothing matches is also cleared on every new
world session. Alpha 3.06.18 preserved the startup default retry across the initial save request,
which exposed a stale cross-session pointer: `OUTFIT_RECORD_OF` returned null for the cached Mandy
look and retried it 68 times after reload. The default now resolves fresh record/token data on the
new session and applies normally.

Also changed (2026-12-16, alpha 3.06.20): fixed original Lucia wardrobe outfits requiring two
clicks of "wear/apply" for the first visible change. The 21:39-21:40 log showed the first request
did compose the complete outfit, and one millisecond later the game copied the returned 12-byte
look to a new address and called the outfit hook again. Alpha 3.06.19 compared the full runtime
pointer, missed the copy, treated it as another game request, and cancelled the pending apply.
Composed looks are now recognised by look id, filing hash and model generation rather than by
pointer address. A newly composed local-player look gets one short 120 ms generation-tagged
re-application window, and a per-look mark prevents the asynchronous game echo from arming that
retry again. This restores single-click application without restoring the old repeating dress and
appearance-flicker loop.

Also changed (2026-12-16, alpha 3.06.21): reduced the pause while changing original Lucia
wardrobe outfits. Logs showed composition itself taking only about 8-10 ms, while each newly
composed look was first handed to the game without a dedicated per-look file request; the second
dress call then blocked for roughly 0.25-2.5 s while meshes/textures streamed. Composed-look
identity is now stored as immutable numeric look id, filing hash and generation with its cache
entry, so a look copied by the game is recognised without rereading it through the composer.
An experimental per-look loader prefetch was tried here but removed in 3.06.23 because repeating
the game's one-time loader guard could terminate the title. The initial settle delay is reduced
from 120 ms to 32 ms (six bounded attempts), and very long per-layer diagnostic dumps are capped
after 96 reads while parsing/caching continues normally. Dress-call and look-read durations are
recorded in ms so any remaining game-side streaming block can be distinguished from mod work.

Also changed (2026-12-16, alpha 3.06.22): redesigned the modal panel, in-game hint and acquired-outfit
toast without changing any action, hit rectangle, single-click selection, double-click application or
model/wardrobe logic. The interface now uses one deep aubergine/champagne-gold palette, rounded
cards, tabs and buttons, a rounded CJK font (`YouYuan` with `Microsoft YaHei UI` fallback), shorter
Chinese labels and concise status copy. Panel opening fades and slides in; tabs, cards, page controls
and action buttons brighten smoothly on hover and darken on press; selection pulses through the gold
border; the three-second outfit toast slides/fades in and out. Animation repainting stops when no
transition is active, and the previous flat GDI drawing path was removed.

Also changed (2026-12-16, alpha 3.06.23): fixed the startup crash introduced by the 3.06.21 per-look
prefetch experiment while keeping the 3.06.22 redesign. The 22:17-22:18 crash log stopped
immediately after composing a third original outfit during custom-model startup, before panel open.
Windows recorded `0x80000003` at `larp-image-b99f876b74d4a77f.dll+0x9d9c1f`, an intentional `int3`
guard in the game's loader. Re-submitting an already composed/returned look to `ask_files` could hit
that guard. The per-look `ask_files` prefetch and its cache flag are removed; composed looks stay on
the game's normal apply path. Stable look identity caching and the UI redesign remain unchanged.

Also changed (2026-12-16, alpha 3.06.24): fixed the in-world freeze/crash when opening the panel.
The 22:38:10 log recorded `preset panel: opened with =` and then emitted no close event; Windows
reported `AppHangTransient` about one minute later rather than an invalid-access crash. The panel
opening animation kept its `PANEL_OPENED` mutex guard alive for the whole `if let` body and tried to
lock that same mutex again when the 240 ms fade completed, permanently deadlocking the UI thread.
Opening state is now advanced and released in a short lock scope before any Win32 animation calls;
the three-second toast expiry path was restructured in the same way to remove a matching nested
`TOAST_UNTIL` lock. Temporary smoke-test diagnostics were removed and a regression test now covers
the animation state transition. The 3.06.22 interface and all existing wardrobe/model behavior stay
unchanged.

Also changed (2026-12-16, alpha 3.06.25): removed the panel's whole-window fade and slide. On this
machine's 320 Hz display, the 25 ms timer updated the layered-window alpha and position only about
40 times per second, so every animation step was held for roughly eight display refreshes and the
large transparency jumps read as flicker. The panel now moves directly to its final position at
full opacity, repaints completely while transparent, and is revealed once. Hover brightening,
press feedback, selection pulse and the three-second outfit toast remain intact. No wardrobe,
model-selection or input behavior was changed.

Also changed (2026-12-16, alpha 3.06.26): fixed the remaining flicker and the delayed '=' close.
Opening the panel still started a 260 ms selection pulse, and a stationary mouse already over the
centered panel started a hover ramp; both caused repeated full-window repaints every 25 ms. The
panel now opens with no selection pulse and with the initial hover state already settled. All
panel, hint and toast GDI drawing is rendered into an off-screen compatible bitmap and committed
with one BitBlt, eliminating partially drawn frames. Opening no longer calls ShowWindow twice.
The '=' key can now close the panel through direct WM_KEYDOWN handling or global key polling even
if the panel is not the foreground window; foreground ownership is only required to open it.
Existing click, double-click, wardrobe, model and three-second toast behavior is unchanged.

Also changed (2026-12-16, alpha 3.06.27): removed every incompatible formal-dress-pants or
male-rig row from the 300-look guest wardrobe and replaced them with 33 verified `fr1` female
outfits. Sandy was an `mr1` male-body preset and 28 Latin crowd looks were male outfits despite
their labels; this caused the screenshot's chest clipping, wrong body/suit, and the crash after
those outfits were applied. Replacements emphasize biker and denim jackets, leather/racer looks,
cropped tops, jeans, shorts, cargo pants, leggings and zip hoodies. The IDs stay in place, while
each row's visible label, category, source key and source look are updated together and
`catalog.rs` was regenerated. `tools/gen-catalog.py` now rejects any non-`fr1` outfit and any
`pants dress` record before it can enter the catalogue, and a Rust regression test guards the
known male-rig look numbers and removed UI text.

Also changed (2026-12-17, alpha 3.06.28): fixed the widespread bald result after applying guest
outfits. The previous hand-maintained `GUEST_HAIR` list had only 59 entries, while the 300-look
catalogue used 138 hair/brow/lash components: 151 outfits contained an unclassified component and
146 omitted their actual hairstyle. Because brows/lashes still counted as a hair replacement,
the old hairstyle was removed while the real source hairstyle was filtered out. `gen-catalog.py`
now scans decoded parts and generates `guest_hair.inc` with 280 female-rig components: 234 hair
styles, 23 brows, 21 lashes and 2 hair accessories. The updater now replaces hairstyle, brows,
lashes, make-up and hair accessories by their own categories; a record with only brows/lashes no
longer removes the current hairstyle. A regression test covers the exact `special-253` hair `2637e515:44e21c90`
shown as bald in the 00:05 report. All 92 tests pass.
