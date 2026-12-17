# Changelog

All notable changes to MandyLove++ are documented here.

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
