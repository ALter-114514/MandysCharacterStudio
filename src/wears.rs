//! "A lead wears": a lead (Lucia or Jason) stays who they are (model, animations, phone, story
//! state) and is dressed in another character's look. Ported from the Vicky mod's
//! `playermodel.rs` (alpha 3.2), the part the released mod uses, and widened from "Lucia wears
//! cs_vicki" to either lead and any character of `settings::roster`. Game build 1.0.2.1;
//! addresses are offsets from the image's base (RVAs from the preferred base 0x140000000).
//!
//! Wherever a ped of a lead's model is dressed (`+0x2778520` dresses one that exists,
//! `+0xdc3fb0` builds one dressed), the appearance handed over is replaced by the other
//! character's look. The look's files are asked for with `+0x5bafa20`, again in every session.
//! A change of the character, of the look, or of the mod on/off asks the game to dress the
//! player at once through `+0x19e4e60`; that happens on the game's own thread, in the
//! every-frame hook.
//!
//! The wardrobe switch of each lead lets the game's own composed outfits through, but never
//! one with no body in it (the guard in `worn`). Lucia's only, as in the Vicky mod: AUTO (an
//! outfit with her own body is replaced), and the way back when the mod is off (a composed
//! outfit that holds none of her own body is replaced by her own default look). For Jason
//! nothing is done when he wears no character.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

use crate::catalog;
use crate::clothing;
use crate::hook::{self, Patch, Regs};
use crate::mem;
use crate::overlay::ClothingPart;
use crate::photos;
use crate::roster;
use crate::settings::{self, Wardrobe};
use crate::zrox;

fn say(text: std::fmt::Arguments) {
    crate::log(&text.to_string());
}

/// Where the game keeps its models: a key-to-number map and the models' records.
const MAP_COUNT: usize = 0x076d_5cd4;
const MAP_BUCKETS: usize = 0x076d_5cd8;
const IN_USE: usize = 0x076d_5cc0;
const RECORDS: usize = 0x076d_5c98;
const STRIDE: usize = 0x076d_5ca0;
const BUCKET: usize = 0x58;
const NO_MODEL: u32 = 0x3f_ffff;

const LOCAL_PLAYER: usize = 0x0ab5_6e38;
/// The make-the-player routine: `push rsi; push rdi; push rbx; sub rsp, 0x1c0`.
const CREATE_PLAYER: usize = 0x0267_38d0;
const CREATE_PLAYER_PROLOGUE: [u8; 10] =
    [0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xC0, 0x01, 0x00, 0x00];
const APPLY_OUTFIT: usize = 0x0277_8520;
const APPLY_OUTFIT_PROLOGUE: [u8; 19] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x08,
    0x01, 0x00, 0x00,
];
const BUILD_PED: usize = 0x00dc_3fb0;
const BUILD_PED_PROLOGUE: [u8; 14] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60,
];
/// The call of the dress routine in the game's wrapper `+0x19e4e60`.
const WRAPPER_DRESS_SITE: usize = 0x019e_4ec8;
/// The game's every-frame removal of peds: `call +0xc4ce10` at `+0x21f1fe4`.
const EVERY_FRAME_SITE: usize = 0x021f_1fe4;
const EVERY_FRAME_TARGET: usize = 0x00c4_ce10;
const DEFAULT_LOOK: usize = 0x05b5_6080;
const LOAD_LOOK: usize = 0x05ba_fa20;
const OUTFIT_RECORD_OF: usize = 0x0277_8940;
const DRESS: usize = 0x019e_4e60;
/// Where a model record keeps the hash its outfits are filed under.
const RECORD_WARDROBE: usize = 0x21c;
/// Model-record words read while a playable ped is constructed. `0x170` and `0x174` are the paired
/// model/head identity; `0x25c` selects the brawling style. `0x1c0` carries the prototype data
/// block used by health, stamina and focus. The wider list was verified for the custom/story heads
/// used by Mandy, Vicki and Bailey. Ordinary pedestrian records also use these words for face/body
/// construction. Replacing either identity word with Lucia's leaves the NPC pair mismatched; even
/// replacing both points the engine at a face mesh that does not belong to the selected model.
/// In both cases the body, hair, eye layers, teeth and clothing render without the face/head base
/// mesh. Base-game pedestrian records therefore keep both native identity words and their native
/// prototype values untouched, lending only the brawling word.
const RECORD_IDENTITY: usize = 0x174;
const RECORD_BRAWL: usize = 0x25c;
const LEAD_IDENTITY: [u32; settings::LEADS] = [0xd058_819f, 0x072b_3ff4];
const BODY_LEND_PEDESTRIAN: [usize; 1] = [RECORD_BRAWL];
const BODY_LEND_DEFAULT: [usize; 19] = [
    0x170, 0x17c, 0x1fc, 0x218, 0x228, 0x240, 0x244, 0x19c, 0x1c0, 0x1cc, 0x1d4, 0x1d8, 0x204,
    0x208, 0x234, 0x268, 0x26c, 0x288, 0x294,
];
/// A character has at most this many looks, as far as is looked.
const MOST_LOOKS: usize = 128;

/// Vicki, and her base skin: one look more than the game gives her (number 15, after her 0 to
/// 14), made of her last look without its clothes and without her lipstick layer. The Vicky
/// mod's Darner builds had it in the place of look 14 by a rule on her outfit file as it was
/// read (alpha 1 to 3.2); a DLL cannot sit there, and the user wants look 14 left as the game
/// has it. So the look is put together by the game's own composer, as its wardrobe makes one.
/// The four: the bottoms `5981b546` and `54451fcd`, the mesh shrug `11a1bdcf`, the heels
/// `b9871841`. NOT `4ddc4266`: the Darner builds' rule switched it off too ("her lipstick
/// layer", for a pale patch on the upper lip), and test 1 of 2026-12-06 left it out: the
/// colour on her nipples and between her legs was gone with it (the user; look 14 with the
/// piece, on the same CNF 1.2.0, has the colour and clean lips). It is the colour layer of
/// those places as well as of the lips, as the first reading of 2026-12-02 had it ("the
/// chest's surface"), and the version the user chose then (test E) kept it.
const VICKI_KEY: u64 = 0x6307_3d1e_e4a0_783a;
const MANDY_KEY: u64 = 0x9546_0bfd_b390_7738;
const BAILEY_KEY: u64 = 0xda23_469a_7cd6_714b;
const BASE_SKIN_OFF: [u32; 4] = [0x5981_b546, 0x5445_1fcd, 0x11a1_bdcf, 0xb987_1841];

const LUCIA_KEY: u64 = 0x6b13_b6b4_3f95_9856;
const JASON_KEY: u64 = 0xfbf1_dae4_1545_b75d;

/// Lucia's own body parts (bodypart components of her wardrobe that cs_vicki's has not).
#[rustfmt::skip]
const LUCIA_BODY: [u32; 28] = [
    0x0156_dbab, 0x06be_d6f8, 0x07d2_7af3, 0x144e_6ee3, 0x1c2a_333b, 0x1da9_07af, 0x202c_c73f, 0x343c_3d48,
    0x4086_335a, 0x492e_ee75, 0x4940_0ca6, 0x5ba5_864b, 0x5ca5_6403, 0x5f68_91a8, 0x6675_a3a8, 0x998d_7603,
    0x9b09_8d4e, 0xa4ee_28a8, 0xabc6_37da, 0xb669_3d58, 0xc4a5_0ff5, 0xc692_bc3f, 0xcd0b_9b15, 0xdc18_0dce,
    0xdd50_0b66, 0xdde9_3772, 0xf058_5a87, 0xf4bb_0664,
];

static BASE: AtomicUsize = AtomicUsize::new(0);
static WEARS_SAID: AtomicU64 = AtomicU64::new(0);
static WEARS_LAST: Mutex<Option<((u64, [u8; 12], u8, u32), std::time::Instant)>> = Mutex::new(None);
static WEARS_SKIPPED: AtomicU64 = AtomicU64::new(0);
const WEARS_RUN: std::time::Duration = std::time::Duration::from_millis(1000);
/// The game often refuses a composed outfit on the frame the modal closes, then accepts it
/// shortly afterwards once focus and the outfit record have settled. Retry without rebuilding
/// the character and report this as pending rather than as a failure.
const MERGE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
const CACHED_MODEL_RELOAD_DELAY: std::time::Duration = std::time::Duration::from_millis(160);
/// The game can accept the first composed wardrobe look but finish binding its ped only after
/// that first call returns. Re-apply a newly composed local-player look once after the UI frame
/// settles; this is deliberately slower and much shorter lived than the generic 16 ms retry.
const LOCAL_LOOK_SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(96);
const LOCAL_LOOK_REAPPLIES: u8 = 6;
/// The native wardrobe submits one visual change as several kind-3 requests: a base reset,
/// then the completed garment layer, usually 160-180 ms later. Applying each intermediate request
/// rebuilt and replayed three different looks, so a single Apply only appeared to work after the
/// player pressed it repeatedly. Coalesce this short burst and apply only its final state.
const WARDROBE_REQUEST_SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(280);
/// Live model clicks still retry quickly, without reusing the longer clothing-file bind window.
const LIVE_MODEL_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(32);
/// Bound failed model streaming after roughly eight seconds. A permanent mismatch must not keep
/// rewriting the command file at frame rate for the rest of the session.
const LIVE_MODEL_RETRY_LIMIT: usize = 48;
/// If an original Lucia wardrobe request arrives before the selected model look is resident,
/// keep the requested piece set and retry it after the streaming request completes. This never
/// depends on the source NPC still being nearby.
const ORIGINAL_CLOTHES_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(48);
const ORIGINAL_CLOTHES_RETRIES: u8 = 80;
const VERBOSE_LOOK_LOGS: usize = 96;
const GUEST_MERGE_RETRIES: u8 = 160;
const GUEST_SOURCE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
const GUEST_SOURCE_RETRIES: u8 = 48;
const PREFETCH_URGENT_SPACING: std::time::Duration = std::time::Duration::from_millis(80);
const PREFETCH_BACKGROUND_SPACING: std::time::Duration = std::time::Duration::from_millis(110);
const PREFETCH_MARK_TTL: std::time::Duration = std::time::Duration::from_secs(2);
const GUEST_SOURCE_RECHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(2);
/// A selected full model is constructed shortly after a world session begins. Composing the
/// default outfit immediately after that build can capture the head before its face material is
/// bound; the result is the black head/only eyes-and-teeth state that needs a manual model click
/// to repair. Hold the first automatic outfit pass until the built model has settled, and use a
/// session-start fallback when no model build hook is seen.
const STARTUP_MODEL_FALLBACK_DELAY: std::time::Duration = std::time::Duration::from_secs(4);
const STARTUP_MODEL_BUILD_SETTLE_DELAY: std::time::Duration =
    std::time::Duration::from_millis(2500);
const STARTUP_MODEL_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(60);
/// A look's pieces: {component, wardrobe} pairs.
type Pieces = Vec<(u32, u32)>;
/// Result of a successfully dressed catalogue outfit. `Acquired` is returned exactly once per
/// outfit and game session, after its resources completed loading for the first time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GuestOutcome {
    Applied,
    Acquired,
    Pending,
}

#[derive(Clone, Copy, Debug)]
struct CachedComposition {
    look: Option<usize>,
    count: u32,
    busy: bool,
    from_cache: bool,
}

#[derive(Clone)]
struct LiveModelComposition {
    id: String,
    look: usize,
    model_look: usize,
    model_number: u32,
    model_outfit: u32,
    filed: u32,
    pieces: Pieces,
    base: Pieces,
    appearance: Pieces,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct MutableOutfitSnapshot {
    /// The mutable layers in the exact order the game returned them. Keeping the order is what
    /// lets a shop preview that changes one trailing garment layer be mapped back onto the
    /// outfit the player can actually see.
    order: Pieces,
    /// A store preview is built on the game's hidden tropical outfit. Normal wardrobe requests
    /// frequently share most of their appearance layers too, so similarity alone is not evidence
    /// that a request is a store delta. Once a store sequence starts, this also marks the raw
    /// previews that followed it even when the purchased slot removed one of the base markers.
    store_preview: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct WardrobeRawState {
    /// The game outfit from before the first current-world wardrobe request. Original wardrobes
    /// rebuild every single-item preview from this base, even after the player changed outfits.
    entry: Option<Pieces>,
    /// The preceding stable raw request. Comparing against this reveals the one item the player
    /// actually selected, while the stale base layers and eyewear are ignored.
    previous: Option<Pieces>,
}

#[derive(Clone, Debug)]
struct WardrobePending {
    id: u32,
    filed: u32,
    pieces: Pieces,
    look_bytes: [u8; 16],
    due: std::time::Instant,
    generation: u64,
    attempts: u8,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum WardrobeRawDecision {
    /// The request is byte-for-byte (as a garment set) the outfit already visible.
    Keep,
    /// Only the listed layer changes are real. Apply them over the currently visible outfit so a
    /// stale native wardrobe base cannot switch a white outfit back to a pink saved outfit.
    Patch(OutfitPatch),
    /// The player selected a complete saved outfit rather than one garment.
    Full,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct OutfitPatch {
    added: Pieces,
    removed: Pieces,
    /// Number of trailing mutable layers to displace from the currently visible outfit.
    replace_tail: usize,
    /// New layers in the changed tail. They are removed from the count when already present.
    tail_added: Pieces,
    /// True when this patch describes a hidden store base behind the currently visible outfit.
    /// Such a patch changes only the purchased slot; an authoritative visible-outfit change also
    /// drops the previous outfit's transient appearance layers.
    preserve_visible_appearance: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum OutfitDelta {
    Same,
    Apply(OutfitPatch),
}
/// Failed looks are not tried again immediately: a moving wardrobe asks for several outfits a
/// second, and a look that failed once will usually fail the same way until its files settle.
const MERGE_FAILURE_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);
const MAX_MERGE_STATES: usize = 64;
const MAX_MERGE_CACHE: usize = 4096;
const MAX_GAME_OUTFIT_HISTORY: usize = 16;
const MAX_SHOP_DELTA_ITEMS: usize = 4;
const SHOP_DELTA_TAIL_WINDOW: usize = 6;
/// The complete hidden base emitted by clothing and shoe stores in seen game logs. Requiring its
/// garment pair and default base layers keeps ordinary modular wardrobe requests out of the
/// store-delta path. Similarity to an earlier wardrobe request alone previously removed a
/// jacket/top layer and left the player half dressed after leaving the wardrobe.
const STORE_PREVIEW_MARKERS: [u32; 6] = [
    0xdab7_309a,
    0x5d85_91e7,
    0xe321_3548,
    0xc803_c0b1,
    0xcd31_8bac,
    0x21bb_b052,
];
const DEFAULT_CACHE_SLOT: usize = usize::MAX;

fn merge_hash(mut hash: u64, value: u64) -> u64 {
    for byte in value.to_le_bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// The exact composer input, not the wardrobe entry that happened to ask for it. Several shop
/// entries carry the same clothes under different ids; they can safely share one made look.
fn merge_signature(pieces: &[(u32, u32)], filed: u32, worn: u64) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325;
    hash = merge_hash(hash, worn);
    hash = merge_hash(hash, u64::from(filed));
    hash = merge_hash(hash, pieces.len() as u64);
    for &(component, wardrobe) in pieces {
        hash = merge_hash(hash, u64::from(component) << 32 | u64::from(wardrobe));
    }
    hash
}

/// A composed outfit overlays clothing from another character on the selected complete model.
/// The composer's filing hash must identify the destination model's body archive; using the
/// source outfit's hash makes `cs_*` heads and bodies unavailable and leaves the character naked.
fn destination_filed(selected: u32, source: u32) -> u32 {
    if selected != 0 {
        selected
    } else {
        source
    }
}

/// The game dereferences every appearance pointer handed to dress/build hooks. A zero fallback
/// is "no replacement", never a valid look, or the game crashes immediately on the next frame.
fn nonzero_look(look: usize) -> Option<u64> {
    (look != 0).then_some(look as u64)
}

/// A queued composed-look retry remains valid only until another look has been recorded as the
/// current applied appearance for this generation.
fn pending_look_still_current(pending: usize, applied: usize) -> bool {
    applied == 0 || applied == pending
}

/// The six saved custom model slots belong only to Lucia (lead 0). Jason must never enter that
/// model-loading path, because both leads then tried to dress the same local player in different
/// looks and caused visible model/outfit flicker.
fn lead_custom_slot(index: usize, configured: Option<usize>) -> Option<usize> {
    (index == 0).then_some(configured).flatten()
}

/// The game composes an original Lucia outfit on the session-start model first, then calls our
/// dress hook. Keep that model's native body/appearance separately so only the actual outfit
/// contribution is carried onto a live-selected model. Some original Lucia wardrobe items are not
/// present in the decoded Z-ROX/clothing tables; dropping those unknown hashes made the outfit
/// appear missing even though the composer received the complete record.
fn original_outfit_layers(
    pieces: &[(u32, u32)],
    model_presentation: &[(u32, u32)],
    requested_appearance: &[(u32, u32)],
) -> Pieces {
    let mut layers = Vec::new();
    for &piece in pieces {
        let (component, _) = piece;
        if is_known_model_body(component)
            || model_presentation.contains(&piece)
            || requested_appearance.contains(&piece)
            || layers.contains(&piece)
        {
            continue;
        }
        layers.push(piece);
    }
    layers
}

/// Compare two garment-only layer sets without depending on the order used by the wardrobe.
fn same_clothing_set(left: &[(u32, u32)], right: &[(u32, u32)]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter().all(|piece| right.contains(piece))
}

/// Keep the selected model's non-garment layers in the exact order the game supplied them.
/// Some complete models (notably Vicki) have face/head material layers before their body meshes;
/// concatenating `base` and `appearance` moved those layers after the body and made skin vanish
/// whenever player clothing replaced the model's own garments. Newly added appearance layers
/// (for example a Mandy source hairstyle) go after the inherited sequence, and the new garment
/// layers go last. Exact duplicates are removed so repeated retries cannot grow the look.
fn merge_inherited_model_order(
    current: &[(u32, u32)],
    base: &[(u32, u32)],
    appearance: &[(u32, u32)],
    wearable: &[(u32, u32)],
) -> Pieces {
    let mut out = Vec::new();
    for piece in current {
        if (base.contains(piece) || appearance.contains(piece)) && !out.contains(piece) {
            out.push(*piece);
        }
    }
    for piece in base.iter().chain(appearance.iter()) {
        if !out.contains(piece) {
            out.push(*piece);
        }
    }
    for piece in wearable {
        if !out.contains(piece) {
            out.push(*piece);
        }
    }
    out
}

/// Native Mandy preset whose garment set produced a saved player outfit. Player default clothes
/// are usually captured from one of these slots; finding the slot lets another model request the
/// exact source look before composing, instead of silently dropping every Mandy garment because
/// Mandy's archive was not resident.
fn native_preset_slot_for_clothing(saved: &[(u32, u32)]) -> Option<usize> {
    if saved.is_empty() {
        return None;
    }
    (0..settings::NATIVE_PRESET_SLOTS).find(|&slot| {
        let Some(preset) = settings::user_preset(slot) else {
            return false;
        };
        let source = clothing_part(&preset.pieces, ClothingPart::Whole);
        saved.iter().all(|piece| source.contains(piece))
    })
}

fn composition_has_identity(produced: &[(u32, u32)], required: &[(u32, u32)]) -> bool {
    required.iter().all(|piece| produced.contains(piece))
}

/// Mandy's ordinary identity layers leave the chest detail off when they are composed as a
/// clothing-free look. `4ddc4266` is the shared female bare-skin colour layer (it also carries
/// Vicki's lip colour). `768f20fb:44e21c90` is the actual `bodynipplesgen_fr1_*` geometry used
/// by the game's Delights/Joh/NINE1NINE dancers. The old `560bfb65` value was the category hash,
/// not the state hash, so the composer silently left the chest detail out. Replace an existing
/// pair rather than merely checking the component, otherwise Mandy's stale state survives.
const MANDY_BARE_DETAILS: [(u32, u32); 2] =
    [(0x4ddc_4266, 0x44e2_1c90), (0x768f_20fb, 0x44e2_1c90)];

/// Chest geometry that is independent of the selected garment. Some dancer looks contain this
/// layer, but the clothing-only merge used to discard it because accessories were not classified
/// as a top/bottom slot. Preserve the source layer when present; the caller adds the shared
/// nude-detail layer for an uncovered dancer look that has no top or full-body garment.
const GUEST_ANATOMY: [u32; 5] = [
    0x1e03_60b1,
    0x42d6_759a,
    0x768f_20fb,
    0xc132_81a0,
    0xc4f3_abea,
];

/// Components in Mandy's own decoded `parts.json` that the generic Z-ROX body tables may not
/// carry. They are the head, eyes, teeth and the two nude upper/lower body meshes. Together with
/// [`zrox::is_body_identity`] and the bare details above, these are the only layers that stay
/// fixed while the player edits hair, make-up, tattoos, jewellery and other accessories.
const MANDY_CORE_IDENTITY: [u32; 7] = [
    0xda41_b1ae,
    0x9342_c964,
    0x9a20_772d,
    0x806b_7d17,
    0x2d33_8191,
    0x4ddc_4266,
    0x768f_20fb,
];

/// Shared female body skin/material layer present in every complete model's native look.
/// Z-ROX does not classify it as a body part, so older merges moved it into "appearance" and
/// appended it after the upper/lower body meshes. The composer then replaced the visible skin
/// with this later material-only layer, leaving hair, clothing and shoes floating without a
/// head, torso, arms or legs whenever player clothing was applied to any selected model.
const SHARED_BODY_SKIN_LAYER: u32 = 0xadb2_06b7;

/// Body-part components decoded from each complete model's own `parts.json`. The generic Z-ROX
/// body tables do not include every `cs_*` head, eye or skin layer. Using the selected model's
/// own body set keeps its physical identity underneath borrowed clothing instead of allowing
/// those unknown parts to be dropped while a Mandy-native preset is composed.
#[rustfmt::skip]
const SPECIAL_MODEL_BODY: &[(&str, &[u32])] = &[
    ("vicki", &[0x0e90_6361, 0x322b_75c7, 0x9a20_772d, 0xd8e9_5667, 0xe76e_e9cc]),
    ("bailey", &[0x098b_b855, 0x2638_f118, 0x3ece_9d7b, 0x9a20_772d, 0xcd13_a1a6]),
];

// Hair, brows and lashes generated from every female (`fr1`) decoded ped part. The previous
// hand-maintained 59-entry table omitted actual hairstyles for 146 catalogue outfits, so the
// old hair was removed and the unclassified source hair was dropped, leaving the character bald.
include!("guest_hair.inc");
// Female hat, glasses, mask and headphone layers collected from every decoded look. Some live
// custom models use component hashes absent from Z-ROX's fixed appearance subset (for example
// `451faecb` aviator glasses), so classification must not depend on that subset alone.
include!("model_accessories.inc");

fn is_fixed_mandy_identity(component: u32) -> bool {
    zrox::is_body_identity(component) || MANDY_CORE_IDENTITY.contains(&component)
}

fn known_complete_model_body(key: u64, component: u32) -> bool {
    let special = |id: &str| {
        SPECIAL_MODEL_BODY
            .iter()
            .find(|(name, _)| *name == id)
            .is_some_and(|(_, body)| body.contains(&component))
    };
    match key {
        MANDY_KEY => is_fixed_mandy_identity(component),
        VICKI_KEY => zrox::is_body_identity(component) || special("vicki"),
        BAILEY_KEY => zrox::is_body_identity(component) || special("bailey"),
        _ => false,
    }
}

fn row_body_identity(row: &photos::Row, component: u32) -> bool {
    if is_guest_headwear(component) {
        return false;
    }
    zrox::is_body_identity(component)
        || row.body.contains(&component)
        || known_complete_model_body(row.key, component)
}

fn is_selected_body_identity(character: &str, component: u32) -> bool {
    // Hats, glasses, masks and headphones are wardrobe choices, never physical identity.
    if is_guest_headwear(component) {
        return false;
    }
    if component == SHARED_BODY_SKIN_LAYER {
        return true;
    }
    match character {
        "mandy" => is_fixed_mandy_identity(component),
        "lucia" => {
            zrox::is_body_identity(component)
                || LUCIA_BODY.contains(&component)
                || component == 0x9a20_772d
        }
        _ => {
            zrox::is_body_identity(component)
                || photos::by_id(character).is_some_and(|row| row_body_identity(row, component))
                || SPECIAL_MODEL_BODY
                    .iter()
                    .find(|(id, _)| *id == character)
                    .is_some_and(|(_, body)| body.contains(&component))
        }
    }
}

/// Layers that belong to Lucia's own head, body or shared skin material. These must never be
/// copied onto another model when one of Lucia's wardrobe records is applied.
fn is_lucia_body_identity(component: u32) -> bool {
    component == SHARED_BODY_SKIN_LAYER
        || zrox::is_body_identity(component)
        || LUCIA_BODY.contains(&component)
}

/// Only portable cosmetics/accessories from an original Lucia outfit are transferred to another
/// model. A native look can contain dozens of face/morph/material bookkeeping layers; loading them
/// on another model increases a 35-piece composition to 60+ pieces and visibly slows every outfit
/// switch even though those layers do not change the requested hair, make-up, accessory or garment.
fn is_portable_original_outfit_appearance(component: u32) -> bool {
    is_guest_hair(component)
        || is_removable_model_accessory(component)
        || zrox::is_makeup(component)
        || zrox::is_tattoo(component)
        || (zrox::is_appearance(component) && !is_known_model_body(component))
        || (zrox::is_wearable(component)
            && !zrox::is_clothing(component)
            && clothing::slot(component).is_none())
}

/// Alpha 2.69 selected upper/lower body meshes from other women. Their drawables also remap skin
/// materials to the source character, which made Mandy look like another ethnicity. No merge may
/// carry one of those meshes forward: discard every known upper/lower body drawable and restore
/// Mandy's own pair while retaining her independent skin-detail, head and anatomy layers.
fn normalize_mandy_body(body: &mut Pieces) {
    body.retain(|(component, _)| {
        !(zrox::BODY_UPPER.contains(component) || zrox::BODY_LOWER.contains(component))
    });
    for piece in [(0x806b_7d17, 0x44e2_1c90), (0x2d33_8191, 0x44e2_1c90)] {
        if !body.contains(&piece) {
            body.push(piece);
        }
    }
}

fn normalize_selected_body(body: &mut Pieces, mandy: bool) {
    if mandy {
        normalize_mandy_body(body);
    }
}

fn is_guest_hair(component: u32) -> bool {
    GUEST_HAIR.binary_search(&component).is_ok()
}

fn is_guest_hair_style(component: u32) -> bool {
    GUEST_HAIR_STYLES.binary_search(&component).is_ok()
}

fn is_guest_brows(component: u32) -> bool {
    GUEST_HAIR_BROWS.binary_search(&component).is_ok()
}

fn is_guest_lashes(component: u32) -> bool {
    GUEST_HAIR_LASHES.binary_search(&component).is_ok()
}

fn is_guest_hair_accessory(component: u32) -> bool {
    GUEST_HAIR_ACCESSORIES.binary_search(&component).is_ok()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum HeadAccessorySlot {
    Headwear,
    Eyewear,
    FaceCover,
    Earwear,
}

fn head_accessory_slot(component: u32) -> Option<HeadAccessorySlot> {
    if MODEL_HEADWEAR.binary_search(&component).is_ok() {
        Some(HeadAccessorySlot::Headwear)
    } else if MODEL_EYEWEAR.binary_search(&component).is_ok() {
        Some(HeadAccessorySlot::Eyewear)
    } else if MODEL_FACECOVER.binary_search(&component).is_ok() {
        Some(HeadAccessorySlot::FaceCover)
    } else if MODEL_EARWEAR.binary_search(&component).is_ok() {
        Some(HeadAccessorySlot::Earwear)
    } else {
        None
    }
}

/// A model-native wearable that is not a garment or a selectable beauty layer. These layers are
/// allowed to disappear when the player removes them in a wardrobe/shop request.
fn is_removable_model_accessory(component: u32) -> bool {
    head_accessory_slot(component).is_some()
        || (zrox::is_wearable(component)
            && !zrox::is_clothing(component)
            && clothing::slot(component).is_none()
            && !is_guest_hair(component)
            && !zrox::is_makeup(component)
            && !zrox::is_tattoo(component))
}

fn is_guest_headwear(component: u32) -> bool {
    head_accessory_slot(component).is_some()
}

fn is_source_beauty(component: u32) -> bool {
    is_guest_hair(component) || zrox::is_makeup(component)
}

/// Split a composed look into Mandy's physical identity and the appearance layers the user is
/// allowed to change. Clothing is omitted: callers append its own independently classified set.
#[cfg(test)]
fn split_mandy_identity(pieces: &[(u32, u32)]) -> (Pieces, Pieces) {
    split_selected_identity(pieces, true)
}

#[cfg(test)]
fn split_selected_identity(pieces: &[(u32, u32)], mandy: bool) -> (Pieces, Pieces) {
    split_selected_identity_for(pieces, if mandy { "mandy" } else { "vicki" })
}

#[cfg(test)]
fn split_selected_identity_for(pieces: &[(u32, u32)], character: &str) -> (Pieces, Pieces) {
    let mut body = Vec::new();
    let mut appearance = Vec::new();
    for &(component, wardrobe) in pieces {
        if zrox::is_wearable(component) {
            continue;
        }
        if is_selected_body_identity(character, component) {
            body.push((component, wardrobe));
        } else {
            appearance.push((component, wardrobe));
        }
    }
    normalize_selected_body(&mut body, character == "mandy");
    (body, appearance)
}

/// Appearance requested by Lucia's wardrobe or one of her original saved outfits. This is always
/// classified as a Lucia record, independent of the model currently standing in the world, so a
/// Vicki/Bailey/Mandy/custom model cannot leak different body layers into the request.
#[cfg(test)]
fn split_requested_appearance(pieces: &[(u32, u32)]) -> Pieces {
    split_requested_appearance_for(pieces, true)
}

#[cfg(test)]
fn split_requested_appearance_for(pieces: &[(u32, u32)], mandy: bool) -> Pieces {
    let _ = mandy;
    split_requested_appearance_for_character(pieces, "lucia")
}

fn split_requested_appearance_for_character(pieces: &[(u32, u32)], _character: &str) -> Pieces {
    // Use the guest-layer split rather than split_selected_identity_for(): the latter intentionally
    // drops every Z-ROX wearable, which also drops rings, necklaces, glasses and watches from a
    // player's original outfit. Jewelry is appearance, not a body slot and not a garment.
    split_guest_layers_for_character(pieces, "lucia")
        .1
        .into_iter()
        .filter(|(component, _)| {
            !is_lucia_body_identity(*component)
                && is_portable_original_outfit_appearance(*component)
        })
        .collect()
}

/// Split a guest-composed look without treating every Z-ROX wearable as clothing. Jewellery,
/// glasses, bags and similar wearable accessories stay in the free appearance layer.
#[cfg(test)]
fn split_guest_layers(pieces: &[(u32, u32)]) -> (Pieces, Pieces, Pieces) {
    split_guest_layers_for(pieces, true)
}

#[cfg(test)]
fn split_guest_layers_for(pieces: &[(u32, u32)], mandy: bool) -> (Pieces, Pieces, Pieces) {
    split_guest_layers_for_character(pieces, if mandy { "mandy" } else { "vicki" })
}

fn split_guest_layers_for_character(
    pieces: &[(u32, u32)],
    character: &str,
) -> (Pieces, Pieces, Pieces) {
    let mut body = Vec::new();
    let mut appearance = Vec::new();
    let mut clothing = Vec::new();
    for &(component, wardrobe) in pieces {
        if is_selected_body_identity(character, component) {
            body.push((component, wardrobe));
        } else if clothing::slot(component).is_some() || zrox::is_clothing(component) {
            clothing.push((component, wardrobe));
        } else {
            appearance.push((component, wardrobe));
        }
    }
    normalize_selected_body(&mut body, character == "mandy");
    (body, appearance, clothing)
}

/// The part of a guest look that makes its visual identity: hair, brows, lashes and the make-up
/// layers Z-ROX classifies. The source head, eyes, teeth, skin, body, tattoos and accessories are
/// deliberately excluded, so Mandy keeps her face and independent accessory choices.
fn guest_beauty(pieces: &[(u32, u32)]) -> Pieces {
    pieces
        .iter()
        .filter(|(component, _)| is_source_beauty(*component))
        .copied()
        .collect()
}

fn guest_anatomy(pieces: &[(u32, u32)]) -> Pieces {
    pieces
        .iter()
        .copied()
        .filter(|(component, _)| GUEST_ANATOMY.binary_search(component).is_ok())
        .collect()
}

/// A whole guest outfit carries its original hairstyle and make-up. When only one garment slot is
/// being mixed, the current hairstyle and make-up remain untouched. Source beauty is appended
/// after existing appearance so same-slot components in the composer take precedence.
fn combine_guest_appearance(
    current: &[(u32, u32)],
    source_beauty: &[(u32, u32)],
    part: ClothingPart,
) -> Pieces {
    let mut combined: Pieces = current.to_vec();
    if part != ClothingPart::Whole {
        return combined;
    }
    let replaces_hair = source_beauty
        .iter()
        .any(|(component, _)| is_guest_hair_style(*component));
    let replaces_brows = source_beauty
        .iter()
        .any(|(component, _)| is_guest_brows(*component));
    let replaces_lashes = source_beauty
        .iter()
        .any(|(component, _)| is_guest_lashes(*component));
    let replaces_hair_accessories = source_beauty
        .iter()
        .any(|(component, _)| is_guest_hair_accessory(*component));
    let replaces_makeup = source_beauty
        .iter()
        .any(|(component, _)| zrox::is_makeup(*component));
    combined.retain(|(component, _)| {
        !(replaces_hair && is_guest_hair_style(*component))
            && !(replaces_brows && is_guest_brows(*component))
            && !(replaces_lashes && is_guest_lashes(*component))
            && !((replaces_hair || replaces_hair_accessories)
                && is_guest_hair_accessory(*component))
            && !(replaces_makeup && zrox::is_makeup(*component))
    });
    combined.extend_from_slice(source_beauty);
    combined
}

/// Every non-Mandy model keeps its own hair, make-up, tattoos and accessories. Source guest
/// heads and hairstyles are authored for another skull, so importing them can leave Vicki or
/// Lucia bald or with a mismatched scalp. Their clothes still use the normal source catalogue.
fn combine_guest_appearance_for(
    current: &[(u32, u32)],
    source_beauty: &[(u32, u32)],
    part: ClothingPart,
    selected_is_mandy: bool,
) -> Pieces {
    if selected_is_mandy {
        combine_guest_appearance(current, source_beauty, part)
    } else {
        current.to_vec()
    }
}

/// Only the genuine fixed Mandy model may import a preset's source hairstyle and make-up.
/// Vicki, Bailey, Lucia, and every live-recorded custom appearance keep their own beauty layers.
fn keeps_mandy_source_beauty(character_id: &str, custom_model: Option<usize>) -> bool {
    character_id == "mandy" && custom_model.is_none()
}

/// Appearance to keep when the game swaps back to one of the player's own outfits. Fixed Mandy
/// may accept the wardrobe record's requested hair/make-up, but every other fixed or recorded
/// model keeps the independent player appearance baseline; its clothing record is never allowed
/// to remove or replace that model's head and hair.
#[cfg(test)]
fn restored_player_appearance(
    current_appearance: &[(u32, u32)],
    requested_appearance: &[(u32, u32)],
) -> Pieces {
    if requested_appearance.is_empty() {
        current_appearance.to_vec()
    } else {
        requested_appearance.to_vec()
    }
}

fn same_look_bytes(saved: usize, incoming: u64) -> bool {
    if saved < 0x1_0000 || incoming < 0x1_0000 {
        return false;
    }
    let mut left = [0u8; 12];
    let mut right = [0u8; 12];
    mem::bytes(saved, &mut left) && mem::bytes(incoming as usize, &mut right) && left == right
}

fn prefetch_mark_fresh(at: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(at) < PREFETCH_MARK_TTL
}

fn guest_source_request_due(
    requested: Option<(u64, u32, std::time::Instant)>,
    key: (u64, u32),
    now: std::time::Instant,
    source_resident: bool,
    force: bool,
) -> bool {
    if force {
        return true;
    }
    match requested {
        None => true,
        Some((old_key, old_look, at)) => {
            (old_key, old_look) != key
                || (!source_resident
                    && now.saturating_duration_since(at) >= GUEST_SOURCE_RECHECK_DELAY)
        }
    }
}

/// A fixed mod-side preset yields only after the game asks for a genuinely different kind-3
/// wardrobe/shop outfit. The first startup/save record is still captured, and repeated echoes of
/// that record stay behind the preset; a new single-item purchase must not make the old preset
/// fight the player's new clothes.
fn fixed_preset_should_yield(user_look: usize, asked: u64, composed: bool, fixed: usize) -> bool {
    composed && fixed != 0 && user_look != 0 && !same_look_bytes(user_look, asked)
}

fn clothing_slots_conflict(previous: clothing::Slot, added: clothing::Slot) -> bool {
    previous == added || previous == clothing::Slot::Full || added == clothing::Slot::Full
}

/// Merge one kind-1 shop/wardrobe layer into the look the player is actually wearing. Exact
/// categories replace their previous item instead of stacking, while every unrelated model,
/// appearance and garment layer is preserved.
fn merge_kind_one_layer(appearance: &mut Pieces, clothing: &mut Pieces, added: (u32, u32)) -> bool {
    let component = added.0;
    if is_lucia_body_identity(component)
        || is_known_model_body(component)
        || zrox::is_body_identity(component)
    {
        return false;
    }
    if is_guest_garment(component) {
        if let Some(added_slot) = clothing::slot(component) {
            clothing.retain(|(current, _)| {
                clothing::slot(*current)
                    .is_none_or(|current_slot| !clothing_slots_conflict(current_slot, added_slot))
            });
        } else {
            clothing.retain(|(current, _)| *current != component);
        }
        clothing.push(added);
        return true;
    }
    if is_guest_hair_style(component) {
        appearance.retain(|(current, _)| !is_guest_hair_style(*current));
    } else if is_guest_brows(component) {
        appearance.retain(|(current, _)| !is_guest_brows(*current));
    } else if is_guest_lashes(component) {
        appearance.retain(|(current, _)| !is_guest_lashes(*current));
    } else if is_guest_hair_accessory(component) {
        appearance.retain(|(current, _)| !is_guest_hair_accessory(*current));
    } else if zrox::is_makeup(component) {
        appearance.retain(|(current, _)| !zrox::is_makeup(*current));
    } else if zrox::is_tattoo(component) {
        appearance.retain(|(current, _)| !zrox::is_tattoo(*current));
    } else if let Some(added_category) = head_accessory_slot(component) {
        appearance.retain(|(current, _)| head_accessory_slot(*current) != Some(added_category));
    } else {
        appearance.retain(|(current, _)| *current != component);
    }
    appearance.push(added);
    true
}

fn mutable_outfit_snapshot(pieces: &Pieces, selected_id: &str) -> MutableOutfitSnapshot {
    let order: Pieces = pieces
        .iter()
        .copied()
        .filter(|(component, _)| {
            !is_selected_body_identity(selected_id, *component) && !is_known_model_body(*component)
        })
        .collect();
    let store_preview = STORE_PREVIEW_MARKERS
        .iter()
        .all(|marker| order.iter().any(|(component, _)| component == marker));
    MutableOutfitSnapshot {
        order,
        store_preview,
    }
}

/// Recognise a shop/single-slot edit from two native game outfit snapshots. A shop purchase can
/// arrive as a complete kind-3 look even when one slot changed. Such a look shares almost every
/// mutable piece with an earlier preview snapshot and changes only a few pieces.
fn outfit_delta(
    previous: &MutableOutfitSnapshot,
    current: &MutableOutfitSnapshot,
) -> Option<OutfitDelta> {
    let added: Pieces = current
        .order
        .iter()
        .filter(|piece| !previous.order.contains(piece))
        .copied()
        .collect();
    let removed: Pieces = previous
        .order
        .iter()
        .filter(|piece| !current.order.contains(piece))
        .copied()
        .collect();
    if added.is_empty() && removed.is_empty() {
        return Some(OutfitDelta::Same);
    }
    let shared = previous
        .order
        .iter()
        .filter(|piece| current.order.contains(piece))
        .count();
    let longest = previous.order.len().max(current.order.len());
    if added.len() > MAX_SHOP_DELTA_ITEMS
        || removed.len() > MAX_SHOP_DELTA_ITEMS
        || shared < 2
        || shared * 5 < longest * 3
    {
        return None;
    }

    // Shoes and several native garments are absent from the decoded slot tables. Their layers
    // are nevertheless appended as a short tail by the native composer. Pair the changed tail
    // positions so `old_shoe -> new_shoe` can replace the visible outfit's trailing shoes rather
    // than exposing the hidden preview outfit that supplied the comparison snapshot.
    let previous_tail =
        &previous.order[previous.order.len().saturating_sub(SHOP_DELTA_TAIL_WINDOW)..];
    let current_tail = &current.order[current.order.len().saturating_sub(SHOP_DELTA_TAIL_WINDOW)..];
    let removed_tail = previous_tail
        .iter()
        .filter(|piece| !current.order.contains(piece))
        .count();
    let tail_added: Pieces = current_tail
        .iter()
        .filter(|piece| !previous.order.contains(piece))
        .copied()
        .collect();
    let replace_tail = removed_tail.min(tail_added.len());

    if tail_added.len() > MAX_SHOP_DELTA_ITEMS {
        return None;
    }
    Some(OutfitDelta::Apply(OutfitPatch {
        added,
        removed,
        replace_tail,
        tail_added,
        preserve_visible_appearance: false,
    }))
}

fn wardrobe_snapshot(pieces: &[(u32, u32)]) -> MutableOutfitSnapshot {
    MutableOutfitSnapshot {
        order: pieces.to_vec(),
        store_preview: false,
    }
}

/// Project only the item changed by the native wardrobe. A one-slot change swaps at most one
/// removed and one added layer (two mutable layers total). Larger differences are complete saved
/// outfits and must replace the visible set instead of being merged into it.
fn wardrobe_item_patch(previous: &[(u32, u32)], current: &[(u32, u32)]) -> Option<OutfitPatch> {
    let delta = outfit_delta(&wardrobe_snapshot(previous), &wardrobe_snapshot(current))?;
    let OutfitDelta::Apply(mut patch) = delta else {
        return None;
    };
    if patch.added.len() + patch.removed.len() > 2 {
        return None;
    }
    // Wardrobe requests already carry exact component hashes. Tail displacement is for hidden
    // shop bases and would guess at positions in an unrelated visible outfit.
    patch.replace_tail = 0;
    patch.tail_added.clear();
    patch.preserve_visible_appearance = true;
    Some(patch)
}

fn wardrobe_raw_decision(
    entry: Option<&[(u32, u32)]>,
    previous: Option<&[(u32, u32)]>,
    current: &[(u32, u32)],
) -> WardrobeRawDecision {
    if let Some(previous) = previous {
        let delta = outfit_delta(&wardrobe_snapshot(previous), &wardrobe_snapshot(current));
        match delta {
            Some(OutfitDelta::Same) => return WardrobeRawDecision::Keep,
            Some(OutfitDelta::Apply(_)) => {
                if let Some(patch) = wardrobe_item_patch(previous, current) {
                    return WardrobeRawDecision::Patch(patch);
                }
            }
            None => {}
        }
    }
    // A single garment preview is often rebuilt from the native wardrobe's untouched entry base.
    // When that produces only a base-reset/subset request, keep the world outfit that is already
    // visible instead of overwriting it with the stale saved outfit.
    if let Some(entry) = entry {
        let entry_delta = outfit_delta(&wardrobe_snapshot(entry), &wardrobe_snapshot(current));
        match entry_delta {
            Some(OutfitDelta::Same) => return WardrobeRawDecision::Keep,
            Some(OutfitDelta::Apply(_)) if current.iter().all(|piece| entry.contains(piece)) => {
                return WardrobeRawDecision::Keep;
            }
            _ => {}
        }
    }
    WardrobeRawDecision::Full
}

fn best_outfit_delta(
    history: &[MutableOutfitSnapshot],
    current: &MutableOutfitSnapshot,
) -> Option<OutfitDelta> {
    // Compare only with the preview that is immediately being shown. Keeping a wider history and
    // selecting the most similar older snapshot matched unrelated wardrobe outfits; ignoring a
    // repeated snapshot also stopped A -> B -> A store navigation from reverting to A.
    let previous = history.last()?;
    if !previous.store_preview {
        return None;
    }
    if previous == current {
        return Some(OutfitDelta::Same);
    }
    let delta = outfit_delta(previous, current)?;
    Some(match delta {
        OutfitDelta::Apply(mut patch) => {
            // Every delta between two hidden store bases still has to be projected onto the
            // player's visible outfit.
            patch.preserve_visible_appearance = true;
            OutfitDelta::Apply(patch)
        }
        OutfitDelta::Same => OutfitDelta::Same,
    })
}

fn remember_outfit_snapshot(
    history: &mut Vec<MutableOutfitSnapshot>,
    snapshot: MutableOutfitSnapshot,
) {
    history.retain(|existing| existing != &snapshot);
    if history.len() >= MAX_GAME_OUTFIT_HISTORY {
        history.remove(0);
    }
    history.push(snapshot);
}

fn patch_version(patch: &OutfitPatch, replaced_tail: usize) -> u64 {
    let mut version = 0x5348_4f50_5041_5443u64;
    for &piece in &patch.added {
        version = merge_hash(version, u64::from(piece.0) << 32 | u64::from(piece.1));
    }
    version = merge_hash(version, patch.removed.len() as u64);
    for &(component, wardrobe) in &patch.removed {
        version = merge_hash(version, u64::from(component) << 32 | u64::from(wardrobe));
    }
    merge_hash(version, replaced_tail as u64)
}

/// Remove the exact patch sources from the currently visible raw layers. Body identity, hair and
/// make-up are never eligible as anonymous tail replacements.
fn remove_patch_sources(pieces: &mut Pieces, selected_id: &str, patch: &OutfitPatch) -> usize {
    let new_tail = patch
        .tail_added
        .iter()
        .filter(|piece| !pieces.contains(piece))
        .count();
    let replace_tail = patch.replace_tail.min(new_tail);
    let mut removed_tail = 0usize;
    let mut index = pieces.len();
    while index > 0 && removed_tail < replace_tail {
        index -= 1;
        let component = pieces[index].0;
        let protected = is_selected_body_identity(selected_id, component)
            || is_known_model_body(component)
            || zrox::is_body_identity(component)
            || is_source_beauty(component)
            || zrox::is_makeup(component)
            || zrox::is_tattoo(component);
        if !protected {
            pieces.remove(index);
            removed_tail += 1;
        }
    }
    pieces.retain(|(component, _)| {
        is_selected_body_identity(selected_id, *component)
            || !patch
                .removed
                .iter()
                .any(|(removed, _)| removed == component)
    });
    removed_tail
}

fn merge_outfit_patch_layers(
    appearance: &mut Pieces,
    clothing: &mut Pieces,
    current_pieces: &[(u32, u32)],
    patch: &OutfitPatch,
    replaced_tail: usize,
    preserve_visible_appearance: bool,
) -> bool {
    for &piece in &patch.added {
        if current_pieces.contains(&piece) {
            continue;
        }
        let tail_replacement = replaced_tail > 0 && patch.tail_added.contains(&piece);
        let mapped_slot =
            clothing::slot(piece.0).is_some() || EXTRA_ORIGINAL_OUTFIT_LAYERS.contains(&piece.0);
        let mapped_appearance = is_source_beauty(piece.0)
            || zrox::is_makeup(piece.0)
            || zrox::is_tattoo(piece.0)
            || head_accessory_slot(piece.0).is_some()
            || (zrox::is_wearable(piece.0)
                && !is_guest_garment(piece.0)
                && !is_known_model_body(piece.0));
        // The hidden store base can differ by unrelated unclassified garment layers. Only apply
        // an addition when its slot/category is known or its exact trailing position identifies
        // it; otherwise it cannot be mapped safely onto a different visible outfit.
        if preserve_visible_appearance && !tail_replacement && !mapped_slot && !mapped_appearance {
            continue;
        }
        if !merge_kind_one_layer(appearance, clothing, piece) {
            return false;
        }
        // Unknown native shoe hashes are absent from the decoded slot tables and therefore land
        // in the appearance bucket above. A detected tail replacement is nevertheless a garment
        // layer: keep it last so the composer applies it after the visible clothes instead of
        // moving the new shoe ahead of the outfit it belongs to.
        let protected_appearance = is_source_beauty(piece.0)
            || zrox::is_makeup(piece.0)
            || zrox::is_tattoo(piece.0)
            || head_accessory_slot(piece.0).is_some();
        if tail_replacement && !protected_appearance {
            appearance.retain(|candidate| *candidate != piece);
            clothing.retain(|candidate| *candidate != piece);
            clothing.push(piece);
        }
    }
    true
}

/// A selected model's own appearance, captured before original Lucia outfits add their transient
/// layers. It is the safe baseline to restore when one of those layers changed the state of a
/// model component.
fn outfit_owned_appearance(
    requested: &[(u32, u32)],
    model_baseline: &[(u32, u32)],
    selected_id: &str,
) -> Pieces {
    let mut owned = Vec::new();
    for &piece in requested {
        if is_selected_body_identity(selected_id, piece.0)
            || is_known_model_body(piece.0)
            || is_lucia_body_identity(piece.0)
            || model_baseline.contains(&piece)
            || owned.contains(&piece)
        {
            continue;
        }
        owned.push(piece);
    }
    owned
}

/// Remove appearance layers contributed by the previous original outfit or a kind-1 carried item.
/// A model component replaced by that outfit falls back to the selected model's own native state
/// unless the player has since chosen another state. Removable hats/jewellery are deliberately
/// not restored: an outfit that omits them must be able to take them off.
fn restore_previous_outfit_appearance(
    current: &mut Pieces,
    previous_owned: &[(u32, u32)],
    model_baseline: &[(u32, u32)],
    restore_absent: bool,
) {
    for &piece in previous_owned {
        if !current.contains(&piece) {
            if !restore_absent {
                continue;
            }
        } else {
            current.retain(|candidate| *candidate != piece);
        }
        if current.iter().any(|candidate| candidate.0 == piece.0) {
            continue;
        }
        if let Some(&baseline) = model_baseline.iter().find(|candidate| {
            candidate.0 == piece.0
                && !is_guest_garment(candidate.0)
                && !is_removable_model_accessory(candidate.0)
        }) {
            if !current.contains(&baseline) {
                current.push(baseline);
            }
        }
    }
}

/// Apply a complete original/Lucia outfit to the current model without carrying any Lucia body
/// identity into it. Hair, brows, lashes, make-up, tattoos and accessories from the outfit replace
/// their corresponding current-model categories; unrelated accessories stay. The selected
/// model's head, eyes, teeth, skin and body live in `base` and are never passed here.
///
/// Replacing by category is deliberate: merely appending Lucia's appearance layers left both
/// hairstyles/make-up sets active and grew the composed layer list on every retry. Exact
/// component replacement plus a final de-duplication makes repeated application idempotent.
fn merge_lucia_clothes_appearance(
    current_model_appearance: &[(u32, u32)],
    requested_lucia_appearance: &[(u32, u32)],
) -> Pieces {
    let requested: Pieces = requested_lucia_appearance
        .iter()
        .copied()
        .filter(|(component, _)| !is_lucia_body_identity(*component))
        .collect();
    if requested.is_empty() {
        return current_model_appearance.to_vec();
    }
    let replaces_hair = requested
        .iter()
        .any(|(component, _)| is_guest_hair_style(*component));
    let replaces_brows = requested
        .iter()
        .any(|(component, _)| is_guest_brows(*component));
    let replaces_lashes = requested
        .iter()
        .any(|(component, _)| is_guest_lashes(*component));
    let replaces_hair_accessories = requested
        .iter()
        .any(|(component, _)| is_guest_hair_accessory(*component));
    let replaces_makeup = requested
        .iter()
        .any(|(component, _)| zrox::is_makeup(*component));
    let replaces_tattoos = requested
        .iter()
        .any(|(component, _)| zrox::is_tattoo(*component));
    // The incoming game outfit is authoritative for removable headwear. If a model's native hat
    // or glasses are absent from it, the player removed them; retaining the old baseline made them
    // impossible to take off. A clothing-only record with no appearance data keeps the existing
    // baseline so story records cannot erase a selected model's presentation.
    let replaces_accessories = !requested.is_empty();

    let mut combined: Pieces = current_model_appearance
        .iter()
        .copied()
        .filter(|(component, _)| {
            !(replaces_hair && is_guest_hair_style(*component))
                && !(replaces_brows && is_guest_brows(*component))
                && !(replaces_lashes && is_guest_lashes(*component))
                && !((replaces_hair || replaces_hair_accessories)
                    && is_guest_hair_accessory(*component))
                && !(replaces_makeup && zrox::is_makeup(*component))
                && !(replaces_tattoos && zrox::is_tattoo(*component))
                && !(replaces_accessories && is_guest_headwear(*component))
                && !requested.iter().any(|(requested_component, _)| {
                    // A source record chooses the new state for an exact appearance component.
                    requested_component == component
                })
        })
        .collect();
    for piece in requested {
        if !combined.contains(&piece) {
            combined.push(piece);
        }
    }
    combined
}

fn is_known_model_body(component: u32) -> bool {
    is_lucia_body_identity(component)
        || MANDY_CORE_IDENTITY.contains(&component)
        || SPECIAL_MODEL_BODY
            .iter()
            .any(|(_, body)| body.contains(&component))
        || photos::is_catalogue_body(component)
}

/// The free-appearance baseline remembered after the game applies an outfit. Keep every
/// non-body, non-garment layer (including model-specific hair, make-up, glasses and other
/// accessories), while rejecting body layers belonging to any previously selected model.
fn player_appearance_baseline(pieces: &[(u32, u32)], selected_model: &str) -> Pieces {
    let (_, mut appearance, _) = split_guest_layers_for_character(pieces, selected_model);
    appearance.retain(|(component, _)| !is_known_model_body(*component));
    appearance
}

fn wants_slot(part: ClothingPart, slot: clothing::Slot) -> bool {
    match part {
        ClothingPart::Whole => true,
        ClothingPart::Top => matches!(slot, clothing::Slot::Top | clothing::Slot::Outer),
        ClothingPart::Bottom => slot == clothing::Slot::Bottom,
        ClothingPart::Feet => slot == clothing::Slot::Feet,
        ClothingPart::Socks => slot == clothing::Slot::Socks,
        ClothingPart::Full => slot == clothing::Slot::Full,
    }
}

/// The detailed tables describe the slot of most garments used by the catalogue. Z-ROX also
/// contains garments that SixNG did not export as a standalone part (mostly inherited/shared
/// wardrobe pieces). They are valid clothing for a whole-outfit replacement, but there is no
/// reliable way to place an unclassified one into a single-slot edit.
///
/// These two genuine outfit layers are absent from both decoded tables but appear in every live
/// Lucia wardrobe burst (`0x283dec85` was the missing final layer in the 2026-12-17 19:50 run).
/// Leaving them unclassified moved them into the model's beauty baseline, where the next request
/// filtered them out as already-present presentation and made a completed Apply fall back to the
/// incomplete base look.
const EXTRA_ORIGINAL_OUTFIT_LAYERS: [u32; 2] = [0x283d_ec85, 0xedbb_4cec];

fn is_guest_garment(component: u32) -> bool {
    clothing::slot(component).is_some()
        || zrox::is_clothing(component)
        || EXTRA_ORIGINAL_OUTFIT_LAYERS.contains(&component)
}

fn clothing_part(pieces: &[(u32, u32)], part: ClothingPart) -> Pieces {
    pieces
        .iter()
        .filter(|(component, _)| {
            if part == ClothingPart::Whole {
                is_guest_garment(*component)
            } else {
                clothing::slot(*component).is_some_and(|slot| wants_slot(part, slot))
            }
        })
        .copied()
        .collect()
}

fn combine_guest_clothing(
    current: &[(u32, u32)],
    source: &[(u32, u32)],
    part: ClothingPart,
) -> Pieces {
    let selected_source: Pieces = source
        .iter()
        .filter(|(component, _)| {
            if part == ClothingPart::Whole {
                is_guest_garment(*component)
            } else {
                clothing::slot(*component).is_some_and(|slot| wants_slot(part, slot))
            }
        })
        .copied()
        .collect();
    if part == ClothingPart::Whole {
        return selected_source;
    }
    let mut combined: Pieces = current
        .iter()
        .filter(|(component, _)| {
            is_guest_garment(*component)
                && clothing::slot(*component).is_none_or(|slot| !wants_slot(part, slot))
        })
        .copied()
        .collect();
    combined.extend(selected_source);
    combined
}

/// The visible body regions a source outfit promises. The native composer may drop a garment
/// while its texture/mesh files are still streaming; comparing these broad regions catches a
/// visibly incomplete outfit without treating deliberately hidden stockings as an error.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct GarmentCoverage {
    upper: bool,
    lower: bool,
    feet: bool,
}

impl GarmentCoverage {
    fn of(pieces: &[(u32, u32)]) -> Self {
        let mut found = Self::default();
        for &(component, _) in pieces {
            match clothing::slot(component) {
                Some(clothing::Slot::Full) => {
                    found.upper = true;
                    found.lower = true;
                }
                Some(clothing::Slot::Top | clothing::Slot::Outer) => found.upper = true,
                Some(clothing::Slot::Bottom) => found.lower = true,
                Some(clothing::Slot::Feet) => found.feet = true,
                Some(clothing::Slot::Socks) | None => {}
            }
        }
        found
    }

    fn is_complete(self) -> bool {
        !self.upper && !self.lower && !self.feet
    }

    fn names(self) -> String {
        let mut names = Vec::new();
        if self.upper {
            names.push("上身");
        }
        if self.lower {
            names.push("下装");
        }
        if self.feet {
            names.push("鞋子");
        }
        names.join("、")
    }
}

fn missing_guest_coverage(source: &[(u32, u32)], produced: &[(u32, u32)]) -> GarmentCoverage {
    let source_components = GarmentCoverage::of(source);
    let produced_components = produced.iter().map(|piece| piece.0).collect::<Vec<_>>();
    let any_in = |wanted: fn(clothing::Slot) -> bool| {
        source.iter().any(|(component, _)| {
            clothing::slot(*component).is_some_and(wanted)
                && produced_components.contains(component)
        })
    };
    GarmentCoverage {
        upper: source_components.upper
            && !any_in(|slot| {
                matches!(
                    slot,
                    clothing::Slot::Top | clothing::Slot::Outer | clothing::Slot::Full
                )
            }),
        lower: source_components.lower
            && !any_in(|slot| matches!(slot, clothing::Slot::Bottom | clothing::Slot::Full)),
        feet: source_components.feet && !any_in(|slot| slot == clothing::Slot::Feet),
    }
}

fn restore_bare_details(mut pieces: Pieces) -> Pieces {
    for &(component, wardrobe) in &MANDY_BARE_DETAILS {
        if let Some(piece) = pieces.iter_mut().find(|piece| piece.0 == component) {
            *piece = (component, wardrobe);
        } else {
            pieces.push((component, wardrobe));
        }
    }
    pieces
}

struct GuestPending {
    outfit: &'static roster::GuestOutfit,
    part: ClothingPart,
    due: std::time::Instant,
    left: u8,
}

struct OriginalClothesPending {
    id: u32,
    filed: u32,
    pieces: Pieces,
    rebuilt: bool,
    due: std::time::Instant,
    left: u8,
    generation: u64,
}

/// One composed Lucia-clothes look, identified by its stable 12-byte look data as well as the
/// runtime pointer that keeps that data alive. The game copies a look to a fresh address before
/// calling the outfit wrapper again, so pointer-only matching misses its own callback and forces
/// the expensive composer/read path a second time.
struct MadeLook {
    look: usize,
    id: u32,
    filed: u32,
    generation: u64,
}

/// The pieces of the looks read this session, by look id and filed hash. Emptied when a
/// session starts.
static PIECES_SEEN: Mutex<Vec<((u32, u32), Option<Pieces>)>> = Mutex::new(Vec::new());
/// Bound the very large per-piece diagnostic lines during long wardrobe sessions. Parsing and
/// caching continue for every look; only log verbosity is capped.
static LOOK_DETAIL_LOGS: AtomicUsize = AtomicUsize::new(0);
/// The game's outfits the guard has replaced this session (id, filed), each said once.
static GUARDED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// Set while our own code runs on the game's thread in the every-frame hook.
static IN_TICK: AtomicBool = AtomicBool::new(false);
static TICKS: AtomicU64 = AtomicU64::new(0);
static FIRST_WORLD_FRAME_PENDING: AtomicBool = AtomicBool::new(true);
/// The complete model currently shown beside the player for confirmation. The preview uses the
/// VISE script thread for model loading and ped creation. This keeps all game routines out of the
/// overlay/every-frame hook context that crashed the title when the internal implementation entry
/// points were called directly.
static PREVIEW_ID: Mutex<Option<&'static str>> = Mutex::new(None);
static PREVIEW_CONFIRMABLE: AtomicBool = AtomicBool::new(false);
static PREVIEW_COMMAND_SEQ: AtomicU64 = AtomicU64::new(1);
static PREVIEW_COMMAND_LOCK: Mutex<()> = Mutex::new(());
static PREVIEW_SESSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// How it stands with the character a lead is to wear, for the menu.
pub const NOT_YET: usize = 0;
pub const READY: usize = 1;
pub const NO_LOOKS: usize = 2;
pub const NOT_FOUND: usize = 3;

/// Values taken from a playable lead's model record and temporarily installed in the record of
/// the character whose complete model is being used. Every original value is kept so ordinary
/// story peds of that character are restored exactly when the borrowed body is released.
struct BodyLend {
    record: usize,
    original: Vec<(usize, u32)>,
}

static BODY_LENT: Mutex<[Option<BodyLend>; settings::LEADS]> = Mutex::new([None, None]);
/// The complete-model switch is deliberately deferred until a new game session. This prevents
/// the selected character's record from being restored while the previous complete-body ped is
/// still alive in the current world (which caused an immediate crash on Mandy -> Vicki).
static BODY_SWITCH_WAIT_SAID: [AtomicBool; settings::LEADS] =
    [AtomicBool::new(false), AtomicBool::new(false)];

fn body_record_can_change(previous_record: Option<usize>, target_record: usize) -> bool {
    match previous_record {
        None => true,
        Some(record) => record == target_record,
    }
}

/// Base-game pedestrian and dancer records are not the same record layout as the custom/story
/// heads the full test-28 word set was verified on. They keep Lucia's playable model/head identity
/// pair and fighting style, but leave prototype/stat, face tint, blend and anatomy words native.
fn body_lend_offsets(character: &str) -> Vec<usize> {
    if photos::slot(character).is_some() {
        BODY_LEND_PEDESTRIAN.to_vec()
    } else {
        let mut offsets = Vec::with_capacity(BODY_LEND_DEFAULT.len() + 2);
        offsets.push(RECORD_IDENTITY);
        offsets.push(RECORD_BRAWL);
        for offset in BODY_LEND_DEFAULT {
            if !offsets.contains(&offset) {
                offsets.push(offset);
            }
        }
        offsets
    }
}

/// A new session may retire the previous complete model's borrowed record. The replacement is
/// installed later by `build_entered`; doing both inside a live-world ped switch is unsafe.
fn settle_body_lend_for_session(lead: &Lead) {
    let key = settings::character(lead.index).key;
    let target = if settings::body_theirs(lead.index)
        && (lead.index != 0 || settings::custom_model().is_none())
        && !settings::restore()
        && key != 0
        && !settings::LEAD_KEYS.contains(&key)
    {
        lookup(key).map(|model| model.record)
    } else {
        None
    };
    let superseded = BODY_LENT
        .lock()
        .ok()
        .and_then(|lent| lent[lead.index].as_ref().map(|current| current.record))
        .is_some_and(|record| Some(record) != target);
    if superseded {
        body_give_back(Some(lead.index), false);
    }
}

/// One of the two leads, and what is known of the character they wear.
pub struct Lead {
    index: usize,
    name: &'static str,
    key: u64,
    /// The lead's own model: its record and number, and its own default look (16 bytes of
    /// ours); 0 until the game's model map has it.
    record: AtomicUsize,
    number: AtomicUsize,
    own_look: AtomicUsize,
    /// The 16 bytes of ours that hold the other character's look, handed to the game.
    look: AtomicUsize,
    /// A private copy of the selected complete model's own look. The game may reuse or rewrite
    /// the bytes behind `look` while loading a session; a complete-model build must still have a
    /// stable, model-matched fallback instead of carrying the previous model's body layers.
    body_look: AtomicUsize,
    /// The character those bytes are of (its model key; 0: none taken yet), the hash its looks
    /// are filed under, how many looks it has, and how it stands ([`READY`], ...).
    other: AtomicU64,
    photo_kind: AtomicUsize,
    /// That character's own model (number and record), for "swap places": peds of it are
    /// dressed as the lead. `NO_MODEL` and 0 while no character is taken.
    other_number: AtomicUsize,
    other_record: AtomicUsize,
    /// Cleared when a session starts: the lead's own look's files are then asked for again
    /// for the character's model.
    stand_in_asked: AtomicBool,
    /// Cleared when a session starts: "body: theirs" then asks for the look's files again.
    body_asked: AtomicBool,
    filed: AtomicUsize,
    looks: AtomicUsize,
    status: AtomicUsize,
    busy: AtomicBool,
    /// Cleared when a session starts: the look's files are then asked for again.
    loaded: AtomicBool,
    /// The pieces of the look the lead wears now (the other character's body and clothes), for
    /// the guard against outfits with no body. Empty: not known.
    wearing_pieces: Mutex<Pieces>,
    /// Complete selected model look recorded when that model was taken/built. Player clothing
    /// merges use this stable native order instead of re-sorting identity ahead of appearance.
    model_order: Mutex<Pieces>,
    /// The base skin (see [`BASE_SKIN_OFF`]): the composer's state the look lives in (0: none
    /// yet), the 16 bytes of ours that hold the character's last look (its files are the base
    /// skin's), whether the base skin is what the lead wears now, whether it has been made in
    /// this session, whether the state is of a session before, and whether the player is still
    /// to be dressed in it.
    skin_state: AtomicUsize,
    skin_files: AtomicUsize,
    skin_worn: AtomicBool,
    skin_made: AtomicBool,
    skin_stale: AtomicBool,
    skin_retry: AtomicUsize,
    /// What the every-frame hook last acted on: the character's key, the look, whether off,
    /// whether one of Mandy's native presets is isolated from the user's outfit, and the selected
    /// custom-model slot (if any). Keeping the custom slot in the signature makes INI edits and
    /// slot changes observable to the same model-state transition path.
    seen: Mutex<Option<(u64, usize, bool, (u8, usize), Option<usize>)>>,
    /// "Lucia's clothes" (Mandy Love): an outfit of Lucia's own (her body in it) put on the
    /// worn character as the character's body with that outfit's clothes. The composer's state
    /// the made look lives in (0: none yet), the 16 bytes of ours that hold it, the outfit it
    /// was made from (id, filed), whether the state is of a session before, a guard against
    /// two at once, and the outfits already said in the log.
    /// Composer state handles and the runtime look each state produced. At the cap a state that
    /// is not currently worn is clear/released together with its cache entries, so browsing can
    /// continue past 64 outfits without exhausting the game composer for the session.
    merge_states: Mutex<Vec<(u32, usize)>>,
    /// Monotonic model-selection generation. Delayed outfit hooks and retries from an older
    /// selection must not overwrite the model the user has currently chosen.
    model_generation: AtomicU64,
    /// Every Lucia's-clothes look made this session, with both its source key and stable output
    /// identity. Only the current model generation may pass through as an already-made look.
    merge_made: Mutex<Vec<MadeLook>>,
    /// Made looks by the exact composer input, so different wardrobe ids with the same clothes
    /// do not rebuild the character. Emptied with `merge_made`.
    merge_by_pieces: Mutex<Vec<(u64, usize)>>,
    /// Complete fixed/custom model appearances already composed this world session. Repeated
    /// panel clicks can restore the result and its layer state without touching streaming/model
    /// request files or the game composer again.
    live_models: Mutex<Vec<LiveModelComposition>>,
    /// Recent native game outfits for the current model. Shop previews often send a hidden base
    /// outfit as kind 3; comparing it with earlier snapshots identifies the single slot actually
    /// changed by the purchase without replacing the outfit the player can see.
    game_outfit_history: Mutex<Vec<MutableOutfitSnapshot>>,
    /// Native wardrobe requests arrive in short multi-stage bursts. Keep only the last one until it
    /// settles, then project its real garment delta over the outfit already visible in the world.
    wardrobe_pending: Mutex<Option<WardrobePending>>,
    wardrobe_raw_state: Mutex<WardrobeRawState>,
    /// Set after the mod panel changes the visible outfit. The next native request is the stale
    /// game-save/wardrobe record emitted on entering the wardrobe, not a new player selection.
    wardrobe_sync_needed: AtomicBool,
    /// Composer inputs that made no look: signature and when it failed.
    merge_failed: Mutex<Vec<(u64, std::time::Instant)>>,
    /// The Lucia's-clothes look the lead was last dressed in: given to the copies the game builds
    /// of her (cutscenes), which it builds from her first outfit of the session (seen 2026-12-08:
    /// her black top in the prison cutscene, where she wears the orange jumpsuit).
    merge_current: AtomicUsize,
    /// Set while the session's first ped is built: no Lucia's-clothes look then. Built in one, the
    /// game took another path in the prison (seen 2026-12-08: her tank top after the mugshot, not
    /// the orange jumpsuit she keeps when built in the character's own look).
    merge_hold: AtomicBool,
    /// A Lucia's-clothes look put on again a moment later, its files loaded by then (seen
    /// 2026-12-08: the diner's grey hoodie, eaba8bc0:a03cdd16, showed as the prison's orange top,
    /// eaba8bc0:9ed83011, which the look made in its place no longer held): look, when, times left.
    merge_redo: Mutex<Option<(usize, std::time::Instant, u8, u64)>>,
    /// Newly composed local-player look whose one controlled delayed re-application has already
    /// been requested in the current model generation. The game's asynchronous echo of that look
    /// must not arm the same retry again and recreate the old self-sustaining dress loop.
    local_reapply_mark: Mutex<Option<(usize, u64, u64)>>,
    /// An original Lucia outfit captured from the game's dress request. The piece list is copied
    /// immediately; retrying therefore does not depend on a transient outfit pointer or a nearby
    /// source NPC. Cleared on every model/session reset and by a newer game outfit request.
    original_clothes_redo: Mutex<Option<OriginalClothesPending>>,
    /// A guest look whose source files were requested but are not resident yet. Retried on the
    /// game thread without requiring the source character to appear in the world.
    guest_redo: Mutex<Option<GuestPending>>,
    /// Last dynamic source model/look request so the 16 ms retry loop does not republish the same
    /// streaming command every frame while the game is still loading it.
    guest_source_requested: Mutex<Option<(u64, u32, std::time::Instant)>>,
    /// Source look whose mesh/texture files were already requested in this world session.
    guest_source_files_requested: Mutex<Option<(u64, u32, u32, std::time::Instant)>>,
    /// Panel prefetch work already sent in this world session. Bounded by the 309 wardrobe
    /// slots and ten protagonist cards, and cleared on a new session. The timestamp prevents a
    /// failed early prefetch from hammering the single-slot bridge every frame.
    prefetch_slots: Mutex<Vec<(usize, std::time::Instant)>>,
    prefetch_models: Mutex<Vec<(String, std::time::Instant)>>,
    prefetch_cursor: AtomicUsize,
    prefetch_next_at: Mutex<Option<std::time::Instant>>,
    /// Last exact native clothing match: (selected model key, garment-only pieces, stable look
    /// bytes). Reusing a native look keeps the game's outfit record, token and archive metadata
    /// intact; the composer is only needed when no native look has the same garment set.
    native_clothing_match: Mutex<Option<(u64, Pieces, usize)>>,
    /// "Naked" switched on with its key, and the look made for it this session.
    naked: AtomicBool,
    naked_look: AtomicUsize,
    /// Frames left to ask the game again for the naked look it refused (its files not loaded yet).
    naked_retry: AtomicUsize,
    /// The final look last applied to the local player's ped. Unlike `merge_current`, this
    /// follows every kind of outfit the player can wear and is frozen while "Naked" is on.
    naked_back: Mutex<Option<usize>>,
    /// The user's own wardrobe/shop outfit captured immediately before a Mandy native preset is
    /// put on. It is separate from `naked_back`, so using `=` inside a Mandy preset cannot
    /// overwrite the outfit F8 is meant to restore.
    user_back: Mutex<Option<usize>>,
    /// Frames left to ask the game again for the user outfit it first refused (its files were
    /// still loading).
    preset_retry: AtomicUsize,
    /// A native outfit picked in the panel is a one-shot action: after it has been put on, release
    /// the fixed-preset lock so the game's own wardrobe can change clothes again.
    preset_once: AtomicBool,
    preset_once_retry: AtomicUsize,
    /// A mod-side wardrobe preset rebuilt by the game's composer this session, and the slot it
    /// belongs to (slot + 1; 0 means none). The game's runtime look address is never persisted.
    wardrobe_look: AtomicUsize,
    wardrobe_look_slot: AtomicUsize,
    /// When to try an unloaded or initially refused wardrobe preset again. Wall-clock time is
    /// used because the modal foreground window can reduce the game's frame rate for a moment.
    wardrobe_retry_due: Mutex<Option<std::time::Instant>>,
    /// The character's body, head and hair the last Lucia's-clothes look was put together on.
    merge_base: Mutex<Pieces>,
    /// The player's own appearance baseline (hair, make-up, accessories) captured before a preset
    /// replaces garments. Keeping this separate stops source hair and make-up from accumulating
    /// on every selection while still allowing a non-Mandy model to keep its own beauty.
    merge_appearance: Mutex<Pieces>,
    /// The selected model's own appearance before any original Lucia outfit or kind-1 carried
    /// item is layered over it.
    model_appearance: Mutex<Pieces>,
    /// Appearance layers owned by the last authoritative original outfit or kind-1 item. These
    /// are replaced when that outfit changes; keeping them indefinitely made old shirts, outer
    /// layers and backpack straps stick to every later outfit.
    game_outfit_appearance: Mutex<Pieces>,
    merge_appearance_ready: AtomicBool,
    /// Native body/appearance of the complete model that the game actually built for this world
    /// session. Live model switches keep the same ped record, so incoming original outfits still
    /// contain this presentation even after the selected appearance changes.
    session_model_presentation: Mutex<Pieces>,
    merge_stale: AtomicBool,
    merge_busy: AtomicBool,
    /// Set only around the mod's own direct game dress call. The synchronous outfit hook fires
    /// before that call returns; treating it as a fresh game request used to queue the same look
    /// again every retry window, producing a permanent default/outfit flicker loop.
    applying_look: AtomicBool,
    merge_said: Mutex<Vec<(u32, u32)>>,
    /// One automatic skin-safety repair per game session after the old body selector left a
    /// source character's upper/lower drawables in Mandy's composed look.
    body_repair_done: AtomicBool,
    /// A complete appearance was applied live to the current player skeleton. Until the next
    /// world session, `wearing()` must not replace that composed look with an ordinary model look.
    live_model_applied: AtomicBool,
    /// Consecutive failed live-model attempts for the current explicit selection.
    live_model_retries: AtomicUsize,
    /// While the first automatic outfit of a new session is held for the freshly built model.
    /// `Some(deadline)` also marks the one fresh rebuild that replaces the old 78 ms race.
    startup_settle_due: Mutex<Option<std::time::Instant>>,
    /// Only the first matching build in a session may extend the settle delay. Cutscene/player
    /// rebuilds later in the same session must not postpone the player's chosen outfit.
    startup_build_seen: AtomicBool,
}

impl Lead {
    const fn new(index: usize, name: &'static str, key: u64) -> Lead {
        Lead {
            index,
            name,
            key,
            record: AtomicUsize::new(0),
            number: AtomicUsize::new(NO_MODEL as usize),
            own_look: AtomicUsize::new(0),
            look: AtomicUsize::new(0),
            body_look: AtomicUsize::new(0),
            other: AtomicU64::new(0),
            photo_kind: AtomicUsize::new(0),
            other_number: AtomicUsize::new(NO_MODEL as usize),
            other_record: AtomicUsize::new(0),
            stand_in_asked: AtomicBool::new(false),
            body_asked: AtomicBool::new(false),
            filed: AtomicUsize::new(0),
            looks: AtomicUsize::new(0),
            status: AtomicUsize::new(NOT_YET),
            busy: AtomicBool::new(false),
            loaded: AtomicBool::new(true),
            wearing_pieces: Mutex::new(Vec::new()),
            model_order: Mutex::new(Vec::new()),
            skin_state: AtomicUsize::new(0),
            skin_files: AtomicUsize::new(0),
            skin_worn: AtomicBool::new(false),
            skin_made: AtomicBool::new(false),
            skin_stale: AtomicBool::new(false),
            skin_retry: AtomicUsize::new(0),
            seen: Mutex::new(None),
            merge_states: Mutex::new(Vec::new()),
            model_generation: AtomicU64::new(1),
            merge_made: Mutex::new(Vec::new()),
            merge_by_pieces: Mutex::new(Vec::new()),
            live_models: Mutex::new(Vec::new()),
            game_outfit_history: Mutex::new(Vec::new()),
            wardrobe_pending: Mutex::new(None),
            wardrobe_raw_state: Mutex::new(WardrobeRawState {
                entry: None,
                previous: None,
            }),
            wardrobe_sync_needed: AtomicBool::new(false),
            merge_failed: Mutex::new(Vec::new()),
            merge_current: AtomicUsize::new(0),
            merge_hold: AtomicBool::new(false),
            merge_redo: Mutex::new(None),
            local_reapply_mark: Mutex::new(None),
            original_clothes_redo: Mutex::new(None),
            guest_redo: Mutex::new(None),
            guest_source_requested: Mutex::new(None),
            guest_source_files_requested: Mutex::new(None),
            prefetch_slots: Mutex::new(Vec::new()),
            prefetch_models: Mutex::new(Vec::new()),
            prefetch_cursor: AtomicUsize::new(0),
            prefetch_next_at: Mutex::new(None),
            native_clothing_match: Mutex::new(None),
            naked: AtomicBool::new(false),
            naked_look: AtomicUsize::new(0),
            naked_retry: AtomicUsize::new(0),
            naked_back: Mutex::new(None),
            user_back: Mutex::new(None),
            preset_retry: AtomicUsize::new(0),
            preset_once: AtomicBool::new(false),
            preset_once_retry: AtomicUsize::new(0),
            wardrobe_look: AtomicUsize::new(0),
            wardrobe_look_slot: AtomicUsize::new(0),
            wardrobe_retry_due: Mutex::new(None),
            merge_base: Mutex::new(Vec::new()),
            merge_appearance: Mutex::new(Vec::new()),
            model_appearance: Mutex::new(Vec::new()),
            game_outfit_appearance: Mutex::new(Vec::new()),
            merge_appearance_ready: AtomicBool::new(false),
            session_model_presentation: Mutex::new(Vec::new()),
            merge_stale: AtomicBool::new(false),
            merge_busy: AtomicBool::new(false),
            applying_look: AtomicBool::new(false),
            merge_said: Mutex::new(Vec::new()),
            body_repair_done: AtomicBool::new(false),
            live_model_applied: AtomicBool::new(false),
            live_model_retries: AtomicUsize::new(0),
            startup_settle_due: Mutex::new(None),
            startup_build_seen: AtomicBool::new(false),
        }
    }
}

static LEADS: [Lead; settings::LEADS] = [
    Lead::new(0, "Lucia", LUCIA_KEY),
    Lead::new(1, "Jason", JASON_KEY),
];

fn restore_body_lend(lend: &BodyLend) -> bool {
    let mut done = true;
    for (offset, value) in lend.original.iter().rev() {
        done &= mem::write_u32(lend.record + *offset, *value);
    }
    done
}

/// Installs the lead's playable identity and prototype data in the selected character's model
/// record while its skeleton and body are used. The write happens immediately before BUILD_PED,
/// from the game thread, so the constructor sees the lead's systems rather than the selected
/// character's NPC defaults. Re-entering this function on another load first restores that
/// character's own values.
fn body_lend(lead: &Lead) -> bool {
    let own = lead.record.load(Relaxed);
    let other = lead.other_record.load(Relaxed);
    if own < 0x1_0000 || other < 0x1_0000 || own == other {
        return false;
    }
    let Ok(mut lent) = BODY_LENT.lock() else {
        return false;
    };
    if lent[lead.index]
        .as_ref()
        .is_some_and(|previous| !body_record_can_change(Some(previous.record), other))
    {
        let first_wait = BODY_SWITCH_WAIT_SAID[lead.index].swap(true, Relaxed);
        if !first_wait {
            say(format_args!(
                "{} body: theirs: complete-model switch postponed; restore the previous character record before the next world session",
                lead.name
            ));
            crate::overlay::set_status(
                "完整模型不能在当前世界中热切换；设置已保存，请返回主菜单并读取最近存档后生效",
            );
        }
        return false;
    }
    if let Some(previous) = lent[lead.index].take() {
        if !restore_body_lend(&previous) {
            say(format_args!(
                "{} body: theirs: refused: the previous character record borrow could not be restored",
                lead.name
            ));
            lent[lead.index] = Some(previous);
            return false;
        }
    }

    let Some(own_identity) = mem::u32(own + RECORD_IDENTITY) else {
        return false;
    };
    if own_identity != LEAD_IDENTITY[lead.index] {
        say(format_args!(
            "{} body: theirs: refused: the lead record contains {own_identity:08x} at +{RECORD_IDENTITY:#x}, expected {:08x} (different game build?)",
            lead.name, LEAD_IDENTITY[lead.index]
        ));
        return false;
    }

    let character = settings::character(lead.index);
    let offsets = body_lend_offsets(character.id);

    let mut original = Vec::with_capacity(offsets.len());
    for &offset in &offsets {
        let Some(value) = mem::u32(other + offset) else {
            say(format_args!(
                "{} body: theirs: refused before writing: character record +{offset:#x} could not be read",
                lead.name
            ));
            return false;
        };
        original.push((offset, value));
    }

    let mut written = Vec::with_capacity(offsets.len());
    for (index, &offset) in offsets.iter().enumerate() {
        let Some(value) = mem::u32(own + offset) else {
            for (undo_offset, undo_value) in written.iter().rev() {
                let _ = mem::write_u32(other + *undo_offset, *undo_value);
            }
            say(format_args!(
                "{} body: theirs: refused and rolled back: Lucia record +{offset:#x} could not be read",
                lead.name
            ));
            return false;
        };
        if !mem::write_u32(other + offset, value) {
            for (undo_offset, undo_value) in written.iter().rev() {
                let _ = mem::write_u32(other + *undo_offset, *undo_value);
            }
            say(format_args!(
                "{} body: theirs: refused and rolled back: character record +{offset:#x} could not be written",
                lead.name
            ));
            return false;
        }
        written.push((offset, original[index].1));
    }

    let identity = mem::u32(other + RECORD_IDENTITY).unwrap_or(0);
    let brawl = mem::u32(other + RECORD_BRAWL).unwrap_or(0);
    let stats = mem::u32(other + 0x1c0).unwrap_or(0);
    say(format_args!(
        "{} body: theirs: complete {} model: identity {identity:08x}, brawl {brawl:08x}, prototype data {stats:08x}, {} record words kept for exact restoration ({})",
        lead.name,
        character.name,
        original.len(),
        if original.len() == BODY_LEND_PEDESTRIAN.len() {
            "native NPC face/body identity kept; brawl style only"
        } else {
            "full story-head lend"
        }
    ));
    lent[lead.index] = Some(BodyLend {
        record: other,
        original,
    });
    BODY_SWITCH_WAIT_SAID[lead.index].store(false, Relaxed);
    true
}

/// Restores the selected character's own record after the borrowed body is no longer in use.
/// `lead = None` restores every lead; `only_where_released` is used by the background worker so
/// an active complete-body session is never disturbed.
pub fn body_give_back(lead: Option<usize>, only_where_released: bool) {
    let Ok(mut lent) = BODY_LENT.lock() else {
        return;
    };
    for (index, slot) in lent.iter_mut().enumerate() {
        if lead.is_some_and(|wanted| wanted != index) {
            continue;
        }
        if slot.is_none() {
            continue;
        }
        if only_where_released {
            // This runs on the mod's worker thread. Never call `wearing()` here: when the
            // character look has not been cached yet it invokes the game's model/look routines,
            // which are only legal on the game thread. The fields below mirror the cached part
            // of `wearing()` using atomics only.
            let lead = &LEADS[index];
            let key = settings::character(index).key;
            let active = key != 0
                && !settings::restore()
                && lead.other.load(Relaxed) == key
                && lead.status.load(Relaxed) == READY
                && lead.body_theirs();
            if active {
                continue;
            }
        }
        if let Some(current) = slot.take() {
            let done = restore_body_lend(&current);
            let count = current.original.len();
            if !done {
                // A transient failed write must not discard the only copy of Mandy's originals.
                // The worker retries on its next scan until the record is whole again.
                *slot = Some(current);
            }
            say(format_args!(
                "{} body: system lend released; {} original Mandy record words restored{}",
                LEADS[index].name,
                count,
                if done {
                    ""
                } else {
                    " (some writes failed; retained for retry)"
                }
            ));
        }
    }
}

pub fn naked_on() -> bool {
    LEADS[0].naked.load(Relaxed)
}

/// How many looks the mod adds to those of the character a lead is to wear: Vicki's base skin.
pub fn extra_looks(lead: usize) -> usize {
    usize::from(settings::character(lead).key == VICKI_KEY)
}

fn at(rva: usize) -> usize {
    BASE.load(Relaxed) + rva
}

#[derive(Clone, Copy)]
struct Model {
    number: u32,
    record: usize,
}

fn record_of(number: u32) -> Option<usize> {
    if number == NO_MODEL {
        return None;
    }
    let in_use = mem::u64(at(IN_USE))? as usize;
    if mem::u8(in_use + (number >> 3) as usize)? >> (number & 7) & 1 == 0 {
        return None;
    }
    let records = mem::u64(at(RECORDS))? as usize;
    let stride = mem::u32(at(STRIDE))? as usize;
    if records == 0 {
        return None;
    }
    let record = mem::u64(records + number as usize * stride)? as usize;
    (record != 0).then_some(record)
}

/// The model of `key`, the way the game's own lookup goes through its map.
fn lookup(key: u64) -> Option<Model> {
    let buckets = u64::from(mem::u32(at(MAP_COUNT))?);
    if key == 0 || buckets == 0 {
        return None;
    }
    let bucket = at(MAP_BUCKETS) + (key % buckets) as usize * BUCKET;
    let entries = (mem::u32(bucket + 4)? as usize).min(1 << 20);
    let (keys, numbers) = (
        mem::u64(bucket + 8)? as usize,
        mem::u64(bucket + 0x18)? as usize,
    );
    let i = (0..entries).find(|&i| mem::u64(keys + i * 8) == Some(key))?;
    let number = mem::u32(numbers + i * 4)? & NO_MODEL;
    Some(Model {
        number,
        record: record_of(number)?,
    })
}

fn model_look_count(other: Model, filed: u32, photo_index: Option<usize>) -> usize {
    let mut count = photo_index.map_or(0, |index| index + 1);
    let mut first = 0u32;
    while photo_index.is_none() && filed != 0 && count < MOST_LOOKS {
        let (look, under) = look_of(other.number, count);
        let id = u32::from_le_bytes([look[0], look[1], look[2], look[3]]);
        if under != filed || (count > 0 && id == first) {
            break;
        }
        if count == 0 {
            first = id;
        }
        count += 1;
    }
    count
}

fn prefetch_look_index(id: &str, count: usize) -> usize {
    photos::by_id(id)
        .map_or(0, |row| row.index)
        .min(count.saturating_sub(1))
}

fn selected_model_key(id: &str) -> Option<u64> {
    photos::by_id(id)
        .map(|row| row.key)
        .or_else(|| roster::ALL.iter().find(|row| row.0 == id).map(|row| row.2))
}

/// Whether game-requested clothes must be composed over a selected complete model. This is true
/// both after a live panel switch and when the model was chosen while loading the world, and for
/// every custom slot even when its fallback fixed character is original Lucia.
fn selected_model_needs_clothes_base(
    lead: usize,
    selected_key: u64,
    custom_model: bool,
    restore: bool,
    live_model_applied: bool,
) -> bool {
    lead == 0 && !restore && (custom_model || selected_key != 0 || live_model_applied)
}

pub(crate) fn source_resident(key: u64) -> bool {
    lookup(key).is_some()
}

pub(crate) fn release_model(key: u64) {
    if key == 0 {
        return;
    }
    if let Err(reason) = publish_preview_command("release", key) {
        say(format_args!(
            "custom model: could not publish resource release for {key:#018x}: {reason}"
        ));
    }
}

/// Ask the Luau streaming worker to request a stable model key once and retain that streaming
/// reference for the rest of the session. This makes non-resident catalogue outfits and saved
/// custom models loadable anywhere instead of depending on the source NPC currently being nearby.
pub(crate) fn request_model(key: u64) {
    if key == 0 {
        return;
    }
    if let Err(reason) = publish_preview_command("load", key) {
        say(format_args!(
            "dynamic model: could not publish load request for {key:#018x}: {reason}"
        ));
    }
}

pub(crate) fn request_model_outfit(key: u64, look: u32) {
    if key == 0 {
        return;
    }
    if let Err(reason) = publish_preview_command_look("load_outfit", key, look) {
        say(format_args!(
            "dynamic outfit: could not publish load request for {key:#018x} look {look}: {reason}"
        ));
    }
}

fn release_dynamic_model_cache() {
    if let Err(reason) = publish_preview_command("reset_cache", 0) {
        say(format_args!(
            "first install: could not publish dynamic-cache release: {reason}"
        ));
    }
}

/// Ask the Luau worker to suspend/resume the game's player controls while the modal panel owns
/// the cursor. The panel is a separate foreground Win32 window, so this is what stops raw mouse
/// movement and left clicks from rotating the camera or firing/interacting in the game.
pub(crate) fn set_panel_input_blocked(blocked: bool) {
    let action = if blocked {
        "block_input"
    } else {
        "unblock_input"
    };
    let mut last_error = None;
    for attempt in 0..3 {
        match publish_preview_command(action, 0) {
            Ok(()) => return,
            Err(reason) => {
                last_error = Some(reason);
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
        }
    }
    if let Some(reason) = last_error {
        say(format_args!(
            "panel input: could not publish {action} after three attempts: {reason}"
        ));
    }
}

pub(crate) fn photo_record(key: u64) -> Option<usize> {
    let record = lookup(key)?.record;
    (mem::u8(record + 0x99)? & 7 == 6).then_some(record)
}

fn exact_photo(row: &photos::Row, model: Model) -> Option<[u8; 16]> {
    if row.index >= MOST_LOOKS
        || mem::u8(model.record + 0x99)? & 7 != 6
        || mem::u32(model.record + RECORD_WARDROBE)? != row.filed
    {
        return None;
    }
    let (look, _) = look_of(model.number, row.index);
    row.matches(&look).then_some(look)
}

pub(crate) fn photo_valid(row: &photos::Row) -> bool {
    lookup(row.key)
        .and_then(|model| exact_photo(row, model))
        .is_some()
}

fn local_player() -> u64 {
    mem::u64(at(LOCAL_PLAYER)).unwrap_or(0)
}

fn preview_session() -> &'static str {
    PREVIEW_SESSION
        .get_or_init(|| {
            let millis = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_millis());
            format!("protagonist-swap-{}-{millis}", std::process::id())
        })
        .as_str()
}

/// Publishes a command through VISE's documented custom-menu file bridge. The Luau companion
/// consumes it inside `vise.on_tick`, where the verified REQUEST_MODEL and VISE::_CREATE_PED
/// wrappers are safe to call. No game implementation address is called by this DLL.
fn publish_preview_command(action: &str, key: u64) -> Result<(), String> {
    publish_preview_command_look(action, key, 0)
}

fn publish_preview_command_look(action: &str, key: u64, look: u32) -> Result<(), String> {
    let root = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("VISE");
    std::fs::create_dir_all(&root).map_err(|error| format!("无法创建 VISE 命令目录：{error}"))?;

    // The panel open/close state and preview actions are published from both the overlay thread
    // and the game thread. Serializing the sequence allocation with the rename guarantees that a
    // stale "panel_open:true" command can never overwrite the close/unblock command.
    let _serialized = PREVIEW_COMMAND_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let seq = PREVIEW_COMMAND_SEQ.fetch_add(1, Relaxed);
    let panel_open = crate::overlay::is_open();
    let collection = roster::source_collection(key);
    let json = format!(
        "{{\"session\":\"{}\",\"seq\":{seq},\"menu_id\":\"mandy_live_preview\",\
         \"item_id\":\"{action}\",\"type\":\"action\",\"value\":true,\
         \"panel_open\":{panel_open},\
         \"model\":\"0x{key:016X}\",\"look\":{look},\"collection\":{collection}}}",
        preview_session()
    );
    let target = root.join("custom_menu_cmd.json");
    let temporary = root.join(format!("custom_menu_cmd.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&temporary, json).map_err(|error| format!("无法写入即时预览命令：{error}"))?;

    // Windows cannot atomically rename over an existing target. Removing the previous command
    // first leaves at most one poll without a command; writing directly leaves a possible partial
    // JSON read. The next preview command is sent on the following click in either failure case.
    if target.exists() {
        let _ = std::fs::remove_file(&target);
    }
    std::fs::rename(&temporary, &target).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("无法发布即时预览命令：{error}")
    })
}

/// Asks the VISE script thread to remove the world preview, if any.
pub fn cancel_preview() {
    PREVIEW_CONFIRMABLE.store(false, Relaxed);
    if let Ok(mut id) = PREVIEW_ID.lock() {
        *id = None;
    }
    if let Err(reason) = publish_preview_command("cancel", 0) {
        say(format_args!(
            "preview: could not publish cancel command: {reason}"
        ));
    }
}

pub fn preview_id() -> Option<&'static str> {
    PREVIEW_ID.lock().ok().and_then(|id| *id)
}

pub fn preview_confirmable() -> bool {
    PREVIEW_CONFIRMABLE.load(Relaxed)
}

pub fn preview_name() -> Option<&'static str> {
    let id = preview_id()?;
    if id == "lucia" {
        return Some("原版露西亚");
    }
    roster::ALL
        .iter()
        .find(|entry| entry.0 == id)
        .map(|entry| entry.1)
        .or_else(|| photos::slot(id).map(|index| photos::SLOTS[index].1))
}

type DefaultLook = unsafe extern "C" fn(*mut u8, u32, u32);
type LoadLook = unsafe extern "C" fn(*mut u8, u32, *const u8, u8);
type OutfitRecordOf = unsafe extern "C" fn(*const u8) -> u64;
type Dress = unsafe extern "C" fn(u64, *const u8, u8, u64, *const u8, *const u8) -> u8;

/// The game's routines this calls, on its own threads, with the arguments its own code gives them.
fn default_look() -> DefaultLook {
    unsafe { std::mem::transmute(at(DEFAULT_LOOK)) }
}
fn load_look() -> LoadLook {
    unsafe { std::mem::transmute(at(LOAD_LOOK)) }
}

/// A model's look of that number, as the game's routine fills it (12 bytes of the 16), and the
/// hash it is filed under.
fn look_of(number: u32, index: usize) -> ([u8; 16], u32) {
    let mut look = [0u8; 16];
    // SAFETY: the game's routine that fills a model's default appearance, 16 bytes of ours.
    unsafe { default_look()(look.as_mut_ptr(), number, index as u32) };
    (
        look,
        u32::from_le_bytes([look[4], look[5], look[6], look[7]]),
    )
}

/// Has the game load a look's files for a model, as its make-the-player routine does.
fn ask_files(number: u32, look: usize) {
    let out: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
    // SAFETY: the game's loader with the arguments its make-the-player routine gives it.
    unsafe { load_look()(out.as_mut_ptr(), number, look as *const u8, 1) };
}

impl Lead {
    fn model_generation_now(&self) -> u64 {
        self.model_generation.load(Relaxed)
    }

    fn merge_made_in_current_generation(&self, look: usize) -> bool {
        if look < 0x1_0000 {
            return false;
        }
        let (Some(id), Some(filed)) = (mem::u32(look), mem::u32(look.saturating_add(4))) else {
            return false;
        };
        let generation = self.model_generation_now();
        let Ok(made) = self.merge_made.lock() else {
            return false;
        };
        made.iter()
            .any(|saved| saved.generation == generation && saved.id == id && saved.filed == filed)
    }

    fn remember_made_look(&self, _key: (u32, u32, u64), look: usize) {
        if look < 0x1_0000 {
            return;
        }
        let (Some(id), Some(filed)) = (mem::u32(look), mem::u32(look.saturating_add(4))) else {
            return;
        };
        let generation = self.model_generation_now();
        if let Ok(mut made) = self.merge_made.lock() {
            if !made
                .iter()
                .any(|saved| saved.look == look && saved.generation == generation)
                && made.len() < MAX_MERGE_CACHE
            {
                made.push(MadeLook {
                    look,
                    id,
                    filed,
                    generation,
                });
            }
        }
    }

    /// Arm one short, generation-tagged re-application for a freshly composed local-player look.
    /// The game echoes a replaced outfit asynchronously; without this mark that echo would enqueue
    /// another retry after the first one succeeds, reproducing the old appearance flashing loop.
    /// Returns false while another transition is already queued so this cannot replace a newer one.
    fn queue_local_reapply_once(
        &self,
        look: usize,
        generation: u64,
        request_key: u64,
        delay: std::time::Duration,
        attempts: u8,
    ) -> bool {
        if look == 0 || attempts == 0 {
            return false;
        }
        let Ok(mut redo) = self.merge_redo.lock() else {
            return false;
        };
        if redo.is_some() {
            return false;
        }
        let Ok(mut mark) = self.local_reapply_mark.lock() else {
            return false;
        };
        if *mark == Some((look, generation, request_key)) {
            return false;
        }
        *mark = Some((look, generation, request_key));
        *redo = Some((
            look,
            std::time::Instant::now() + delay,
            attempts,
            generation,
        ));
        true
    }

    fn has_pending_local_reapply_for(&self, request_key: u64) -> bool {
        let current_generation = self.model_generation_now();
        let Ok(redo) = self.merge_redo.lock() else {
            return false;
        };
        let Some((pending_look, _, _, _)) = *redo else {
            return false;
        };
        self.local_reapply_mark.lock().ok().is_some_and(|mark| {
            mark.is_some_and(|(look, generation, marked_request)| {
                look == pending_look
                    && generation == current_generation
                    && marked_request == request_key
            })
        })
    }

    /// The panel applies looks through the composer, while the native wardrobe still remembers the
    /// outfit that was in the game record before that panel action. Mark the next native full-look
    /// request as entry synchronization, so the stale record cannot visibly replace the world look.
    fn mark_wardrobe_sync_needed(&self) {
        if self.index == 0 {
            self.wardrobe_sync_needed.store(true, Relaxed);
        }
    }

    fn clear_wardrobe_request_state(&self) {
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            *pending = None;
        }
        if let Ok(mut state) = self.wardrobe_raw_state.lock() {
            *state = WardrobeRawState::default();
        }
        self.wardrobe_sync_needed.store(false, Relaxed);
    }

    fn queue_wardrobe_request(&self, id: u32, filed: u32, pieces: &[(u32, u32)], look: u64) {
        let generation = self.model_generation_now();
        let mut look_bytes = [0u8; 16];
        let _ = mem::bytes(look as usize, &mut look_bytes);
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            *pending = Some(WardrobePending {
                id,
                filed,
                pieces: pieces.to_vec(),
                look_bytes,
                due: std::time::Instant::now() + WARDROBE_REQUEST_SETTLE_DELAY,
                generation,
                attempts: ORIGINAL_CLOTHES_RETRIES,
            });
        }
        // The native wardrobe's next stage supersedes every delayed replay of an earlier stage.
        self.clear_merge_retry();
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
    }

    fn take_due_wardrobe_request(&self) -> Option<WardrobePending> {
        let mut pending = self.wardrobe_pending.lock().ok()?;
        let due = pending
            .as_ref()
            .is_some_and(|request| std::time::Instant::now() >= request.due);
        if due {
            pending.take()
        } else {
            None
        }
    }

    fn has_pending_wardrobe_request(&self) -> bool {
        self.wardrobe_pending
            .lock()
            .is_ok_and(|pending| pending.is_some())
    }

    fn requeue_wardrobe_request(&self, mut pending: WardrobePending, delay: std::time::Duration) {
        if pending.attempts <= 1 || pending.generation != self.model_generation_now() {
            return;
        }
        pending.attempts -= 1;
        pending.due = std::time::Instant::now() + delay;
        if let Ok(mut slot) = self.wardrobe_pending.lock() {
            if slot.is_none() {
                *slot = Some(pending);
            }
        }
    }

    /// Consume one settled native-wardrobe burst. Intermediate requests only updated the pending
    /// slot, so this runs at most once per visual change and never recurses through the dress hook.
    fn finish_wardrobe_request(&self, pending: WardrobePending) {
        if self.index != 0
            || pending.generation != self.model_generation_now()
            || self.naked.load(Relaxed)
            || !settings::lucia_clothes()
            || settings::fixed_preset()
            || settings::wardrobe(0) == Wardrobe::Off
        {
            return;
        }
        let Ok((base, appearance, _, _, _model_filed, _selected_pieces)) =
            self.current_composition_layers()
        else {
            self.requeue_wardrobe_request(pending, ORIGINAL_CLOTHES_RETRY_DELAY);
            return;
        };
        let presentation = self.known_model_presentation(&base, &appearance);
        let requested_appearance =
            split_requested_appearance_for_character(&pending.pieces, "lucia");
        let mut requested_layers =
            original_outfit_layers(&pending.pieces, &presentation, &requested_appearance);
        requested_layers.retain(|(component, _)| is_guest_garment(*component));
        if requested_layers.is_empty() {
            return;
        }

        let sync_entry = self.wardrobe_sync_needed.swap(false, Relaxed);
        if sync_entry && self.merge_current.load(Relaxed) != 0 {
            if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                state.entry = Some(requested_layers.clone());
                state.previous = Some(requested_layers.clone());
            }
            say(format_args!(
                "{} wears: native wardrobe entry kept the world outfit; stale game record {} will be treated as the hidden wardrobe base",
                self.name,
                shown(&requested_layers)
            ));
            return;
        }

        let decision = {
            let Ok(state) = self.wardrobe_raw_state.lock() else {
                return;
            };
            wardrobe_raw_decision(
                state.entry.as_deref(),
                state.previous.as_deref(),
                &requested_layers,
            )
        };
        match decision {
            WardrobeRawDecision::Keep => {
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    state.previous = Some(requested_layers.clone());
                }
                say(format_args!(
                    "{} wears: native wardrobe base reset {} was ignored; the visible outfit is kept",
                    self.name,
                    shown(&requested_layers)
                ));
            }
            WardrobeRawDecision::Patch(patch) => {
                self.clear_merge_retry();
                let before = self.merge_current.load(Relaxed);
                let satisfied = look_pieces(before as u64).is_some_and(|visible| {
                    patch.added.iter().all(|piece| visible.contains(piece))
                        && patch.removed.iter().all(|piece| !visible.contains(piece))
                });
                if satisfied {
                    if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                        state.previous = Some(requested_layers);
                    }
                    return;
                }
                let Some(look) = self.apply_outfit_patch_to_current(patch.clone(), None) else {
                    self.requeue_wardrobe_request(pending, ORIGINAL_CLOTHES_RETRY_DELAY);
                    return;
                };
                if look as usize == before {
                    self.requeue_wardrobe_request(pending, ORIGINAL_CLOTHES_RETRY_DELAY);
                    return;
                }
                if !self.dress_player(look as usize, "the settled native wardrobe garment") {
                    self.requeue_wardrobe_request(pending, ORIGINAL_CLOTHES_RETRY_DELAY);
                    return;
                }
                self.remember_player_look(look);
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    state.previous = Some(requested_layers);
                }
                say(format_args!(
                    "{} wears: native wardrobe change applied as a garment delta over the visible outfit (added {}, removed {})",
                    self.name,
                    shown(&patch.added),
                    shown(&patch.removed)
                ));
            }
            WardrobeRawDecision::Full => {
                self.clear_merge_retry();
                if pending.look_bytes.iter().any(|byte| *byte != 0)
                    && incoming_is_complete_selected_body(
                        &pending.pieces,
                        &base,
                        settings::custom_model().is_some(),
                    )
                {
                    // Preserve the game's own look identity for a complete fixed-model record.
                    // Re-filing it under a new composer id makes the native Apply transaction fail
                    // to recognize its own submitted stage and repeat the confirmation sequence.
                    let previous = self.merge_current.load(Relaxed);
                    let original: &'static mut [u8; 16] = Box::leak(Box::new(pending.look_bytes));
                    let original_look = original.as_ptr() as usize;
                    self.merge_current.store(original_look, Relaxed);
                    if self.dress_player(original_look, "the settled native wardrobe outfit record")
                    {
                        self.remember_player_look(original_look as u64);
                        if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                            if state.entry.is_none() {
                                state.entry = Some(requested_layers.clone());
                            }
                            state.previous = Some(requested_layers.clone());
                        }
                        say(format_args!(
                            "{} wears: settled native wardrobe outfit {} kept its original game look id",
                            self.name,
                            shown(&requested_layers)
                        ));
                        return;
                    }
                    self.merge_current.store(previous, Relaxed);
                }
                let Some(look) = self.clothes_merged_from_parts(
                    pending.id,
                    pending.filed,
                    pending.pieces.clone(),
                    true,
                    false,
                ) else {
                    self.requeue_wardrobe_request(pending, ORIGINAL_CLOTHES_RETRY_DELAY);
                    return;
                };
                self.merge_current.store(look as usize, Relaxed);
                if !self.dress_player(look as usize, "the settled native wardrobe outfit") {
                    self.requeue_wardrobe_request(pending, ORIGINAL_CLOTHES_RETRY_DELAY);
                    return;
                }
                self.remember_player_look(look);
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    if state.entry.is_none() {
                        state.entry = Some(requested_layers.clone());
                    }
                    state.previous = Some(requested_layers.clone());
                }
                say(format_args!(
                    "{} wears: settled native wardrobe outfit {} applied as a complete outfit",
                    self.name,
                    shown(&requested_layers)
                ));
            }
        }
    }

    fn clear_original_clothes_retry(&self) {
        if let Ok(mut pending) = self.original_clothes_redo.lock() {
            *pending = None;
        }
    }

    fn queue_original_clothes_retry(
        &self,
        id: u32,
        filed: u32,
        pieces: &Pieces,
        rebuilt: bool,
    ) -> bool {
        let Ok(mut pending) = self.original_clothes_redo.lock() else {
            return false;
        };
        let first = pending.is_none();
        *pending = Some(OriginalClothesPending {
            id,
            filed,
            pieces: pieces.clone(),
            rebuilt,
            due: std::time::Instant::now() + ORIGINAL_CLOTHES_RETRY_DELAY,
            left: ORIGINAL_CLOTHES_RETRIES,
            generation: self.model_generation_now(),
        });
        first
    }

    fn take_due_original_clothes_retry(&self) -> Option<OriginalClothesPending> {
        let mut pending = self.original_clothes_redo.lock().ok()?;
        let due = pending
            .as_ref()
            .is_some_and(|request| std::time::Instant::now() >= request.due);
        if due {
            pending.take()
        } else {
            None
        }
    }

    fn requeue_original_clothes_retry(&self, mut pending: OriginalClothesPending) {
        if pending.left == 0 || pending.generation != self.model_generation_now() {
            return;
        }
        pending.left -= 1;
        pending.due = std::time::Instant::now() + ORIGINAL_CLOTHES_RETRY_DELAY;
        if let Ok(mut slot) = self.original_clothes_redo.lock() {
            // A deliberate newer outfit request always wins over an older retry.
            if slot.is_none() {
                *slot = Some(pending);
            }
        }
    }

    fn selected_model_needs_original_clothes_base(&self) -> bool {
        selected_model_needs_clothes_base(
            self.index,
            settings::character(self.index).key,
            settings::custom_model().is_some(),
            settings::restore(),
            self.live_model_applied.load(Relaxed),
        )
    }

    fn selected_model_id(&self) -> &'static str {
        if self.index == 0 {
            if let Some(slot) = settings::custom_model() {
                if let Some(row) = photos::SLOTS.get(slot) {
                    return row.0;
                }
            }
        }
        settings::character(self.index).id
    }

    fn selected_model_name(&self) -> &'static str {
        if self.index == 0 {
            if let Some(slot) = settings::custom_model() {
                if let Some(row) = photos::SLOTS.get(slot) {
                    return row.1;
                }
            }
        }
        settings::character(self.index).name
    }

    /// The lead's own model, once the game's model map has it: its record, its number, and
    /// its own default look.
    fn known(&self) -> bool {
        if self.record.load(Relaxed) != 0 {
            return true;
        }
        let Some(own) = lookup(self.key) else {
            return false;
        };
        if self.busy.swap(true, Relaxed) {
            return false;
        }
        if self.record.load(Relaxed) == 0 {
            let look: &'static mut [u8; 16] = Box::leak(Box::new(look_of(own.number, 0).0));
            self.own_look.store(look.as_ptr() as usize, Relaxed);
            self.number.store(own.number as usize, Relaxed);
            self.record.store(own.record, Relaxed);
        }
        self.busy.store(false, Relaxed);
        true
    }

    /// Keep the ordinary model cache in sync with a live-selected fixed/custom model. A composed
    /// live look does not change the lead's actual ped model number, but later native-look and
    /// wardrobe actions still need the selected model's record number and look count.
    fn sync_selected_model_cache(&self, key: u64) -> Option<Model> {
        let other = lookup(key)?;
        let filed = mem::u32(other.record + RECORD_WARDROBE).unwrap_or(0);
        let photo = photos::by_id(self.selected_model_id())
            .filter(|row| row.key == key)
            .or_else(|| {
                photos::SLOTS
                    .iter()
                    .find_map(|slot| photos::by_id(slot.0).filter(|row| row.key == key))
            });
        let count = model_look_count(other, filed, photo.map(|row| row.index));
        self.photo_kind
            .store(photo.map_or(0, |row| row.kind as usize), Relaxed);
        self.filed.store(filed as usize, Relaxed);
        self.looks.store(count as usize, Relaxed);
        self.other_number.store(other.number as usize, Relaxed);
        self.other_record.store(other.record, Relaxed);
        self.other.store(key, Relaxed);
        self.status
            .store(if count == 0 { NO_LOOKS } else { READY }, Relaxed);
        Some(other)
    }

    /// Whether the lead is to wear another character now, and that character's look is taken.
    fn wearing(&self) -> bool {
        if settings::restore() || !self.known() {
            return false;
        }
        // A live or custom selection is a complete selected model even when the fallback fixed
        // character is original Lucia (key 0). Treating that state as "not wearing" skipped the
        // live-model composition branch and let original clothes replace the custom appearance.
        if self.index == 0
            && (self.live_model_applied.load(Relaxed) || settings::custom_model().is_some())
        {
            return true;
        }
        let key = settings::character(self.index).key;
        if key == 0 {
            return false;
        }
        if self.live_model_applied.load(Relaxed) {
            return true;
        }
        if self.other.load(Relaxed) == key {
            let status = self.status.load(Relaxed);
            let same = photos::by_id(settings::character(self.index).id)
                .is_none_or(|r| self.photo_kind.load(Relaxed) == r.kind as usize);
            let look = self.look.load(Relaxed);
            let filed = self.filed.load(Relaxed) as u32;
            let look_matches =
                look != 0 && filed != 0 && mem::u32(look + 4).is_some_and(|under| under == filed);
            if same && status == READY && look_matches {
                return true;
            }
            if same && status != NOT_FOUND {
                return false;
            }
            if status == NOT_FOUND && lookup(key).is_none() {
                return false;
            }
        }
        if self.busy.swap(true, Relaxed) {
            return false;
        }
        let taken = self.take(key);
        self.busy.store(false, Relaxed);
        taken
    }

    /// Takes the character of `key`: counts its looks, takes the one asked for into our 16
    /// bytes, and has the game load that look's files for the lead's model.
    fn take(&self, key: u64) -> bool {
        let who = settings::character(self.index).name;
        self.reset_character_runtime();
        self.other_number.store(NO_MODEL as usize, Relaxed);
        self.other_record.store(0, Relaxed);
        if roster::uses_catalog_identity(settings::character(self.index).id) {
            return self.take_catalog_identity(key);
        }
        let Some(other) = lookup(key) else {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_FOUND, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!("{} wears: {who} (key {key:#018x}) is not among the game's models: left as the game has them", self.name));
            return false;
        };
        let filed = mem::u32(other.record + RECORD_WARDROBE).unwrap_or(0);
        let photo = photos::by_id(settings::character(self.index).id);
        let verified = if let Some(row) = photo {
            let Some(bytes) = exact_photo(row, other).filter(|_| row.key == key) else {
                self.status.store(NO_LOOKS, Relaxed);
                self.other.store(key, Relaxed);
                self.photo_kind.store(row.kind as usize, Relaxed);
                self.looks.store(0, Relaxed);
                crate::overlay::set_status(format!("{who} 造型校验失败，请重新录入"));
                return false;
            };
            Some(bytes)
        } else {
            None
        };
        // The character's looks: numbers from 0 for as long as the look is filed under the
        // character's own hash and is not the first one again.
        let count = model_look_count(other, filed, photo.map(|row| row.index));
        if count == 0 {
            self.looks.store(0, Relaxed);
            self.status.store(NO_LOOKS, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {who} (model {}) has no looks of its own (filed under {filed:#010x}): cannot be worn, left as the game has them",
                self.name, other.number
            ));
            return false;
        }
        // The look asked for: one of the character's own, or the one the mod adds after them
        // (Vicki's base skin); if that cannot be made, her last look.
        let asked = settings::look(self.index).min(count - 1 + extra_looks(self.index));
        let skin = if asked == count {
            self.base_skin(other.number, count, filed)
        } else {
            None
        };
        let index = if skin.is_some() {
            count
        } else {
            asked.min(count - 1)
        };
        let new = verified
            .or(skin)
            .unwrap_or_else(|| look_of(other.number, index).0);
        self.photo_kind
            .store(photo.map_or(0, |r| r.kind as usize), Relaxed);
        self.remember_body_look(&new);
        let look = match self.look.load(Relaxed) {
            0 => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                self.look.store(fresh.as_ptr() as usize, Relaxed);
                fresh.as_ptr() as usize
            }
            there => there,
        };
        // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), look as *mut u8, 12) };
        self.skin_worn.store(skin.is_some(), Relaxed);
        if skin.is_none() {
            ask_files(self.number.load(Relaxed) as u32, look);
            self.note_pieces(look, who);
            if let Some(pieces) = look_pieces(look as u64).filter(|pieces| !pieces.is_empty()) {
                self.remember_model_order(&pieces);
            }
        }
        self.filed.store(filed as usize, Relaxed);
        self.looks.store(count, Relaxed);
        // `loaded` is left as it is: the files are asked for again when the lead's ped is
        // built this session, as the built-in mod and alpha 4.0 did.
        self.other_number.store(other.number as usize, Relaxed);
        self.other_record.store(other.record, Relaxed);
        self.stand_in_asked.store(false, Relaxed);
        self.status.store(READY, Relaxed);
        self.other.store(key, Relaxed);
        say(format_args!(
            "{} wears: peds of {}'s model {} (record {:#x}) are dressed as {who} in {:02x?} (model {}, look {index} of {count}); its files were asked for",
            self.name,
            self.name,
            self.number.load(Relaxed),
            self.record.load(Relaxed),
            &new[..12],
            other.number
        ));
        true
    }

    /// Build one of the high-detail component-pack characters from stable hashes. The `hc_*`
    /// packs contain heads, eyes, bodies and clothes but no playable ped model-map entry. The
    /// game's own composer can still put those layers on the lead's model, which makes the
    /// selected face and outfit visible immediately and keeps Lucia's movement/game systems.
    fn take_catalog_identity(&self, key: u64) -> bool {
        let character = settings::character(self.index);
        let index = settings::look(self.index);
        let Some(source) = catalog::pieces(key, index) else {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_FOUND, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {} ({key:#018x}, look {index}) has no decoded component set; left as the game has it",
                self.name, character.name
            ));
            return false;
        };
        let pieces: Pieces = source.to_vec();
        let source_count = pieces.len();
        let filed = (key as u32) ^ (index as u32).rotate_left(9) ^ 0x5a5a_0017;
        let (look, count, busy) = self.compose(&pieces, filed);
        let Some(look) = look else {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_YET, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {}: the game could not compose its components yet ({}); retrying",
                self.name,
                character.name,
                if busy {
                    "composer busy"
                } else {
                    "files still loading"
                }
            ));
            return false;
        };
        self.look.store(look, Relaxed);
        self.body_look.store(look, Relaxed);
        self.filed
            .store(mem::u32(look + 4).unwrap_or(filed) as usize, Relaxed);
        self.looks.store(1, Relaxed);
        self.skin_worn.store(false, Relaxed);
        self.remember_model_order(&pieces);
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces;
        }
        self.other_number.store(NO_MODEL as usize, Relaxed);
        self.other_record.store(0, Relaxed);
        self.stand_in_asked.store(false, Relaxed);
        self.status.store(READY, Relaxed);
        self.other.store(key, Relaxed);
        ask_files(self.number.load(Relaxed) as u32, look);
        let dressed = self.dress_player(look, "the selected high-detail character components");
        say(format_args!(
            "{} wears: {} as a composed high-detail character on the lead model: look {index}, {} pieces, {} output pieces: {}",
            self.name,
            character.name,
            source_count,
            count,
            if dressed { "applied" } else { "queued for the next dress" }
        ));
        true
    }

    /// Keep a private 16-byte copy of an ordinary look belonging to the selected model.
    fn remember_body_look(&self, look: &[u8; 16]) {
        let stored = match self.body_look.load(Relaxed) {
            0 => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                self.body_look.store(fresh.as_ptr() as usize, Relaxed);
                fresh.as_ptr() as usize
            }
            there => there,
        };
        // SAFETY: `stored` is a 16-byte allocation kept for this process.
        unsafe {
            std::ptr::copy_nonoverlapping(look.as_ptr(), stored as *mut u8, look.len());
        }
    }

    /// The look to hand to BUILD_PED for a complete model. A current look filed under another
    /// model is stale and must not put that model's body components on the selected skeleton.
    fn body_build_look(&self) -> usize {
        let current = self.look.load(Relaxed);
        let filed = self.filed.load(Relaxed) as u32;
        if current != 0 && filed != 0 && mem::u32(current + 4).is_some_and(|under| under == filed) {
            return current;
        }
        self.body_look.load(Relaxed)
    }

    /// Asks the game to dress the player (if a ped of this lead's model) in `look` at once.
    fn dress_player(&self, look: usize, what: &str) -> bool {
        let player = local_player();
        if player == 0 {
            say(format_args!(
                "  dressing {} was postponed: the local player ped is not available yet",
                what
            ));
            return false;
        }
        // The selected character may already be represented by a live complete appearance while
        // the INI points at the next fixed model. The game's dress routine still takes the actual
        // local player ped, so let it decide whether the look is valid instead of rejecting a
        // composed outfit because an internal cached record no longer matches transient settings.
        let player_record = mem::u64(player as usize + 0x20).unwrap_or(0);
        let own_record = self.record.load(Relaxed) as u64;
        let other_record = self.other_record.load(Relaxed) as u64;
        if player_record != own_record && player_record != other_record {
            say(format_args!(
                "  {}: dressing the local player ped at {player:#x} directly (ped record {player_record:#x}, cached own {own_record:#x}, cached model {other_record:#x})",
                self.name
            ));
        }
        // SAFETY: two of the game's routines with the arguments its own code gives them.
        let (record_of, dress): (OutfitRecordOf, Dress) = unsafe {
            (
                std::mem::transmute(at(OUTFIT_RECORD_OF)),
                std::mem::transmute(at(DRESS)),
            )
        };
        // SAFETY: as above, on the game's own thread.
        let record = unsafe { record_of(look as *const u8) } as usize;
        let Some(token) = mem::u64(record + 0x3d8).filter(|_| record >= 0x1_0000) else {
            say(format_args!("  the outfit record of {what} was not found: it shows when the game next dresses them"));
            return false;
        };
        let blocks = [[0u8; 32]; 2];
        self.applying_look.store(true, Relaxed);
        let started = std::time::Instant::now();
        // SAFETY: as above; the blocks are ours and empty.
        let done = unsafe {
            dress(
                player,
                look as *const u8,
                2,
                token,
                blocks[0].as_ptr(),
                blocks[1].as_ptr(),
            )
        };
        let elapsed_ms = started.elapsed().as_millis();
        self.applying_look.store(false, Relaxed);
        say(format_args!(
            "  the game was asked to dress the player's ped at {player:#x} in {what}: {} in {} ms",
            if done != 0 { "taken" } else { "refused" },
            elapsed_ms
        ));
        done != 0
    }

    /// After a change of the character or of the look, or the mod turned on: the look asked
    /// for is taken into the same 16 bytes, its files asked for, and the player dressed in it.
    fn put_on(&self) -> bool {
        if !self.wearing() {
            return false;
        }
        if roster::uses_catalog_identity(settings::character(self.index).id) {
            return self.take_catalog_identity(self.other.load(Relaxed));
        }
        let Some(other) = lookup(self.other.load(Relaxed)) else {
            return false;
        };
        let count = self.looks.load(Relaxed).max(1);
        let photo = photos::by_id(settings::character(self.index).id);
        if photo.is_some_and(|r| r.index >= count || r.index != settings::look(self.index)) {
            return false;
        }
        let asked = settings::look(self.index).min(count - 1 + extra_looks(self.index));
        let skin = if asked == count {
            self.base_skin(other.number, count, self.filed.load(Relaxed) as u32)
        } else {
            None
        };
        let index = if skin.is_some() {
            count
        } else {
            asked.min(count - 1)
        };
        let new = match skin {
            Some(made) => made,
            None => {
                let (new, under) = look_of(other.number, index);
                if under as usize != self.filed.load(Relaxed)
                    || photo.is_some_and(|r| !r.matches(&new))
                {
                    say(format_args!(
                        "{} wears: {} has no look {index}: the look stays as it is",
                        self.name,
                        settings::character(self.index).name
                    ));
                    return false;
                }
                new
            }
        };
        self.remember_body_look(&new);
        let look = self.look.load(Relaxed);
        // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), look as *mut u8, 12) };
        self.skin_worn.store(skin.is_some(), Relaxed);
        if skin.is_none() {
            ask_files(self.number.load(Relaxed) as u32, look);
            self.note_pieces(look, settings::character(self.index).name);
        }
        say(format_args!(
            "{} wears: the look is now {:02x?} ({}, look {index}{})",
            self.name,
            &new[..12],
            settings::character(self.index).name,
            if skin.is_some() {
                ", the base skin"
            } else {
                ""
            }
        ));
        // A look just made is at times not taken in the same frame: asked again for a while.
        let dressed = self.dress_player(
            look,
            if skin.is_some() {
                "the base skin"
            } else {
                "the other look"
            },
        );
        self.skin_retry
            .store(if skin.is_some() && !dressed { 60 } else { 0 }, Relaxed);
        dressed
    }

    /// Remove a body pair left by alpha 2.69 and rebuild the current look with Mandy's original
    /// upper/lower body. Her pale skin texture, head, hair, make-up, tattoos and clothes stay in
    /// place. A refused first dress is retried by the existing game-thread retry path.
    fn restore_mandy_body(&self) -> Result<bool, String> {
        if !keeps_mandy_source_beauty(settings::character(self.index).id, settings::custom_model())
        {
            return Err(
                "当前主角不是 Mandy；请在“主角模型”页选择 Mandy 并读取存档后再恢复身体".to_string(),
            );
        }
        if !self.wearing() {
            return Err("Mandy 人物模型尚未就绪，请进入游戏并等人物显示后再恢复".to_string());
        }
        let current = self
            .wearing_pieces
            .lock()
            .map_err(|_| "当前服装组件状态不可用".to_string())?
            .clone();
        let selected_id = settings::character(self.index).id;
        let (base, appearance, clothing) = split_guest_layers_for_character(&current, selected_id);
        if base.is_empty() {
            return Err("Mandy 的身体基础层尚未读取完成".to_string());
        }
        let order = self.inherited_model_order(&current);
        let all = merge_inherited_model_order(&order, &base, &appearance, &clothing);
        let filed = self.filed.load(Relaxed) as u32;
        let signature = merge_signature(&all, filed, 0x4d41_4e44_5942_4f44);
        let cached = self.merge_by_pieces.lock().ok().and_then(|made| {
            made.iter()
                .find(|entry| entry.0 == signature)
                .map(|entry| entry.1)
        });
        let (look, count) = if let Some(look) = cached {
            (look, all.len() as u32)
        } else {
            let (look, count, busy) = self.compose(&all, filed);
            let Some(look) = look else {
                return Err(if busy {
                    "游戏合成器正忙，请稍后再应用体型".to_string()
                } else {
                    "游戏未能合成该体型；已保留当前身体，请稍后重试".to_string()
                });
            };
            if let Ok(mut made) = self.merge_by_pieces.lock() {
                if made.len() < MAX_MERGE_CACHE {
                    made.push((signature, look));
                }
            }
            (look, count)
        };

        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = all.clone();
        }
        if let Ok(mut held) = self.merge_base.lock() {
            *held = base;
        }
        self.merge_current.store(look, Relaxed);
        self.naked_look.store(0, Relaxed);
        self.skin_worn.store(false, Relaxed);
        say(format_args!(
            "{} fitness safety: restored Mandy's native body (806b7d17:44e21c90, \
             2d338191:44e21c90); {} pieces composed",
            self.name, count
        ));
        if self.dress_player(look, "Mandy's restored native body") {
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = None;
            }
            Ok(true)
        } else {
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = Some((
                    look,
                    std::time::Instant::now() + MERGE_RETRY_DELAY,
                    GUEST_MERGE_RETRIES,
                    self.model_generation_now(),
                ));
            }
            Ok(false)
        }
    }

    /// Detect an alpha 2.69 upper/lower body pair in the look the game actually handed back.
    /// Skin-detail, head, anatomy, appearance and clothing layers are ignored by this check.
    fn has_foreign_body(&self) -> bool {
        let current = match self.wearing_pieces.lock() {
            Ok(current) => current,
            Err(_) => return false,
        };
        if current.is_empty() {
            return false;
        }
        let bad_body = current.iter().any(|(component, _)| {
            (zrox::BODY_UPPER.contains(component) || zrox::BODY_LOWER.contains(component))
                && *component != 0x806b_7d17
                && *component != 0x2d33_8191
        });
        bad_body
            || !current.contains(&(0x806b_7d17, 0x44e2_1c90))
            || !current.contains(&(0x2d33_8191, 0x44e2_1c90))
    }

    /// The look whose files the worn look needs: itself, or for the base skin the character's
    /// last look (the base skin is that look with pieces left out).
    fn files_look(&self) -> usize {
        if self.skin_worn.load(Relaxed) {
            self.skin_files.load(Relaxed)
        } else {
            self.look.load(Relaxed)
        }
    }

    /// Vicki's base skin (see [`BASE_SKIN_OFF`]): her last look's pieces without the five, put
    /// together by the game's composer in a state of ours, which the look lives in until it is
    /// made again. `None`: it could not be made now.
    fn base_skin(&self, number: u32, count: usize, filed: u32) -> Option<[u8; 16]> {
        let who = settings::character(self.index).name;
        let (last, _) = look_of(number, count - 1);
        let files = match self.skin_files.load(Relaxed) {
            0 => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                self.skin_files.store(fresh.as_ptr() as usize, Relaxed);
                fresh.as_ptr() as usize
            }
            there => there,
        };
        // SAFETY: 16 bytes of ours, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(last.as_ptr(), files as *mut u8, 12) };
        ask_files(self.number.load(Relaxed) as u32, files);
        let Some(whole) = look_pieces(files as u64).filter(|p| !p.is_empty()) else {
            say(format_args!(
                "{} wears: {who}'s base skin: the pieces of look {} could not be read: not made",
                self.name,
                count - 1
            ));
            return None;
        };
        let pieces: Pieces = whole
            .iter()
            .filter(|p| !BASE_SKIN_OFF.contains(&p.0))
            .copied()
            .collect();
        let c = composer();
        let mut out = Sixteen([0; 16]);
        let (place, blocks) = (Sixteen([0; 16]), [[0u8; 32]; 2]);
        let stale = self.skin_stale.swap(false, Relaxed);
        let mut made = false;
        // SAFETY: on the game's own thread, under the game's lock for its composer, with a state
        // that is ours; the routines get the arguments the game's own composer gives them (as
        // the test builds 0.5.3 to 0.5.6 did).
        unsafe {
            (c.lock)(c.the_lock);
            let mut state = self.skin_state.load(Relaxed) as u32;
            if state != 0 && stale {
                // The state of the session before is given back first.
                (c.clear)(state);
                (c.release)(state);
                state = 0;
            }
            if state == 0 {
                let (mut fresh, mut reused) = (0u32, 0u8);
                (c.alloc)(&mut fresh, &mut reused, 1);
                if fresh != 0 && fresh != u32::MAX {
                    state = fresh;
                }
                self.skin_state.store(state as usize, Relaxed);
            }
            if state != 0 {
                (c.clear)(state);
                for piece in &pieces {
                    let pair = [piece.0, piece.1];
                    (c.add)(pair.as_ptr(), state, 0, 0);
                }
                let entry = (c.entry_of)(state) as usize;
                if entry >= 0x1_0000 && mem::u32(entry + 4).is_some() {
                    if mem::u32(entry + 4) == Some(0) {
                        ((entry + 4) as *mut u32).write_unaligned(filed ^ 0x5a5a_0015);
                    }
                    (c.recompute)(entry as u64);
                    (c.make)(
                        out.0.as_mut_ptr(),
                        entry as u64,
                        1,
                        place.0.as_ptr(),
                        blocks[0].as_ptr(),
                        blocks[1].as_ptr(),
                    );
                    made = out.0[..8] != [0u8; 8];
                }
            }
            (c.unlock)(c.the_lock);
        }
        say(format_args!(
            "{} wears: {who}'s base skin: look {} has {} pieces, {} left out, {} put together: {}",
            self.name,
            count - 1,
            whole.len(),
            whole.len() - pieces.len(),
            pieces.len(),
            if made {
                format!("the look made is {:02x?}", &out.0[..12])
            } else {
                "no look came of it".to_string()
            }
        ));
        if !made {
            return None;
        }
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces;
        }
        self.skin_made.store(true, Relaxed);
        Some(out.0)
    }

    /// In a new session the base skin's look is gone with the session before: made again at
    /// the first request to dress or build a ped, into the same 16 bytes.
    fn skin_again(&self) {
        if !self.skin_worn.load(Relaxed) || self.skin_made.load(Relaxed) {
            return;
        }
        let key = settings::character(self.index).key;
        if key == 0
            || settings::restore()
            || self.other.load(Relaxed) != key
            || self.status.load(Relaxed) != READY
        {
            return;
        }
        let (Some(other), look) = (lookup(key), self.look.load(Relaxed)) else {
            return;
        };
        // Tried once a session: if it cannot be made, the look of the session before stays in
        // the 16 bytes and the guard decides.
        self.skin_made.store(true, Relaxed);
        if let Some(made) = self.base_skin(
            other.number,
            self.looks.load(Relaxed).max(1),
            self.filed.load(Relaxed) as u32,
        ) {
            // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
            unsafe { std::ptr::copy_nonoverlapping(made.as_ptr(), look as *mut u8, 12) };
        }
    }

    /// The lead as the game has them again, at once: dressed in their own default look.
    fn take_off(&self) {
        let own = self.own_look.load(Relaxed);
        if !self.known() || own == 0 {
            return;
        }
        ask_files(self.number.load(Relaxed) as u32, own);
        self.dress_player(own, "their own default look");
    }

    /// Has the game load the look's files for the lead's model if this session has not yet.
    fn files_this_session(&self, look: u64) {
        if self.loaded.swap(true, Relaxed) || look == 0 {
            return;
        }
        let files = if look as usize == self.look.load(Relaxed) {
            self.files_look()
        } else {
            look as usize
        };
        ask_files(self.number.load(Relaxed) as u32, files);
        say(format_args!(
            "{} wears: a new session: the look's files were asked for again",
            self.name
        ));
    }

    /// The look to put on in place of `appearance`, if any.
    fn worn(&self, appearance: u64) -> Option<u64> {
        self.worn_with_debounce(appearance, false)
    }

    fn worn_for_local_request(&self, appearance: u64) -> Option<u64> {
        self.worn_with_debounce(appearance, true)
    }

    fn worn_with_debounce(&self, appearance: u64, local_request: bool) -> Option<u64> {
        if appearance < 0x1_0000 {
            return None;
        }
        let filed = mem::u32(appearance as usize + 4)?;
        let composed = mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 3);
        if !self.wearing() {
            // The way back. Lucia's: a composed outfit that holds none of her own body (made
            // while she wore another character) is replaced by her own default look.
            //
            // Only once the lead has played as someone else (`settings::swapped`). Until then
            // nothing is read and nothing replaced: the game also makes outfits of Lucia's own
            // with only her head in them (20 of the 39 pieces of the whole one in the report of
            // 2026-12-06), and those hold none of the body parts either. And never one whose
            // pieces are all part of an outfit of hers seen this session with her body in it.
            //
            // Jason's (since alpha 1.4): he had none, and a save made while he played as Raul,
            // loaded with Jason as himself, showed him invisible (2026-12-06: the outfit on
            // record no longer fits him). There is no list of his body parts, so the outfit is
            // weighed against his own default look.
            let own = self.own_look.load(Relaxed) as u64;
            if !composed || own == 0 || !settings::swapped(self.index) {
                return None;
            }
            let pieces = look_pieces(appearance)?;
            if self.index == 0 {
                if lucias_body(&pieces) || part_of_hers(&pieces) {
                    return None;
                }
                return Some(own);
            }
            // Seen 2026-12-06 on the save itself: the outfit the game puts together for Jason
            // as himself after he played as Raul holds 13 pieces, 7 of the 37 of his own default
            // look: his hair and clothes with no body under them. The same guard as for a worn
            // look: under two thirds of his own look's pieces, and his own default look is put
            // on in its place.
            let whole = look_pieces(own)?;
            let held = whole.iter().filter(|p| pieces.contains(p)).count();
            let bodiless = !whole.is_empty() && held * 3 < whole.len() * 2;
            let id = mem::u32(appearance as usize).unwrap_or(0);
            if let Ok(mut said) = GUARDED.lock() {
                if !said.contains(&(id, filed)) && said.len() < 4096 {
                    said.push((id, filed));
                    say(format_args!(
                        "{} wears: the game's outfit id {id:#010x} filed {filed:#010x} ({} pieces) holds {held} of his own default look's {}: {}",
                        self.name,
                        pieces.len(),
                        whole.len(),
                        if bodiless { "no body in it, his own default look is put on in its place" } else { "left as it is" }
                    ));
                }
            }
            return bodiless.then_some(own);
        }
        // The worn look itself, asked for again (the game copies a ped's look to another ped,
        // and the base skin is a composed look of our own): never replaced.
        let ours = self.look.load(Relaxed);
        if ours != 0
            && mem::u64(appearance as usize).is_some()
            && mem::u64(appearance as usize) == mem::u64(ours)
        {
            return None;
        }
        let asked = mem::u64(appearance as usize);
        let request_key = asked.unwrap_or(0);
        let one_piece = mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 1);
        // "Naked" has priority over a selected Mandy/wardrobe preset. Otherwise the game's next
        // outfit request immediately overwrites the successful naked look with that preset.
        // Kind 1 (a bag, armour or another accessory added on top) is still left to the game.
        if self.index == 0 && self.naked.load(Relaxed) && !one_piece {
            let naked = self.naked_look.load(Relaxed);
            if naked != 0 && asked == mem::u64(naked) {
                return None;
            }
            if let Some(look) = self.naked_made() {
                return Some(look);
            }
        }
        // A composed look echoed by the game is already the final answer. Check this before the
        // fixed-preset policy so the preset never mistakes its own output for a new wardrobe
        // request and releases itself while a model/outfit is still binding.
        if asked.is_some() && asked == Some(self.merge_current.load(Relaxed) as u64) {
            return None;
        }
        if asked.is_some() && self.merge_made_in_current_generation(asked.unwrap_or(0) as usize) {
            return None;
        }
        // A fixed preset is isolated from the user's real outfit. Capture what the game was
        // about to apply first, then keep the selected Mandy or saved-wardrobe look on the ped.
        if self.index == 0 && settings::fixed_preset() && !one_piece {
            let fixed = if settings::wardrobe_preset() {
                self.wardrobe_look.load(Relaxed)
            } else {
                ours
            };
            if asked != Some(fixed as u64) {
                let saved_user = self.saved_user_look();
                if fixed_preset_should_yield(saved_user, asked.unwrap_or(0), composed, fixed) {
                    // A real wardrobe/shop change arrived after the preset captured its user
                    // baseline. Release the lock once and let the new outfit become authoritative;
                    // otherwise the old preset and the new single item fight every frame.
                    self.remember_user_look(asked.unwrap_or(0));
                    settings::select_user_preset();
                    self.preset_once.store(true, Relaxed);
                    self.cancel_delayed_applications();
                    say(format_args!(
                        "{} wears: a new game outfit superseded fixed preset {}; the wardrobe remains free",
                        self.name,
                        crate::overlay::entry_label(settings::wardrobe_slot())
                    ));
                } else {
                    self.remember_user_look_once(appearance);
                    // An empty/not-yet-built mod wardrobe slot leaves the current outfit alone
                    // while its pieces load. Native presets always have a valid runtime look.
                    return (fixed != 0).then_some(fixed as u64);
                }
            } else {
                return (fixed != 0).then_some(fixed as u64);
            }
        }
        // A kind-1 request adds or swaps one shop item (shoes, a garment, sunglasses, a bag). The
        // underlying player record is not always the selected live/custom model, so handing this
        // request to the game made the old model/outfit flash back and forth over the active
        // model. Compose it onto the look the player is visibly wearing instead.
        if one_piece && self.selected_model_needs_original_clothes_base() {
            self.clear_original_clothes_retry();
            if let Some(look) = self.kind_one_added_to_current(appearance) {
                return Some(look);
            }
            return nonzero_look(self.merge_current.load(Relaxed)).or_else(|| nonzero_look(ours));
        }
        if composed {
            self.clear_original_clothes_retry();
            // A real new outfit from the game (wardrobe, shop, story or a load) supersedes any
            // older deferred mod application. Otherwise a late guest/default retry could put the
            // previously rejected preset back over what the player has just chosen.
            // The same raw record can arrive more than once while its composed result is still
            // waiting for the controlled local re-application. Keep that exact pending retry;
            // cancelling and de-duplicating it on the duplicate callback left the raw outfit on
            // screen until another shop action arrived, which looked like preset/player flicker.
            let pending_local_reapply = self.has_pending_local_reapply_for(request_key);
            if !pending_local_reapply {
                self.cancel_delayed_applications_for_game_request();
            }
            // Shoe and clothing stores can resend their hidden base outfit as a complete kind-3
            // look. If it differs from a recent snapshot by only a few pieces, apply that small
            // delta over the outfit the player can actually see. Replacing the visible outfit
            // with the hidden record is what changed denim shorts into the store's cargo pants.
            if self.selected_model_needs_original_clothes_base() {
                if let Some(pieces) = look_pieces(appearance) {
                    let mut snapshot = mutable_outfit_snapshot(&pieces, self.selected_model_id());
                    let had_store_baseline = self
                        .game_outfit_history
                        .lock()
                        .ok()
                        .is_some_and(|history| !history.is_empty());
                    if snapshot.store_preview || had_store_baseline {
                        let delta = self
                            .game_outfit_history
                            .lock()
                            .ok()
                            .and_then(|history| best_outfit_delta(&history, &snapshot));
                        match delta {
                            Some(OutfitDelta::Same) => {
                                return nonzero_look(self.merge_current.load(Relaxed))
                                    .or_else(|| nonzero_look(ours));
                            }
                            Some(OutfitDelta::Apply(patch)) => {
                                if let Some(look) =
                                    self.apply_outfit_patch_to_current(patch, Some(&pieces))
                                {
                                    snapshot.store_preview = true;
                                    if let Ok(mut history) = self.game_outfit_history.lock() {
                                        remember_outfit_snapshot(&mut history, snapshot);
                                    }
                                    return Some(look);
                                }
                                return nonzero_look(self.merge_current.load(Relaxed))
                                    .or_else(|| nonzero_look(ours));
                            }
                            None => {
                                if snapshot.store_preview {
                                    // Entering a shop emits the complete hidden base before an item
                                    // is previewed. Keep the currently visible outfit and remember
                                    // that base so the next preview can be projected onto it.
                                    // A new marked base also replaces an unfinished old sequence.
                                    if let Ok(mut history) = self.game_outfit_history.lock() {
                                        if !history.is_empty() {
                                            history.clear();
                                        }
                                        remember_outfit_snapshot(&mut history, snapshot);
                                    }
                                    return nonzero_look(self.merge_current.load(Relaxed))
                                        .or_else(|| nonzero_look(ours));
                                }
                                // A non-store outfit that cannot be expressed as a small preview
                                // delta ends the shop sequence and takes the authoritative
                                // full-outfit path below.
                                if let Ok(mut history) = self.game_outfit_history.lock() {
                                    history.clear();
                                }
                            }
                        }
                    } else if let Ok(mut history) = self.game_outfit_history.lock() {
                        // A normal wardrobe/outfit record ends the current store preview
                        // sequence. Stale preview bases must not be compared with a later visit.
                        history.clear();
                    }
                }
            }
            // A live-selected or recorded model must never display a game clothing record by
            // itself: wardrobe and story records commonly contain garments without the selected
            // model's head/body. Always compose those garments over the stable model baseline.
            if self.selected_model_needs_original_clothes_base() {
                // The aftermarket body is a fixed complete model (Notably Mandy), while the game's
                // native wardrobe still submits each click as a short burst of intermediate looks.
                // Debounce those local bursts before either composing them or passing them through.
                if local_request
                    && self.merge_current.load(Relaxed) != 0
                    && settings::lucia_clothes()
                    && !settings::fixed_preset()
                    && settings::wardrobe(0) != Wardrobe::Off
                    && !self.naked.load(Relaxed)
                {
                    let id = mem::u32(appearance as usize).unwrap_or(0);
                    if let Some(pieces) = look_pieces(appearance) {
                        self.queue_wardrobe_request(id, filed, &pieces, appearance);
                    }
                    return nonzero_look(self.merge_current.load(Relaxed))
                        .or_else(|| nonzero_look(ours));
                }
                let selected_body = self
                    .merge_base
                    .lock()
                    .ok()
                    .map(|held| held.clone())
                    .unwrap_or_default();
                if let Some(pieces) = look_pieces(appearance) {
                    if incoming_is_complete_selected_body(
                        &pieces,
                        &selected_body,
                        settings::custom_model().is_some(),
                    ) {
                        self.clear_original_clothes_retry();
                        let id = mem::u32(appearance as usize).unwrap_or(0);
                        let filed = mem::u32(appearance as usize + 4).unwrap_or(0);
                        let first = self.merge_said.lock().is_ok_and(|mut said| {
                            let fresh = !said.contains(&(id, filed)) && said.len() < 4096;
                            if fresh {
                                said.push((id, filed));
                            }
                            fresh
                        });
                        if first {
                            say(format_args!(
                                "{} wears: complete native outfit {id:#010x}:{filed:#010x} already carries the fixed model body; passed through unchanged",
                                self.name
                            ));
                        }
                        return None;
                    }
                }
                return self.clothes_merged(appearance, true).or_else(|| {
                    let current = self.merge_current.load(Relaxed);
                    if current != 0 {
                        Some(current as u64)
                    } else {
                        (ours != 0).then_some(ours as u64)
                    }
                });
            }
            let mode = settings::wardrobe(self.index);
            if mode != Wardrobe::Off {
                let pieces = look_pieces(appearance);
                // Lucia's own body in it: put together from nothing for Lucia herself.
                let hers = self.index == 0 && pieces.as_ref().is_some_and(|p| lucias_body(p));
                // The guard: an outfit of the game's that holds neither Lucia's own body nor
                // at least half of the pieces of the look the lead wears has no body to show
                // (seen 2026-12-05: 20 to 23 pieces, drawn as floating clothes). It is not let
                // through; the worn look is put on in its place.
                let (held, of) = pieces.as_ref().map_or((0, 0), |p| self.of_worn(p));
                // Two thirds since alpha 1.1 (0.6.2 had three quarters, 0.5.1 a half). Every
                // outfit seen without a body held 60% of the worn look's pieces or fewer (21 of
                // Vicki's 35, 15 of Raul's 26), every whole one 77% or more (27 of 35, with the
                // save's clothes in place of some of hers): two thirds leaves room both ways.
                // With the files asked for early (`ready_early`) the game should no longer
                // hand such an outfit over at a load at all; this stays for what is left.
                // An outfit the game put together on a Lucia's-clothes look (seen 2026-12-08: 25
                // of the worn look's 39, the prison clothes on Mandy's body) holds that body.
                let on_merged = pieces.as_ref().is_some_and(|p| {
                    self.merge_base.lock().is_ok_and(|b| {
                        !b.is_empty()
                            && b.iter().filter(|x| p.contains(x)).count() * 3 >= b.len() * 2
                    })
                });
                if on_merged && !hers {
                    if let Some(look) = self.clothes_merged(appearance, true) {
                        return Some(look);
                    }
                }
                let bodiless =
                    pieces.is_some() && of > 0 && !hers && !on_merged && held * 3 < of * 2;
                let through = match mode {
                    Wardrobe::On => !bodiless,
                    _ => !hers && !bodiless,
                };
                if through {
                    return None;
                }
                if bodiless {
                    let id = mem::u32(appearance as usize).unwrap_or(0);
                    if let Ok(mut said) = GUARDED.lock() {
                        if !said.contains(&(id, filed)) && said.len() < 4096 {
                            said.push((id, filed));
                            say(format_args!(
                                "{} wears: the game's outfit id {id:#010x} filed {filed:#010x} holds no body ({held} of the worn look's {of} pieces): the worn look is put on in its place",
                                self.name
                            ));
                        }
                    }
                }
            }
        }
        // A look of kind 1 is one piece the game adds on top of what the ped wears, not an
        // outfit: its id and filed hash are the piece's component and variant (read on
        // 2026-12-06: c23382aa:79928467 and ee2e4ae4:79928467 while a stash bag was carried,
        // asked for some ten times a second; b991af9e:44e21c90 after a grenade, 2026-12-02).
        // It is left to the game. Every version up to alpha 1.1 put the whole worn look in its
        // place: the bag's straps did not show, and a lead in an outfit of the game's wardrobe
        // was back in the character's plain look and hair ("picking up a bag or using
        // parachute/body armour causes the clothes to change back", reported 2026-12-06).
        if mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 1) {
            let id = mem::u32(appearance as usize).unwrap_or(0);
            if let Ok(mut said) = GUARDED.lock() {
                if !said.contains(&(id, filed)) && said.len() < 4096 {
                    said.push((id, filed));
                    say(format_args!("{} wears: a piece the game adds by itself ({id:08x}:{filed:08x}, a look of kind 1) is left to the game", self.name));
                }
            }
            return None;
        }
        if filed as usize == self.filed.load(Relaxed) {
            return None;
        }
        // An outfit of Lucia's own: her clothes on the character's body, if that can be made;
        // else the character's look, as before.
        self.clothes_merged(appearance, false)
            .or_else(|| nonzero_look(self.look.load(Relaxed)))
    }

    /// Apply one kind-1 shop/wardrobe layer over the look that is visibly active right now.
    /// This must never rebuild from the selected model's untouched source look: doing so would
    /// discard the current preset, original clothes or an earlier single-item purchase.
    fn kind_one_added_to_current(&self, appearance: u64) -> Option<u64> {
        let added = vec![(
            mem::u32(appearance as usize)?,
            mem::u32(appearance as usize + 4)?,
        )];
        self.apply_outfit_patch_to_current(
            OutfitPatch {
                added,
                removed: Vec::new(),
                replace_tail: 0,
                tail_added: Vec::new(),
                preserve_visible_appearance: true,
            },
            None,
        )
    }

    /// Apply a small shop delta to the outfit that is visibly active right now. The selected
    /// model's untouched base supplies the physical identity, while the current composed look
    /// supplies all other clothes, hair, make-up and accessories that the purchase did not alter.
    fn apply_outfit_patch_to_current(
        &self,
        patch: OutfitPatch,
        incoming_outfit: Option<&Pieces>,
    ) -> Option<u64> {
        let selected_id = self.selected_model_id();
        let model_filed = self.current_model_filed();
        let preferred = if settings::wardrobe_preset() {
            self.wardrobe_look.load(Relaxed)
        } else if settings::native_preset() {
            self.look.load(Relaxed)
        } else {
            self.merge_current.load(Relaxed)
        };
        let owner_look = if preferred >= 0x1_0000 && look_pieces(preferred as u64).is_some() {
            preferred
        } else {
            self.merge_current.load(Relaxed)
        };

        let mut owner_pieces = if owner_look >= 0x1_0000 {
            look_pieces(owner_look as u64)?
        } else {
            self.wearing_pieces
                .lock()
                .ok()
                .map(|held| held.clone())
                .filter(|held| !held.is_empty())
                .or_else(|| self.current_composition_pieces().ok())?
        };
        if owner_pieces.is_empty() {
            return nonzero_look(owner_look)
                .or_else(|| nonzero_look(self.merge_current.load(Relaxed)));
        }
        let replaced_tail = remove_patch_sources(&mut owner_pieces, selected_id, &patch);
        let (mut base, mut current_appearance, mut clothing) =
            split_guest_layers_for_character(&owner_pieces, selected_id);
        let stable = self
            .merge_base
            .lock()
            .ok()
            .map(|held| held.clone())
            .filter(|held| {
                !held.is_empty()
                    && held
                        .iter()
                        .filter(|(component, _)| !is_guest_garment(*component))
                        .all(|piece| owner_pieces.contains(piece))
            })
            .map(|mut held| {
                held.retain(|(component, _)| !is_guest_garment(*component));
                held
            })
            .unwrap_or_default();
        if !stable.is_empty() {
            base = stable;
            current_appearance
                .retain(|(component, _)| !base.iter().any(|(body, _)| body == component));
        }
        if base.is_empty() {
            return nonzero_look(owner_look)
                .or_else(|| nonzero_look(self.merge_current.load(Relaxed)));
        }
        let model_baseline = self
            .model_appearance
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        if !patch.preserve_visible_appearance {
            if let Some(incoming) = incoming_outfit {
                let incoming_owned =
                    outfit_owned_appearance(incoming, &model_baseline, selected_id);
                let previous_owned = self
                    .game_outfit_appearance
                    .lock()
                    .ok()
                    .map(|held| held.clone())
                    .unwrap_or_default();
                let obsolete: Pieces = previous_owned
                    .into_iter()
                    .filter(|piece| !incoming_owned.contains(piece))
                    .collect();
                restore_previous_outfit_appearance(
                    &mut current_appearance,
                    &obsolete,
                    &model_baseline,
                    true,
                );
            }
        }
        if !merge_outfit_patch_layers(
            &mut current_appearance,
            &mut clothing,
            &owner_pieces,
            &patch,
            replaced_tail,
            patch.preserve_visible_appearance,
        ) {
            return nonzero_look(owner_look)
                .or_else(|| nonzero_look(self.merge_current.load(Relaxed)));
        }
        let owned_candidates = if incoming_outfit.is_some() && !patch.preserve_visible_appearance {
            outfit_owned_appearance(
                incoming_outfit.unwrap_or(&patch.added),
                &model_baseline,
                selected_id,
            )
        } else {
            patch.added.clone()
        };
        let order = self.inherited_model_order(&owner_pieces);
        let source_filed = mem::u32(owner_look.saturating_add(4)).unwrap_or(0);
        let filed = destination_filed(model_filed, source_filed);
        let all = merge_inherited_model_order(&order, &base, &current_appearance, &clothing);
        let version = patch_version(&patch, replaced_tail);
        let composed = self.compose_cached(&all, filed, version, &base);
        let Some(look) = composed.look else {
            return nonzero_look(owner_look)
                .or_else(|| nonzero_look(self.merge_current.load(Relaxed)));
        };
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = all.clone();
        }
        if let Ok(mut held) = self.merge_base.lock() {
            *held = base;
        }
        let appearance_for_tracking = current_appearance.clone();
        if let Ok(mut held) = self.merge_appearance.lock() {
            *held = current_appearance;
        }
        self.remember_game_outfit_layers(&appearance_for_tracking, &owned_candidates);
        self.merge_appearance_ready.store(true, Relaxed);
        if owner_look < 0x1_0000 || owner_pieces.is_empty() {
            self.remember_model_order(&all);
        }
        self.clear_saved_outfit_cache();
        self.merge_current.store(look, Relaxed);
        // Mark this as a mod-owned composition so the dress hook never calls the game's file
        // loader on the produced look. Repeated loader submissions on a composed look have
        // previously hit the game's duplicate-initialization guard.
        let key_item = patch.added.first().copied().unwrap_or((0, 0));
        self.remember_made_look((key_item.0, key_item.1, owner_look as u64), look);
        self.remember_player_look(look as u64);
        if settings::fixed_preset() {
            self.remember_user_look(look as u64);
            settings::select_user_preset();
            self.preset_once.store(true, Relaxed);
            self.cancel_delayed_applications();
            say(format_args!(
                "{} wears: single-item shop patch {} was composed over the active preset and released its lock",
                self.name,
                if patch.added.len() == 1 {
                    format!("{}:{:#010x}", key_item.0, key_item.1)
                } else {
                    format!("{} items", patch.added.len())
                }
            ));
        } else if replaced_tail > 0 || patch.added.len() > 1 {
            say(format_args!(
                "{} wears: shop delta composed over the visible outfit: added {}, removed {}, displaced tail {}",
                self.name,
                shown(&patch.added),
                shown(&patch.removed),
                replaced_tail
            ));
        }
        Some(look as u64)
    }

    /// "Lucia's clothes": for an outfit with Lucia's own body in it, a look put together by the
    /// game's composer from the pieces of the look the lead wears (the character's body and
    /// clothes) and then the outfit's pieces without Lucia's body parts, as the game's wardrobe
    /// adds a garment to what a ped wears. Kept until another outfit is asked for or a session
    /// starts. `None`: off, not such an outfit, or it could not be made.
    /// `rebuilt`: an outfit the game put together on such a look (it holds the character's body
    /// and may hold Lucia's hair back, seen 2026-12-08): made again the same way.
    fn clothes_merged(&self, appearance: u64, rebuilt: bool) -> Option<u64> {
        let (id, filed) = (
            mem::u32(appearance as usize)?,
            mem::u32(appearance as usize + 4)?,
        );
        let pieces = look_pieces(appearance)?;
        self.clothes_merged_from_parts(id, filed, pieces, rebuilt, true)
    }

    fn clothes_merged_from_parts(
        &self,
        id: u32,
        filed: u32,
        pieces: Pieces,
        rebuilt: bool,
        queue_if_unready: bool,
    ) -> Option<u64> {
        if self.index != 0
            || self.merge_hold.load(Relaxed)
            || !settings::lucia_clothes()
            || settings::fixed_preset()
            || settings::wardrobe(0) == Wardrobe::Off
            || self.skin_worn.load(Relaxed)
        {
            return None;
        }
        // The worn look's id and filed hash: another lucia_look makes the outfit again.
        let worn = mem::u64(self.look.load(Relaxed)).unwrap_or(0);
        let key = (id, filed, worn);
        let requested_clothing = clothing_part(&pieces, ClothingPart::Whole);
        if !rebuilt && !lucias_body(&pieces) {
            return None;
        }
        // Rebuild from the selected model's stable physical identity and the player's independent
        // appearance baseline. Re-splitting the transient guest composition here misclassified a
        // live/custom model as fixed Mandy and let the game's clothing-only record replace its
        // head and hair, which showed up as a black/missing face after returning from a preset.
        let (base, mut current_appearance, _, _, model_filed, selected_pieces) = match self
            .current_composition_layers()
        {
            Ok(layers) => {
                self.clear_original_clothes_retry();
                layers
            }
            Err(_) => {
                if queue_if_unready
                    && self.queue_original_clothes_retry(id, filed, &pieces, rebuilt)
                {
                    say(format_args!(
                            "{} wears: original Lucia outfit {id:#010x}:{filed:#010x} queued until the selected model finishes loading",
                            self.name
                        ));
                }
                return None;
            }
        };

        // A composed outfit carries the complete current appearance. Its body/head pieces are
        // discarded, while every non-clothing appearance layer is carried over. If an older or
        // partial record has no appearance at all, retain the player's current one.
        let requested_appearance = split_requested_appearance_for_character(&pieces, "lucia");
        if !requested_appearance.is_empty() {
            let previous_owned = self
                .game_outfit_appearance
                .lock()
                .ok()
                .map(|held| held.clone())
                .unwrap_or_default();
            let model_baseline = self
                .model_appearance
                .lock()
                .ok()
                .map(|held| held.clone())
                .unwrap_or_default();
            restore_previous_outfit_appearance(
                &mut current_appearance,
                &previous_owned,
                &model_baseline,
                false,
            );
        }
        // The selected model owns the physical base. Her original game outfit contributes its
        // clothes, hair, make-up, tattoos and accessories through the same merge for every fixed
        // and recorded model. In particular, never take the earlier "native clothing match"
        // shortcut here: it returned a complete Mandy/Vicki-looking look and silently discarded
        // Lucia's requested hairstyle and make-up even when the garment hashes happened to match.
        let appearance = merge_lucia_clothes_appearance(&current_appearance, &requested_appearance);
        let presentation = self.known_model_presentation(&base, &current_appearance);
        let wearable = original_outfit_layers(&pieces, &presentation, &requested_appearance);
        let extra_layers = wearable
            .iter()
            .filter(|piece| !requested_clothing.contains(piece))
            .count();
        if base.is_empty() {
            return None;
        }
        // Commit tracking only after the composer (or its exact cache hit) succeeds. Updating it
        // before a busy/failed compose made the next retry clean up layers for an outfit that was
        // never shown, which could remove the selected model's hair or current garments.
        let commit_merged_state = || {
            if let Ok(mut held) = self.merge_base.lock() {
                *held = base.clone();
            }
            if !requested_appearance.is_empty() {
                // The native wardrobe/shop record is authoritative for removable accessories.
                // The dress hook sees this composed output as `merge_current`, so its normal
                // remember_player_look update intentionally skips this result.
                self.remember_game_outfit_layers(&appearance, &requested_appearance);
                if let Ok(mut held) = self.merge_appearance.lock() {
                    *held = appearance.clone();
                }
                self.merge_appearance_ready.store(true, Relaxed);
            }
        };
        // The body comes from the currently selected model, while `filed` was read from the
        // incoming Lucia outfit record. Composing the selected model's components under Lucia's
        // archive produced a look containing the right hashes but without the selected model's
        // head/skin/body meshes (for example Vicki appeared as hair, dress, teeth and shoes).
        // Always file the result under the destination model that owns the body layers.
        let destination_filed = destination_filed(model_filed, filed);
        let order = self.inherited_model_order(&selected_pieces);
        let all = merge_inherited_model_order(&order, &base, &appearance, &wearable);
        let signature = merge_signature(&all, destination_filed, worn);
        let stale = self.merge_stale.load(Relaxed);
        if !stale
            && self.merge_failed.lock().is_ok_and(|failed| {
                failed
                    .iter()
                    .any(|(key, at)| *key == signature && at.elapsed() < MERGE_FAILURE_BACKOFF)
            })
        {
            return None;
        }
        let cached = if stale {
            None
        } else {
            self.merge_by_pieces.lock().ok().and_then(|made| {
                made.iter()
                    .find(|entry| entry.0 == signature)
                    .map(|entry| entry.1)
            })
        };
        if let Some(look) = cached {
            commit_merged_state();
            self.remember_made_look(key, look);
            return Some(look as u64);
        }
        let compose_started = std::time::Instant::now();
        let (look, count, busy) = self.compose(&all, destination_filed);
        let compose_ms = compose_started.elapsed().as_millis();
        let out = look.map_or([0u8; 12], |l| {
            let mut b = [0u8; 12];
            mem::bytes(l, &mut b);
            b
        });
        let made = look.is_some();
        let first = self.merge_said.lock().is_ok_and(|mut s| {
            let new = !s.contains(&(id, filed)) && s.len() < 4096;
            if new {
                s.push((id, filed));
            }
            new
        });
        if first {
            let makeup = appearance.iter().filter(|p| zrox::is_makeup(p.0)).count();
            let tattoos = appearance.iter().filter(|p| zrox::is_tattoo(p.0)).count();
            if LOOK_DETAIL_LOGS.load(Relaxed) <= VERBOSE_LOOK_LOGS {
                say(format_args!(
                    "{} wears: Lucia clothes: outfit {id:#010x}:{filed:#010x} -> destination {destination_filed:#010x} has {} pieces, {} decoded clothing + {} native outfit/accessory layers; {} selected-model body layers + {} appearance layers + {} outfit layers composed in {} ms into {} pieces: {}; appearance: {}; outfit: {}",
                    self.name,
                    pieces.len(),
                    wearable.len(),
                    extra_layers,
                    base.len(),
                    appearance.len(),
                    wearable.len(),
                    compose_ms,
                    count,
                    if made { format!("the look made is {:02x?}", &out[..]) } else { "no look came of it, the worn look is put on".to_string() },
                    if appearance.is_empty() { "none".to_string() } else { format!("{makeup} makeup, {tattoos} tattoos, {}", shown(&appearance)) },
                    shown(&wearable)
                ));
            } else {
                say(format_args!(
                    "{} wears: Lucia clothes: {} layers composed in {} ms into {} pieces (details omitted after {} reads)",
                    self.name,
                    all.len(),
                    compose_ms,
                    count,
                    VERBOSE_LOOK_LOGS
                ));
            }
        }
        if !made && !busy {
            if let Ok(mut failed) = self.merge_failed.lock() {
                failed.retain(|(_, at)| at.elapsed() < MERGE_FAILURE_BACKOFF);
                if failed.len() < MAX_MERGE_CACHE {
                    failed.push((signature, std::time::Instant::now()));
                }
            }
        }
        let look = look?;
        commit_merged_state();
        self.remember_made_look(key, look);
        if let Ok(mut made) = self.merge_by_pieces.lock() {
            if made.len() < MAX_MERGE_CACHE {
                made.push((signature, look));
            }
        }
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.retain(|(key, _)| *key != signature);
        }
        Some(look as u64)
    }

    /// A look made by the game's composer from `pieces`, in that order (for one place, the
    /// game keeps the piece added last), and its count of pieces. `filed`: the hash given to
    /// a look the composer leaves without one.
    fn compose(&self, pieces: &[(u32, u32)], filed: u32) -> (Option<usize>, u32, bool) {
        if self.merge_busy.swap(true, Relaxed) {
            return (None, 0, true);
        }
        let c = composer();
        let mut out = Sixteen([0; 16]);
        let (place, blocks) = (Sixteen([0; 16]), [[0u8; 32]; 2]);
        let mut count = 0u32;
        // SAFETY: as in `base_skin`: on the game's own thread, under the game's lock for its
        // composer, with states that are ours.
        let mut produced_look = 0usize;
        unsafe {
            (c.lock)(c.the_lock);
            // Emptying a state does not remove its pieces, so each new outfit uses a fresh state.
            // At the cap, release the oldest state that is not the currently worn look, wardrobe
            // cache or naked look, and invalidate only the cache entries that pointed at it.
            if let Ok(mut states) = self.merge_states.lock() {
                if self.merge_stale.swap(false, Relaxed) {
                    for (s, _) in states.drain(..) {
                        (c.clear)(s);
                        (c.release)(s);
                    }
                    if let Ok(mut made) = self.merge_made.lock() {
                        made.clear();
                    }
                    if let Ok(mut mark) = self.local_reapply_mark.lock() {
                        *mark = None;
                    }
                    if let Ok(mut made) = self.merge_by_pieces.lock() {
                        made.clear();
                    }
                    if let Ok(mut failed) = self.merge_failed.lock() {
                        failed.clear();
                    }
                    self.naked_look.store(0, Relaxed);
                }
                if states.len() >= MAX_MERGE_STATES {
                    let protected = [
                        self.merge_current.load(Relaxed),
                        self.wardrobe_look.load(Relaxed),
                        self.naked_look.load(Relaxed),
                    ];
                    if let Some(position) = states
                        .iter()
                        .position(|(_, look)| !protected.contains(look))
                    {
                        let (old_state, old_look) = states.remove(position);
                        (c.clear)(old_state);
                        (c.release)(old_state);
                        if let Ok(mut made) = self.merge_made.lock() {
                            made.retain(|saved| saved.look != old_look);
                        }
                        if let Ok(mut mark) = self.local_reapply_mark.lock() {
                            mark.take_if(|(marked, _, _)| *marked == old_look);
                        }
                        if let Ok(mut made) = self.merge_by_pieces.lock() {
                            made.retain(|(_, look)| *look != old_look);
                        }
                        if let Ok(mut live) = self.live_models.lock() {
                            live.retain(|entry| entry.look != old_look);
                        }
                    }
                }
                let (mut fresh, mut reused) = (0u32, 0u8);
                if states.len() < MAX_MERGE_STATES {
                    (c.alloc)(&mut fresh, &mut reused, 1);
                }
                if fresh != 0 && fresh != u32::MAX {
                    (c.clear)(fresh);
                    for piece in pieces {
                        let pair = [piece.0, piece.1];
                        (c.add)(pair.as_ptr(), fresh, 0, 0);
                    }
                    let entry = (c.entry_of)(fresh) as usize;
                    if entry >= 0x1_0000 && mem::u32(entry + 4).is_some() {
                        if mem::u32(entry + 4) == Some(0) {
                            ((entry + 4) as *mut u32).write_unaligned(filed ^ 0x5a5a_0016);
                        }
                        count = mem::u32(entry + 0x4c).unwrap_or(0);
                        (c.recompute)(entry as u64);
                        (c.make)(
                            out.0.as_mut_ptr(),
                            entry as u64,
                            1,
                            place.0.as_ptr(),
                            blocks[0].as_ptr(),
                            blocks[1].as_ptr(),
                        );
                    }
                    if out.0[..8] == [0u8; 8] {
                        // A failed composition never produced a look, so its state can be given
                        // back at once instead of consuming one of the 64 slots for the session.
                        (c.clear)(fresh);
                        (c.release)(fresh);
                    } else {
                        let look: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                        look[..12].copy_from_slice(&out.0[..12]);
                        produced_look = look.as_ptr() as usize;
                        states.push((fresh, produced_look));
                    }
                }
            }
            (c.unlock)(c.the_lock);
        }
        self.merge_busy.store(false, Relaxed);
        if produced_look == 0 {
            return (None, count, false);
        }
        (Some(produced_look), count, false)
    }

    /// Compose an outfit once and reuse it for the same exact layers in this session. Every
    /// outfit/model/default path shares this cache instead of maintaining separate look caches.
    fn compose_cached(
        &self,
        pieces: &[(u32, u32)],
        filed: u32,
        version: u64,
        required_identity: &[(u32, u32)],
    ) -> CachedComposition {
        let signature = merge_signature(pieces, filed, version);
        let cached = if self.merge_stale.load(Relaxed) {
            None
        } else {
            self.merge_by_pieces.lock().ok().and_then(|made| {
                made.iter()
                    .find(|entry| entry.0 == signature)
                    .map(|entry| entry.1)
            })
        };
        if let Some(look) = cached {
            return CachedComposition {
                look: Some(look),
                count: 0,
                busy: false,
                from_cache: true,
            };
        }
        let (produced, count, busy) = self.compose(pieces, filed);
        let look = produced.filter(|look| {
            look_pieces(*look as u64)
                .is_some_and(|actual| composition_has_identity(&actual, required_identity))
        });
        if let Some(look) = look {
            if let Ok(mut made) = self.merge_by_pieces.lock() {
                if made.len() < MAX_MERGE_CACHE {
                    made.push((signature, look));
                }
            }
        }
        CachedComposition {
            look,
            count,
            busy,
            from_cache: false,
        }
    }

    /// "Naked" (`NAKED_KEY`, =): the character's look without any of its
    /// clothing, as the Modmee Character Editor's Naked switch takes clothes off (Z-ROX's
    /// tables: credit KLVS and Z-ROX). Made once a session.
    fn naked_made(&self) -> Option<u64> {
        let have = self.naked_look.load(Relaxed);
        if have != 0 && !self.merge_stale.load(Relaxed) {
            return Some(have as u64);
        }
        // Not in the tables but clothing to the game (Modmee's naked.inc).
        const MORE_CLOTHING: [u32; 3] = [0x016a_3a89, 0xd4e2_c10d, 0x0800_6a1c];
        let bare = restore_bare_details(
            self.wearing_pieces
                .lock()
                .ok()?
                .iter()
                .filter(|p| !zrox::is_wearable(p.0) && !MORE_CLOTHING.contains(&p.0))
                .copied()
                .collect(),
        );
        if bare.is_empty() {
            return None;
        }
        let filed = self.filed.load(Relaxed) as u32;
        let (look, count, _) = self.compose(&bare, filed);
        say(format_args!(
            "{} wears: naked: {} pieces of the worn look kept, no clothing: {}",
            self.name,
            count,
            if look.is_some() {
                "made"
            } else {
                "could not be made"
            }
        ));
        let look = look?;
        self.naked_look.store(look, Relaxed);
        Some(look as u64)
    }

    /// Keep the final appearance the game is applying to the local player. The 16 bytes are
    /// copied because the game's outfit storage may only live for the dress call.
    fn remember_player_look(&self, look: u64) {
        if look < 0x1_0000 || self.naked.load(Relaxed) {
            return;
        }
        // A kind-1 look is one piece added on top (a bag or armour), not the player's outfit.
        if mem::u8(look as usize + 8).is_some_and(|kind| kind & 0xf == 1) {
            return;
        }
        // A real game wardrobe/barber change (not one of our composed looks) becomes the new
        // appearance baseline, so later presets keep the player's newest hair and make-up.
        if self.merge_current.load(Relaxed) as u64 != look {
            if let Some(pieces) = look_pieces(look) {
                let selected_id = self.selected_model_id();
                let appearance = player_appearance_baseline(&pieces, selected_id);
                if !appearance.is_empty() {
                    self.remember_game_outfit_layers(&appearance, &appearance);
                    if let Ok(mut held) = self.merge_appearance.lock() {
                        *held = appearance;
                    }
                    self.merge_appearance_ready.store(true, Relaxed);
                }
            }
        }
        // The game just applied the authoritative local-player outfit. Refresh the clothing and
        // appearance baseline here as well, so a wardrobe, shop, story or accessory change made
        // outside the mod cannot leave later guest compositions using an old session look.
        self.note_pieces(look as usize, self.name);
        let mut bytes = [0u8; 16];
        if !mem::bytes(look as usize, &mut bytes) {
            return;
        }
        let Ok(mut saved) = self.naked_back.lock() else {
            return;
        };
        let stored = match *saved {
            Some(stored) => stored,
            None => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                let stored = fresh.as_ptr() as usize;
                *saved = Some(stored);
                stored
            }
        };
        // SAFETY: `stored` is a 16-byte allocation kept for this process, and `bytes` is ours.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), stored as *mut u8, bytes.len());
        }
    }

    fn saved_player_look(&self) -> usize {
        self.naked_back
            .lock()
            .ok()
            .and_then(|saved| *saved)
            .unwrap_or(0)
    }

    /// Keep a copy of the user's real outfit before a native Mandy preset hides it. The copy is
    /// kept in a separate allocation from "Naked"'s restore slot.
    fn remember_user_look(&self, look: u64) {
        self.remember_user_look_inner(look, true);
    }

    /// While a native preset stays on, keep the first outfit the game asks for and ignore later
    /// story/cutscene outfits. The explicit F7 capture replaces it when the user selects a new
    /// own outfit and enters the presets again.
    fn remember_user_look_once(&self, look: u64) {
        self.remember_user_look_inner(look, false);
    }

    fn remember_user_look_inner(&self, look: u64, replace: bool) {
        if look < 0x1_0000 {
            return;
        }
        let mut bytes = [0u8; 16];
        if !mem::bytes(look as usize, &mut bytes) {
            return;
        }
        let Ok(mut saved) = self.user_back.lock() else {
            return;
        };
        if saved.is_some() && !replace {
            return;
        }
        let stored = match *saved {
            Some(stored) => stored,
            None => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                let stored = fresh.as_ptr() as usize;
                *saved = Some(stored);
                stored
            }
        };
        // SAFETY: `stored` is a 16-byte allocation kept for this process, and `bytes` is ours.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), stored as *mut u8, bytes.len());
        }
    }

    fn saved_user_look(&self) -> usize {
        self.user_back
            .lock()
            .ok()
            .and_then(|saved| *saved)
            .unwrap_or(0)
    }

    /// Put the user's captured outfit back after leaving Mandy's native presets. A wardrobe
    /// outfit can still be waiting for its files, so the every-frame hook retries a refusal.
    fn restore_user_preset(&self) -> bool {
        let saved = self.saved_user_look();
        if saved == 0 {
            say(format_args!(
                "{} wears: no user outfit was captured yet; the wardrobe can now dress her again",
                self.name
            ));
            return false;
        }
        let done = self.dress_player(saved, "the user outfit saved before the fixed preset");
        self.preset_retry.store(if done { 0 } else { 60 }, Relaxed);
        done
    }

    /// Capture only the visible garments. Head, body, hair and make-up remain owned by the
    /// selected protagonist model, so one saved default outfit is portable between all four
    /// supported fixed models and cannot restore another character's face.
    fn current_default_outfit(&self) -> Result<settings::SavedOutfit, String> {
        let (_, _, clothing, _, model_filed, _) = self.current_composition_layers()?;
        if clothing.is_empty() {
            return Err("当前外观里没有可保存的衣服组件".into());
        }
        Ok(settings::SavedOutfit {
            filed: model_filed,
            pieces: clothing,
        })
    }

    /// Find a native look of the selected fixed model whose garment set equals the requested
    /// clothing. Native looks already contain the model's complete head, skin and body and have
    /// a valid outfit record/token, so they are safer than rebuilding those layers by hand.
    fn native_look_for_clothing(&self, clothing: &[(u32, u32)]) -> Option<usize> {
        if clothing.is_empty() || settings::custom_model().is_some() || settings::restore() {
            return None;
        }
        let key = settings::character(self.index).key;
        if key == 0 || self.other.load(Relaxed) != key {
            return None;
        }
        if !self.merge_stale.load(Relaxed) {
            if let Ok(cached) = self.native_clothing_match.lock() {
                if let Some((cached_key, cached_clothing, look)) = cached.as_ref() {
                    if *cached_key == key && same_clothing_set(cached_clothing, clothing) {
                        return Some(*look);
                    }
                }
            }
        }
        let model = lookup(key)?;
        let filed = mem::u32(model.record + RECORD_WARDROBE)?;
        let count = self
            .looks
            .load(Relaxed)
            .max(model_look_count(model, filed, None))
            .min(MOST_LOOKS);
        for index in 0..count {
            let (look, under) = look_of(model.number, index);
            if under != filed {
                continue;
            }
            let Some(pieces) = look_pieces(look.as_ptr() as u64) else {
                continue;
            };
            if !same_clothing_set(&clothing_part(&pieces, ClothingPart::Whole), clothing) {
                continue;
            }
            ask_files(model.number, look.as_ptr() as usize);
            let stored = Box::leak(Box::new(look));
            let pointer = stored.as_ptr() as usize;
            if let Ok(mut cache) = self.native_clothing_match.lock() {
                *cache = Some((key, clothing.to_vec(), pointer));
            }
            say(format_args!(
                "{} wears: native outfit match for {} on {}: look {index} (model {}), no composition needed",
                self.name,
                shown(clothing),
                settings::character(self.index).name,
                model.number
            ));
            return Some(pointer);
        }
        None
    }

    fn save_current_as_default(&self) -> Result<usize, String> {
        let saved = self.current_default_outfit()?;
        let count = saved.pieces.len();
        if settings::save_default_outfit(saved) {
            Ok(count)
        } else {
            Err("默认服装配置写入失败，原默认服装保持不变".into())
        }
    }

    /// Make the source archive of a native-derived player outfit resident before another model
    /// composes it. Asking only for the destination model's look is not enough: component hashes
    /// from Mandy's archive are silently omitted until Mandy's matching native look was requested.
    fn request_saved_outfit_source(&self, clothing: &[(u32, u32)]) -> bool {
        let Some(slot) = native_preset_slot_for_clothing(clothing) else {
            return true;
        };
        let Some(mandy) = roster::ALL.iter().find(|entry| entry.0 == "mandy") else {
            return true;
        };
        request_model(mandy.2);
        let Some(model) = lookup(mandy.2) else {
            self.wardrobe_retry_in(STARTUP_MODEL_RETRY_DELAY);
            return false;
        };
        let (look, _) = look_of(model.number, slot.min(settings::NATIVE_PRESET_SLOTS - 1));
        ask_files(model.number, look.as_ptr() as usize);
        true
    }

    /// Rebuild the persistent default clothes with the game's composer and apply them now.
    /// The currently selected model body and the player's current hair/make-up are retained.
    fn apply_default_outfit(&self) -> bool {
        let Some(saved) = settings::default_outfit() else {
            say(format_args!(
                "{} wears: no default outfit has been saved yet",
                self.name
            ));
            return false;
        };
        let saved_clothing = clothing_part(&saved.pieces, ClothingPart::Whole);
        if let Some(look) = self.native_look_for_clothing(&saved_clothing) {
            self.wardrobe_look.store(look, Relaxed);
            self.wardrobe_look_slot.store(DEFAULT_CACHE_SLOT, Relaxed);
            self.clear_wardrobe_retry();
            let done = self.dress_player(look, "the native saved default outfit");
            if !done {
                self.wardrobe_retry_in(std::time::Duration::from_millis(30));
            }
            return done;
        }
        let cached = self.wardrobe_look.load(Relaxed);
        if cached != 0
            && self.wardrobe_look_slot.load(Relaxed) == DEFAULT_CACHE_SLOT
            && !self.merge_stale.load(Relaxed)
        {
            return self.dress_player(cached, "the saved default outfit");
        }
        let (base, appearance, _, _, model_filed, selected_pieces) =
            match self.current_composition_layers() {
                Ok(layers) => layers,
                Err(reason) => {
                    self.wardrobe_retry_in(std::time::Duration::from_millis(80));
                    say(format_args!(
                        "{} wears: default outfit waits for the current model: {reason}",
                        self.name
                    ));
                    return false;
                }
            };
        // Preserve the selected model's stable physical identity and the player's current
        // appearance. Raw transient guest layers must not be carried into the player's own
        // outfit, or a borrowed source head/body can replace live/custom model parts.
        if base.is_empty() {
            self.wardrobe_retry_in(std::time::Duration::from_millis(80));
            return false;
        }
        let clothing = clothing_part(&saved.pieces, ClothingPart::Whole);
        if clothing.is_empty() {
            self.wardrobe_retry_in(std::time::Duration::from_millis(250));
            return false;
        }
        if !self.request_saved_outfit_source(&clothing) {
            return false;
        }
        let order = self.inherited_model_order(&selected_pieces);
        let all = merge_inherited_model_order(&order, &base, &appearance, &clothing);
        let filed = destination_filed(model_filed, saved.filed);
        say(format_args!(
            "{} wears: default outfit uses destination filed {filed:#010x} (selected {:#010x}, saved {:#010x}) with {} base + {} appearance + {} clothing layers",
            self.name,
            model_filed,
            saved.filed,
            base.len(),
            appearance.len(),
            clothing.len()
        ));
        let mut required = base.clone();
        required.extend(clothing.iter().copied());
        let composed = self.compose_cached(&all, filed, 0x4445_4641_554c_5401, &required);
        let Some(look) = composed.look else {
            self.wardrobe_retry_in(if composed.busy {
                std::time::Duration::from_millis(16)
            } else {
                std::time::Duration::from_millis(100)
            });
            return false;
        };
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = all;
        }
        self.merge_current.store(look, Relaxed);
        self.wardrobe_look.store(look, Relaxed);
        self.wardrobe_look_slot.store(DEFAULT_CACHE_SLOT, Relaxed);
        self.clear_wardrobe_retry();
        if !composed.from_cache {
            say(format_args!(
                "{} wears: default outfit rebuilt from {} saved clothing pieces ({} composed pieces)",
                self.name,
                saved.pieces.len(),
                composed.count
            ));
        }
        let done = self.dress_player(look, "the saved default outfit");
        if !done {
            self.wardrobe_retry_in(std::time::Duration::from_millis(30));
        }
        done
    }

    /// Resolve one of the four supported fixed models or one of the six saved custom slots to
    /// stable look pieces. The current player model is never replaced here; the composer applies
    /// this complete appearance to the already-safe player skeleton.
    fn full_look_for(&self, id: &str) -> Result<(Pieces, u32, usize, u32), String> {
        if id == "lucia" {
            if !self.known() || self.own_look.load(Relaxed) == 0 {
                return Err("原版露西亚模型记录尚未加载".into());
            }
            let model_look = self.own_look.load(Relaxed);
            let pieces = look_pieces(model_look as u64)
                .filter(|pieces| !pieces.is_empty())
                .ok_or_else(|| "原版露西亚外观仍在加载，请稍后重试".to_string())?;
            let record = self.record.load(Relaxed);
            return Ok((
                pieces,
                mem::u32(record + RECORD_WARDROBE).unwrap_or(0),
                model_look,
                self.number.load(Relaxed) as u32,
            ));
        }
        if let Some(row) = photos::by_id(id) {
            let Some(model) = lookup(row.key) else {
                request_model_outfit(row.key, row.index as u32);
                return Err("正在动态加载自定义模型，加载完成后会自动套用".to_string());
            };
            // Request the outfit before inspecting the transient model record. A model lookup can
            // exist before its saved look metadata has finished rebinding after streaming/save
            // eviction; returning early here used to leave the request unsent forever.
            request_model_outfit(row.key, row.index as u32);
            let look = exact_photo(row, model)
                .ok_or_else(|| "自定义模型与当前游戏版本校验不一致".to_string())?;
            let model_look = Box::leak(Box::new(look));
            let model_look_ptr = model_look.as_ptr() as usize;
            ask_files(model.number, model_look_ptr);
            // Always refresh the retained model/outfit reference. The Luau bridge coalesces
            // repeated requests and re-acquires the model if streaming or a save reload dropped
            // it, so a saved custom slot remains usable away from the scanned NPC.
            let Some(pieces) =
                look_pieces(model_look_ptr as u64).filter(|pieces| !pieces.is_empty())
            else {
                return Err("自定义模型外观仍在动态加载，完成后会自动套用".to_string());
            };
            return Ok((pieces, row.filed, model_look_ptr, model.number));
        }
        let character = roster::ALL
            .iter()
            .find(|entry| entry.0 == id)
            .ok_or_else(|| "主角列表中没有这个模型".to_string())?;
        let Some(model) = lookup(character.2) else {
            request_model_outfit(
                character.2,
                settings::look(self.index).min(MOST_LOOKS.saturating_sub(1)) as u32,
            );
            return Err("固定模型记录正在动态加载，完成后会自动套用".to_string());
        };
        let filed = mem::u32(model.record + RECORD_WARDROBE).unwrap_or(0);
        let count = model_look_count(model, filed, None).max(1);
        let index = settings::look(self.index).min(count - 1);
        let (look, filed) = look_of(model.number, index);
        let model_look = Box::leak(Box::new(look));
        let model_look_ptr = model_look.as_ptr() as usize;
        ask_files(model.number, model_look_ptr);
        request_model_outfit(character.2, index as u32);
        let Some(pieces) = look_pieces(model_look_ptr as u64).filter(|pieces| !pieces.is_empty())
        else {
            return Err("固定模型外观资源仍在加载，请再点一次".to_string());
        };
        Ok((pieces, filed, model_look_ptr, model.number))
    }

    /// Apply a complete target appearance live through the composer. This is the safe real-time
    /// path: it keeps the playable player record and systems, never mutates a model record while
    /// a ped using it is alive, and therefore avoids the complete-body hot-swap crash.
    fn invalidate_live_model(&self, id: &str) {
        if let Ok(mut live) = self.live_models.lock() {
            live.retain(|entry| entry.id != id);
        }
    }

    /// Restore all runtime state for a model composed earlier in this world session. The cache is
    /// invalidated together with game composer eviction and cleared on a new world session, so its
    /// look pointer cannot outlive the game-owned state that owns it.
    fn take_cached_live_model(&self, id: &str) -> Option<LiveModelComposition> {
        let cached = self
            .live_models
            .lock()
            .ok()?
            .iter()
            .find(|entry| entry.id == id)
            .cloned()?;
        if id == "lucia" {
            if !self.known() || self.own_look.load(Relaxed) == 0 {
                return None;
            }
            self.filed.store(0, Relaxed);
            self.look
                .store(self.own_look.load(Relaxed) as usize, Relaxed);
        } else {
            let key = selected_model_key(id)?;
            request_model_outfit(key, cached.model_outfit);
            self.sync_selected_model_cache(key)?;
        }
        if self.current_model_filed() != cached.filed {
            self.invalidate_live_model(id);
            return None;
        }
        if cached.look == 0 || look_pieces(cached.look as u64).is_none() {
            self.invalidate_live_model(id);
            return None;
        }
        // Cache the composition, not the game's residency. Switching to Mandy/Bailey/custom
        // models can stream the previous model's mesh archive out. Re-request its ordinary native
        // look before handing back the cached composed look; skipping this caused Vicki to show
        // only hair, dress and teeth after a cached model switch.
        ask_files(cached.model_number, cached.model_look);
        // This is part of the model identity, not just display state: `clothes_merged` includes it
        // in its cache key. Leaving a cached switch on the previous model's look made a Lucia
        // wardrobe request reuse the previous model's old composed clothes.
        self.look.store(cached.model_look, Relaxed);
        self.body_look.store(cached.model_look, Relaxed);
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = cached.pieces.clone();
        }
        self.remember_model_order(&cached.pieces);
        if let Ok(mut held) = self.merge_base.lock() {
            *held = cached.base.clone();
        }
        if let Ok(mut held) = self.merge_appearance.lock() {
            *held = cached.appearance.clone();
        }
        if let Ok(mut held) = self.model_appearance.lock() {
            *held = cached.appearance.clone();
        }
        if let Ok(mut held) = self.game_outfit_appearance.lock() {
            held.clear();
        }
        self.merge_appearance_ready.store(true, Relaxed);
        self.clear_saved_outfit_cache();
        self.merge_current.store(cached.look, Relaxed);
        Some(cached)
    }

    fn apply_full_look_live(&self, id: &str, what: &str) -> Result<bool, String> {
        if let Some(cached) = self.take_cached_live_model(id) {
            self.live_model_applied.store(true, Relaxed);
            self.clear_live_model_retry();
            // The look is cached, but its model mesh archive is not retained by the composer.
            // Give the explicit `ask_files` request above a few frames to restore residency instead
            // of handing the game a half-loaded model (hair/dress/teeth with no head or body).
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = Some((
                    cached.look,
                    std::time::Instant::now() + CACHED_MODEL_RELOAD_DELAY,
                    16,
                    self.model_generation_now(),
                ));
            }
            return Ok(false);
        }
        let (pieces, target_filed, model_look, model_number) = self.full_look_for(id)?;
        // A live switch back to Lucia must stop using the previous guest model's filing hash.
        // Keeping Vicki/Mandy's cached `filed` here makes the composer look for Lucia's parts in
        // the wrong wardrobe archive; the resulting look has the right model choice saved but
        // missing face/body layers in the current session.
        if id == "lucia" {
            self.filed.store(0, Relaxed);
            self.look
                .store(self.own_look.load(Relaxed) as usize, Relaxed);
        } else {
            // A custom slot's own row is authoritative for the archive that owns its body layers.
            // `current_model_filed()` can still describe the fixed model built for this session,
            // which is exactly the stale-destination bug that hid custom heads/bodies.
            self.filed.store(target_filed as usize, Relaxed);
        }
        if let Some(key) = selected_model_key(id) {
            self.sync_selected_model_cache(key);
        }
        self.look.store(model_look, Relaxed);
        self.body_look.store(model_look, Relaxed);
        let filed = target_filed;
        let (mut live_base, live_appearance, _) = split_guest_layers_for_character(&pieces, id);
        if live_base.is_empty() {
            live_base = pieces
                .iter()
                .filter(|(component, _)| !is_guest_garment(*component))
                .copied()
                .collect();
        }
        let version =
            0x4c49_5645_4d4f_4445 ^ id.bytes().fold(0u64, |a, b| a.wrapping_mul(131) ^ b as u64);
        let composed = self.compose_cached(&pieces, filed, version, &live_base);
        let Some(look) = composed.look else {
            return Err(if composed.busy {
                "游戏合成器正忙，请稍后重试".into()
            } else {
                format!("{what} 的完整外观合成失败，已保留当前外观")
            });
        };
        self.clear_live_model_retry();
        self.live_model_applied.store(true, Relaxed);
        if !composed.from_cache {
            say(format_args!(
                "{} live model: composed {} for {} ({} pieces, filed {:#010x})",
                self.name,
                what,
                self.selected_model_name(),
                composed.count,
                filed
            ));
        }
        if let Ok(mut live) = self.live_models.lock() {
            live.retain(|entry| entry.id != id);
            if live.len() >= 16 {
                live.remove(0);
            }
            let model_outfit = photos::by_id(id)
                .map(|row| row.index as u32)
                .unwrap_or_else(|| {
                    if id == "lucia" {
                        0
                    } else {
                        settings::look(self.index).min(MOST_LOOKS.saturating_sub(1)) as u32
                    }
                });
            live.push(LiveModelComposition {
                id: id.to_string(),
                look,
                model_look,
                model_number,
                model_outfit,
                filed,
                pieces: pieces.clone(),
                base: live_base.clone(),
                appearance: live_appearance.clone(),
            });
        }
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces.clone();
        }
        self.remember_model_order(&pieces);
        if let Ok(mut held) = self.merge_base.lock() {
            *held = live_base;
        }
        if let Ok(mut held) = self.merge_appearance.lock() {
            *held = live_appearance.clone();
        }
        if let Ok(mut held) = self.model_appearance.lock() {
            *held = live_appearance;
        }
        if let Ok(mut held) = self.game_outfit_appearance.lock() {
            held.clear();
        }
        self.merge_appearance_ready.store(true, Relaxed);
        self.clear_saved_outfit_cache();
        self.merge_current.store(look, Relaxed);
        let done = self.dress_player(look, what);
        if !done {
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = Some((
                    look,
                    std::time::Instant::now() + MERGE_RETRY_DELAY,
                    GUEST_MERGE_RETRIES,
                    self.model_generation_now(),
                ));
            }
        }
        Ok(done)
    }

    fn apply_custom_model_live(&self, slot: usize) -> Result<bool, String> {
        let id = photos::SLOTS
            .get(slot)
            .map(|row| row.0)
            .ok_or_else(|| "自定义模型槽不存在".to_string())?;
        if photos::get(slot).is_none() {
            return Err("这个自定义模型槽还没有保存模型".into());
        }
        self.apply_full_look_live(id, "the saved custom model")
    }

    /// Rebuild a saved mod-side wardrobe outfit with the game's composer. The INI stores
    /// component hashes, so this works after a restart; a failed attempt while the outfit's
    /// files are still loading is retried later rather than rebuilding every frame.
    fn apply_wardrobe_preset(&self, slot: usize) -> bool {
        let Some(saved) = settings::user_preset(slot) else {
            self.wardrobe_look.store(0, Relaxed);
            self.wardrobe_look_slot.store(0, Relaxed);
            self.clear_wardrobe_retry();
            say(format_args!(
                "{} wears: wardrobe preset {} is empty",
                self.name,
                slot + 1
            ));
            return false;
        };
        let cache_key = slot + 1;
        let cached = self.wardrobe_look.load(Relaxed);
        if cached != 0
            && self.wardrobe_look_slot.load(Relaxed) == cache_key
            && !self.merge_stale.load(Relaxed)
        {
            return self.dress_player(cached, "the selected mod wardrobe preset");
        }
        let selected_is_mandy =
            keeps_mandy_source_beauty(settings::character(self.index).id, settings::custom_model());
        let (base, appearance, _, _, model_filed, selected_pieces) =
            match self.current_composition_layers() {
                Ok(layers) => layers,
                Err(reason) => {
                    self.wardrobe_retry_in(std::time::Duration::from_millis(80));
                    say(format_args!(
                        "{} wears: wardrobe preset {} waits for the selected model: {}",
                        self.name,
                        slot + 1,
                        reason
                    ));
                    return false;
                }
            };
        let (pieces, required_identity) = if selected_is_mandy {
            let (base, _, _) =
                split_guest_layers_for_character(&saved.pieces, settings::character(self.index).id);
            (saved.pieces.clone(), base)
        } else {
            let clothing = clothing_part(&saved.pieces, ClothingPart::Whole);
            if clothing.is_empty() {
                self.wardrobe_retry_in(std::time::Duration::from_millis(250));
                return false;
            }
            if !self.request_saved_outfit_source(&clothing) {
                return false;
            }
            // Keep the selected model's body and the player's current hair/cosmetics. Only the
            // saved garments are transferred, which makes player wardrobe slots portable between
            // Mandy, Vicki, Lucia and the special protagonists.
            let order = self.inherited_model_order(&selected_pieces);
            let mut required = base.clone();
            required.extend(clothing.iter().copied());
            (
                merge_inherited_model_order(&order, &base, &appearance, &clothing),
                required,
            )
        };
        let filed = destination_filed(model_filed, saved.filed);
        let composed =
            self.compose_cached(&pieces, filed, 0x5741_5244_524f_4245, &required_identity);
        let Some(look) = composed.look else {
            self.wardrobe_look.store(0, Relaxed);
            self.wardrobe_look_slot.store(0, Relaxed);
            self.wardrobe_retry_in(if composed.busy {
                std::time::Duration::from_millis(16)
            } else {
                std::time::Duration::from_millis(250)
            });
            say(format_args!(
                "{} wears: wardrobe preset {} has {} pieces, but the game could not rebuild it yet ({}); it will be retried",
                self.name,
                slot + 1,
                saved.pieces.len(),
                if composed.busy {
                    "composer busy"
                } else {
                    "files may still be loading"
                }
            ));
            return false;
        };
        self.wardrobe_look.store(look, Relaxed);
        self.wardrobe_look_slot.store(cache_key, Relaxed);
        self.clear_wardrobe_retry();
        say(format_args!(
            "{} wears: wardrobe preset {} rebuilt from {} saved pieces ({} composer pieces output)",
            self.name,
            slot + 1,
            saved.pieces.len(),
            if composed.from_cache {
                0
            } else {
                composed.count
            }
        ));
        let done = self.dress_player(look, "the selected mod wardrobe preset");
        if done {
            self.clear_wardrobe_retry();
        } else {
            self.wardrobe_retry_in(std::time::Duration::from_millis(32));
        }
        done
    }

    fn clear_wardrobe_retry(&self) {
        if let Ok(mut due) = self.wardrobe_retry_due.lock() {
            *due = None;
        }
    }

    fn clear_merge_retry(&self) {
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
    }

    fn clear_guest_retry(&self) {
        if let Ok(mut pending) = self.guest_redo.lock() {
            *pending = None;
        }
    }

    fn clear_saved_outfit_cache(&self) {
        self.wardrobe_look.store(0, Relaxed);
        self.wardrobe_look_slot.store(0, Relaxed);
    }

    /// Start the new-session hold before the selected model is built. A short fallback still lets
    /// appearance-only modes apply their outfit if the game skips the complete-body build hook.
    fn begin_startup_settle(&self) {
        if let Ok(mut due) = self.startup_settle_due.lock() {
            *due = Some(std::time::Instant::now() + STARTUP_MODEL_FALLBACK_DELAY);
        }
        self.startup_build_seen.store(false, Relaxed);
    }

    /// The first complete-body build of this session is the exact point after which the old
    /// code composed too early. Re-anchor the deadline to that build and invalidate any look
    /// that the fallback may have made just before the hook arrived.
    fn arm_startup_settle_after_build(&self) {
        if self.startup_build_seen.swap(true, Relaxed) {
            return;
        }
        let armed = if let Ok(mut due) = self.startup_settle_due.lock() {
            if due.is_some() {
                *due = Some(std::time::Instant::now() + STARTUP_MODEL_BUILD_SETTLE_DELAY);
                true
            } else {
                false
            }
        } else {
            false
        };
        if !armed {
            return;
        }
        self.clear_saved_outfit_cache();
        self.clear_merge_retry();
        if let Ok(mut made) = self.merge_by_pieces.lock() {
            made.clear();
        }
        if let Ok(mut made) = self.merge_made.lock() {
            made.clear();
        }
        if let Ok(mut history) = self.game_outfit_history.lock() {
            history.clear();
        }
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
        self.clear_original_clothes_retry();
        say(format_args!(
            "{} startup: selected model was built; holding the first outfit rebuild for {} ms",
            self.name,
            STARTUP_MODEL_BUILD_SETTLE_DELAY.as_millis()
        ));
    }

    /// `None`: no startup hold. `Some(0)`: the model has settled and this is the fresh rebuild.
    /// `Some(remaining)`: automatic clothing/model work must wait.
    fn startup_settle_remaining(&self) -> Option<std::time::Duration> {
        let due = (*self.startup_settle_due.lock().ok()?)?;
        Some(due.saturating_duration_since(std::time::Instant::now()))
    }

    fn startup_settle_blocking(&self) -> bool {
        self.startup_settle_remaining()
            .is_some_and(|remaining| !remaining.is_zero())
    }

    fn delay_startup_settle(&self) {
        if let Ok(mut due) = self.startup_settle_due.lock() {
            if due.is_some() {
                *due = Some(std::time::Instant::now() + STARTUP_MODEL_RETRY_DELAY);
            }
        }
    }

    fn finish_startup_settle(&self) {
        if let Ok(mut due) = self.startup_settle_due.lock() {
            *due = None;
        }
        self.startup_build_seen.store(false, Relaxed);
    }

    fn clear_startup_settle(&self) {
        self.finish_startup_settle();
    }

    /// This panel action is itself the transition out of a fixed preset. Tell the next every-frame
    /// change detector not to restore a previously captured outfit over the new choice.
    fn mark_fixed_preset_override(&self) {
        if settings::fixed_preset() {
            self.preset_once.store(true, Relaxed);
        }
    }

    /// One deliberate panel choice supersedes every deferred transition, not only the most recent
    /// one. Without this, an old unloaded outfit, refused model, default-outfit rebuild, skin
    /// repair or naked retry can wake up later and overwrite the choice the player just made.
    fn cancel_delayed_applications(&self) {
        self.clear_guest_retry();
        self.clear_merge_retry();
        self.clear_original_clothes_retry();
        self.clear_wardrobe_retry();
        self.clear_saved_outfit_cache();
        self.preset_retry.store(0, Relaxed);
        self.naked_retry.store(0, Relaxed);
        self.skin_retry.store(0, Relaxed);
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.clear();
        }
    }

    /// The game's initial saved outfit often arrives while the selected model's startup settle is
    /// still running. It supersedes ordinary delayed retries, but must not erase the pending
    /// configured-default rebuild: otherwise a load would stop on the save's partial outfit and
    /// never apply the user's saved default clothes. Preserve only that one startup deadline.
    fn cancel_delayed_applications_for_game_request(&self) {
        let startup_outfit = self.startup_settle_remaining();
        self.cancel_delayed_applications();
        if let Some(remaining) = startup_outfit {
            self.wardrobe_retry_in(remaining);
        }
    }

    fn cancel_pending_transitions(&self) {
        self.cancel_delayed_applications();
        if let Ok(mut history) = self.game_outfit_history.lock() {
            history.clear();
        }
        self.clear_startup_settle();
        self.preset_once.store(false, Relaxed);
        self.preset_once_retry.store(0, Relaxed);
    }

    fn stable_appearance(&self, current: Pieces) -> Pieces {
        let mut held = self
            .merge_appearance
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !self.merge_appearance_ready.swap(true, Relaxed) {
            *held = current.clone();
            if let Ok(mut baseline) = self.model_appearance.lock() {
                *baseline = current;
            }
            if let Ok(mut owned) = self.game_outfit_appearance.lock() {
                owned.clear();
            }
        }
        held.clone()
    }

    fn remember_game_outfit_layers(&self, appearance: &Pieces, candidates: &Pieces) {
        let mut baseline = self
            .model_appearance
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        if baseline.is_empty() {
            baseline = self
                .session_model_presentation
                .lock()
                .ok()
                .map(|held| held.clone())
                .unwrap_or_default();
        }
        let selected_id = self.selected_model_id();
        let additions = outfit_owned_appearance(candidates, &baseline, selected_id);
        if let Ok(mut owned) = self.game_outfit_appearance.lock() {
            owned.retain(|piece| appearance.contains(piece) && !baseline.contains(piece));
            for piece in additions {
                if appearance.contains(&piece) && !owned.contains(&piece) {
                    owned.push(piece);
                }
            }
        }
    }

    /// Discard the current model pointers while preserving successful composer results from this
    /// session. Returning to a model/outfit pair that was already composed can then reuse its look
    /// immediately instead of allocating and building the same 35-39 layer composition again.
    fn reset_character_runtime(&self) {
        self.model_generation.fetch_add(1, Relaxed);
        self.cancel_pending_transitions();
        self.clear_wardrobe_request_state();
        if let Ok(mut worn) = self.wearing_pieces.lock() {
            worn.clear();
        }
        if let Ok(mut order) = self.model_order.lock() {
            order.clear();
        }
        if let Ok(mut base) = self.merge_base.lock() {
            base.clear();
        }
        if let Ok(mut appearance) = self.merge_appearance.lock() {
            appearance.clear();
        }
        if let Ok(mut appearance) = self.model_appearance.lock() {
            appearance.clear();
        }
        if let Ok(mut appearance) = self.game_outfit_appearance.lock() {
            appearance.clear();
        }
        if let Ok(mut made) = self.merge_made.lock() {
            made.clear();
        }
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
        self.clear_original_clothes_retry();
        self.merge_appearance_ready.store(false, Relaxed);
        // The active selected-model identity belongs to the previous generation too. Clearing it
        // prevents a delayed hook from matching `self.look` and passing an old model through before
        // the newly requested model has finished resolving on the game thread.
        self.other.store(0, Relaxed);
        self.photo_kind.store(0, Relaxed);
        self.other_number.store(NO_MODEL as usize, Relaxed);
        self.other_record.store(0, Relaxed);
        self.filed.store(0, Relaxed);
        self.looks.store(0, Relaxed);
        self.look.store(0, Relaxed);
        self.body_look.store(0, Relaxed);
        self.status.store(NOT_YET, Relaxed);
        // `merge_by_pieces` is keyed by the complete layer input and can be reused across model
        // clicks. Per-selection look IDs are cleared and additionally carry a generation tag so a
        // delayed hook from the previous model can never pass through as the current look.
        self.merge_stale.store(false, Relaxed);
        self.merge_current.store(0, Relaxed);
        self.body_asked.store(false, Relaxed);
        self.naked.store(false, Relaxed);
        self.naked_look.store(0, Relaxed);
        self.live_model_applied.store(false, Relaxed);
        self.live_model_retries.store(0, Relaxed);
        self.applying_look.store(false, Relaxed);
    }

    fn begin_live_model_application(&self, id: &str) {
        self.reset_character_runtime();
        self.invalidate_live_model(id);
        // Set intent before composing: if streaming files are not ready yet, the tick loop keeps
        // retrying this exact model instead of falling back to the legacy put_on/take path.
        self.live_model_applied.store(true, Relaxed);
    }

    fn clear_live_model_retry(&self) {
        self.live_model_retries.store(0, Relaxed);
    }

    fn schedule_live_model_retry(&self, startup: bool) -> bool {
        let attempt = self.live_model_retries.fetch_add(1, Relaxed);
        if attempt >= LIVE_MODEL_RETRY_LIMIT {
            self.clear_wardrobe_retry();
            return false;
        }
        let delay = if startup {
            STARTUP_MODEL_RETRY_DELAY
        } else {
            match attempt {
                0..=3 => LIVE_MODEL_RETRY_DELAY,
                4..=11 => std::time::Duration::from_millis(64),
                12..=23 => std::time::Duration::from_millis(128),
                _ => std::time::Duration::from_millis(250),
            }
        };
        self.wardrobe_retry_in(delay);
        true
    }

    /// A new game session releases and invalidates every game-owned composer state and all cached
    /// runtime look pointers. This is the only path that must erase the successful result caches.
    fn reset_session_runtime(&self) {
        self.reset_character_runtime();
        if let Ok(mut made) = self.merge_made.lock() {
            made.clear();
        }
        if let Ok(mut made) = self.merge_by_pieces.lock() {
            made.clear();
        }
        if let Ok(mut live) = self.live_models.lock() {
            live.clear();
        }
        if let Ok(mut matched) = self.native_clothing_match.lock() {
            // Outfit record pointers are owned by the game session that produced them. Reusing a
            // cached native match after reload made OUTFIT_RECORD_OF return null and retried the
            // same dead pointer dozens of times instead of applying the configured default.
            *matched = None;
        }
        if let Ok(mut held) = self.session_model_presentation.lock() {
            held.clear();
        }
        if let Ok(mut requested) = self.guest_source_requested.lock() {
            *requested = None;
        }
        if let Ok(mut requested) = self.guest_source_files_requested.lock() {
            *requested = None;
        }
        if let Ok(mut slots) = self.prefetch_slots.lock() {
            slots.clear();
        }
        if let Ok(mut models) = self.prefetch_models.lock() {
            models.clear();
        }
        self.prefetch_cursor.store(0, Relaxed);
        if let Ok(mut next) = self.prefetch_next_at.lock() {
            *next = None;
        }
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.clear();
        }
        if let Ok(mut said) = self.merge_said.lock() {
            said.clear();
        }
        self.merge_stale.store(true, Relaxed);
    }

    /// Fresh-install first world frame: immediately give back every game-owned composer state,
    /// not merely mark the cache stale for a later composition. Called only on the game thread.
    fn release_cached_model_states(&self) {
        self.reset_session_runtime();
        if let Ok(mut matched) = self.native_clothing_match.lock() {
            *matched = None;
        }
        if self.merge_busy.swap(true, Relaxed) {
            return;
        }
        if let Ok(mut states) = self.merge_states.lock() {
            if !states.is_empty() {
                let c = composer();
                // SAFETY: game-thread call, using the game's composer lock and states allocated by
                // this module. Every live pointer/cache entry was invalidated above.
                unsafe {
                    (c.lock)(c.the_lock);
                    for (state, _) in states.drain(..) {
                        (c.clear)(state);
                        (c.release)(state);
                    }
                    (c.unlock)(c.the_lock);
                }
            }
        }
        self.merge_busy.store(false, Relaxed);
    }

    /// The player model is ready for a composed clothing look. Lucia has no second-character
    /// look to take, but her native player record is still a valid composition base.
    fn composition_ready(&self) -> bool {
        if settings::character(self.index).key == 0 {
            self.known()
        } else {
            self.wearing()
        }
    }

    /// Keep the first complete model presentation resolved in this world session. Later live
    /// switches change the visible model but not the ped record the game uses to compose a
    /// wardrobe/save outfit, so this is the baseline that must be removed before transferring only
    /// the requested Lucia outfit layers.
    fn remember_session_model_presentation(&self, base: &[(u32, u32)], appearance: &[(u32, u32)]) {
        if self.index != 0 {
            return;
        }
        if let Ok(mut held) = self.session_model_presentation.lock() {
            if held.is_empty() {
                held.extend_from_slice(base);
                for &piece in appearance {
                    if !held.contains(&piece) {
                        held.push(piece);
                    }
                }
            }
        }
    }

    /// Every model-native presentation known in this session, including the session-start ped and
    /// any fixed/custom models visited live. Incoming outfits carry those layers alongside the
    /// actual wardrobe contribution; subtracting them avoids both duplicate imports and filtering
    /// out original Lucia clothing hashes that are absent from our static classification tables.
    fn known_model_presentation(
        &self,
        current_base: &[(u32, u32)],
        current_appearance: &[(u32, u32)],
    ) -> Pieces {
        let mut known = self
            .session_model_presentation
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        for &piece in current_base.iter().chain(current_appearance.iter()) {
            if !known.contains(&piece) {
                known.push(piece);
            }
        }
        if let Ok(live) = self.live_models.lock() {
            for entry in live.iter() {
                for &piece in entry.base.iter().chain(entry.appearance.iter()) {
                    if !known.contains(&piece) {
                        known.push(piece);
                    }
                }
            }
        }
        known
    }

    /// Filing hash of the model currently standing in for this lead. `take` caches it for guest
    /// models; Lucia's native model keeps it in her record instead.
    fn current_model_filed(&self) -> u32 {
        if self.index == 0 {
            let selected_id = self.selected_model_id();
            if selected_id == "lucia" {
                let record = self.record.load(Relaxed);
                return if record == 0 {
                    0
                } else {
                    mem::u32(record + RECORD_WARDROBE).unwrap_or(0)
                };
            }
            if let Some(row) = photos::by_id(selected_id) {
                return row.filed;
            }
            if let Some(key) = selected_model_key(selected_id) {
                if let Some(model) = lookup(key) {
                    if let Some(filed) =
                        mem::u32(model.record + RECORD_WARDROBE).filter(|f| *f != 0)
                    {
                        return filed;
                    }
                }
                // A newly selected fixed model that is not resident must not inherit the previous
                // model's archive hash. Falling back to the source keeps composition valid until
                // `full_look_for` reports the new model as still loading.
                if self.other.load(Relaxed) != key {
                    return 0;
                }
            }
        }
        let cached = self.filed.load(Relaxed) as u32;
        if cached != 0 {
            return cached;
        }
        let record = self.record.load(Relaxed);
        if record == 0 {
            0
        } else {
            mem::u32(record + RECORD_WARDROBE).unwrap_or(0)
        }
    }

    /// Pieces of the model currently selected. The dress hook refreshes this from every local
    /// player outfit; a newly selected Lucia starts from her own native default look before that
    /// first hook arrives.
    fn current_composition_pieces(&self) -> Result<Pieces, String> {
        if let Ok(worn) = self.wearing_pieces.lock() {
            if !worn.is_empty() {
                return Ok(worn.clone());
            }
        }
        let look = if settings::character(self.index).key == 0 {
            self.known();
            self.own_look.load(Relaxed)
        } else {
            self.look.load(Relaxed)
        };
        look_pieces(look as u64)
            .filter(|pieces| !pieces.is_empty())
            .ok_or_else(|| {
                format!(
                    "{} 的身体和当前外观尚未读取完成，请等人物完整显示后再试",
                    settings::character(self.index).name
                )
            })
    }

    /// Physical identity, freely editable appearance and current clothing, all taken from the
    /// selected model rather than from Mandy's fixed tables. Unknown model identity layers fall
    /// back to their non-garment components, which keeps newly added cs_* characters usable.
    #[allow(clippy::type_complexity)]
    fn current_composition_layers(
        &self,
    ) -> Result<(Pieces, Pieces, Pieces, bool, u32, Pieces), String> {
        if self.index == 0
            && (settings::custom_model().is_some()
                || self.live_model_applied.load(Relaxed)
                || settings::character(self.index).key != 0)
        {
            // Never derive the base from the live ped's record here. With body: theirs that
            // record remains the complete model built at session start (often Mandy) even after
            // a live switch to Vicki/Bailey/a custom slot. Resolve the selected model's own
            // source look directly every time instead.
            let selected_id = self.selected_model_id();
            let (pieces, model_filed, _, _) = self.full_look_for(selected_id)?;
            self.remember_model_order(&pieces);
            let (mut base, appearance, _) = split_guest_layers_for_character(&pieces, selected_id);
            if base.is_empty() {
                base = pieces
                    .iter()
                    .filter(|(component, _)| !is_guest_garment(*component))
                    .copied()
                    .collect();
            }
            let clothing = clothing_part(&pieces, ClothingPart::Whole);
            if base.is_empty() {
                return Err("当前模型的身体基础层尚未读取完成".into());
            }
            self.remember_session_model_presentation(&base, &appearance);
            return Ok((
                base,
                self.stable_appearance(appearance),
                clothing,
                keeps_mandy_source_beauty(selected_id, settings::custom_model()),
                model_filed,
                pieces,
            ));
        }
        let pieces = self.current_composition_pieces()?;
        let model_filed = self.current_model_filed();
        let selected_id = settings::character(self.index).id;
        let selected_is_mandy = keeps_mandy_source_beauty(selected_id, settings::custom_model());
        let (mut base, mut appearance, clothing) =
            split_guest_layers_for_character(&pieces, selected_id);
        let stable = self
            .merge_base
            .lock()
            .ok()
            .map(|mut current| {
                current.retain(|(component, _)| !is_guest_garment(*component));
                current.clone()
            })
            .unwrap_or_default();
        if !stable.is_empty() {
            base = stable;
            appearance.retain(|(component, _)| !base.iter().any(|(body, _)| body == component));
        }
        if base.is_empty() {
            base = pieces
                .iter()
                .filter(|(component, _)| !is_guest_garment(*component))
                .copied()
                .collect();
        }
        if base.is_empty() {
            return Err(format!(
                "{} 的身体基础层尚未读取完成，请等人物完整显示后再试",
                settings::character(self.index).name
            ));
        }
        self.remember_session_model_presentation(&base, &appearance);
        Ok((
            base,
            self.stable_appearance(appearance),
            clothing,
            selected_is_mandy,
            model_filed,
            pieces,
        ))
    }

    fn wardrobe_retry_in(&self, delay: std::time::Duration) {
        if let Ok(mut due) = self.wardrobe_retry_due.lock() {
            *due = Some(std::time::Instant::now() + delay);
        }
    }

    fn take_due_wardrobe_retry(&self) -> bool {
        let Ok(mut due) = self.wardrobe_retry_due.lock() else {
            return false;
        };
        if due.is_some_and(|at| std::time::Instant::now() >= at) {
            *due = None;
            true
        } else {
            false
        }
    }

    /// Save exactly what is visible on the local player into a persistent wardrobe slot. The
    /// composed 16-byte runtime look is decomposed immediately; only stable piece hashes and
    /// the filing hash are written by `settings`.
    #[allow(dead_code)]
    fn save_wardrobe_preset(&self, slot: usize) -> bool {
        if self.naked.load(Relaxed) {
            say(format_args!(
                "{} wears: wardrobe preset {} was not saved while Naked is on",
                self.name,
                slot + 1
            ));
            return false;
        }
        let shown = match self.saved_player_look() {
            0 if settings::wardrobe_preset() => self.wardrobe_look.load(Relaxed),
            0 if settings::native_preset() => self.look.load(Relaxed),
            saved => saved,
        };
        if shown == 0 {
            say(format_args!(
                "{} wears: no current outfit is available to save into slot {}",
                self.name,
                slot + 1
            ));
            return false;
        }
        let Some(filed) = mem::u32(shown + 4) else {
            say(format_args!(
                "{} wears: the current outfit record could not be read",
                self.name
            ));
            return false;
        };
        let Some(pieces) = look_pieces(shown as u64).filter(|p| !p.is_empty()) else {
            say(format_args!(
                "{} wears: the current outfit could not be decomposed into wardrobe pieces; slot {} was not changed",
                self.name,
                slot + 1
            ));
            return false;
        };
        let count = pieces.len();
        settings::save_user_preset(slot, settings::SavedOutfit { filed, pieces });
        // Save what is currently visible, not a previous slot's composed look.
        self.wardrobe_look.store(shown, Relaxed);
        self.wardrobe_look_slot.store(slot + 1, Relaxed);
        self.clear_wardrobe_retry();
        say(format_args!(
            "{} wears: saved the visible outfit to wardrobe preset {} ({} pieces, no memory addresses)",
            self.name,
            slot + 1,
            count
        ));
        true
    }

    /// Ask the streaming bridge for a source model look once instead of once per retry frame.
    /// If the source is still absent after two seconds, allow one bounded re-request; several
    /// tightly-spaced retries remain harmless and never flood the bridge queue.
    fn request_guest_source_once(&self, outfit: &roster::GuestOutfit, force: bool) {
        let key = (outfit.source_key, outfit.source_look as u32);
        let now = std::time::Instant::now();
        let source_resident = lookup(outfit.source_key).is_some();
        let should_request = self
            .guest_source_requested
            .lock()
            .map(|mut requested| {
                if guest_source_request_due(*requested, key, now, source_resident, force) {
                    *requested = Some((key.0, key.1, now));
                    true
                } else {
                    false
                }
            })
            .unwrap_or(true);
        if should_request {
            request_model_outfit(outfit.source_key, outfit.source_look as u32);
            if lookup(outfit.source_key).is_none() {
                if let Ok(mut files) = self.guest_source_files_requested.lock() {
                    if files.is_some_and(|(key, look, _, _)| {
                        (key, look) == (outfit.source_key, outfit.source_look as u32)
                    }) {
                        *files = None;
                    }
                }
            }
        }
    }

    /// Load the source look's assets through the game loader while that model stays resident. A
    /// first request is never repeated by the tight retry loop; if composition still reports
    /// missing pieces after half a second, allow a bounded re-request.
    fn request_guest_source_files_once(
        &self,
        outfit: &roster::GuestOutfit,
        source_number: u32,
        retry_after_missing: bool,
    ) -> bool {
        let key = (outfit.source_key, outfit.source_look as u32, source_number);
        let should_request = self
            .guest_source_files_requested
            .lock()
            .map(|mut requested| {
                let recently_requested =
                    requested.is_some_and(|(old_key, old_look, old_number, at)| {
                        (old_key, old_look, old_number) == key
                            && (!retry_after_missing
                                || at.elapsed() < std::time::Duration::from_millis(500))
                    });
                if recently_requested {
                    false
                } else {
                    *requested = Some((key.0, key.1, key.2, std::time::Instant::now()));
                    true
                }
            })
            .unwrap_or(true);
        if should_request {
            let (mut source_look, _) = look_of(source_number, outfit.source_look);
            ask_files(source_number, source_look.as_mut_ptr() as usize);
        }
        should_request
    }

    fn prefetch_spacing_due(&self, now: std::time::Instant, spacing: std::time::Duration) -> bool {
        let Ok(mut next) = self.prefetch_next_at.lock() else {
            return false;
        };
        if next.is_some_and(|at| now < at) {
            return false;
        }
        *next = Some(now + spacing);
        true
    }

    fn prefetch_slot_recent(&self, slot: usize, now: std::time::Instant) -> bool {
        let Ok(mut seen) = self.prefetch_slots.lock() else {
            return false;
        };
        seen.retain(|(_, at)| prefetch_mark_fresh(*at, now));
        seen.iter().any(|(seen_slot, _)| *seen_slot == slot)
    }

    fn mark_prefetch_slot(&self, slot: usize, now: std::time::Instant) {
        if let Ok(mut seen) = self.prefetch_slots.lock() {
            seen.push((slot, now));
        }
    }

    fn prefetch_model_recent(&self, id: &str, now: std::time::Instant) -> bool {
        let Ok(mut seen) = self.prefetch_models.lock() else {
            return false;
        };
        seen.retain(|(_, at)| prefetch_mark_fresh(*at, now));
        seen.iter().any(|(seen_id, _)| seen_id == id)
    }

    fn mark_prefetch_model(&self, id: &str, now: std::time::Instant) {
        if let Ok(mut seen) = self.prefetch_models.lock() {
            seen.push((id.to_string(), now));
        }
    }

    fn prefetch_native_look(&self, slot: usize) -> bool {
        let Some(mandy) = roster::ALL.iter().find(|entry| entry.0 == "mandy") else {
            return false;
        };
        let index = slot.min(settings::NATIVE_PRESET_SLOTS.saturating_sub(1));
        if let Some(model) = lookup(mandy.2) {
            let (look, _) = look_of(model.number, index);
            ask_files(model.number, look.as_ptr() as usize);
            request_model_outfit(mandy.2, index as u32);
            true
        } else {
            request_model_outfit(mandy.2, index as u32);
            false
        }
    }

    fn prefetch_wardrobe_slot(&self, slot: usize, urgent: bool) -> bool {
        if slot >= crate::overlay::PANEL_SLOTS || !crate::overlay::entry_filled(slot) {
            return true;
        }
        let now = std::time::Instant::now();
        if self.prefetch_slot_recent(slot, now) {
            return true;
        }
        if !self.prefetch_spacing_due(
            now,
            if urgent {
                PREFETCH_URGENT_SPACING
            } else {
                PREFETCH_BACKGROUND_SPACING
            },
        ) {
            return false;
        }
        if settings::is_native_slot(slot) {
            let _ = self.prefetch_native_look(slot);
        } else if let Some(outfit) = crate::overlay::guest_outfit(slot) {
            self.request_guest_source_once(outfit, false);
            if let Some(source) = lookup(outfit.source_key) {
                self.request_guest_source_files_once(outfit, source.number, false);
            }
        } else {
            return true;
        }
        self.mark_prefetch_slot(slot, now);
        true
    }

    fn prefetch_protagonist_action(
        &self,
        action: crate::overlay::PanelAction,
        urgent: bool,
    ) -> bool {
        let Some(id) = action.character_id() else {
            return true;
        };
        if matches!(action, crate::overlay::PanelAction::SelectPhoto(i) if photos::get(i).is_none())
        {
            return true;
        }
        let now = std::time::Instant::now();
        if self.prefetch_model_recent(id, now) {
            return true;
        }
        if !self.prefetch_spacing_due(
            now,
            if urgent {
                PREFETCH_URGENT_SPACING
            } else {
                PREFETCH_BACKGROUND_SPACING
            },
        ) {
            return false;
        }
        if let Some(row) = photos::by_id(id) {
            if let Some(model) = lookup(row.key) {
                if let Some(look) = exact_photo(row, model) {
                    let model_look = Box::leak(Box::new(look));
                    ask_files(model.number, model_look.as_ptr() as usize);
                    request_model_outfit(row.key, row.index as u32);
                } else {
                    request_model_outfit(row.key, row.index as u32);
                }
            } else {
                request_model_outfit(row.key, row.index as u32);
            }
        } else if id == "lucia" {
            let own = self.own_look.load(Relaxed);
            if own != 0 {
                ask_files(self.number.load(Relaxed) as u32, own);
            }
        } else if let Some(character) = roster::ALL.iter().find(|entry| entry.0 == id) {
            if let Some(model) = lookup(character.2) {
                let filed = mem::u32(model.record + RECORD_WARDROBE).unwrap_or(0);
                let count = model_look_count(model, filed, None).max(1);
                // Match settings::select_character: a fixed card starts from its verified photo
                // index when one exists, otherwise ordinary look 0. Using the currently selected
                // character's LOOK here warmed the wrong Bailey layer.
                let index = prefetch_look_index(id, count);
                let (look, _) = look_of(model.number, index);
                ask_files(model.number, look.as_ptr() as usize);
                request_model_outfit(character.2, index as u32);
            } else {
                request_model_outfit(character.2, prefetch_look_index(id, MOST_LOOKS) as u32);
            }
        }
        self.mark_prefetch_model(id, now);
        true
    }

    /// Warm the item under the cursor, the selected card, and one item from the visible page per
    /// throttled step. This keeps the single-slot Lua bridge from being overwritten while moving
    /// the expensive first stream request ahead of the user's apply click.
    fn prefetch_panel_resources(&self) {
        if self.index != 0 || !crate::overlay::is_open() {
            return;
        }
        if crate::overlay::is_protagonist_tab() {
            if let Some(action) = crate::overlay::hovered_protagonist_action() {
                self.prefetch_protagonist_action(action, true);
            }
            if let Some(action) = crate::overlay::selected_protagonist_action() {
                self.prefetch_protagonist_action(action, true);
            }
            return;
        }
        let (start, end) = crate::overlay::visible_slot_bounds();
        if let Some(slot) = crate::overlay::hovered_outfit_slot() {
            self.prefetch_wardrobe_slot(slot, true);
        }
        let selected = crate::overlay::selected_slot();
        if (start..end).contains(&selected) {
            self.prefetch_wardrobe_slot(selected, true);
        }
        if start < end {
            let anchor = if (start..end).contains(&selected) {
                selected
            } else {
                start
            };
            const WINDOW: [isize; 4] = [0, 1, -1, 2];
            let cursor = self.prefetch_cursor.load(Relaxed) % WINDOW.len();
            let slot = (anchor as isize + WINDOW[cursor]) as usize;
            if (start..end).contains(&slot) && self.prefetch_wardrobe_slot(slot, false) {
                self.prefetch_cursor.fetch_add(1, Relaxed);
            }
        }
    }

    fn queue_guest_retry(
        &self,
        outfit: &'static roster::GuestOutfit,
        part: ClothingPart,
        left: u8,
    ) {
        if let Ok(mut pending) = self.guest_redo.lock() {
            *pending = Some(GuestPending {
                outfit,
                part,
                due: std::time::Instant::now() + GUEST_SOURCE_RETRY_DELAY,
                left,
            });
        }
    }

    fn take_due_guest(&self) -> Option<(&'static roster::GuestOutfit, ClothingPart, u8)> {
        let mut pending = self.guest_redo.lock().ok()?;
        let due = pending
            .as_ref()
            .is_some_and(|request| std::time::Instant::now() >= request.due);
        if !due {
            return None;
        }
        let request = pending.take()?;
        Some((request.outfit, request.part, request.left))
    }

    /// Dress Mandy in one or more clothing layers of a guest catalogue look. The source ped does
    /// not need to be present: its stable model number requests the ordinary look's files
    /// directly. If those files are still loading, the same request is retried on the game thread.
    fn apply_guest_outfit(
        &self,
        outfit: &'static roster::GuestOutfit,
        part: ClothingPart,
    ) -> Result<GuestOutcome, String> {
        self.apply_guest_outfit_with_retries(outfit, part, GUEST_SOURCE_RETRIES)
    }

    fn apply_guest_outfit_with_retries(
        &self,
        outfit: &'static roster::GuestOutfit,
        part: ClothingPart,
        retries_left: u8,
    ) -> Result<GuestOutcome, String> {
        if !self.composition_ready() {
            return Err(format!(
                "{} 人物模型尚未就绪",
                settings::character(self.index).name
            ));
        }
        // A new selection supersedes an older delayed dress request. The pending look below is
        // enough to identify this exact composition; `merge_current` can be changed by the game's
        // own dress hook before the retry fires.
        self.clear_merge_retry();
        // Resolve the current model before publishing the source request: full_look_for can issue
        // its own model request, and the single-slot bridge must end with the source outfit that
        // this action actually needs.
        let (
            base,
            current_appearance,
            current_clothing,
            selected_is_mandy,
            model_filed,
            current_pieces,
        ) = self.current_composition_layers()?;
        self.request_guest_source_once(outfit, retries_left == GUEST_SOURCE_RETRIES);
        let (source_pieces, under, source_number) = if let Some(pieces) =
            catalog::pieces(outfit.source_key, outfit.source_look)
        {
            // The decoded catalogue is independent of ped streaming: these are the
            // stable item:state pairs. The source model is still asked for when it is resident:
            // the catalogue supplies the composition while that request streams the garment
            // meshes/textures. Without this step the composer can return a valid but visibly
            // partial outfit (for example only a shoe and a top).
            let source_number = lookup(outfit.source_key).map_or(0, |source| {
                self.request_guest_source_files_once(
                    outfit,
                    source.number,
                    retries_left < GUEST_SOURCE_RETRIES,
                );
                source.number
            });
            (pieces.to_vec(), outfit.source_look as u32, source_number)
        } else {
            // Compatibility fallback for an incomplete catalogue/older build. A model
            // lookup is required only on this path; the stable catalogue above does not
            // use the 32-bit offline resource number.
            let Some(source) = lookup(outfit.source_key) else {
                if retries_left > 0 {
                    self.queue_guest_retry(outfit, part, retries_left - 1);
                    say(format_args!(
                            "{} wears: guest outfit {} has no decoded catalogue entry and source model {:#018x} is not resident; retrying automatically",
                            self.name, outfit.id, outfit.source_key
                        ));
                    return Ok(GuestOutcome::Pending);
                }
                return Err(format!(
                    "{} 的服装资源尚未完成加载，且静态服装目录没有这组记录；请稍后再试",
                    outfit.category,
                ));
            };
            let source_number = source.number;
            let (source_look, filed) = look_of(source_number, outfit.source_look);
            self.request_guest_source_files_once(
                outfit,
                source_number,
                retries_left < GUEST_SOURCE_RETRIES,
            );
            let Some(pieces) =
                look_pieces(source_look.as_ptr() as u64).filter(|pieces| !pieces.is_empty())
            else {
                if retries_left > 0 {
                    self.queue_guest_retry(outfit, part, retries_left - 1);
                    say(format_args!(
                            "{} wears: guest outfit {} requested model {} look {}; source files are loading and will be retried automatically",
                            self.name, outfit.id, source_number, outfit.source_look
                        ));
                    return Ok(GuestOutcome::Pending);
                }
                return Err(format!(
                    "{} 的服装资源尚未完成加载；已直接请求该模型，请稍后再试",
                    outfit.category,
                ));
            };
            (pieces, filed, source_number)
        };
        let source_clothing = clothing_part(&source_pieces, part);
        if source_clothing.is_empty() {
            return Err(if part == ClothingPart::Whole {
                format!("{} 这套记录没有可识别的服装层", outfit.category)
            } else {
                format!(
                    "{} 这套记录没有“{}”组件，请改选其他部位或整套",
                    outfit.category,
                    part.label()
                )
            });
        }
        let source_beauty = guest_beauty(&source_pieces);
        let current_anatomy = guest_anatomy(&current_pieces);
        let appearance = combine_guest_appearance_for(
            &current_appearance,
            &source_beauty,
            part,
            selected_is_mandy,
        );
        let combined_clothing = combine_guest_clothing(&current_clothing, &source_clothing, part);
        let mut source_anatomy = guest_anatomy(&source_pieces);
        let has_upper_cover = source_clothing.iter().any(|(component, _)| {
            matches!(
                clothing::slot(*component),
                Some(clothing::Slot::Top | clothing::Slot::Full | clothing::Slot::Outer)
            )
        });
        if source_anatomy.is_empty()
            && !has_upper_cover
            && matches!(
                part,
                ClothingPart::Whole | ClothingPart::Top | ClothingPart::Full
            )
        {
            // The source is topless (for example an undies-only dancer look) but the
            // decoded look has no explicit nipple accessory. Add the shared dancer body
            // geometry above Mandy's base rather than leaving a smooth, incomplete chest.
            source_anatomy.push(MANDY_BARE_DETAILS[1]);
        }
        let anatomy = if selected_is_mandy
            && matches!(
                part,
                ClothingPart::Whole | ClothingPart::Top | ClothingPart::Full
            ) {
            source_anatomy
        } else {
            current_anatomy
        };
        let mut combined_wearable = anatomy;
        let combined_clothing_len = combined_clothing.len();
        combined_wearable.extend(combined_clothing.iter().copied());
        let order = self.inherited_model_order(&current_pieces);
        let all = merge_inherited_model_order(&order, &base, &appearance, &combined_wearable);
        let part_tag = match part {
            ClothingPart::Whole => 1,
            ClothingPart::Top => 2,
            ClothingPart::Bottom => 3,
            ClothingPart::Feet => 4,
            ClothingPart::Socks => 5,
            ClothingPart::Full => 6,
        };
        let source_version =
            outfit.source_key ^ ((outfit.source_look as u64 + 1) << 32) ^ (part_tag << 56);
        let filed = destination_filed(model_filed, under);
        let signature = merge_signature(&all, filed, source_version);
        let stale = self.merge_stale.load(Relaxed);
        let cached = if stale {
            None
        } else {
            self.merge_by_pieces.lock().ok().and_then(|made| {
                made.iter()
                    .find(|entry| entry.0 == signature)
                    .map(|entry| entry.1)
            })
        };
        let look = if let Some(look) = cached {
            look
        } else {
            let (look, count, busy) = self.compose(&all, filed);
            let Some(look) = look else {
                return Err(if busy {
                    "游戏合成器正忙，请稍后重试".to_string()
                } else {
                    format!(
                        "{} 这套服装合成失败（{} 个服装层），请稍后重试",
                        outfit.category, combined_clothing_len
                    )
                });
            };
            let produced_clothing = look_pieces(look as u64)
                .unwrap_or_default()
                .into_iter()
                .filter(|(component, _)| is_guest_garment(*component))
                .collect::<Pieces>();
            let missing = missing_guest_coverage(&combined_clothing, &produced_clothing);
            if !missing.is_complete() {
                let missing_names = missing.names();
                if retries_left > 0 {
                    self.queue_guest_retry(outfit, part, retries_left - 1);
                    say(format_args!(
                        "{} wears: guest outfit {} is still streaming; missing {} after composition (source model {}, source clothing [{}], composed clothing [{}]); retrying",
                        self.name,
                        outfit.id,
                        missing_names,
                        source_number,
                        shown(&source_clothing),
                        shown(&produced_clothing)
                    ));
                    return Ok(GuestOutcome::Pending);
                }
                say(format_args!(
                    "{} wears: guest outfit {} remained incomplete after {} source retries; missing {}. The previous outfit is kept (source clothing [{}], composed clothing [{}])",
                    self.name,
                    outfit.id,
                    GUEST_SOURCE_RETRIES,
                    missing_names,
                    shown(&source_clothing),
                    shown(&produced_clothing)
                ));
                return Err(format!(
                    "{} 的{}资源没有完整加载，已保留当前衣服，请稍后重新选择",
                    outfit.category, missing_names
                ));
            }
            if let Ok(mut made) = self.merge_by_pieces.lock() {
                if made.len() < MAX_MERGE_CACHE {
                    made.push((signature, look));
                }
            }
            say(format_args!(
                "{} wears: guest outfit {} ({}) model {} look {}, {} mode; {} selected-model body layers + {} appearance layers ({} source hair/lashes, {} source makeup) + {} combined clothing layers composed into {} pieces filed {:#010x}; source clothing [{}], produced clothing [{}], missing [{}]",
                self.name,
                outfit.id,
                outfit.label,
                source_number,
                outfit.source_look,
                part.label(),
                base.len(),
                appearance.len(),
                appearance.iter().filter(|p| is_guest_hair(p.0)).count(),
                appearance.iter().filter(|p| zrox::is_makeup(p.0)).count(),
                combined_wearable.len(),
                count,
                filed,
                shown(&source_clothing),
                shown(&produced_clothing),
                if missing.is_complete() {
                    "none".to_string()
                } else {
                    missing.names()
                }
            ));
            look
        };
        // The next guest look must start from the clothes that were just composed, not from
        // Mandy's original wardrobe captured when the session began. Without this, every later
        // whole outfit could retain the same old top, shorts and underwear as hidden layers.
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = all.clone();
        }
        if let Ok(mut held) = self.merge_base.lock() {
            *held = base;
        }
        self.clear_saved_outfit_cache();
        self.merge_current.store(look, Relaxed);
        // The outfit's meshes/textures are complete once the validated composition exists.
        // Acquire it at that point even if the game temporarily refuses the first dress request;
        // the player selected an unloaded outfit and should know immediately that loading
        // succeeded, while the usual merge retry finishes displaying it.
        let acquired = roster::GUEST_OUTFITS
            .iter()
            .position(|candidate| candidate.id == outfit.id)
            .is_some_and(|index| {
                crate::overlay::mark_guest_loaded(settings::NATIVE_PRESET_SLOTS + index)
            });
        if !self.dress_player(look, "the selected guest outfit") {
            if acquired {
                announce_guest_outcome(outfit, GuestOutcome::Acquired);
            }
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = Some((
                    look,
                    std::time::Instant::now() + MERGE_RETRY_DELAY,
                    GUEST_MERGE_RETRIES,
                    self.model_generation_now(),
                ));
            }
            say(format_args!(
                "{} wears: guest outfit {} was composed; the first direct request was refused, so it will be retried automatically",
                self.name, outfit.id
            ));
            return Ok(GuestOutcome::Pending);
        }
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
        say(format_args!(
            "{} wears: applied guest outfit {} ({}) in {} mode",
            self.name,
            outfit.id,
            outfit.label,
            part.label()
        ));
        Ok(if acquired {
            GuestOutcome::Acquired
        } else {
            GuestOutcome::Applied
        })
    }

    /// Apply one of Mandy's saved native looks to whichever complete model is selected. The INI
    /// stores component:state hashes, so Vicki, Lucia and the special models receive only the
    /// native clothing layers over their own body. Their current player-selected hair, make-up,
    /// tattoos and accessories are retained.
    fn apply_native_preset(&self, slot: usize) -> Result<bool, String> {
        if !self.composition_ready() {
            return Err(format!(
                "{} 人物模型尚未就绪",
                settings::character(self.index).name
            ));
        }
        // Native presets are one-shot compositions on the current model. Leave any earlier
        // wardrobe/preset lock without touching the selected fixed or custom model.
        settings::select_user_preset();
        let saved = settings::user_preset(slot).ok_or_else(|| {
            format!(
                "{} 尚未导入 Mandy 原生服装哈希",
                crate::overlay::entry_label(slot)
            )
        })?;
        let source_clothing = clothing_part(&saved.pieces, ClothingPart::Whole);
        if source_clothing.is_empty() {
            return Err(format!(
                "{} 没有可识别的服装组件",
                crate::overlay::entry_label(slot)
            ));
        }
        let (base, current_appearance, _, selected_is_mandy, model_filed, current_pieces) =
            self.current_composition_layers()?;
        // Publish the Mandy source look after resolving the current model; otherwise full_look_for
        // can overwrite this single-slot request with a model-load command.
        let _ = self.prefetch_native_look(slot);
        let source_beauty = guest_beauty(&saved.pieces);
        let appearance = combine_guest_appearance_for(
            &current_appearance,
            &source_beauty,
            ClothingPart::Whole,
            selected_is_mandy,
        );
        let mut wearable = if selected_is_mandy {
            guest_anatomy(&saved.pieces)
        } else {
            Vec::new()
        };
        wearable.extend(source_clothing.iter().copied());
        let order = self.inherited_model_order(&current_pieces);
        let all = merge_inherited_model_order(&order, &base, &appearance, &wearable);
        let mut required = base.clone();
        required.extend(source_clothing.iter().copied());
        let filed = destination_filed(model_filed, saved.filed);
        let composed = self.compose_cached(&all, filed, 0x4e41_5449_5645_0001, &required);
        let Some(look) = composed.look else {
            return Err(if composed.busy {
                "游戏合成器正忙，请稍后重试".to_string()
            } else {
                format!(
                    "{} 合成失败，已保留当前服装，请稍后重试",
                    crate::overlay::entry_label(slot)
                )
            });
        };
        if !composed.from_cache {
            say(format_args!(
                "{} wears: native outfit {} for {} kept {} own body layers + {} appearance layers + {} source clothing layers; composed {} pieces filed {:#010x}",
                self.name,
                slot + 1,
                self.selected_model_name(),
                base.len(),
                appearance.len(),
                wearable.len(),
                composed.count,
                filed
            ));
        }
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = all.clone();
        }
        if let Ok(mut held) = self.merge_base.lock() {
            *held = base;
        }
        self.clear_saved_outfit_cache();
        self.merge_current.store(look, Relaxed);
        if !self.dress_player(look, "the selected native outfit on the current model") {
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = Some((
                    look,
                    std::time::Instant::now() + MERGE_RETRY_DELAY,
                    GUEST_MERGE_RETRIES,
                    self.model_generation_now(),
                ));
            }
            say(format_args!(
                "{} wears: native outfit {} was composed for {}; the direct request was refused and will be retried",
                self.name,
                slot + 1,
                self.selected_model_name()
            ));
            return Ok(false);
        }
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
        say(format_args!(
            "{} wears: native outfit {} applied to {} with its own body and current player appearance",
            self.name,
            slot + 1,
                self.selected_model_name()
        ));
        Ok(true)
    }

    /// Turn each of Mandy's native looks into the same stable hashes a player outfit uses. The
    /// game's own composer reads the pieces; no runtime look address is persisted. Only empty
    /// native slots are filled, so player slots 10-18 are never overwritten by this migration.
    fn import_native_wardrobe_presets(&self) -> bool {
        let index = settings::native_slots_filled_count();
        if index >= settings::NATIVE_PRESET_SLOTS || !self.wearing() {
            return false;
        }
        let Some(other) = lookup(self.other.load(Relaxed)) else {
            return false;
        };
        let filed = self.filed.load(Relaxed) as u32;
        if index >= self.looks.load(Relaxed) {
            return false;
        }
        let (look, under) = look_of(other.number, index);
        if under != filed {
            return false;
        }
        let Some(pieces) = look_pieces(look.as_ptr() as u64).filter(|p| !p.is_empty()) else {
            say(format_args!(
                "{} wears: Mandy native outfit {} is not ready to import yet",
                self.name,
                index + 1
            ));
            return false;
        };
        let outfit = settings::SavedOutfit {
            filed: under,
            pieces,
        };
        let changed = settings::import_native_preset(index, &outfit);
        say(format_args!(
            "{} wears: imported Mandy native outfit {}/{} into wardrobe slot {} as stable hashes (changed: {changed})",
            self.name,
            index + 1,
            settings::NATIVE_PRESET_SLOTS,
            index + 1
        ));
        changed
    }

    #[allow(dead_code)]
    fn clear_wardrobe_preset(&self, slot: usize) {
        settings::clear_user_preset(slot);
        if self.wardrobe_look_slot.load(Relaxed) == slot + 1 {
            self.wardrobe_look.store(0, Relaxed);
            self.wardrobe_look_slot.store(0, Relaxed);
        }
        self.clear_wardrobe_retry();
        say(format_args!(
            "{} wears: cleared wardrobe preset {}",
            self.name,
            slot + 1
        ));
    }

    /// EXPERIMENTAL (alpha 1.5), "body: theirs": whether this lead is to be built from the
    /// character's own model, skeleton and all, where otherwise the lead keeps their own model
    /// and wears the character's look. Asked for the other kind (a man for Lucia, a woman for
    /// Jason): on the lead's own skeleton such a look has stretched hands (2026-12-07). What it
    /// costs is not known yet; expected: the game's wardrobe does not fit (every outfit it
    /// puts together is replaced by the look picked), and what the game does by the lead's
    /// model may not happen. Takes effect when the ped is next built (a load). No side effects.
    fn body_theirs(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::body_theirs(self.index)
            && (self.index != 0 || settings::custom_model().is_none())
            && !roster::uses_catalog_identity(settings::character(self.index).id)
            && key != 0
            // Never the other lead's model: a ped of it is that lead's.
            && !settings::LEAD_KEYS.contains(&key)
            && !settings::restore()
            && self.other.load(Relaxed) == key
            && self.status.load(Relaxed) == READY
            && self.other_number.load(Relaxed) != NO_MODEL as usize
    }

    /// "Body: theirs": the look to put on a ped of the character's model in place of
    /// `appearance`: the look picked, unless what is asked for is that look, one of the
    /// character's own ordinary looks (the game's own ped of that character keeps its looks),
    /// or a single piece the game adds.
    fn body_worn(&self, appearance: u64) -> Option<u64> {
        let look = self.body_build_look() as u64;
        if look == 0 || appearance < 0x1_0000 {
            return None;
        }
        if mem::u64(appearance as usize) == mem::u64(look as usize) {
            return None;
        }
        let kind = mem::u8(appearance as usize + 8)? & 0xf;
        let filed = mem::u32(appearance as usize + 4)?;
        if body_worn_leaves_to_game(kind, filed, self.filed.load(Relaxed)) {
            return None;
        }
        Some(look)
    }

    /// "Body: theirs": has the game load the look's files for the character's own model, once
    /// a session.
    fn body_files(&self) {
        let look = self.body_build_look();
        if look == 0 {
            return;
        }
        if self.body_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(self.other_number.load(Relaxed) as u32, look);
        say(format_args!(
            "{} wears: body: theirs (experimental): the look's files were asked for, for {}'s own model {}",
            self.name,
            settings::character(self.index).name,
            self.other_number.load(Relaxed)
        ));
    }
    /// "Swap places" (alpha 1.3): whether peds of the character this lead plays as are to be
    /// shown as the lead. No side effects: the character is taken elsewhere. Seen working on
    /// 2026-12-06 for Vicki (chapter 2) and Mandy (chapter 1), also while Jason was played:
    /// the game built and dressed the character's ped in one of its ordinary looks, and with
    /// the lead's own default look in its place the ped showed as Lucia.
    fn played(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::swap_places()
            && !settings::body_theirs(self.index)
            && key != 0
            && !settings::restore()
            && self.other.load(Relaxed) == key
            && self.status.load(Relaxed) == READY
    }

    /// "Swap places": the look to put on a ped of the character this lead plays as, in place of
    /// `appearance`: the lead's own default look. Only one of a model's ordinary looks (kind 4)
    /// is replaced, and never the lead's own look again; an outfit the game composed (kind 3)
    /// and a single piece it adds (kind 1) are left as they are.
    fn stand_in(&self, appearance: u64) -> Option<u64> {
        let own = self.own_look.load(Relaxed) as u64;
        if own == 0 || appearance < 0x1_0000 {
            return None;
        }
        if mem::u8(appearance as usize + 8)? & 0xf != 4
            || mem::u32(appearance as usize + 4)? == mem::u32(own as usize + 4)?
        {
            return None;
        }
        Some(own)
    }

    /// "Swap places": has the game load the lead's own look's files for the character's model,
    /// once a session.
    fn stand_in_files(&self) {
        let (number, own) = (self.other_number.load(Relaxed), self.own_look.load(Relaxed));
        if number == NO_MODEL as usize || own == 0 || self.stand_in_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(number as u32, own);
        say(format_args!(
            "swap places: {}'s own look's files were asked for, for {}'s model {number}",
            self.name,
            settings::character(self.index).name
        ));
    }

    /// How many pieces of the look the lead wears `pieces` holds, and how many that look has.
    fn of_worn(&self, pieces: &[(u32, u32)]) -> (usize, usize) {
        match self.wearing_pieces.lock() {
            Ok(worn) => (
                worn.iter().filter(|p| pieces.contains(p)).count(),
                worn.len(),
            ),
            Err(_) => (0, 0),
        }
    }

    fn remember_model_order(&self, pieces: &[(u32, u32)]) {
        if !pieces.is_empty() {
            if let Ok(mut order) = self.model_order.lock() {
                *order = pieces.to_vec();
            }
        }
    }

    fn inherited_model_order(&self, fallback: &[(u32, u32)]) -> Pieces {
        self.model_order
            .lock()
            .ok()
            .filter(|order| !order.is_empty())
            .map(|order| order.clone())
            .unwrap_or_else(|| fallback.to_vec())
    }

    /// Reads the pieces of the look the lead now wears, for the guard, and writes them down.
    fn note_pieces(&self, look: usize, _who: &str) {
        if let Some(pieces) = look_pieces(look as u64).filter(|pieces| !pieces.is_empty()) {
            if let Ok(mut held) = self.wearing_pieces.lock() {
                *held = pieces;
            }
        }
    }
}

/// Complete-body peds only replace the model's fixed ordinary look. Kind 1 is one accessory
/// added on top, kind 3 is an outfit composed by the game's wardrobe or shop, and the model's
/// own filing hash identifies its selected ordinary look. Replacing kind 3 made shop preview
/// peds jump straight back to the fixed Mandy look while the UI still reported the new clothes
/// as worn.
fn body_worn_leaves_to_game(kind: u8, filed: u32, own_filed: usize) -> bool {
    kind == 1 || kind == 3 || (kind == 4 && filed as usize == own_filed)
}

/// The lead whose model record is `record`, if the game's map has that lead yet.
fn lead_of_record(record: u64) -> Option<&'static Lead> {
    LEADS
        .iter()
        .find(|l| l.known() && l.record.load(Relaxed) as u64 == record)
}

static PLACES_SAID: AtomicU64 = AtomicU64::new(0);

/// "Swap places": a ped of the character a lead plays as is dressed (`ped` its address) or built
/// (`ped` 0): the appearance in `rdx` is replaced by the lead's own default look where
/// [`Lead::stand_in`] says so. Every request is written down, the first 3000 of a run.
fn swap_in(lead: &Lead, regs: &mut Regs, what: &str, ped: u64) {
    let appearance = regs.rdx;
    let stand_in = lead.stand_in(appearance);
    if stand_in.is_some() {
        lead.stand_in_files();
    }
    if PLACES_SAID.fetch_add(1, Relaxed) < 3000 {
        let who = settings::character(lead.index).name;
        if appearance < 0x1_0000 {
            say(format_args!("swap places: a ped of {who}'s model is {what} with no look given: left as it is (ped {ped:#x})"));
        } else {
            say(format_args!(
                "swap places: a ped of {who}'s model is {what} {} (look id {:#010x} filed {:#010x} kind {:#010x}; ped {ped:#x}; asked from game+{:#x})",
                if stand_in.is_some() { format!("as {}, in {}'s own default look", lead.name, lead.name) } else { "in a look left as it is".to_string() },
                mem::u32(appearance as usize).unwrap_or(0),
                mem::u32(appearance as usize + 4).unwrap_or(0),
                mem::u32(appearance as usize + 8).unwrap_or(0),
                regs.ret.wrapping_sub(BASE.load(Relaxed) as u64)
            ));
        }
    }
    if let Some(own) = stand_in {
        regs.rdx = own;
    }
}

/// Whether `pieces` hold one of Lucia's own body parts.
fn lucias_body(pieces: &[(u32, u32)]) -> bool {
    pieces
        .iter()
        .any(|(component, _)| LUCIA_BODY.contains(component))
}

/// Native wardrobe records on a complete model already contain that model's body. Re-composing
/// them assigns a new look id, which the wardrobe does not recognize as the record it just
/// submitted and makes "Apply" fall back through preview/confirmation several times. Pass such a
/// record through untouched, but only when it carries the current fixed model's complete body and
/// none of Lucia's body layers. Clothing-only records and custom/live models still use the
/// composer so their selected appearance cannot be replaced.
fn incoming_is_complete_selected_body(
    pieces: &[(u32, u32)],
    selected_body: &[(u32, u32)],
    custom_model: bool,
) -> bool {
    if custom_model || lucias_body(pieces) {
        return false;
    }
    let required: Pieces = selected_body
        .iter()
        .copied()
        .filter(|(component, _)| !is_guest_garment(*component))
        .collect();
    required.len() >= 4 && required.iter().all(|piece| pieces.contains(piece))
}

/// Whether every one of `pieces` is in an outfit read this session that holds Lucia's own body:
/// a part of her own outfit (her head alone, for one), not an outfit made as someone else.
fn part_of_hers(pieces: &[(u32, u32)]) -> bool {
    let Ok(seen) = PIECES_SEEN.lock() else {
        return false;
    };
    seen.iter().any(|(_, whole)| {
        whole
            .as_ref()
            .is_some_and(|w| lucias_body(w) && pieces.iter().all(|p| w.contains(p)))
    })
}

/// A look's pieces as text for the log: `component:wardrobe` in hex.
fn shown(pieces: &[(u32, u32)]) -> String {
    pieces
        .iter()
        .map(|(c, w)| format!("{c:08x}:{w:08x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The pieces of the look at `asked` ({component, wardrobe} pairs), opened with the game's own
/// composer under its lock: a state of our own, emptied, the look added, its entry read (the
/// count at `+0x4c`, the pairs behind `+0x50`), the state emptied and given back. Kept for the
/// session by look id and filed hash, and written to the log the first time. `None`: the look
/// could not be read.
fn look_pieces(asked: u64) -> Option<Pieces> {
    let (Some(id), Some(filed)) = (mem::u32(asked as usize), mem::u32(asked as usize + 4)) else {
        return None;
    };
    if let Ok(seen) = PIECES_SEEN.lock() {
        if let Some((_, pieces)) = seen.iter().find(|s| s.0 == (id, filed)) {
            return pieces.clone();
        }
    }
    let started = std::time::Instant::now();
    type Alloc = unsafe extern "C" fn(*mut u32, *mut u8, u8);
    type OnState = unsafe extern "C" fn(u32);
    type AddLook = unsafe extern "C" fn(u32, *const u8, u8, u32) -> u8;
    type Get = unsafe extern "C" fn(u32) -> u64;
    type Lock = unsafe extern "C" fn(usize);
    // SAFETY: the game's routines (see playermodel.rs), with the arguments read for them.
    let (alloc, release, clear, add_look, get, lock, unlock): (
        Alloc,
        OnState,
        OnState,
        AddLook,
        Get,
        Lock,
        Lock,
    ) = unsafe {
        (
            std::mem::transmute(at(0x01ad_8d40)),
            std::mem::transmute(at(0x01ad_8a70)),
            std::mem::transmute(at(0x0277_50b0)),
            std::mem::transmute(at(0x0277_5560)),
            std::mem::transmute(at(0x0277_2490)),
            std::mem::transmute(at(0x0000_4b40)),
            std::mem::transmute(at(0x04d9_dab0)),
        )
    };
    let the_lock = at(0x0789_5ab8);
    let (mut state, mut reused) = (0u32, 0u8);
    let mut pieces: Option<Pieces> = None;
    // SAFETY: on the game's own thread, at a request to dress a lead; the lock is taken and
    // left as the game's composing routine does, and the state is ours until given back.
    unsafe {
        lock(the_lock);
        alloc(&mut state, &mut reused, 1);
        if state != 0 && state != u32::MAX {
            clear(state);
            add_look(state, asked as *const u8, 0, 0);
            let entry = get(state) as usize;
            if entry >= 0x1_0000 {
                if let (Some(count), Some(pairs)) = (
                    mem::u32(entry + 0x4c).filter(|n| *n <= 128),
                    mem::u64(entry + 0x50),
                ) {
                    pieces = (0..count as usize)
                        .map(|i| {
                            Some((
                                mem::u32(pairs as usize + i * 8)?,
                                mem::u32(pairs as usize + i * 8 + 4)?,
                            ))
                        })
                        .collect();
                }
            }
            clear(state);
            release(state);
        }
        unlock(the_lock);
    }
    let detailed = LOOK_DETAIL_LOGS.fetch_add(1, Relaxed) < VERBOSE_LOOK_LOGS;
    say(format_args!(
        "pieces of look id {id:#010x} filed {filed:#010x} kind {:#010x} read in {} ms: {}",
        mem::u32(asked as usize + 8).unwrap_or(0),
        started.elapsed().as_millis(),
        match &pieces {
            Some(p) if detailed => format!(
                "{} (Lucia's own body among them: {}): {}",
                p.len(),
                lucias_body(p),
                shown(p)
            ),
            Some(p) => format!(
                "{} pieces (Lucia's own body among them: {}; detailed layers omitted after {} reads)",
                p.len(),
                lucias_body(p),
                VERBOSE_LOOK_LOGS
            ),
            None => "could not be read".to_string(),
        }
    ));
    if let Ok(mut seen) = PIECES_SEEN.lock() {
        if seen.len() < 4096 {
            seen.push(((id, filed), pieces.clone()));
        }
    }
    pieces
}
/// The game's composer, as the base skin calls it (addresses read on 2026-12-02 and 03; the
/// test builds 0.5.3 to 0.5.6 made looks with it): a state is given (`alloc`) and given back
/// (`release`), emptied (`clear`), has one piece added (`add`); its entry (`entry_of`: the
/// look's 12 bytes at `+0`, the count of pieces at `+0x4c`, the pairs behind `+0x50`) is
/// recomputed (`recompute`) and made into a look (`make`). All under the game's lock for it.
struct Composer {
    alloc: unsafe extern "C" fn(*mut u32, *mut u8, u8),
    release: unsafe extern "C" fn(u32),
    clear: unsafe extern "C" fn(u32),
    add: unsafe extern "C" fn(*const u32, u32, u8, u8) -> u8,
    entry_of: unsafe extern "C" fn(u32) -> u64,
    recompute: unsafe extern "C" fn(u64),
    make: unsafe extern "C" fn(*mut u8, u64, u8, *const u8, *const u8, *const u8),
    lock: unsafe extern "C" fn(usize),
    unlock: unsafe extern "C" fn(usize),
    the_lock: usize,
}

fn composer() -> Composer {
    // SAFETY: the game's routines named above, each with the signature read for it.
    unsafe {
        Composer {
            alloc: std::mem::transmute(at(0x01ad_8d40)),
            release: std::mem::transmute(at(0x01ad_8a70)),
            clear: std::mem::transmute(at(0x0277_50b0)),
            add: std::mem::transmute(at(0x01d8_e120)),
            entry_of: std::mem::transmute(at(0x0277_2490)),
            recompute: std::mem::transmute(at(0x0277_43b0)),
            make: std::mem::transmute(at(0x007a_0e80)),
            lock: std::mem::transmute(at(0x0000_4b40)),
            unlock: std::mem::transmute(at(0x04d9_dab0)),
            the_lock: at(0x0789_5ab8),
        }
    }
}

#[repr(C, align(16))]
struct Sixteen([u8; 16]);

fn wears_said(lead: &Lead, what: &str, appearance: u64, ped: u64, asker: u64) {
    let n = WEARS_SAID.fetch_add(1, Relaxed);
    if n >= 20_000 {
        return;
    }
    say(format_args!(
        "{} wears: {what} (look id {:#010x} filed {:#010x} kind {:#010x}; ped {ped:#x}; asked from game+{:#x}; time {})",
        lead.name,
        mem::u32(appearance as usize).unwrap_or(0),
        mem::u32(appearance as usize + 4).unwrap_or(0),
        mem::u32(appearance as usize + 8).unwrap_or(0),
        asker.wrapping_sub(BASE.load(Relaxed) as u64),
        n + 1
    ));
}

/// The characters the leads wear are taken, and their looks' files asked for, at the first
/// request to dress or build ANY ped, not only one of a lead's own model. The built-in mod and
/// alpha 4.0 did so (their `wears_ready` ran before the ped was looked at); 0.5.0 to alpha 1.0
/// took a character when the lead's own ped was first built, and the game then put the save's
/// outfit together half a second later from a look not loaded yet: 13, then 20 of Vicki's 35
/// pieces, no body, the wardrobe's things lost (own tests of 2026-12-05: the same save gave 37
/// pieces under the built-in mod and alpha 4.0, 22 under alpha 1.0).
fn ready_early() {
    if settings::restore() {
        return;
    }
    for lead in &LEADS {
        let key = settings::character(lead.index).key;
        // A model can be absent when the selection is made and become resident moments later.
        // Retry a NOT_FOUND selection once it appears instead of keeping `other == key` forever.
        let retry_after_residency =
            lead.other.load(Relaxed) == key && lead.status.load(Relaxed) == NOT_FOUND;
        let catalog_ready = catalog::pieces(key, settings::look(lead.index)).is_some();
        let different_photo = photos::by_id(settings::character(lead.index).id)
            .is_some_and(|r| lead.photo_kind.load(Relaxed) != r.kind as usize);
        if key != 0
            && (lead.other.load(Relaxed) != key || retry_after_residency || different_photo)
            && lead.known()
            && (lookup(key).is_some() || catalog_ready)
        {
            let _ = lead.wearing();
        }
        lead.skin_again();
    }
}

/// Entry of the routine that dresses a ped that exists: `rcx` the ped, `rdx` the appearance.
unsafe extern "C" fn outfit_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    if regs.rcx < 0x1_0000 {
        return;
    }
    ready_early();
    // Once a live/custom model is active, the local ped can still carry the session-start fixed
    // model record while `other_record` already names the newly selected custom source. Route the
    // local player before record matching, otherwise the game applies the wardrobe request to the
    // stale fixed record and visibly switches the model back.
    if regs.rcx == local_player() {
        let lead = &LEADS[0];
        if lead.known() && lead.selected_model_needs_original_clothes_base() {
            dress_selected_appearance(lead, regs);
            return;
        }
    }
    let record = mem::u64(regs.rcx as usize + 0x20);
    let Some(lead) = record.and_then(lead_of_record) else {
        // "Body: theirs": a ped of the character's own model, which the lead is built from.
        if let Some(lead) = record.and_then(|r| {
            LEADS
                .iter()
                .find(|l| l.body_theirs() && r != 0 && l.other_record.load(Relaxed) as u64 == r)
        }) {
            if regs.rcx == local_player() {
                // The actual local-player record is still the complete model that was built at
                // session start (for example Mandy). After a live panel switch to Vicki, Bailey
                // or a saved custom model, letting the game apply a wardrobe request directly
                // would therefore apply it to Mandy's model record and visibly turn the player
                // back into Mandy. Route local wardrobe changes through the selected model
                // whenever a live or custom appearance is active. When no live switch is
                // active, keep the game's native wardrobe handling for the complete body.
                if lead.selected_model_needs_original_clothes_base() {
                    dress_selected_appearance(lead, regs);
                }
                return;
            }
            if let Some(look) = lead.body_worn(regs.rdx) {
                lead.body_files();
                wears_said(
                    lead,
                    "body: theirs: dressed in the look picked",
                    regs.rdx,
                    regs.rcx,
                    regs.ret,
                );
                regs.rdx = look;
            }
            return;
        }
        // "Swap places": a ped of the character a lead plays as.
        if let Some(lead) = record.and_then(|r| {
            LEADS
                .iter()
                .find(|l| l.played() && r != 0 && l.other_record.load(Relaxed) as u64 == r)
        }) {
            let ped = regs.rcx;
            swap_in(lead, regs, "dressed", ped);
        }
        return;
    };
    dress_selected_appearance(lead, regs);
}

/// Apply the selected model's outfit policy to one game-originated dress request. This is shared
/// by records that directly identify a lead and by the complete-body path whose local ped still
/// carries the borrowed model record after a live model switch.
fn dress_selected_appearance(lead: &Lead, regs: &mut Regs) {
    if lead.applying_look.load(Relaxed) {
        // This hook is the synchronous echo of one of our own direct dress calls. The requested
        // look is already the selected model/outfit; re-composing or queueing a local retry here
        // creates a self-sustaining loop and flashes partial/default outfits on every cycle.
        return;
    }
    let wearing = lead.wearing();
    let selected_base = lead.selected_model_needs_original_clothes_base();
    let local_ped = regs.rcx == local_player();
    let (request_key, request_kind) = if regs.rdx >= 0x1_0000 {
        (
            mem::u64(regs.rdx as usize).unwrap_or(0),
            mem::u8(regs.rdx as usize + 8).unwrap_or(0) & 0xf,
        )
    } else {
        (0, 0)
    };
    let requested = if local_ped {
        lead.worn_for_local_request(regs.rdx)
    } else {
        lead.worn(regs.rdx)
    };
    match requested {
        Some(look) => {
            let applied = look;
            let merged_look = look as usize;
            let generation = lead.model_generation_now();
            let is_merged = lead.merge_made_in_current_generation(merged_look);
            if is_merged {
                lead.merge_current.store(merged_look, Relaxed);
            } else {
                lead.files_this_session(look);
            }
            // A cutscene/map clone can be dressed with the player's newly selected outfit after the
            // game has cancelled the local player's pending model retry. Queue that freshly
            // composed look for the local ped as well; otherwise the clone shows the selected model
            // while the real player stays on the previous model until a manual reselect.
            if local_ped && is_merged && request_kind != 1 && !lead.has_pending_wardrobe_request() {
                if lead.queue_local_reapply_once(
                    merged_look,
                    generation,
                    request_key,
                    LOCAL_LOOK_SETTLE_DELAY,
                    LOCAL_LOOK_REAPPLIES,
                ) {
                    say(format_args!(
                        "{} wears: first application of the composed original outfit was queued for one delayed local re-application",
                        lead.name
                    ));
                }
            } else if !local_ped && (selected_base || is_merged) {
                if let Ok(mut redo) = lead.merge_redo.lock() {
                    if redo.is_none() {
                        *redo = Some((
                            merged_look,
                            std::time::Instant::now() + MERGE_RETRY_DELAY,
                            GUEST_MERGE_RETRIES,
                            generation,
                        ));
                    }
                }
            }
            wears_said(
                lead,
                if wearing {
                    "dressed in the other look"
                } else {
                    "dressed in their own default look"
                },
                regs.rdx,
                regs.rcx,
                regs.ret,
            );
            regs.rdx = look;
            if wearing && regs.rcx == local_player() {
                lead.remember_player_look(applied);
            }
        }
        None if regs.rcx == local_player() => {
            if regs.rcx == local_player() {
                if wearing {
                    lead.remember_player_look(regs.rdx);
                } else {
                    lead.note_pieces(regs.rdx as usize, settings::character(lead.index).name);
                }
            }
            wears_said(
                lead,
                "dressed in a look left as it is",
                regs.rdx,
                regs.rcx,
                regs.ret,
            );
        }
        None => {}
    }
}

/// Before the dress call in the game's wrapper: a repeat of the last replaced request for the
/// same ped within a second is answered "done" (`rax` = 1) and left out.
unsafe extern "C" fn dress_called(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    regs.rax = 0;
    if regs.rcx < 0x1_0000 {
        return;
    }
    let Some(lead) = mem::u64(regs.rcx as usize + 0x20).and_then(lead_of_record) else {
        return;
    };
    if lead.worn(regs.rdx).is_none() {
        return;
    }
    let mut look = [0u8; 12];
    if !mem::bytes(regs.rdx as usize, &mut look) {
        return;
    }
    let asked = (regs.rcx, look, regs.r8 as u8, regs.r9 as u32);
    let now = std::time::Instant::now();
    let Ok(mut last) = WEARS_LAST.lock() else {
        return;
    };
    // Never an outfit the game put together itself (kind 3: the wardrobe's, a shop's, a
    // save's). The filter was made for a look of kind 1 asked for 14 times a second without
    // end (after a grenade, 2026-12-02). Answered "done" without the call, the game waits for
    // an outfit that never comes: on 2026-12-05 one such answer in the wardrobe (as Mandy,
    // 22:36:22) was followed by a load that never finished, and the same answer given on
    // purpose in 0.5.6 left the quick menu dead.
    let composed = look[8] & 0xf == 3;
    if let Some((before, when)) = last.as_ref() {
        if !composed && *before == asked && now.duration_since(*when) < WEARS_RUN {
            regs.rax = 1;
            let n = WEARS_SKIPPED.fetch_add(1, Relaxed) + 1;
            if n == 1 || n % 1000 == 0 {
                say(format_args!("{} wears: a repeat of the last request for the same ped was left out ({n} so far)", lead.name));
            }
        }
    }
    *last = Some((asked, now));
}

/// Entry of the routine that builds a ped dressed: `ecx` the model number, `rdx` the appearance.
unsafe extern "C" fn build_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    ready_early();
    let number = (regs.rcx as u32 & NO_MODEL) as usize;
    let Some(lead) = LEADS
        .iter()
        .find(|l| l.known() && l.number.load(Relaxed) == number)
    else {
        // "Swap places": a ped of the character a lead plays as.
        if let Some(lead) = LEADS.iter().find(|l| {
            l.played() && number != NO_MODEL as usize && l.other_number.load(Relaxed) == number
        }) {
            swap_in(lead, regs, "built", 0);
        }
        return;
    };
    let wearing = lead.wearing();
    if wearing {
        lead.arm_startup_settle_after_build();
    }
    // A borrowed character record is released only in `create_entered`, at the start of a new
    // world session. Restoring it while the old complete-body ped is still alive can crash the
    // game even when the next build is Lucia's own model or appearance-only mode.
    if wearing && lead.body_theirs() {
        // "Body: theirs": the model's number is the character's, the look the one picked.
        let other = lead.other_number.load(Relaxed) as u64;
        let current = lead.look.load(Relaxed) as u64;
        let look = lead.body_build_look() as u64;
        if look != 0 && look != current {
            say(format_args!(
                "{} wears: body build discarded a look filed for another model; using {}'s own model-matched look instead",
                lead.name,
                settings::character(lead.index).name
            ));
        }
        lead.body_files();
        if body_lend(lead) {
            wears_said(
                lead,
                "body: theirs: built from the selected complete model with Lucia's systems lent",
                regs.rdx,
                0,
                regs.ret,
            );
            regs.rcx = (regs.rcx & !u64::from(NO_MODEL)) | other;
            if look != 0 {
                regs.rdx = look;
            }
            return;
        }
        // The record borrow is the safety boundary. If any word could not be installed and
        // checked, keep Lucia's own model for this build rather than creating a Mandy ped that
        // has lost Lucia's voice, melee or prototype systems.
        crate::overlay::set_status("整身替换已安全回退：未写入 Lucia 系统数据，本帧继续使用原模型");
    }
    let naked = lead.naked_look.load(Relaxed) as u64;
    if wearing && lead.index == 0 && lead.naked.load(Relaxed) && naked != 0 {
        wears_said(
            lead,
            "built in the naked look (a copy of her, for a cutscene)",
            regs.rdx,
            0,
            regs.ret,
        );
        regs.rdx = naked;
        return;
    }
    let wardrobe_fixed = lead.wardrobe_look.load(Relaxed) as u64;
    if wearing && lead.index == 0 && settings::wardrobe_preset() && wardrobe_fixed != 0 {
        wears_said(
            lead,
            "built in the selected mod wardrobe preset (a copy of her, for a cutscene)",
            regs.rdx,
            0,
            regs.ret,
        );
        regs.rdx = wardrobe_fixed;
        return;
    }
    let current = lead.merge_current.load(Relaxed) as u64;
    if wearing
        && current != 0
        && lead.index == 0
        && settings::lucia_clothes()
        && !lead.merge_stale.load(Relaxed)
    {
        wears_said(
            lead,
            "built in the Lucia's-clothes look she wears now (a copy of her, for a cutscene)",
            regs.rdx,
            0,
            regs.ret,
        );
        regs.rdx = current;
        return;
    }
    lead.merge_hold.store(current == 0, Relaxed);
    let worn = lead.worn(regs.rdx);
    lead.merge_hold.store(false, Relaxed);
    if let Some(look) = worn.filter(|look| *look != 0) {
        lead.files_this_session(look);
        wears_said(
            lead,
            if wearing {
                "built in the other look"
            } else {
                "built in their own default look"
            },
            regs.rdx,
            0,
            regs.ret,
        );
        regs.rdx = look;
    }
}

/// Entry of the make-the-player routine (a session starts): the looks' files are asked for anew.
unsafe extern "C" fn create_entered(_regs: *mut Regs) {
    if IN_TICK.load(Relaxed) {
        return;
    }
    // The old session's world and every preview entity in it are already gone. The VISE script
    // notices the missing entity on its next tick and drops the stale handle.
    PREVIEW_CONFIRMABLE.store(false, Relaxed);
    if let Ok(mut id) = PREVIEW_ID.lock() {
        *id = None;
    }
    FIRST_WORLD_FRAME_PENDING.store(true, Relaxed);
    for lead in &LEADS {
        settle_body_lend_for_session(lead);
        BODY_SWITCH_WAIT_SAID[lead.index].store(false, Relaxed);
        // Runtime composed looks do not survive a game session. Clear the old model's layers
        // before the new session asks for looks, so a Vicki outfit can never become Lucia's base.
        lead.reset_session_runtime();
        if (lead.index == 0 && settings::custom_model().is_some())
            || photos::slot(settings::character(lead.index).id).is_some()
        {
            lead.other.store(0, Relaxed);
            lead.other_number.store(NO_MODEL as usize, Relaxed);
            lead.other_record.store(0, Relaxed);
            lead.filed.store(0, Relaxed);
            lead.look.store(0, Relaxed);
            lead.body_look.store(0, Relaxed);
            lead.status.store(NOT_YET, Relaxed);
        }
        // Asked for at once, and again when the lead's ped is built (`files_this_session`):
        // the game puts the save's outfit together from what is loaded by then.
        if lead.wearing() {
            let files = lead.files_look();
            if files != 0 {
                ask_files(lead.number.load(Relaxed) as u32, files);
                say(format_args!(
                    "{} wears: a session starts: the look's files are asked for",
                    lead.name
                ));
            } else {
                say(format_args!(
                    "{} wears: a session starts: the selected custom model will resolve after the build settles",
                    lead.name
                ));
            }
        } else if settings::swapped(lead.index)
            && !settings::restore()
            && lead.known()
            && lead.own_look.load(Relaxed) != 0
        {
            // A lead who is themselves again after playing as someone else: their own look's
            // files, asked for as early as a worn look's are, so that the game has them when it
            // puts the save's outfit together.
            ask_files(
                lead.number.load(Relaxed) as u32,
                lead.own_look.load(Relaxed),
            );
            say(format_args!(
                "{} is themselves again: a session starts: their own look's files are asked for",
                lead.name
            ));
        }
        lead.loaded.store(false, Relaxed);
        // The base skin's look went with the session before: made again at the first request.
        lead.skin_made.store(false, Relaxed);
        lead.skin_stale.store(true, Relaxed);
        // Lucia's clothes: the made look went with the session before too.
        lead.merge_stale.store(true, Relaxed);
        lead.merge_current.store(0, Relaxed);
        lead.body_repair_done.store(false, Relaxed);
        if let Ok(mut pending) = lead.guest_redo.lock() {
            *pending = None;
        }
        if let Ok(mut saved) = lead.naked_back.lock() {
            *saved = None;
        }
        if let Ok(mut saved) = lead.user_back.lock() {
            *saved = None;
        }
        lead.preset_retry.store(0, Relaxed);
        lead.wardrobe_look.store(0, Relaxed);
        lead.wardrobe_look_slot.store(0, Relaxed);
        lead.clear_wardrobe_retry();
        let startup_wardrobe = settings::wardrobe_preset()
            || (lead.index == 0 && settings::custom_model().is_some() && !settings::restore())
            || (lead.index == 0
                && !settings::fixed_preset()
                && settings::default_outfit().is_some());
        if startup_wardrobe {
            if startup_model_needs_settle(
                lead.index,
                settings::character(lead.index).key,
                settings::restore(),
                settings::fixed_preset(),
                settings::wardrobe_preset(),
                lead.index == 0 && settings::custom_model().is_some(),
                settings::default_outfit().is_some(),
            ) {
                lead.begin_startup_settle();
                say(format_args!(
                    "{} startup: holding the first automatic outfit until the selected model settles",
                    lead.name
                ));
            }
            lead.wardrobe_retry_in(std::time::Duration::ZERO);
        }
        // "Swap places": the lead's own look for the character's model, asked for at once too.
        lead.stand_in_asked.store(false, Relaxed);
        lead.body_asked.store(false, Relaxed);
        if lead.body_theirs() {
            lead.body_files();
        }
        if lead.played() {
            lead.stand_in_files();
        }
    }
    if let Ok(mut last) = WEARS_LAST.lock() {
        *last = None;
    }
    if let Ok(mut seen) = PIECES_SEEN.lock() {
        seen.clear();
    }
    if let Ok(mut said) = GUARDED.lock() {
        said.clear();
    }
}

fn remember_user_before_preset(lead: &Lead) {
    if settings::fixed_preset() {
        return;
    }
    let user = lead.saved_player_look();
    if user != 0 {
        lead.remember_user_look(user as u64);
    }
}

fn announce_guest_outcome(outfit: &roster::GuestOutfit, outcome: GuestOutcome) {
    let name = format!("{} · {}", outfit.category, outfit.label);
    match outcome {
        GuestOutcome::Acquired => {
            let message = format!("获得了：{name}");
            crate::overlay::set_status(message.clone());
            crate::overlay::show_toast(message);
        }
        GuestOutcome::Applied => {
            crate::overlay::set_status(format!("已换上整套服装：{name}"));
        }
        GuestOutcome::Pending => {}
    }
}

/// The first automatic outfit after a restart must wait when the player selected a complete or
/// recorded model and there is a saved outfit to compose. Original Lucia keeps her immediate
/// path because no foreign head material has to be bound.
fn startup_model_needs_settle(
    lead: usize,
    selected_key: u64,
    restore: bool,
    fixed_preset: bool,
    wardrobe_preset: bool,
    custom_model: bool,
    default_outfit: bool,
) -> bool {
    if restore || lead != 0 || (selected_key == 0 && !custom_model) {
        return false;
    }
    wardrobe_preset || custom_model || (!fixed_preset && default_outfit)
}

fn supersedes_pending_transition(action: crate::overlay::PanelAction) -> bool {
    use crate::overlay::PanelAction as A;
    matches!(
        action,
        A::Apply
            | A::SetDefault
            | A::Naked
            | A::Restore
            | A::SelectMandy
            | A::SelectLucia
            | A::SelectVicki
            | A::SelectBailey
            | A::SelectPhoto(_)
            | A::ConfirmPhoto(_)
            | A::DeletePhoto(_)
            | A::ConfirmPreview
    )
}

/// The modal on-screen panel. Its overlay thread owns the `=` key timer; this game thread only
/// consumes one deliberate mouse action at a time, so browsing never composes or loads an outfit.
fn preset_keys(lead: &Lead) {
    if crate::overlay::is_open() && settings::default_outfit().is_none() {
        if let Ok(saved) = lead.current_default_outfit() {
            if settings::save_default_outfit(saved) {
                say(format_args!(
                    "{} wears: first panel open captured the current clothing as the persistent default outfit",
                    lead.name
                ));
            }
        }
    }
    // The overlay hides as soon as Apply is clicked or a slot is double-clicked. The action is
    // intentionally still consumed here on the game thread, where the composer and dress calls
    // are legal; requiring the panel to remain open added a game frame or more before the outfit
    // even started loading.
    let Some((action, slot)) = crate::overlay::take_action() else {
        return;
    };
    if action == crate::overlay::PanelAction::Close {
        crate::overlay::set_open(false);
        return;
    }
    // A deliberate panel action always supersedes every delayed retry of the previous choice.
    // Otherwise an unloaded outfit can keep re-queueing itself and overwrite a later clothes or
    // model selection even after the user already chose something else.
    if supersedes_pending_transition(action) {
        lead.cancel_pending_transitions();
    }
    match action {
        crate::overlay::PanelAction::SearchPhoto(i) => {
            crate::overlay::set_status(photos::search(at(0), i));
            return;
        }
        crate::overlay::PanelAction::ConfirmPhoto(i) => {
            match photos::confirm(at(0), i) {
                Ok(message) => {
                    lead.invalidate_live_model(photos::SLOTS[i].0);
                    let was_fixed_preset = settings::fixed_preset();
                    let base_id = settings::character(0).id;
                    if !matches!(base_id, "lucia" | "mandy" | "vicki" | "bailey")
                        || photos::slot(base_id).is_some()
                    {
                        let _ = settings::select_character(0, "mandy");
                    }
                    if !settings::select_custom_model_with_user_preset(Some(i)) {
                        crate::overlay::set_status(format!(
                            "{message}；模型槽已保存，但选择写入配置失败，原设置保持不变"
                        ));
                        return;
                    }
                    if was_fixed_preset {
                        lead.preset_once.store(true, Relaxed);
                    }
                    lead.clear_wardrobe_retry();
                    lead.reset_character_runtime();
                    lead.live_model_applied.store(true, Relaxed);
                    crate::overlay::set_open(false);
                    match lead.apply_custom_model_live(i) {
                        Ok(true) => {
                            let outfit_pending = settings::default_outfit().is_some()
                                && !lead.apply_default_outfit();
                            if outfit_pending {
                                crate::overlay::set_status(format!(
                                    "{message}；模型已应用，默认露西亚服装正在继续加载"
                                ));
                            } else {
                                crate::overlay::set_status(format!(
                                    "{message}；已立即套用，并兼容按原版服装槽更换露西亚衣服、头发和妆容"
                                ));
                            }
                        }
                        Ok(false) => crate::overlay::set_status(format!(
                            "{message}；已合成，游戏正在自动应用"
                        )),
                        Err(reason) => {
                            let retrying = lead.schedule_live_model_retry(false);
                            crate::overlay::set_status(if retrying {
                                format!("{message}；实时套用等待资源：{reason}")
                            } else {
                                format!(
                                    "{message}；模型资源加载超时，请重新选择或重载存档：{reason}"
                                )
                            });
                        }
                    }
                }
                Err(reason) => crate::overlay::set_status(reason),
            }
            return;
        }
        crate::overlay::PanelAction::DeletePhoto(i) => {
            let was_active = settings::custom_model() == Some(i);
            lead.invalidate_live_model(photos::SLOTS[i].0);
            let mut restored_base = false;
            let mut restored_default = true;
            if was_active {
                lead.mark_fixed_preset_override();
                if !settings::select_custom_model_with_user_preset(None) {
                    crate::overlay::set_status(
                        "未能清除当前自定义模型选择，模型槽未删除；请稍后重试",
                    );
                    return;
                }
                let base = settings::character(0).id;
                if matches!(base, "lucia" | "mandy" | "vicki" | "bailey") {
                    lead.reset_character_runtime();
                    lead.invalidate_live_model(base);
                    restored_base = lead
                        .apply_full_look_live(base, "the restored fixed model")
                        .unwrap_or(false);
                }
                if settings::default_outfit().is_some() {
                    restored_default = lead.apply_default_outfit();
                }
            }
            match photos::remove(i) {
                Ok(Some(_)) if was_active && restored_base && restored_default => {
                    crate::overlay::set_status(
                        "已切回基础模型和默认服装，并删除该自定义槽位及其模组资源引用",
                    )
                }
                Ok(Some(_)) if was_active => crate::overlay::set_status(
                    "已删除该自定义槽位；基础模型或默认服装仍在自动加载，模组会随后应用",
                ),
                Ok(Some(_)) => {
                    crate::overlay::set_status("已删除该自定义模型槽位，并释放模组持有的资源引用")
                }
                Ok(None) => crate::overlay::set_status("该槽位已经是空的"),
                Err(reason) => crate::overlay::set_status(reason),
            }
            return;
        }
        crate::overlay::PanelAction::CancelPreview => {
            cancel_preview();
            crate::overlay::set_status("已取消世界预览；当前主角、存档和服装都没有改变");
            return;
        }
        crate::overlay::PanelAction::ConfirmPreview => {
            let Some(id) = preview_id() else {
                crate::overlay::set_status("当前没有可确认的世界预览，请先单击一张人物卡");
                return;
            };
            if !preview_confirmable() {
                crate::overlay::set_status("当前模型已经是保存的选择，无需再次确认");
                return;
            }
            let name = preview_name().unwrap_or(id);
            let was_fixed = settings::fixed_preset();
            if settings::select_character(lead.index, id) {
                cancel_preview();
                lead.naked.store(false, Relaxed);
                lead.naked_retry.store(0, Relaxed);
                lead.clear_merge_retry();
                lead.clear_wardrobe_retry();
                lead.preset_retry.store(0, Relaxed);
                lead.skin_retry.store(0, Relaxed);
                lead.reset_character_runtime();
                if was_fixed {
                    lead.preset_once.store(true, Relaxed);
                }
                BODY_SWITCH_WAIT_SAID[lead.index].store(false, Relaxed);
                crate::overlay::set_status(format!(
                    "已保存 {name}；返回主菜单并读取最近存档后生效，重新进入后无需再次确认"
                ));
                say(format_args!(
                    "{} protagonist: confirmed {} and saved the selection; next player build will use it without re-confirmation",
                    lead.name,
                    name
                ));
            } else {
                crate::overlay::set_status(format!(
                    "未能保存 {name}：模型记录或配置文件写入失败，原设置保持不变"
                ));
            }
            return;
        }
        _ => {}
    }
    if let Some(id) = action.character_id() {
        let name = action.character_name().unwrap_or(id);
        if let Some(index) = photos::slot(id) {
            if photos::get(index).is_none() {
                crate::overlay::set_status("这个自定义槽还没有保存模型，请先扫描附近女性");
                return;
            }
            // The saved catalogue row is already immutable evidence from scanning. Do not require
            // `lookup()`/`photo_valid()` here: that check failed whenever streaming or a save
            // transition had unloaded the model, which made offline custom slots unselectable
            // before `full_look_for()` even got a chance to request them again.
            let was_fixed_preset = settings::fixed_preset();
            let base = settings::character(0).id;
            if !matches!(base, "lucia" | "mandy" | "vicki" | "bailey") {
                let _ = settings::select_character(0, "mandy");
            }
            if !settings::select_custom_model_with_user_preset(Some(index)) {
                crate::overlay::set_status("自定义槽选择保存失败，当前外观保持不变");
                return;
            }
            if was_fixed_preset {
                lead.preset_once.store(true, Relaxed);
            }
            lead.clear_wardrobe_retry();
            // An explicit slot click must rebuild its runtime state from the currently selected
            // model. Reusing a stale cache from before a cutscene or preset replay mixed one
            // model's body with another model's clothes.
            lead.begin_live_model_application(id);
            crate::overlay::set_open(false);
            match lead.apply_custom_model_live(index) {
                Ok(true) => crate::overlay::set_status(format!(
                    "已立即把 {name} 的完整外观套用到当前主角；无需重开游戏"
                )),
                Ok(false) => {
                    crate::overlay::set_status(format!("{name} 已合成，游戏正在自动应用到当前主角"))
                }
                Err(reason) => {
                    let retrying = lead.schedule_live_model_retry(false);
                    crate::overlay::set_status(if retrying {
                        format!("未能实时套用 {name}：{reason}；已保留当前外观")
                    } else {
                        format!("{name} 的模型资源加载超时，请重新选择或重载存档：{reason}")
                    });
                }
            }
            return;
        }
        if !matches!(id, "lucia" | "mandy" | "vicki" | "bailey") {
            crate::overlay::set_status("该模型选项已删除；仅支持四个固定模型和六个自定义槽");
            return;
        }
        let borrowed_body_in_world = settings::body_theirs(0) || lead.other.load(Relaxed) != 0;
        let was_fixed_preset = settings::fixed_preset();
        if !settings::select_character(0, id) {
            crate::overlay::set_status(format!("未能保存 {name}，当前模型保持不变"));
            return;
        }
        if was_fixed_preset {
            lead.preset_once.store(true, Relaxed);
        }
        // The INI now names the fixed model for the next world rebuild, but this session uses a
        // complete composed appearance on the current safe skeleton so the click is visible now.
        // Always re-resolve an explicitly chosen fixed model (especially Lucia after borrowed
        // body play). The composer's signature cache still makes an unchanged rebuild immediate.
        lead.begin_live_model_application(id);
        lead.clear_wardrobe_retry();
        crate::overlay::set_open(false);
        match lead.apply_full_look_live(id, "the selected fixed model") {
            Ok(true) if id == "lucia" && borrowed_body_in_world => crate::overlay::set_status(
                "已切回露西亚外观；本局底层仍在借用上一个角色记录，原版手机、剧情和动作需返回主菜单读取存档后才完整恢复。露西亚选择已保存，下次启动不再借用",
            ),
            Ok(true) => crate::overlay::set_status(format!(
                "已立即切换为 {name} 的外观；下次读档将使用该固定完整模型"
            )),
            Ok(false) => {
                crate::overlay::set_status(format!("{name} 已合成，游戏正在自动应用到当前主角"))
            }
            Err(reason) => {
                let retrying = lead.schedule_live_model_retry(false);
                crate::overlay::set_status(if retrying {
                    format!("未能实时套用 {name}：{reason}；已保存选择，正在等待资源自动重试")
                } else {
                    format!("{name} 的模型资源加载超时，已保存选择；请重新点击或重载存档：{reason}")
                });
            }
        }
        return;
    }
    if !lead.composition_ready() {
        return;
    }
    match action {
        crate::overlay::PanelAction::Apply => {
            if !crate::overlay::entry_filled(slot) {
                crate::overlay::set_status(if settings::is_native_slot(slot) {
                    format!(
                        "{} 尚在导入 Mandy 原生服装哈希，请稍后再试",
                        crate::overlay::entry_label(slot)
                    )
                } else {
                    format!(
                        "{} 是空槽，请先保存一套衣服",
                        crate::overlay::entry_label(slot)
                    )
                });
                return;
            }
            // A panel application writes a composed runtime look but cannot rewrite the native
            // wardrobe's private "current outfit" record. Seed the next native entry from the
            // visible look instead of allowing that stale record to overwrite it.
            lead.mark_wardrobe_sync_needed();
            remember_user_before_preset(lead);
            let native = settings::is_native_slot(slot);
            let was_fixed_preset = settings::fixed_preset();
            if native
                && !keeps_mandy_source_beauty(
                    settings::character(lead.index).id,
                    settings::custom_model(),
                )
            {
                crate::overlay::forget_guest_slot();
                lead.clear_merge_retry();
                crate::overlay::set_open(false);
                if was_fixed_preset {
                    lead.preset_once.store(true, Relaxed);
                }
                crate::overlay::set_status(format!(
                    "正在把 {} 合成到 {} 的身体；当前玩家发型、妆容和饰品保持不变",
                    crate::overlay::entry_label(slot),
                    lead.selected_model_name()
                ));
                match lead.apply_native_preset(slot) {
                    Ok(true) => crate::overlay::set_status(format!(
                        "已应用 {}；{} 的身体、当前玩家发型和妆容均保持不变",
                        crate::overlay::entry_label(slot),
                        lead.selected_model_name()
                    )),
                    Ok(false) => crate::overlay::set_status(format!(
                        "{} 已合成，游戏正在自动应用",
                        crate::overlay::entry_label(slot)
                    )),
                    Err(reason) => crate::overlay::set_status(format!(
                        "未能应用 {}：{reason}",
                        crate::overlay::entry_label(slot)
                    )),
                }
            } else if native {
                crate::overlay::forget_guest_slot();
                lead.clear_merge_retry();
                // Mandy's original looks already exist in the game. Apply one directly and leave
                // `lucia_preset` as user afterwards, so the game's wardrobe is not locked again.
                settings::select_native_look_once(slot);
                // Re-resolve the selected model key every time. `live_model_applied` can make the
                // lead appear as Mandy while the cached `other`/look-count fields still belong to
                // the previously applied model (for example Bailey). Using that stale cache here
                // applied Bailey's model and look while the UI correctly said Mandy.
                let synced = lead.take(settings::character(lead.index).key);
                lead.preset_once.store(true, Relaxed);
                lead.preset_once_retry.store(60, Relaxed);
                // Return focus before asking the game to dress the ped. This is a direct native
                // look, not a composer rebuild, so it normally completes on this game frame.
                crate::overlay::set_open(false);
                if synced && lead.put_on() {
                    lead.preset_once_retry.store(0, Relaxed);
                    crate::overlay::set_status(format!(
                        "已立即更换为 {}；游戏衣柜仍可继续正常换装",
                        crate::overlay::entry_label(slot)
                    ));
                } else {
                    crate::overlay::set_status(format!(
                        "正在立即应用 {}；若人物资源尚未载入，会自动重试",
                        crate::overlay::entry_label(slot)
                    ));
                }
            } else if let Some(outfit) = crate::overlay::guest_outfit(slot) {
                let part = crate::overlay::selected_part();
                crate::overlay::remember_guest_slot(slot);
                if settings::fixed_preset() {
                    settings::select_user_preset();
                    // The every-frame hook sees fixed -> user. Consume its one-shot marker so
                    // it does not put the captured game outfit back over this guest look.
                    lead.preset_once.store(true, Relaxed);
                }
                // The composer asks for source assets on this game thread, so return focus first
                // and let the game render while it waits instead of holding the modal over it.
                crate::overlay::set_open(false);
                crate::overlay::set_status(format!(
                    "正在直接加载 {} 的“{}”；不需要先遇到来源角色，当前模型的脸和身体保持固定",
                    crate::overlay::entry_label(slot),
                    part.label()
                ));
                match lead.apply_guest_outfit(outfit, part) {
                    Ok(outcome) => {
                        announce_guest_outcome(outfit, outcome);
                        if outcome == GuestOutcome::Pending {
                            crate::overlay::set_status(format!(
                                "{} 正在加载，请稍候；系统会自动换上，不要重复点击",
                                crate::overlay::entry_label(slot)
                            ));
                        }
                    }
                    Err(reason) => crate::overlay::set_status(format!(
                        "未能应用 {}：{reason}",
                        crate::overlay::entry_label(slot)
                    )),
                }
                return;
            } else {
                crate::overlay::forget_guest_slot();
                lead.clear_merge_retry();
                settings::select_wardrobe_preset(slot);
                crate::overlay::set_status(format!(
                    "正在应用 {}：面板已收起，游戏会立即加载；按 = 可重新打开",
                    crate::overlay::entry_label(slot)
                ));
                // A foreground modal window can sharply lower the game's frame rate. Returning
                // focus now lets the game load and apply the outfit at normal speed.
                crate::overlay::set_open(false);
            }
            say(format_args!(
                "{} wears: applied {} from the modal panel",
                lead.name,
                crate::overlay::entry_label(slot)
            ));
        }
        crate::overlay::PanelAction::SetDefault => {
            crate::overlay::set_open(false);
            match lead.save_current_as_default() {
                Ok(count) => {
                    lead.clear_wardrobe_retry();
                    crate::overlay::set_status(format!(
                        "已把当前这套服装设为默认（{count} 个稳定服装组件）；以后点“恢复默认服装”会立即切回"
                    ));
                    say(format_args!(
                        "{} wears: saved the current clothing as the persistent default outfit ({count} pieces)",
                        lead.name
                    ));
                }
                Err(reason) => {
                    crate::overlay::set_status(format!("未能设置默认服装：{reason}"));
                }
            }
        }
        crate::overlay::PanelAction::Naked => {
            let was_on = lead.naked.load(Relaxed);
            toggle_naked(lead);
            if lead.naked.load(Relaxed) != was_on {
                crate::overlay::set_open(false);
            }
        }
        crate::overlay::PanelAction::RestoreFitnessBody => {
            crate::overlay::set_open(false);
            match lead.restore_mandy_body() {
                Ok(true) => crate::overlay::set_status(
                    "已恢复 Mandy 原生身体、肤色与材质；当前发型、妆容、纹身和服装保持不变",
                ),
                Ok(false) => {
                    crate::overlay::set_status("原生身体已合成，游戏首次应用被拒绝，正在自动重试")
                }
                Err(reason) => {
                    crate::overlay::set_status(format!("未能恢复 Mandy 原生身体：{reason}"))
                }
            }
        }
        crate::overlay::PanelAction::Restore => {
            crate::overlay::forget_guest_slot();
            lead.clear_merge_retry();
            lead.mark_wardrobe_sync_needed();
            lead.naked.store(false, Relaxed);
            lead.naked_retry.store(0, Relaxed);
            lead.mark_fixed_preset_override();
            settings::select_user_preset();
            // Prefer the persistent default built from stable hashes. Fall back to the legacy
            // in-memory capture for users upgrading from a build without lucia_default_outfit.
            let restored = if settings::default_outfit().is_some() {
                lead.apply_default_outfit()
            } else {
                lead.restore_user_preset()
            };
            say(format_args!(
                "{} wears: the outfit from before the presets is selected",
                lead.name
            ));
            crate::overlay::set_status(if restored {
                "已立即恢复默认服装"
            } else {
                "默认服装已合成或正在等待资源；请勿重复点击，模组会自动重试"
            });
            crate::overlay::set_open(false);
        }
        crate::overlay::PanelAction::Close => crate::overlay::set_open(false),
        crate::overlay::PanelAction::SelectMandy
        | crate::overlay::PanelAction::SelectLucia
        | crate::overlay::PanelAction::SelectVicki
        | crate::overlay::PanelAction::SelectBailey
        | crate::overlay::PanelAction::SelectPhoto(_)
        | crate::overlay::PanelAction::SearchPhoto(_)
        | crate::overlay::PanelAction::ConfirmPhoto(_)
        | crate::overlay::PanelAction::DeletePhoto(_)
        | crate::overlay::PanelAction::ConfirmPreview
        | crate::overlay::PanelAction::CancelPreview => {}
    }
}

fn toggle_naked(lead: &Lead) {
    if !lead.wearing() {
        crate::overlay::set_status("裸装不可用：当前还没有找到可替换的 Mandy 人物模型");
        return;
    }
    lead.cancel_pending_transitions();
    if !lead.naked.load(Relaxed) {
        let Some(look) = lead.naked_made() else {
            say(format_args!(
                "{} wears: naked could not be prepared; the worn look is kept",
                lead.name
            ));
            crate::overlay::set_status(
                "裸装准备失败：请等人物和当前服装完全显示后，再点一次“开 / 关 裸装”",
            );
            return;
        };
        lead.naked.store(true, Relaxed);
        say(format_args!("{} wears: naked on", lead.name));
        if !lead.dress_player(look as usize, "the naked look") {
            lead.naked_retry.store(300, Relaxed);
            crate::overlay::set_status(
                "裸装已开启，正在等待游戏加载裸装资源；资源就绪后会自动应用",
            );
        } else {
            crate::overlay::set_status("裸装已开启；再次点击“开 / 关 裸装”恢复之前的整套衣服");
        }
    } else {
        lead.naked.store(false, Relaxed);
        lead.naked_retry.store(0, Relaxed);
        let saved = lead.saved_player_look();
        let back = match saved {
            0 => match lead.merge_current.load(Relaxed) {
                0 => lead.look.load(Relaxed),
                current => current,
            },
            saved => saved,
        };
        say(format_args!(
            "{} wears: naked off, {}",
            lead.name,
            if saved != 0 {
                "the outfit actually worn before is put back"
            } else {
                "no saved player outfit: the picked look is put back"
            }
        ));
        lead.dress_player(back, "the outfit she wore");
        crate::overlay::set_status("裸装已关闭，已恢复之前的整套衣服");
    }
}

/// A brand-new installation starts from a clean runtime state on the first usable in-world
/// frame: release all composed/model caches, drop retained dynamic model references in the VISE
/// worker, and put Mandy in her native look 0 (the initial outfit). The settings bootstrap is
/// one-shot; later sessions preserve whatever the player selected.
fn bootstrap_first_install_world_frame() {
    if !settings::select_character(0, "mandy") {
        say(format_args!(
            "first install: could not persist the initial Mandy selection; using current defaults"
        ));
    }
    for lead in &LEADS {
        lead.release_cached_model_states();
    }
    release_dynamic_model_cache();

    let lead = &LEADS[0];
    lead.other.store(0, Relaxed);
    lead.other_number.store(NO_MODEL as usize, Relaxed);
    lead.other_record.store(0, Relaxed);
    lead.filed.store(0, Relaxed);
    lead.look.store(0, Relaxed);
    lead.body_look.store(0, Relaxed);
    lead.status.store(NOT_YET, Relaxed);
    lead.loaded.store(false, Relaxed);
    clear_first_entry_outfit_cache(lead);
    lead.preset_once.store(false, Relaxed);
    lead.preset_once_retry.store(0, Relaxed);

    let key = settings::character(0).key;
    let ready = lead.wearing();
    let look = lead.look.load(Relaxed);
    let done =
        ready && look != 0 && lead.dress_player(look, "the first-install Mandy initial outfit");
    if !done && look != 0 {
        if let Ok(mut redo) = lead.merge_redo.lock() {
            *redo = Some((
                look,
                std::time::Instant::now() + MERGE_RETRY_DELAY,
                GUEST_MERGE_RETRIES,
                lead.model_generation_now(),
            ));
        }
    }
    crate::overlay::set_status(if done {
        "首次安装初始化完成：已清理缓存并切换到 Mandy 初始服装"
    } else {
        "首次安装初始化：已清理缓存，正在应用 Mandy 初始服装"
    });
    say(format_args!(
        "first install: released model/composer caches and started {} as Mandy key {key:#018x}, look 0 initial outfit ({})",
        lead.name,
        if done { "applied" } else { "queued" }
    ));
}

fn clear_first_entry_outfit_cache(lead: &Lead) {
    lead.wardrobe_look.store(0, Relaxed);
    lead.wardrobe_look_slot.store(0, Relaxed);
    lead.wardrobe_retry_due
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
}

/// Before the game's every-frame removal of peds, on its own thread: acts on a change of a
/// lead's character or look, or of the mod on/off.
unsafe extern "C" fn tick(_regs: *mut Regs) {
    if TICKS.fetch_add(1, Relaxed) == 0 {
        say(format_args!("the every-frame hook runs"));
    }
    if IN_TICK.swap(true, Relaxed) {
        return;
    }
    if FIRST_WORLD_FRAME_PENDING.load(Relaxed)
        && local_player() != 0
        && FIRST_WORLD_FRAME_PENDING.swap(false, Relaxed)
        && settings::consume_first_entry()
    {
        bootstrap_first_install_world_frame();
    }
    if TICKS.load(Relaxed).is_multiple_of(30)
        && keeps_mandy_source_beauty(settings::character(0).id, settings::custom_model())
        && !LEADS[0].body_repair_done.load(Relaxed)
        && !LEADS[0].startup_settle_blocking()
        && LEADS[0].has_foreign_body()
    {
        match LEADS[0].restore_mandy_body() {
            Ok(true) => {
                LEADS[0].body_repair_done.store(true, Relaxed);
                crate::overlay::set_status(
                    "已自动恢复 Mandy 原生身体、肤色与材质；当前外观和服装保持",
                );
            }
            Ok(false) => {
                LEADS[0].body_repair_done.store(true, Relaxed);
                crate::overlay::set_status("原生身体已重建，游戏首次应用被拒绝，正在自动重试");
            }
            Err(_) => {}
        }
    }
    preset_keys(&LEADS[0]);
    if !settings::native_slots_imported() && TICKS.load(Relaxed) % 30 == 0 {
        LEADS[0].import_native_wardrobe_presets();
    }
    if crate::overlay::is_open() {
        LEADS[0].prefetch_panel_resources();
        if TICKS.load(Relaxed) % 30 == 0 {
            crate::overlay::redraw();
        }
    }
    for lead in &LEADS {
        if let Some(pending) = lead.take_due_wardrobe_request() {
            lead.finish_wardrobe_request(pending);
        }
        // A native look selected in the panel is a one-shot action. If the first direct dress
        // request raced the ped or its files, try again briefly without engaging the composer.
        let left = lead.preset_once_retry.load(Relaxed);
        if left > 0 {
            lead.preset_once_retry.store(left - 1, Relaxed);
            if left % 5 == 0 && lead.put_on() {
                lead.preset_once_retry.store(0, Relaxed);
                crate::overlay::set_status("所选 Mandy 原生服装已应用，游戏衣柜仍可正常换装");
            } else if left == 1 {
                lead.preset_once.store(false, Relaxed);
                lead.preset_once_retry.store(0, Relaxed);
                crate::overlay::set_status("所选服装暂未应用成功，请按 = 重新打开面板后再选择");
            }
        }
        // A guest source has been requested by its stable model number. Keep checking until the
        // ordinary look's files have arrived; no source ped needs to enter the world.
        if let Some((outfit, part, attempts)) = lead.take_due_guest() {
            match lead.apply_guest_outfit_with_retries(outfit, part, attempts) {
                Ok(outcome) => announce_guest_outcome(outfit, outcome),
                Err(reason) => {
                    crate::overlay::set_status(format!("未能加载“{}”：{reason}", outfit.label,))
                }
            }
        }
        if let Some(pending) = lead.take_due_original_clothes_retry() {
            let fresh = pending.generation == lead.model_generation_now()
                && !lead.naked.load(Relaxed)
                && pending.left > 0;
            let look = fresh.then(|| {
                lead.clothes_merged_from_parts(
                    pending.id,
                    pending.filed,
                    pending.pieces.clone(),
                    pending.rebuilt,
                    false,
                )
            });
            let composed_look = look.flatten();
            let applied = composed_look.is_some_and(|look| {
                lead.dress_player(
                    look as usize,
                    "the requested original Lucia outfit, after its selected model finished loading",
                )
            });
            if applied {
                if let Some(look) = composed_look {
                    lead.merge_current.store(look as usize, Relaxed);
                    lead.remember_player_look(look);
                    lead.clear_wardrobe_retry();
                    lead.queue_local_reapply_once(
                        look as usize,
                        pending.generation,
                        (u64::from(pending.id) << 32) | u64::from(pending.filed),
                        LOCAL_LOOK_SETTLE_DELAY,
                        LOCAL_LOOK_REAPPLIES,
                    );
                }
                crate::overlay::set_status("已换上露西亚原版衣服，并保留当前角色模型");
            } else if fresh {
                lead.requeue_original_clothes_retry(pending);
            }
        }
        // The base skin, made a moment ago and not taken in that frame: asked again, every
        // tenth frame, until it is taken or the count runs out.
        let left = lead.skin_retry.load(Relaxed);
        if left > 0 {
            lead.skin_retry.store(left - 1, Relaxed);
            if left % 10 == 0
                && !lead.naked.load(Relaxed)
                && lead.skin_worn.load(Relaxed)
                && lead.dress_player(lead.look.load(Relaxed), "the base skin, again")
            {
                lead.skin_retry.store(0, Relaxed);
            }
        }
        // The naked look, refused while its files loaded: asked again, every fifth frame.
        let left = lead.naked_retry.load(Relaxed);
        if left > 0 {
            lead.naked_retry.store(left - 1, Relaxed);
            let naked = lead.naked_look.load(Relaxed);
            if !lead.naked.load(Relaxed) || naked == 0 {
                lead.naked_retry.store(0, Relaxed);
            } else if left % 5 == 0 && lead.dress_player(naked, "the naked look, again") {
                lead.naked_retry.store(0, Relaxed);
            }
        }
        // A composed look can be refused while the modal is yielding focus. Keep the made look
        // and ask again shortly; never rebuild it or report a failure on the first refusal.
        let current_generation = lead.model_generation_now();
        let applied_look = lead.merge_current.load(Relaxed);
        let due = lead.merge_redo.lock().ok().and_then(|mut redo| {
            let due = match *redo {
                Some((look, at, left, generation))
                    if generation == current_generation && std::time::Instant::now() >= at =>
                {
                    if !pending_look_still_current(look, applied_look) {
                        // A newer default/preset/model look was applied successfully after this
                        // retry was queued. Replaying the old look would undo that success and
                        // alternate between the two appearances.
                        *redo = None;
                        None
                    } else {
                        Some((look, left, generation))
                    }
                }
                Some((_, _, _, generation)) if generation != current_generation => {
                    // A delayed hook from the previous model must never overwrite a newer choice.
                    *redo = None;
                    None
                }
                _ => None,
            };
            if due.is_some() {
                *redo = None;
            }
            due
        });
        if let Some((look, left, generation)) = due {
            if !lead.naked.load(Relaxed) && look != 0 {
                let taken = lead.composition_ready()
                    && lead.dress_player(
                        look,
                        "the selected composed look, again (its files loaded by now)",
                    );
                if taken {
                    crate::overlay::set_status(format!(
                        "所选服装已应用；{} 的身体和当前玩家发型保持不变",
                        lead.selected_model_name()
                    ));
                } else if left > 1 {
                    if let Ok(mut redo) = lead.merge_redo.lock() {
                        *redo = Some((
                            look,
                            std::time::Instant::now() + MERGE_RETRY_DELAY,
                            left - 1,
                            generation,
                        ));
                    }
                } else {
                    // Preserve the selected fixed/custom generation. A refused look is retried
                    // without letting the legacy put_on/take path replace the model underneath
                    // it; only a new user choice or a world reset may clear live_model_applied.
                    crate::overlay::set_status(
                        "所选服装暂时被游戏拒绝；请走到开阔区域后按 = 重新选择",
                    );
                }
            }
        }
        // Returning from a native Mandy preset: the game can refuse the captured wardrobe look
        // for a few frames while its files load. Ask again without rebuilding the character.
        let left = lead.preset_retry.load(Relaxed);
        if left > 0 {
            lead.preset_retry.store(left - 1, Relaxed);
            let saved = lead.saved_user_look();
            if settings::fixed_preset() || lead.naked.load(Relaxed) || saved == 0 {
                lead.preset_retry.store(0, Relaxed);
            } else if left % 5 == 0
                && lead.dress_player(
                    saved,
                    "the user outfit saved before the fixed preset, again",
                )
            {
                lead.preset_retry.store(0, Relaxed);
            }
        }
        // A mod wardrobe preset saved in the INI is rebuilt with the game's composer. Some of
        // its assets may not be resident immediately after a wardrobe/shop change or a load, so
        // failures back off instead of running the full composer every frame.
        if lead.take_due_wardrobe_retry() {
            let startup_remaining = lead.startup_settle_remaining();
            if let Some(remaining) = startup_remaining.filter(|remaining| !remaining.is_zero()) {
                lead.wardrobe_retry_in(remaining);
            } else {
                let startup = startup_remaining.is_some();
                if lead.naked.load(Relaxed) {
                    lead.clear_wardrobe_retry();
                    if startup {
                        lead.finish_startup_settle();
                    }
                } else if let Some(slot) = lead_custom_slot(lead.index, settings::custom_model()) {
                    match lead.apply_custom_model_live(slot) {
                        Ok(true) => {
                            if settings::default_outfit().is_some() && !lead.apply_default_outfit()
                            {
                                if startup {
                                    lead.delay_startup_settle();
                                }
                                lead.wardrobe_retry_in(STARTUP_MODEL_RETRY_DELAY);
                            } else {
                                lead.clear_wardrobe_retry();
                                if startup {
                                    lead.finish_startup_settle();
                                    say(format_args!(
                                        "{} startup: rebuilt the saved custom model and default outfit after it settled; no manual reselect is needed",
                                        lead.name
                                    ));
                                }
                            }
                        }
                        // A composed look whose first dress request was refused is already queued
                        // on merge_redo. During startup, that is success for the settle gate: the
                        // queued retry must not be replaced by another premature composition.
                        Ok(false) if startup => {
                            lead.finish_startup_settle();
                            lead.clear_wardrobe_retry();
                            say(format_args!(
                                "{} startup: rebuilt the saved custom model after it settled; the game will apply it automatically",
                                lead.name
                            ));
                        }
                        _ => {
                            if startup {
                                lead.delay_startup_settle();
                            }
                            if !lead.schedule_live_model_retry(startup) {
                                crate::overlay::set_status(
                                    "自定义模型资源加载超时；请重新点击模型或重载存档",
                                );
                            }
                        }
                    }
                } else if lead.index == 0
                    && lead.merge_current.load(Relaxed) == 0
                    && !settings::wardrobe_preset()
                    && settings::default_outfit().is_none()
                {
                    let id = lead.selected_model_id();
                    if matches!(id, "lucia" | "mandy" | "vicki" | "bailey") {
                        if lead
                            .apply_full_look_live(id, "the selected fixed model")
                            .is_err()
                        {
                            if !lead.schedule_live_model_retry(lead.startup_settle_blocking()) {
                                crate::overlay::set_status(
                                    "固定模型资源加载超时；请重新点击模型或重载存档",
                                );
                            }
                        } else {
                            lead.clear_wardrobe_retry();
                        }
                    }
                } else if settings::wardrobe_preset() {
                    let done = lead.apply_wardrobe_preset(settings::wardrobe_slot());
                    if startup && done {
                        lead.finish_startup_settle();
                        say(format_args!(
                            "{} startup: rebuilt the saved wardrobe preset after the selected model settled",
                            lead.name
                        ));
                    } else if startup {
                        lead.delay_startup_settle();
                        lead.wardrobe_retry_in(STARTUP_MODEL_RETRY_DELAY);
                    }
                } else if !settings::fixed_preset() && settings::default_outfit().is_some() {
                    if lead.apply_default_outfit() {
                        lead.clear_wardrobe_retry();
                        if startup {
                            lead.finish_startup_settle();
                            say(format_args!(
                                "{} startup: rebuilt the default outfit together with the selected model after it settled; no manual reselect is needed",
                                lead.name
                            ));
                        }
                    } else {
                        if startup {
                            lead.delay_startup_settle();
                        }
                        lead.wardrobe_retry_in(STARTUP_MODEL_RETRY_DELAY);
                    }
                } else {
                    lead.clear_wardrobe_retry();
                    if startup {
                        lead.finish_startup_settle();
                    }
                }
            }
        }
        let key = settings::character(lead.index).key;
        let custom_slot = lead_custom_slot(lead.index, settings::custom_model());
        let live_model_applied = lead.live_model_applied.load(Relaxed);
        let now = (
            key,
            settings::look(lead.index),
            settings::restore() || (key == 0 && custom_slot.is_none() && !live_model_applied),
            settings::preset_state(),
            custom_slot,
        );
        // Consume the one-shot marker in the tick that observes the preset-state transition.
        // The old code would otherwise put the captured pre-preset outfit back immediately.
        let preset_once = lead.preset_once.swap(false, Relaxed);
        let before = {
            let Ok(mut seen) = lead.seen.lock() else {
                continue;
            };
            seen.replace(now)
        };
        // What the run started with is no change.
        let Some(before) = before else { continue };
        if before == now {
            continue;
        }
        let selected_model_changed = before.0 != now.0 || before.4 != now.4;
        if settings::restore() || (selected_model_changed && !lead.live_model_applied.load(Relaxed))
        {
            lead.reset_character_runtime();
        }
        let who = custom_slot
            .and_then(|slot| photos::SLOTS.get(slot).map(|row| row.1))
            .unwrap_or_else(|| settings::character(lead.index).name);
        if now.2 {
            if !before.2 {
                say(format_args!(
                    "{} is now as the game has them ({})",
                    lead.name,
                    if settings::restore() {
                        "the mod is OFF"
                    } else {
                        "no character chosen"
                    }
                ));
                if !lead.live_model_applied.load(Relaxed) {
                    lead.take_off();
                }
            }
        } else {
            say(format_args!(
                "{} now plays as {who}, look {}",
                lead.name, now.1
            ));
            // A preset may also have been selected by editing the INI. Capture the user's last
            // visible outfit before either fixed mode replaces it.
            if before.3 .0 == 0 && now.3 .0 != 0 {
                let user = lead.saved_player_look();
                if user != 0 {
                    lead.remember_user_look(user as u64);
                }
            }
            if before.3 .0 != 0 && now.3 .0 == 0 {
                // F8 or clearing a slot: put the captured user outfit back.
                // A panel-applied native look also moves from fixed to user, but it must stay
                // visible and must not restore the outfit captured by the old fixed preset.
                if !preset_once && !lead.restore_user_preset() && !lead.wearing() {
                    lead.take_off();
                }
            } else if now.3 .0 == 2 {
                // The selected mod wardrobe slot owns the visible outfit.
                lead.apply_wardrobe_preset(now.3 .1 - 1);
            } else if lead.wearing() {
                if let Some(slot) = custom_slot {
                    lead.live_model_applied.store(true, Relaxed);
                    match lead.apply_custom_model_live(slot) {
                        Ok(true) => lead.clear_wardrobe_retry(),
                        Ok(false) => {}
                        Err(reason) => {
                            let retrying = lead.schedule_live_model_retry(false);
                            say(format_args!(
                                "{} model: custom slot {} is {}: {reason}",
                                lead.name,
                                slot + 1,
                                if retrying {
                                    "waiting for its source"
                                } else {
                                    "no longer retrying after loading timeout"
                                }
                            ));
                            if !retrying {
                                crate::overlay::set_status(
                                    "自定义模型资源加载超时；请重新点击模型或重载存档",
                                );
                            }
                        }
                    }
                } else if !lead.live_model_applied.load(Relaxed) {
                    lead.put_on();
                }
            } else {
                // The character cannot be worn: not left in the one before.
                lead.take_off();
            }
        }
    }
    IN_TICK.store(false, Relaxed);
}

/// Places the hooks, all at once with the game's other threads held.
pub fn install(base: usize) -> Result<(), String> {
    BASE.store(base, Relaxed);
    let patches: Vec<Patch> = vec![
        hook::hook_entry(
            base + APPLY_OUTFIT,
            &APPLY_OUTFIT_PROLOGUE,
            outfit_entered,
            "dress hook",
        )?,
        hook::hook_entry(
            base + BUILD_PED,
            &BUILD_PED_PROLOGUE,
            build_entered,
            "build hook",
        )?,
        // The call site is checked against the routine's address, so it is made before the
        // entry above is written (the call's bytes do not change).
        hook::redirect_call(
            base + WRAPPER_DRESS_SITE,
            base + APPLY_OUTFIT,
            dress_called,
            true,
            "repeat filter",
        )?,
        hook::hook_entry(
            base + CREATE_PLAYER,
            &CREATE_PLAYER_PROLOGUE,
            create_entered,
            "session hook",
        )?,
        hook::redirect_call(
            base + EVERY_FRAME_SITE,
            base + EVERY_FRAME_TARGET,
            tick,
            false,
            "every-frame hook",
        )?,
    ];
    hook::write_live(&patches)?;
    say(format_args!(
        "{} hooks placed (dress, build, repeat filter, session, every frame)",
        patches.len()
    ));
    Ok(())
}

/// Whether the bytes at every hook's place are as this game build has them (the runtime may
/// still be setting the code up right after the image appears).
pub fn code_ready(base: usize) -> bool {
    let check = |rva: usize, bytes: &[u8]| {
        let mut b = vec![0u8; bytes.len()];
        mem::bytes(base + rva, &mut b) && b == bytes
    };
    let call = |site: usize, target: usize| {
        let mut b = [0u8; 5];
        mem::bytes(base + site, &mut b) && hook::is_call_to(&b, base + site, base + target)
    };
    check(APPLY_OUTFIT, &APPLY_OUTFIT_PROLOGUE)
        && check(BUILD_PED, &BUILD_PED_PROLOGUE)
        && check(CREATE_PLAYER, &CREATE_PLAYER_PROLOGUE)
        && call(WRAPPER_DRESS_SITE, APPLY_OUTFIT)
        && call(EVERY_FRAME_SITE, EVERY_FRAME_TARGET)
}

#[cfg(test)]
mod tests {
    use super::{
        best_outfit_delta, body_lend_offsets, body_record_can_change, body_worn_leaves_to_game,
        clothing, clothing_part, combine_guest_appearance, combine_guest_appearance_for,
        combine_guest_clothing, composition_has_identity, destination_filed, guest_anatomy,
        guest_beauty, incoming_is_complete_selected_body, is_guest_brows, is_guest_garment,
        is_guest_hair, is_guest_hair_accessory, is_guest_hair_style, is_guest_lashes,
        is_lucia_body_identity, keeps_mandy_source_beauty, known_complete_model_body,
        lead_custom_slot, merge_inherited_model_order, merge_kind_one_layer,
        merge_lucia_clothes_appearance, merge_outfit_patch_layers, merge_signature,
        missing_guest_coverage, mutable_outfit_snapshot, nonzero_look, normalize_mandy_body,
        original_outfit_layers, outfit_delta, outfit_owned_appearance, pending_look_still_current,
        player_appearance_baseline, remember_outfit_snapshot, remove_patch_sources,
        restore_bare_details, restore_previous_outfit_appearance, restored_player_appearance,
        row_body_identity, same_clothing_set, selected_model_key,
        selected_model_needs_clothes_base, split_guest_layers, split_guest_layers_for,
        split_guest_layers_for_character, split_mandy_identity, split_requested_appearance,
        split_requested_appearance_for_character, startup_model_needs_settle,
        supersedes_pending_transition, wardrobe_item_patch, wardrobe_raw_decision, ClothingPart,
        HeadAccessorySlot, Lead, OutfitDelta, OutfitPatch, Pieces, WardrobeRawDecision, BAILEY_KEY,
        GUEST_HAIR, LOCAL_LOOK_REAPPLIES, LOCAL_LOOK_SETTLE_DELAY, MANDY_KEY, MODEL_EYEWEAR,
        MODEL_FACECOVER, MODEL_HEADWEAR, SHARED_BODY_SKIN_LAYER, VICKI_KEY,
        WARDROBE_REQUEST_SETTLE_DELAY,
    };
    use crate::roster;
    use crate::zrox;

    #[test]
    fn pedestrian_models_keep_their_native_face_and_body_record_words() {
        for (character, _, _) in crate::photos::SLOTS {
            assert_eq!(
                body_lend_offsets(character),
                vec![0x25c],
                "{character} must preserve its native face/head identity and prototype"
            );
        }
        for character in ["mandy", "vicki", "bailey"] {
            assert_eq!(
                body_lend_offsets(character).len(),
                21,
                "{character}'s verified full story-head record lend must stay unchanged"
            );
        }
    }

    #[test]
    fn complete_body_keeps_shop_and_wardrobe_compositions() {
        let own_filed = 0x44e2_1c90;
        assert!(body_worn_leaves_to_game(1, 0x7992_8467, own_filed));
        assert!(body_worn_leaves_to_game(3, 0xbea3_eaaa, own_filed));
        assert!(body_worn_leaves_to_game(4, own_filed as u32, own_filed));
        assert!(!body_worn_leaves_to_game(4, 0xbea3_eaaa, own_filed));
        assert!(!body_worn_leaves_to_game(2, 0xbea3_eaaa, own_filed));
    }

    #[test]
    fn mandy_native_outfit_matches_lucias_default_garments() {
        let saved = [
            (0xdfbf_3156, 0x44e2_1c90),
            (0x0f04_1bfd, 0x44e2_1c90),
            (0xa285_e721, 0x44e2_1c90),
        ];
        // Mandy's eighth native look: complete Mandy body/appearance plus the same three
        // garments used by Lucia's saved default outfit.
        let native = [
            (0xda41_b1ae, 0x44e2_1c90),
            (0x9342_c964, 0x44e2_1c90),
            (0xadb2_06b7, 0x44e2_1c90),
            (0x9a20_772d, 0x44e2_1c90),
            (0x806b_7d17, 0x44e2_1c90),
            (0x2d33_8191, 0x44e2_1c90),
            (0x7733_f39e, 0x44e2_1c90),
            (0x8ee4_1e40, 0x44e2_1c90),
            (0xbdee_046e, 0x44e2_1c90),
            (0xa28d_f068, 0x44e2_1c90),
            (0x14e0_819e, 0x44e2_1c90),
            (0xe50b_1137, 0x44e2_1c90),
            (0xe2cf_81e3, 0x44e2_1c90),
            (0x78db_dd55, 0x44e2_1c90),
            (0x1959_e557, 0x44e2_1c90),
            (0xa58d_2940, 0x44e2_1c90),
            (0xe989_04df, 0x44e2_1c90),
            (0x75d9_6b01, 0x44e2_1c90),
            (0xca9a_0cef, 0x44e2_1c90),
            (0xba26_c63b, 0x44e2_1c90),
            (0xe180_d739, 0x44e2_1c90),
            (0x03ff_7512, 0x44e2_1c90),
            (0x53f9_a174, 0x44e2_1c90),
            (0x0a2d_00a2, 0x44e2_1c90),
            (0x72c8_3830, 0x44e2_1c90),
            (0xdfbf_3156, 0x44e2_1c90),
            (0xcb5b_a5db, 0x44e2_1c90),
            (0x4c86_26cc, 0x44e2_1c90),
            (0x0f04_1bfd, 0x44e2_1c90),
            (0x4f8b_73eb, 0x44e2_1c90),
            (0xec48_7e52, 0x44e2_1c90),
            (0xf113_08d5, 0x44e2_1c90),
            (0xd7ec_ebfc, 0x44e2_1c90),
            (0x58ed_26d1, 0x44e2_1c90),
            (0x5d78_8b10, 0x44e2_1c90),
            (0xa285_e721, 0x44e2_1c90),
            (0x09b9_91c8, 0x44e2_1c90),
        ];
        assert!(same_clothing_set(
            &clothing_part(&native, ClothingPart::Whole),
            &saved
        ));
        assert!(!same_clothing_set(
            &clothing_part(&native, ClothingPart::Whole),
            &[saved[0], saved[1]]
        ));
    }

    #[test]
    fn only_the_fixed_mandy_model_imports_source_hair_and_makeup() {
        assert!(keeps_mandy_source_beauty("mandy", None));
        for id in ["lucia", "vicki", "bailey"] {
            assert!(
                !keeps_mandy_source_beauty(id, None),
                "{id} keeps its own beauty"
            );
        }
        assert!(!keeps_mandy_source_beauty("mandy", Some(0)));
    }

    #[test]
    fn fixed_model_choices_resolve_to_their_own_keys() {
        assert_eq!(selected_model_key("mandy"), Some(0x9546_0bfd_b390_7738));
        assert_eq!(selected_model_key("vicki"), Some(0x6307_3d1e_e4a0_783a));
        assert_eq!(selected_model_key("bailey"), Some(roster::CS_BAILEY_MOORE));
        assert_ne!(selected_model_key("mandy"), selected_model_key("bailey"));
    }

    #[test]
    fn startup_settle_waits_only_for_rebuilt_models_with_an_outfit_to_compose() {
        let selected = 0x9546_0bfd_b390_7738;
        assert!(startup_model_needs_settle(
            0, selected, false, false, false, false, true
        ));
        assert!(startup_model_needs_settle(
            0, selected, false, false, true, false, false
        ));
        assert!(startup_model_needs_settle(
            0, 0, false, false, false, true, false
        ));
        // Original Lucia, the mod-off restore path, fixed native presets, and Jason keep their
        // immediate path; the hold must never strand them waiting for a foreign head to settle.
        assert!(!startup_model_needs_settle(
            0, 0, false, false, false, false, true
        ));
        assert!(!startup_model_needs_settle(
            0, selected, true, false, false, false, true
        ));
        assert!(!startup_model_needs_settle(
            0, selected, false, true, false, false, true
        ));
        assert!(!startup_model_needs_settle(
            1, selected, false, false, true, false, true
        ));
    }

    #[test]
    fn merge_signature_is_stable_and_input_sensitive() {
        let pieces = [(0xda41_b1ae, 0x44e2_1c90), (0xab51_fb35, 0x44e2_1c90)];
        let base = merge_signature(&pieces, 0xdf0a_8938, 0x1000);
        assert_eq!(base, merge_signature(&pieces, 0xdf0a_8938, 0x1000));
        assert_ne!(base, merge_signature(&pieces, 0xdf0a_8938, 0x1001));
        assert_ne!(base, merge_signature(&pieces, 0xdf0a_8939, 0x1000));
        assert_ne!(
            base,
            merge_signature(
                &pieces.into_iter().rev().collect::<Vec<_>>(),
                0xdf0a_8938,
                0x1000
            )
        );
    }

    #[test]
    fn appearance_sits_above_mandys_identity_and_below_clothing() {
        let base = [(0x4ede_6da6, 2)];
        let appearance = [(0x5821_a41a, 3), (0x01d2_e4c8, 4)];
        let wearable = [(0xeaba_8bc0, 5)];
        assert_eq!(
            merge_inherited_model_order(&[], &base, &appearance, &wearable),
            [
                (0x4ede_6da6, 2),
                (0x5821_a41a, 3),
                (0x01d2_e4c8, 4),
                (0xeaba_8bc0, 5),
            ]
        );
    }

    #[test]
    fn every_merge_discards_foreign_body_material_maps() {
        let current = [
            (0xda41_b1ae, 0x44e2_1c90),
            (0x5c98_71da, 0x44e2_1c90),
            (0x19cc_4248, 0x44e2_1c90),
            (0x4ddc_4266, 0x44e2_1c90),
            (0xeaba_8bc0, 0x44e2_1c90),
        ];
        let (base, _, _) = split_guest_layers(&current);
        assert!(base.contains(&(0x806b_7d17, 0x44e2_1c90)));
        assert!(base.contains(&(0x2d33_8191, 0x44e2_1c90)));
        assert!(base.contains(&(0x4ddc_4266, 0x44e2_1c90)));
        assert!(!base.contains(&(0x5c98_71da, 0x44e2_1c90)));
        assert!(!base.contains(&(0x19cc_4248, 0x44e2_1c90)));
    }

    #[test]
    fn vicki_identity_is_not_rewritten_to_mandys_body() {
        let body = vec![
            (0x5c98_71da, 0x44e2_1c90),
            (0x19cc_4248, 0x44e2_1c90),
            (0xeaba_8bc0, 0x44e2_1c90),
        ];
        let (vicki_body, _, _) = split_guest_layers_for(&body, false);
        assert!(vicki_body.contains(&(0x5c98_71da, 0x44e2_1c90)));
        assert!(vicki_body.contains(&(0x19cc_4248, 0x44e2_1c90)));
        assert!(!vicki_body.contains(&(0x806b_7d17, 0x44e2_1c90)));
        assert!(!vicki_body.contains(&(0x2d33_8191, 0x44e2_1c90)));

        let (mandy_body, _, _) = split_guest_layers_for(&body, true);
        assert!(mandy_body.contains(&(0x806b_7d17, 0x44e2_1c90)));
        assert!(mandy_body.contains(&(0x2d33_8191, 0x44e2_1c90)));
    }

    #[test]
    fn borrowed_mandy_clothes_keep_baileys_complete_body() {
        let bailey = [
            (0x098b_b855, 0x44e2_1c90), // upper body / hands
            (0x2638_f118, 0x44e2_1c90), // head
            (0x3ece_9d7b, 0x44e2_1c90), // eyes
            (0x9a20_772d, 0x44e2_1c90), // teeth
            (0xcd13_a1a6, 0x44e2_1c90), // lower body / feet
            (0x9b19_2bf8, 0x44e2_1c90), // hair
            (0x8ee4_1e40, 0x44e2_1c90), // lashes
            (0xd0a8_b0a3, 0x44e2_1c90), // Bailey's trousers
            (0xbd9a_0320, 0x44e2_1c90), // Bailey's top
            (0xe26c_b461, 0x44e2_1c90), // Bailey's boots
        ];
        let (body, appearance, clothing) = split_guest_layers_for_character(&bailey, "bailey");
        assert_eq!(&body[..5], &bailey[..5]);
        assert!(appearance.contains(&bailey[5]));
        assert!(appearance.contains(&bailey[6]));
        assert!(clothing.contains(&bailey[7]));
        assert!(clothing.contains(&bailey[8]));
        assert!(clothing.contains(&bailey[9]));
    }

    #[test]
    fn player_clothes_keep_shared_skin_before_every_models_body_meshes() {
        let w = 0x44e2_1c90;
        let models: [(&str, u32, &[(u32, u32)]); 4] = [
            (
                "mandy",
                0x806b_7d17,
                &[
                    (0xda41_b1ae, w),
                    (0x9342_c964, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                    (0x9a20_772d, w),
                    (0x806b_7d17, w),
                    (0x2d33_8191, w),
                ],
            ),
            (
                "vicki",
                0xd8e9_5667,
                &[
                    (0x0e90_6361, w),
                    (0x322b_75c7, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                    (0xd8e9_5667, w),
                    (0xe76e_e9cc, w),
                    (0x9a20_772d, w),
                ],
            ),
            (
                "bailey",
                0x2638_f118,
                &[
                    (0x098b_b855, w),
                    (0xcd13_a1a6, w),
                    (0x3ece_9d7b, w),
                    (0x9a20_772d, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                    (0x2638_f118, w),
                ],
            ),
            (
                "lucia",
                0x9b09_8d4e,
                &[
                    (0x806b_7d17, w),
                    (0x2d33_8191, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                    (0x9b09_8d4e, w),
                ],
            ),
        ];
        for (character, after_skin, identity) in models {
            let (base, appearance, clothing) =
                split_guest_layers_for_character(identity, character);
            assert!(
                base.contains(&(SHARED_BODY_SKIN_LAYER, w)),
                "{character}: shared skin must stay in the physical identity base"
            );
            assert!(
                !appearance.contains(&(SHARED_BODY_SKIN_LAYER, w)),
                "{character}: shared skin must not be appended as changeable appearance"
            );
            assert!(
                clothing.is_empty(),
                "{character}: identity layers were misclassified as clothing: {clothing:?}"
            );
            let merged = merge_inherited_model_order(&[], &base, &appearance, &[(0xdfbf_3156, w)]);
            let skin = merged
                .iter()
                .position(|piece| *piece == (SHARED_BODY_SKIN_LAYER, w))
                .unwrap();
            let next_identity = merged
                .iter()
                .position(|piece| piece.0 == after_skin)
                .unwrap();
            assert!(
                skin < next_identity,
                "{character}: shared skin was detached from the identity sequence and moved after the body"
            );
        }
    }

    #[test]
    fn player_clothes_preserve_vickis_native_head_layers_before_body() {
        let w = 0x44e2_1c90;
        let current = [
            (0x11d8_b4d8, w),
            (0x614a_8cef, w),
            (0xf55c_61e5, w),
            (0x4d15_6356, w),
            (0x49ac_91c5, w),
            (0x0e90_6361, w),
            (0x322b_75c7, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0xd8e9_5667, w),
            (0xe76e_e9cc, w),
            (0x9a20_772d, w),
            (0x112b_02cc, w),
            (0x25a8_2663, w),
            (0x0505_c0fb, w),
        ];
        let (base, appearance, _) = split_guest_layers_for_character(&current, "vicki");
        let merged = merge_inherited_model_order(&current, &base, &appearance, &[(0xdfbf_3156, w)]);
        assert_eq!(&merged[..11], &current[..11]);
        assert_eq!(merged.last(), Some(&(0xdfbf_3156, w)));
        assert!(!merged.contains(&(0x112b_02cc, w)));
    }

    #[test]
    fn every_selectable_non_mandy_model_keeps_its_physical_identity() {
        let models: [(&str, &[(u32, u32)]); 3] = [
            (
                "lucia",
                &[
                    (0x806b_7d17, 0x44e2_1c90),
                    (0x2d33_8191, 0x44e2_1c90),
                    (0x9a20_772d, 0x44e2_1c90),
                ],
            ),
            (
                "vicki",
                &[
                    (0x0e90_6361, 0x44e2_1c90),
                    (0x322b_75c7, 0x44e2_1c90),
                    (0xd8e9_5667, 0x44e2_1c90),
                    (0xe76e_e9cc, 0x44e2_1c90),
                    (0x9a20_772d, 0x44e2_1c90),
                ],
            ),
            (
                "bailey",
                &[
                    (0x098b_b855, 0x44e2_1c90),
                    (0x2638_f118, 0x44e2_1c90),
                    (0x3ece_9d7b, 0x44e2_1c90),
                    (0x9a20_772d, 0x44e2_1c90),
                    (0xcd13_a1a6, 0x44e2_1c90),
                ],
            ),
        ];
        for (character, identity) in models {
            let (body, _, clothing) = split_guest_layers_for_character(identity, character);
            assert_eq!(
                body, identity,
                "{character} must keep every body layer when Mandy clothes are overlaid"
            );
            assert!(
                clothing.is_empty(),
                "{character}'s body layers must never be appended as clothing"
            );
        }
    }

    #[test]
    fn cross_model_composition_uses_the_destination_models_filing_hash() {
        assert_eq!(destination_filed(0x4536_621a, 0xd7c0_cdff), 0x4536_621a);
        assert_eq!(
            destination_filed(0, 0xd7c0_cdff),
            0xd7c0_cdff,
            "an unavailable destination hash falls back to the source"
        );
    }

    #[test]
    fn complete_body_record_changes_only_after_the_previous_lend_is_released() {
        assert!(body_record_can_change(None, 0x2000));
        assert!(body_record_can_change(Some(0x2000), 0x2000));
        assert!(!body_record_can_change(Some(0x2000), 0x3000));
    }

    #[test]
    fn body_normalization_cannot_duplicate_mandys_pair() {
        let mut body = vec![
            (0x806b_7d17, 9),
            (0x2d33_8191, 9),
            (0xd8b2_c602, 1),
            (0x9af1_8562, 1),
        ];
        normalize_mandy_body(&mut body);
        assert_eq!(
            body,
            vec![(0x806b_7d17, 0x44e2_1c90), (0x2d33_8191, 0x44e2_1c90),]
        );
    }

    #[test]
    fn naked_restores_the_bare_skin_and_nipple_geometry_once() {
        let base = vec![(0xda41_b1ae, 0x44e2_1c90)];
        let restored = restore_bare_details(base);
        assert_eq!(
            &restored[1..],
            &[(0x4ddc_4266, 0x44e2_1c90), (0x768f_20fb, 0x44e2_1c90),]
        );

        let already_present = vec![(0x4ddc_4266, 0x44e2_1c90), (0x768f_20fb, 0x560b_fb65)];
        assert_eq!(
            restore_bare_details(already_present),
            vec![(0x4ddc_4266, 0x44e2_1c90), (0x768f_20fb, 0x44e2_1c90)]
        );
    }

    #[test]
    fn guest_anatomy_keeps_only_known_chest_geometry() {
        let pieces = vec![
            (0x768f_20fb, 0x44e2_1c90),
            (0x222a_479c, 0x9dbb_fb97),
            (0x42d6_759a, 0x44e2_1c90),
        ];
        assert_eq!(
            guest_anatomy(&pieces),
            vec![(0x768f_20fb, 0x44e2_1c90), (0x42d6_759a, 0x44e2_1c90)]
        );
    }

    #[test]
    fn wardrobe_appearance_replaces_old_hair_makeup_and_accessories() {
        let current = [
            (0xda41_b1ae, 1), // Mandy's head, fixed
            (0x806b_7d17, 1), // Mandy's body, fixed
            (0x87d0_59e0, 1), // old hair
            (0x4ede_6da6, 1), // old make-up
            (0xbcb9_eef9, 1), // old necklace, which Z-ROX treats as wearable
            (0xa285_e721, 1), // old clothing
        ];
        let requested = [
            (0x144e_6ee3, 1), // another person's head: discarded
            (0x4f8b_73eb, 1), // new hair
            (0x5821_a41a, 1), // new make-up
            (0x01d2_e4c8, 1), // new tattoo
            (0x4c86_26cc, 1), // new watch, wearable
            (0xeaba_8bc0, 1), // new clothing
        ];
        let (body, _) = split_mandy_identity(&current);
        let appearance = split_requested_appearance(&requested);
        let wearable = [(0x4c86_26cc, 1), (0xeaba_8bc0, 1)];
        let merged = merge_inherited_model_order(&[], &body, &appearance, &wearable);

        assert!(merged.contains(&(0xda41_b1ae, 1)));
        assert!(merged.contains(&(0x806b_7d17, 0x44e2_1c90)));
        assert!(!merged.contains(&(0x144e_6ee3, 1)));
        assert!(!merged.contains(&(0x87d0_59e0, 1)));
        assert!(!merged.contains(&(0x4ede_6da6, 1)));
        assert!(merged.contains(&(0x4f8b_73eb, 1)));
        assert!(merged.contains(&(0x5821_a41a, 1)));
        assert!(merged.contains(&(0x01d2_e4c8, 1)));
        assert_eq!(&merged[merged.len() - 2..], &wearable);
    }

    #[test]
    fn guest_split_keeps_accessories_free_and_only_clothing_in_slots() {
        let pieces = [
            (0x0505_c0fb, 1), // top
            (0xcd98_5a30, 2), // bottom
            (0x2bef_8f94, 3), // shoes
            (0x18b3_299a, 4), // stockings
            (0x222a_479c, 5), // piercing: wearable, but not clothing
        ];
        let (_, appearance, clothing) = split_guest_layers(&pieces);
        assert_eq!(appearance, vec![(0x222a_479c, 5)]);
        assert_eq!(
            clothing,
            vec![
                (0x0505_c0fb, 1),
                (0xcd98_5a30, 2),
                (0x2bef_8f94, 3),
                (0x18b3_299a, 4)
            ]
        );
        assert_eq!(clothing::slot(0x0505_c0fb), Some(clothing::Slot::Top));
    }

    #[test]
    fn whole_guest_outfit_replaces_all_mandy_garments_but_keeps_accessories() {
        let current = [
            (0xe043_fc8f, 1), // swimwear bottom
            (0xf7b4_7268, 1), // denim shorts
            (0x00f9_06ae, 1), // white cropped tank top
            (0x2bef_8f94, 1), // flip-flops
            (0x9a93_3fc0, 1), // bracelet
            (0xbcb9_eef9, 1), // necklace
            (0x4c86_26cc, 1), // watch
        ];
        let source = [
            (0xd7d0_7452, 2), // g-string
            (0x31f5_576d, 2), // black stockings
            (0x2905_7d56, 2), // high boots
            (0xc687_8241, 2), // mini bodycon dress
        ];
        let (_, appearance, current_clothing) = split_guest_layers(&current);
        assert_eq!(
            appearance,
            vec![(0x9a93_3fc0, 1), (0xbcb9_eef9, 1), (0x4c86_26cc, 1),]
        );
        assert_eq!(
            current_clothing,
            vec![
                (0xe043_fc8f, 1),
                (0xf7b4_7268, 1),
                (0x00f9_06ae, 1),
                (0x2bef_8f94, 1),
            ]
        );
        assert_eq!(
            combine_guest_clothing(&current_clothing, &source, ClothingPart::Whole),
            source
        );
        assert_eq!(
            combine_guest_appearance(&appearance, &[], ClothingPart::Whole),
            appearance
        );
    }

    #[test]
    fn static_bae_dress_catalog_keeps_all_wearable_slots() {
        let pieces = crate::catalog::pieces(0x83b2_f7d6_6155_d398, 7)
            .expect("Bae-Luxe look 7 should be in the static catalogue");
        let clothing = clothing_part(pieces, ClothingPart::Whole);
        for component in [0x31f5_576d, 0x2905_7d56, 0xd7d0_7452, 0xc687_8241] {
            assert!(
                clothing.iter().any(|piece| piece.0 == component),
                "missing clothing component {component:#010x}"
            );
        }
    }

    #[test]
    fn every_static_catalogue_keeps_every_guest_garment() {
        for outfit in crate::roster::GUEST_OUTFITS {
            let pieces = crate::catalog::pieces(outfit.source_key, outfit.source_look)
                .expect("every roster outfit has a catalogue entry");
            let expected = pieces
                .iter()
                .filter(|(component, _)| is_guest_garment(*component))
                .copied()
                .collect::<Vec<_>>();
            let selected = clothing_part(pieces, ClothingPart::Whole);
            assert_eq!(
                selected, expected,
                "{} lost garment layers during whole-outfit extraction",
                outfit.id
            );
        }
    }

    #[test]
    fn vicki_street_and_swim_looks_keep_every_visible_slot() {
        let street = crate::catalog::pieces(0x6307_3d1e_e4a0_783a, 0).expect("Vicki street look 0");
        let street_garments = clothing_part(street, ClothingPart::Whole);
        for component in [0x25a8_2663, 0x0505_c0fb, 0x112b_02cc] {
            assert!(
                street_garments.iter().any(|(piece, _)| *piece == component),
                "Vicki street look lost {component:#010x}"
            );
        }

        let swim = crate::catalog::pieces(0x6307_3d1e_e4a0_783a, 12).expect("Vicki swim look 12");
        let swim_garments = clothing_part(swim, ClothingPart::Whole);
        for component in [
            0x5445_1fcd,
            0xb987_1841,
            0xaa0b_c8d2,
            0x11a1_bdcf,
            0x18b3_299a,
        ] {
            assert!(
                swim_garments.iter().any(|(piece, _)| *piece == component),
                "Vicki swim look lost {component:#010x}"
            );
        }
    }

    #[test]
    fn incomplete_native_composition_is_detected_before_it_is_applied() {
        let source = crate::catalog::pieces(0x6307_3d1e_e4a0_783a, 0).expect("Vicki street look 0");
        let source_garments = clothing_part(source, ClothingPart::Whole);
        let partial = source_garments
            .iter()
            .copied()
            .filter(|(component, _)| matches!(component, 0x112b_02cc | 0x0505_c0fb))
            .collect::<Vec<_>>();
        assert_eq!(
            missing_guest_coverage(&source_garments, &partial),
            super::GarmentCoverage {
                upper: false,
                lower: true,
                feet: false,
            }
        );
    }

    #[test]
    fn whole_guest_outfit_brings_hair_brows_lashes_and_makeup() {
        assert!(GUEST_HAIR.windows(2).all(|pair| pair[0] < pair[1]));
        let current = [
            (0x1e21_faa6, 2), // previous guest hair
            (0x4ede_6da6, 3), // previous make-up
            (0xbcb9_eef9, 4), // independently chosen necklace
        ];
        let source = [
            (0x144e_6ee3, 5),  // source head: excluded
            (0x49ac_91c5, 6),  // Vicki hair
            (0xb233_fc57, 7),  // brows
            (0x4d15_6356, 8),  // lashes
            (0x5821_a41a, 9),  // make-up
            (0x0505_c0fb, 10), // top: handled separately as clothing
        ];
        let beauty = guest_beauty(&source);
        assert_eq!(
            beauty,
            vec![
                (0x49ac_91c5, 6),
                (0xb233_fc57, 7),
                (0x4d15_6356, 8),
                (0x5821_a41a, 9),
            ]
        );
        assert_eq!(
            combine_guest_appearance(&current, &beauty, ClothingPart::Whole),
            vec![
                (0xbcb9_eef9, 4),
                (0x49ac_91c5, 6),
                (0xb233_fc57, 7),
                (0x4d15_6356, 8),
                (0x5821_a41a, 9),
            ]
        );
        assert_eq!(
            combine_guest_appearance(&current, &beauty, ClothingPart::Top),
            current
        );
        assert_eq!(
            combine_guest_appearance(&current, &[], ClothingPart::Whole),
            current
        );
    }

    #[test]
    fn generated_hair_tables_preserve_new_catalogue_hairstyles() {
        // special-253 previously went bald: its real hair was absent from the old 59-entry
        // table while its brows/lashes were present and removed Mandy's current hair.
        let outfit = roster::guest(252).expect("special-253");
        assert_eq!(outfit.id, "special-253");
        let catalogued = crate::catalog::pieces(outfit.source_key, outfit.source_look)
            .expect("special-253 catalogue pieces");
        assert!(guest_beauty(catalogued).contains(&(0x2637_e515, 0x44e2_1c90)));
        let current = [
            (0x87d0_59e0, 1), // Mandy hair
            (0x7733_f39e, 1), // Mandy brows
            (0x8ee4_1e40, 1), // Mandy lashes
            (0xbcb9_eef9, 1), // independent accessory
        ];
        let source = [
            (0x2637_e515, 2), // special-253 source hair
            (0x7a55_d8ea, 2), // source brows
            (0x81ba_8d7b, 2), // source lashes
            (0x4ede_6da6, 2), // source make-up
        ];
        assert!(is_guest_hair_style(0x2637_e515));
        assert!(is_guest_brows(0x7a55_d8ea));
        assert!(is_guest_lashes(0x81ba_8d7b));
        assert!(!is_guest_hair_style(0x7a55_d8ea));
        assert!(is_guest_hair_accessory(0x6946_87bd));
        assert!(!is_guest_hair_style(0x6946_87bd));

        let beauty = guest_beauty(&source);
        assert!(beauty.contains(&(0x2637_e515, 2)));
        let combined = combine_guest_appearance(&current, &beauty, ClothingPart::Whole);
        assert!(!combined.contains(&current[0]));
        assert!(!combined.contains(&current[1]));
        assert!(!combined.contains(&current[2]));
        assert!(combined.contains(&current[3]));
        assert!(combined.contains(&(0x2637_e515, 2)));

        // A record with only brows/lashes must never strip the player's current hairstyle.
        let partial = combine_guest_appearance(
            &current,
            &[(0x7a55_d8ea, 2), (0x81ba_8d7b, 2)],
            ClothingPart::Whole,
        );
        assert!(partial.contains(&current[0]));
        assert!(partial.contains(&(0x7a55_d8ea, 2)));
    }

    #[test]
    fn non_mandy_models_keep_the_players_current_hair_and_cosmetics() {
        let current = [
            (0x49ac_91c5, 6), // Vicki / Lucia player-selected hair
            (0x5821_a41a, 9), // player make-up
            (0xbcb9_eef9, 4), // independent necklace
        ];
        let source = [
            (0x1e21_faa6, 12), // incompatible source hair
            (0x4ede_6da6, 13), // incompatible source make-up
        ];
        assert_eq!(
            combine_guest_appearance_for(&current, &source, ClothingPart::Whole, false),
            current
        );
    }

    #[test]
    fn original_lucia_clothes_supply_hair_and_makeup_without_replacing_model_identity() {
        let current_hair_and_makeup = [
            (0x49ac_91c5, 6), // selected model's current hair
            (0x5821_a41a, 9), // selected model's current lipstick
            (0xbcb9_eef9, 4), // independent necklace
        ];
        let requested_lucia_appearance = [
            (0x4f8b_73eb, 12), // Lucia outfit hair
            (0x4ede_6da6, 13), // Lucia outfit blush/eye make-up
            (0x5821_a41a, 14), // Lucia outfit lipstick, replacing the model's same component
        ];
        assert_eq!(
            merge_lucia_clothes_appearance(&current_hair_and_makeup, &requested_lucia_appearance),
            vec![
                (0xbcb9_eef9, 4),
                (0x4f8b_73eb, 12),
                (0x4ede_6da6, 13),
                (0x5821_a41a, 14),
            ]
        );

        // Repeated application must not grow the look or leave both hairstyles active.
        let once =
            merge_lucia_clothes_appearance(&current_hair_and_makeup, &requested_lucia_appearance);
        assert_eq!(
            merge_lucia_clothes_appearance(&once, &requested_lucia_appearance),
            once
        );

        // A clothing record with no appearance layers never removes the selected model's own.
        assert_eq!(
            merge_lucia_clothes_appearance(&current_hair_and_makeup, &[]),
            current_hair_and_makeup
        );
    }

    #[test]
    fn original_lucia_outfit_appearance_excludes_every_known_body_layer() {
        let requested = [
            (0x144e_6ee3, 1),            // Lucia head/body identity
            (SHARED_BODY_SKIN_LAYER, 1), // shared skin material
            (0x4f8b_73eb, 1),            // hair
            (0x4ede_6da6, 1),            // make-up
            (0xbcb9_eef9, 1),            // accessory
            (0xeaba_8bc0, 1),            // garment, handled separately
            (0x1234_5678, 1),            // native face/material bookkeeping, not portable
        ];
        let appearance = split_requested_appearance(&requested);
        assert!(!appearance
            .iter()
            .any(|(component, _)| *component == 0x144e_6ee3));
        assert!(!appearance
            .iter()
            .any(|(component, _)| *component == SHARED_BODY_SKIN_LAYER));
        assert!(!appearance
            .iter()
            .any(|(component, _)| *component == 0xeaba_8bc0));
        assert!(appearance.contains(&(0x4f8b_73eb, 1)));
        assert!(appearance.contains(&(0x4ede_6da6, 1)));
        assert!(appearance.contains(&(0xbcb9_eef9, 1)));
        assert!(!appearance.contains(&(0x1234_5678, 1)));

        let merged =
            merge_lucia_clothes_appearance(&[(0x322b_75c7, 1), (0x2638_f118, 1)], &appearance);
        assert!(merged.contains(&(0x322b_75c7, 1)));
        assert!(merged.contains(&(0x2638_f118, 1)));
        assert!(!merged
            .iter()
            .any(|(component, _)| *component == 0x144e_6ee3));
        assert!(!merged
            .iter()
            .any(|(component, _)| *component == SHARED_BODY_SKIN_LAYER));
    }

    #[test]
    fn a_real_original_outfit_drops_nonportable_bookkeeping_layers() {
        // Captured from alpha 3.06.8's 64-piece slow case: the source look reports 50 appearance
        // layers, but almost all are model-local face/material bookkeeping. Only hair, brows/lashes,
        // make-up, tattoos and real accessories are portable and belong in the faster composition.
        let native_appearance = [
            0x3cd8_ba84,
            0x56c3_d85e,
            0x7364_c788,
            0x1cb2_a969,
            0x2c95_832e,
            0x8e80_0746,
            0xd86b_d72a,
            0x1c75_5e0f,
            0xbc18_6131,
            0x55bc_168d,
            0x4f49_ac80,
            0x01f8_3d44,
            0x3c70_ef3c,
            0xa5ae_809c,
            0x9cea_2dd4,
            0xa968_f6c6,
            0x0326_6a09,
            0x1283_a1ae,
            0x6835_98a5,
            0x076f_a456,
            0x4b56_96b8,
            0x39ea_9a83,
            0xc06f_6634,
            0xbdee_046e,
            0xa28d_f068,
            0x14e0_819e,
            0xe50b_1137,
            0xe2cf_81e3,
            0x78db_dd55,
            0x1959_e557,
            0xa58d_2940,
            0xe989_04df,
            0x75d9_6b01,
            0xca9a_0cef,
            0xba26_c63b,
            0xe180_d739,
            0x03ff_7512,
            0x53f9_a174,
            0x72c8_3830,
            0xe321_3548,
            0xc803_c0b1,
            0x8f63_638e,
            0x2e50_b2e8,
            0x776b_20b8,
            0x5305_781b,
            0xcd31_8bac,
            0x21bb_b052,
            0xaf1e_ea53,
            0x9028_1bd7,
            0xbbe1_9a72,
        ];
        let requested: Pieces = native_appearance
            .into_iter()
            .map(|component| (component, 0x44e2_1c90))
            .collect();
        let portable = split_requested_appearance(&requested);
        assert!(
            portable.len() <= 12,
            "portable appearance should not carry the full native bookkeeping set: {}",
            portable.len()
        );
        assert!(
            portable
                .iter()
                .any(|(component, _)| is_guest_hair(*component)),
            "the real outfit hairstyle must survive the latency filter"
        );
        assert!(
            portable
                .iter()
                .any(|(component, _)| zrox::is_makeup(*component)),
            "the real outfit make-up must survive the latency filter"
        );
        assert!(zrox::is_appearance(0x56c3_d85e));
        assert!(
            portable
                .iter()
                .any(|(component, _)| *component == 0x56c3_d85e),
            "selectable appearance-catalogue layers (including eyewear/accessories) must survive too"
        );
    }

    #[test]
    fn every_fixed_model_and_all_six_custom_slots_share_the_original_outfit_path() {
        let mut selectable = vec!["lucia", "mandy", "vicki", "bailey"];
        selectable.extend(crate::photos::SLOTS.iter().map(|row| row.0));
        assert_eq!(selectable.len(), 10);

        let selected_model_body = [(0x322b_75c7, 7), (0x2638_f118, 8)];
        let original_lucia_record = [
            (0x144e_6ee3, 1),            // Lucia head/body: must never be copied
            (SHARED_BODY_SKIN_LAYER, 1), // shared skin material: must never replace the model
            (0x4f8b_73eb, 2),            // original hairstyle
            (0x5821_a41a, 3),            // original lipstick
            (0xbcb9_eef9, 4),            // original accessory
            (0xeaba_8bc0, 5),            // original garment
        ];
        for selected in selectable {
            let appearance =
                split_requested_appearance_for_character(&original_lucia_record, selected);
            let clothing = clothing_part(&original_lucia_record, ClothingPart::Whole);
            let merged =
                merge_inherited_model_order(&[], &selected_model_body, &appearance, &clothing);
            for body in selected_model_body {
                assert!(merged.contains(&body), "{selected} lost its model body");
            }
            assert!(
                !merged
                    .iter()
                    .any(|(component, _)| is_lucia_body_identity(*component)
                        && !selected_model_body
                            .iter()
                            .any(|(body, _)| body == component)),
                "{selected} received an extra Lucia body layer"
            );
            assert!(merged.contains(&(0x4f8b_73eb, 2)));
            assert!(merged.contains(&(0x5821_a41a, 3)));
            assert!(merged.contains(&(0xbcb9_eef9, 4)));
            assert!(merged.contains(&(0xeaba_8bc0, 5)));
        }
    }

    #[test]
    fn recorded_custom_models_use_the_complete_known_story_body_tables() {
        assert!(known_complete_model_body(VICKI_KEY, 0x0e90_6361));
        assert!(known_complete_model_body(VICKI_KEY, 0x322b_75c7));
        assert!(known_complete_model_body(BAILEY_KEY, 0x2638_f118));
        assert!(known_complete_model_body(BAILEY_KEY, 0x3ece_9d7b));
        assert!(known_complete_model_body(MANDY_KEY, 0x806b_7d17));
        assert!(known_complete_model_body(MANDY_KEY, 0x2d33_8191));
        assert!(!known_complete_model_body(VICKI_KEY, 0x112b_02cc));
    }

    #[test]
    fn saved_custom_rows_keep_every_decoded_body_component() {
        for (filed, kind, body) in [
            (
                0x2c54_5129,
                0xbf7d_bcea,
                [
                    0x3cd8_ba84,
                    0x9a20_772d,
                    0xadb2_06b7,
                    0x0729_c39e,
                    0x6675_a3a8,
                    0x06be_d6f8,
                ],
            ),
            (
                0x25fa_1835,
                0x6b1a_931d,
                [
                    0x2f6b_1c68,
                    0x9a20_772d,
                    0xadb2_06b7,
                    0xa6e7_f5d2,
                    0x806b_7d17,
                    0x2d33_8191,
                ],
            ),
        ] {
            let row = crate::photos::row_exact(filed, kind).expect("decoded custom row");
            for component in body {
                assert!(
                    row_body_identity(row, component),
                    "{filed:08x}:{kind:08x} lost body component {component:08x}"
                );
            }
            assert!(
                !row_body_identity(row, 0x7e2d_74bd),
                "clothing must remain a garment instead of becoming body identity"
            );
        }
    }

    #[test]
    fn every_selected_model_routes_original_clothes_through_the_composer() {
        assert!(!selected_model_needs_clothes_base(
            0, 0, false, false, false
        ));
        assert!(selected_model_needs_clothes_base(
            0, VICKI_KEY, false, false, false
        ));
        assert!(selected_model_needs_clothes_base(0, 0, true, false, false));
        assert!(selected_model_needs_clothes_base(0, 0, false, false, true));
        assert!(!selected_model_needs_clothes_base(
            0, VICKI_KEY, false, true, true
        ));
        assert!(!selected_model_needs_clothes_base(
            1, VICKI_KEY, true, false, true
        ));
    }

    #[test]
    fn complete_fixed_model_wardrobe_records_pass_through_but_clothing_only_records_do_not() {
        let w = 0x44e2_1c90;
        let selected_body = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
        ];
        // Captured from protagonist-swap.log, 2026-12-17 19:41:30 (white crop top and denim
        // shorts). The native wardrobe record already contains all six Mandy body layers.
        let complete = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (0x00f9_06ae, w),
            (0xf7b4_7268, 0x0ca9_532a),
            (0xe043_fc8f, w),
            (0x2bef_8f94, w),
        ];
        assert!(incoming_is_complete_selected_body(
            &complete,
            &selected_body,
            false
        ));
        assert!(!incoming_is_complete_selected_body(
            &complete,
            &selected_body,
            true
        ));

        // A clothing-only Lucia record must still be merged over the selected model's body.
        let clothing_only = vec![
            (0x00f9_06ae, w),
            (0xf7b4_7268, 0x0ca9_532a),
            (0xe043_fc8f, w),
        ];
        assert!(!incoming_is_complete_selected_body(
            &clothing_only,
            &selected_body,
            false
        ));

        // Never pass through a mixed record that still carries a Lucia body layer.
        let mut mixed = complete.clone();
        mixed.push((super::LUCIA_BODY[0], w));
        assert!(!incoming_is_complete_selected_body(
            &mixed,
            &selected_body,
            false
        ));
    }

    #[test]
    fn remembered_appearance_never_absorbs_another_models_body() {
        let look = [
            (0x144e_6ee3, 1),            // Lucia-only body mesh
            (SHARED_BODY_SKIN_LAYER, 2), // shared skin material
            (0x4f8b_73eb, 3),            // hairstyle
            (0x5821_a41a, 4),            // make-up
            (0xbcb9_eef9, 5),            // accessory
        ];
        let appearance = player_appearance_baseline(&look, "vicki");
        assert!(!appearance.iter().any(|(component, _)| {
            *component == 0x144e_6ee3 || *component == SHARED_BODY_SKIN_LAYER
        }));
        assert!(appearance.contains(&(0x4f8b_73eb, 3)));
        assert!(appearance.contains(&(0x5821_a41a, 4)));
        assert!(appearance.contains(&(0xbcb9_eef9, 5)));
    }

    #[test]
    fn custom_model_baseline_keeps_all_hair_makeup_and_accessories() {
        // Captured from the 19:55 custom01 composition in the 3.06.17 runtime log.
        let custom_appearance = [
            0x9028_1bd7,
            0xbbe1_9a72,
            0x56c3_d85e,
            0x7364_c788,
            0xbc18_6131,
            0x55bc_168d,
            0x4f49_ac80,
            0x01f8_3d44,
            0x78db_dd55,
            0xe2cf_81e3,
            0x3c70_ef3c,
            0xa5ae_809c,
            0xe989_04df,
            0x9cea_2dd4,
            0xa968_f6c6,
            0x0326_6a09,
            0x1283_a1ae,
            0x6835_98a5,
            0x076f_a456,
            0x776b_20b8,
            0x4b56_96b8,
            0x39ea_9a83,
            0xc06f_6634,
            0xaf1e_ea53,
            0x1cb2_a969,
            0x2c95_832e,
            0x8e80_0746,
            0xd86b_d72a,
            0x1c75_5e0f,
        ];
        let body = [
            0x3cd8_ba84,
            0x9a20_772d,
            0xadb2_06b7,
            0x0729_c39e,
            0x6675_a3a8,
            0x06be_d6f8,
        ];
        let clothing = [0x7e2d_74bd, 0x2532_6fd9, 0x7b3d_17b9, 0xeaee_968c];
        let mut look: Pieces = body
            .into_iter()
            .chain(custom_appearance)
            .chain(clothing)
            .map(|component| (component, 0x44e2_1c90))
            .collect();
        look.push((0xbcb9_eef9, 0x44e2_1c90)); // independent free accessory

        let baseline = player_appearance_baseline(&look, "custom01");
        for component in custom_appearance {
            assert!(
                baseline.contains(&(component, 0x44e2_1c90)),
                "native hair/make-up/accessory layer {component:08x} was dropped"
            );
        }
        assert!(baseline.contains(&(0xbcb9_eef9, 0x44e2_1c90)));
        for component in body.into_iter().chain(clothing) {
            assert!(
                !baseline.iter().any(|(saved, _)| *saved == component),
                "body/garment layer {component:08x} leaked into appearance"
            );
        }
        assert_eq!(baseline.len(), custom_appearance.len() + 1);
    }

    #[test]
    fn original_lucia_unknown_outfit_layers_are_preserved_in_record_order() {
        let presentation = [
            (0xda41_b1ae, 0x44e2_1c90), // Mandy head
            (0x9342_c964, 0x44e2_1c90), // eyes
            (0xadb2_06b7, 0x44e2_1c90), // shared skin
            (0x9a20_772d, 0x44e2_1c90), // teeth
            (0x806b_7d17, 0x44e2_1c90), // upper body
            (0x2d33_8191, 0x44e2_1c90), // lower body
            (0xbdee_046e, 0x44e2_1c90), // Mandy-native face/material layer
            (0x7733_f39e, 0x44e2_1c90), // Mandy-native hair layer
        ];
        let native_outfit_layers = [
            (0xb274_ea8b, 0x44e2_1c90),
            (0xd224_0e19, 0x44e2_1c90),
            (0xf800_af82, 0x44e2_1c90),
            (0x6e37_4980, 0x44e2_1c90),
            (0xecac_6fce, 0x44e2_1c90),
            (0x8527_1ebb, 0x1e2f_0834),
            (0x315c_9c28, 0x44e2_1c90), // decoded biker jacket
            (0xf6b9_14eb, 0x44e2_1c90),
        ];
        let mut incoming = presentation.to_vec();
        incoming.extend_from_slice(&native_outfit_layers);
        incoming.push((0x5d6a_4f8c, 0x44e2_1c90));
        incoming.push((0x6440_87ce, 0x44e2_1c90));

        let requested_appearance = split_requested_appearance(&incoming);
        let layers = original_outfit_layers(&incoming, &presentation, &requested_appearance);

        assert_eq!(
            layers,
            native_outfit_layers
                .into_iter()
                .chain([(0x5d6a_4f8c, 0x44e2_1c90), (0x6440_87ce, 0x44e2_1c90)])
                .collect::<Vec<_>>()
        );
        for baseline in presentation {
            assert!(!layers.contains(&baseline));
        }

        // The 21:18:21 Vicki screenshot request placed two original outfit layers before the
        // borrowed Mandy presentation and two after it. All four must survive in that order.
        let mut wrapped = vec![(0x4110_2f7b, 0x44e2_1c90), (0xe675_6d72, 0x44e2_1c90)];
        wrapped.extend_from_slice(&presentation);
        wrapped.extend([(0x5d6a_4f8c, 0x44e2_1c90), (0x6440_87ce, 0x44e2_1c90)]);
        let requested = split_requested_appearance(&wrapped);
        assert_eq!(
            original_outfit_layers(&wrapped, &presentation, &requested),
            vec![
                (0x4110_2f7b, 0x44e2_1c90),
                (0xe675_6d72, 0x44e2_1c90),
                (0x5d6a_4f8c, 0x44e2_1c90),
                (0x6440_87ce, 0x44e2_1c90)
            ]
        );
    }

    #[test]
    fn model_generation_discards_old_look_ids_and_pending_retries() {
        let lead = Lead::new(0, "test", 0x1234);
        let generation = lead.model_generation_now();
        let look = Box::leak(Box::new([0u8; 16]));
        look[..8].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let look = look.as_ptr() as usize;
        lead.remember_made_look((1, 2, 3), look);
        assert!(lead.merge_made_in_current_generation(look));
        lead.applying_look
            .store(true, std::sync::atomic::Ordering::Relaxed);
        *lead.merge_redo.lock().unwrap() = Some((look, std::time::Instant::now(), 4, generation));

        lead.reset_character_runtime();
        assert_ne!(lead.model_generation_now(), generation);
        assert!(!lead.merge_made_in_current_generation(look));
        assert!(lead.merge_redo.lock().unwrap().is_none());
        assert!(!lead
            .applying_look
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn a_new_game_session_drops_native_outfit_pointers_and_model_presentation() {
        let lead = Lead::new(0, "test", 0x1234);
        *lead.native_clothing_match.lock().unwrap() =
            Some((MANDY_KEY, vec![(0xdfbf_3156, 0x44e2_1c90)], 0x1_0000));
        *lead.session_model_presentation.lock().unwrap() = vec![(0xda41_b1ae, 0x44e2_1c90)];

        lead.reset_session_runtime();

        assert!(lead.native_clothing_match.lock().unwrap().is_none());
        assert!(lead.session_model_presentation.lock().unwrap().is_empty());
    }

    #[test]
    fn a_zero_fallback_look_is_never_handed_to_the_game() {
        assert_eq!(nonzero_look(0), None);
        assert_eq!(nonzero_look(0x1_0000), Some(0x1_0000));
    }

    #[test]
    fn a_newer_applied_look_supersedes_an_old_retry_and_jason_never_uses_lucia_custom_slots() {
        assert!(pending_look_still_current(0x2eca_5f61, 0));
        assert!(pending_look_still_current(0x2eca_5f61, 0x2eca_5f61));
        assert!(!pending_look_still_current(0x2eca_5f61, 0x42de_0674));

        assert_eq!(lead_custom_slot(0, Some(2)), Some(2));
        assert_eq!(lead_custom_slot(1, Some(2)), None);
        assert_eq!(lead_custom_slot(1, None), None);
    }

    #[test]
    fn a_new_local_composed_look_is_reapplied_once_and_never_rearmed_by_its_echo() {
        let lead = Lead::new(0, "test", 0x1234);
        let generation = lead.model_generation_now();
        let before = std::time::Instant::now();

        assert!(lead.queue_local_reapply_once(
            0x20_0000,
            generation,
            0x1111_0000_2222_3333,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
        let queued = lead
            .merge_redo
            .lock()
            .unwrap()
            .expect("new local look queued");
        assert_eq!(queued.0, 0x20_0000);
        assert!(queued.1 >= before + LOCAL_LOOK_SETTLE_DELAY);
        assert_eq!(queued.2, LOCAL_LOOK_REAPPLIES);
        assert_eq!(queued.3, generation);
        assert!(lead.has_pending_local_reapply_for(0x1111_0000_2222_3333));

        // An asynchronous echo while the retry is still pending must not overwrite or extend it.
        assert!(!lead.queue_local_reapply_once(
            0x20_0000,
            generation,
            0x1111_0000_2222_3333,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
        // After the retry has succeeded, a late echo must not arm a second cycle.
        *lead.merge_redo.lock().unwrap() = None;
        assert!(!lead.queue_local_reapply_once(
            0x20_0000,
            generation,
            0x1111_0000_2222_3333,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
        assert!(lead.merge_redo.lock().unwrap().is_none());

        // A distinct raw outfit request can compose to the same stable look. It still needs its
        // own one-shot re-application; de-duplicating only by the output pointer suppressed it.
        assert!(lead.queue_local_reapply_once(
            0x20_0000,
            generation,
            0x4444_0000_5555_6666,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
        *lead.merge_redo.lock().unwrap() = None;

        // A fresh model generation may apply the same look again, but only after pruning the mark.
        lead.reset_character_runtime();
        let next_generation = lead.model_generation_now();
        assert_ne!(next_generation, generation);
        assert!(lead.queue_local_reapply_once(
            0x20_0000,
            next_generation,
            0x1111_0000_2222_3333,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
    }

    #[test]
    fn a_local_reapply_never_replaces_an_already_queued_transition() {
        let lead = Lead::new(0, "test", 0x1234);
        let generation = lead.model_generation_now();
        let at = std::time::Instant::now() + std::time::Duration::from_millis(30);
        *lead.merge_redo.lock().unwrap() = Some((0x30_0000, at, 7, generation));

        assert!(!lead.queue_local_reapply_once(
            0x40_0000,
            generation,
            0x4444_0000_5555_6666,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
        let queued = lead
            .merge_redo
            .lock()
            .unwrap()
            .expect("existing transition must remain");
        assert_eq!(queued.0, 0x30_0000);
        assert_eq!(queued.1, at);
        assert_eq!(queued.2, 7);
        assert!(lead.local_reapply_mark.lock().unwrap().is_none());
    }

    #[test]
    fn a_game_copied_composed_look_is_recognised_by_identity_not_pointer() {
        let original = Box::leak(Box::new([0u8; 16]));
        original[..12].copy_from_slice(&[
            0x53, 0x14, 0xce, 0x89, 0x1e, 0x10, 0xb4, 0x99, 3, 4, 15, 255,
        ]);
        let copy = Box::leak(Box::new([0u8; 16]));
        copy[..12].copy_from_slice(&original[..12]);
        let different = Box::leak(Box::new([0u8; 16]));
        different[..12].copy_from_slice(&original[..12]);
        different[4] ^= 1;

        let lead = Lead::new(0, "test", 0x1234);
        lead.remember_made_look((1, 2, 3), original.as_ptr() as usize);

        assert!(lead.merge_made_in_current_generation(original.as_ptr() as usize));
        assert!(lead.merge_made_in_current_generation(copy.as_ptr() as usize));
        assert!(!lead.merge_made_in_current_generation(different.as_ptr() as usize));
    }

    #[test]
    fn a_game_save_request_does_not_cancel_the_pending_default_after_model_settle() {
        let lead = Lead::new(0, "test", 0x1234);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        *lead.startup_settle_due.lock().unwrap() = Some(deadline);
        lead.wardrobe_retry_in(std::time::Duration::ZERO);

        lead.cancel_delayed_applications_for_game_request();

        assert!(lead.merge_redo.lock().unwrap().is_none());
        let retry = lead
            .wardrobe_retry_due
            .lock()
            .unwrap()
            .expect("startup default retry remains armed");
        assert!(retry >= deadline - std::time::Duration::from_millis(50));
    }

    #[test]
    fn player_clothes_keep_requested_beauty_or_fall_back_to_current_baseline() {
        let current_hair_and_makeup = [
            (0x49ac_91c5, 6), // player-selected hair
            (0x5821_a41a, 9), // player make-up
        ];
        let clothing_record_appearance = [
            (0x1e21_faa6, 12), // player's requested hairstyle
            (0x4ede_6da6, 13), // player's requested make-up
        ];
        assert_eq!(
            restored_player_appearance(&current_hair_and_makeup, &clothing_record_appearance),
            clothing_record_appearance
        );
        assert_eq!(
            restored_player_appearance(&current_hair_and_makeup, &[]),
            current_hair_and_makeup
        );
    }

    #[test]
    fn incomplete_composition_is_rejected_instead_of_cached() {
        let required_identity = [
            (0x2638_f118, 0x44e2_1c90), // selected model head
            (0x098b_b855, 0x44e2_1c90), // selected model body
        ];
        let clothes_only = [(0xeaba_8bc0, 0x44e2_1c90)];
        assert!(!composition_has_identity(&clothes_only, &required_identity));
        let complete = [
            (0x2638_f118, 0x44e2_1c90),
            (0x098b_b855, 0x44e2_1c90),
            (0xeaba_8bc0, 0x44e2_1c90),
        ];
        assert!(composition_has_identity(&complete, &required_identity));
    }

    #[test]
    fn only_mutating_panel_actions_cancel_older_transitions() {
        use crate::overlay::PanelAction as A;
        assert!(supersedes_pending_transition(A::Apply));
        assert!(supersedes_pending_transition(A::SelectVicki));
        assert!(supersedes_pending_transition(A::Restore));
        assert!(!supersedes_pending_transition(A::Close));
        assert!(!supersedes_pending_transition(A::SearchPhoto(0)));
    }

    #[test]
    fn changing_one_clothing_part_keeps_every_other_worn_part() {
        let current = [
            (0x0505_c0fb, 1), // old top
            (0xcd98_5a30, 2), // retained bottom
            (0x2bef_8f94, 3), // retained shoes
            (0x18b3_299a, 4), // retained stockings
        ];
        let source = [
            (0x3757_7d7d, 9), // new top
            (0xc679_fde8, 8), // bottom from the source must not replace the current one
        ];
        assert_eq!(
            combine_guest_clothing(&current, &source, ClothingPart::Top),
            vec![
                (0xcd98_5a30, 2),
                (0x2bef_8f94, 3),
                (0x18b3_299a, 4),
                (0x3757_7d7d, 9),
            ]
        );
    }

    #[test]
    fn successive_whole_guest_outfits_replace_the_previous_guest_clothes() {
        let original = [
            (0xe043_fc8f, 1), // Mandy swimwear bottom
            (0xf7b4_7268, 1), // Mandy denim shorts
            (0x00f9_06ae, 1), // Mandy white cropped top
            (0x9a93_3fc0, 1), // bracelet, deliberately independent
        ];
        let first_source = [
            (0xd7d0_7452, 2),
            (0x31f5_576d, 2),
            (0x2905_7d56, 2),
            (0xc687_8241, 2),
        ];
        let (_, appearance, original_clothing) = split_guest_layers(&original);
        let first_clothes =
            combine_guest_clothing(&original_clothing, &first_source, ClothingPart::Whole);
        let mut first_worn = appearance.clone();
        first_worn.extend_from_slice(&first_clothes);

        let (_, next_appearance, previous_guest_clothes) = split_guest_layers(&first_worn);
        assert_eq!(next_appearance, appearance);
        assert_eq!(previous_guest_clothes, first_source);

        let second_source = [(0x3757_7d7d, 3), (0xc679_fde8, 3)];
        let second_clothes =
            combine_guest_clothing(&previous_guest_clothes, &second_source, ClothingPart::Whole);
        assert_eq!(second_clothes, second_source);
        assert!(second_clothes
            .iter()
            .all(|piece| !first_source.contains(piece)));
    }

    #[test]
    fn decoded_model_hats_and_glasses_are_removable_appearance() {
        assert!(MODEL_EYEWEAR.binary_search(&0x451f_aecb).is_ok());
        assert!(MODEL_EYEWEAR.binary_search(&0xaa7a_4bd8).is_ok());
        assert!(MODEL_HEADWEAR.binary_search(&0x8853_b124).is_ok());
        assert!(MODEL_FACECOVER.len() > 20);
        assert!(super::head_accessory_slot(0x451f_aecb).is_some());
        assert!(super::head_accessory_slot(0x8853_b124).is_some());
        assert!(!super::head_accessory_slot(0xda41_b1ae).is_some());
    }

    #[test]
    fn authoritative_outfit_removes_missing_native_hat_and_glasses() {
        let current = [
            (0x8853_b124, 0x44e2_1c90),
            (0x451f_aecb, 0x44e2_1c90),
            (0x49ac_91c5, 0x44e2_1c90),
            (0x4ede_6da6, 0x44e2_1c90),
        ];
        let requested = [(0x1e21_faa6, 0x44e2_1c90), (0x5821_a41a, 0x44e2_1c90)];
        let merged = merge_lucia_clothes_appearance(&current, &requested);
        assert!(!merged
            .iter()
            .any(|(component, _)| *component == 0x8853_b124));
        assert!(!merged
            .iter()
            .any(|(component, _)| *component == 0x451f_aecb));
        assert!(merged.contains(&requested[0]));
        assert!(merged.contains(&requested[1]));
    }

    #[test]
    fn kind_one_glasses_replace_glasses_without_losing_current_outfit() {
        let mut appearance = vec![
            (0x451f_aecb, 0x44e2_1c90),
            (0x8853_b124, 0x44e2_1c90),
            (0x49ac_91c5, 0x44e2_1c90),
        ];
        let mut clothing = vec![(0x0505_c0fb, 1), (0xcd98_5a30, 2), (0x2bef_8f94, 3)];
        let before_clothing = clothing.clone();
        assert!(merge_kind_one_layer(
            &mut appearance,
            &mut clothing,
            (0xaa7a_4bd8, 0x44e2_1c90)
        ));
        assert_eq!(clothing, before_clothing);
        assert!(appearance.contains(&(0x8853_b124, 0x44e2_1c90)));
        assert!(appearance.contains(&(0xaa7a_4bd8, 0x44e2_1c90)));
        assert!(!appearance.contains(&(0x451f_aecb, 0x44e2_1c90)));
        assert_eq!(
            super::head_accessory_slot(0xaa7a_4bd8),
            Some(HeadAccessorySlot::Eyewear)
        );
        assert!(!is_guest_garment(0xaa7a_4bd8));
    }

    #[test]
    fn kind_one_shoes_replace_only_the_shoe_slot() {
        let mut appearance = vec![(0x8853_b124, 0x44e2_1c90), (0x451f_aecb, 0x44e2_1c90)];
        let mut clothing = vec![
            (0x0505_c0fb, 1),
            (0xcd98_5a30, 2),
            (0x2bef_8f94, 3),
            (0x18b3_299a, 4),
        ];
        assert!(merge_kind_one_layer(
            &mut appearance,
            &mut clothing,
            (0x2905_7d56, 0x44e2_1c90)
        ));
        assert_eq!(appearance.len(), 2);
        assert!(clothing.contains(&(0x0505_c0fb, 1)));
        assert!(clothing.contains(&(0x18b3_299a, 4)));
        assert!(!clothing.contains(&(0x2bef_8f94, 3)));
        assert!(clothing.contains(&(0x2905_7d56, 0x44e2_1c90)));
    }

    #[test]
    fn original_outfit_changes_drop_previous_shirt_and_backpack_strap_layers() {
        let baseline = vec![
            (0x4f8b_73eb, 0x44e2_1c90), // selected model's own hairstyle
            (0xbdee_046e, 0x44e2_1c90), // selected model's own face material
        ];
        let previous_owned = vec![
            (0xdab7_309a, 0xd0e9_dcbf), // unclassified tropical shirt that stuck to the model
            (0x7fc0_bfba, 0x7992_8467), // carried backpack/strap mesh
            (0xf6b9_14eb, 0xebfd_59b5), // companion strap layer
        ];
        let mut current = baseline.clone();
        current.extend_from_slice(&previous_owned);

        restore_previous_outfit_appearance(&mut current, &previous_owned, &baseline, false);
        let requested = vec![
            (0x2165_e156, 0x9ed8_3011), // formal outer layer from the runtime log
            (0x310c_2f19, 0x44e2_1c90), // formal inner layer from the runtime log
        ];
        let merged = merge_lucia_clothes_appearance(&current, &requested);
        assert!(!merged.contains(&previous_owned[0]));
        assert!(!merged.contains(&previous_owned[1]));
        assert!(!merged.contains(&previous_owned[2]));
        assert!(merged.contains(&baseline[0]));
        assert!(merged.contains(&baseline[1]));
        assert!(merged.contains(&requested[0]));
        assert!(merged.contains(&requested[1]));

        let owned = outfit_owned_appearance(&requested, &baseline, "mandy");
        assert_eq!(owned, requested);
    }

    #[test]
    fn outfit_cleanup_restores_native_hair_but_never_removed_native_hat() {
        let hair = 0x4f8b_73eb;
        let hat = 0x8853_b124;
        let baseline = vec![(hair, 1), (hat, 1)];
        let previous_owned = vec![(hair, 2), (hat, 2)];
        let mut current = previous_owned.clone();
        restore_previous_outfit_appearance(&mut current, &previous_owned, &baseline, false);
        assert!(current.contains(&(hair, 1)));
        assert!(!current.contains(&(hair, 2)));
        assert!(!current.contains(&(hat, 1)));
        assert!(!current.contains(&(hat, 2)));
    }

    #[test]
    fn authoritative_delta_keeps_unclassified_new_shirt_but_store_patch_ignores_it() {
        let tee = (0x1234_5678, 0x8765_4321);
        let patch = OutfitPatch {
            added: vec![tee],
            removed: Vec::new(),
            replace_tail: 0,
            tail_added: Vec::new(),
            preserve_visible_appearance: false,
        };
        let mut appearance = Vec::new();
        let mut clothing = Vec::new();
        assert!(merge_outfit_patch_layers(
            &mut appearance,
            &mut clothing,
            &[],
            &patch,
            0,
            false
        ));
        assert!(appearance.contains(&tee));

        let mut store_appearance = Vec::new();
        let mut store_clothing = Vec::new();
        assert!(merge_outfit_patch_layers(
            &mut store_appearance,
            &mut store_clothing,
            &[],
            &patch,
            0,
            true
        ));
        assert!(store_appearance.is_empty());
        assert!(store_clothing.is_empty());
    }

    #[test]
    fn kind_three_shoe_preview_changes_only_the_visible_shoes() {
        // Captured from protagonist-swap.log on 2026-12-17: the shoe shop sent a hidden
        // tropical-outfit base at 15:39:28 and again at 15:40:32. Between those snaps only the
        // trailing shoe component changed (8ab62d01 -> 7cdc6b56), plus a middle accessory that
        // the player's visible white-top outfit already had.
        let hidden_before = vec![
            (0xda41_b1ae, 0x44e2_1c90),
            (0x9342_c964, 0x44e2_1c90),
            (0xadb2_06b7, 0x44e2_1c90),
            (0x9a20_772d, 0x44e2_1c90),
            (0x806b_7d17, 0x44e2_1c90),
            (0x2d33_8191, 0x44e2_1c90),
            (0x4f8b_73eb, 0x44e2_1c90),
            (0xe321_3548, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0x776b_20b8, 0x44e2_1c90),
            (0xcd31_8bac, 0x44e2_1c90),
            (0x21bb_b052, 0x44e2_1c90),
            (0x4f4a_1246, 0x44e2_1c90),
            (0xd224_0e19, 0x44e2_1c90),
            (0xf800_af82, 0x44e2_1c90),
            (0x6e37_4980, 0x44e2_1c90),
            (0xecac_6fce, 0x44e2_1c90),
            (0xdab7_309a, 0xd0e9_dcbf),
            (0x5d85_91e7, 0x0ca9_532a),
            (0x8ab6_2d01, 0x1e2f_0834),
        ];
        let mut hidden_after = hidden_before.clone();
        hidden_after.remove(hidden_after.len() - 1);
        hidden_after.insert(hidden_after.len() - 6, (0xbcb9_eef9, 0x44e2_1c90));
        hidden_after.push((0x7cdc_6b56, 0x1e2f_0834));
        let previous = mutable_outfit_snapshot(&hidden_before, "mandy");
        let current = mutable_outfit_snapshot(&hidden_after, "mandy");
        assert!(previous.store_preview);
        assert!(current.store_preview);
        let OutfitDelta::Apply(patch) =
            outfit_delta(&previous, &current).expect("single-slot shop delta")
        else {
            panic!("a changed shoe must not be classified as an identical outfit");
        };
        assert_eq!(patch.replace_tail, 1);
        assert_eq!(patch.tail_added, vec![(0x7cdc_6b56, 0x1e2f_0834)]);
        assert!(patch.removed.contains(&(0x8ab6_2d01, 0x1e2f_0834)));

        // The player is visibly wearing the white crop top and denim shorts, not the hidden
        // tropical outfit used by the store.
        let mut visible = vec![
            (0xda41_b1ae, 0x44e2_1c90),
            (0x9342_c964, 0x44e2_1c90),
            (0xadb2_06b7, 0x44e2_1c90),
            (0x9a20_772d, 0x44e2_1c90),
            (0x806b_7d17, 0x44e2_1c90),
            (0x2d33_8191, 0x44e2_1c90),
            (0x4f8b_73eb, 0x44e2_1c90),
            (0xe321_3548, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0x776b_20b8, 0x44e2_1c90),
            (0xcd31_8bac, 0x44e2_1c90),
            (0x21bb_b052, 0x44e2_1c90),
            (0xe043_fc8f, 0x44e2_1c90),
            (0xf7b4_7268, 0x44e2_1c90),
            (0xbcb9_eef9, 0x44e2_1c90),
            (0x00f9_06ae, 0x44e2_1c90),
            (0xeaf0_2d25, 0x1e2f_0834),
        ];
        let replaced = remove_patch_sources(&mut visible, "mandy", &patch);
        assert_eq!(replaced, 1);
        assert!(!visible
            .iter()
            .any(|(component, _)| *component == 0xeaf0_2d25));
        assert!(visible
            .iter()
            .any(|(component, _)| *component == 0xf7b4_7268));
        assert!(visible
            .iter()
            .any(|(component, _)| *component == 0x00f9_06ae));
        let (_, mut appearance, mut clothing) = split_guest_layers_for(&visible, true);
        assert!(merge_outfit_patch_layers(
            &mut appearance,
            &mut clothing,
            &visible,
            &patch,
            replaced,
            true
        ));
        assert!(appearance
            .iter()
            .chain(clothing.iter())
            .any(|piece| *piece == (0x00f9_06ae, 0x44e2_1c90)));
        assert!(appearance
            .iter()
            .chain(clothing.iter())
            .any(|piece| *piece == (0xf7b4_7268, 0x44e2_1c90)));
        assert!(!appearance.contains(&(0x7cdc_6b56, 0x1e2f_0834)));
        assert_eq!(clothing.last(), Some(&(0x7cdc_6b56, 0x1e2f_0834)));
        assert!(!appearance
            .iter()
            .chain(clothing.iter())
            .any(|(component, _)| *component == 0x8ab6_2d01));
        assert!(!appearance
            .iter()
            .chain(clothing.iter())
            .any(|(component, _)| *component == 0xdab7_309a));

        // The next preview in the same log removed an unrelated middle layer and appended two
        // unclassified native layers. Neither has a safe visible slot, so they must not leak into
        // the white-top outfit merely because the hidden preview base changed.
        let mut hidden_next = hidden_after.clone();
        hidden_next.retain(|(component, _)| *component != 0xd224_0e19);
        hidden_next.push((0x9192_8f85, 0x44e2_1c90));
        hidden_next.push((0x18cd_978d, 0x44e2_1c90));
        let next = mutable_outfit_snapshot(&hidden_next, "mandy");
        let OutfitDelta::Apply(next_patch) =
            outfit_delta(&current, &next).expect("follow-up preview delta")
        else {
            panic!("the preview changed and must be inspected");
        };
        assert_eq!(next_patch.replace_tail, 0);
        let before = (appearance.clone(), clothing.clone());
        assert!(merge_outfit_patch_layers(
            &mut appearance,
            &mut clothing,
            &visible,
            &next_patch,
            0,
            true
        ));
        assert_eq!((appearance, clothing), before);
    }

    #[test]
    fn shop_delta_uses_the_latest_preview_and_rejects_whole_outfit_changes() {
        let tropical = vec![
            (0x5350_5781, 0x44e2_1c90),
            (0xe321_3548, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0xcd31_8bac, 0x44e2_1c90),
            (0x21bb_b052, 0x44e2_1c90),
            (0xdab7_309a, 0xd0e9_dcbf),
            (0x5d85_91e7, 0x0ca9_532a),
            (0x8ab6_2d01, 0x1e2f_0834),
        ];
        let white = vec![
            (0x5350_5781, 0x44e2_1c90),
            (0xe321_3548, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0xcd31_8bac, 0x44e2_1c90),
            (0x21bb_b052, 0x44e2_1c90),
            (0xe043_fc8f, 0x44e2_1c90),
            (0xf7b4_7268, 0x44e2_1c90),
            (0x00f9_06ae, 0x44e2_1c90),
            (0xeaf0_2d25, 0x1e2f_0834),
        ];
        let tropical = mutable_outfit_snapshot(&tropical, "mandy");
        let mut white = mutable_outfit_snapshot(&white, "mandy");
        white.store_preview = true; // A preview that replaced the tropical base is still in-shop.
        assert!(tropical.store_preview);
        assert_eq!(outfit_delta(&tropical, &tropical), Some(OutfitDelta::Same));
        assert_eq!(outfit_delta(&tropical, &white), None);

        assert_eq!(
            best_outfit_delta(std::slice::from_ref(&tropical), &white),
            None
        );
        let mut changed = tropical.clone();
        changed.order.pop();
        changed.order.push((0x7cdc_6b56, 0x1e2f_0834));
        let delta = best_outfit_delta(std::slice::from_ref(&tropical), &changed);
        assert!(matches!(
            delta,
            Some(OutfitDelta::Apply(OutfitPatch {
                replace_tail: 1,
                preserve_visible_appearance: true,
                ..
            }))
        ));
        // A -> B -> A must reverse the shoe change instead of treating the old A as a wardrobe
        // selection and leaving B on screen.
        let mut history = vec![tropical.clone()];
        remember_outfit_snapshot(&mut history, changed.clone());
        let reverse = best_outfit_delta(&history, &tropical);
        assert!(matches!(
            reverse,
            Some(OutfitDelta::Apply(OutfitPatch {
                preserve_visible_appearance: true,
                ..
            }))
        ));
        if let Some(OutfitDelta::Apply(reverse)) = best_outfit_delta(&history, &tropical) {
            assert!(reverse.removed.contains(&(0x7cdc_6b56, 0x1e2f_0834)));
            assert!(reverse.added.contains(&(0x8ab6_2d01, 0x1e2f_0834)));
        }
        remember_outfit_snapshot(&mut history, tropical.clone());
        assert_eq!(history.last(), Some(&tropical));
        assert_eq!(
            best_outfit_delta(&history, &tropical),
            Some(OutfitDelta::Same)
        );
    }

    #[test]
    fn original_wardrobe_similar_outfits_never_take_the_store_delta_path() {
        // Captured from protagonist-swap.log on 2026-12-17 at 19:16:39 and 19:17:16.
        // The wardrobe's second outfit shares almost every piece with the earlier one. 0.1.1
        // treated that similarity as a hidden-store delta, removed b274ea8b and projected only
        // edbb4cec + bcb9eef9 onto what was visibly worn. The result was a missing top/jacket and
        // missing trousers after leaving the wardrobe.
        let first = vec![
            (0x7733_f39e, 0x44e2_1c90),
            (0x8ee4_1e40, 0x44e2_1c90),
            (0x5d78_8b10, 0x44e2_1c90),
            (0x0a2d_00a2, 0x44e2_1c90),
            (0x72c8_3830, 0x44e2_1c90),
            (0x4f4a_1246, 0x44e2_1c90),
            (0xf113_08d5, 0x44e2_1c90),
            (0xd7ec_ebfc, 0x44e2_1c90),
            (0x58ed_26d1, 0x44e2_1c90),
            (0xb274_ea8b, 0x44e2_1c90),
            (0xd224_0e19, 0x44e2_1c90),
            (0xf800_af82, 0x44e2_1c90),
            (0x6e37_4980, 0x44e2_1c90),
            (0xecac_6fce, 0x44e2_1c90),
            (0x8527_1ebb, 0x1e2f_0834),
            (0x283d_ec85, 0x44e2_1c90),
        ];
        let mut jacket_request = first.clone();
        jacket_request.retain(|piece| piece.0 != 0xb274_ea8b);
        jacket_request.push((0xbcb9_eef9, 0x44e2_1c90));
        jacket_request.push((0xedbb_4cec, 0x0ca9_532a));

        let previous = mutable_outfit_snapshot(&first, "mandy");
        let current = mutable_outfit_snapshot(&jacket_request, "mandy");
        assert!(!previous.store_preview);
        assert!(!current.store_preview);
        // The raw similarity heuristic still sees a small delta; the store marker gate must stop
        // it from being applied to a normal wardrobe look.
        assert!(matches!(
            outfit_delta(&previous, &current),
            Some(OutfitDelta::Apply(_))
        ));
        assert_eq!(best_outfit_delta(&[previous], &current), None);
    }

    #[test]
    fn store_preview_requires_the_complete_hidden_base_signature() {
        let mut preview = vec![
            (0xe321_3548, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0xcd31_8bac, 0x44e2_1c90),
            (0x21bb_b052, 0x44e2_1c90),
            (0xdab7_309a, 0xd0e9_dcbf),
            (0x5d85_91e7, 0x0ca9_532a),
        ];
        assert!(mutable_outfit_snapshot(&preview, "mandy").store_preview);
        preview.retain(|(component, _)| *component != 0x5d85_91e7);
        assert!(!mutable_outfit_snapshot(&preview, "mandy").store_preview);
    }

    #[test]
    fn tail_replacement_never_removes_selected_body_or_hair() {
        let mut visible = vec![(0x9a20_772d, 0x44e2_1c90), (0x4f8b_73eb, 0x44e2_1c90)];
        let before = visible.clone();
        let patch = OutfitPatch {
            added: vec![(0x7cdc_6b56, 0x1e2f_0834)],
            removed: Vec::new(),
            replace_tail: 1,
            tail_added: vec![(0x7cdc_6b56, 0x1e2f_0834)],
            preserve_visible_appearance: true,
        };
        assert_eq!(remove_patch_sources(&mut visible, "mandy", &patch), 0);
        assert_eq!(visible, before);
    }

    #[test]
    fn kind_one_accessory_preserves_current_clothes_and_other_accessories() {
        let mut appearance = vec![
            (0x8853_b124, 0x44e2_1c90),
            (0xaa7a_4bd8, 0x44e2_1c90),
            (0x9a93_3fc0, 1),
        ];
        let mut clothing = vec![(0x0505_c0fb, 1), (0xcd98_5a30, 2), (0x2bef_8f94, 3)];
        let before_clothing = clothing.clone();
        assert!(merge_kind_one_layer(
            &mut appearance,
            &mut clothing,
            (0x9a93_3fc0, 2)
        ));
        assert_eq!(clothing, before_clothing);
        assert!(appearance.contains(&(0x8853_b124, 0x44e2_1c90)));
        assert!(appearance.contains(&(0xaa7a_4bd8, 0x44e2_1c90)));
        assert!(!appearance.contains(&(0x9a93_3fc0, 1)));
        assert!(appearance.contains(&(0x9a93_3fc0, 2)));
    }

    #[test]
    fn a_new_shop_outfit_releases_a_fixed_preset_only_when_it_differs() {
        let saved = Box::leak(Box::new([0u8; 16]));
        saved[..12].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 3, 4, 15, 255]);
        let same = Box::leak(Box::new([0u8; 16]));
        same[..12].copy_from_slice(&saved[..12]);
        let changed = Box::leak(Box::new([0u8; 16]));
        changed[..12].copy_from_slice(&saved[..12]);
        changed[4] ^= 1;
        let saved = saved.as_ptr() as usize;
        assert!(!super::fixed_preset_should_yield(
            saved,
            same.as_ptr() as u64,
            true,
            0x30_0000
        ));
        assert!(super::fixed_preset_should_yield(
            saved,
            changed.as_ptr() as u64,
            true,
            0x30_0000
        ));
    }

    #[test]
    fn prefetch_marks_expire_without_blocking_later_requests() {
        let now = std::time::Instant::now();
        assert!(super::prefetch_mark_fresh(
            now,
            now + super::PREFETCH_MARK_TTL - std::time::Duration::from_millis(1)
        ));
        assert!(!super::prefetch_mark_fresh(
            now,
            now + super::PREFETCH_MARK_TTL
        ));
    }

    #[test]
    fn fixed_model_prefetch_uses_that_models_own_initial_look() {
        assert_eq!(super::prefetch_look_index("bailey", 2), 0);
        assert_eq!(super::prefetch_look_index("mandy", 9), 0);
    }

    #[test]
    fn a_user_apply_always_publishes_its_source_request() {
        let now = std::time::Instant::now();
        let key = (0x6307_3d1e_e4a0_783a, 2);
        let recent = Some((key.0, key.1, now));
        assert!(super::guest_source_request_due(
            recent, key, now, true, true
        ));
        assert!(!super::guest_source_request_due(
            recent, key, now, true, false
        ));
        assert!(super::guest_source_request_due(
            recent,
            key,
            now + super::GUEST_SOURCE_RECHECK_DELAY,
            false,
            false
        ));
        assert!(!super::guest_source_request_due(
            recent,
            key,
            now + super::GUEST_SOURCE_RECHECK_DELAY,
            true,
            false
        ));
        assert!(super::guest_source_request_due(
            recent,
            (key.0, key.1 + 1),
            now,
            true,
            false
        ));
    }

    #[test]
    fn explicit_live_model_click_stays_on_composed_retry_path() {
        use std::sync::atomic::Ordering::Relaxed;

        let lead = Lead::new(0, "test", 0x1234);
        let generation = lead.model_generation_now();
        lead.begin_live_model_application("bailey");
        assert_eq!(lead.model_generation_now(), generation + 1);
        assert!(lead.live_model_applied.load(Relaxed));
    }

    #[test]
    fn failed_live_model_streaming_stops_after_bounded_backoff() {
        let lead = Lead::new(0, "test", 0x1234);
        for _ in 0..super::LIVE_MODEL_RETRY_LIMIT {
            assert!(lead.schedule_live_model_retry(false));
        }
        assert!(!lead.schedule_live_model_retry(false));
        assert!(lead.wardrobe_retry_due.lock().unwrap().is_none());
    }

    #[test]
    fn original_lucia_outfit_retry_is_copied_generation_tagged_and_reset() {
        let lead = Lead::new(0, "test", 0x1234);
        let generation = lead.model_generation_now();
        let pieces = vec![(0xda41_b1ae, 0x44e2_1c90), (0x9342_c964, 0x44e2_1c90)];
        let before = std::time::Instant::now();
        assert!(lead.queue_original_clothes_retry(0xc17a_8277, 0xee5b_9056, &pieces, true));
        assert!(!lead.queue_original_clothes_retry(0xc17a_8277, 0xee5b_9056, &pieces, true));
        let (pending, pending_generation, pending_left, pending_due) = {
            let queued = lead.original_clothes_redo.lock().unwrap();
            let queued = queued.as_ref().expect("original outfit retry queued");
            (
                queued.pieces.clone(),
                queued.generation,
                queued.left,
                queued.due,
            )
        };
        assert_eq!(pending, pieces);
        assert_eq!(pending_generation, generation);
        assert_eq!(pending_left, super::ORIGINAL_CLOTHES_RETRIES);
        assert!(pending_due >= before + super::ORIGINAL_CLOTHES_RETRY_DELAY);

        lead.cancel_delayed_applications();
        assert!(lead.original_clothes_redo.lock().unwrap().is_none());
        assert!(lead.queue_original_clothes_retry(0xc17a_8277, 0xee5b_9056, &pieces, true));
        lead.reset_character_runtime();
        assert!(lead.original_clothes_redo.lock().unwrap().is_none());
        assert_eq!(lead.model_generation_now(), generation + 1);
    }

    #[test]
    fn native_wardrobe_burst_projects_only_the_changed_garment_over_the_world_outfit() {
        let w = 0x44e2_1c90;
        // Hashes captured from protagonist-swap.log on 2026-12-17.
        let base = vec![
            (0xf113_08d5, w),
            (0x58ed_26d1, w),
            (0xcb5b_a5db, w),
            (0x0f04_1bfd, w),
            (0xa285_e721, w),           // pink bikini top
            (0x5d85_91e7, 0x0ca9_532a), // cargo trousers
            (0x283d_ec85, w),           // final outfit layer added by the last wardrobe stage
        ];
        let white = vec![
            (0xe043_fc8f, w),
            (0xf113_08d5, w),
            (0x58ed_26d1, w),
            (0xf7b4_7268, 0x0ca9_532a), // denim shorts
            (0x2bef_8f94, w),
            (0x00f9_06ae, w), // white crop top
        ];

        assert_eq!(
            wardrobe_raw_decision(Some(&base), Some(&base), &white),
            WardrobeRawDecision::Full,
            "selecting a complete saved outfit must remain a full replacement"
        );
        let reset = &base[..base.len() - 1];
        assert_eq!(
            wardrobe_raw_decision(Some(&base), Some(&white), reset),
            WardrobeRawDecision::Keep,
            "the stale base must not overwrite the white world outfit"
        );
        let patch = wardrobe_item_patch(reset, &base).expect("base reset -> completed request");
        assert_eq!(patch.added, vec![(0x283d_ec85, w)]);
        assert!(patch.removed.is_empty());
        assert_eq!(
            wardrobe_raw_decision(Some(&base), Some(reset), &base),
            WardrobeRawDecision::Patch(patch)
        );

        // After the white outfit, changing only the top must preserve the denim shorts.
        let mut changed_top = base.clone();
        changed_top.retain(|piece| piece.0 != 0xa285_e721);
        changed_top.push((0x62d2_e13b, w));
        let top_patch = match wardrobe_raw_decision(Some(&base), Some(&base), &changed_top) {
            WardrobeRawDecision::Patch(patch) => patch,
            other => panic!("expected a one-slot garment patch, got {other:?}"),
        };
        assert_eq!(top_patch.added, vec![(0x62d2_e13b, w)]);
        assert_eq!(top_patch.removed, vec![(0xa285_e721, w)]);

        assert!(is_guest_garment(0x283d_ec85));
        assert!(is_guest_garment(0xedbb_4cec));
    }

    #[test]
    fn wardrobe_request_debounce_keeps_only_the_latest_stage_and_resets_with_model() {
        let lead = Lead::new(0, "test", 0x1234);
        let w = 0x44e2_1c90;
        let before = std::time::Instant::now();
        // The test does not have a live game look; mem::bytes rejects its pointer before the
        // queue write, so exercise the pure timing policy through a small local heap look.
        let look = [0x22u8; 16];
        let look_ptr = look.as_ptr() as u64;
        lead.queue_wardrobe_request(0x1111, 0xaaaa, &[(0x00f9_06ae, w)], look_ptr);
        lead.queue_wardrobe_request(
            0x2222,
            0xbbbb,
            &[(0x00f9_06ae, w), (0x283d_ec85, w)],
            look_ptr,
        );
        let pending = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .clone()
            .expect("latest wardrobe request queued");
        assert_eq!(pending.id, 0x2222);
        assert_eq!(pending.filed, 0xbbbb);
        assert_eq!(pending.pieces.len(), 2);
        assert!(pending.due >= before + WARDROBE_REQUEST_SETTLE_DELAY);

        lead.mark_wardrobe_sync_needed();
        assert!(lead
            .wardrobe_sync_needed
            .load(std::sync::atomic::Ordering::Relaxed));
        lead.reset_character_runtime();
        assert!(lead.wardrobe_pending.lock().unwrap().is_none());
        assert!(!lead
            .wardrobe_sync_needed
            .load(std::sync::atomic::Ordering::Relaxed));
    }
}
