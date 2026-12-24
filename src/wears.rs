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

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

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
static NAKED_ANATOMY_MODEL_CURSOR: AtomicUsize = AtomicUsize::new(0);
static NAKED_LOWER_TAG_HELD: AtomicBool = AtomicBool::new(false);
static WEARS_SAID: AtomicU64 = AtomicU64::new(0);
static WEARS_LAST: Mutex<Option<((u64, [u8; 12], u8, u32), std::time::Instant)>> = Mutex::new(None);
static WEARS_SKIPPED: AtomicU64 = AtomicU64::new(0);
const WEARS_RUN: std::time::Duration = std::time::Duration::from_millis(1000);
/// The game often refuses a composed outfit on the frame the modal closes, then accepts it
/// shortly afterwards once focus and the outfit record have settled. Retry without rebuilding
/// the character and report this as pending rather than as a failure.
const MERGE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
/// The game can accept the first composed wardrobe look but finish binding its ped only after
/// that first call returns. Re-apply a newly composed local-player look once after the UI frame
/// settles; this is deliberately slower and much shorter lived than the generic 16 ms retry.
const LOCAL_LOOK_SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(96);
const LOCAL_LOOK_REAPPLIES: u8 = 6;
/// Unconfirmed wardrobe previews arrive as several kind-3 requests: a base reset, then the
/// completed garment layer, usually 160-180 ms later. Coalesce only those passive previews so
/// browsing does not trigger repeated composition. An explicit Wear input bypasses this delay and
/// is processed on the next game tick, superseding older retries.
const WARDROBE_REQUEST_SETTLE_DELAY: std::time::Duration = std::time::Duration::from_millis(200);
/// Native wardrobe category and item navigation submits the same kind-3 look records as an
/// actual Apply. Keep those records as previews until the frontend's dedicated "Wear" button is
/// observed. Players can inspect a preview for several seconds before confirming, and the game can
/// emit its terminal record several seconds after the click. Bind one click to the live candidate
/// for this bounded window so a normal pause in the wardrobe does not make Apply appear ignored.
const WARDROBE_CONFIRM_LEAD: std::time::Duration = std::time::Duration::from_secs(15);
const WARDROBE_CONFIRM_ECHO_GRACE: std::time::Duration = std::time::Duration::from_millis(250);
/// One-item accessory changes and full outfits use the same bounded native wardrobe transaction.
/// Keeping one window for both avoids a timing gap where the input monitor captures Apply but the
/// deferred preview worker does not recognize that same click.
const WARDROBE_SMALL_ITEM_CONFIRM_LEAD: std::time::Duration = std::time::Duration::from_secs(15);
/// A later stage may arrive after the first explicit Apply on a slow instance. It remains part of
/// the same bounded transaction rather than requiring a second click.
const WARDROBE_DELAYED_STAGE_CONFIRM_LEAD: std::time::Duration = std::time::Duration::from_secs(15);
/// A native wardrobe preview is a live UI state, not a 200 ms command. Players often inspect an
/// item for several seconds before pressing Apply. Keep the latest preview pending until Apply
/// arrives, a newer preview replaces it, or this idle lifetime expires.
const WARDROBE_PREVIEW_TTL: std::time::Duration = std::time::Duration::from_secs(30);
/// While an unconfirmed preview is waiting for Apply, re-check it at a small cadence without
/// dropping it or spamming the log. Confirmation shortens the deadline to the settle delay.
const WARDROBE_PREVIEW_REPOLL: std::time::Duration = std::time::Duration::from_millis(120);
/// Waits until rapid wardrobe navigation has actually stopped before speculatively composing a
/// preview. Scrolling through outfits changes the candidate every few frames; warming every
/// intermediate item made one Apply wait behind dozens of native compositions.
const WARDROBE_PREVIEW_WARM_IDLE: std::time::Duration = std::time::Duration::from_millis(420);
/// A native look chosen in the mod panel owns the visible fallback briefly while the native
/// wardrobe can still echo the look that was visible before the click. A confirmed wardrobe
/// action, another outfit choice or a model change releases it immediately.
const EXPLICIT_NATIVE_LOOK_TTL: std::time::Duration = std::time::Duration::from_secs(120);
/// A panel/model transition arms entry synchronization for the stale native record. Keep it long
/// enough for the player to keep exploring before opening the next wardrobe; the marker is consumed
/// by a native local request rather than by ordinary world or story dressing.
const WARDROBE_ENTRY_SYNC_TTL: std::time::Duration = std::time::Duration::from_secs(120);
/// While the first selected model is still finishing its startup outfit, opening the native
/// wardrobe can emit two complete saved records in quick succession. Both are navigation layers,
/// not Apply clicks. Keep a short, one-shot gate so neither record replaces the correct world
/// outfit; a later explicit choice, including a complete saved outfit, is still applied.
const WARDROBE_ENTRY_GUARD_TTL: std::time::Duration = std::time::Duration::from_secs(4);
const WARDROBE_ENTRY_GUARD_RECORDS: u8 = 2;
/// Store previews form a short consecutive sequence. Keep the previous hidden preview for a
/// shopping session, but let old store state expire after leaving the shop.
const STORE_PREVIEW_HISTORY_TTL: std::time::Duration = std::time::Duration::from_secs(20);
const NATIVE_PASSTHROUGH_LOOKS: usize = 8;
/// Live model clicks still retry quickly, without reusing the longer clothing-file bind window.
const LIVE_MODEL_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(32);
/// Bound failed model streaming after roughly eight seconds. A permanent mismatch must not keep
/// rewriting the command file at frame rate for the rest of the session.
const LIVE_MODEL_RETRY_LIMIT: usize = 48;
/// If an original Lucia wardrobe request arrives before the selected model look is resident,
/// keep the requested piece set and retry it after the streaming request completes. This never
/// depends on the source NPC still being nearby.
const ORIGINAL_CLOTHES_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(48);
/// The native Apply record is frequently valid only a few frames after composition. Polling that
/// short asynchronous bind at one game tick avoids adding another visible 48 ms cadence.
const WARDROBE_FILE_BIND_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
/// The wardrobe also closes the gap between its menu transitions and a usable outfit record.
/// Poll the exact native transaction at the same one-tick cadence instead of making the player
/// wait another 48 ms after every missing/refused intermediate stage.
const WARDROBE_RECORD_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
const ORIGINAL_CLOTHES_RETRIES: u8 = 200;
const NAKED_PREPARE_RETRY_FRAMES: usize = 1800;
const NAKED_APPLY_RETRY_FRAMES: usize = 600;
const VERBOSE_LOOK_LOGS: usize = 96;
const GUEST_MERGE_RETRIES: u8 = 160;
const GUEST_SOURCE_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
/// An absent source model must first be activated through VISE and then stream its look. The old
/// 48-tick budget (under one second) expired while the source was still loading and made valid
/// Delights/Joh stage outfits look permanently incomplete. Keep polling long enough for the
/// normal world streamer while the progress indicator reports the real loading stage.
const GUEST_SOURCE_RETRIES: u16 = 360;
const NATIVE_PRESET_RETRIES: u8 = 160;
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
/// The selected model and its source outfit finish streaming asynchronously. Retry the startup
/// source request at most once per native outfit refresh window, and stop permanently after the
/// Mandy source model becomes resident and its files have been requested once.
const STARTUP_OUTFIT_PREFETCH_RETRY_DELAY: std::time::Duration =
    std::time::Duration::from_millis(900);
/// About fourteen seconds total: enough for a slow disc/world load, but never a session-long loop
/// over the single-slot VISE command bridge.
const STARTUP_OUTFIT_PREFETCH_MAX_ATTEMPTS: usize = 16;
/// A look's pieces: {component, wardrobe} pairs.
type Pieces = Vec<(u32, u32)>;
/// Result of a successfully dressed catalogue outfit. `Acquired` is returned exactly once per
/// outfit and game session, after its resources completed loading for the first time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GuestOutcome {
    Applied,
    Acquired,
    Pending,
    Superseded,
}

/// Result of composing one of Mandy's native presets on a non-Mandy model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativePresetOutcome {
    Applied,
    Pending,
    Superseded,
}

#[derive(Clone, Copy, Debug)]
struct CachedComposition {
    look: Option<usize>,
    count: u32,
    busy: bool,
    from_cache: bool,
}

struct OutfitPatchPlan {
    all: Pieces,
    base: Pieces,
    appearance: Pieces,
    clothing: Pieces,
    applied: AppliedOutfitPatch,
    owned_candidates: Pieces,
    replace_model_order: bool,
    replaced_tail: usize,
    filed: u32,
    version: u64,
}

impl OutfitPatchPlan {
    fn accepts(&self, actual: &[(u32, u32)]) -> bool {
        composition_is_complete(actual, &self.base, &self.clothing)
            && composition_keeps_requested_hair(actual, &self.appearance)
            && self.applied.is_visible_in(actual)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PatchApplication {
    /// A new composition was produced (or found in the cache) and can be applied.
    Composed(u64),
    /// The composition released a fixed preset, which deliberately advanced the generations while
    /// this request was building. The caller owns the result but must adopt the new generations
    /// before checking whether its retry is still current.
    ComposedAfterReset(u64),
    /// Nothing new could be composed. The optional look is only a safe visual fallback.
    Unchanged(Option<u64>),
    /// A newer wardrobe, shop, preset or model request replaced this one while it was composing.
    /// The optional look is the current visible outfit and must not be dressed or committed.
    Superseded(Option<u64>),
}

#[derive(Clone, Debug)]
struct LiveModelComposition {
    id: String,
    look: usize,
    model_look: usize,
    model_number: u32,
    model_outfit: u32,
    /// Filing hash owned by the selected model's archive. This is the model residency/identity
    /// check and must not be confused with the filing hash of a composed outfit.
    model_archive_filed: u32,
    /// Filing hash of the exact cached composed look. It may differ from the model archive when
    /// the player's current outfit came from another archive.
    outfit_filed: u32,
    pieces: Pieces,
    base: Pieces,
    /// The selected model's native appearance before player hair, make-up or accessories were
    /// layered over it. Keeping this separate prevents a cached user look from becoming the
    /// model's permanent baseline and restoring old accessories forever.
    model_baseline: Pieces,
    appearance: Pieces,
}

#[derive(Clone, Debug)]
struct ModelSourceComposition {
    id: String,
    model_number: u32,
    model_filed: u32,
    look: [u8; 16],
    pieces: Pieces,
}

/// A look copied together with the exact layers read from it. `wearing_pieces` and
/// `merge_current` are updated by different hooks and can briefly describe different outfits;
/// shop and wardrobe deltas must never combine those two generations.
#[derive(Clone, Debug, Eq, PartialEq)]
struct VisibleOutfitRecord {
    look: [u8; 16],
    pieces: Pieces,
}

/// The authoritative outfit a shop/wardrobe delta may modify, together with the exact look
/// identity that produced it. Keeping these fields paired prevents a newly visible outfit from
/// being composed with the filing hash of an older `merge_current` or cached preset.
#[derive(Clone, Debug, Eq, PartialEq)]
struct PatchOwner {
    look: Option<[u8; 16]>,
    pieces: Pieces,
}

/// A failed direct dress retry. The outfit generation makes an old retry from the same model
/// irrelevant as soon as the player chooses a newer wardrobe item, preset or shop purchase.
#[derive(Clone, Copy, Debug)]
struct LookRetry {
    look: usize,
    due: std::time::Instant,
    attempts: u8,
    model_generation: u64,
    outfit_generation: u64,
    /// True when this retry owns a deferred runtime commit. A matching pending commit must then
    /// install successfully before the retry may be reported as applied.
    commit_expected: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PendingCommitRelation {
    /// No deferred transaction exists, so an accepted direct dress owns the runtime state.
    None,
    /// The accepted look is owned by the current deferred transaction. Its caller must install
    /// the complete commit before any runtime state is changed.
    Matching,
    /// Another or stale deferred transaction owns the state. The accepted game echo is ignored.
    Different,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DeferredDressOutcome {
    /// The game accepted the look and its matching runtime commit was installed.
    Applied,
    /// The game refused the look, so the transaction may still be retried while it is current.
    Refused,
    /// A newer request removed or replaced the transaction before it could be installed.
    Superseded,
}

/// Runtime state that becomes authoritative only after the game accepts the corresponding look.
/// A refused first dress used to advance these fields anyway, so the code believed the player was
/// wearing an outfit that was never shown and the next click composed from the wrong baseline.
#[derive(Clone, Debug, Default)]
struct OutfitRuntimeCommit {
    look: usize,
    /// Generations captured when this transaction was created. A delayed composition may finish
    /// after the player selected something newer, in which case none of its runtime state may be
    /// installed. Zero keeps manually constructed test commits backward-compatible.
    model_generation: u64,
    outfit_generation: u64,
    /// The exact Lucia ped validated when an explicit panel click began this transaction. Runtime
    /// cache resets can temporarily make record-based ownership unknown, so a deferred commit must
    /// retain this token instead of requiring the same transient lookup twice.
    target_player: Option<u64>,
    wearing_pieces: Option<Pieces>,
    model_order: Option<Pieces>,
    merge_base: Option<Pieces>,
    merge_appearance: Option<Pieces>,
    model_appearance: Option<Pieces>,
    game_outfit_appearance: Option<Pieces>,
    record_game_outfit: bool,
    game_outfit_candidates: Option<Pieces>,
    wardrobe_cache: Option<(usize, usize)>,
    clear_wardrobe_cache: bool,
    clear_naked_look: bool,
    skin_worn: Option<bool>,
    live_model: Option<LiveModelComposition>,
    /// Publish this model as the visible live identity only after the game accepts this exact
    /// runtime commit. A pending click must never make another model's body look applied.
    confirm_live_model: Option<String>,
    mark_wardrobe_sync: bool,
}

impl OutfitRuntimeCommit {
    fn new(look: usize) -> Self {
        Self {
            look,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug)]
struct PendingOutfitCommit {
    commit: OutfitRuntimeCommit,
    model_generation: u64,
    outfit_generation: u64,
    /// Set only when the deferred commit belongs to a shop-patch retry. Retry cleanup uses this
    /// ownership token so an older attempt cannot erase the state of a newer attempt that happens
    /// to share the same model/outfit generation.
    patch_request_sequence: Option<u64>,
}

#[derive(Clone, Debug)]
struct OutfitPatchRetry {
    patch: OutfitPatch,
    incoming_outfit: Option<Pieces>,
    transient_store_preview: bool,
    store_snapshot: Option<MutableOutfitSnapshot>,
    /// The visible outfit that failed to incorporate this patch. A retry is valid only while the
    /// player is still wearing that same baseline; a later native or mod outfit must win.
    owner_pieces: Option<Pieces>,
    due: std::time::Instant,
    attempts: u8,
    request_sequence: u64,
    model_generation: u64,
    outfit_generation: u64,
}

/// One game composer state together with the 16-byte look it produced. Keeping ownership here
/// lets cache eviction release both the game state and our look copy instead of leaking a new
/// heap block for every composition after the state cap is reached.
struct MergeState {
    state: u32,
    look: Box<[u8; 16]>,
    wardrobe_speculative: bool,
}

impl MergeState {
    fn look_ptr(&self) -> usize {
        self.look.as_ptr() as usize
    }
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

#[derive(Clone, Debug, Default)]
struct ShopOutfitHistory {
    entries: Vec<MutableOutfitSnapshot>,
    generation: u64,
    updated_at: Option<std::time::Instant>,
}

impl ShopOutfitHistory {
    fn clear(&mut self) {
        self.entries.clear();
        self.generation = 0;
        self.updated_at = None;
    }

    fn fresh(&self, generation: u64, now: std::time::Instant) -> bool {
        self.generation == generation
            && self.updated_at.is_some_and(|updated| {
                now.saturating_duration_since(updated) < STORE_PREVIEW_HISTORY_TTL
            })
    }

    fn remember(
        &mut self,
        snapshot: MutableOutfitSnapshot,
        generation: u64,
        now: std::time::Instant,
    ) {
        remember_outfit_snapshot(&mut self.entries, snapshot);
        self.generation = generation;
        self.updated_at = Some(now);
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct RawWardrobeLayers {
    clothing: Pieces,
    appearance: Pieces,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct WardrobeRawState {
    /// The game outfit from before the first current-world wardrobe request. Original wardrobes
    /// rebuild every single-item preview from this base, even after the player changed outfits.
    entry: Option<RawWardrobeLayers>,
    /// The preceding stable raw request. Comparing against this reveals the one item the player
    /// actually selected, while the stale base layers and eyewear are ignored.
    previous: Option<RawWardrobeLayers>,
    /// Complete previous records are kept alongside the filtered layers. The classification
    /// tables do not cover every original garment, and filtering alone can collapse two visibly
    /// different outfits to the same tiny layer set. The raw pair lets the state machine recover
    /// those changed hashes instead of treating the second Apply as a harmless base echo.
    entry_pieces: Option<Pieces>,
    previous_pieces: Option<Pieces>,
    /// One-shot startup/wardrobe entry navigation guard. This is deliberately bounded by time:
    /// once it expires, complete saved outfits are authoritative again.
    entry_guard_left: u8,
    entry_guard_until: Option<std::time::Instant>,
}

#[derive(Clone, Debug)]
struct WardrobePending {
    /// First stage of one native Apply burst. It survives later stages so the untouched wardrobe
    /// base is not lost when debounce coalesces `A -> A' -> A'+layer`.
    first_pieces: Pieces,
    /// Latest stage. This is the request applied once the burst settles.
    id: u32,
    filed: u32,
    pieces: Pieces,
    look_bytes: [u8; 16],
    /// First stage of this candidate. Navigation previews and their later layers are confirmed
    /// only when the dedicated Wear input was pressed around this time.
    first_seen: std::time::Instant,
    /// Once a real Wear press owns the transaction, composition retries preserve that decision.
    confirmed: bool,
    /// The physical Wear edge that first confirmed this candidate. Consumption targets this exact
    /// edge so a newer click can remain available for the wardrobe's delayed terminal stage.
    confirmed_at: Option<std::time::Instant>,
    candidate_changed_at: std::time::Instant,
    warmup: WardrobeWarmup,
    /// The input edge that last extended `due`. A native wardrobe can emit several records after
    /// the frontend Apply click; wait for that final record, but do not restart the timer for every
    /// later echo from the same key press.
    last_deferred_confirm: Option<std::time::Instant>,
    /// The exact composed look from a failed commit. The game can expose the outfit record one
    /// frame before it is ready to bind; retrying this same record avoids rebuilding a different
    /// look and paying the asynchronous file-bind/record-registration cost on every attempt.
    composed_look: Option<u64>,
    due: std::time::Instant,
    generation: u64,
    outfit_generation: u64,
    attempts: u8,
}

#[derive(Clone, Debug, Default)]
enum WardrobeWarmup {
    #[default]
    Untried,
    Miss,
    Ready(WardrobeWarmKey),
}

/// A speculative cache ticket, never a dressable pointer. Only the same candidate's Apply
/// can use it, and it must compute the exact same layers from the current visible outfit.
#[derive(Clone, Debug)]
struct WardrobeWarmKey {
    model_generation: u64,
    cache_key: u64,
    pieces: Pieces,
    filed: u32,
    version: u64,
}

impl WardrobeWarmKey {
    fn new(pending: &WardrobePending, plan: &OutfitPatchPlan) -> Self {
        let scope = merge_hash(
            merge_hash(0x5741_524d_4f4e_4c59, pending.generation),
            pending.outfit_generation,
        );
        Self {
            model_generation: pending.generation,
            cache_key: merge_signature(&plan.all, plan.filed, merge_hash(scope, plan.version)),
            pieces: plan.all.clone(),
            filed: plan.filed,
            version: plan.version,
        }
    }

    fn matches(&self, model_generation: u64, plan: &OutfitPatchPlan) -> bool {
        self.model_generation == model_generation
            && self.pieces == plan.all
            && self.filed == plan.filed
            && self.version == plan.version
    }
}

impl WardrobePending {
    fn may_warm(&self, now: std::time::Instant) -> bool {
        !self.confirmed
            && self.confirmed_at.is_none()
            && matches!(self.warmup, WardrobeWarmup::Untried)
            && now.saturating_duration_since(self.candidate_changed_at)
                >= WARDROBE_PREVIEW_WARM_IDLE
    }
}

/// Session-only two-way clothing toggle for the panel's "切换衣服" button. The selected model's
/// native garments and the player's currently worn garments are kept separately so repeated
/// presses never mix the two sets or persist transient runtime addresses.
#[derive(Clone, Debug, PartialEq)]
struct OutfitToggleState {
    model_id: String,
    model_outfit: settings::SavedOutfit,
    player_outfit: settings::SavedOutfit,
    showing_model: bool,
}

#[derive(Clone, Copy, Debug)]
struct WardrobeRetry {
    due: std::time::Instant,
    model_generation: u64,
    outfit_generation: u64,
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
    /// The complete native record identifies these additions as actual outfit layers even when
    /// their hashes are absent from the decoded slot tables. In that case `tail_added` must place
    /// them in clothing without displacing an unrelated visible tail item first.
    force_clothing_added: bool,
    /// True when this patch describes a hidden store base behind the currently visible outfit.
    /// Such a patch changes only the purchased slot; an authoritative visible-outfit change also
    /// drops the previous outfit's transient appearance layers.
    preserve_visible_appearance: bool,
    /// Portable hair, make-up, tattoo and accessory changes carried by the same wardrobe burst.
    /// Garments and appearance use different replacement rules, so they stay separate.
    appearance_added: Pieces,
    appearance_removed: Pieces,
}

/// The subset of an outfit patch that the composer actually incorporated. Raw shop comparisons
/// often contain unrelated hidden-base additions which are intentionally ignored; validating the
/// whole patch would reject those valid projections. Validating this applied subset catches the
/// opposite failure, where the requested top/jacket/accessory never reached the produced look.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct AppliedOutfitPatch {
    added: Pieces,
    removed: Pieces,
    appearance_added: Pieces,
    appearance_removed: Pieces,
}

impl AppliedOutfitPatch {
    fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.appearance_added.is_empty()
            && self.appearance_removed.is_empty()
    }

    fn is_visible_in(&self, produced: &[(u32, u32)]) -> bool {
        self.added.iter().all(|piece| produced.contains(piece))
            && self
                .appearance_added
                .iter()
                .all(|piece| produced.contains(piece))
            && self.removed.iter().all(|piece| !produced.contains(piece))
            && self
                .appearance_removed
                .iter()
                .all(|piece| !produced.contains(piece))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum OutfitDelta {
    Same,
    Apply(OutfitPatch),
}
/// The game's composer can return an owned look a few frames before its file lookup becomes
/// readable. Keep that exact owned state alive briefly and re-check it on the next retry instead
/// of discarding it and composing a different state every 48 ms.
#[derive(Clone, Copy, Debug)]
struct PendingComposition {
    signature: u64,
    look: usize,
    since: std::time::Instant,
}
/// Failed looks are not tried again immediately: a moving wardrobe asks for several outfits a
/// second, and a look that failed once will usually fail the same way until its files settle.
const MERGE_FAILURE_BACKOFF: std::time::Duration = std::time::Duration::from_secs(1);
const PENDING_COMPOSITION_GRACE: std::time::Duration = std::time::Duration::from_secs(8);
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
/// Default presentation layers that are commonly inserted or removed while the native wardrobe
/// swaps intermediate looks. They are not selectable garments: treating a bounce of either layer
/// as an outfit edit applied the hidden menu base over the player's visible clothes. Keep them in
/// the raw record so store detection still sees its complete marker set, but exclude them from
/// every wardrobe diff and from the projected clothing/appearance payload.
const NATIVE_OUTFIT_BASE_LAYERS: [u32; 2] = [0x776b_20b8, 0xe321_3548];
/// Native headgear observed in the live wardrobe but absent from the decoded looks export. Both
/// swap exclusively with each other while sunglasses stay in place, so they are Headwear, not
/// garments. Sorted for binary search.
const OBSERVED_MODEL_HEADWEAR: [u32; 2] = [0x46f4_d9d2, 0xeb02_335a];
/// Native salon layers absent from the exported look catalogue. In the Lucia and Vicki
/// captures they replace the active hair while the body and clothes stay unchanged.
/// 0x140a2f46 and 0x391c3f74 arrived together as one hairstyle. Sorted for binary search.
const OBSERVED_BARBER_HAIR_STYLES: [u32; 5] = [
    0x140a_2f46,
    0x391c_3f74,
    0x5ae9_0019,
    0x75e3_010b,
    0x79c7_07cf,
];
const DEFAULT_CACHE_SLOT: usize = usize::MAX;

fn is_native_outfit_base_layer(component: u32) -> bool {
    NATIVE_OUTFIT_BASE_LAYERS.binary_search(&component).is_ok()
}

fn is_model_headwear(component: u32) -> bool {
    MODEL_HEADWEAR.binary_search(&component).is_ok()
        || OBSERVED_MODEL_HEADWEAR.binary_search(&component).is_ok()
}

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

fn live_model_archive_matches(cached: &LiveModelComposition, current_model_filed: u32) -> bool {
    cached.model_archive_filed != 0 && cached.model_archive_filed == current_model_filed
}

/// A queued composed-look retry remains valid only until another look has been recorded as the
/// current applied appearance for this generation.
fn pending_look_still_current(pending: usize, applied: usize) -> bool {
    applied == 0 || applied == pending
}

/// A live/custom model may still be binding when an older game outfit echo arrives. Such an
/// echo usually contains the previous model's body, so absorbing its appearance before the
/// selected model has been composed permanently contaminates the player's hair/make-up baseline.
fn look_has_complete_selected_model(look: u64, selected_id: &str) -> bool {
    look_pieces(look)
        .is_some_and(|pieces| pieces_have_complete_selected_model(&pieces, selected_id))
}

fn pieces_have_complete_selected_model(pieces: &[(u32, u32)], selected_id: &str) -> bool {
    let (base, _, _) = split_guest_layers_for_character(pieces, selected_id);
    !base.is_empty() && selected_model_identity_complete(&base, selected_id)
}

/// The saved custom model slots belong only to Lucia (lead 0). Jason must never enter that
/// model-loading path, because both leads then tried to dress the same local player in different
/// looks and caused visible model/outfit flicker.
fn lead_custom_slot(index: usize, configured: Option<usize>) -> Option<usize> {
    (index == 0).then_some(configured).flatten()
}

/// Lucia and Mandy share the build's persistent default outfit and wardrobe-preset state.
/// Jason only has his own look, so those global outfit actions must never execute for lead 1.
fn lead_owns_lucia_outfit_state(index: usize) -> bool {
    index == 0
}

fn lead_outfit_preset_state(index: usize) -> (u8, usize) {
    if lead_owns_lucia_outfit_state(index) {
        settings::preset_state()
    } else {
        (0, 0)
    }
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

/// A barber/cosmetic game record contains replacement appearance layers but no garments. It is
/// not an instruction to undress. Preserve the complete clothing already visible on the selected
/// model whenever the incoming record contributes no garment at all.
fn complete_outfit_wearable_layers(
    pieces: &[(u32, u32)],
    model_presentation: &[(u32, u32)],
    requested_appearance: &[(u32, u32)],
    incoming_clothing: &[(u32, u32)],
    current_clothing: &[(u32, u32)],
) -> Pieces {
    let mut layers = original_outfit_layers(pieces, model_presentation, requested_appearance);
    if incoming_clothing.is_empty() {
        for piece in current_clothing {
            if !layers.contains(piece) {
                layers.push(*piece);
            }
        }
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

/// Compare complete rendered layer sets without depending on list order or look pointers.
fn same_piece_set(left: &[(u32, u32)], right: &[(u32, u32)]) -> bool {
    same_clothing_set(left, right)
}

/// Stable cache version for a complete original-outfit composition. The complete ordered layer
/// list and destination archive already identify the output; including the previously worn look
/// pointer in the signature forced every repeated Apply to miss the composer cache even when the
/// requested body, appearance and garments were identical.
const ORIGINAL_OUTFIT_COMPOSITION_VERSION: u64 = 0x4c55_4349_415f_4f55;

fn original_outfit_composition_signature(all: &[(u32, u32)], destination_filed: u32) -> u64 {
    merge_signature(all, destination_filed, ORIGINAL_OUTFIT_COMPOSITION_VERSION)
}

/// A native model look can bypass the composer only when it reproduces both the requested
/// garments and the player's current hair/make-up/accessories. Matching garments alone used to
/// restore the model's default appearance over the player's choices.
fn native_look_matches(
    pieces: &[(u32, u32)],
    clothing: &[(u32, u32)],
    appearance: &[(u32, u32)],
    selected_id: &str,
) -> bool {
    selected_model_identity_complete(pieces, selected_id)
        && same_clothing_set(&clothing_part(pieces, ClothingPart::Whole), clothing)
        && same_clothing_set(&player_appearance_baseline(pieces, selected_id), appearance)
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
    let presets: Vec<_> = (0..settings::NATIVE_PRESET_SLOTS)
        .map(settings::user_preset)
        .collect();
    native_preset_slot_in(saved, &presets)
}

fn native_preset_slot_in(
    saved: &[(u32, u32)],
    presets: &[Option<settings::SavedOutfit>],
) -> Option<usize> {
    if saved.is_empty() {
        return None;
    }
    presets.iter().enumerate().find_map(|(slot, preset)| {
        let preset = preset.as_ref()?;
        let source = clothing_part(&preset.pieces, ClothingPart::Whole);
        saved
            .iter()
            .all(|piece| source.contains(piece))
            .then_some(slot)
    })
}

/// Find the exact source look that must be resident before a saved default can be composed
/// around another model during save loading.
fn saved_default_source_request(
    saved: Option<&settings::SavedOutfit>,
    presets: &[Option<settings::SavedOutfit>],
) -> Option<(u64, u32)> {
    let saved = saved?;
    let clothing = clothing_part(&saved.pieces, ClothingPart::Whole);
    let slot = native_preset_slot_in(&clothing, presets)?;
    let mandy = roster::ALL.iter().find(|entry| entry.0 == "mandy")?;
    Some((mandy.2, slot as u32))
}

fn startup_outfit_prefetch_applicable(index: usize, restore: bool, fixed_preset: bool) -> bool {
    index == 0 && !restore && !fixed_preset
}

fn composition_has_identity(produced: &[(u32, u32)], required: &[(u32, u32)]) -> bool {
    !required.is_empty() && required.iter().all(|piece| produced.contains(piece))
}

/// A composed look is not complete merely because its head, body and garments survived. The
/// native composer can accept all requested pieces but silently omit a hairstyle while its source
/// archive is still streaming. Installing or caching that result makes every selectable model
/// appear bald until another save/load cycle happens to load the missing source.
fn composition_keeps_requested_hair(
    produced: &[(u32, u32)],
    requested_appearance: &[(u32, u32)],
) -> bool {
    // Compare the complete component:state pair. The same hairstyle component can be emitted in
    // a disabled/empty state while its mesh replaces another style. The old component-only check
    // accepted that state, cached it, and made Vicki/Bailey/custom models appear bald even though
    // the requested component hash was present in the produced look.
    let requested_hair: Pieces = requested_appearance
        .iter()
        .copied()
        .filter(|(component, _)| is_guest_hair_style(*component))
        .fold(Pieces::new(), |mut unique, piece| {
            if !unique.contains(&piece) {
                unique.push(piece);
            }
            unique
        });
    requested_hair.iter().all(|piece| produced.contains(piece))
}

/// Cached live models may legitimately carry a player-chosen hairstyle instead of their native
/// one. Require hair presence, not the exact model hairstyle, so a hairstyle change stays valid
/// while a hairless/bald cache is discarded.
fn composition_preserves_hair_presence(
    produced: &[(u32, u32)],
    requested_appearance: &[(u32, u32)],
) -> bool {
    let requested_hair: Pieces = requested_appearance
        .iter()
        .copied()
        .filter(|(component, _)| is_guest_hair_style(*component))
        .collect();
    if requested_hair.is_empty() {
        return true;
    }
    if produced.iter().any(|piece| requested_hair.contains(piece)) {
        return true;
    }
    // A player may choose a different hairstyle component, which remains valid. A different state
    // of the same component is not sufficient: that is how a hairstyle was emitted in its
    // disabled/empty state and appeared bald.
    let requested_components: Vec<u32> = requested_hair
        .iter()
        .map(|(component, _)| *component)
        .collect();
    produced.iter().any(|(component, _)| {
        is_guest_hair_style(*component) && !requested_components.contains(component)
    })
}

fn has_hair_style(pieces: &[(u32, u32)]) -> bool {
    pieces
        .iter()
        .any(|(component, _)| is_guest_hair_style(*component))
}

/// A clothing-only live record can retain the selected model's complete head/body identity while
/// omitting every hairstyle. Do not freeze that transient state as the appearance baseline when
/// the selected model's own source look still has hair. A genuinely bald model has no source hair
/// and an intentionally hairless player state contributes no hair either, so both remain intact.
fn restore_missing_native_hair(appearance: &mut Pieces, native_appearance: &[(u32, u32)]) {
    if has_hair_style(appearance) || !has_hair_style(native_appearance) {
        return;
    }
    for piece in native_appearance
        .iter()
        .copied()
        .filter(|(component, _)| is_guest_hair_style(*component))
    {
        if !appearance.contains(&piece) {
            appearance.push(piece);
        }
    }
}

/// If an original Lucia outfit's hairstyle cannot be composed yet, restore the selected model's
/// retained hair instead of removing every hairstyle and leaving a bald ped. Make-up, brows,
/// lashes, accessories and garments from the requested outfit are still applied.
fn original_outfit_fallback_appearance(
    retained_current_appearance: &[(u32, u32)],
    model_baseline: &[(u32, u32)],
    requested_appearance: &[(u32, u32)],
) -> Pieces {
    let mut retained = retained_current_appearance.to_vec();
    let native_hair: Pieces = model_baseline
        .iter()
        .copied()
        .filter(|(component, _)| is_guest_hair_style(*component))
        .collect();
    if !native_hair.is_empty() {
        retained.retain(|(component, _)| !is_guest_hair_style(*component));
        for piece in native_hair {
            if !retained.contains(&piece) {
                retained.push(piece);
            }
        }
    }
    let requested_without_hair: Pieces = requested_appearance
        .iter()
        .copied()
        .filter(|(component, _)| !is_guest_hair_style(*component))
        .collect();
    merge_lucia_clothes_appearance(&retained, &requested_without_hair)
}

/// Decide which side of the model/player clothing pair the next button press should show.
/// `apply_model = true` means switch from the player's clothes to the model's native clothes;
/// `false` means switch back to the captured player outfit.
fn plan_outfit_toggle(
    model_id: &str,
    current: &settings::SavedOutfit,
    native: &settings::SavedOutfit,
    existing: Option<&OutfitToggleState>,
    fallback_player: Option<&settings::SavedOutfit>,
) -> Result<(OutfitToggleState, bool), String> {
    if native.pieces.is_empty() {
        return Err("当前模型没有可切换的原生衣服".into());
    }
    if current.pieces.is_empty() {
        return Err("当前没有可捕获的玩家衣服".into());
    }

    let current_is_native = same_clothing_set(&current.pieces, &native.pieces);
    if let Some(existing) = existing.filter(|state| state.model_id == model_id) {
        let same_pair = same_clothing_set(
            &existing.model_outfit.pieces,
            &existing.player_outfit.pieces,
        );
        if current_is_native {
            if same_pair {
                return Err("模型自带衣服和玩家衣服相同，没有可切换的另一套".into());
            }
            return Ok((
                OutfitToggleState {
                    model_id: model_id.to_string(),
                    model_outfit: native.clone(),
                    player_outfit: existing.player_outfit.clone(),
                    showing_model: false,
                },
                false,
            ));
        }
        if same_clothing_set(&current.pieces, &existing.player_outfit.pieces) {
            return Ok((
                OutfitToggleState {
                    model_id: model_id.to_string(),
                    model_outfit: native.clone(),
                    player_outfit: existing.player_outfit.clone(),
                    showing_model: true,
                },
                true,
            ));
        }
        // The player chose another outfit outside the toggle. Treat that new visible outfit as
        // the player's side and switch it to the model's native clothes on this press.
        return Ok((
            OutfitToggleState {
                model_id: model_id.to_string(),
                model_outfit: native.clone(),
                player_outfit: current.clone(),
                showing_model: true,
            },
            true,
        ));
    }

    if !current_is_native {
        return Ok((
            OutfitToggleState {
                model_id: model_id.to_string(),
                model_outfit: native.clone(),
                player_outfit: current.clone(),
                showing_model: true,
            },
            true,
        ));
    }
    if let Some(player) = fallback_player
        .filter(|player| !player.pieces.is_empty())
        .filter(|player| !same_clothing_set(&player.pieces, &native.pieces))
    {
        return Ok((
            OutfitToggleState {
                model_id: model_id.to_string(),
                model_outfit: native.clone(),
                player_outfit: player.clone(),
                showing_model: false,
            },
            false,
        ));
    }
    Err("当前已经是模型自带衣服；请先换上一套玩家衣服，再使用“切换衣服”".into())
}

fn plan_panel_outfit_toggle(
    model_id: &str,
    visible: &settings::SavedOutfit,
    native: &settings::SavedOutfit,
    original: Option<&settings::SavedOutfit>,
    panel_outfit_visible: bool,
) -> Result<(OutfitToggleState, bool), String> {
    if panel_outfit_visible {
        let original = original.ok_or("尚未记录原版穿搭；请先从游戏衣柜穿上一套原版衣服")?;
        if !same_clothing_set(&visible.pieces, &original.pieces) {
            return Ok((
                OutfitToggleState {
                    model_id: model_id.into(),
                    model_outfit: native.clone(),
                    player_outfit: original.clone(),
                    showing_model: false,
                },
                false,
            ));
        }
    }
    plan_outfit_toggle(model_id, visible, native, None, original)
}

fn cached_composition_matches(
    produced: &[(u32, u32)],
    required_identity: &[(u32, u32)],
    saved_clothing: &[(u32, u32)],
    current_appearance: &[(u32, u32)],
    selected_model: &str,
) -> bool {
    composition_has_identity(produced, required_identity)
        && same_clothing_set(
            &clothing_part(produced, ClothingPart::Whole),
            saved_clothing,
        )
        && same_clothing_set(
            &player_appearance_baseline(produced, selected_model),
            current_appearance,
        )
}

/// Physical layers every complete selectable model must retain while its clothes are changed.
/// The generic composer can return a non-zero look containing only hair, garments and teeth while
/// the selected model archive is still streaming. Such a look is syntactically valid but has no
/// usable face or body, so it must never be cached or installed as an outfit.
fn selected_model_identity_complete(pieces: &[(u32, u32)], selected_model: &str) -> bool {
    let has_component = |component| pieces.iter().any(|(current, _)| *current == component);
    let all_components = |required: &[u32]| required.iter().copied().all(has_component);
    // A look can carry every required destination component and still contain a stale source
    // head or body mesh from the previous model. Requiring the destination set alone accepted
    // those mixed records, which then showed the wrong face or anatomy after a model switch.
    if pieces
        .iter()
        .any(|(component, _)| belongs_to_another_complete_model(selected_model, *component))
    {
        return false;
    }
    match selected_model {
        "mandy" => all_components(&[
            0xda41_b1ae, // head
            0x9342_c964, // eyes
            0x9a20_772d, // teeth
            0x806b_7d17, // upper body
            0x2d33_8191, // lower body
            SHARED_BODY_SKIN_LAYER,
        ]),
        "vicki" => all_components(&[
            0x0e90_6361,
            0x322b_75c7,
            0x9a20_772d,
            0xd8e9_5667,
            0xe76e_e9cc,
            SHARED_BODY_SKIN_LAYER,
        ]),
        "bailey" => all_components(&[
            0x098b_b855,
            0x2638_f118,
            0x3ece_9d7b,
            0x9a20_772d,
            0xcd13_a1a6,
            SHARED_BODY_SKIN_LAYER,
        ]),
        // Lucia's native look does not use Mandy's `806b7d17`/`2d338191` upper/lower body
        // drawables. Those two hashes belong to the session-start Mandy build and made every
        // first return to Lucia look incomplete, so original clothes were rejected until another
        // model switch reset the record. Validate Lucia with the body layers that her own decoded
        // native look actually contains: the shared skin, teeth, head/body marker, and enough
        // distinct `LUCIA_BODY` meshes to reject a hair-and-clothes-only fragment.
        "lucia" => {
            all_components(&[0x9b09_8d4e, 0x9a20_772d, SHARED_BODY_SKIN_LAYER])
                && LUCIA_BODY
                    .iter()
                    .filter(|component| has_component(**component))
                    .count()
                    >= 4
        }
        _ => photos::by_id(selected_model)
            .is_some_and(|row| !row.body.is_empty() && row.body.iter().copied().all(has_component)),
    }
}

/// A cached/generated composition is reusable only when it keeps every required physical layer
/// and covers every classified garment explicitly requested by the current operation.
fn composition_is_complete(
    produced: &[(u32, u32)],
    required_identity: &[(u32, u32)],
    required_clothing: &[(u32, u32)],
) -> bool {
    composition_has_identity(produced, required_identity)
        && missing_guest_coverage(required_clothing, produced).is_complete()
        && required_outerwear_is_present(required_clothing, produced)
}

/// Region coverage alone treats a visible jacket and a shirt as one interchangeable "upper"
/// layer. The composer can therefore omit the jacket while a shirt still makes the broad check
/// pass. Outerwear is visually distinct, so an explicitly requested outer layer must be present.
fn required_outerwear_is_present(
    required_clothing: &[(u32, u32)],
    produced: &[(u32, u32)],
) -> bool {
    required_clothing
        .iter()
        .filter(|(component, _)| clothing::slot(*component) == Some(clothing::Slot::Outer))
        .all(|piece| produced.contains(piece))
}

/// Mandy's ordinary identity layers leave the chest detail off when they are composed as a
/// clothing-free look. `4ddc4266` is the shared female bare-skin colour layer (it also carries
/// Vicki's lip colour). `768f20fb:44e21c90` is the actual `bodynipplesgen_fr1_*` geometry used
/// by the game's Delights/Joh/NINE1NINE dancers. The old `560bfb65` value was the category hash,
/// not the state hash, so the composer silently left the chest detail out. Replace an existing
/// pair rather than merely checking the component, otherwise Mandy's stale state survives.
const MANDY_BARE_DETAILS: [(u32, u32); 2] =
    [(0x4ddc_4266, 0x44e2_1c90), (0x768f_20fb, 0x44e2_1c90)];

// Complete female anatomy used by the game's dancer and nudist looks. The older Naked action only
// removed garments from the current appearance, which failed when no classified garment remained
// and left the body without the dancer-style upper/lower anatomy.
include!("naked_anatomy.inc");
const NAKED_PLAIN_VARIANT: u32 = 0x44e2_1c90;
const NAKED_MORE_CLOTHING: [u32; 3] = [0x016a_3a89, 0xd4e2_c10d, 0x0800_6a1c];
const NAKED_COMPOSITION_VERSION: u64 = 0x4e41_4b45_4456_3031; // "NAKEDV01"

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

/// Head/eyes/torso/limbs that identify one complete model rather than a shared body helper.
/// Teeth and the body-skin material are deliberately excluded: those hashes are reused by several
/// complete female models and therefore must survive when another model's clothing is composed.
const MANDY_MODEL_BODY: [u32; 4] = [0xda41_b1ae, 0x9342_c964, 0x806b_7d17, 0x2d33_8191];
const VICKI_MODEL_BODY: [u32; 4] = [0x0e90_6361, 0x322b_75c7, 0xd8e9_5667, 0xe76e_e9cc];
const BAILEY_MODEL_BODY: [u32; 4] = [0x098b_b855, 0x2638_f118, 0x3ece_9d7b, 0xcd13_a1a6];
/// Mandy and Lucia share these two lower-level body meshes. They must not be treated as a stale
/// Mandy identity when Lucia is selected, or every complete Lucia wardrobe record is rejected and
/// stripped down to a headless/bodyless look.
const SHARED_MANDY_LUCIA_BODY: [u32; 2] = [0x806b_7d17, 0x2d33_8191];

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
// The catalogue includes native barber/salon cuts absent from Z-ROX's appearance subset and
// from the guest-outfit captures. Recognising all of them is required for a kind-1 salon choice
// to replace the active hairstyle instead of being appended as an unknown clothing layer.
include!("catalog_hair.inc");
// Adult-NPC hairstyles captured from the game's equipped hair slot. Custom model slots can
// contain these hashes, which are absent from the shop and guest-outfit catalogues.
include!("npc_hair.inc");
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
        || zrox::is_nails(component)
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

/// A selected complete model may keep generic Z-ROX body helpers, but it must never inherit the
/// head or torso/limb meshes explicitly decoded for another complete model. Without this pass,
/// Vicki, Bailey and recorded custom models could satisfy their own body check while still
/// carrying Mandy/Lucia/Bailey geometry from an older composition.
fn belongs_to_another_complete_model(selected_model: &str, component: u32) -> bool {
    if component == 0x9a20_772d || component == SHARED_BODY_SKIN_LAYER {
        return false;
    }
    if selected_model == "lucia" && SHARED_MANDY_LUCIA_BODY.contains(&component) {
        return false;
    }
    if selected_model_body_profile(selected_model).contains(&component) {
        return false;
    }
    [
        ("mandy", &MANDY_MODEL_BODY[..]),
        ("vicki", &VICKI_MODEL_BODY[..]),
        ("bailey", &BAILEY_MODEL_BODY[..]),
        ("lucia", &LUCIA_BODY[..]),
    ]
    .iter()
    .any(|(id, body)| *id != selected_model && body.contains(&component))
}

fn selected_model_body_profile(selected_model: &str) -> &'static [u32] {
    match selected_model {
        "mandy" => &MANDY_MODEL_BODY,
        "vicki" => &VICKI_MODEL_BODY,
        "bailey" => &BAILEY_MODEL_BODY,
        "lucia" => &LUCIA_BODY,
        _ => photos::by_id(selected_model).map_or(&[], |row| row.body.as_slice()),
    }
}

fn normalize_selected_body(body: &mut Pieces, selected_model: &str) {
    if selected_model == "mandy" {
        normalize_mandy_body(body);
    }
    body.retain(|(component, _)| !belongs_to_another_complete_model(selected_model, *component));
}

fn is_observed_barber_hair(component: u32) -> bool {
    OBSERVED_BARBER_HAIR_STYLES
        .binary_search(&component)
        .is_ok()
}

fn is_guest_hair(component: u32) -> bool {
    GUEST_HAIR.binary_search(&component).is_ok()
        || is_observed_barber_hair(component)
        || CATALOG_HAIR_STYLES.binary_search(&component).is_ok()
        || NPC_HAIR_STYLES.binary_search(&component).is_ok()
        || zrox::is_hair_style(component)
        || zrox::is_hair_color(component)
        || is_guest_hair_accessory(component)
}

fn is_guest_hair_style(component: u32) -> bool {
    GUEST_HAIR_STYLES.binary_search(&component).is_ok()
        || is_observed_barber_hair(component)
        || CATALOG_HAIR_STYLES.binary_search(&component).is_ok()
        || NPC_HAIR_STYLES.binary_search(&component).is_ok()
        || zrox::is_hair_style(component)
}

fn is_guest_hair_color(component: u32) -> bool {
    zrox::is_hair_color(component)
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
    if is_model_headwear(component) {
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

/// Whether the hash has an explicit native component class in the data we currently trust.
/// Unknown native wardrobe hashes are still preserved by the clothing fallback, but must not be
/// silently promoted to hair, cosmetics, or accessories without decoded/runtime evidence.
fn has_static_native_component_class(component: u32) -> bool {
    is_known_model_body(component)
        || zrox::is_body_identity(component)
        || is_portable_original_outfit_appearance(component)
        || is_guest_garment(component)
}

/// Report only changed native record pairs that no current classification source recognizes.
/// This is diagnostic-only: unknown original wardrobe layers continue through the existing
/// fallback so valid game clothes are not dropped merely because the static catalog is incomplete.
fn unclassified_native_record_delta(
    previous: &[(u32, u32)],
    current: &[(u32, u32)],
    selected_id: &str,
    model_presentation: &[(u32, u32)],
) -> Pieces {
    let previous = normalized_raw_record(previous, selected_id, model_presentation);
    let current = normalized_raw_record(current, selected_id, model_presentation);
    let mut delta: Pieces = current
        .iter()
        .chain(previous.iter())
        .filter(|piece| {
            let changed = previous.contains(piece) != current.contains(piece);
            changed && !has_static_native_component_class(piece.0)
        })
        .copied()
        .collect();
    delta.sort_unstable();
    delta.dedup();
    delta
}

fn is_guest_headwear(component: u32) -> bool {
    head_accessory_slot(component).is_some()
}

fn is_source_beauty(component: u32) -> bool {
    is_guest_hair(component) || zrox::is_makeup(component)
}

/// Only positively identified salon and head-accessory slots. Leave unclassified pieces and
/// gameplay equipment on their existing paths.
fn is_shop_cosmetic(component: u32) -> bool {
    !is_lucia_body_identity(component)
        && !is_known_model_body(component)
        && (is_source_beauty(component)
            || zrox::is_nails(component)
            || zrox::is_tattoo(component)
            || head_accessory_slot(component).is_some())
}

/// A new hairstyle can share supporting meshes with the old one. Include the whole hairstyle
/// when switching styles, even if the raw diff omitted the unchanged supporting pieces.
fn include_hair_companions(added: &mut Pieces, before: &[(u32, u32)], after: &[(u32, u32)]) {
    if !added.iter().any(|&(component, _)| {
        is_guest_hair_style(component) && !before.iter().any(|piece| piece.0 == component)
    }) {
        return;
    }
    for &piece in after {
        if is_guest_hair_style(piece.0) && !added.contains(&piece) {
            added.push(piece);
        }
    }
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
    normalize_selected_body(&mut body, character);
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
/// glasses and similar wearable accessories stay in the free appearance layer.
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
        } else if head_accessory_slot(component).is_some() {
            appearance.push((component, wardrobe));
        } else if clothing::slot(component).is_some() || zrox::is_clothing(component) {
            clothing.push((component, wardrobe));
        } else {
            appearance.push((component, wardrobe));
        }
    }
    normalize_selected_body(&mut body, character);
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
    let replaces_hair_color = source_beauty
        .iter()
        .any(|(component, _)| is_guest_hair_color(*component));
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
            && !(replaces_hair_color && is_guest_hair_color(*component))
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

/// The legacy model path rebuilds the selected model from its native look. When an explicit live
/// model transaction is already queued, running both paths in the same tick races its pending
/// outfit commit and can publish the previous model instead. A live request stays authoritative
/// until its commit succeeds or its bounded retry sequence ends.
fn legacy_model_path_allowed(live_model_requested: bool) -> bool {
    !live_model_requested
}

/// The settings watcher must not launch the same live-model switch a second time while the
/// panel-started transaction already owns its target and retry. Re-applying here cancelled the
/// first pending commit roughly one second later and made every switch wait through another load.
fn settings_watcher_starts_live_model(current: bool, target_owned: bool) -> bool {
    !current && !target_owned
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

fn look_identity(look: usize) -> Option<[u8; 16]> {
    let mut bytes = [0u8; 16];
    mem::bytes(look, &mut bytes).then_some(bytes)
}

fn filed_from_look_identity(bytes: &[u8; 16]) -> u32 {
    u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]])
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

fn remaining_attempt_progress(left: u16, total: u16, first: u8, last: u8) -> u8 {
    if total == 0 || last <= first {
        return last;
    }
    let spent = total.saturating_sub(left.min(total));
    first + ((u32::from(spent) * u32::from(last - first)) / u32::from(total)) as u8
}

fn live_model_retry_progress(attempt: usize) -> u8 {
    34u8.saturating_add((attempt.min(24) as u8).saturating_mul(2))
        .min(82)
}

fn fixed_model_selection_is_already_visible(
    current_custom: Option<usize>,
    current_id: &str,
    requested_id: &str,
    live_matches: bool,
    composition_ready: bool,
) -> bool {
    current_custom.is_none() && current_id == requested_id && live_matches && composition_ready
}

/// A fixed mod-side preset yields only after the game asks for a genuinely different kind-3
/// wardrobe/shop outfit. The first startup/save record is still captured, and repeated echoes of
/// that record stay behind the preset; a new single-item purchase must not make the old preset
/// fight the player's new clothes.
fn fixed_preset_should_yield(user_look: usize, asked: u64, composed: bool, fixed: usize) -> bool {
    composed && fixed != 0 && user_look != 0 && !same_look_bytes(user_look, asked)
}

/// Delayed wardrobe echoes belong to the state before a panel click. Only a newly observed Wear
/// edge is allowed to supersede the panel preset and its selected hairstyle/make-up.
fn panel_preset_accepts_native_outfit(
    explicit_confirmation: bool,
    user_look: usize,
    asked: u64,
    composed: bool,
    fixed: usize,
) -> bool {
    explicit_confirmation && fixed_preset_should_yield(user_look, asked, composed, fixed)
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
    if let Some(added_category) = head_accessory_slot(component) {
        appearance.retain(|(current, _)| head_accessory_slot(*current) != Some(added_category));
        appearance.push(added);
        return true;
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
    } else if is_guest_hair_color(component) {
        appearance.retain(|(current, _)| !is_guest_hair_color(*current));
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
    let previous_order: Pieces = previous
        .order
        .iter()
        .copied()
        .filter(|piece| !is_native_outfit_base_layer(piece.0))
        .collect();
    let current_order: Pieces = current
        .order
        .iter()
        .copied()
        .filter(|piece| !is_native_outfit_base_layer(piece.0))
        .collect();
    let added: Pieces = current_order
        .iter()
        .filter(|piece| !previous_order.contains(piece))
        .copied()
        .collect();
    let removed: Pieces = previous_order
        .iter()
        .filter(|piece| !current_order.contains(piece))
        .copied()
        .collect();
    if added.is_empty() && removed.is_empty() {
        return Some(OutfitDelta::Same);
    }
    let shared = previous_order
        .iter()
        .filter(|piece| current_order.contains(piece))
        .count();
    let longest = previous_order.len().max(current_order.len());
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
        &previous_order[previous_order.len().saturating_sub(SHOP_DELTA_TAIL_WINDOW)..];
    let current_tail = &current_order[current_order.len().saturating_sub(SHOP_DELTA_TAIL_WINDOW)..];
    let removed_tail = previous_tail
        .iter()
        .filter(|piece| !current_order.contains(piece))
        .count();
    let tail_added: Pieces = current_tail
        .iter()
        .filter(|piece| !previous_order.contains(piece))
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
        force_clothing_added: false,
        preserve_visible_appearance: false,
        appearance_added: Vec::new(),
        appearance_removed: Vec::new(),
    }))
}

/// Split a native request into the two independently replaceable groups. Model body/presentation
/// layers are removed first so an old Mandy/Vicki outfit cannot be mistaken for a user edit to the
/// currently selected model.
fn raw_wardrobe_layers(
    pieces: &[(u32, u32)],
    model_presentation: &[(u32, u32)],
) -> RawWardrobeLayers {
    let requested_appearance = split_requested_appearance_for_character(pieces, "lucia");
    let appearance = requested_appearance
        .iter()
        .copied()
        .filter(|piece| {
            !model_presentation.contains(piece) && !is_native_outfit_base_layer(piece.0)
        })
        .collect();
    // `original_outfit_layers` has already removed the selected model's body/presentation,
    // Lucia's body identity and every layer classified as portable appearance. Everything left
    // is the wardrobe's actual contribution. Do not filter that result through
    // `is_guest_garment`: the static clothing tables do not contain every original wardrobe item
    // (notably boots and some jackets). Dropping those unknown hashes collapsed different native
    // previews to the same tiny layer set, so a real Apply looked identical to a stale wardrobe
    // entry and was ignored as a base reset.
    let mut clothing = original_outfit_layers(pieces, model_presentation, &requested_appearance);
    clothing.retain(|piece| !is_native_outfit_base_layer(piece.0));
    RawWardrobeLayers {
        clothing,
        appearance,
    }
}

fn raw_layers_subset(left: &RawWardrobeLayers, right: &RawWardrobeLayers) -> bool {
    left.clothing
        .iter()
        .all(|piece| right.clothing.contains(piece))
        && left
            .appearance
            .iter()
            .all(|piece| right.appearance.contains(piece))
}

/// Leaving the native wardrobe can submit the old menu base again after the player's chosen
/// garment was already applied. When that late record is almost identical to the base captured on
/// entry, but the previously applied record was not, treat it as an exit echo instead of replacing
/// the player's selection with the whole stale wardrobe outfit.
fn wardrobe_entry_echo(
    entry: &RawWardrobeLayers,
    previous: &RawWardrobeLayers,
    first: Option<&RawWardrobeLayers>,
    current: &RawWardrobeLayers,
) -> bool {
    if entry == previous {
        return false;
    }
    if current == entry {
        // If the burst began from a changed subset, the return to the entry base is the completed
        // native request and still needs its first-stage delta. Only a standalone base echo keeps.
        return first.is_none_or(|first| first == entry);
    }
    // A strict subset of the entry base is not an exit echo: it is the visible result of taking
    // an item off. Treating it as the stale wardrobe base made removals impossible because the
    // decision returned `Keep` before the complete-record/subset handling below could run.
    if raw_layers_subset(current, entry) {
        return false;
    }
    // A replacement is also a user edit. The exit echo can reuse the entry base, but it cannot
    // introduce a garment/accessory hash that was absent when the wardrobe opened.
    let introduces_new_layer = current
        .clothing
        .iter()
        .any(|piece| !entry.clothing.contains(piece))
        || current
            .appearance
            .iter()
            .any(|piece| !entry.appearance.contains(piece));
    if introduces_new_layer {
        return false;
    }
    let total = entry.clothing.len() + entry.appearance.len();
    if total == 0 {
        return false;
    }
    let common = entry
        .clothing
        .iter()
        .filter(|piece| current.clothing.contains(piece))
        .count()
        + entry
            .appearance
            .iter()
            .filter(|piece| current.appearance.contains(piece))
            .count();
    let previous_common = entry
        .clothing
        .iter()
        .filter(|piece| previous.clothing.contains(piece))
        .count()
        + entry
            .appearance
            .iter()
            .filter(|piece| previous.appearance.contains(piece))
            .count();
    common * 4 >= total * 3 && previous_common * 4 < total * 3
}

/// Category navigation can emit a complete native look before the player chooses it. The native
/// wardrobe's dedicated Wear action is a separate frontend input; require that rising edge before
/// treating a settled candidate as a real outfit change.
fn wardrobe_confirm_matches(
    first_seen: std::time::Instant,
    confirm_at: std::time::Instant,
) -> bool {
    wardrobe_confirm_matches_with_lead(first_seen, confirm_at, WARDROBE_CONFIRM_LEAD)
}

fn wardrobe_confirm_matches_with_lead(
    first_seen: std::time::Instant,
    confirm_at: std::time::Instant,
    lead: std::time::Duration,
) -> bool {
    if confirm_at >= first_seen {
        confirm_at.saturating_duration_since(first_seen) <= WARDROBE_PREVIEW_TTL
    } else {
        // An actual Apply click can be sampled a few frames before its record reaches the hook,
        // but an older click must never confirm a newly selected preview seconds later.
        first_seen.saturating_duration_since(confirm_at) <= lead.min(WARDROBE_CONFIRM_ECHO_GRACE)
    }
}

/// A wardrobe burst can end with a partial navigation record after it has already emitted the
/// complete selected outfit. Never let that smaller subset replace the richer record from the
/// same physical Apply. A later confirmation starts a new candidate and may intentionally remove
/// a garment, so the subset rule is only applied inside one confirmed burst.
fn wardrobe_pieces_are_strict_subset(candidate: &[(u32, u32)], previous: &[(u32, u32)]) -> bool {
    candidate.len() < previous.len() && candidate.iter().all(|piece| previous.contains(piece))
}

/// One connected garment can describe a complete outfit. Multiple separated garments describe a
/// complete saved outfit as well.
fn wardrobe_layers_hold_complete_outfit(layers: &RawWardrobeLayers) -> bool {
    layers.clothing.len() >= 2
        || layers
            .clothing
            .iter()
            .any(|piece| clothing::slot(piece.0) == Some(clothing::Slot::Full))
}

/// Selecting a card only previews it. A complete outfit payload is not itself consent to wear it;
/// every native wardrobe, shop and salon change requires the explicit Wear/Apply edge.
fn wardrobe_record_may_commit(wear_button: bool, _complete_multi_garment_outfit: bool) -> bool {
    wear_button
}

/// A preview that has not received Apply is not discarded after the native burst settles. It stays
/// eligible until the player confirms it, replaces it with another preview, or its idle lifetime
/// expires.
fn wardrobe_unconfirmed_preview_waits(confirmed: bool, idle: std::time::Duration) -> bool {
    !confirmed && idle < WARDROBE_PREVIEW_TTL
}

fn outfit_patch_is_satisfied(patch: &OutfitPatch, visible: &[(u32, u32)]) -> bool {
    patch.added.iter().all(|piece| visible.contains(piece))
        && patch.removed.iter().all(|piece| !visible.contains(piece))
        && patch
            .appearance_added
            .iter()
            .all(|piece| visible.contains(piece))
        && patch
            .appearance_removed
            .iter()
            .all(|piece| !visible.contains(piece))
}

fn transient_patch_may_persist_user_state(transient_store_preview: bool) -> bool {
    !transient_store_preview
}

fn patch_retry_owner_matches(expected: Option<&Pieces>, current: Option<&Pieces>) -> bool {
    match (expected, current) {
        (Some(expected), Some(current)) => same_clothing_set(expected, current),
        // No authoritative owner existed when the retry was queued. It may wait, but the first
        // outfit that appears later cannot be assumed to be the same transaction.
        (None, None) => true,
        _ => false,
    }
}

fn normalized_raw_record(
    pieces: &[(u32, u32)],
    selected_id: &str,
    model_presentation: &[(u32, u32)],
) -> Pieces {
    let mut normalized = Pieces::new();
    for &piece in pieces {
        if is_selected_body_identity(selected_id, piece.0)
            || is_known_model_body(piece.0)
            || zrox::is_body_identity(piece.0)
            || model_presentation.contains(&piece)
            || is_native_outfit_base_layer(piece.0)
            || normalized.contains(&piece)
        {
            continue;
        }
        normalized.push(piece);
    }
    normalized
}

/// A single wardrobe item is reported as one added layer, or as one removed and one added layer
/// when it replaces the currently equipped item in the same slot. Such requests are allowed the
/// longer confirmation lead because accessory records are visibly delayed. A complete outfit
/// changes several garment layers at once and must not inherit that wider window.
fn wardrobe_record_is_small_item_change(
    previous: &[(u32, u32)],
    current: &[(u32, u32)],
    selected_id: &str,
    model_presentation: &[(u32, u32)],
) -> bool {
    let previous = normalized_raw_record(previous, selected_id, model_presentation);
    let current = normalized_raw_record(current, selected_id, model_presentation);
    let added: Pieces = current
        .iter()
        .filter(|piece| !previous.contains(piece))
        .copied()
        .collect();
    let removed: Pieces = previous
        .iter()
        .filter(|piece| !current.contains(piece))
        .copied()
        .collect();
    // A helmet adds one component and switches the current hair component's state, producing
    // three state pairs but only two logical components. Count components rather than pairs so
    // this single-item accessory edit keeps the longer confirmation window.
    let mut changed_components: Vec<u32> = added
        .iter()
        .chain(removed.iter())
        .map(|(component, _)| *component)
        .collect();
    changed_components.sort_unstable();
    changed_components.dedup();
    (1..=2).contains(&changed_components.len())
}

/// Compare complete native records before their filtered layer projections. The static tables do
/// not know every original garment, so two visibly different wardrobe records can collapse to the
/// same `RawWardrobeLayers` set. Complete records still identify that the player changed something;
/// body/presentation hashes are removed, appearance remains independently replaceable, and every
/// other changed layer is handled as an exact garment edit. More than two garment changes describe
/// a complete saved outfit and are rejected here so the full-outfit path owns that transaction.
fn raw_complete_record_decision(
    previous: &[(u32, u32)],
    current: &[(u32, u32)],
    selected_id: &str,
    model_presentation: &[(u32, u32)],
) -> Option<WardrobeRawDecision> {
    let previous = normalized_raw_record(previous, selected_id, model_presentation);
    let current = normalized_raw_record(current, selected_id, model_presentation);
    let added: Pieces = current
        .iter()
        .filter(|piece| !previous.contains(piece))
        .copied()
        .collect();
    let removed: Pieces = previous
        .iter()
        .filter(|piece| !current.contains(piece))
        .copied()
        .collect();
    if added.is_empty() && removed.is_empty() {
        return None;
    }

    let mut clothing_added = Pieces::new();
    let mut clothing_removed = Pieces::new();
    let mut appearance_added = Pieces::new();
    let mut appearance_removed = Pieces::new();
    for piece in added {
        if is_portable_original_outfit_appearance(piece.0) {
            appearance_added.push(piece);
        } else {
            clothing_added.push(piece);
        }
    }
    for piece in removed {
        if is_portable_original_outfit_appearance(piece.0) {
            appearance_removed.push(piece);
        } else {
            clothing_removed.push(piece);
        }
    }
    include_hair_companions(&mut appearance_added, &previous, &current);
    if clothing_added.len() + clothing_removed.len() > 2 {
        return Some(WardrobeRawDecision::Full);
    }
    if clothing_added.is_empty()
        && clothing_removed.is_empty()
        && appearance_added.is_empty()
        && appearance_removed.is_empty()
    {
        return None;
    }
    Some(WardrobeRawDecision::Patch(OutfitPatch {
        added: clothing_added.clone(),
        removed: clothing_removed,
        replace_tail: 0,
        tail_added: clothing_added,
        force_clothing_added: true,
        preserve_visible_appearance: true,
        appearance_added,
        appearance_removed,
    }))
}

/// Project only the item changed by the native wardrobe. A one-slot change swaps at most one
/// removed and one added garment (two mutable layers total). Larger garment differences are
/// complete saved outfits and must replace the visible set instead of being merged into it.
fn wardrobe_layers_patch(
    previous: &RawWardrobeLayers,
    current: &RawWardrobeLayers,
) -> Option<OutfitPatch> {
    let garment_delta = outfit_delta(
        &MutableOutfitSnapshot {
            order: previous.clothing.clone(),
            store_preview: false,
        },
        &MutableOutfitSnapshot {
            order: current.clothing.clone(),
            store_preview: false,
        },
    )?;
    let (added, removed) = match garment_delta {
        OutfitDelta::Same => (Vec::new(), Vec::new()),
        OutfitDelta::Apply(patch) => {
            if patch.added.len() + patch.removed.len() > 2 {
                return None;
            }
            (patch.added, patch.removed)
        }
    };
    let mut appearance_added: Pieces = current
        .appearance
        .iter()
        .filter(|piece| !previous.appearance.contains(piece))
        .copied()
        .collect();
    include_hair_companions(
        &mut appearance_added,
        &previous.appearance,
        &current.appearance,
    );
    let appearance_removed: Pieces = previous
        .appearance
        .iter()
        .filter(|piece| !current.appearance.contains(piece))
        .copied()
        .collect();
    if added.is_empty()
        && removed.is_empty()
        && appearance_added.is_empty()
        && appearance_removed.is_empty()
    {
        return None;
    }
    Some(OutfitPatch {
        added,
        removed,
        // Wardrobe requests carry exact component hashes. Tail displacement is for hidden shop
        // bases and would guess at positions in an unrelated visible outfit.
        replace_tail: 0,
        tail_added: Vec::new(),
        force_clothing_added: false,
        preserve_visible_appearance: true,
        appearance_added,
        appearance_removed,
    })
}

fn wardrobe_raw_decision(
    entry: Option<&RawWardrobeLayers>,
    previous: Option<&RawWardrobeLayers>,
    first: Option<&RawWardrobeLayers>,
    current: &RawWardrobeLayers,
    previous_pieces: Option<&[(u32, u32)]>,
    current_pieces: &[(u32, u32)],
    selected_id: &str,
    model_presentation: &[(u32, u32)],
) -> WardrobeRawDecision {
    if let (Some(entry), Some(previous)) = (entry, previous) {
        if wardrobe_entry_echo(entry, previous, first, current) {
            return WardrobeRawDecision::Keep;
        }
    }
    if let Some(previous_pieces) = previous_pieces {
        if let Some(decision) = raw_complete_record_decision(
            previous_pieces,
            current_pieces,
            selected_id,
            model_presentation,
        ) {
            return decision;
        }
    }
    if previous.is_some_and(|previous| previous == current) {
        return WardrobeRawDecision::Keep;
    }
    if let Some(previous) = previous {
        if let Some(patch) = wardrobe_layers_patch(previous, current) {
            return WardrobeRawDecision::Patch(patch);
        }
    }
    // The first post-entry base echo is consumed before this decision runs. A later request that
    // happens to be a subset of the original entry is therefore a real user action: taking off a
    // garment, selecting a shorter outfit, or choosing another item that shares the entry base.
    // Treating every later subset as a stale reset made removals impossible and, when the static
    // tables omitted an item hash, made different Apply clicks look identical and do nothing.
    if let (Some(entry), Some(first)) = (entry, first) {
        if first != current && raw_layers_subset(first, entry) {
            return match wardrobe_layers_patch(first, current) {
                Some(patch) => WardrobeRawDecision::Patch(patch),
                None => WardrobeRawDecision::Full,
            };
        }
    }
    if previous.is_none() {
        if let Some(entry) = entry {
            if entry == current {
                return WardrobeRawDecision::Keep;
            }
            if let Some(patch) = wardrobe_layers_patch(entry, current) {
                return WardrobeRawDecision::Patch(patch);
            }
        }
    }
    WardrobeRawDecision::Full
}

#[cfg(test)]
fn wardrobe_raw_layers_decision(
    entry: Option<&RawWardrobeLayers>,
    previous: Option<&RawWardrobeLayers>,
    first: Option<&RawWardrobeLayers>,
    current: &RawWardrobeLayers,
) -> WardrobeRawDecision {
    wardrobe_raw_decision(entry, previous, first, current, None, &[], "mandy", &[])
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
            // Like Modmee's salon delta, treat an appearance choice as a set of exact changes,
            // not a replacement outfit. Cosmetic tail changes must never displace shoes/clothes.
            (patch.appearance_added, patch.added) = patch
                .added
                .into_iter()
                .partition(|&(component, _)| is_shop_cosmetic(component));
            (patch.appearance_removed, patch.removed) = patch
                .removed
                .into_iter()
                .partition(|&(component, _)| is_shop_cosmetic(component));
            include_hair_companions(&mut patch.appearance_added, &previous.order, &current.order);
            patch.tail_added.retain(|piece| patch.added.contains(piece));
            let removed_tail = previous
                .order
                .iter()
                .rev()
                .filter(|piece| !is_native_outfit_base_layer(piece.0))
                .take(SHOP_DELTA_TAIL_WINDOW)
                .filter(|piece| patch.removed.contains(piece))
                .count();
            patch.replace_tail = patch
                .replace_tail
                .min(removed_tail)
                .min(patch.tail_added.len());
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
    version = merge_hash(version, patch.appearance_added.len() as u64);
    for &(component, wardrobe) in &patch.appearance_added {
        version = merge_hash(version, u64::from(component) << 32 | u64::from(wardrobe));
    }
    version = merge_hash(version, patch.appearance_removed.len() as u64);
    for &(component, wardrobe) in &patch.appearance_removed {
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
            || zrox::is_tattoo(component)
            || head_accessory_slot(component).is_some();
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

#[cfg(test)]
fn merge_outfit_patch_layers(
    appearance: &mut Pieces,
    clothing: &mut Pieces,
    current_pieces: &[(u32, u32)],
    patch: &OutfitPatch,
    replaced_tail: usize,
    preserve_visible_appearance: bool,
) -> bool {
    let mut applied = AppliedOutfitPatch::default();
    apply_outfit_patch_layers(
        appearance,
        clothing,
        current_pieces,
        patch,
        replaced_tail,
        preserve_visible_appearance,
        &mut applied,
    )
}

fn apply_outfit_patch_layers(
    appearance: &mut Pieces,
    clothing: &mut Pieces,
    current_pieces: &[(u32, u32)],
    patch: &OutfitPatch,
    replaced_tail: usize,
    preserve_visible_appearance: bool,
    applied: &mut AppliedOutfitPatch,
) -> bool {
    for &piece in &patch.added {
        if current_pieces.contains(&piece) {
            continue;
        }
        let tail_replacement =
            patch.tail_added.contains(&piece) && (replaced_tail > 0 || patch.force_clothing_added);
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
            if !applied.added.contains(&piece) {
                applied.added.push(piece);
            }
        } else if clothing.contains(&piece) {
            if !applied.added.contains(&piece) {
                applied.added.push(piece);
            }
        } else if appearance.contains(&piece) && !applied.appearance_added.contains(&piece) {
            applied.appearance_added.push(piece);
        }
    }
    let appearance_added = patch
        .appearance_added
        .iter()
        .copied()
        .filter(|piece| !applied.appearance_added.contains(piece))
        .collect::<Vec<_>>();
    applied.appearance_added.extend(appearance_added);
    let appearance_removed = patch
        .appearance_removed
        .iter()
        .copied()
        .filter(|piece| !applied.appearance_removed.contains(piece))
        .collect::<Vec<_>>();
    applied.appearance_removed.extend(appearance_removed);
    let removed = patch
        .removed
        .iter()
        .copied()
        .filter(|piece| !applied.removed.contains(piece))
        .collect::<Vec<_>>();
    applied.removed.extend(removed);
    true
}

/// Apply appearance edits as a set, not one `merge_kind_one_layer` call per layer. A hairstyle or
/// make-up choice usually contains several layers in the same category; applying them one by one
/// made every new layer erase the previous one. Removals are exact so taking off a glasses entry
/// cannot delete a different pair chosen on the visible world outfit.
fn merge_appearance_patch(
    appearance: &mut Pieces,
    added: &[(u32, u32)],
    removed: &[(u32, u32)],
) -> bool {
    let added: Pieces = added.iter().copied().collect();
    let removed: Pieces = removed.iter().copied().collect();
    if added
        .iter()
        .chain(removed.iter())
        .any(|(component, _)| is_lucia_body_identity(*component) || is_known_model_body(*component))
    {
        return false;
    }
    // A colour/helmet variant changes a state on an existing component. Keep the other meshes
    // in that hairstyle; only a new hairstyle component takes over the hair category.
    let replaces_hair = added.iter().any(|(component, _)| {
        is_guest_hair_style(*component) && !appearance.iter().any(|piece| piece.0 == *component)
    });
    let replaces_hair_color = added
        .iter()
        .any(|(component, _)| is_guest_hair_color(*component));
    appearance.retain(|piece| !removed.contains(piece));
    let replaces_brows = added
        .iter()
        .any(|(component, _)| is_guest_brows(*component));
    let replaces_lashes = added
        .iter()
        .any(|(component, _)| is_guest_lashes(*component));
    let replaces_hair_accessories = added
        .iter()
        .any(|(component, _)| is_guest_hair_accessory(*component));
    let replaced_accessories: Vec<HeadAccessorySlot> = added
        .iter()
        .filter_map(|(component, _)| head_accessory_slot(*component))
        .collect();
    appearance.retain(|(component, _)| {
        !(replaces_hair && is_guest_hair_style(*component))
            && !(replaces_hair_color && is_guest_hair_color(*component))
            && !(replaces_brows && is_guest_brows(*component))
            && !(replaces_lashes && is_guest_lashes(*component))
            && !(replaces_hair_accessories && is_guest_hair_accessory(*component))
            && !head_accessory_slot(*component)
                .is_some_and(|slot| replaced_accessories.contains(&slot))
            && !added
                .iter()
                .any(|(added_component, _)| added_component == component)
    });
    for piece in added {
        if !appearance.contains(&piece) {
            appearance.push(piece);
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

/// Remove appearance layers contributed by the previous original outfit or a kind-1 layer.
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
    let current = current_model_appearance.to_vec();
    let requested: Pieces = requested_lucia_appearance
        .iter()
        .copied()
        .filter(|(component, _)| !is_lucia_body_identity(*component))
        .collect();
    if requested.is_empty() {
        return current;
    }
    let replaces_hair = requested
        .iter()
        .any(|(component, _)| is_guest_hair_style(*component));
    let replaces_hair_color = requested
        .iter()
        .any(|(component, _)| is_guest_hair_color(*component));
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

    let mut combined: Pieces = current
        .into_iter()
        .filter(|(component, _)| {
            !(replaces_hair && is_guest_hair_style(*component))
                && !(replaces_hair_color && is_guest_hair_color(*component))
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
    appearance.retain(|piece| !is_known_model_body(piece.0));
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

/// Only original clothing, hair, beauty and accessory components may be mapped onto the selected
/// model. Unknown kind-1 records belong to the game's own runtime state and must pass through
/// untouched.
fn known_kind_one_component(component: u32) -> bool {
    if is_lucia_body_identity(component)
        || is_known_model_body(component)
        || zrox::is_body_identity(component)
    {
        return false;
    }
    is_guest_garment(component)
        || is_guest_hair_style(component)
        || is_guest_hair_color(component)
        || zrox::is_nails(component)
        || is_guest_brows(component)
        || is_guest_lashes(component)
        || is_guest_hair_accessory(component)
        || zrox::is_makeup(component)
        || zrox::is_tattoo(component)
        || head_accessory_slot(component).is_some()
        || zrox::is_wearable(component)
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

fn is_naked_anatomy(component: u32) -> bool {
    component == NAKED_SKIN_COLOUR
        || component == NAKED_PUBIC_HAIR
        || NAKED_UPPER_ANATOMY.binary_search(&component).is_ok()
        || NAKED_LOWER_ANATOMY.binary_search(&component).is_ok()
}

fn is_naked_upper_anatomy(component: u32) -> bool {
    NAKED_UPPER_ANATOMY.binary_search(&component).is_ok()
}

fn is_naked_lower_anatomy(component: u32) -> bool {
    NAKED_LOWER_ANATOMY.binary_search(&component).is_ok()
}

/// Pick the game's upper/lower anatomy layers that belong to the selected model's actual plain
/// body components. The same-skin table is preferred; the measured nearest-tone table fills the
/// body parts that have no exact match. The fixed four models all resolve through their own body
/// meshes, while recorded NPC models resolve through the same 189-entry body table.
fn naked_anatomy_for_base(base: &[(u32, u32)]) -> Pieces {
    let mut upper = None;
    let mut lower = None;

    for &(body_part, _) in base {
        for &(part, layer) in &NAKED_ANATOMY_MATCH {
            if part != body_part {
                continue;
            }
            if upper.is_none() && is_naked_upper_anatomy(layer) {
                upper = Some(layer);
            } else if lower.is_none() && is_naked_lower_anatomy(layer) {
                lower = Some(layer);
            }
        }
    }
    for &(body_part, _) in base {
        if upper.is_some() && lower.is_some() {
            break;
        }
        for &(part, layer) in &NAKED_ANATOMY_NEAREST {
            if part != body_part {
                continue;
            }
            if upper.is_none() && is_naked_upper_anatomy(layer) {
                upper = Some(layer);
            } else if lower.is_none() && is_naked_lower_anatomy(layer) {
                lower = Some(layer);
            }
        }
    }

    // A recorded model can use a body component outside the captured table. Keep the anatomy
    // functional with the game's neutral female pair; the garment merge still uses the selected
    // model's own body and skin colour layer.
    let upper = upper.unwrap_or(0x768f_20fb);
    let lower = lower.unwrap_or(0x2dd2_4e78);
    vec![
        (NAKED_SKIN_COLOUR, NAKED_PLAIN_VARIANT),
        (upper, NAKED_PLAIN_VARIANT),
        (lower, NAKED_PLAIN_VARIANT),
        (NAKED_PUBIC_HAIR, NAKED_PLAIN_VARIANT),
    ]
}

fn naked_anatomy_is_present(actual: &[(u32, u32)], anatomy: &[(u32, u32)]) -> bool {
    anatomy.iter().all(|piece| actual.contains(piece))
}

// Modmee/Z-ROX's verified 1.0.2.1 model-with-outfit request. `STREAMING::REQUEST_MODEL` keeps
// the ped meshes resident but does not, on its own, keep the wardrobe outfit that owns the nude
// anatomy layers. These wrappers retain the exact model+outfit handle for this DLL lifetime.
const GAME_ARCHETYPE_FROM_HASH: usize = 0x000b_f810;
const GAME_MODEL_REQUEST: usize = 0x007a_0f90;
const GAME_MODEL_REQUEST_RELEASE: usize = 0x052d_56f0;
const GAME_PED_OUTFIT_LIST: usize = 0x00fb_4c70;
const GAME_PED_OUTFIT_ID: usize = 0x0075_e940;
const GAME_PED_OUTFIT_LOADED: usize = 0x0032_ac60;
const GAME_ARCHETYPE_FROM_HASH_CODE: [u8; 16] = [
    0x56, 0x57, 0x55, 0x53, 0x48, 0x85, 0xc9, 0x74, 0x4b, 0x44, 0x8b, 0x15, 0xb4, 0x64, 0x61, 0x07,
];
const GAME_MODEL_REQUEST_CODE: [u8; 24] = [
    0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x38,
    0x40, 0x8a, 0xac, 0x24, 0xb0, 0x00, 0x00, 0x00,
];
const GAME_MODEL_REQUEST_RELEASE_CODE: [u8; 16] = [
    0x56, 0x48, 0x83, 0xec, 0x20, 0x0f, 0xb7, 0x01, 0xa9, 0xff, 0x3f, 0x00, 0x00, 0x75, 0x06, 0x48,
];
const GAME_PED_OUTFIT_LIST_CODE: [u8; 20] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x3d, 0xc2, 0x49, 0x8f, 0x06, 0x48, 0x85,
    0xff, 0x0f, 0x94, 0xc0,
];
const GAME_PED_OUTFIT_ID_CODE: [u8; 24] = [
    0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0xb8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xff, 0x44,
    0x89, 0x01, 0x48, 0x89, 0xce, 0x48, 0x89, 0x41,
];
const GAME_PED_OUTFIT_LOADED_CODE: [u8; 24] = [
    0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x38, 0x89, 0xc8, 0xf7, 0xd0, 0xa9, 0xff, 0xff,
    0x3f, 0x00, 0x74, 0x3d, 0x44, 0x89, 0xc6, 0x48,
];
const GAME_MODEL_REQUEST_INDEX_MASK: u16 = 0x3fff;
const GAME_INVALID_MODEL_ID: u32 = 0x003f_ffff;

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct GameOutfitId {
    words: [u32; 4],
}

impl GameOutfitId {
    fn matches_look(self, look: &[u8; 16]) -> bool {
        let mut bytes = [0u8; 12];
        for (index, word) in self.words[..3].iter().enumerate() {
            bytes[index * 4..index * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        bytes == look[..12]
    }
}

#[repr(C, align(16))]
struct GameZero16([u8; 16]);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GameOutfitHoldKind {
    NakedOwner,
    OriginalSource,
}

#[derive(Clone, Copy, Debug)]
struct GameOutfitHold {
    key: u64,
    kind: GameOutfitHoldKind,
    model_id: u32,
    outfit: GameOutfitId,
    word: u16,
}

static GAME_OUTFIT_SITES: OnceLock<bool> = OnceLock::new();
static GAME_OUTFIT_HOLDS: OnceLock<Mutex<Vec<GameOutfitHold>>> = OnceLock::new();
static NAKED_OWNER_HOLDS_REPORTED: AtomicBool = AtomicBool::new(false);
static NAKED_OWNER_READY_REPORTED: AtomicBool = AtomicBool::new(false);

fn game_code_matches(rva: usize, expected: &[u8]) -> bool {
    if BASE.load(Relaxed) == 0 || expected.len() > 32 {
        return false;
    }
    let mut actual = [0u8; 32];
    mem::bytes(at(rva), &mut actual[..expected.len()]) && actual[..expected.len()] == *expected
}

fn game_outfit_sites_available() -> bool {
    if BASE.load(Relaxed) == 0 {
        return false;
    }
    *GAME_OUTFIT_SITES.get_or_init(|| {
        game_code_matches(GAME_ARCHETYPE_FROM_HASH, &GAME_ARCHETYPE_FROM_HASH_CODE)
            && game_code_matches(GAME_MODEL_REQUEST, &GAME_MODEL_REQUEST_CODE)
            && game_code_matches(GAME_MODEL_REQUEST_RELEASE, &GAME_MODEL_REQUEST_RELEASE_CODE)
            && game_code_matches(GAME_PED_OUTFIT_LIST, &GAME_PED_OUTFIT_LIST_CODE)
            && game_code_matches(GAME_PED_OUTFIT_ID, &GAME_PED_OUTFIT_ID_CODE)
            && game_code_matches(GAME_PED_OUTFIT_LOADED, &GAME_PED_OUTFIT_LOADED_CODE)
    })
}

type GameArchetypeFromHash = unsafe extern "system" fn(u64, *mut u32, u8) -> usize;
type GameModelOutfitList = unsafe extern "system" fn(u64) -> usize;
type GameModelOutfitId = unsafe extern "system" fn(*mut GameOutfitId, u32, u32);
type GameModelRequestWearing = unsafe extern "system" fn(
    *mut u16,
    *const u32,
    *const GameOutfitId,
    *const u32,
    u8,
    u8,
    u8,
    *const GameZero16,
);
type GameModelOutfitLoaded = unsafe extern "system" fn(u32, *const GameOutfitId, u32) -> u8;
type GameModelRequestRelease = unsafe extern "system" fn(*mut u16);

fn game_model_id_of_hash(key: u64) -> Option<u32> {
    if !game_outfit_sites_available() {
        return None;
    }
    let function: GameArchetypeFromHash =
        unsafe { std::mem::transmute(at(GAME_ARCHETYPE_FROM_HASH)) };
    let mut id = GAME_INVALID_MODEL_ID;
    // SAFETY: the exact game build prologue was verified and this wrapper only returns an
    // integer model id through our stack variable.
    let archetype = unsafe { function(key, &mut id, 0) };
    if archetype == 0
        || id == GAME_INVALID_MODEL_ID
        || id & GAME_INVALID_MODEL_ID == GAME_INVALID_MODEL_ID
    {
        return None;
    }
    Some(id)
}

fn game_model_outfits(key: u64) -> Vec<(u32, bool)> {
    if !game_outfit_sites_available() {
        return Vec::new();
    }
    let function: GameModelOutfitList = unsafe { std::mem::transmute(at(GAME_PED_OUTFIT_LIST)) };
    // SAFETY: verified game build wrapper; returned list and its bounded count are validated
    // before each read.
    let list = unsafe { function(key) };
    if list < 0x1_0000 {
        return Vec::new();
    }
    let count = mem::u32(list + 4).unwrap_or(0) as usize;
    let data = mem::u64(list + 8).unwrap_or(0) as usize;
    if count == 0 || count > 1024 || data < 0x1_0000 {
        return Vec::new();
    }
    let mut outfits = Vec::with_capacity(count);
    for index in 0..count {
        let entry = data.saturating_add(index * 0x20);
        let Some(outfit) = mem::u32(entry) else {
            break;
        };
        let preferred = mem::u8(entry + 0x18).unwrap_or(0) != 0;
        if outfit != 0 {
            outfits.push((outfit, preferred));
        }
    }
    outfits
}

fn game_model_outfit_id(model_id: u32, outfit: u32) -> Option<GameOutfitId> {
    if !game_outfit_sites_available() {
        return None;
    }
    let function: GameModelOutfitId = unsafe { std::mem::transmute(at(GAME_PED_OUTFIT_ID)) };
    let mut id = GameOutfitId::default();
    // SAFETY: verified wrapper and our aligned 16-byte output.
    unsafe { function(&mut id, model_id, outfit) };
    (id.words[0] != 0).then_some(id)
}

fn game_request_model_wearing(model_id: u32, outfit: GameOutfitId) -> u16 {
    if !game_outfit_sites_available() {
        return 0;
    }
    let function: GameModelRequestWearing = unsafe { std::mem::transmute(at(GAME_MODEL_REQUEST)) };
    let mut outfit = outfit;
    outfit.words[3] = 0;
    let zero = 0u32;
    let extra = GameZero16([0u8; 16]);
    let mut word = 0u16;
    // SAFETY: the exact request signature and build prologue are verified. All output storage is
    // owned by this frame and the returned word is retained until DLL shutdown.
    unsafe {
        function(&mut word, &model_id, &outfit, &zero, 6, 1, 1, &extra);
    }
    if word & GAME_MODEL_REQUEST_INDEX_MASK == 0 {
        0
    } else {
        word
    }
}

fn game_model_outfit_loaded(model_id: u32, outfit: GameOutfitId) -> bool {
    if !game_outfit_sites_available() {
        return false;
    }
    let function: GameModelOutfitLoaded =
        unsafe { std::mem::transmute(at(GAME_PED_OUTFIT_LOADED)) };
    let mut outfit = outfit;
    outfit.words[3] = 0;
    // SAFETY: verified game build function with an aligned owned outfit id.
    unsafe { function(model_id, &outfit, 0) != 0 }
}

fn release_game_model_word(word: u16) {
    if word == 0 || !game_code_matches(GAME_MODEL_REQUEST_RELEASE, &GAME_MODEL_REQUEST_RELEASE_CODE)
    {
        return;
    }
    let function: GameModelRequestRelease =
        unsafe { std::mem::transmute(at(GAME_MODEL_REQUEST_RELEASE)) };
    let mut word = word;
    // SAFETY: the word was returned by this exact request wrapper and kept unchanged.
    unsafe { function(&mut word) };
}

/// Keep one exact model look resident through the C++ loader. If the look index cannot be matched
/// to a single Outfit record without a resident ped, retain the source model's bounded outfit set
/// instead of silently falling back to "loaded when an NPC happens to be nearby".
fn hold_native_look(key: u64, look: &[u8; 16]) -> bool {
    if key == 0 || !crate::native_loader::available() {
        return false;
    }
    let held = crate::native_loader::hold_look(key, look);
    let held = if held.code == 0 {
        held
    } else {
        crate::native_loader::hold_all_outfits(key)
    };
    held.code == 0 && held.held_for_model != 0
}

fn native_model_look_ready(key: u64, look: &[u8; 16]) -> bool {
    hold_native_look(key, look);
    !crate::native_loader::available()
        || crate::native_loader::look_loaded(key, look) != Some(false)
}

fn hold_game_outfit(key: u64, kind: GameOutfitHoldKind, source_look: Option<&[u8; 16]>) -> bool {
    if !game_outfit_sites_available() {
        return false;
    }
    {
        let holds = GAME_OUTFIT_HOLDS.get_or_init(|| Mutex::new(Vec::new()));
        let Ok(holds) = holds.lock() else {
            return false;
        };
        if holds.iter().any(|held| {
            held.key == key
                && held.kind == kind
                && source_look.is_none_or(|look| held.outfit.matches_look(look))
        }) {
            return true;
        }
    }

    let Some(model_id) = game_model_id_of_hash(key) else {
        say(format_args!(
            "naked/dynamic: the model list did not resolve {key:#018x} for {kind:?}"
        ));
        return false;
    };
    let outfit_hashes = game_model_outfits(key);
    if outfit_hashes.is_empty() {
        say(format_args!(
            "naked/dynamic: {key:#018x} ({kind:?}) has no readable outfits"
        ));
        return false;
    }

    let mut chosen = None;
    let mut exact_source = false;
    if let Some(look) = source_look {
        for &(outfit_hash, _) in &outfit_hashes {
            if let Some(id) = game_model_outfit_id(model_id, outfit_hash) {
                if id.matches_look(look) {
                    chosen = Some(id);
                    exact_source = true;
                    break;
                }
            }
        }
    }
    if chosen.is_none() {
        if source_look.is_some() {
            let holds = GAME_OUTFIT_HOLDS.get_or_init(|| Mutex::new(Vec::new()));
            if holds.lock().is_ok_and(|holds| {
                holds
                    .iter()
                    .any(|held| held.key == key && held.kind == kind)
            }) {
                return true;
            }
        }
        let wanted = outfit_hashes
            .iter()
            .find(|(_, preferred)| *preferred)
            .or_else(|| outfit_hashes.first())
            .map(|(hash, _)| *hash);
        chosen = wanted.and_then(|hash| game_model_outfit_id(model_id, hash));
    }
    let Some(outfit) = chosen else {
        say(format_args!(
            "naked/dynamic: {key:#018x} ({kind:?}) did not produce an outfit id"
        ));
        return false;
    };
    let word = game_request_model_wearing(model_id, outfit);
    if word == 0 {
        say(format_args!(
            "naked/dynamic: the game refused the resident outfit request for {key:#018x} ({kind:?})"
        ));
        return false;
    }

    let holds = GAME_OUTFIT_HOLDS.get_or_init(|| Mutex::new(Vec::new()));
    let Ok(mut holds) = holds.lock() else {
        release_game_model_word(word);
        return false;
    };
    if holds
        .iter()
        .any(|held| held.key == key && held.kind == kind && held.outfit == outfit)
    {
        drop(holds);
        release_game_model_word(word);
        return true;
    }
    holds.push(GameOutfitHold {
        key,
        kind,
        model_id,
        outfit,
        word,
    });
    say(format_args!(
        "naked/dynamic: retained {key:#018x} ({kind:?}{}) outfit {:08x?} handle {:04x}",
        if exact_source { ", exact source" } else { "" },
        outfit.words,
        word
    ));
    true
}

/// Returns `(resident request count, fully loaded count)` when the verified native wrappers are
/// available, or `None` when the Luau fallback must be used.
fn ensure_naked_owner_models() -> Option<(usize, usize)> {
    if !game_outfit_sites_available() {
        return None;
    }
    let mut held_count = 0usize;
    let mut ready_count = 0usize;
    let mut fallback_keys = Vec::new();
    for &key in &NAKED_ANATOMY_OWNER_MODELS {
        if crate::native_loader::available() {
            let held = crate::native_loader::hold_preferred(key);
            if held.code == 0 {
                let (_, loaded) = crate::native_loader::model_counts(key);
                if held.held_for_model != 0 {
                    held_count += 1;
                    if loaded != 0 {
                        ready_count += 1;
                    }
                    continue;
                }
            }
        }
        fallback_keys.push(key);
    }
    for key in fallback_keys {
        hold_game_outfit(key, GameOutfitHoldKind::NakedOwner, None);
        let holds = GAME_OUTFIT_HOLDS.get_or_init(|| Mutex::new(Vec::new()));
        let held = holds.lock().ok().and_then(|holds| {
            holds
                .iter()
                .find(|held| held.key == key && held.kind == GameOutfitHoldKind::NakedOwner)
                .copied()
        });
        if let Some(held) = held {
            held_count += 1;
            if game_model_outfit_loaded(held.model_id, held.outfit) {
                ready_count += 1;
            }
        }
    }
    if held_count == NAKED_ANATOMY_OWNER_MODELS.len()
        && !NAKED_OWNER_HOLDS_REPORTED.swap(true, Relaxed)
    {
        say(format_args!(
            "naked: retained all {} anatomy-owner model outfits",
            held_count
        ));
    }
    if held_count == NAKED_ANATOMY_OWNER_MODELS.len()
        && ready_count == held_count
        && !NAKED_OWNER_READY_REPORTED.swap(true, Relaxed)
    {
        say(format_args!(
            "naked: all {ready_count} anatomy-owner model outfits are loaded"
        ));
    }
    Some((held_count, ready_count))
}

fn release_game_outfit_holds() {
    let Some(holds) = GAME_OUTFIT_HOLDS.get() else {
        return;
    };
    let drained = holds
        .lock()
        .map(|mut holds| std::mem::take(&mut *holds))
        .unwrap_or_default();
    if drained.is_empty() {
        return;
    }
    let released = drained
        .iter()
        .filter(|held| {
            release_game_model_word(held.word);
            held.word != 0
        })
        .count();
    say(format_args!(
        "naked/dynamic: released {released} retained model outfit request(s)"
    ));
}

// The game only accepts women's lower anatomy while its content tag is enabled. The two tiny
// routines and the tag registry are the verified 1.0.2.1 entry points used by Modmee's bare-body
// implementation. Prologue checks keep a different build from being called.
const NAKED_LOWER_TAG: u64 = 0xe70f_1ec0_5867_9a99;
const NAKED_LOWER_TAG_ENABLE: usize = 0x0277_6a40;
const NAKED_LOWER_TAG_DISABLE: usize = 0x0277_45d0;
const NAKED_LOWER_TAG_SET: usize = 0x078a_94d8;
const NAKED_LOWER_TAG_ENABLE_CODE: [u8; 18] = [
    0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x05, 0x8e, 0x2a,
    0x13, 0x05,
];
const NAKED_LOWER_TAG_DISABLE_CODE: [u8; 11] = [
    0x56, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x35, 0x01, 0x4f, 0x13, 0x05,
];

fn naked_lower_tag_function(enabled: bool) -> Option<unsafe extern "system" fn(u64)> {
    if BASE.load(Relaxed) == 0 {
        return None;
    }
    let (rva, expected): (usize, &[u8]) = if enabled {
        (NAKED_LOWER_TAG_ENABLE, &NAKED_LOWER_TAG_ENABLE_CODE)
    } else {
        (NAKED_LOWER_TAG_DISABLE, &NAKED_LOWER_TAG_DISABLE_CODE)
    };
    let mut actual = [0u8; 18];
    if !mem::bytes(at(rva), &mut actual[..expected.len()]) {
        return None;
    }
    if &actual[..expected.len()] != expected {
        return None;
    }
    // SAFETY: guarded by the verified build prologue, and this is called on the game thread.
    Some(unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(u64)>(at(rva)) })
}

fn naked_lower_tag_is_on() -> Option<bool> {
    if BASE.load(Relaxed) == 0 {
        return None;
    }
    let count = mem::u32(at(NAKED_LOWER_TAG_SET) + 4)? as usize;
    if count > 4096 {
        return None;
    }
    let data = mem::u64(at(NAKED_LOWER_TAG_SET) + 8)? as usize;
    if count != 0 && data < 0x1_0000 {
        return None;
    }
    for index in 0..count {
        if mem::u64(data.saturating_add(index * 8)) == Some(NAKED_LOWER_TAG) {
            return Some(true);
        }
    }
    Some(false)
}

fn naked_lower_tag_set(enabled: bool) -> bool {
    let Some(function) = naked_lower_tag_function(enabled) else {
        return false;
    };
    // SAFETY: function and argument are the verified pair from the game's own content-tag code.
    unsafe { function(NAKED_LOWER_TAG) };
    true
}

fn hold_naked_lower_tag() -> bool {
    if naked_lower_tag_function(true).is_none() || naked_lower_tag_function(false).is_none() {
        return false;
    }
    match naked_lower_tag_is_on() {
        Some(true) => true,
        Some(false) => {
            if naked_lower_tag_set(true) {
                NAKED_LOWER_TAG_HELD.store(true, Relaxed);
                true
            } else {
                false
            }
        }
        None => false,
    }
}

fn release_naked_lower_tag() {
    if !NAKED_LOWER_TAG_HELD.swap(false, Relaxed) {
        return;
    }
    if naked_lower_tag_is_on() == Some(true) {
        naked_lower_tag_set(false);
    }
}

fn maintain_naked_lower_tag() {
    if NAKED_LOWER_TAG_HELD.load(Relaxed) && naked_lower_tag_is_on() == Some(false) {
        naked_lower_tag_set(true);
    }
}

fn request_naked_anatomy_models(show_progress: bool) -> Option<bool> {
    if BASE.load(Relaxed) == 0 {
        return None;
    }
    if let Some((held, ready)) = ensure_naked_owner_models() {
        if show_progress {
            let total = NAKED_ANATOMY_OWNER_MODELS.len().max(1);
            let percent = if held == 0 {
                8
            } else {
                let loaded_ratio = ready.min(total).saturating_mul(47) / total;
                8 + loaded_ratio as u8
            };
            crate::overlay::update_progress(
                percent.min(55),
                format!("正在加载裸装身体资源 {ready}/{total}"),
            );
        }
        if held == NAKED_ANATOMY_OWNER_MODELS.len() {
            return Some(ready == held);
        }
        // A partial native hold is unusual (for example one catalog model did not resolve).
        // Keep the original single-slot request as a bounded fallback for the missing entries.
        let cursor = NAKED_ANATOMY_MODEL_CURSOR.fetch_add(1, Relaxed);
        if cursor < NAKED_ANATOMY_OWNER_MODELS.len() * 2 {
            let key = NAKED_ANATOMY_OWNER_MODELS[cursor % NAKED_ANATOMY_OWNER_MODELS.len()];
            request_model(key);
        }
        return Some(false);
    }
    // The Luau mailbox carries one command at a time. Publish one owner model per retry tick
    // instead of overwriting eight requests in the same frame, and give every model a second pass
    // in case an earlier mailbox write was superseded by another game action.
    let cursor = NAKED_ANATOMY_MODEL_CURSOR.fetch_add(1, Relaxed);
    if cursor < NAKED_ANATOMY_OWNER_MODELS.len() * 2 {
        let key = NAKED_ANATOMY_OWNER_MODELS[cursor % NAKED_ANATOMY_OWNER_MODELS.len()];
        request_model(key);
    }
    None
}

struct GuestPending {
    outfit: &'static roster::GuestOutfit,
    part: ClothingPart,
    due: std::time::Instant,
    left: u16,
    model_generation: u64,
    outfit_generation: u64,
}

struct NativePresetPending {
    slot: usize,
    due: std::time::Instant,
    left: u8,
    model_generation: u64,
    outfit_generation: u64,
}

struct OriginalClothesPending {
    id: u32,
    filed: u32,
    pieces: Pieces,
    rebuilt: bool,
    due: std::time::Instant,
    left: u8,
    generation: u64,
    outfit_generation: u64,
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

/// The pieces of looks successfully read this session, keyed by the complete 12-byte identity
/// (id, filing hash and kind). Emptied when a session starts. Failed reads are never cached: a
/// transiently unloaded archive must remain retryable.
static PIECES_SEEN: Mutex<Vec<([u8; 12], Pieces)>> = Mutex::new(Vec::new());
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
static PREVIEW_LOAD_PUBLISHED: Mutex<Option<(String, u64, u32, std::time::Instant)>> =
    Mutex::new(None);
static PREVIEW_SESSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
const PREVIEW_LOAD_PUBLISH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(80);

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
    /// Stable process-lifetime storage used whenever native code needs a writable 16-byte copy.
    look_buffer: AtomicUsize,
    /// A private copy of the selected complete model's own look. The game may reuse or rewrite
    /// the bytes behind `look` while loading a session; a complete-model build must still have a
    /// stable, model-matched fallback instead of carrying the previous model's body layers.
    body_look: AtomicUsize,
    body_look_buffer: AtomicUsize,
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
    /// The exact look copied in the same transaction as `wearing_pieces`. This is the
    /// authoritative visible outfit for shop/wardrobe deltas; it prevents a newer garment set
    /// from being paired with an older preset or `merge_current` filing record.
    visible_outfit: Mutex<Option<VisibleOutfitRecord>>,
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
    merge_states: Mutex<Vec<MergeState>>,
    /// Monotonic model-selection generation. Delayed outfit hooks and retries from an older
    /// selection must not overwrite the model the user has currently chosen.
    model_generation: AtomicU64,
    /// Monotonic outfit request generation within one model selection. Native wardrobe bursts,
    /// panel outfits, shop previews and model transitions all advance it, so a late retry from an
    /// older selection cannot overwrite a newer one even when both use the same model.
    outfit_generation: AtomicU64,
    /// Identity of the newest delayed shop/wardrobe patch. A retry already being composed is
    /// invalid as soon as another patch is queued or every patch retry is cleared.
    patch_request_sequence: AtomicU64,
    /// Every Lucia's-clothes look made this session, with both its source key and stable output
    /// identity. Only the current model generation may pass through as an already-made look.
    merge_made: Mutex<Vec<MadeLook>>,
    /// Made looks by the exact composer input, so different wardrobe ids with the same clothes
    /// do not rebuild the character. Emptied with `merge_made`.
    merge_by_pieces: Mutex<Vec<(u64, usize)>>,
    /// Freshly composed looks whose file lookup is not readable yet. These stay alive for a short
    /// bounded grace period so a slow archive registration never destroys a valid composition.
    pending_compositions: Mutex<Vec<PendingComposition>>,
    /// Complete fixed/custom model appearances already composed this world session. Repeated
    /// panel clicks can restore the result and its layer state without touching streaming/model
    /// request files or the game composer again.
    live_models: Mutex<Vec<LiveModelComposition>>,
    /// A composed store preview currently shown on the local ped. It is valid for display and
    /// store-history projection, but must not become the Naked restore slot or a per-model quick
    /// switch cache before the player actually owns it.
    transient_store_look: Mutex<Option<([u8; 12], u64, u64, Option<u64>)>>,
    /// Recent native game outfits for the current model. Shop previews often send a hidden base
    /// outfit as kind 3; comparing it with earlier snapshots identifies the single slot actually
    /// changed by the purchase without replacing the outfit the player can see.
    game_outfit_history: Mutex<ShopOutfitHistory>,
    /// Native wardrobe requests arrive in short multi-stage bursts. Keep only the last one until it
    /// settles, then project its real garment delta over the outfit already visible in the world.
    wardrobe_pending: Mutex<Option<WardrobePending>>,
    /// A local shop delta whose composition was busy or not ready. Retrying the exact delta is
    /// different from retrying the current visible fallback: only the delta applies the chosen item.
    patch_retry: Mutex<Option<OutfitPatchRetry>>,
    /// The hidden base emitted by a native wardrobe before its first real one-item change.
    wardrobe_raw_state: Mutex<WardrobeRawState>,
    /// Set after the mod panel changes the visible outfit. The next native request is the stale
    /// game-save/wardrobe record emitted on entering the wardrobe, not a new player selection.
    wardrobe_sync_needed: AtomicBool,
    /// When the entry-sync marker was armed. A stale native request long after the transition is
    /// an ordinary outfit change and must not be swallowed.
    wardrobe_sync_armed_at: Mutex<Option<std::time::Instant>>,
    /// Last rising edge of the wardrobe's dedicated "Wear" control (gamepad X / keyboard Enter).
    /// Browser navigation deliberately does not set this marker.
    wardrobe_confirm_at: Mutex<Option<std::time::Instant>>,
    /// Explicit Wear commits immediately, but the native wardrobe can append the final garment
    /// layer a few frames later. Keep that one click alive through the same bounded burst so a
    /// single Apply never needs to be repeated.
    wardrobe_burst_until: Mutex<Option<std::time::Instant>>,
    /// True when a follow-up click arrived while an already confirmed stage was still retrying.
    wardrobe_confirm_extended: AtomicBool,
    /// Exact native look most recently selected and accepted from the mod panel. Late native
    /// wardrobe records must fall back to this look instead of the older `merge_current` value.
    explicit_native_look: Mutex<Option<(usize, std::time::Instant, u64)>>,
    /// Small bounded ring of 16-byte game look records copied for native pass-through. Reusing
    /// fixed storage avoids leaking one heap block for every wardrobe Apply.
    native_passthrough_looks: Mutex<Vec<Box<[u8; 16]>>>,
    native_passthrough_cursor: AtomicUsize,
    /// One stable copied source look per fixed/custom model id, reused instead of leaking a new
    /// 16-byte block on every live switch or panel prefetch.
    model_source_looks: Mutex<Vec<(String, Box<[u8; 16]>)>>,
    /// Exact source looks whose one-shot game `LOAD_LOOK` was already called in this world
    /// session. Repeating that loader can crash the title; later refreshes use VISE streaming.
    model_source_files_requested: Mutex<Vec<(u32, [u8; 16])>>,
    /// Complete source layers already read for fixed/custom models. Wardrobe bursts can ask for
    /// the same selected model many times per second, so retain the resolved identity layers and
    /// avoid re-entering the game loader for every stage.
    model_source_compositions: Mutex<Vec<ModelSourceComposition>>,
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
    merge_redo: Mutex<Option<LookRetry>>,
    /// State for the look held by `merge_redo`; installed only if that retry is accepted.
    pending_outfit_commit: Mutex<Option<PendingOutfitCommit>>,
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
    native_preset_redo: Mutex<Option<NativePresetPending>>,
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
    native_clothing_match: Mutex<Option<(u64, Pieces, Box<[u8; 16]>)>>,
    /// "Naked" switched on with its key, and the look made for it this session.
    naked: AtomicBool,
    naked_look: AtomicUsize,
    /// Frames left to ask the game again for the naked look it refused (its files not loaded yet).
    naked_retry: AtomicUsize,
    /// The final look last applied to the local player's ped. Unlike `merge_current`, this
    /// follows every kind of outfit the player can wear and is frozen while "Naked" is on.
    naked_back: Mutex<Option<Box<[u8; 16]>>>,
    /// The user's own wardrobe/shop outfit captured immediately before a Mandy native preset is
    /// put on. It is separate from `naked_back`, so using `=` inside a Mandy preset cannot
    /// overwrite the outfit F8 is meant to restore.
    user_back: Mutex<Option<Box<[u8; 16]>>>,
    /// Garments visibly worn immediately before a live model switch. This is intentionally
    /// session-only: it preserves the player's current original outfit across a model rebuild
    /// without ever letting the persisted panel default override a save's native clothes.
    model_switch_outfit: Mutex<Option<settings::SavedOutfit>>,
    /// Two-way "切换衣服" pair for the selected model: model-native garments versus the player's
    /// currently worn garments. Session-only and cleared on model/session reset.
    original_panel_outfit: Mutex<Option<settings::SavedOutfit>>,
    using_panel_outfit: AtomicBool,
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
    /// When to try an unloaded or initially refused wardrobe preset again. The request generation
    /// is stored with the deadline: an old retry from before a model/outfit click must never wake
    /// up under the newer generation and rebuild the previous choice.
    wardrobe_retry_due: Mutex<Option<WardrobeRetry>>,
    /// The character's body, head and hair the last Lucia's-clothes look was put together on.
    merge_base: Mutex<Pieces>,
    /// The player's own appearance baseline (hair, make-up, accessories) captured before a preset
    /// replaces garments. Keeping this separate stops source hair and make-up from accumulating
    /// on every selection while still allowing a non-Mandy model to keep its own beauty.
    merge_appearance: Mutex<Pieces>,
    /// The selected model's own appearance before any original Lucia outfit or kind-1 layer is
    /// layered over it.
    model_appearance: Mutex<Pieces>,
    /// Appearance layers owned by the last authoritative original outfit or kind-1 item. These
    /// are replaced when that outfit changes; keeping them indefinitely made old shirts and outer
    /// layers stick to every later outfit.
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
    /// The exact model id currently represented by the live composition. A boolean alone made
    /// an external INI change look already applied and let a custom-slot click run twice in one
    /// tick when its settings signature changed.
    live_model_id: Mutex<Option<String>>,
    /// The model requested by the latest explicit click. This is independent from the model the
    /// game has actually accepted: a refused Vicki/Bailey dress must not make Mandy's still-visible
    /// body look like the requested model when clothes are composed.
    live_model_target_id: Mutex<Option<String>>,
    /// Consecutive failed live-model attempts for the current explicit selection.
    live_model_retries: AtomicUsize,
    /// While the first automatic outfit of a new session is held for the freshly built model.
    /// `Some(deadline)` also marks the one fresh rebuild that replaces the old 78 ms race.
    startup_settle_due: Mutex<Option<std::time::Instant>>,
    /// Compatibility flag for the explicit saved-default path. World startup always keeps this
    /// false so the persisted panel default can never displace the save's original outfit.
    startup_default_pending: AtomicBool,
    /// Only the first matching build in a session may extend the settle delay. Cutscene/player
    /// rebuilds later in the same session must not postpone the player's chosen outfit.
    startup_build_seen: AtomicBool,
    /// The exact source look of a saved default has been made resident and its files were asked
    /// for once. A completed prefetch must not keep rewriting the VISE command file every frame.
    startup_outfit_prefetch_done: AtomicBool,
    /// Next rate-limited source-model retry. `None` while inactive or after completion.
    startup_outfit_prefetch_next: Mutex<Option<std::time::Instant>>,
    startup_outfit_prefetch_attempts: AtomicUsize,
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
            look_buffer: AtomicUsize::new(0),
            body_look: AtomicUsize::new(0),
            body_look_buffer: AtomicUsize::new(0),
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
            visible_outfit: Mutex::new(None),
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
            outfit_generation: AtomicU64::new(1),
            patch_request_sequence: AtomicU64::new(1),
            merge_made: Mutex::new(Vec::new()),
            merge_by_pieces: Mutex::new(Vec::new()),
            pending_compositions: Mutex::new(Vec::new()),
            live_models: Mutex::new(Vec::new()),
            transient_store_look: Mutex::new(None),
            game_outfit_history: Mutex::new(ShopOutfitHistory {
                entries: Vec::new(),
                generation: 0,
                updated_at: None,
            }),
            wardrobe_pending: Mutex::new(None),
            patch_retry: Mutex::new(None),
            wardrobe_raw_state: Mutex::new(WardrobeRawState {
                entry: None,
                previous: None,
                entry_pieces: None,
                previous_pieces: None,
                entry_guard_left: 0,
                entry_guard_until: None,
            }),
            wardrobe_sync_needed: AtomicBool::new(false),
            wardrobe_sync_armed_at: Mutex::new(None),
            wardrobe_confirm_at: Mutex::new(None),
            wardrobe_burst_until: Mutex::new(None),
            wardrobe_confirm_extended: AtomicBool::new(false),
            explicit_native_look: Mutex::new(None),
            native_passthrough_looks: Mutex::new(Vec::new()),
            native_passthrough_cursor: AtomicUsize::new(0),
            model_source_looks: Mutex::new(Vec::new()),
            model_source_files_requested: Mutex::new(Vec::new()),
            model_source_compositions: Mutex::new(Vec::new()),
            merge_failed: Mutex::new(Vec::new()),
            merge_current: AtomicUsize::new(0),
            merge_hold: AtomicBool::new(false),
            merge_redo: Mutex::new(None),
            pending_outfit_commit: Mutex::new(None),
            local_reapply_mark: Mutex::new(None),
            original_clothes_redo: Mutex::new(None),
            guest_redo: Mutex::new(None),
            native_preset_redo: Mutex::new(None),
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
            model_switch_outfit: Mutex::new(None),
            original_panel_outfit: Mutex::new(None),
            using_panel_outfit: AtomicBool::new(false),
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
            live_model_id: Mutex::new(None),
            live_model_target_id: Mutex::new(None),
            live_model_retries: AtomicUsize::new(0),
            startup_settle_due: Mutex::new(None),
            startup_default_pending: AtomicBool::new(false),
            startup_build_seen: AtomicBool::new(false),
            startup_outfit_prefetch_done: AtomicBool::new(true),
            startup_outfit_prefetch_next: Mutex::new(None),
            startup_outfit_prefetch_attempts: AtomicUsize::new(0),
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

pub fn shutdown_naked_state() {
    for lead in &LEADS {
        lead.naked.store(false, Relaxed);
        lead.naked_retry.store(0, Relaxed);
    }
    release_naked_lower_tag();
    release_game_outfit_holds();
    crate::native_loader::shutdown();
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
    if key == 0 || !outfit_direct_load_supported(key) {
        return;
    }
    if let Err(reason) = publish_preview_command_look("load_outfit", key, look) {
        say(format_args!(
            "dynamic outfit: could not publish load request for {key:#018x} look {look}: {reason}"
        ));
    }
}

/// VISE's playable-model outfit request returns an unset handle for component-pack sources. The
/// script companion has no verified direct loader for those packs, so repeatedly publishing the
/// command only churns the single-slot menu bridge. Their decoded catalogue layers and per-file
/// requests remain the supported path.
fn outfit_direct_load_supported(key: u64) -> bool {
    key != 0 && roster::source_collection(key) == 0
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

fn live_model_owner_matches(
    lead: usize,
    active: Option<usize>,
    player: u64,
    validated_player: Option<u64>,
) -> bool {
    if lead != 0 || player == 0 || active == Some(1) {
        return false;
    }
    match validated_player.filter(|validated| *validated != 0) {
        // An explicit transaction may finish after reset_character_runtime clears the cached
        // record used by active_local_lead_index. It still has to target the exact ped that the
        // panel validated, and it must never migrate to Jason or another local player.
        Some(validated) => player == validated && (active.is_none() || active == Some(lead)),
        None => active == Some(lead),
    }
}

/// Capture a ped only when the normal ownership resolver says it is Lucia right now. This token
/// lets a later retry survive the game's own transient `unknown` handoff without migrating to a
/// different local ped.
fn current_verified_lucia_player() -> Option<u64> {
    let player = local_player();
    live_model_owner_matches(0, active_local_lead_index_for(player), player, None).then_some(player)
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

pub(crate) fn discard_previous_preview_command() {
    match crate::bridge::discard_old_command(preview_session()) {
        Ok(true) => say(format_args!(
            "startup: discarded a Mandy command from a previous process"
        )),
        Ok(false) => {}
        Err(error) => say(format_args!(
            "startup: could not inspect the VISE command mailbox: {error}"
        )),
    }
}

/// Publishes a command through VISE's documented custom-menu file bridge. The Luau companion
/// consumes it inside `vise.on_tick`, where the verified REQUEST_MODEL and VISE::_CREATE_PED
/// wrappers are safe to call. No game implementation address is called by this DLL.
fn publish_preview_command(action: &str, key: u64) -> Result<(), String> {
    publish_preview_command_look(action, key, 0)
}

fn preview_load_publish_is_duplicate(
    last: Option<&(String, u64, u32, std::time::Instant)>,
    action: &str,
    key: u64,
    look: u32,
    now: std::time::Instant,
) -> bool {
    last.is_some_and(|(previous_action, previous_key, previous_look, at)| {
        previous_action == action
            && *previous_key == key
            && *previous_look == look
            && now.saturating_duration_since(*at) < PREVIEW_LOAD_PUBLISH_INTERVAL
    })
}

fn publish_preview_command_look(action: &str, key: u64, look: u32) -> Result<(), String> {
    let root = crate::bridge::directory();
    std::fs::create_dir_all(&root).map_err(|error| format!("无法创建 VISE 命令目录：{error}"))?;

    // The panel open/close state and preview actions are published from both the overlay thread
    // and the game thread. Serializing the sequence allocation with the rename guarantees that a
    // stale "panel_open:true" command can never overwrite the close/unblock command.
    let _serialized = PREVIEW_COMMAND_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if matches!(action, "load" | "load_outfit") {
        if let Ok(mut last) = PREVIEW_LOAD_PUBLISHED.lock() {
            let now = std::time::Instant::now();
            if preview_load_publish_is_duplicate(last.as_ref(), action, key, look, now) {
                return Ok(());
            }
            *last = Some((action.to_string(), key, look, now));
        }
    } else if let Ok(mut last) = PREVIEW_LOAD_PUBLISHED.lock() {
        *last = None;
    }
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

/// Resolve the game's outfit record before asking it to dress a ped. Native wardrobe records can
/// briefly be unavailable while their archive is binding; probing here lets callers take the
/// self-composed fallback immediately instead of paying for a synchronously refused dress call.
fn native_outfit_record_token(look: usize) -> Option<u64> {
    // SAFETY: `look` is a stable 16-byte record owned by this mod, and this runs on the game thread.
    let record_of: OutfitRecordOf =
        unsafe { std::mem::transmute::<usize, OutfitRecordOf>(at(OUTFIT_RECORD_OF)) };
    // SAFETY: the game's record resolver accepts the same look pointer its dress routine receives.
    let record = unsafe { record_of(look as *const u8) } as usize;
    mem::u64(record + 0x3d8).filter(|_| record >= 0x1_0000)
}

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
    #[repr(C, align(16))]
    struct Work([u8; 0x40]);
    // LOAD_LOOK consumes this 0x40-byte work object synchronously and only copies the resulting
    // 12-byte look back into `look`; it does not retain the object after returning.
    let mut out = Work([0u8; 0x40]);
    // SAFETY: the game's loader with the arguments its make-the-player routine gives it.
    unsafe { load_look()(out.0.as_mut_ptr(), number, look as *const u8, 1) };
}

impl Lead {
    fn model_generation_now(&self) -> u64 {
        self.model_generation.load(Relaxed)
    }

    fn outfit_generation_now(&self) -> u64 {
        self.outfit_generation.load(Relaxed)
    }

    fn advance_outfit_generation(&self) -> u64 {
        self.outfit_generation.fetch_add(1, Relaxed).wrapping_add(1)
    }

    fn generations_are_current(&self, model_generation: u64, outfit_generation: u64) -> bool {
        model_generation == self.model_generation_now()
            && outfit_generation == self.outfit_generation_now()
    }

    #[cfg(test)]
    fn runtime_commit(&self, look: usize) -> OutfitRuntimeCommit {
        self.runtime_commit_for(
            look,
            self.model_generation_now(),
            self.outfit_generation_now(),
        )
    }

    fn runtime_commit_for(
        &self,
        look: usize,
        model_generation: u64,
        outfit_generation: u64,
    ) -> OutfitRuntimeCommit {
        OutfitRuntimeCommit {
            model_generation,
            outfit_generation,
            ..OutfitRuntimeCommit::new(look)
        }
    }

    fn next_patch_request_sequence(&self) -> u64 {
        self.patch_request_sequence
            .fetch_add(1, Relaxed)
            .wrapping_add(1)
    }

    fn patch_retry_is_current(&self, retry: &OutfitPatchRetry) -> bool {
        retry.request_sequence == self.patch_request_sequence.load(Relaxed)
            && retry.model_generation == self.model_generation_now()
            && retry.outfit_generation == self.outfit_generation_now()
    }

    fn adopt_patch_retry_after_reset(&self, retry: &mut OutfitPatchRetry) {
        retry.model_generation = self.model_generation_now();
        retry.outfit_generation = self.outfit_generation_now();
        retry.request_sequence = self.patch_request_sequence.load(Relaxed);
    }

    fn outfit_retry_is_current(&self, retry: &LookRetry) -> bool {
        retry.model_generation == self.model_generation_now()
            && retry.outfit_generation == self.outfit_generation_now()
    }

    fn clear_pending_outfit_commit(&self) {
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            *pending = None;
        }
    }

    fn clear_pending_outfit_commit_for(
        &self,
        look: usize,
        model_generation: u64,
        outfit_generation: u64,
    ) {
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            if pending.as_ref().is_some_and(|pending| {
                pending.commit.look == look
                    && pending.model_generation == model_generation
                    && pending.outfit_generation == outfit_generation
            }) {
                *pending = None;
            }
        }
    }

    fn clear_pending_outfit_commit_at(&self, model_generation: u64, outfit_generation: u64) {
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            if pending.as_ref().is_some_and(|pending| {
                pending.model_generation == model_generation
                    && pending.outfit_generation == outfit_generation
            }) {
                *pending = None;
            }
        }
    }

    fn clear_pending_outfit_commit_for_patch_request(&self, request_sequence: u64) {
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            if pending
                .as_ref()
                .is_some_and(|pending| pending.patch_request_sequence == Some(request_sequence))
            {
                *pending = None;
            }
        }
    }

    fn has_pending_commit_for(&self, look: usize) -> bool {
        self.pending_commit_relation(look) == PendingCommitRelation::Matching
    }

    fn pending_commit_relation(&self, look: usize) -> PendingCommitRelation {
        let Ok(mut pending) = self.pending_outfit_commit.lock() else {
            return PendingCommitRelation::Different;
        };
        let stale = pending.as_ref().is_some_and(|pending| {
            !self.generations_are_current(pending.model_generation, pending.outfit_generation)
                || pending
                    .patch_request_sequence
                    .is_some_and(|sequence| sequence != self.patch_request_sequence.load(Relaxed))
        });
        if stale {
            // A superseded transaction must not block a later direct wardrobe/model echo from
            // becoming authoritative. Previously it remained in the slot and was classified as
            // "different", so a valid native outfit was accepted by the game but never recorded.
            *pending = None;
            return PendingCommitRelation::None;
        }
        match pending.as_ref() {
            None => PendingCommitRelation::None,
            Some(pending) if pending.commit.look == look => PendingCommitRelation::Matching,
            Some(_) => PendingCommitRelation::Different,
        }
    }

    fn has_pending_look_retry(&self) -> bool {
        self.merge_redo.lock().ok().is_some_and(|redo| {
            redo.as_ref()
                .is_some_and(|retry| self.outfit_retry_is_current(retry))
        })
    }

    fn queue_look_retry(
        &self,
        look: usize,
        delay: std::time::Duration,
        attempts: u8,
        commit: Option<OutfitRuntimeCommit>,
    ) {
        if look == 0 || attempts == 0 {
            return;
        }
        // Capture the fallback before taking any locks. An old operation without a commit must
        // never inherit a generation that another thread advanced while this retry was queued.
        let fallback_model_generation = self.model_generation_now();
        let fallback_outfit_generation = self.outfit_generation_now();
        if commit.as_ref().is_some_and(|commit| {
            commit.model_generation != 0
                && !self.generations_are_current(commit.model_generation, commit.outfit_generation)
        }) {
            say(format_args!(
                "{} wears: did not queue a stale retry for look {look:#x}",
                self.name
            ));
            return;
        }
        let commit_model_generation = commit
            .as_ref()
            .filter(|commit| commit.model_generation != 0)
            .map_or(fallback_model_generation, |commit| commit.model_generation);
        let commit_outfit_generation = commit
            .as_ref()
            .filter(|commit| commit.outfit_generation != 0)
            .map_or(fallback_outfit_generation, |commit| {
                commit.outfit_generation
            });
        let native_ped = if self.index == 0 && crate::native_loader::available() {
            commit
                .as_ref()
                .and_then(|commit| commit.target_player)
                .or_else(current_verified_lucia_player)
                .unwrap_or(0)
        } else {
            0
        };
        if crate::native_loader::available() {
            crate::native_loader::cancel_all_retries();
        }
        // There is only one current deferred transaction. Queueing a retry supersedes any older
        // one, including retries that intentionally carry no runtime commit.
        self.clear_pending_outfit_commit();
        self.clear_patch_retry();
        self.clear_pending_wardrobe_request();
        let commit_expected = commit.is_some();
        if let Some(commit) = commit {
            if let Ok(mut pending) = self.pending_outfit_commit.lock() {
                *pending = Some(PendingOutfitCommit {
                    commit,
                    model_generation: commit_model_generation,
                    outfit_generation: commit_outfit_generation,
                    patch_request_sequence: None,
                });
            } else {
                return;
            }
        }
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = Some(LookRetry {
                look,
                due: std::time::Instant::now() + delay,
                attempts,
                model_generation: commit_model_generation,
                outfit_generation: commit_outfit_generation,
                commit_expected,
            });
        } else {
            self.clear_pending_outfit_commit();
            return;
        }
        if native_ped != 0 {
            crate::native_loader::submit_retry(
                look,
                native_ped,
                9,
                commit_model_generation,
                commit_outfit_generation,
            );
        }
        self.clear_wardrobe_retry();
    }

    /// Submit the exact already-owned look to the C++ worker without creating another Rust retry.
    /// Used by paths such as Naked and the settled native wardrobe whose own state machine already
    /// owns the transaction.
    fn submit_native_persistent_retry(
        &self,
        look: usize,
        kind: u32,
        model_generation: u64,
        outfit_generation: u64,
    ) -> bool {
        if self.index != 0 || look < 0x1_0000 || !crate::native_loader::available() {
            return false;
        }
        let player = current_verified_lucia_player().or_else(|| {
            let local = local_player();
            (local != 0 && active_local_lead_index_for(local) == Some(0)).then_some(local)
        });
        let Some(player) = player else {
            return false;
        };
        crate::native_loader::cancel_all_retries();
        crate::native_loader::submit_retry(look, player, kind, model_generation, outfit_generation)
    }

    /// A confirmed native-wardrobe Apply is an explicit user clothing choice. Once its complete
    /// look has actually been accepted by the game, release any panel preset lock so exiting or
    /// rebuilding the model cannot put the old fixed preset back over the chosen outfit.
    fn release_fixed_preset_after_explicit_wardrobe(&self, look: usize) -> bool {
        if self.index != 0 || !settings::fixed_preset() || look < 0x1_0000 {
            return true;
        }
        self.remember_user_look(look as u64);
        if !settings::select_user_preset() {
            say(format_args!(
                "{} wears: could not persist native wardrobe override of the fixed preset",
                self.name
            ));
            return false;
        }
        self.preset_once.store(true, Relaxed);
        self.using_panel_outfit.store(false, Relaxed);
        self.cancel_delayed_applications();
        self.clear_wardrobe_request_state();
        say(format_args!(
            "{} wears: confirmed native wardrobe outfit released the panel preset lock",
            self.name
        ));
        true
    }

    /// Service the C++ persistent apply worker before the legacy Rust retry. The C++ job owns the
    /// exact copied look and keeps retrying across frame-rate spikes, focus changes and transient
    /// source eviction. It is only polled while the verified local player is still this lead, so a
    /// story handoff can never receive an older clothing transaction.
    fn service_native_retry(&self, verified_player: Option<u64>) -> bool {
        if self.index != 0
            || !crate::native_loader::available()
            || !crate::native_loader::retry_pending()
        {
            return false;
        }
        let model_generation = self.model_generation_now();
        let outfit_generation = self.outfit_generation_now();
        let expected_ped = verified_player.unwrap_or(0) as usize;
        let outcome = if expected_ped == 0 {
            crate::native_loader::cancel_all_retries();
            crate::native_loader::RetryPoll::Superseded
        } else {
            self.applying_look.store(true, Relaxed);
            let outcome =
                crate::native_loader::poll_retry(model_generation, outfit_generation, expected_ped);
            self.applying_look.store(false, Relaxed);
            outcome
        };
        match outcome {
            crate::native_loader::RetryPoll::Pending { .. } => true,
            crate::native_loader::RetryPoll::Accepted { look } => {
                let accepted_kind = crate::native_loader::retry_kind();
                let naked_accepted = self.naked.load(Relaxed);
                let has_commit =
                    self.pending_commit_relation(look) == PendingCommitRelation::Matching;
                let accepted = if has_commit {
                    self.install_pending_outfit_commit(look)
                } else if self.naked.load(Relaxed) || self.skin_worn.load(Relaxed) {
                    true
                } else {
                    self.remember_player_look(look as u64);
                    true
                };
                self.clear_merge_retry();
                if accepted {
                    if accepted_kind == 3 {
                        self.release_fixed_preset_after_explicit_wardrobe(look);
                    }
                    if naked_accepted {
                        self.naked_retry.store(0, Relaxed);
                        crate::overlay::finish_progress("裸装已加载完成");
                        crate::overlay::set_status(
                            "完整裸装已开启；再次点击“裸装”恢复之前的整套衣服",
                        );
                    } else {
                        crate::overlay::finish_progress("服装已应用");
                        crate::overlay::set_status("服装已应用；角色外观与当前选择保持一致");
                    }
                    say(format_args!(
                        "{} wears: C++ native loader applied the persistent clothing transaction",
                        self.name
                    ));
                } else {
                    crate::overlay::cancel_progress();
                    crate::overlay::set_status("服装任务已被更新的选择取代；当前外观保持不变");
                }
                true
            }
            crate::native_loader::RetryPoll::Expired { attempts } => {
                self.clear_merge_retry();
                let expired_naked = self.naked.swap(false, Relaxed);
                if expired_naked {
                    self.naked_retry.store(0, Relaxed);
                    release_naked_lower_tag();
                }
                crate::overlay::cancel_progress();
                crate::overlay::set_status(if expired_naked {
                    "裸装在 15 秒内未被游戏接受；已恢复状态，请保持角色可见后重试"
                } else {
                    "服装资源在 15 秒内未被游戏接受，已保留当前外观；请移动后重新选择"
                });
                say(format_args!(
                    "{} wears: C++ native loader exhausted its application window after {attempts} attempts",
                    self.name
                ));
                true
            }
            crate::native_loader::RetryPoll::Superseded => {
                self.clear_merge_retry();
                true
            }
            crate::native_loader::RetryPoll::Idle => false,
        }
    }

    /// Keep a already-validated panel transaction alive while the game temporarily cannot resolve
    /// the local ped's record. The captured pointer must still be the current local player, and
    /// `dress_pending_commit` still refuses a confirmed Jason owner. This removes the old 0.4-3 s
    /// wait without permitting a retry to migrate to a different character.
    fn service_due_verified_retry_during_unknown_owner(&self) -> bool {
        let player = local_player();
        if player == 0 {
            return false;
        }
        let pending_target = self.pending_outfit_commit.lock().ok().and_then(|pending| {
            pending
                .as_ref()
                .and_then(|pending| pending.commit.target_player)
        });
        if pending_target != Some(player) {
            return false;
        }
        let current_generation = self.model_generation_now();
        let current_outfit_generation = self.outfit_generation_now();
        let due = self.merge_redo.lock().ok().and_then(|mut redo| {
            let due = redo.as_ref().is_some_and(|retry| {
                retry.commit_expected
                    && retry.look != 0
                    && retry.model_generation == current_generation
                    && retry.outfit_generation == current_outfit_generation
                    && std::time::Instant::now() >= retry.due
            });
            due.then(|| redo.take()).flatten()
        });
        let Some(retry) = due else {
            return false;
        };
        if !self.composition_ready() {
            if let Ok(mut redo) = self.merge_redo.lock() {
                *redo = Some(LookRetry {
                    due: std::time::Instant::now() + MERGE_RETRY_DELAY,
                    ..retry
                });
            }
            return true;
        }
        match self.dress_pending_commit(
            retry.look,
            "the selected composed look, during the game's transient ped handoff",
        ) {
            DeferredDressOutcome::Applied => {
                crate::overlay::finish_progress("外观已应用");
                crate::overlay::set_status(format!(
                    "所选服装已应用；{} 的模型和发型保持不变",
                    self.selected_model_name()
                ));
            }
            DeferredDressOutcome::Refused if retry.attempts > 1 => {
                crate::overlay::update_progress(95, "正在等待游戏确认外观");
                if let Ok(mut redo) = self.merge_redo.lock() {
                    *redo = Some(LookRetry {
                        due: std::time::Instant::now() + MERGE_RETRY_DELAY,
                        attempts: retry.attempts - 1,
                        ..retry
                    });
                }
            }
            DeferredDressOutcome::Refused => {
                crate::overlay::cancel_progress();
                self.clear_pending_outfit_commit_for(
                    retry.look,
                    retry.model_generation,
                    retry.outfit_generation,
                );
            }
            DeferredDressOutcome::Superseded => {
                self.clear_pending_outfit_commit_for(
                    retry.look,
                    retry.model_generation,
                    retry.outfit_generation,
                );
            }
        }
        true
    }

    /// Commit the runtime baseline for a look the game accepted. Keeping every related field in
    /// one transaction is what prevents a visible default/preset from immediately composing the
    /// next choice around the previous outfit's hidden body, hair or garment layers.
    fn commit_outfit_runtime(&self, commit: &OutfitRuntimeCommit) -> bool {
        if commit.model_generation != 0
            && !self.generations_are_current(commit.model_generation, commit.outfit_generation)
        {
            say(format_args!(
                "{} wears: discarded stale runtime state for look {:#x}; a newer outfit or model request is active",
                self.name, commit.look
            ));
            return false;
        }
        if commit.wearing_pieces.is_some() {
            if let Some(pieces) = &commit.wearing_pieces {
                self.remember_visible_outfit_record(commit.look, pieces);
            }
        }
        if let Some(order) = &commit.model_order {
            self.remember_model_order(order);
        }
        if commit.merge_base.is_some() {
            if let Some(base) = &commit.merge_base {
                if let Ok(mut held) = self.merge_base.lock() {
                    *held = base.clone();
                }
            }
        }
        if commit.merge_appearance.is_some() {
            if let Some(appearance) = &commit.merge_appearance {
                if let Ok(mut held) = self.merge_appearance.lock() {
                    *held = appearance.clone();
                }
            }
            self.merge_appearance_ready.store(true, Relaxed);
        }
        if commit.model_appearance.is_some() {
            if let Some(appearance) = &commit.model_appearance {
                if let Ok(mut held) = self.model_appearance.lock() {
                    *held = appearance.clone();
                }
            }
        }
        if commit.game_outfit_appearance.is_some() {
            if let Some(appearance) = &commit.game_outfit_appearance {
                if let Ok(mut held) = self.game_outfit_appearance.lock() {
                    *held = appearance.clone();
                }
            }
        }
        if commit.record_game_outfit {
            if let Some(appearance) = &commit.merge_appearance {
                self.remember_game_outfit_layers(appearance, appearance);
            }
        }
        if let (Some(appearance), Some(candidates)) =
            (&commit.merge_appearance, &commit.game_outfit_candidates)
        {
            self.remember_game_outfit_layers(appearance, candidates);
        }
        if commit.clear_wardrobe_cache {
            self.clear_saved_outfit_cache();
        }
        if let Some((look, slot)) = commit.wardrobe_cache {
            self.wardrobe_look.store(look, Relaxed);
            self.wardrobe_look_slot.store(slot, Relaxed);
        }
        if commit.clear_naked_look {
            self.naked_look.store(0, Relaxed);
        }
        if let Some(skin_worn) = commit.skin_worn {
            self.skin_worn.store(skin_worn, Relaxed);
        }
        if let Some(model) = &commit.live_model {
            if let Ok(mut live) = self.live_models.lock() {
                live.retain(|entry| entry.id != model.id);
                if live.len() >= 16 {
                    live.remove(0);
                }
                live.push(model.clone());
            }
        } else {
            // Presets and native outfits change the selected model's current clothes without
            // recreating its complete body. Keep that model's cached composition in sync so a
            // later switch back restores its newest player-selected hair/make-up instead of the
            // native source hairstyle captured when the model was first applied.
            let selected_id = self.selected_model_id();
            if let Ok(mut live) = self.live_models.lock() {
                if let Some(entry) = live.iter_mut().find(|entry| entry.id == selected_id) {
                    if let Some(pieces) = &commit.wearing_pieces {
                        entry.pieces = pieces.clone();
                    }
                    if let Some(base) = &commit.merge_base {
                        entry.base = base.clone();
                    }
                    if let Some(appearance) = &commit.merge_appearance {
                        entry.appearance = appearance.clone();
                    }
                    if let Some(appearance) = &commit.model_appearance {
                        entry.model_baseline = appearance.clone();
                    }
                    entry.look = commit.look;
                    if let Some(filed) = mem::u32(commit.look + 4) {
                        entry.outfit_filed = filed;
                    }
                }
            }
        }
        if let Some(id) = &commit.confirm_live_model {
            self.publish_live_model_identity(id);
        }
        self.merge_current.store(commit.look, Relaxed);
        // This commit came from a dress the game accepted. Any different deferred transaction is
        // now older than the visible state and must not wake up later and replace it.
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            if pending
                .as_ref()
                .is_some_and(|pending| pending.commit.look != commit.look)
            {
                *pending = None;
            }
        }
        if let Ok(mut redo) = self.merge_redo.lock() {
            if redo.as_ref().is_some_and(|retry| {
                self.outfit_retry_is_current(retry) && retry.look != commit.look
            }) {
                *redo = None;
            }
        }
        if commit.mark_wardrobe_sync {
            self.mark_wardrobe_sync_needed();
        }
        true
    }

    /// Install deferred state only when both the model and outfit request that produced it are
    /// still current. A mismatched commit is discarded even if its dress call happened to win a
    /// race, because a newer user choice already owns the visible-state baseline.
    fn install_pending_outfit_commit(&self, look: usize) -> bool {
        let pending = {
            let Ok(mut pending) = self.pending_outfit_commit.lock() else {
                return false;
            };
            let current_model = self.model_generation_now();
            let current_outfit = self.outfit_generation_now();
            if pending.as_ref().is_some_and(|pending| {
                pending.model_generation != current_model
                    || pending.outfit_generation != current_outfit
                    || pending.patch_request_sequence.is_some_and(|sequence| {
                        sequence != self.patch_request_sequence.load(Relaxed)
                    })
            }) {
                // A stale transaction must not survive until a later model/outfit happens to
                // carry the same monotonic generation again.
                pending.take();
                return false;
            }
            if !pending.as_ref().is_some_and(|pending| {
                pending.commit.look == look
                    && pending.model_generation == current_model
                    && pending.outfit_generation == current_outfit
            }) {
                // Keep a newer transaction intact when an older accepted look reports back.
                return false;
            }
            pending.take()
        };
        let Some(pending) = pending else {
            return false;
        };
        if pending
            .patch_request_sequence
            .is_some_and(|sequence| sequence != self.patch_request_sequence.load(Relaxed))
        {
            return false;
        }
        if !self.commit_outfit_runtime(&pending.commit) {
            return false;
        }
        // Deferred transactions deliberately do not update the derived player baseline during
        // `dress_player`: doing so before ownership was verified let an older accepted look
        // survive a newer click. Install the complete commit first, then refresh the portable
        // outfit/model state from that same accepted look.
        if !self.naked.load(Relaxed) && !self.skin_worn.load(Relaxed) {
            self.remember_player_look(pending.commit.look as u64);
        }
        true
    }

    fn stable_look_buffer(buffer: &AtomicUsize) -> usize {
        let existing = buffer.load(Relaxed);
        if existing != 0 {
            return existing;
        }
        let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
        let pointer = fresh.as_ptr() as usize;
        buffer.store(pointer, Relaxed);
        pointer
    }

    fn merge_made_in_current_generation(&self, look: usize) -> bool {
        if look < 0x1_0000 {
            return false;
        }
        let (Some(id), Some(filed)) = (mem::u32(look), mem::u32(look.saturating_add(4))) else {
            return false;
        };
        self.merge_made_identity_in_current_generation(id, filed)
    }

    /// Match the first eight bytes copied out of a look. `merge_made_in_current_generation`
    /// receives a pointer and reads the game's record; callback paths usually receive those
    /// first eight bytes as a value, so they must not treat the value as another address.
    fn merge_made_matches_current_generation(&self, look: u64) -> bool {
        if look < 0x1_0000 {
            return false;
        }
        self.merge_made_identity_in_current_generation(look as u32, (look >> 32) as u32)
    }

    fn merge_made_identity_in_current_generation(&self, id: u32, filed: u32) -> bool {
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

    fn forget_invalid_composition(&self, signature: u64, look: usize) {
        if let Ok(mut made) = self.merge_by_pieces.lock() {
            made.retain(|(saved_signature, saved_look)| {
                *saved_signature != signature && *saved_look != look
            });
        }
        if let Ok(mut marks) = self.merge_made.lock() {
            marks.retain(|saved| saved.look != look);
        }
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.retain(|(saved_signature, _)| *saved_signature != signature);
            if failed.len() < MAX_MERGE_CACHE {
                failed.push((signature, std::time::Instant::now()));
            }
        }
    }

    /// A composer can return a pointer that the game will never register as a readable look.
    /// Keeping that pointer behind a deferred commit wedges the live-model target and blocks the
    /// panel for minutes. Release the owned composer state immediately and let the normal retry
    /// path allocate a fresh composition instead.
    fn release_unreadable_composition(&self, look: usize) {
        let held = self.merge_states.lock().ok().and_then(|mut states| {
            states
                .iter()
                .position(|state| state.look_ptr() == look)
                .map(|position| states.remove(position))
        });
        if let Some(held) = held {
            let c = composer();
            unsafe {
                (c.lock)(c.the_lock);
                (c.clear)(held.state);
                (c.release)(held.state);
                (c.unlock)(c.the_lock);
            }
        }
        self.invalidate_released_composition_ptr(look);
    }

    /// Remove every remaining reference to a composer address that has just been released.
    /// The game reuses composer allocations, so leaving one retry/cache/pending pointer behind can
    /// make a later composition inherit an unrelated model's clothing at the same address.
    fn invalidate_released_composition_ptr(&self, look: usize) {
        if let Ok(mut made) = self.merge_made.lock() {
            made.retain(|saved| saved.look != look);
        }
        if let Ok(mut made) = self.merge_by_pieces.lock() {
            made.retain(|(_, saved)| *saved != look);
        }
        if let Ok(mut live) = self.live_models.lock() {
            live.retain(|entry| entry.look != look);
        }
        if let Ok(mut pending) = self.pending_compositions.lock() {
            pending.retain(|entry| entry.look != look);
        }
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            if pending
                .as_ref()
                .is_some_and(|pending| pending.commit.look == look)
            {
                *pending = None;
            }
        }
        if let Ok(mut redo) = self.merge_redo.lock() {
            if redo.as_ref().is_some_and(|retry| retry.look == look) {
                *redo = None;
            }
        }
        if self.merge_current.load(Relaxed) == look {
            self.merge_current.store(0, Relaxed);
        }
        if self.wardrobe_look.load(Relaxed) == look {
            self.wardrobe_look.store(0, Relaxed);
            self.wardrobe_look_slot.store(0, Relaxed);
        }
        if self.naked_look.load(Relaxed) == look {
            self.naked_look.store(0, Relaxed);
        }
        if let Ok(mut explicit) = self.explicit_native_look.lock() {
            if explicit.as_ref().is_some_and(|(held, _, _)| *held == look) {
                *explicit = None;
            }
        }
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            if pending
                .as_ref()
                .is_some_and(|pending| pending.composed_look == Some(look as u64))
            {
                if let Some(pending) = pending.as_mut() {
                    pending.composed_look = None;
                }
            }
        }
        if let Ok(mut local) = self.local_reapply_mark.lock() {
            local.take_if(|(marked, _, _)| *marked == look);
        }
        crate::native_loader::cancel_retry_source(look);
    }

    /// Addresses that are still owned by a live look, pending commit, wardrobe transaction, pending
    /// model registration or C++ apply worker must never be evicted from the composer pool.
    fn protected_composition_ptrs(&self) -> Vec<usize> {
        let mut pointers = vec![
            self.merge_current.load(Relaxed),
            self.look.load(Relaxed),
            self.body_look.load(Relaxed),
            self.wardrobe_look.load(Relaxed),
            self.naked_look.load(Relaxed),
        ];
        if let Ok(pending) = self.pending_outfit_commit.lock() {
            if let Some(pending) = pending.as_ref() {
                pointers.push(pending.commit.look);
            }
        }
        if let Ok(redo) = self.merge_redo.lock() {
            if let Some(retry) = redo.as_ref() {
                pointers.push(retry.look);
            }
        }
        if let Ok(pending) = self.pending_compositions.lock() {
            pointers.extend(pending.iter().map(|entry| entry.look));
        }
        if let Ok(pending) = self.wardrobe_pending.lock() {
            if let Some(look) = pending
                .as_ref()
                .and_then(|pending| pending.composed_look)
                .and_then(|look| usize::try_from(look).ok())
            {
                pointers.push(look);
            }
        }
        let native = crate::native_loader::retry_source_look();
        if native != 0 {
            pointers.push(native);
        }
        pointers.retain(|look| *look >= 0x1_0000);
        pointers.sort_unstable();
        pointers.dedup();
        pointers
    }

    /// A full composer-pool reset happened after a session/model generation change. No pointer
    /// from the old pool may survive in a pending transaction or worker.
    fn forget_all_composer_pointers_after_reset(&self) {
        if let Ok(mut pending) = self.pending_compositions.lock() {
            pending.clear();
        }
        self.clear_pending_outfit_commit();
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            if let Some(pending) = pending.as_mut() {
                pending.composed_look = None;
            }
        }
        if let Ok(mut local) = self.local_reapply_mark.lock() {
            *local = None;
        }
        self.merge_current.store(0, Relaxed);
        self.wardrobe_look.store(0, Relaxed);
        self.wardrobe_look_slot.store(0, Relaxed);
        self.naked_look.store(0, Relaxed);
        crate::native_loader::cancel_all_retries();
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
        if redo
            .as_ref()
            .is_some_and(|retry| self.outfit_retry_is_current(retry))
        {
            return false;
        }
        let Ok(mut mark) = self.local_reapply_mark.lock() else {
            return false;
        };
        if *mark == Some((look, generation, request_key)) {
            return false;
        }
        *mark = Some((look, generation, request_key));
        *redo = Some(LookRetry {
            look,
            due: std::time::Instant::now() + delay,
            attempts,
            model_generation: generation,
            outfit_generation: self.outfit_generation_now(),
            commit_expected: false,
        });
        true
    }

    fn has_pending_local_reapply_for(&self, request_key: u64) -> bool {
        let current_generation = self.model_generation_now();
        let Ok(redo) = self.merge_redo.lock() else {
            return false;
        };
        let Some(LookRetry {
            look: pending_look,
            model_generation,
            outfit_generation,
            ..
        }) = *redo
        else {
            return false;
        };
        self.local_reapply_mark.lock().ok().is_some_and(|mark| {
            mark.is_some_and(|(look, generation, marked_request)| {
                look == pending_look
                    && generation == current_generation
                    && model_generation == current_generation
                    && outfit_generation == self.outfit_generation_now()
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
            if let Ok(mut armed) = self.wardrobe_sync_armed_at.lock() {
                *armed = Some(std::time::Instant::now());
            }
        }
    }

    fn wardrobe_sync_entry_is_fresh(&self) -> bool {
        if !self.wardrobe_sync_needed.load(Relaxed) {
            return false;
        }
        self.wardrobe_sync_armed_at
            .lock()
            .ok()
            .is_some_and(|armed| {
                armed.is_some_and(|when| {
                    std::time::Instant::now().saturating_duration_since(when)
                        < WARDROBE_ENTRY_SYNC_TTL
                })
            })
    }

    /// Arm a very short navigation gate for the first native wardrobe records after a panel,
    /// preset or startup outfit selected in the world. Both paths produce the same symptom: the
    /// correct world outfit is visible, but the wardrobe's first two complete records belong to
    /// its own menu transition and must not replace it.
    fn remember_explicit_native_look(&self, look: usize) {
        self.remember_explicit_native_look_at(look, std::time::Instant::now());
    }

    fn remember_explicit_native_look_at(&self, look: usize, now: std::time::Instant) {
        if look < 0x1_0000 {
            return;
        }
        if let Ok(mut held) = self.explicit_native_look.lock() {
            *held = Some((
                look,
                now + EXPLICIT_NATIVE_LOOK_TTL,
                self.model_generation_now(),
            ));
        }
    }

    fn clear_explicit_native_look(&self) {
        if let Ok(mut held) = self.explicit_native_look.lock() {
            *held = None;
        }
    }

    fn current_explicit_native_look(&self) -> Option<usize> {
        let mut held = self.explicit_native_look.lock().ok()?;
        let (look, expires, generation) = *held.as_ref()?;
        if std::time::Instant::now() >= expires || generation != self.model_generation_now() {
            *held = None;
            return None;
        }
        Some(look)
    }

    fn arm_wardrobe_entry_guard(&self) {
        if self.index != 0 {
            return;
        }
        let now = std::time::Instant::now();
        if let Ok(mut state) = self.wardrobe_raw_state.lock() {
            if state.entry_guard_until.is_some_and(|until| now < until) {
                return;
            }
            state.entry_guard_left = WARDROBE_ENTRY_GUARD_RECORDS;
            state.entry_guard_until = Some(now + WARDROBE_ENTRY_GUARD_TTL);
        }
    }

    /// Keep an automatic wardrobe navigation record hidden. The first record establishes the
    /// native base, the second prevents the selection page from applying another intermediate
    /// outfit. This runs before either the pass-through or the native-burst queue, so the world
    /// outfit remains visible for both stages.
    fn hold_wardrobe_entry_record(&self, pieces: &[(u32, u32)]) -> bool {
        if self.index != 0 {
            return false;
        }
        let startup_pending = self
            .startup_settle_due
            .lock()
            .is_ok_and(|due| due.is_some());
        // The old entry-sync marker was only consumed by the later, body-less wardrobe record.
        // Complete fixed-model navigation records therefore bypassed it and visibly replaced the
        // correct panel outfit before the marker had a chance to run. Arm the two-record gate here,
        // while leaving the marker itself intact for the first real body-less selection.
        let sync_pending = self.wardrobe_sync_entry_is_fresh()
            && self
                .wardrobe_raw_state
                .lock()
                .is_ok_and(|state| state.entry.is_none());
        if startup_pending || sync_pending {
            self.arm_wardrobe_entry_guard();
            if startup_pending {
                self.finish_startup_settle();
            }
            self.clear_wardrobe_retry();
        }
        let base = self
            .merge_base
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        let appearance = self
            .merge_appearance
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        let presentation = self.known_model_presentation(&base, &appearance);
        let layers = raw_wardrobe_layers(pieces, &presentation);
        let now = std::time::Instant::now();
        let mut state = match self.wardrobe_raw_state.lock() {
            Ok(state) => state,
            Err(_) => return false,
        };
        if state.entry_guard_left == 0 || !state.entry_guard_until.is_some_and(|until| now < until)
        {
            state.entry_guard_left = 0;
            state.entry_guard_until = None;
            return false;
        }
        if state.entry.is_none() {
            state.entry = Some(layers.clone());
            state.entry_pieces = Some(pieces.to_vec());
        }
        state.previous = Some(layers.clone());
        state.previous_pieces = Some(pieces.to_vec());
        state.entry_guard_left -= 1;
        if state.entry_guard_left == 0 {
            state.entry_guard_until = None;
        }
        drop(state);
        say(format_args!(
            "{} wears: native wardrobe navigation record {} was kept off the ped; the correct world outfit stays visible",
            self.name,
            shown(&layers.clothing)
        ));
        true
    }

    fn take_wardrobe_sync_entry(&self) -> bool {
        let armed = self.wardrobe_sync_needed.swap(false, Relaxed);
        let when = self
            .wardrobe_sync_armed_at
            .lock()
            .ok()
            .and_then(|mut armed| armed.take());
        let fresh = armed
            && when.is_some_and(|when| {
                std::time::Instant::now().saturating_duration_since(when) < WARDROBE_ENTRY_SYNC_TTL
            });
        if armed && !fresh {
            if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                *state = WardrobeRawState::default();
            }
        }
        fresh
    }

    fn clear_wardrobe_request_state(&self) {
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            *pending = None;
        }
        if let Ok(mut state) = self.wardrobe_raw_state.lock() {
            *state = WardrobeRawState::default();
        }
        self.wardrobe_sync_needed.store(false, Relaxed);
        if let Ok(mut armed) = self.wardrobe_sync_armed_at.lock() {
            *armed = None;
        }
    }

    /// A panel/model action starts a new transaction. A Wear input captured for the native
    /// wardrobe before that click must not leak into it and make the first delayed game echo look
    /// like a fresh native confirmation.
    fn clear_wardrobe_confirmation(&self) {
        if let Ok(mut confirm) = self.wardrobe_confirm_at.lock() {
            *confirm = None;
        }
        if let Ok(mut burst) = self.wardrobe_burst_until.lock() {
            *burst = None;
        }
        self.wardrobe_confirm_extended.store(false, Relaxed);
    }

    fn clear_pending_wardrobe_request(&self) {
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            *pending = None;
        }
    }

    fn clear_patch_retry(&self) {
        self.next_patch_request_sequence();
        let previous = self
            .patch_retry
            .lock()
            .ok()
            .and_then(|mut pending| pending.take());
        if let Some(previous) = previous {
            self.discard_patch_retry_state(&previous);
        }
    }

    #[cfg(test)]
    fn queue_patch_retry(
        &self,
        patch: OutfitPatch,
        incoming_outfit: Option<Pieces>,
        transient_store_preview: bool,
        store_snapshot: Option<MutableOutfitSnapshot>,
        delay: std::time::Duration,
        attempts: u8,
    ) -> bool {
        let model_generation = self.model_generation_now();
        let outfit_generation = self.outfit_generation_now();
        self.queue_patch_retry_for(
            patch,
            incoming_outfit,
            transient_store_preview,
            store_snapshot,
            delay,
            attempts,
            model_generation,
            outfit_generation,
        )
    }

    fn queue_patch_retry_for(
        &self,
        patch: OutfitPatch,
        incoming_outfit: Option<Pieces>,
        transient_store_preview: bool,
        store_snapshot: Option<MutableOutfitSnapshot>,
        delay: std::time::Duration,
        attempts: u8,
        model_generation: u64,
        outfit_generation: u64,
    ) -> bool {
        if attempts == 0 {
            return false;
        }
        // A composition can finish after a newer model/clothing click. Do not let that older
        // request clear the newer deferred commit or replace its retry while queueing itself.
        if !self.generations_are_current(model_generation, outfit_generation) {
            return false;
        }
        // A patch retry owns the next commit. Any orphaned commit from an abandoned transition
        // must not remain eligible while this newer retry is waiting for its files.
        self.clear_pending_outfit_commit();
        self.clear_merge_retry();
        self.clear_pending_wardrobe_request();
        if let Ok(mut current) = self.transient_store_look.lock() {
            *current = None;
        }
        let request_sequence = self.next_patch_request_sequence();
        let retry = OutfitPatchRetry {
            patch,
            incoming_outfit,
            transient_store_preview,
            store_snapshot,
            owner_pieces: self.visible_patch_owner_pieces(),
            due: std::time::Instant::now() + delay,
            attempts,
            request_sequence,
            model_generation,
            outfit_generation,
        };
        let previous = match self.patch_retry.lock() {
            Ok(mut pending) => pending.replace(retry),
            Err(_) => return false,
        };
        // Replacing an older retry must release its pending commit and store-preview ownership
        // before the newer transaction can complete. Otherwise a commit from an abandoned choice
        // can survive under the same generations and become visible after the new outfit works.
        if let Some(previous) = previous {
            self.discard_patch_retry_state(&previous);
        }
        true
    }

    fn take_due_patch_retry(&self) -> Option<OutfitPatchRetry> {
        let mut pending = self.patch_retry.lock().ok()?;
        if pending
            .as_ref()
            .is_some_and(|retry| std::time::Instant::now() >= retry.due)
        {
            pending.take()
        } else {
            None
        }
    }

    fn discard_patch_retry_state(&self, pending: &OutfitPatchRetry) {
        self.clear_pending_outfit_commit_for_patch_request(pending.request_sequence);
        if pending.transient_store_preview {
            if let Ok(mut current) = self.transient_store_look.lock() {
                if current.is_some_and(
                    |(_, model_generation, outfit_generation, request_sequence)| {
                        model_generation == pending.model_generation
                            && outfit_generation == pending.outfit_generation
                            && request_sequence == Some(pending.request_sequence)
                    },
                ) {
                    *current = None;
                }
            }
        }
    }

    fn requeue_patch_retry(&self, mut pending: OutfitPatchRetry, delay: std::time::Duration) {
        if !self.patch_retry_is_current(&pending) {
            self.discard_patch_retry_state(&pending);
            return;
        }
        if pending.attempts <= 1 {
            self.discard_patch_retry_state(&pending);
            return;
        }
        pending.attempts -= 1;
        pending.due = std::time::Instant::now() + delay;
        let mut pending = Some(pending);
        if let Ok(mut slot) = self.patch_retry.lock() {
            if slot.is_none() {
                *slot = pending.take();
            }
        }
        if let Some(pending) = pending {
            self.discard_patch_retry_state(&pending);
        }
    }

    fn finish_patch_retry(&self, mut pending: OutfitPatchRetry) -> bool {
        if !self.patch_retry_is_current(&pending) {
            self.discard_patch_retry_state(&pending);
            return false;
        }
        if self.naked.load(Relaxed) || settings::restore() {
            self.discard_patch_retry_state(&pending);
            return false;
        }
        let current_owner = self.visible_patch_owner_pieces();
        let owner_matches =
            patch_retry_owner_matches(pending.owner_pieces.as_ref(), current_owner.as_ref());
        if !owner_matches {
            self.discard_patch_retry_state(&pending);
            say(format_args!(
                "{} wears: dropped a stale shop/wardrobe retry because the visible outfit changed before it completed",
                self.name
            ));
            return false;
        }
        if current_owner.is_none() {
            self.requeue_patch_retry(pending, MERGE_RETRY_DELAY);
            return false;
        }
        let applied = self.apply_outfit_patch_to_current_for(
            pending.patch.clone(),
            pending.incoming_outfit.as_ref(),
            true,
            pending.transient_store_preview,
            Some(pending.request_sequence),
            pending.model_generation,
            pending.outfit_generation,
        );
        let (look, reset_generations) = match applied {
            PatchApplication::Composed(look) => (look, false),
            PatchApplication::ComposedAfterReset(look) => (look, true),
            PatchApplication::Unchanged(_) | PatchApplication::Superseded(_) => {
                self.requeue_patch_retry(pending, MERGE_RETRY_DELAY);
                return false;
            }
        };
        if reset_generations {
            self.adopt_patch_retry_after_reset(&mut pending);
        }
        if !self.patch_retry_is_current(&pending) {
            self.discard_patch_retry_state(&pending);
            say(format_args!(
                "{} wears: dropped a composed shop/wardrobe retry because a newer choice arrived while it was building",
                self.name
            ));
            return false;
        }
        match self.dress_pending_commit(
            look as usize,
            "the selected shop outfit after its files finished loading",
        ) {
            DeferredDressOutcome::Applied => {}
            DeferredDressOutcome::Refused => {
                self.requeue_patch_retry(pending, MERGE_RETRY_DELAY);
                return false;
            }
            DeferredDressOutcome::Superseded => {
                self.discard_patch_retry_state(&pending);
                return false;
            }
        }
        if let Some(mut snapshot) = pending.store_snapshot {
            snapshot.store_preview = true;
            if let Ok(mut history) = self.game_outfit_history.lock() {
                history.remember(
                    snapshot,
                    pending.model_generation,
                    std::time::Instant::now(),
                );
            }
        }
        say(format_args!(
            "{} wears: the selected shop outfit completed after {} automatic retries",
            self.name,
            u32::from(GUEST_MERGE_RETRIES.saturating_sub(pending.attempts - 1))
        ));
        true
    }

    /// Copy a native look into one of a small ring of owned 16-byte records. The game only needs
    /// the bytes for the synchronous dress transaction; keeping a ring avoids both a dangling
    /// stack pointer and the previous one-allocation-per-Apply leak.
    fn stable_native_passthrough_look(&self, bytes: [u8; 16]) -> Option<usize> {
        let mut looks = self.native_passthrough_looks.lock().ok()?;
        if looks.len() < NATIVE_PASSTHROUGH_LOOKS {
            looks.push(Box::new(bytes));
            return looks.last().map(|look| look.as_ptr() as usize);
        }
        let index = self.native_passthrough_cursor.fetch_add(1, Relaxed) % looks.len();
        looks[index].copy_from_slice(&bytes);
        Some(looks[index].as_ptr() as usize)
    }

    fn stable_native_passthrough_look_from(&self, appearance: u64) -> Option<usize> {
        if appearance < 0x1_0000 {
            return None;
        }
        let mut bytes = [0u8; 16];
        if !mem::bytes(appearance as usize, &mut bytes) {
            return None;
        }
        self.stable_native_passthrough_look(bytes)
    }

    /// Keep one stable source-look buffer per fixed/custom model. Repeated panel prefetches and
    /// model switches used to allocate a fresh `Box::leak` on every call. Reusing the slot by
    /// model id bounds this to the ten selectable entries and keeps the address stable for the
    /// synchronous loader call.
    fn stable_model_source_look(&self, id: &str, bytes: [u8; 16]) -> Option<usize> {
        let mut looks = self.model_source_looks.lock().ok()?;
        if let Some((_, held)) = looks.iter_mut().find(|(key, _)| key == id) {
            held.copy_from_slice(&bytes);
            return Some(held.as_ptr() as usize);
        }
        if looks.len() >= 16 {
            looks.remove(0);
        }
        looks.push((id.to_string(), Box::new(bytes)));
        looks.last().map(|(_, held)| held.as_ptr() as usize)
    }

    fn claim_model_source_files_request(&self, model_number: u32, look: [u8; 16]) -> bool {
        let Ok(mut requested) = self.model_source_files_requested.lock() else {
            return true;
        };
        if requested
            .iter()
            .any(|(number, prior)| *number == model_number && *prior == look)
        {
            return false;
        }
        requested.push((model_number, look));
        true
    }

    fn ask_model_files_once(&self, model_number: u32, look: [u8; 16], pointer: usize) {
        if self.claim_model_source_files_request(model_number, look) {
            ask_files(model_number, pointer);
        }
    }

    /// Load an original Lucia wardrobe look's exact source files once per world session. The
    /// selected replacement/custom model can be resident while a hairstyle from an older wardrobe
    /// look is not; composing immediately then produces a valid body and outfit with no hair.
    /// The loader writes through the look pointer, so use a private copy instead of mutating the
    /// game's transient outfit record.
    fn request_original_outfit_files_once(&self, appearance: u64) -> Option<[u8; 16]> {
        let model_number = self.number.load(Relaxed) as u32;
        let mut look = [0u8; 16];
        if appearance < 0x1_0000 || !mem::bytes(appearance as usize, &mut look) {
            return None;
        }
        if model_number != NO_MODEL {
            // Only the 12-byte identity participates in the look. Normalize the unused tail so a
            // repeated record cannot trigger a second LOAD_LOOK call for the same outfit.
            let mut ledger_look = look;
            ledger_look[12..].fill(0);
            if self.claim_model_source_files_request(model_number, ledger_look) {
                ask_files(model_number, look.as_mut_ptr() as usize);
            }
        }
        // The selected replacement model may already be resident while Lucia's source wardrobe
        // outfit is only a transient look pointer. Retain Lucia's exact model+outfit as well;
        // otherwise the composer can emit a look whose archive lookup never becomes readable.
        let mut held_natively = false;
        if crate::native_loader::available() {
            let held = crate::native_loader::hold_look(LUCIA_KEY, &look);
            let held = if held.code == 0 {
                held
            } else {
                crate::native_loader::hold_all_outfits(LUCIA_KEY)
            };
            held_natively = held.code == 0 && held.held_for_model != 0;
        }
        if !held_natively {
            hold_game_outfit(LUCIA_KEY, GameOutfitHoldKind::OriginalSource, Some(&look));
        }
        look[12..].fill(0);
        Some(look)
    }

    fn cached_model_source_pieces(
        &self,
        id: &str,
        model_number: u32,
        model_filed: u32,
        look: [u8; 16],
    ) -> Option<Pieces> {
        self.model_source_compositions
            .lock()
            .ok()?
            .iter()
            .find(|entry| {
                entry.id == id
                    && entry.model_number == model_number
                    && entry.model_filed == model_filed
                    && entry.look == look
            })
            .map(|entry| entry.pieces.clone())
    }

    fn remember_model_source_pieces(
        &self,
        id: &str,
        model_number: u32,
        model_filed: u32,
        look: [u8; 16],
        pieces: &Pieces,
    ) {
        let Ok(mut cache) = self.model_source_compositions.lock() else {
            return;
        };
        cache.retain(|entry| entry.id != id);
        cache.push(ModelSourceComposition {
            id: id.to_string(),
            model_number,
            model_filed,
            look,
            pieces: pieces.clone(),
        });
    }

    fn queue_wardrobe_request(&self, id: u32, filed: u32, pieces: &[(u32, u32)], look: u64) {
        let generation = self.model_generation_now();
        let current_outfit_generation = self.outfit_generation_now();
        let confirmation_at = self.wardrobe_confirm_at();
        let confirmation_lead = self.wardrobe_confirmation_lead(pieces);
        let mut look_bytes = [0u8; 16];
        let _ = mem::bytes(look as usize, &mut look_bytes);
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            let now = std::time::Instant::now();
            match pending.as_mut() {
                Some(existing)
                    if existing.generation == generation
                        && existing.outfit_generation == current_outfit_generation =>
                {
                    let new_confirm = confirmation_at.filter(|confirm_at| {
                        wardrobe_confirm_matches_with_lead(
                            existing.first_seen,
                            *confirm_at,
                            self.wardrobe_confirmation_lead(&existing.pieces),
                        ) && existing.last_deferred_confirm != Some(*confirm_at)
                            && confirm_at.saturating_duration_since(existing.first_seen)
                                > std::time::Duration::from_millis(32)
                    });
                    // The native wardrobe often reports a complete outfit first and then emits a
                    // shorter intermediate record while the same confirmation is still settling.
                    // Keeping that shorter record removed tops, trousers or accessories and made
                    // the player press Apply repeatedly. A genuinely new click is identified by a
                    // new confirmation edge and is still allowed to remove clothes.
                    let ignore_shorter_echo = new_confirm.is_none()
                        && wardrobe_pieces_are_strict_subset(pieces, &existing.pieces);
                    if !ignore_shorter_echo {
                        let same_candidate = existing.id == id
                            && existing.filed == filed
                            && existing.pieces == pieces
                            && existing.look_bytes[..12] == look_bytes[..12];
                        // After the short multi-stage burst has settled, another native record is
                        // a new preview the player selected, not another stage of the old one.
                        // Start its idle lifetime now so a preview inspected for several seconds
                        // remains eligible for the Apply press that follows.
                        let fresh_unconfirmed_preview = new_confirm.is_none()
                            && confirmation_at.is_none()
                            && existing.last_deferred_confirm.is_none()
                            && now.saturating_duration_since(existing.first_seen)
                                >= WARDROBE_REQUEST_SETTLE_DELAY;
                        // A later stage of the same Apply burst replaces the visible result but
                        // keeps the first stage as the clean native base used for delta detection.
                        //
                        // Do not move `due` forward here. The store/wardrobe can keep emitting
                        // intermediate looks while the player scrolls or clicks repeatedly;
                        // resetting the timer on every stage starved the final request
                        // indefinitely and made a confirmed item appear to do nothing until the
                        // player stopped interacting.
                        if fresh_unconfirmed_preview && !same_candidate {
                            existing.first_pieces = pieces.to_vec();
                            existing.first_seen = now;
                            existing.due = now + WARDROBE_REQUEST_SETTLE_DELAY;
                            existing.last_deferred_confirm = None;
                            existing.confirmed_at = None;
                        } else if new_confirm.is_some() {
                            existing.first_pieces = pieces.to_vec();
                            // The player has already pressed Wear. Do not add the preview-only
                            // coalescing delay to an explicit action; process it on the next game
                            // tick while still letting later burst records refine the candidate.
                            existing.due = now;
                            existing.last_deferred_confirm = new_confirm;
                            if existing.confirmed_at.is_none() {
                                existing.confirmed_at = new_confirm;
                            }
                        }
                        existing.id = id;
                        existing.filed = filed;
                        existing.pieces = pieces.to_vec();
                        existing.look_bytes = look_bytes;
                        if !same_candidate {
                            existing.candidate_changed_at = now;
                            existing.warmup = WardrobeWarmup::Untried;
                        }
                        existing.composed_look = None;
                        existing.attempts = ORIGINAL_CLOTHES_RETRIES;
                    }
                }
                _ => {
                    let outfit_generation = self.advance_outfit_generation();
                    // A new native wardrobe transaction supersedes any deferred panel/shop
                    // commit from the previous outfit generation. Leaving that stale commit in
                    // place made the first accepted wardrobe echo look like a conflicting
                    // transaction, so its baseline was not recorded until another Apply.
                    self.clear_pending_outfit_commit();
                    let first_seen = now;
                    let deferred_confirm = confirmation_at.filter(|confirm_at| {
                        wardrobe_confirm_matches_with_lead(
                            first_seen,
                            *confirm_at,
                            confirmation_lead,
                        )
                    });
                    *pending = Some(WardrobePending {
                        first_pieces: pieces.to_vec(),
                        id,
                        filed,
                        pieces: pieces.to_vec(),
                        look_bytes,
                        first_seen,
                        confirmed: false,
                        confirmed_at: deferred_confirm,
                        candidate_changed_at: now,
                        warmup: WardrobeWarmup::Untried,
                        last_deferred_confirm: deferred_confirm,
                        composed_look: None,
                        due: if deferred_confirm.is_some() {
                            now
                        } else {
                            now + WARDROBE_REQUEST_SETTLE_DELAY
                        },
                        generation,
                        outfit_generation,
                        attempts: ORIGINAL_CLOTHES_RETRIES,
                    });
                }
            }
        }
        // The native wardrobe's next stage supersedes every delayed replay of an earlier stage.
        self.clear_merge_retry();
        // A settled native wardrobe stage is a newer explicit outfit transaction than a previous
        // original-Lucia rebuild. Without this, the older rebuild could wake up after the wardrobe
        // commit and visibly replace the garment the player just selected.
        self.clear_original_clothes_retry();
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
    }

    fn record_wardrobe_confirm(&self) {
        if self.index != 0 {
            return;
        }
        let now = std::time::Instant::now();
        let previous_confirm = self.wardrobe_confirm_at();
        if previous_confirm.is_some_and(|previous| {
            now.saturating_duration_since(previous) < std::time::Duration::from_millis(40)
        }) {
            return;
        }
        let had_previous_confirm = previous_confirm.is_some();
        let pending_preview = self.has_pending_wardrobe_request();
        let (pending_confirmed, reusable_pending_look) = self
            .wardrobe_pending
            .lock()
            .ok()
            .and_then(|pending| {
                pending.as_ref().map(|request| {
                    (
                        request.confirmed,
                        request
                            .composed_look
                            .and_then(|look| usize::try_from(look).ok()),
                    )
                })
            })
            .unwrap_or((false, None));
        // A new explicit Wear click is the latest-wins transaction. Cancel older transition and
        // wardrobe retries now; keep only a pending commit for this exact candidate so an already
        // composed outfit can bind immediately instead of being rebuilt.
        let replacement_outfit_generation =
            (pending_preview || had_previous_confirm).then(|| self.advance_outfit_generation());
        self.supersede_older_wardrobe_work(reusable_pending_look);
        if let Some(outfit_generation) = replacement_outfit_generation {
            if let Ok(mut pending) = self.wardrobe_pending.lock() {
                if let Some(pending) = pending.as_mut() {
                    pending.outfit_generation = outfit_generation;
                }
            }
            // A retained composed look belongs to the confirmed preview, so re-stamp its commit
            // with the replacement generation after older in-flight work was invalidated.
            if reusable_pending_look.is_some() {
                if let Ok(mut pending) = self.pending_outfit_commit.lock() {
                    if let Some(pending) = pending.as_mut() {
                        pending.outfit_generation = outfit_generation;
                        pending.commit.outfit_generation = outfit_generation;
                    }
                }
            }
        }
        self.wardrobe_confirm_extended
            .store(pending_confirmed || had_previous_confirm, Relaxed);
        if let Ok(mut burst) = self.wardrobe_burst_until.lock() {
            *burst = None;
        }
        if let Ok(mut confirm) = self.wardrobe_confirm_at.lock() {
            *confirm = Some(now);
        }
        let bound_pending_preview = self.defer_wardrobe_request_after_confirm(now);
        if bound_pending_preview {
            say(format_args!(
                "{} wears: native wardrobe Apply input bound to the current preview; applying it immediately",
                self.name
            ));
        } else if pending_preview {
            say(format_args!(
                "{} wears: native wardrobe Apply input captured, but the pending preview was outside the confirmation window",
                self.name
            ));
        }
    }

    /// Bind one physical Wear/Apply edge to one native wardrobe candidate. Without consuming the
    /// edge, its lead could confirm several later records and visibly apply intermediate outfits
    /// while the wardrobe was still flushing its selection stages.
    #[cfg(test)]
    fn consume_wardrobe_confirm_with_lead(
        &self,
        first_seen: std::time::Instant,
        lead: std::time::Duration,
    ) {
        if let Ok(mut confirm) = self.wardrobe_confirm_at.lock() {
            if confirm.is_some_and(|at| wardrobe_confirm_matches_with_lead(first_seen, at, lead)) {
                *confirm = None;
                self.wardrobe_confirm_extended.store(false, Relaxed);
                if let Ok(mut burst) = self.wardrobe_burst_until.lock() {
                    *burst = None;
                }
            }
        }
    }

    fn consume_wardrobe_confirmation_at(
        &self,
        used: Option<std::time::Instant>,
        burst_window: std::time::Duration,
    ) {
        let Some(used) = used else {
            return;
        };
        if let Ok(mut confirm) = self.wardrobe_confirm_at.lock() {
            if *confirm == Some(used) {
                if burst_window.is_zero()
                    || std::time::Instant::now().saturating_duration_since(used) > burst_window
                {
                    *confirm = None;
                    self.wardrobe_confirm_extended.store(false, Relaxed);
                    if let Ok(mut burst) = self.wardrobe_burst_until.lock() {
                        *burst = None;
                    }
                } else if let Ok(mut burst) = self.wardrobe_burst_until.lock() {
                    *burst = Some(std::time::Instant::now() + burst_window);
                }
            }
        }
    }

    fn wardrobe_confirmation_lead(&self, pieces: &[(u32, u32)]) -> std::time::Duration {
        if self.wardrobe_confirm_extended.load(Relaxed) {
            return WARDROBE_DELAYED_STAGE_CONFIRM_LEAD;
        }
        let selected_id = self.selected_model_id();
        let small_item = self
            .wardrobe_raw_state
            .lock()
            .ok()
            .and_then(|state| state.previous_pieces.clone())
            .is_some_and(|previous| {
                wardrobe_record_is_small_item_change(&previous, pieces, selected_id, &[])
            });
        if small_item {
            WARDROBE_SMALL_ITEM_CONFIRM_LEAD
        } else {
            WARDROBE_CONFIRM_LEAD
        }
    }

    fn wardrobe_confirm_at(&self) -> Option<std::time::Instant> {
        let mut confirm = self.wardrobe_confirm_at.lock().ok()?;
        let value = (*confirm)?;
        if let Ok(mut burst) = self.wardrobe_burst_until.lock() {
            if burst.is_some_and(|until| std::time::Instant::now() > until) {
                *confirm = None;
                *burst = None;
                self.wardrobe_confirm_extended.store(false, Relaxed);
                return None;
            }
        }
        Some(value)
    }

    /// A frontend Apply click can precede its final native wardrobe record. Keep the coalesced
    /// request alive briefly so that record, rather than the preceding partial stage, is installed.
    fn defer_wardrobe_request_after_confirm(&self, confirm_at: std::time::Instant) -> bool {
        let Ok(mut pending) = self.wardrobe_pending.lock() else {
            return false;
        };
        let Some(pending) = pending.as_mut() else {
            return false;
        };
        let confirmation_lead = self.wardrobe_confirmation_lead(&pending.pieces);
        if !wardrobe_confirm_matches_with_lead(pending.first_seen, confirm_at, confirmation_lead)
            || pending.last_deferred_confirm == Some(confirm_at)
        {
            return false;
        }
        // An explicit Wear edge is actionable immediately. The settle window is only for
        // choosing a preview before the player has confirmed it.
        pending.due = confirm_at;
        pending.attempts = ORIGINAL_CLOTHES_RETRIES;
        pending.last_deferred_confirm = Some(confirm_at);
        if pending.confirmed_at.is_none() {
            pending.confirmed_at = Some(confirm_at);
        }
        true
    }

    fn wardrobe_confirm_matches_with_lead(
        &self,
        first_seen: std::time::Instant,
        lead: std::time::Duration,
    ) -> bool {
        self.wardrobe_confirm_at()
            .is_some_and(|confirm| wardrobe_confirm_matches_with_lead(first_seen, confirm, lead))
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
        if pending.generation != self.model_generation_now()
            || pending.outfit_generation != self.outfit_generation_now()
        {
            return;
        }
        if pending.attempts <= 1 {
            self.clear_pending_outfit_commit();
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

    fn pending_wardrobe_decision(
        &self,
        pending: &WardrobePending,
        first: &RawWardrobeLayers,
        requested: &RawWardrobeLayers,
        selected_id: &str,
        presentation: &[(u32, u32)],
    ) -> Option<WardrobeRawDecision> {
        let state = self.wardrobe_raw_state.lock().ok()?;
        Some(wardrobe_raw_decision(
            state.entry.as_ref(),
            state.previous.as_ref(),
            Some(first),
            requested,
            state.previous_pieces.as_deref(),
            &pending.pieces,
            selected_id,
            presentation,
        ))
    }

    fn warm_wardrobe_patch(
        &self,
        pending: &mut WardrobePending,
        decision: Option<WardrobeRawDecision>,
    ) {
        pending.warmup = WardrobeWarmup::Miss;
        let Some(WardrobeRawDecision::Patch(patch)) = decision else {
            return;
        };
        let is_current = || {
            self.generations_are_current(pending.generation, pending.outfit_generation)
                && self
                    .wardrobe_pending
                    .lock()
                    .is_ok_and(|slot| slot.is_none())
        };
        let Some(plan) = self.outfit_patch_plan(&patch, None, self.outfit_patch_owner_look())
        else {
            return;
        };
        if !is_current() {
            return;
        }
        let key = WardrobeWarmKey::new(pending, &plan);
        // Use the game-thread composer only. No file-loader request, dress call or commit is
        // started by navigation, and speculative work cannot evict a live composition.
        let (look, _, _) = self.compose_with_eviction(&plan.all, plan.filed, false);
        if let Some(look) = look.filter(|look| {
            is_current()
                && self
                    .wardrobe_composition_identity(*look)
                    .is_some_and(|identity| {
                        look_pieces(identity.as_ptr() as u64)
                            .is_some_and(|actual| plan.accepts(&actual))
                    })
        }) {
            if let Ok(mut cache) = self.merge_by_pieces.lock() {
                if cache.len() < MAX_MERGE_CACHE {
                    cache.retain(|(signature, _)| *signature != key.cache_key);
                    cache.push((key.cache_key, look));
                    pending.warmup = WardrobeWarmup::Ready(key);
                }
            }
        }
    }

    /// Consume one settled native-wardrobe burst. Intermediate requests only updated the pending
    /// slot, so this runs at most once per visual change and never recurses through the dress hook.
    fn finish_wardrobe_request(&self, mut pending: WardrobePending, active_local: Option<usize>) {
        if self.index != 0
            || pending.generation != self.model_generation_now()
            || pending.outfit_generation != self.outfit_generation_now()
        {
            say(format_args!(
                "{} wears: dropped a stale native wardrobe request for model generation {}",
                self.name, pending.generation
            ));
            return;
        }
        if self.naked.load(Relaxed)
            || !settings::lucia_clothes()
            || settings::fixed_preset()
            || settings::wardrobe(0) == Wardrobe::Off
        {
            let _ = self.take_wardrobe_sync_entry();
            return;
        }
        // The two automatic category-navigation records must remain hidden even when they carry a
        // complete model body. Consume that guard before allowing the body-complete Apply bypass.
        if self.hold_wardrobe_entry_record(&pending.pieces) {
            return;
        }
        let Ok((base, appearance, _, _, _model_filed, selected_pieces)) =
            self.current_composition_layers()
        else {
            say(format_args!(
                "{} wears: native wardrobe request is waiting for the selected model's complete body",
                self.name
            ));
            self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
            return;
        };
        let presentation = self.known_model_presentation(&base, &appearance);
        let selected_id = self.selected_model_id();
        let first_layers = raw_wardrobe_layers(&pending.first_pieces, &presentation);
        let requested_layers = raw_wardrobe_layers(&pending.pieces, &presentation);
        let confirmation_lead = self.wardrobe_confirmation_lead(&pending.pieces);
        // Wardrobe transactions can echo the same complete look many times while the backend
        // registers records. If every rendered body, beauty and garment pair is already visible,
        // another composition and direct dress cannot change the result; it only blocks the next
        // requested item behind a redundant native transaction.
        if same_piece_set(&pending.pieces, &selected_pieces) {
            if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                if state.entry.is_none() {
                    state.entry = Some(first_layers);
                    state.entry_pieces = Some(pending.first_pieces);
                }
                state.previous = Some(requested_layers);
                state.previous_pieces = Some(pending.pieces);
            }
            if let Some(confirmed_at) = pending.confirmed_at {
                self.consume_wardrobe_confirmation_at(Some(confirmed_at), confirmation_lead);
            }
            say(format_args!(
                "{} wears: native wardrobe look already matches every visible layer; skipped redundant rebuild",
                self.name
            ));
            return;
        }
        let mut confirmed_by_wear = pending.confirmed;
        if !pending.confirmed {
            let wear_button =
                self.wardrobe_confirm_matches_with_lead(pending.first_seen, confirmation_lead);
            confirmed_by_wear = wear_button;
            let complete_multi_garment_outfit =
                incoming_is_complete_selected_body(
                    &pending.pieces,
                    &selected_pieces,
                    selected_id,
                    settings::custom_model().is_some(),
                ) && wardrobe_layers_hold_complete_outfit(&requested_layers);
            pending.confirmed =
                wardrobe_record_may_commit(wear_button, complete_multi_garment_outfit);
            if pending.confirmed && pending.confirmed_at.is_none() {
                pending.confirmed_at = wear_button.then(|| self.wardrobe_confirm_at()).flatten();
            }
            if !pending.confirmed {
                if wardrobe_unconfirmed_preview_waits(
                    pending.confirmed,
                    pending.first_seen.elapsed(),
                ) {
                    if lead_owns_active_local(active_local, self.index)
                        && pending.may_warm(std::time::Instant::now())
                    {
                        let decision = self.pending_wardrobe_decision(
                            &pending,
                            &first_layers,
                            &requested_layers,
                            selected_id,
                            &presentation,
                        );
                        self.warm_wardrobe_patch(&mut pending, decision);
                    }
                    // Keep the preview eligible for a later Apply press. Applying an inspected
                    // outfit is normally seconds after selecting it, so dropping the pending
                    // request after the 200 ms burst settle made every slow Apply look ignored.
                    let now = std::time::Instant::now();
                    // Apply can arrive while the pending slot is out of the mutex for preparation.
                    // Let the next tick see that edge instead of waiting for the next preview poll.
                    pending.due = if self
                        .wardrobe_confirm_matches_with_lead(pending.first_seen, confirmation_lead)
                    {
                        now
                    } else {
                        now + WARDROBE_PREVIEW_REPOLL
                    };
                    if self.generations_are_current(pending.generation, pending.outfit_generation) {
                        if let Ok(mut slot) = self.wardrobe_pending.lock() {
                            if slot.is_none() {
                                *slot = Some(pending);
                            }
                        }
                    }
                    return;
                }
                say(format_args!(
                    "{} wears: native wardrobe preview {} expired without a fresh Apply input",
                    self.name,
                    shown(&pending.pieces)
                ));
                return;
            }
            self.clear_explicit_native_look();
        }
        // A confirmed native wardrobe change is the player's newest explicit clothing choice.
        self.clear_preserved_outfit();

        let sync_entry = self.take_wardrobe_sync_entry();
        if sync_entry && !confirmed_by_wear && self.merge_current.load(Relaxed) != 0 {
            {
                let Ok(mut state) = self.wardrobe_raw_state.lock() else {
                    return;
                };
                state.entry = Some(first_layers.clone());
                state.previous = Some(first_layers.clone());
                state.entry_pieces = Some(pending.first_pieces.clone());
                state.previous_pieces = Some(pending.first_pieces.clone());
            }
            if first_layers == requested_layers
                && raw_complete_record_decision(
                    &pending.first_pieces,
                    &pending.pieces,
                    selected_id,
                    &presentation,
                )
                .is_none()
            {
                say(format_args!(
                    "{} wears: native wardrobe entry kept the world outfit; stale game record {} will be treated as the hidden wardrobe base",
                    self.name,
                    shown(&requested_layers.clothing)
                ));
                return;
            }
            // Some wardrobes do not send the saved base until the first item click. In that case
            // first_layers is still the stale base, and first -> final is the real one-item delta.
        }
        let previous_pieces = self
            .wardrobe_raw_state
            .lock()
            .ok()
            .and_then(|state| state.previous_pieces.clone());
        let complete_record_changed = previous_pieces.as_deref().is_some_and(|previous| {
            raw_complete_record_decision(&previous, &pending.pieces, selected_id, &presentation)
                .is_some()
        });
        if let Some(previous) = previous_pieces.as_deref() {
            let unclassified = unclassified_native_record_delta(
                previous,
                &pending.pieces,
                selected_id,
                &presentation,
            );
            if !unclassified.is_empty() {
                say(format_args!(
                    "{} wears: native wardrobe delta has unclassified component hashes {} (kept by the native-clothing fallback; category not inferred)",
                    self.name,
                    shown(&unclassified)
                ));
            }
        }
        if requested_layers.clothing.is_empty()
            && requested_layers.appearance.is_empty()
            && !complete_record_changed
        {
            say(format_args!(
                "{} wears: native wardrobe request contained no portable garment or appearance layer",
                self.name
            ));
            if sync_entry {
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    state.entry = Some(requested_layers.clone());
                    state.previous = Some(requested_layers);
                    state.entry_pieces = Some(pending.pieces.clone());
                    state.previous_pieces = Some(pending.pieces);
                }
            }
            return;
        }

        let Some(decision) = self.pending_wardrobe_decision(
            &pending,
            &first_layers,
            &requested_layers,
            selected_id,
            &presentation,
        ) else {
            return;
        };
        // `current_composition_layers()` and the raw-record normalization above can yield long
        // enough for a panel/model click to start a newer transaction. Do not let this older
        // wardrobe stage take the stable native-record shortcut or compose a patch under the new
        // generation.
        if pending.generation != self.model_generation_now()
            || pending.outfit_generation != self.outfit_generation_now()
        {
            say(format_args!(
                "{} wears: dropped a native wardrobe stage after a newer outfit or model request arrived",
                self.name
            ));
            return;
        }
        crate::overlay::update_progress(35, "正在读取游戏衣柜的服装");
        match decision {
            WardrobeRawDecision::Keep => {
                crate::overlay::cancel_progress();
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    if state.entry.is_none() {
                        state.entry = Some(first_layers);
                        state.entry_pieces = Some(pending.first_pieces.clone());
                    }
                    state.previous = Some(requested_layers.clone());
                    state.previous_pieces = Some(pending.pieces.clone());
                }
                say(format_args!(
                    "{} wears: native wardrobe base reset {} was ignored; the visible outfit is kept",
                    self.name,
                    shown(&requested_layers.clothing)
                ));
            }
            WardrobeRawDecision::Patch(patch) => {
                self.clear_merge_retry();
                crate::overlay::update_progress(52, "正在合成衣柜中的单件服装");
                let before = self.merge_current.load(Relaxed);
                // `wearing_pieces` is refreshed directly by accepted dress hooks and is more
                // authoritative than `merge_current`, which can lag behind a native outfit.
                let satisfied = self
                    .current_visible_pieces_for_model(selected_id, &base)
                    .is_some_and(|visible| outfit_patch_is_satisfied(&patch, &visible));
                if satisfied {
                    crate::overlay::finish_progress("服装已应用");
                    say(format_args!(
                        "{} wears: native wardrobe request already matches the visible outfit",
                        self.name
                    ));
                    if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                        if state.entry.is_none() {
                            state.entry = Some(first_layers);
                            state.entry_pieces = Some(pending.first_pieces.clone());
                        }
                        state.previous = Some(requested_layers);
                        state.previous_pieces = Some(pending.pieces.clone());
                    }
                    return;
                }
                let reusable = pending
                    .composed_look
                    .and_then(|look| usize::try_from(look).ok())
                    .filter(|look| self.has_pending_commit_for(*look));
                let (look, reset_generations) = if let Some(look) = reusable {
                    (look as u64, false)
                } else {
                    match self.apply_outfit_patch_with_warmup(
                        patch.clone(),
                        None,
                        true,
                        false,
                        None,
                        pending.generation,
                        pending.outfit_generation,
                        Some(&pending.warmup),
                    ) {
                        PatchApplication::Composed(look) => (look, false),
                        PatchApplication::ComposedAfterReset(look) => (look, true),
                        PatchApplication::Unchanged(_) | PatchApplication::Superseded(_) => {
                            crate::overlay::update_progress(68, "正在加载服装部件");
                            say(format_args!(
                                "{} wears: native wardrobe garment could not be composed yet; it will be retried",
                                self.name
                            ));
                            self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
                            return;
                        }
                    }
                };
                pending.composed_look = Some(look);
                if reset_generations {
                    pending.generation = self.model_generation_now();
                    pending.outfit_generation = self.outfit_generation_now();
                };
                if look as usize == before {
                    crate::overlay::update_progress(76, "正在等待衣柜完成应用");
                    say(format_args!(
                        "{} wears: native wardrobe garment produced the same visible look; waiting for the final stage",
                        self.name
                    ));
                    self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
                    return;
                }
                match self
                    .dress_pending_commit(look as usize, "the settled native wardrobe garment")
                {
                    DeferredDressOutcome::Applied => {
                        crate::overlay::finish_progress("服装已应用");
                    }
                    DeferredDressOutcome::Refused => {
                        crate::overlay::update_progress(95, "正在等待游戏确认服装");
                        say(format_args!(
                            "{} wears: the game refused the native wardrobe garment while its ped was settling; it will be retried",
                            self.name
                        ));
                        self.requeue_wardrobe_request(pending, WARDROBE_FILE_BIND_RETRY_DELAY);
                        return;
                    }
                    DeferredDressOutcome::Superseded => {
                        pending.composed_look = None;
                        self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
                        return;
                    }
                }
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    if state.entry.is_none() {
                        state.entry = Some(first_layers);
                        state.entry_pieces = Some(pending.first_pieces.clone());
                    }
                    state.previous = Some(requested_layers);
                    state.previous_pieces = Some(pending.pieces.clone());
                }
                self.consume_wardrobe_confirmation_at(pending.confirmed_at, confirmation_lead);
                say(format_args!(
                    "{} wears: native wardrobe change applied over the visible outfit (added {}, removed {}, appearance +{}, -{}, Apply-to-dress {} ms)",
                    self.name,
                    shown(&patch.added),
                    shown(&patch.removed),
                    shown(&patch.appearance_added),
                    shown(&patch.appearance_removed),
                    pending.confirmed_at.map_or(0, |at| at.elapsed().as_millis())
                ));
            }
            WardrobeRawDecision::Full => {
                self.clear_merge_retry();
                crate::overlay::update_progress(52, "正在合成游戏原版服装");
                if !self.generations_are_current(pending.generation, pending.outfit_generation) {
                    say(format_args!(
                        "{} wears: dropped the complete native wardrobe record because a newer outfit or model request arrived while it was being resolved",
                        self.name
                    ));
                    return;
                }
                if pending.look_bytes.iter().any(|byte| *byte != 0)
                    && incoming_is_complete_selected_body(
                        &pending.pieces,
                        &base,
                        selected_id,
                        settings::custom_model().is_some(),
                    )
                {
                    // Preserve the game's own look identity for a complete fixed-model record.
                    // Re-filing it under a new composer id makes the native Apply transaction fail
                    // to recognize its own submitted stage and repeat the confirmation sequence.
                    if let Some(original_look) =
                        self.stable_native_passthrough_look(pending.look_bytes)
                    {
                        // A different deferred transaction owns the runtime state. Passing this
                        // native look through would make the game accept it and then force a
                        // rollback; compose/retry the wardrobe stage instead of touching the ped.
                        if self.pending_commit_relation(original_look)
                            == PendingCommitRelation::Different
                        {
                            say(format_args!(
                                "{} wears: native wardrobe record {} was deferred because another outfit transaction still owns the runtime state",
                                self.name,
                                shown(&requested_layers.clothing)
                            ));
                            self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
                            return;
                        }
                        // Keep merge_current behind the native look until the commit succeeds so
                        // remember_player_look updates the player's new appearance baseline.
                        // The wardrobe can report a complete record before its archive has
                        // produced a dressable outfit token. The direct dress path would refuse
                        // synchronously, so do not start it when the record is not ready; continue
                        // to the normal self-composed branch below on this same tick.
                        if native_outfit_record_token(original_look).is_some()
                            && self.dress_player_native_record(
                                original_look,
                                "the settled native wardrobe outfit record",
                            )
                        {
                            if confirmed_by_wear {
                                self.release_fixed_preset_after_explicit_wardrobe(original_look);
                            }
                            crate::overlay::finish_progress("服装已应用");
                            if confirmed_by_wear {
                                self.remember_confirmed_game_outfit(
                                    pending.filed,
                                    &requested_layers.clothing,
                                );
                            }
                            self.clear_saved_outfit_cache();
                            self.merge_current.store(original_look, Relaxed);
                            if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                                if state.entry.is_none() {
                                    state.entry = Some(first_layers);
                                    state.entry_pieces = Some(pending.first_pieces.clone());
                                }
                                state.previous = Some(requested_layers.clone());
                                state.previous_pieces = Some(pending.pieces.clone());
                            }
                            self.consume_wardrobe_confirmation_at(
                                pending.confirmed_at,
                                confirmation_lead,
                            );
                            say(format_args!(
                                "{} wears: settled native wardrobe outfit {} kept its original game look id",
                                self.name,
                                shown(&requested_layers.clothing)
                            ));
                            return;
                        }
                        // `dress_player` only returns false before it installs this look, or after
                        // it has restored a verified visible fallback. Never overwrite the newest
                        // runtime pointer with a pre-call value that may already be stale.
                    }
                }
                let reusable = pending
                    .composed_look
                    .and_then(|look| usize::try_from(look).ok())
                    .filter(|look| self.has_pending_commit_for(*look));
                let look: u64 = if let Some(look) = reusable {
                    look as u64
                } else {
                    let Some(look) = self.clothes_merged_from_parts_for(
                        pending.id,
                        pending.filed,
                        pending.pieces.clone(),
                        true,
                        false,
                        true,
                        pending.generation,
                        pending.outfit_generation,
                    ) else {
                        crate::overlay::update_progress(68, "正在加载游戏原版服装");
                        say(format_args!(
                            "{} wears: the complete native wardrobe outfit could not be composed yet; it will be retried",
                            self.name
                        ));
                        self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
                        return;
                    };
                    look
                };
                pending.composed_look = Some(look);
                match self.dress_pending_commit(look as usize, "the settled native wardrobe outfit")
                {
                    DeferredDressOutcome::Applied => {
                        if confirmed_by_wear {
                            self.release_fixed_preset_after_explicit_wardrobe(look as usize);
                        }
                        crate::overlay::finish_progress("服装已应用");
                    }
                    DeferredDressOutcome::Refused => {
                        crate::overlay::update_progress(95, "正在等待游戏确认服装");
                        if self.submit_native_persistent_retry(
                            look as usize,
                            3,
                            pending.generation,
                            pending.outfit_generation,
                        ) {
                            say(format_args!(
                                "{} wears: handed the settled native wardrobe outfit to the C++ persistent apply queue",
                                self.name
                            ));
                            return;
                        }
                        say(format_args!(
                            "{} wears: the game refused the complete native wardrobe outfit while its ped was settling; it will be retried",
                            self.name
                        ));
                        self.requeue_wardrobe_request(pending, WARDROBE_FILE_BIND_RETRY_DELAY);
                        return;
                    }
                    DeferredDressOutcome::Superseded => {
                        pending.composed_look = None;
                        self.requeue_wardrobe_request(pending, WARDROBE_RECORD_RETRY_DELAY);
                        return;
                    }
                }
                if confirmed_by_wear {
                    self.remember_confirmed_game_outfit(pending.filed, &requested_layers.clothing);
                }
                if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                    if state.entry.is_none() {
                        state.entry = Some(first_layers);
                        state.entry_pieces = Some(pending.first_pieces.clone());
                    }
                    state.previous = Some(requested_layers.clone());
                    state.previous_pieces = Some(pending.pieces.clone());
                }
                self.consume_wardrobe_confirmation_at(pending.confirmed_at, confirmation_lead);
                say(format_args!(
                    "{} wears: settled native wardrobe outfit {} applied as a complete outfit",
                    self.name,
                    shown(&requested_layers.clothing)
                ));
            }
        }
    }

    fn clear_original_clothes_retry(&self) {
        if let Ok(mut pending) = self.original_clothes_redo.lock() {
            *pending = None;
        }
    }

    #[cfg(test)]
    fn queue_original_clothes_retry(
        &self,
        id: u32,
        filed: u32,
        pieces: &Pieces,
        rebuilt: bool,
    ) -> bool {
        self.queue_original_clothes_retry_for(
            id,
            filed,
            pieces,
            rebuilt,
            self.model_generation_now(),
            self.outfit_generation_now(),
        )
    }

    fn queue_original_clothes_retry_for(
        &self,
        id: u32,
        filed: u32,
        pieces: &Pieces,
        rebuilt: bool,
        model_generation: u64,
        outfit_generation: u64,
    ) -> bool {
        let Ok(mut pending) = self.original_clothes_redo.lock() else {
            return false;
        };
        // An older composition may finish after a newer outfit request. It must not replace the
        // newer retry and turn its own stale request into the only thing the tick loop can consume.
        if pending.as_ref().is_some_and(|current| {
            current.generation > model_generation || current.outfit_generation > outfit_generation
        }) {
            return false;
        }
        let first = pending.is_none();
        *pending = Some(OriginalClothesPending {
            id,
            filed,
            pieces: pieces.clone(),
            rebuilt,
            due: std::time::Instant::now() + ORIGINAL_CLOTHES_RETRY_DELAY,
            left: ORIGINAL_CLOTHES_RETRIES,
            generation: model_generation,
            outfit_generation,
        });
        first
    }

    fn take_due_original_clothes_retry(&self) -> Option<OriginalClothesPending> {
        let mut pending = self.original_clothes_redo.lock().ok()?;
        let due = pending
            .as_ref()
            .is_some_and(|request| std::time::Instant::now() >= request.due);
        if !due {
            return None;
        }
        let request = pending.take()?;
        (request.generation == self.model_generation_now()
            && request.outfit_generation == self.outfit_generation_now())
        .then_some(request)
    }

    fn requeue_original_clothes_retry(&self, mut pending: OriginalClothesPending) {
        if pending.left == 0
            || pending.generation != self.model_generation_now()
            || pending.outfit_generation != self.outfit_generation_now()
        {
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
            self.live_model_applied.load(Relaxed) || self.live_model_targets_selection(),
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

    fn live_model_matches_selection(&self) -> bool {
        self.live_model_applied.load(Relaxed)
            && self
                .live_model_id
                .lock()
                .ok()
                .is_some_and(|current| current.as_deref() == Some(self.selected_model_id()))
    }

    fn live_model_targets_selection(&self) -> bool {
        self.live_model_target_id
            .lock()
            .ok()
            .is_some_and(|target| target.as_deref() == Some(self.selected_model_id()))
    }

    fn set_live_model_target(&self, id: &str) {
        if let Ok(mut target) = self.live_model_target_id.lock() {
            *target = Some(id.to_string());
        }
    }

    fn publish_live_model_identity(&self, id: &str) {
        if let Ok(mut current) = self.live_model_id.lock() {
            *current = Some(id.to_string());
        }
        self.live_model_applied.store(true, Relaxed);
        if let Ok(mut target) = self.live_model_target_id.lock() {
            if target.as_deref() == Some(id) {
                *target = None;
            }
        }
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
        self.looks.store(count, Relaxed);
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
            && (self.live_model_applied.load(Relaxed)
                || self.live_model_targets_selection()
                || settings::custom_model().is_some())
        {
            return true;
        }
        let key = settings::character(self.index).key;
        if key == 0 {
            return false;
        }
        if self.live_model_applied.load(Relaxed) || self.live_model_targets_selection() {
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
        let look = Self::stable_look_buffer(&self.look_buffer);
        self.look.store(look, Relaxed);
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
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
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
        let (required_identity, required_appearance, required_clothing) =
            split_guest_layers_for_character(&pieces, character.id);
        if required_identity.is_empty()
            || !selected_model_identity_complete(&required_identity, character.id)
        {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_YET, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {} is still loading its complete head/body/skin identity; no partial catalog model will be applied",
                self.name, character.name
            ));
            return false;
        }
        let filed = (key as u32) ^ (index as u32).rotate_left(9) ^ 0x5a5a_0017;
        let (produced, count, busy) = self.compose(&pieces, filed);
        let look = produced.filter(|look| {
            look_pieces(*look as u64).is_some_and(|actual| {
                composition_is_complete(&actual, &required_identity, &required_clothing)
                    && composition_keeps_requested_hair(&actual, &required_appearance)
            })
        });
        let Some(look) = look else {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_YET, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {}: the game could not compose its complete components yet ({}); retrying",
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
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            say(format_args!(
                "{} wears: discarded a stale high-detail character composition because a newer model or outfit request arrived",
                self.name
            ));
            return false;
        }
        self.look.store(look, Relaxed);
        self.body_look.store(look, Relaxed);
        self.remember_made_look((0, 0, 0), look);
        self.filed
            .store(mem::u32(look + 4).unwrap_or(filed) as usize, Relaxed);
        self.looks.store(1, Relaxed);
        self.skin_worn.store(false, Relaxed);
        self.other_number.store(NO_MODEL as usize, Relaxed);
        self.other_record.store(0, Relaxed);
        self.stand_in_asked.store(false, Relaxed);
        self.status.store(READY, Relaxed);
        self.other.store(key, Relaxed);
        ask_files(self.number.load(Relaxed) as u32, look);
        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(pieces.clone()),
            model_order: Some(pieces),
            clear_wardrobe_cache: true,
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        };
        let dressed = self.dress_player_with_commit(
            look,
            "the selected high-detail character components",
            &commit,
        );
        if !dressed {
            self.queue_look_retry(look, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, Some(commit));
        }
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
        let stored = Self::stable_look_buffer(&self.body_look_buffer);
        self.body_look.store(stored, Relaxed);
        // SAFETY: `stored` is this lead's private 16-byte allocation kept for this process.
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

    /// Asks the game to dress the player in `look`. This function deliberately performs no runtime
    /// state update: callers must distinguish a game echo from a transaction that still owns the
    /// current model/outfit generations.
    fn dress_player_raw(&self, look: usize, what: &str) -> bool {
        self.dress_player_raw_for(look, what, None)
    }

    fn dress_player_raw_for(&self, look: usize, what: &str, validated_player: Option<u64>) -> bool {
        // MandyLove++ owns Lucia's player slot only. Jason's original game outfit and model must
        // never be changed by a delayed panel action or by a retry that began before a story
        // switch. Unknown ownership is not permission: during a ped handoff `None` is transient,
        // and treating it as Lucia let queued panel clicks land on Jason.
        let player = local_player();
        let active = active_local_lead_index_for(player);
        if !live_model_owner_matches(self.index, active, player, validated_player) {
            say(format_args!(
                "  dressing {} was postponed: the local ped at {player:#x} is not the verified Lucia ped for this transaction (owner {active:?})",
                what
            ));
            return false;
        }
        // The selected character may already be represented by a live complete appearance while
        // the INI points at the next fixed model. The game's dress routine still takes the actual
        // local player ped, so let it decide whether the look is valid instead of rejecting a
        // composed outfit because an internal cached record no longer matches transient settings.
        let player_record = mem::u64(player as usize + 0x20).unwrap_or(0);
        let jason_record = LEADS
            .get(1)
            .filter(|lead| lead.known())
            .map(|lead| lead.record.load(Relaxed) as u64)
            .unwrap_or(0);
        if player_record != 0 && player_record == jason_record {
            return false;
        }
        let own_record = self.record.load(Relaxed) as u64;
        let other_record = self.other_record.load(Relaxed) as u64;
        if player_record != own_record && player_record != other_record {
            say(format_args!(
                "  {}: dressing the local player ped at {player:#x} directly (ped record {player_record:#x}, cached own {own_record:#x}, cached model {other_record:#x})",
                self.name
            ));
        }
        let Some(token) = native_outfit_record_token(look) else {
            say(format_args!("  the outfit record of {what} was not found: it shows when the game next dresses them"));
            return false;
        };
        let blocks = [[0u8; 32]; 2];
        self.applying_look.store(true, Relaxed);
        let started = std::time::Instant::now();
        // SAFETY: the game's own dress routine is entered on its own thread with the same argument
        // shape as its native call site; the two callback blocks are ours and empty.
        let dress: Dress = unsafe { std::mem::transmute::<usize, Dress>(at(DRESS)) };
        // SAFETY: as above.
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

    /// Dress a look which has no deferred transaction. Native wardrobe, story and other direct
    /// game requests own the runtime state only after the game accepts the exact current look.
    fn dress_player(&self, look: usize, what: &str) -> bool {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        let rollback = self.rollback_look_for(look);
        if !self.dress_player_raw(look, what) {
            return false;
        }
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            if let Some(fallback) = rollback {
                self.dress_player_raw(
                    fallback as usize,
                    "the previous visible outfit after a superseded direct request",
                );
            }
            say(format_args!(
                "{} wears: accepted {what}, but did not install it because a newer outfit or model request arrived during the transaction",
                self.name
            ));
            return false;
        }
        if self.naked.load(Relaxed) || self.skin_worn.load(Relaxed) {
            return true;
        }
        match self.pending_commit_relation(look) {
            PendingCommitRelation::None => self.remember_player_look(look as u64),
            PendingCommitRelation::Matching => {
                say(format_args!(
                    "{} wears: accepted {what}; its complete deferred runtime commit is waiting for ownership validation",
                    self.name
                ));
            }
            PendingCommitRelation::Different => {
                if let Some(fallback) = rollback {
                    self.dress_player_raw(
                        fallback as usize,
                        "the previous visible outfit after a different deferred request won",
                    );
                }
                say(format_args!(
                    "{} wears: accepted {what}, but did not install it because a different deferred request owns the runtime state",
                    self.name
                ));
                return false;
            }
        }
        true
    }

    /// A native wardrobe record is one continuous transaction inside the game. Finishing it can
    /// internally advance the outfit generation even though the player did not make another
    /// choice. Keep the model/request ownership checks, but let the exact record the game just
    /// accepted become the visible baseline instead of rolling it back as a false conflict.
    fn dress_player_native_record(&self, look: usize, what: &str) -> bool {
        let request_model_generation = self.model_generation_now();
        if self.pending_commit_relation(look) == PendingCommitRelation::Different {
            say(format_args!(
                "{} wears: did not ask the game for {what} because another deferred outfit transaction owns the runtime state",
                self.name
            ));
            return false;
        }
        let rollback = self.rollback_look_for(look);
        if !self.dress_player_raw(look, what) {
            return false;
        }
        if request_model_generation != self.model_generation_now() {
            if let Some(fallback) = rollback {
                self.dress_player_raw(
                    fallback as usize,
                    "the previous visible outfit after a model request superseded the native wardrobe",
                );
            }
            say(format_args!(
                "{} wears: accepted {what}, but did not install it because a newer model request arrived during the wardrobe transaction",
                self.name
            ));
            return false;
        }
        if self.naked.load(Relaxed) || self.skin_worn.load(Relaxed) {
            return true;
        }
        match self.pending_commit_relation(look) {
            PendingCommitRelation::None => self.remember_player_look(look as u64),
            PendingCommitRelation::Matching => {
                say(format_args!(
                    "{} wears: accepted {what}; its complete deferred runtime commit is waiting for ownership validation",
                    self.name
                ));
            }
            PendingCommitRelation::Different => {
                if let Some(fallback) = rollback {
                    self.dress_player_raw(
                        fallback as usize,
                        "the previous visible outfit after a different deferred request won",
                    );
                }
                say(format_args!(
                    "{} wears: accepted {what}, but did not install it because a different deferred request owns the runtime state",
                    self.name
                ));
                return false;
            }
        }
        true
    }

    /// Atomically validate and install a runtime snapshot after the game accepts its look. This is
    /// the direct counterpart of `install_pending_outfit_commit`; neither path can update wearing
    /// pieces, naked restore state or the live-model cache for a look that a newer click replaced.
    fn dress_player_with_commit(
        &self,
        look: usize,
        what: &str,
        commit: &OutfitRuntimeCommit,
    ) -> bool {
        if commit.look != look
            || !self.generations_are_current(commit.model_generation, commit.outfit_generation)
        {
            say(format_args!(
                "{} wears: did not ask the game for stale {what}: its runtime transaction was already superseded",
                self.name
            ));
            return false;
        }
        let rollback = self.rollback_look_for(look);
        if !self.dress_player_raw_for(look, what, commit.target_player) {
            return false;
        }
        if !self.commit_outfit_runtime(commit) {
            if let Some(fallback) = rollback {
                self.dress_player_raw_for(
                    fallback as usize,
                    "the previous visible outfit after a superseded composition",
                    commit.target_player,
                );
            }
            return false;
        }
        if !self.naked.load(Relaxed) && !self.skin_worn.load(Relaxed) {
            self.remember_player_look(look as u64);
        }
        true
    }

    /// Apply a look whose runtime state is waiting in `pending_outfit_commit`. A pre-check avoids
    /// asking the game for a transaction which is already stale; if a newer click replaces the
    /// transaction during the synchronous game call, the accepted old look is immediately rolled
    /// back to the previously visible outfit and is never reported as a success.
    fn dress_pending_commit(&self, look: usize, what: &str) -> DeferredDressOutcome {
        if !self.has_pending_commit_for(look) {
            say(format_args!(
                "{} wears: did not ask the game for {what} because its deferred runtime state is no longer current",
                self.name
            ));
            return DeferredDressOutcome::Superseded;
        }
        let validation = self.pending_outfit_commit.lock().ok().and_then(|pending| {
            pending.as_ref().and_then(|pending| {
                let commit = &pending.commit;
                let pieces = commit.wearing_pieces.as_ref()?;
                let base = commit.merge_base.as_ref()?;
                let appearance = commit.merge_appearance.as_ref()?;
                Some((pieces.clone(), base.clone(), appearance.clone()))
            })
        });
        if let Some((pieces, base, appearance)) = validation {
            let clothing = clothing_part(&pieces, ClothingPart::Whole);
            let valid = look_pieces(look as u64).is_some_and(|actual| {
                selected_model_identity_complete(&base, self.selected_model_id())
                    && composition_is_complete(&actual, &base, &clothing)
                    && composition_keeps_requested_hair(&actual, &appearance)
            });
            if !valid {
                return DeferredDressOutcome::Refused;
            }
        }
        let rollback = self.rollback_look_for(look);
        let validated_player = self.pending_outfit_commit.lock().ok().and_then(|pending| {
            pending
                .as_ref()
                .filter(|pending| pending.commit.look == look)
                .and_then(|pending| pending.commit.target_player)
        });
        if !self.dress_player_raw_for(look, what, validated_player) {
            return DeferredDressOutcome::Refused;
        }
        if self.install_pending_outfit_commit(look) {
            return DeferredDressOutcome::Applied;
        }
        if let Some(fallback) = rollback {
            self.dress_player_raw_for(
                fallback as usize,
                "the previous visible outfit after a superseded deferred request",
                validated_player,
            );
        }
        say(format_args!(
            "{} wears: {what} was accepted by the game but a newer request had already superseded its runtime state; the old look was not committed",
            self.name
        ));
        DeferredDressOutcome::Superseded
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
        let look = Self::stable_look_buffer(&self.look_buffer);
        self.look.store(look, Relaxed);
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
        if dressed && skin.is_none() {
            self.merge_current.store(look, Relaxed);
            self.mark_wardrobe_sync_needed();
        }
        dressed
    }

    /// Remove a body pair left by alpha 2.69 and rebuild the current look with Mandy's original
    /// upper/lower body. Her pale skin texture, head, hair, make-up, tattoos and clothes stay in
    /// place. A refused first dress is retried by the existing game-thread retry path.
    fn restore_mandy_body(&self) -> Result<bool, String> {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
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
        if !selected_model_identity_complete(&base, "mandy") {
            return Err("Mandy 的头、眼睛、身体或皮肤材质尚未全部加载，请稍后重试".to_string());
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
        let (look, count) = if let Some(look) = cached.filter(|look| {
            look_pieces(*look as u64)
                .is_some_and(|actual| composition_is_complete(&actual, &base, &clothing))
        }) {
            (look, all.len() as u32)
        } else {
            if let Some(invalid) = cached {
                self.forget_invalid_composition(signature, invalid);
            }
            let (produced, count, busy) = self.compose(&all, filed);
            let look = produced.filter(|look| {
                look_pieces(*look as u64)
                    .is_some_and(|actual| composition_is_complete(&actual, &base, &clothing))
            });
            let Some(look) = look else {
                if let Some(invalid) = produced {
                    self.forget_invalid_composition(signature, invalid);
                }
                return Err(if busy {
                    "游戏合成器正忙，请稍后再应用体型".to_string()
                } else {
                    "游戏只返回了残缺体型（缺少头、身体或皮肤材质）；已保留当前身体，请稍后重试"
                        .to_string()
                });
            };
            if let Ok(mut made) = self.merge_by_pieces.lock() {
                if made.len() < MAX_MERGE_CACHE {
                    made.push((signature, look));
                }
            }
            (look, count)
        };
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            return Err("体型恢复请求已被新的模型或服装选择取代，当前外观保持不变".to_string());
        }
        self.remember_made_look((0, 0, 0), look);

        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(all),
            merge_base: Some(base),
            clear_naked_look: true,
            skin_worn: Some(false),
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        };
        say(format_args!(
            "{} fitness safety: restored Mandy's native body (806b7d17:44e21c90, \
             2d338191:44e21c90); {} pieces composed",
            self.name, count
        ));
        if self.dress_player_with_commit(look, "Mandy's restored native body", &commit) {
            self.clear_merge_retry();
            Ok(true)
        } else {
            self.queue_look_retry(look, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, Some(commit));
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
        if let Ok(mut visible) = self.visible_outfit.lock() {
            *visible = None;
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
        let Some(other) = lookup(key) else {
            return;
        };
        let look = Self::stable_look_buffer(&self.look_buffer);
        self.look.store(look, Relaxed);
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
        let kind = mem::u8(appearance as usize + 8).unwrap_or(0) & 0xf;
        let composed = kind == 3;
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
        // Kind 1 (armour or another accessory added on top) is still left to the game.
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
        if asked.is_some()
            && same_look_bytes(self.merge_current.load(Relaxed), asked.unwrap_or_default())
        {
            return None;
        }
        if asked.is_some() && self.merge_made_matches_current_generation(asked.unwrap_or_default())
        {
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
            if self.take_wardrobe_sync_entry() && fixed != 0 {
                // Entering the native wardrobe after a panel preset emits the game's stale saved
                // outfit first. Record it as the hidden base and keep the visible preset; only a
                // later request should be allowed to release the preset lock.
                let base = self
                    .merge_base
                    .lock()
                    .ok()
                    .map(|held| held.clone())
                    .unwrap_or_default();
                let current_appearance = self
                    .merge_appearance
                    .lock()
                    .ok()
                    .map(|held| held.clone())
                    .unwrap_or_default();
                let presentation = self.known_model_presentation(&base, &current_appearance);
                if let Some(pieces) = look_pieces(appearance) {
                    let layers = raw_wardrobe_layers(&pieces, &presentation);
                    if let Ok(mut state) = self.wardrobe_raw_state.lock() {
                        state.entry = Some(layers.clone());
                        state.previous = Some(layers.clone());
                        state.entry_pieces = Some(pieces.clone());
                        state.previous_pieces = Some(pieces);
                    }
                    say(format_args!(
                        "{} wears: fixed preset kept while the stale native wardrobe entry {} was recorded",
                        self.name,
                        shown(&layers.clothing)
                    ));
                }
                return Some(fixed as u64);
            }
            if !same_look_bytes(fixed, asked.unwrap_or_default()) {
                let saved_user = self.saved_user_look();
                // Only a real native Wear edge may replace a panel preset. The wardrobe's delayed
                // echo of the previous state used to arrive without a new input, differ from the
                // saved user look, and replace Mandy's chosen hairstyle with Lucia's outfit hair.
                if panel_preset_accepts_native_outfit(
                    self.wardrobe_confirm_at().is_some(),
                    saved_user,
                    asked.unwrap_or(0),
                    composed,
                    fixed,
                ) {
                    // A real wardrobe/shop change arrived after the preset captured its user
                    // baseline.
                    self.remember_user_look(asked.unwrap_or(0));
                    if !settings::select_user_preset() {
                        say(format_args!(
                            "{} wears: could not save the preset release; keeping fixed preset {}",
                            self.name,
                            crate::overlay::entry_label(settings::wardrobe_slot())
                        ));
                        return nonzero_look(fixed)
                            .or_else(|| nonzero_look(self.merge_current.load(Relaxed)));
                    }
                    self.preset_once.store(true, Relaxed);
                    self.using_panel_outfit.store(false, Relaxed);
                    self.cancel_delayed_applications();
                    self.clear_wardrobe_request_state();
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
        // A kind-1 request adds or swaps one shop item (shoes, a garment or sunglasses). The
        // underlying player record is not always the selected live/custom model, so handing this
        // request to the game made the old model/outfit flash back and forth over the active
        // model. Compose it onto the look the player is visibly wearing instead.
        if one_piece && self.selected_model_needs_original_clothes_base() {
            let component = mem::u32(appearance as usize).unwrap_or(0);
            if !known_kind_one_component(component) {
                // Unknown kind-1 records are not original clothing or appearance layers. Leave
                // them entirely to the game instead of replacing the visible look with an
                // unchanged composition or retrying a patch that cannot map their component.
                return None;
            }
            if local_request {
                // A store/wardrobe single-item request is a deliberate newer choice than every
                // deferred panel/default/guest transition. Advancing the outfit generation here
                // prevents an older retry from waking up after the accessory preview and putting
                // a stale full outfit back over it. This also drops any older native-wardrobe
                // burst, since kind-1 is a distinct transaction.
                self.cancel_delayed_retries();
                self.clear_wardrobe_request_state();
            }
            self.clear_original_clothes_retry();
            if let Some(patch) = self.kind_one_patch(appearance) {
                let retry_patch = patch.clone();
                let request_model_generation = self.model_generation_now();
                let request_outfit_generation = self.outfit_generation_now();
                return match self.apply_outfit_patch_to_current(patch, None, false, false, None) {
                    PatchApplication::Composed(look)
                    | PatchApplication::ComposedAfterReset(look) => {
                        if local_request {
                            self.queue_local_reapply_once(
                                look as usize,
                                self.model_generation_now(),
                                request_key,
                                LOCAL_LOOK_SETTLE_DELAY,
                                LOCAL_LOOK_REAPPLIES,
                            );
                        }
                        Some(look)
                    }
                    PatchApplication::Unchanged(look) => {
                        if local_request {
                            self.queue_patch_retry_for(
                                retry_patch,
                                None,
                                false,
                                None,
                                MERGE_RETRY_DELAY,
                                GUEST_MERGE_RETRIES,
                                request_model_generation,
                                request_outfit_generation,
                            );
                        }
                        look
                    }
                    PatchApplication::Superseded(look) => look,
                };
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
            let incoming_pieces = look_pieces(appearance);
            let store_preview = incoming_pieces.as_ref().is_some_and(|pieces| {
                mutable_outfit_snapshot(pieces, self.selected_model_id()).store_preview
            }) || self.game_outfit_history.lock().is_ok_and(|history| {
                !history.entries.is_empty()
                    && history.fresh(self.model_generation_now(), std::time::Instant::now())
            });
            if !pending_local_reapply {
                // Every local, non-store full outfit can be another stage of the game's native
                // wardrobe burst. A store preview, story/save request or an inbound request from
                // another ped is a new owner and must cancel the old wardrobe transaction.
                self.cancel_delayed_applications_for_game_request(local_request && !store_preview);
            }
            // Shoe and clothing stores can resend their hidden base outfit as a complete kind-3
            // look. If it differs from a recent snapshot by only a few pieces, apply that small
            // delta over the outfit the player can actually see. Replacing the visible outfit
            // with the hidden record is what changed denim shorts into the store's cargo pants.
            if self.selected_model_needs_original_clothes_base() {
                if let Some(pieces) = look_pieces(appearance) {
                    let mut snapshot = mutable_outfit_snapshot(&pieces, self.selected_model_id());
                    let generation = self.model_generation_now();
                    let now = std::time::Instant::now();
                    let (had_store_baseline, delta) = {
                        let Ok(mut history) = self.game_outfit_history.lock() else {
                            return nonzero_look(self.merge_current.load(Relaxed))
                                .or_else(|| nonzero_look(ours));
                        };
                        if !history.fresh(generation, now) {
                            history.clear();
                        }
                        let had = !history.entries.is_empty();
                        let delta = (snapshot.store_preview || had)
                            .then(|| best_outfit_delta(&history.entries, &snapshot))
                            .flatten();
                        (had, delta)
                    };
                    if snapshot.store_preview || had_store_baseline {
                        match delta {
                            Some(OutfitDelta::Same) => {
                                return nonzero_look(self.merge_current.load(Relaxed))
                                    .or_else(|| nonzero_look(ours));
                            }
                            Some(OutfitDelta::Apply(patch)) => {
                                let retry_patch = patch.clone();
                                let retry_incoming = pieces.clone();
                                let retry_snapshot = snapshot.clone();
                                let request_model_generation = generation;
                                let request_outfit_generation = self.outfit_generation_now();
                                let applied = self.apply_outfit_patch_to_current(
                                    patch,
                                    Some(&pieces),
                                    false,
                                    true,
                                    None,
                                );
                                match applied {
                                    PatchApplication::Composed(look)
                                    | PatchApplication::ComposedAfterReset(look) => {
                                        snapshot.store_preview = true;
                                        if let Ok(mut history) = self.game_outfit_history.lock() {
                                            history.remember(snapshot, generation, now);
                                        }
                                        if local_request {
                                            self.queue_local_reapply_once(
                                                look as usize,
                                                generation,
                                                request_key,
                                                LOCAL_LOOK_SETTLE_DELAY,
                                                LOCAL_LOOK_REAPPLIES,
                                            );
                                        }
                                        return Some(look);
                                    }
                                    PatchApplication::Unchanged(look) => {
                                        if local_request {
                                            self.queue_patch_retry_for(
                                                retry_patch,
                                                Some(retry_incoming),
                                                true,
                                                Some(retry_snapshot),
                                                MERGE_RETRY_DELAY,
                                                GUEST_MERGE_RETRIES,
                                                request_model_generation,
                                                request_outfit_generation,
                                            );
                                        }
                                        return look
                                            .or_else(|| {
                                                nonzero_look(self.merge_current.load(Relaxed))
                                            })
                                            .or_else(|| nonzero_look(ours));
                                    }
                                    PatchApplication::Superseded(look) => {
                                        return look
                                            .or_else(|| {
                                                nonzero_look(self.merge_current.load(Relaxed))
                                            })
                                            .or_else(|| nonzero_look(ours));
                                    }
                                }
                            }
                            None => {
                                if snapshot.store_preview {
                                    // Entering a shop emits the complete hidden base before an item
                                    // is previewed. Keep the currently visible outfit and remember
                                    // that base so the next preview can be projected onto it.
                                    // A new marked base also replaces an unfinished old sequence.
                                    if let Ok(mut history) = self.game_outfit_history.lock() {
                                        history.clear();
                                        history.remember(snapshot, generation, now);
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
                let selected_body = self
                    .merge_base
                    .lock()
                    .ok()
                    .map(|held| held.clone())
                    .unwrap_or_default();
                if local_request && !store_preview {
                    if let Some(pieces) = look_pieces(appearance) {
                        if self.hold_wardrobe_entry_record(&pieces) {
                            return self
                                .current_explicit_native_look()
                                .map(|look| look as u64)
                                .or_else(|| nonzero_look(self.merge_current.load(Relaxed)))
                                .or_else(|| nonzero_look(ours));
                        }
                    }
                }
                // The aftermarket body is a fixed complete model (notably Mandy), while the game's
                // native wardrobe still submits each click as a short burst of intermediate looks.
                // Debounce those local bursts before the complete-record pass-through. Passing the
                // first frame through immediately made the native Apply transaction close too
                // early and then replay several intermediate outfits over the visible ped.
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
                if let Some(pieces) = look_pieces(appearance) {
                    // A complete fixed-model record already has the correct model body, hair and
                    // clothing. Replacing its identity with a composed look makes the native
                    // wardrobe transaction unrecognisable, so the game closes the preview but
                    // never commits the selected item. Hand this record through untouched; only
                    // body-less records need the debounce/composer path.
                    if incoming_is_complete_selected_body(
                        &pieces,
                        &selected_body,
                        self.selected_model_id(),
                        settings::custom_model().is_some(),
                    ) && self.selected_model_hair_preserved(&pieces)
                    {
                        self.clear_pending_wardrobe_request();
                        if let Some(stable) = self.stable_native_passthrough_look_from(appearance) {
                            self.merge_current.store(stable, Relaxed);
                        }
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
                                "{} wears: complete fixed-model wardrobe record {id:#010x}:{filed:#010x} passed through for an immediate native commit",
                                self.name
                            ));
                        }
                        return None;
                    }
                }
                if local_request {
                    self.clear_pending_wardrobe_request();
                }
                if let Some(pieces) = look_pieces(appearance) {
                    if incoming_is_complete_selected_body(
                        &pieces,
                        &selected_body,
                        self.selected_model_id(),
                        settings::custom_model().is_some(),
                    ) && self.selected_model_hair_preserved(&pieces)
                    {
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
                    Wardrobe::On => {
                        !bodiless
                            && pieces
                                .as_ref()
                                .is_none_or(|pieces| self.selected_model_hair_preserved(pieces))
                    }
                    _ => {
                        !hers
                            && !bodiless
                            && pieces
                                .as_ref()
                                .is_none_or(|pieces| self.selected_model_hair_preserved(pieces))
                    }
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
        // A look of kind 1 is one game-owned piece added on top of what the ped wears, not an
        // outfit. It is left to the game so MandyLove never rewrites a temporary accessory.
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
    fn kind_one_patch(&self, appearance: u64) -> Option<OutfitPatch> {
        let piece = (
            mem::u32(appearance as usize)?,
            mem::u32(appearance as usize + 4)?,
        );
        let (added, appearance_added) = if is_shop_cosmetic(piece.0) {
            (Vec::new(), vec![piece])
        } else {
            (vec![piece], Vec::new())
        };
        Some(OutfitPatch {
            added,
            removed: Vec::new(),
            replace_tail: 0,
            tail_added: Vec::new(),
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added,
            appearance_removed: Vec::new(),
        })
    }

    /// The authoritative outfit a shop/wardrobe delta is allowed to modify. The game applies every
    /// accepted local look into `wearing_pieces`, so that record wins over a selected preset's
    /// cached pointer. Falling back to `merge_current` or the active preset keeps the path usable
    /// during startup, but only a record with the complete selected-model body is returned.
    fn visible_patch_owner(&self) -> Option<PatchOwner> {
        let selected_id = self.selected_model_id();
        let mut candidates = Vec::new();
        if let Some(visible) = self.visible_outfit_snapshot() {
            candidates.push(PatchOwner {
                look: Some(visible.look),
                pieces: visible.pieces,
            });
        }
        if let Ok(worn) = self.wearing_pieces.lock() {
            candidates.push(PatchOwner {
                look: None,
                pieces: worn.clone(),
            });
        }
        let current = self.merge_current.load(Relaxed) as u64;
        if current >= 0x1_0000 {
            if let Some(pieces) = look_pieces(current) {
                candidates.push(PatchOwner {
                    look: look_identity(current as usize),
                    pieces,
                });
            }
        }
        if settings::wardrobe_preset() {
            let look = self.wardrobe_look.load(Relaxed);
            if look >= 0x1_0000 {
                if let Some(pieces) = look_pieces(look as u64) {
                    candidates.push(PatchOwner {
                        look: look_identity(look),
                        pieces,
                    });
                }
            }
        } else if settings::native_preset() {
            let look = self.look.load(Relaxed);
            if look >= 0x1_0000 {
                if let Some(pieces) = look_pieces(look as u64) {
                    candidates.push(PatchOwner {
                        look: look_identity(look),
                        pieces,
                    });
                }
            }
        }
        candidates.into_iter().find(|owner| {
            let (base, _, _) = split_guest_layers_for_character(&owner.pieces, selected_id);
            !base.is_empty() && selected_model_identity_complete(&base, selected_id)
        })
    }

    fn visible_patch_owner_pieces(&self) -> Option<Pieces> {
        self.visible_patch_owner().map(|owner| owner.pieces)
    }

    fn visible_outfit_snapshot(&self) -> Option<VisibleOutfitRecord> {
        self.visible_outfit.lock().ok().and_then(|visible| {
            visible
                .as_ref()
                .filter(|visible| visible.look.iter().any(|byte| *byte != 0))
                .cloned()
        })
    }

    /// Return a runtime pointer only when its identity is exactly the outfit last observed on
    /// the local ped. Composition failures must never fall back to an unrelated preset or the
    /// previous `merge_current`, because that makes a failed Apply visibly undo the click.
    fn current_visible_fallback_look(&self) -> Option<u64> {
        let visible = self.visible_outfit_snapshot()?;
        let mut candidates = Vec::new();
        candidates.push(self.merge_current.load(Relaxed));
        if settings::wardrobe_preset() {
            candidates.push(self.wardrobe_look.load(Relaxed));
        } else if settings::native_preset() {
            candidates.push(self.look.load(Relaxed));
        }
        candidates.into_iter().find_map(|look| {
            (look >= 0x1_0000
                && look_identity(look).is_some_and(|identity| identity == visible.look))
            .then_some(look as u64)
        })
    }

    fn rollback_look_for(&self, rejected: usize) -> Option<u64> {
        self.current_visible_fallback_look()
            .filter(|fallback| !same_look_bytes(*fallback as usize, rejected as u64))
    }

    fn clear_transient_store_preview(&self) {
        if let Ok(mut current) = self.transient_store_look.lock() {
            *current = None;
        }
    }

    /// Apply a small shop delta to the outfit that is visibly active right now. The selected
    /// model's untouched base supplies the physical identity, while the current composed look
    /// supplies all other clothes, hair, make-up and accessories that the purchase did not alter.
    fn apply_outfit_patch_to_current(
        &self,
        patch: OutfitPatch,
        incoming_outfit: Option<&Pieces>,
        defer_commit: bool,
        transient_store_preview: bool,
        patch_request_sequence: Option<u64>,
    ) -> PatchApplication {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        self.apply_outfit_patch_to_current_for(
            patch,
            incoming_outfit,
            defer_commit,
            transient_store_preview,
            patch_request_sequence,
            request_model_generation,
            request_outfit_generation,
        )
    }

    fn apply_outfit_patch_to_current_for(
        &self,
        patch: OutfitPatch,
        incoming_outfit: Option<&Pieces>,
        defer_commit: bool,
        transient_store_preview: bool,
        patch_request_sequence: Option<u64>,
        request_model_generation: u64,
        request_outfit_generation: u64,
    ) -> PatchApplication {
        self.apply_outfit_patch_with_warmup(
            patch,
            incoming_outfit,
            defer_commit,
            transient_store_preview,
            patch_request_sequence,
            request_model_generation,
            request_outfit_generation,
            None,
        )
    }

    fn outfit_patch_owner_look(&self) -> usize {
        let preferred = if settings::wardrobe_preset() {
            self.wardrobe_look.load(Relaxed)
        } else if settings::native_preset() {
            self.look.load(Relaxed)
        } else {
            self.merge_current.load(Relaxed)
        };
        if preferred >= 0x1_0000 && look_pieces(preferred as u64).is_some() {
            preferred
        } else {
            self.merge_current.load(Relaxed)
        }
    }

    fn outfit_patch_plan(
        &self,
        patch: &OutfitPatch,
        incoming_outfit: Option<&Pieces>,
        owner_look: usize,
    ) -> Option<OutfitPatchPlan> {
        let selected_id = self.selected_model_id();
        let model_filed = self.current_model_filed();
        let mut owner = self
            .visible_patch_owner()
            .or_else(|| {
                if owner_look >= 0x1_0000 {
                    look_pieces(owner_look as u64).map(|pieces| PatchOwner {
                        look: look_identity(owner_look),
                        pieces,
                    })
                } else {
                    self.current_composition_pieces()
                        .ok()
                        .map(|pieces| PatchOwner { look: None, pieces })
                }
            })
            .filter(|owner| !owner.pieces.is_empty())?;
        let replaced_tail = remove_patch_sources(&mut owner.pieces, selected_id, patch);
        let (mut base, mut current_appearance, mut clothing) =
            split_guest_layers_for_character(&owner.pieces, selected_id);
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
                        .all(|piece| owner.pieces.contains(piece))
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
            return None;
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
        let mut applied_patch = AppliedOutfitPatch::default();
        if !apply_outfit_patch_layers(
            &mut current_appearance,
            &mut clothing,
            &owner.pieces,
            patch,
            replaced_tail,
            patch.preserve_visible_appearance,
            &mut applied_patch,
        ) {
            return None;
        }
        if !merge_appearance_patch(
            &mut current_appearance,
            &patch.appearance_added,
            &patch.appearance_removed,
        ) {
            return None;
        }
        if applied_patch.is_empty() {
            // Every changed hash belonged to the hidden store/model base and has no safe visible
            // slot. Treat this exactly like a failed composition so a local request is retried or
            // eventually reports no change, instead of installing another copy of the old outfit.
            return None;
        }
        let owned_candidates = if incoming_outfit.is_some() && !patch.preserve_visible_appearance {
            outfit_owned_appearance(
                incoming_outfit.unwrap_or(&patch.added),
                &model_baseline,
                selected_id,
            )
        } else {
            patch
                .added
                .iter()
                .chain(patch.appearance_added.iter())
                .copied()
                .collect()
        };
        let order = self.inherited_model_order(&owner.pieces);
        let source_filed = owner
            .look
            .as_ref()
            .map(filed_from_look_identity)
            .or_else(|| mem::u32(owner_look.saturating_add(4)))
            .unwrap_or(0);
        let filed = destination_filed(model_filed, source_filed);
        let all = merge_inherited_model_order(&order, &base, &current_appearance, &clothing);
        Some(OutfitPatchPlan {
            all,
            base,
            appearance: current_appearance,
            clothing,
            applied: applied_patch,
            owned_candidates,
            replace_model_order: owner.look.is_none() || owner.pieces.is_empty(),
            replaced_tail,
            filed,
            version: patch_version(patch, replaced_tail),
        })
    }

    fn apply_outfit_patch_with_warmup(
        &self,
        patch: OutfitPatch,
        incoming_outfit: Option<&Pieces>,
        defer_commit: bool,
        transient_store_preview: bool,
        mut patch_request_sequence: Option<u64>,
        request_model_generation: u64,
        request_outfit_generation: u64,
        warmup: Option<&WardrobeWarmup>,
    ) -> PatchApplication {
        let request_is_current = || {
            self.generations_are_current(request_model_generation, request_outfit_generation)
                && patch_request_sequence
                    .is_none_or(|sequence| sequence == self.patch_request_sequence.load(Relaxed))
        };
        if !request_is_current() {
            return PatchApplication::Superseded(self.current_visible_fallback_look());
        }
        let started = std::time::Instant::now();
        let owner_look = self.outfit_patch_owner_look();
        let unchanged = || {
            let fallback = if self.visible_outfit_snapshot().is_some() {
                self.current_visible_fallback_look()
            } else {
                nonzero_look(owner_look).or_else(|| nonzero_look(self.merge_current.load(Relaxed)))
            };
            PatchApplication::Unchanged(fallback)
        };
        let Some(plan) = self.outfit_patch_plan(&patch, incoming_outfit, owner_look) else {
            return unchanged();
        };
        let ready = match warmup {
            Some(WardrobeWarmup::Ready(key)) if key.matches(request_model_generation, &plan) => {
                self.cached_composition_ptr(key.cache_key).filter(|look| {
                    self.wardrobe_composition_identity(*look)
                        .is_some_and(|identity| {
                            look_pieces(identity.as_ptr() as u64)
                                .is_some_and(|actual| plan.accepts(&actual))
                                && request_is_current()
                                && self.promote_wardrobe_composition(*look, identity)
                        })
                })
            }
            _ => None,
        };
        let composed = match ready {
            Some(look) => CachedComposition {
                look: Some(look),
                count: 0,
                busy: false,
                from_cache: true,
            },
            None => self.compose_cached(&plan.all, plan.filed, plan.version, &plan.base),
        };
        let Some(look) = composed.look.filter(|look| {
            ready.is_some() || look_pieces(*look as u64).is_some_and(|actual| plan.accepts(&actual))
        }) else {
            if let Some(invalid) = composed.look {
                self.forget_invalid_composition(
                    merge_signature(&plan.all, plan.filed, plan.version),
                    invalid,
                );
                say(format_args!(
                    "{} wears: rejected incomplete shop/wardrobe patch output; the requested change was not visible with the complete model body and hair (added {}, removed {}, appearance +{}, -{})",
                    self.name
                    , shown(&plan.applied.added)
                    , shown(&plan.applied.removed)
                    , shown(&plan.applied.appearance_added)
                    , shown(&plan.applied.appearance_removed)
                ));
            }
            return unchanged();
        };
        // Composition can take long enough for the player to choose another item or model. An
        // old result must then be returned as superseded before it can mark preview ownership,
        // release a fixed preset, overwrite a newer pending commit, or install runtime state.
        if !request_is_current() {
            return PatchApplication::Superseded(self.current_visible_fallback_look());
        }
        if let Some(look) = ready {
            let signature = merge_signature(&plan.all, plan.filed, plan.version);
            if let Ok(mut cache) = self.merge_by_pieces.lock() {
                if cache.len() < MAX_MERGE_CACHE && !cache.iter().any(|(key, _)| *key == signature)
                {
                    cache.push((signature, look));
                }
            }
        }
        if let Some(warmup) = warmup {
            let outcome = match (warmup, ready) {
                (_, Some(_)) => "hit",
                (WardrobeWarmup::Untried, None) => "not attempted",
                _ => "miss",
            };
            say(format_args!(
                "{} wears: native wardrobe preview warmup {outcome}; confirmed preparation took {} ms",
                self.name, started.elapsed().as_millis()
            ));
        }
        if !transient_store_preview {
            self.clear_preserved_outfit();
        }
        // A store preview is not a completed purchase. It may be displayed over the fixed preset,
        // but it must not release or persist that preset until a non-transient request succeeds.
        let release_fixed_preset = settings::fixed_preset()
            && transient_patch_may_persist_user_state(transient_store_preview);
        if release_fixed_preset && !settings::select_user_preset() {
            say(format_args!(
                "{} wears: could not persist the single-item preset release; keeping the current outfit",
                self.name
            ));
            return unchanged();
        }
        if transient_store_preview {
            self.remember_transient_store_look(look, patch_request_sequence);
        }
        let OutfitPatchPlan {
            all,
            base,
            appearance,
            owned_candidates,
            replace_model_order,
            replaced_tail,
            ..
        } = plan;
        let mut commit = OutfitRuntimeCommit {
            look,
            model_generation: request_model_generation,
            outfit_generation: request_outfit_generation,
            wearing_pieces: Some(all.clone()),
            model_order: replace_model_order.then(|| all.clone()),
            merge_base: Some(base),
            merge_appearance: Some(appearance),
            game_outfit_candidates: Some(owned_candidates),
            clear_wardrobe_cache: true,
            ..OutfitRuntimeCommit::default()
        };
        // Mark this as a mod-owned composition so the dress hook never calls the game's file
        // loader on the produced look. Repeated loader submissions on a composed look have
        // previously hit the game's duplicate-initialization guard.
        let key_item = patch
            .added
            .first()
            .or_else(|| patch.appearance_added.first())
            .copied()
            .unwrap_or((0, 0));
        self.remember_made_look((key_item.0, key_item.1, owner_look as u64), look);
        if release_fixed_preset {
            self.remember_user_look(look as u64);
            self.preset_once.store(true, Relaxed);
            self.cancel_delayed_applications();
            // The current operation caused the generation advance. Re-stamp its runtime commit
            // and ownership token with the new values; retaining the pre-release values made the
            // first refused application lose its retry and made successful store retries appear
            // stale immediately after they were composed.
            commit.model_generation = self.model_generation_now();
            commit.outfit_generation = self.outfit_generation_now();
            if patch_request_sequence.is_some() {
                patch_request_sequence = Some(self.patch_request_sequence.load(Relaxed));
            }
            if defer_commit {
                // The pending wardrobe copy is outside this call and still carries its old token.
                // Keep a queued later stage aligned while the caller adopts the reset generation
                // when this exact operation returns `ComposedAfterReset`.
                if let Ok(mut pending) = self.wardrobe_pending.lock() {
                    if let Some(pending) = pending.as_mut() {
                        if pending.generation == self.model_generation_now() {
                            pending.outfit_generation = self.outfit_generation_now();
                        }
                    }
                }
            }
            say(format_args!(
                "{} wears: single-item shop patch {} was composed over the active preset and released its lock",
                self.name,
                if patch.added.len() == 1 {
                    format!("{}:{:#010x}", key_item.0, key_item.1)
                } else {
                    format!("{} items", patch.added.len())
                }
            ));
        } else if replaced_tail > 0
            || patch.added.len() > 1
            || !patch.appearance_added.is_empty()
            || !patch.appearance_removed.is_empty()
        {
            say(format_args!(
                "{} wears: outfit delta composed over the visible outfit: added {}, removed {}, appearance +{}, -{}, displaced tail {}",
                self.name,
                shown(&patch.added),
                shown(&patch.removed),
                shown(&patch.appearance_added),
                shown(&patch.appearance_removed),
                replaced_tail
            ));
        }
        if defer_commit {
            let commit_model_generation = commit.model_generation;
            let commit_outfit_generation = commit.outfit_generation;
            if let Ok(mut pending) = self.pending_outfit_commit.lock() {
                *pending = Some(PendingOutfitCommit {
                    commit,
                    model_generation: commit_model_generation,
                    outfit_generation: commit_outfit_generation,
                    patch_request_sequence,
                });
            }
        } else {
            // The composition may finish after a newer click. Commit with the generations captured
            // when this request began; never re-stamp a stale result with the current generation.
            if !self.commit_outfit_runtime(&commit) {
                return PatchApplication::Superseded(self.current_visible_fallback_look());
            }
            if !transient_store_preview {
                self.remember_player_look(look as u64);
            }
        }
        if release_fixed_preset {
            PatchApplication::ComposedAfterReset(look as u64)
        } else {
            PatchApplication::Composed(look as u64)
        }
    }

    /// Build one original-outfit candidate and accept it only when the selected model's body,
    /// requested garments and requested hair are all present. Returning the invalid produced look
    /// lets the caller decide whether to retry or switch to a model-hair fallback without caching
    /// a bald look under the same signature.
    #[allow(clippy::type_complexity)]
    fn compose_original_outfit_candidate(
        &self,
        all: &Pieces,
        signature: u64,
        destination_filed: u32,
        base: &Pieces,
        clothing: &Pieces,
        appearance: &Pieces,
    ) -> (Option<usize>, Option<usize>, u32, bool, bool, bool) {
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
            let actual = look_pieces(look as u64);
            let complete = actual
                .as_ref()
                .is_some_and(|pieces| composition_is_complete(pieces, base, clothing));
            let hair_ok = actual
                .as_ref()
                .is_some_and(|pieces| composition_keeps_requested_hair(pieces, appearance));
            if complete && hair_ok {
                self.remember_made_look((0, 0, 0), look);
                return (Some(look), None, all.len() as u32, false, true, false);
            }
            self.forget_invalid_composition(signature, look);
            say(format_args!(
                "{} wears: discarded a cached original outfit whose body, garments or requested hair was incomplete",
                self.name
            ));
            if let Some(pieces) = actual {
                let hair_missing = !composition_keeps_requested_hair(&pieces, appearance);
                if complete && hair_missing {
                    return (None, None, all.len() as u32, false, false, true);
                }
            }
        }
        if let Some(entry) = self.take_pending_composition(signature) {
            let look = entry.look;
            let expired = entry.since.elapsed() >= PENDING_COMPOSITION_GRACE
                || !self.composition_state_is_owned(look);
            if expired {
                self.release_unreadable_composition(look);
            } else {
                match look_pieces(look as u64) {
                    Some(pieces) => {
                        let complete = composition_is_complete(&pieces, base, clothing);
                        let hair_ok = composition_keeps_requested_hair(&pieces, appearance);
                        if complete && hair_ok {
                            self.clear_pending_composition(signature, look);
                            self.remember_made_look((0, 0, 0), look);
                            if let Ok(mut made) = self.merge_by_pieces.lock() {
                                if made.len() < MAX_MERGE_CACHE {
                                    made.push((signature, look));
                                }
                            }
                            return (Some(look), None, all.len() as u32, false, true, false);
                        }
                        self.clear_pending_composition(signature, look);
                        self.forget_invalid_composition(signature, look);
                        self.release_unreadable_composition(look);
                        if complete && !hair_ok {
                            return (None, None, all.len() as u32, false, false, true);
                        }
                    }
                    None => {
                        // The archive lookup can lag behind the composer by a few frames.
                        // Keep this exact state and retry its readable check instead of building
                        // another look and charging the original-clothes load to failure backoff.
                        if self.restore_pending_composition(entry) {
                            return (None, Some(look), all.len() as u32, false, false, false);
                        }
                        self.release_unreadable_composition(look);
                        return (None, None, all.len() as u32, false, false, false);
                    }
                }
            }
        }
        let (produced, count, busy) = self.compose(all, destination_filed);
        let Some(look) = produced else {
            return (None, None, count, busy, false, false);
        };
        let Some(actual) = look_pieces(look as u64) else {
            if self.remember_pending_composition(signature, look) {
                return (None, Some(look), count, false, false, false);
            }
            self.release_unreadable_composition(look);
            return (None, None, count, false, false, false);
        };
        let complete = composition_is_complete(&actual, base, clothing);
        let hair_ok = composition_keeps_requested_hair(&actual, appearance);
        if complete && hair_ok {
            self.clear_pending_composition(signature, look);
            self.remember_made_look((0, 0, 0), look);
            if let Ok(mut made) = self.merge_by_pieces.lock() {
                if made.len() < MAX_MERGE_CACHE {
                    made.push((signature, look));
                }
            }
            return (Some(look), None, count, busy, false, false);
        }
        self.clear_pending_composition(signature, look);
        self.forget_invalid_composition(signature, look);
        self.release_unreadable_composition(look);
        (None, None, count, busy, false, !hair_ok)
    }

    /// "Lucia's clothes": for an outfit with Lucia's own body in it, a look put together by the
    /// game's composer from the pieces of the look the lead wears (the character's body and
    /// clothes) and then the outfit's pieces without Lucia's body parts, as the game's wardrobe
    /// adds a garment to what a ped wears. Kept until another outfit is asked for or a session
    /// starts. `None`: off, not such an outfit, or it could not be made.
    /// `rebuilt`: an outfit the game put together on such a look (it holds the character's body
    /// and may hold Lucia's hair back, seen 2026-12-08): made again the same way.
    fn clothes_merged(&self, appearance: u64, rebuilt: bool) -> Option<u64> {
        let source_look = self.request_original_outfit_files_once(appearance)?;
        let id = u32::from_le_bytes(source_look[..4].try_into().ok()?);
        let filed = u32::from_le_bytes(source_look[4..8].try_into().ok()?);
        let pieces = look_pieces(source_look.as_ptr() as u64)?;
        let made = self.clothes_merged_from_parts(id, filed, pieces, rebuilt, true, false);
        if made.is_some() {
            crate::overlay::finish_progress_for("原版服装", "原版服装已应用");
        }
        made
    }

    fn clothes_merged_from_parts(
        &self,
        id: u32,
        filed: u32,
        pieces: Pieces,
        rebuilt: bool,
        queue_if_unready: bool,
        defer_commit: bool,
    ) -> Option<u64> {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        self.clothes_merged_from_parts_for(
            id,
            filed,
            pieces,
            rebuilt,
            queue_if_unready,
            defer_commit,
            request_model_generation,
            request_outfit_generation,
        )
    }

    fn clothes_merged_from_parts_for(
        &self,
        id: u32,
        filed: u32,
        pieces: Pieces,
        rebuilt: bool,
        queue_if_unready: bool,
        defer_commit: bool,
        request_model_generation: u64,
        request_outfit_generation: u64,
    ) -> Option<u64> {
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            return None;
        }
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
        if queue_if_unready && !crate::overlay::progress_loading() {
            crate::overlay::begin_progress("正在读取露西亚原版服装");
        }
        if queue_if_unready {
            crate::overlay::update_progress_for("原版服装", 28, "正在读取露西亚原版服装");
        }
        // Rebuild from the selected model's stable physical identity and the player's independent
        // appearance baseline. Re-splitting the transient guest composition here misclassified a
        // live/custom model as fixed Mandy and let the game's clothing-only record replace its
        // head and hair, which showed up as a black/missing face after returning from a preset.
        let (base, mut current_appearance, current_clothing, _, model_filed, selected_pieces) =
            match self.current_composition_layers() {
                Ok(layers) => {
                    self.clear_original_clothes_retry();
                    layers
                }
                Err(_) => {
                    if queue_if_unready
                        && self.queue_original_clothes_retry_for(
                            id,
                            filed,
                            &pieces,
                            rebuilt,
                            request_model_generation,
                            request_outfit_generation,
                        )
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
        let model_baseline = self
            .model_appearance
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        if !requested_appearance.is_empty() {
            let previous_owned = self
                .game_outfit_appearance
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
        let retained_current_appearance = current_appearance.clone();
        let mut appearance =
            merge_lucia_clothes_appearance(&retained_current_appearance, &requested_appearance);
        let fallback_appearance = original_outfit_fallback_appearance(
            &retained_current_appearance,
            &model_baseline,
            &requested_appearance,
        );
        let presentation = self.known_model_presentation(&base, &current_appearance);
        let wearable = complete_outfit_wearable_layers(
            &pieces,
            &presentation,
            &requested_appearance,
            &requested_clothing,
            &current_clothing,
        );
        let required_clothing = if requested_clothing.is_empty() {
            clothing_part(&wearable, ClothingPart::Whole)
        } else {
            requested_clothing
        };
        let extra_layers = wearable
            .iter()
            .filter(|piece| !required_clothing.contains(piece))
            .count();
        if base.is_empty() {
            return None;
        }
        // The body comes from the currently selected model, while `filed` was read from the
        // incoming Lucia outfit record. Composing the selected model's components under Lucia's
        // archive produced a look containing the right hashes but without the selected model's
        // head/skin/body meshes (for example Vicki appeared as hair, dress, teeth and shoes).
        // Always file the result under the destination model that owns the body layers.
        let destination_filed = destination_filed(model_filed, filed);
        let order = self.inherited_model_order(&selected_pieces);
        let mut all = merge_inherited_model_order(&order, &base, &appearance, &wearable);
        let mut signature = original_outfit_composition_signature(&all, destination_filed);
        let fallback_all =
            merge_inherited_model_order(&order, &base, &fallback_appearance, &wearable);
        let fallback_signature =
            original_outfit_composition_signature(&fallback_all, destination_filed);
        let stale = self.merge_stale.load(Relaxed);
        let recently_failed = |candidate_signature: u64| {
            !stale
                && self.merge_failed.lock().is_ok_and(|failed| {
                    failed.iter().any(|(key, at)| {
                        *key == candidate_signature && at.elapsed() < MERGE_FAILURE_BACKOFF
                    })
                })
        };
        let compose_started = std::time::Instant::now();
        if queue_if_unready {
            crate::overlay::update_progress_for("原版服装", 56, "正在合成原版服装");
        }
        let mut candidate = if recently_failed(signature) {
            (None, None, 0, false, false, false)
        } else {
            self.compose_original_outfit_candidate(
                &all,
                signature,
                destination_filed,
                &base,
                &required_clothing,
                &appearance,
            )
        };
        let mut used_hair_fallback = false;
        if candidate.0.is_none() && candidate.5 && fallback_appearance != appearance {
            say(format_args!(
                "{} wears: original Lucia outfit hair could not be composed on this model; retaining the selected model's own hair instead of leaving it bald",
                self.name
            ));
            appearance = fallback_appearance;
            all = fallback_all;
            signature = fallback_signature;
            used_hair_fallback = true;
            candidate = if recently_failed(signature) {
                (None, None, 0, false, false, false)
            } else {
                self.compose_original_outfit_candidate(
                    &all,
                    signature,
                    destination_filed,
                    &base,
                    &required_clothing,
                    &appearance,
                )
            };
        }
        let compose_ms = compose_started.elapsed().as_millis();
        let (look, produced, count, busy, _from_cache, hair_missing) = candidate;
        let out = produced.map_or([0u8; 12], |l| {
            let mut b = [0u8; 12];
            mem::bytes(l, &mut b);
            b
        });
        let made = look.is_some();
        if queue_if_unready {
            crate::overlay::update_progress_for(
                "原版服装",
                if made { 78 } else { 66 },
                if made {
                    "正在应用原版服装"
                } else {
                    "正在等待原版服装资源"
                },
            );
        }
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
                    "{} wears: Lucia clothes: outfit {id:#010x}:{filed:#010x} -> destination {destination_filed:#010x} has {} pieces, {} decoded clothing + {} native outfit/accessory layers; {} selected-model body layers + {} appearance layers + {} outfit layers composed in {} ms into {} pieces{}: {}; appearance: {}; outfit: {}",
                    self.name,
                    pieces.len(),
                    wearable.len(),
                    extra_layers,
                    base.len(),
                    appearance.len(),
                    wearable.len(),
                    compose_ms,
                    count,
                    if used_hair_fallback { " (model-hair fallback)" } else { "" },
                    if made { format!("the look made is {:02x?}", &out[..]) } else { "no look came of it, the worn look is put on".to_string() },
                    if appearance.is_empty() { "none".to_string() } else { format!("{makeup} makeup, {tattoos} tattoos, {}", shown(&appearance)) },
                    shown(&wearable)
                ));
            } else {
                say(format_args!(
                    "{} wears: Lucia clothes: {} layers composed in {} ms into {} pieces{} (details omitted after {} reads)",
                    self.name,
                    all.len(),
                    compose_ms,
                    count,
                    if used_hair_fallback { " (model-hair fallback)" } else { "" },
                    VERBOSE_LOOK_LOGS
                ));
            }
        }
        if !made && !busy {
            if !self.generations_are_current(request_model_generation, request_outfit_generation) {
                return None;
            }
            let pending_files =
                produced.is_some_and(|look| self.pending_composition_matches(signature, look));
            if pending_files {
                say(format_args!(
                    "{} wears: composed original outfit files are still registering; keeping the exact look for the next retry",
                    self.name
                ));
            } else if produced.is_some() {
                say(format_args!(
                    "{} wears: rejected an incomplete original outfit instead of applying or caching clothes without the selected-model body, requested garments or hair",
                    self.name
                ));
            } else if let Ok(mut failed) = self.merge_failed.lock() {
                failed.retain(|(_, at)| at.elapsed() < MERGE_FAILURE_BACKOFF);
                if failed.len() < MAX_MERGE_CACHE {
                    failed.push((signature, std::time::Instant::now()));
                }
            }
            if queue_if_unready
                && self.queue_original_clothes_retry_for(
                    id,
                    filed,
                    &pieces,
                    rebuilt,
                    request_model_generation,
                    request_outfit_generation,
                )
            {
                say(format_args!(
                    "{} wears: original Lucia outfit {id:#010x}:{filed:#010x} will retry after the selected model's face, body, hair and requested garments are all resident{}",
                    self.name,
                    if hair_missing { " (requested hairstyle was omitted)" } else { "" }
                ));
            }
        }
        let look = look?;
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            return None;
        }
        // Commit tracking only after the composer (or its exact cache hit) succeeds. Updating it
        // before a busy/failed compose made the next retry clean up layers for an outfit that was
        // never shown, which could remove the selected model's hair or current garments.
        let commit_merged_state = |look: usize| -> bool {
            let commit = OutfitRuntimeCommit {
                look,
                model_generation: request_model_generation,
                outfit_generation: request_outfit_generation,
                merge_base: Some(base.clone()),
                merge_appearance: (!requested_appearance.is_empty()).then(|| appearance.clone()),
                record_game_outfit: !requested_appearance.is_empty(),
                clear_wardrobe_cache: true,
                ..OutfitRuntimeCommit::default()
            };
            if defer_commit {
                let model_generation = commit.model_generation;
                let outfit_generation = commit.outfit_generation;
                let Ok(mut pending) = self.pending_outfit_commit.lock() else {
                    return false;
                };
                *pending = Some(PendingOutfitCommit {
                    commit,
                    model_generation,
                    outfit_generation,
                    patch_request_sequence: None,
                });
                true
            } else {
                self.commit_outfit_runtime(&commit)
            }
        };
        if !commit_merged_state(look) {
            return None;
        }
        self.remember_made_look(key, look);
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.retain(|(failed_key, _)| *failed_key != signature);
        }
        Some(look as u64)
    }

    /// A look made by the game's composer from `pieces`, in that order (for one place, the
    /// game keeps the piece added last), and its count of pieces. `filed`: the hash given to
    /// a look the composer leaves without one.
    fn compose(&self, pieces: &[(u32, u32)], filed: u32) -> (Option<usize>, u32, bool) {
        self.compose_with_eviction(pieces, filed, true)
    }

    fn composition_state_is_owned(&self, look: usize) -> bool {
        self.merge_states
            .lock()
            .is_ok_and(|states| states.iter().any(|state| state.look_ptr() == look))
    }

    fn restore_pending_composition(&self, entry: PendingComposition) -> bool {
        if !self.composition_state_is_owned(entry.look) {
            return false;
        }
        let Ok(mut pending) = self.pending_compositions.lock() else {
            return false;
        };
        let (signature, look) = (entry.signature, entry.look);
        pending.retain(|held| {
            held.signature != signature
                && held.look != look
                && held.since.elapsed() < PENDING_COMPOSITION_GRACE
        });
        if pending.len() >= MAX_MERGE_STATES {
            return false;
        }
        pending.push(entry);
        true
    }

    fn remember_pending_composition(&self, signature: u64, look: usize) -> bool {
        self.restore_pending_composition(PendingComposition {
            signature,
            look,
            since: std::time::Instant::now(),
        })
    }

    /// Takes one pending look together with its original deadline. `None` means no pending entry
    /// existed for this signature.
    fn take_pending_composition(&self, signature: u64) -> Option<PendingComposition> {
        let entry = {
            let mut pending = self.pending_compositions.lock().ok()?;
            let position = pending
                .iter()
                .position(|entry| entry.signature == signature)?;
            pending.remove(position)
        };
        Some(entry)
    }

    fn clear_pending_composition(&self, signature: u64, look: usize) {
        if let Ok(mut pending) = self.pending_compositions.lock() {
            pending.retain(|entry| entry.signature != signature && entry.look != look);
        }
    }

    fn pending_composition_matches(&self, signature: u64, look: usize) -> bool {
        self.pending_compositions.lock().is_ok_and(|pending| {
            pending.iter().any(|entry| {
                entry.signature == signature
                    && entry.look == look
                    && entry.since.elapsed() < PENDING_COMPOSITION_GRACE
            })
        })
    }

    fn wardrobe_composition_identity(&self, look: usize) -> Option<[u8; 16]> {
        // A copied identity can be validated without extending the lifetime of a cache pointer.
        self.merge_states.lock().ok()?.iter().find_map(|state| {
            (state.wardrobe_speculative && state.look_ptr() == look).then(|| *state.look)
        })
    }

    fn promote_wardrobe_composition(&self, look: usize, identity: [u8; 16]) -> bool {
        // Verify pointer and identity together; an evicted state cannot be submitted to dress.
        self.merge_states.lock().is_ok_and(|mut states| {
            states
                .iter_mut()
                .find(|state| {
                    state.wardrobe_speculative
                        && state.look_ptr() == look
                        && *state.look == identity
                })
                .is_some_and(|state| {
                    state.wardrobe_speculative = false;
                    true
                })
        })
    }

    fn compose_with_eviction(
        &self,
        pieces: &[(u32, u32)],
        filed: u32,
        allow_eviction: bool,
    ) -> (Option<usize>, u32, bool) {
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
                if allow_eviction && self.merge_stale.swap(false, Relaxed) {
                    for held in states.drain(..) {
                        (c.clear)(held.state);
                        (c.release)(held.state);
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
                    self.forget_all_composer_pointers_after_reset();
                }
                // Only one unpublished wardrobe preview may occupy the pool. Once Apply adopts
                // it, it has the same lifetime and protection as a normal composition.
                let old_preview = states.iter().position(|held| held.wardrobe_speculative);
                let eviction = if !allow_eviction && !self.merge_stale.load(Relaxed) {
                    old_preview
                } else if allow_eviction && states.len() >= MAX_MERGE_STATES {
                    let protected = self.protected_composition_ptrs();
                    old_preview.or_else(|| {
                        states
                            .iter()
                            .position(|held| !protected.contains(&held.look_ptr()))
                    })
                } else {
                    None
                };
                if let Some(position) = eviction {
                    let old = states.remove(position);
                    let old_look = old.look_ptr();
                    (c.clear)(old.state);
                    (c.release)(old.state);
                    self.invalidate_released_composition_ptr(old_look);
                }
                let (mut fresh, mut reused) = (0u32, 0u8);
                if states.len() < MAX_MERGE_STATES
                    && (allow_eviction || !self.merge_stale.load(Relaxed))
                {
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
                        let mut look = Box::new([0u8; 16]);
                        look[..12].copy_from_slice(&out.0[..12]);
                        let held = MergeState {
                            state: fresh,
                            look,
                            wardrobe_speculative: !allow_eviction,
                        };
                        produced_look = held.look_ptr();
                        states.push(held);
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

    fn cached_composition_ptr(&self, signature: u64) -> Option<usize> {
        if self.merge_stale.load(Relaxed) {
            return None;
        }
        self.merge_by_pieces.lock().ok().and_then(|made| {
            made.iter()
                .find(|entry| entry.0 == signature)
                .map(|entry| entry.1)
        })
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
        let cached = self.cached_composition_ptr(signature);
        if let Some(look) = cached {
            let actual = look_pieces(look as u64);
            let complete = actual
                .as_ref()
                .is_some_and(|actual| composition_has_identity(actual, required_identity));
            if complete {
                self.remember_made_look((0, 0, 0), look);
                return CachedComposition {
                    look: Some(look),
                    count: 0,
                    busy: false,
                    from_cache: true,
                };
            }
            if actual.is_none() {
                self.release_unreadable_composition(look);
                say(format_args!(
                    "{} wears: released a cached composer record that was no longer readable",
                    self.name
                ));
            } else {
                self.forget_invalid_composition(signature, look);
                say(format_args!(
                    "{} wears: discarded a cached composition that lacked the current model's complete head/body/skin identity",
                    self.name
                ));
            }
        }
        if let Some(entry) = self.take_pending_composition(signature) {
            let pending_look = entry.look;
            if entry.since.elapsed() >= PENDING_COMPOSITION_GRACE
                || !self.composition_state_is_owned(pending_look)
            {
                self.release_unreadable_composition(pending_look);
            } else {
                match look_pieces(pending_look as u64) {
                    Some(actual) if composition_has_identity(&actual, required_identity) => {
                        self.clear_pending_composition(signature, pending_look);
                        self.remember_made_look((0, 0, 0), pending_look);
                        if let Ok(mut made) = self.merge_by_pieces.lock() {
                            if made.len() < MAX_MERGE_CACHE {
                                made.push((signature, pending_look));
                            }
                        }
                        return CachedComposition {
                            look: Some(pending_look),
                            count: 0,
                            busy: false,
                            from_cache: true,
                        };
                    }
                    Some(_) => {
                        self.clear_pending_composition(signature, pending_look);
                        self.forget_invalid_composition(signature, pending_look);
                        self.release_unreadable_composition(pending_look);
                    }
                    None => {
                        if self.restore_pending_composition(entry) {
                            return CachedComposition {
                                look: None,
                                count: 0,
                                busy: false,
                                from_cache: true,
                            };
                        }
                        self.release_unreadable_composition(pending_look);
                    }
                }
            }
        }
        let (produced, count, busy) = self.compose(pieces, filed);
        let mut look = None;
        if let Some(candidate) = produced {
            match look_pieces(candidate as u64) {
                Some(actual) if composition_has_identity(&actual, required_identity) => {
                    look = Some(candidate);
                }
                Some(_) => {
                    self.forget_invalid_composition(signature, candidate);
                    say(format_args!(
                        "{} wears: rejected an incomplete composition instead of caching it ({} requested pieces)",
                        self.name,
                        pieces.len()
                    ));
                }
                None => {
                    if self.remember_pending_composition(signature, candidate) {
                        say(format_args!(
                            "{} wears: retained the exact composer record while its model resources finish registering",
                            self.name
                        ));
                    } else {
                        self.release_unreadable_composition(candidate);
                    }
                }
            }
        }
        if let Some(look) = look {
            self.remember_made_look((0, 0, 0), look);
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
    /// clothing plus the game's complete dancer/nudist upper, lower and pubic anatomy layers.
    /// Made once a model/outfit session and rebuilt when the active body changes.
    fn naked_made(&self) -> Option<u64> {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        let selected_id = self.selected_model_id();
        let have = self.naked_look.load(Relaxed);
        if have != 0 && !self.merge_stale.load(Relaxed) {
            if look_pieces(have as u64).is_some_and(|pieces| {
                if !selected_model_identity_complete(&pieces, selected_id) {
                    return false;
                }
                let (base, _, _) = split_guest_layers_for_character(&pieces, selected_id);
                let anatomy = naked_anatomy_for_base(&base);
                naked_anatomy_is_present(&pieces, &anatomy)
            }) {
                return Some(have as u64);
            }
            self.naked_look.store(0, Relaxed);
            say(format_args!(
                "{} wears: discarded an incomplete cached naked look; rebuilding after the model identity is resident",
                self.name
            ));
        }

        // The anatomy layers only exist while every wardrobe that owns them is resident. Keep
        // exact model+outfit handles first; waiting here avoids composing a guaranteed-incomplete
        // look every few frames while those files stream in.
        if request_naked_anatomy_models(true) == Some(false) {
            return None;
        }
        crate::overlay::update_progress(68, "正在合成完整裸装外观");

        // Build from the stable selected-model composition, never from a clothing-only snapshot.
        // The previous implementation filtered the current worn record and failed whenever a
        // preset or naked cache already contained no classified garment.
        let (base, appearance, _, _, model_filed, current_pieces) =
            self.current_composition_layers().ok()?;
        let clean_base: Pieces = base
            .into_iter()
            .filter(|piece| !is_naked_anatomy(piece.0) && !NAKED_MORE_CLOTHING.contains(&piece.0))
            .collect();
        if clean_base.is_empty() {
            return None;
        }
        let clean_appearance: Pieces = appearance
            .into_iter()
            .filter(|piece| {
                !is_naked_anatomy(piece.0)
                    && !NAKED_MORE_CLOTHING.contains(&piece.0)
                    && clothing::slot(piece.0).is_none()
                    && !zrox::is_clothing(piece.0)
                    && !is_guest_garment(piece.0)
            })
            .collect();
        let anatomy = naked_anatomy_for_base(&clean_base);
        if anatomy.iter().any(|piece| is_naked_lower_anatomy(piece.0)) && !hold_naked_lower_tag() {
            say(format_args!(
                "{} wears: naked anatomy tag unavailable; lower anatomy may stay hidden",
                self.name
            ));
        }

        let order = self.inherited_model_order(&current_pieces);
        let mut bare = merge_inherited_model_order(&order, &clean_base, &clean_appearance, &[]);
        for piece in &anatomy {
            if !bare.contains(piece) {
                bare.push(*piece);
            }
        }
        if bare.is_empty() || !selected_model_identity_complete(&bare, selected_id) {
            return None;
        }
        let filed = destination_filed(model_filed, self.filed.load(Relaxed) as u32);
        let signature = merge_signature(&bare, filed, NAKED_COMPOSITION_VERSION);
        let valid = |pieces: &Pieces| {
            selected_model_identity_complete(pieces, selected_id)
                && naked_anatomy_is_present(pieces, &anatomy)
        };
        let mut look = None;
        if let Some(entry) = self.take_pending_composition(signature) {
            let pending_look = entry.look;
            let expired = entry.since.elapsed() >= PENDING_COMPOSITION_GRACE
                || !self.composition_state_is_owned(pending_look);
            if expired {
                self.release_unreadable_composition(pending_look);
            } else {
                match look_pieces(pending_look as u64) {
                    Some(actual) if valid(&actual) => {
                        self.clear_pending_composition(signature, pending_look);
                        look = Some(pending_look);
                    }
                    Some(_) => {
                        self.clear_pending_composition(signature, pending_look);
                        self.forget_invalid_composition(signature, pending_look);
                        self.release_unreadable_composition(pending_look);
                    }
                    None => {
                        if self.restore_pending_composition(entry) {
                            return None;
                        }
                        self.release_unreadable_composition(pending_look);
                        return None;
                    }
                }
            }
        }
        if look.is_none() {
            let (produced, _count, _) = self.compose(&bare, filed);
            let Some(produced) = produced else {
                return None;
            };
            let Some(actual) = look_pieces(produced as u64) else {
                if self.remember_pending_composition(signature, produced) {
                    say(format_args!(
                        "{} wears: naked composer returned an owned look whose files are still registering; keeping it for the next retry",
                        self.name
                    ));
                } else {
                    self.release_unreadable_composition(produced);
                }
                return None;
            };
            if !valid(&actual) {
                self.clear_pending_composition(signature, produced);
                self.forget_invalid_composition(signature, produced);
                self.release_unreadable_composition(produced);
                return None;
            }
            self.clear_pending_composition(signature, produced);
            look = Some(produced);
        }
        let look = look?;
        if !self.generations_are_current(request_model_generation, request_outfit_generation)
            || self.selected_model_id() != selected_id
        {
            say(format_args!(
                "{} wears: discarded a stale naked composition because a newer model or outfit request arrived",
                self.name
            ));
            return None;
        }
        say(format_args!(
            "{} wears: naked: complete dancer anatomy composed ({} body/appearance pieces, {} anatomy layers, no clothing): made",
            self.name,
            bare.len().saturating_sub(anatomy.len()),
            anatomy.len()
        ));
        self.naked_look.store(look, Relaxed);
        Some(look as u64)
    }

    /// While a live-model transition temporarily hides the local ped's resolved record, keep
    /// collecting the anatomy owners and compose Naked as soon as they are resident. Applying the
    /// composed look still waits for the normal ownership check; once made, the apply window is
    /// parked so it cannot time out before the model becomes resolved again.
    fn prepare_naked_during_transition(&self) {
        maintain_naked_lower_tag();
        if self.naked.load(Relaxed) {
            return;
        }
        let left = self.naked_retry.load(Relaxed);
        if left == 0 {
            return;
        }
        let remaining = left - 1;
        self.naked_retry.store(remaining, Relaxed);
        if remaining % 5 == 0 {
            if self.naked_made().is_some() {
                self.naked.store(true, Relaxed);
                self.naked_retry.store(NAKED_APPLY_RETRY_FRAMES, Relaxed);
                crate::overlay::update_progress(92, "正在等待模型完成后应用裸装");
                say(format_args!(
                    "{} wears: naked anatomy finished preparing during the model transition",
                    self.name
                ));
                return;
            }
        }
        if remaining == 0 {
            self.naked_retry.store(0, Relaxed);
            release_naked_lower_tag();
            crate::overlay::cancel_progress();
            crate::overlay::set_status("裸装来源资源加载超时；当前外观保持不变");
        }
    }

    /// Anatomy-owner wardrobes are cold after a game launch. Start retaining them once the world
    /// is stable so clicking Naked does not begin an 8-model streaming wait measured in tens of
    /// seconds. The C++ layer independently refreshes these handles after session recycles.
    fn prewarm_naked_sources(&self) {
        if self.index != 0
            || self.naked.load(Relaxed)
            || self.naked_retry.load(Relaxed) != 0
            || !self.composition_ready()
        {
            return;
        }
        let _ = request_naked_anatomy_models(false);
    }

    /// Appearance baseline used only to prove that a cached native/save look still has hair. Prefer
    /// the selected model's retained baseline; fall back to the session model record while startup
    /// is still populating it.
    fn selected_model_hair_baseline(&self) -> Pieces {
        if let Ok(baseline) = self.model_appearance.lock() {
            if !baseline.is_empty() {
                return baseline.clone();
            }
        }
        if let Ok(baseline) = self.merge_appearance.lock() {
            if !baseline.is_empty() {
                return baseline.clone();
            }
        }
        if let Ok(presentation) = self.session_model_presentation.lock() {
            if presentation
                .iter()
                .any(|(component, _)| is_guest_hair_style(*component))
            {
                return presentation
                    .iter()
                    .copied()
                    .filter(|(component, _)| is_guest_hair_style(*component))
                    .collect();
            }
        }
        let id = self.selected_model_id();
        let source = if id == "lucia" {
            self.own_look.load(Relaxed)
        } else {
            self.look.load(Relaxed)
        };
        look_pieces(source as u64)
            .map(|pieces| {
                split_guest_layers_for_character(&pieces, id)
                    .1
                    .into_iter()
                    .filter(|(component, _)| !is_known_model_body(*component))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn selected_model_hair_preserved(&self, pieces: &[(u32, u32)]) -> bool {
        let baseline = self.selected_model_hair_baseline();
        composition_preserves_hair_presence(pieces, &baseline)
    }

    /// Keep the per-model quick-switch cache aligned with the outfit the player actually changed
    /// into. Composer-owned looks are safe to retain; a transient native-game look invalidates the
    /// old entry so switching away and back can never restore an older hairstyle or clothing set.
    fn remember_live_model_state(&self, look: usize) {
        if self.index != 0 || settings::restore() || look < 0x1_0000 {
            return;
        }
        let id = self.selected_model_id();
        let made_here = self.merge_made_in_current_generation(look);
        let known_live = self.live_models.lock().ok().is_some_and(|live| {
            live.iter()
                .any(|entry| entry.id == id && entry.look == look)
        });
        if !made_here && !known_live {
            self.invalidate_live_model(id);
            return;
        }
        let Some(pieces) = look_pieces(look as u64).filter(|pieces| !pieces.is_empty()) else {
            self.invalidate_live_model(id);
            return;
        };
        let (base, mut appearance, _) = split_guest_layers_for_character(&pieces, id);
        if base.is_empty() || !selected_model_identity_complete(&base, id) {
            self.invalidate_live_model(id);
            return;
        }
        appearance.retain(|(component, _)| !is_known_model_body(*component));
        let (model_look, model_number, model_outfit) = if id == "lucia" {
            (self.own_look.load(Relaxed), self.number.load(Relaxed), 0u32)
        } else {
            (
                self.look.load(Relaxed),
                self.other_number.load(Relaxed),
                photos::by_id(id).map_or(
                    settings::look(self.index).min(MOST_LOOKS.saturating_sub(1)) as u32,
                    |row| row.index as u32,
                ),
            )
        };
        if model_look < 0x1_0000 || model_number == NO_MODEL as usize {
            self.invalidate_live_model(id);
            return;
        }
        let model_archive_filed = self.current_model_filed();
        let outfit_filed = mem::u32(look + 4).unwrap_or(model_archive_filed);
        let mut baseline = self
            .model_appearance
            .lock()
            .ok()
            .map(|held| held.clone())
            .unwrap_or_default();
        if baseline.is_empty() {
            if let Some(native) = look_pieces(model_look as u64) {
                let (_, native_appearance, _) = split_guest_layers_for_character(&native, id);
                baseline = native_appearance
                    .into_iter()
                    .filter(|(component, _)| !is_known_model_body(*component))
                    .collect();
            }
        }
        if !composition_preserves_hair_presence(&pieces, &baseline) {
            self.invalidate_live_model(id);
            return;
        }
        let Ok(mut live) = self.live_models.lock() else {
            return;
        };
        if let Some(entry) = live.iter_mut().find(|entry| entry.id == id) {
            if entry.model_baseline.is_empty() && !baseline.is_empty() {
                entry.model_baseline = baseline.clone();
            }
            entry.look = look;
            entry.model_look = model_look;
            entry.model_number = model_number as u32;
            entry.model_outfit = model_outfit;
            entry.model_archive_filed = model_archive_filed;
            entry.outfit_filed = outfit_filed;
            entry.pieces = pieces;
            entry.base = base;
            entry.appearance = appearance;
            return;
        }
        if baseline.is_empty() {
            // Without the model's native baseline the cache cannot distinguish player
            // hair/accessories from model defaults on a later switch; rebuilding is safer.
            return;
        }
        if live.len() >= 16 {
            live.remove(0);
        }
        live.push(LiveModelComposition {
            id: id.to_string(),
            look,
            model_look,
            model_number: model_number as u32,
            model_outfit,
            model_archive_filed,
            outfit_filed,
            pieces,
            base,
            model_baseline: baseline,
            appearance,
        });
    }

    /// Keep the final appearance the game is applying to the local player. The 16 bytes are
    /// copied because the game's outfit storage may only live for the dress call.
    fn remember_transient_store_look(&self, look: usize, patch_request_sequence: Option<u64>) {
        let mut identity = [0u8; 12];
        if !mem::bytes(look, &mut identity) {
            return;
        }
        if let Ok(mut current) = self.transient_store_look.lock() {
            *current = Some((
                identity,
                self.model_generation_now(),
                self.outfit_generation_now(),
                patch_request_sequence,
            ));
        }
    }

    fn is_current_transient_store_look(&self, look: u64) -> bool {
        let mut identity = [0u8; 12];
        if !mem::bytes(look as usize, &mut identity) {
            return false;
        }
        let patch_request_sequence = self.patch_request_sequence.load(Relaxed);
        self.transient_store_look.lock().is_ok_and(|current| {
            current.is_some_and(
                |(saved, model_generation, outfit_generation, owner_sequence)| {
                    saved == identity
                        && model_generation == self.model_generation_now()
                        && outfit_generation == self.outfit_generation_now()
                        && owner_sequence.is_none_or(|sequence| sequence == patch_request_sequence)
                },
            )
        })
    }

    fn remember_player_look(&self, look: u64) {
        if look < 0x1_0000 || self.naked.load(Relaxed) {
            return;
        }
        // A kind-1 look is one piece added on top, not the player's outfit.
        if mem::u8(look as usize + 8).is_some_and(|kind| kind & 0xf == 1) {
            return;
        }
        if self.is_current_transient_store_look(look) {
            // A store preview is a visual candidate, not a completed purchase. Keep it out of
            // Naked's restore slot and the per-model quick-switch cache; otherwise browsing can
            // later resurrect an item the player never bought.
            return;
        }
        if self.selected_model_needs_original_clothes_base()
            && !look_has_complete_selected_model(look, self.selected_model_id())
        {
            // This is normally a delayed echo from the model/outfit that was visible before a
            // model switch. The request path still composes its portable layers over the selected
            // model, but the old body/hair must not become the player's new appearance baseline.
            return;
        }
        // A real game wardrobe/barber change (not one of our composed looks) becomes the new
        // appearance baseline, so later presets keep the player's newest hair and make-up.
        let mut appearance_changed = false;
        if self.merge_current.load(Relaxed) as u64 != look {
            if let Some(pieces) = look_pieces(look) {
                let selected_id = self.selected_model_id();
                let appearance = player_appearance_baseline(&pieces, selected_id);
                if !appearance.is_empty() {
                    appearance_changed = self
                        .merge_appearance
                        .lock()
                        .ok()
                        .is_some_and(|held| !same_clothing_set(&held, &appearance));
                    self.remember_game_outfit_layers(&appearance, &appearance);
                    if let Ok(mut held) = self.merge_appearance.lock() {
                        *held = appearance;
                    }
                    self.merge_appearance_ready.store(true, Relaxed);
                }
            }
        }
        if appearance_changed {
            // Saved/default looks embed the appearance that was current when they were composed.
            // If the player changes hair, make-up or accessories outside the mod, those cached
            // looks must be rebuilt around the new appearance instead of restoring the old one.
            self.clear_saved_outfit_cache();
            self.clear_wardrobe_retry();
        }
        // The game just applied the authoritative local-player outfit. Refresh the clothing and
        // appearance baseline here as well, so a wardrobe, shop, story or accessory change made
        // outside the mod cannot leave later guest compositions using an old session look.
        self.note_pieces(look as usize, self.name);
        self.remember_live_model_state(look as usize);
        let mut bytes = [0u8; 16];
        if !mem::bytes(look as usize, &mut bytes) {
            return;
        }
        let Ok(mut saved) = self.naked_back.lock() else {
            return;
        };
        saved
            .get_or_insert_with(|| Box::new([0u8; 16]))
            .copy_from_slice(&bytes);
    }

    fn saved_player_look(&self) -> usize {
        self.naked_back
            .lock()
            .ok()
            .and_then(|saved| saved.as_ref().map(|look| look.as_ptr() as usize))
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
        saved
            .get_or_insert_with(|| Box::new([0u8; 16]))
            .copy_from_slice(&bytes);
    }

    fn saved_user_look(&self) -> usize {
        self.user_back
            .lock()
            .ok()
            .and_then(|saved| saved.as_ref().map(|look| look.as_ptr() as usize))
            .unwrap_or(0)
    }

    /// Capture only the visible garments. Head, body, hair and make-up remain owned by the
    /// selected protagonist model, so one saved default outfit is portable between all four
    /// supported fixed models and cannot restore another character's face.
    fn current_default_outfit(&self) -> Result<settings::SavedOutfit, String> {
        if !lead_owns_lucia_outfit_state(self.index) {
            return Err("默认服装只属于露西亚/Mandy 主角，不能从杰森保存".into());
        }
        if self.naked.load(Relaxed) {
            return Err("裸装状态下不能保存默认服装".into());
        }
        let visible = self.saved_player_look();
        if visible >= 0x1_0000 {
            if let Some(clothing) = look_pieces(visible as u64)
                .map(|pieces| clothing_part(&pieces, ClothingPart::Whole))
                .filter(|clothing| !clothing.is_empty())
            {
                let model_filed = self.current_model_filed();
                return Ok(settings::SavedOutfit {
                    filed: if model_filed != 0 {
                        model_filed
                    } else {
                        mem::u32(visible + 4).unwrap_or(0)
                    },
                    pieces: clothing,
                });
            }
        }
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
    fn native_look_for_clothing(
        &self,
        clothing: &[(u32, u32)],
        appearance: &[(u32, u32)],
    ) -> Option<usize> {
        if clothing.is_empty() || settings::custom_model().is_some() || settings::restore() {
            return None;
        }
        let key = settings::character(self.index).key;
        if key == 0 || self.other.load(Relaxed) != key {
            return None;
        }
        let selected_id = self.selected_model_id();
        let preserves_appearance =
            |pieces: &[(u32, u32)]| native_look_matches(pieces, clothing, appearance, selected_id);
        if !self.merge_stale.load(Relaxed) {
            let cached = self.native_clothing_match.lock().ok().and_then(|cache| {
                cache
                    .as_ref()
                    .map(|(key, clothing, look)| (*key, clothing.clone(), look.as_ptr() as usize))
            });
            if let Some((cached_key, cached_clothing, pointer)) = cached {
                if cached_key == key
                    && same_clothing_set(&cached_clothing, clothing)
                    && look_pieces(pointer as u64)
                        .is_some_and(|pieces| preserves_appearance(&pieces))
                {
                    if let Some(model) = lookup(key) {
                        // The source archive can be streamed out after switching to another
                        // model. Re-request the matched native look on every cache hit even
                        // though its copied look pointer is still stable.
                        let mut held = [0u8; 16];
                        if mem::bytes(pointer, &mut held) {
                            self.ask_model_files_once(model.number, held, pointer);
                            return Some(pointer);
                        }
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
            if !preserves_appearance(&pieces) {
                continue;
            }
            self.ask_model_files_once(model.number, look, look.as_ptr() as usize);
            let stored = Box::new(look);
            let pointer = stored.as_ptr() as usize;
            if let Ok(mut cache) = self.native_clothing_match.lock() {
                *cache = Some((key, clothing.to_vec(), stored));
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

    fn save_current_to_player_slot(&self, slot: usize) -> Result<usize, String> {
        if !lead_owns_lucia_outfit_state(self.index) {
            return Err("自定义衣服槽只对露西亚主角生效".into());
        }
        if !settings::is_player_preset_slot(slot) {
            return Err("没有选中有效的衣服槽".into());
        }
        let saved = self.current_default_outfit()?;
        let count = saved.pieces.len();
        if settings::record_player_outfit(slot, saved) {
            Ok(count)
        } else {
            Err("套装保存失败，原槽位保留".into())
        }
    }

    fn remember_confirmed_game_outfit(&self, filed: u32, clothing: &[(u32, u32)]) {
        if self.index == 0 && !clothing.is_empty() {
            *self
                .original_panel_outfit
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(settings::SavedOutfit {
                filed,
                pieces: clothing.to_vec(),
            });
            self.using_panel_outfit.store(false, Relaxed);
        }
    }

    fn capture_original_before_panel_preset(&self) {
        if self.index != 0 || settings::fixed_preset() || self.using_panel_outfit.load(Relaxed) {
            return;
        }
        if let Ok(saved) = self.current_default_outfit() {
            self.remember_confirmed_game_outfit(saved.filed, &saved.pieces);
        }
    }

    fn reset_startup_outfit_prefetch(&self) {
        self.startup_outfit_prefetch_done.store(false, Relaxed);
        self.startup_outfit_prefetch_attempts.store(0, Relaxed);
        if let Ok(mut next) = self.startup_outfit_prefetch_next.lock() {
            *next = None;
        }
    }

    fn cancel_startup_outfit_prefetch(&self) {
        self.startup_outfit_prefetch_done.store(true, Relaxed);
        if let Ok(mut next) = self.startup_outfit_prefetch_next.lock() {
            *next = None;
        }
    }

    fn startup_outfit_prefetch_due(&self, now: std::time::Instant) -> bool {
        !self.startup_outfit_prefetch_done.load(Relaxed)
            && self.startup_outfit_prefetch_attempts.load(Relaxed)
                < STARTUP_OUTFIT_PREFETCH_MAX_ATTEMPTS
            && self
                .startup_outfit_prefetch_next
                .lock()
                .is_ok_and(|next| next.is_none_or(|due| now >= due))
    }

    /// Start the source archive before the startup settle expires. Save loading first builds the
    /// selected model and only later tries to compose the saved default, so waiting until then
    /// leaves the garment archive in the streaming critical path. Publish one exact native Mandy
    /// look through VISE, then retry at the source refresh cadence until the Mandy model is
    /// resident. Only after residency is the game's one-shot direct `ask_files` loader called,
    /// exactly once per session; alpha 3.06.23 proved that repeating it is unsafe.
    fn prefetch_saved_default_outfit_source(&self) -> bool {
        if self.index != 0 || self.startup_outfit_prefetch_done.load(Relaxed) {
            return false;
        }
        if !startup_outfit_prefetch_applicable(
            self.index,
            settings::restore(),
            settings::fixed_preset(),
        ) {
            self.cancel_startup_outfit_prefetch();
            return false;
        }
        let Some(saved) = settings::default_outfit() else {
            self.cancel_startup_outfit_prefetch();
            return false;
        };
        let presets: Vec<_> = (0..settings::NATIVE_PRESET_SLOTS)
            .map(settings::user_preset)
            .collect();
        let Some((key, look)) = saved_default_source_request(Some(&saved), &presets) else {
            self.cancel_startup_outfit_prefetch();
            return false;
        };
        let now = std::time::Instant::now();
        let due = self
            .startup_outfit_prefetch_next
            .lock()
            .is_ok_and(|next| next.is_none_or(|due| now >= due));
        if !due {
            return lookup(key).is_some();
        }
        let attempt = self.startup_outfit_prefetch_attempts.fetch_add(1, Relaxed) + 1;
        request_model_outfit(key, look);
        let Some(model) = lookup(key) else {
            if attempt >= STARTUP_OUTFIT_PREFETCH_MAX_ATTEMPTS {
                self.cancel_startup_outfit_prefetch();
                say(format_args!(
                    "{} startup: stopped waiting for Mandy source outfit {} ({key:#018x}, look {}) after {attempt} requests; the normal saved-outfit retry will take over",
                    self.name,
                    look + 1,
                    look
                ));
                return false;
            }
            if let Ok(mut next) = self.startup_outfit_prefetch_next.lock() {
                *next = Some(now + STARTUP_OUTFIT_PREFETCH_RETRY_DELAY);
            }
            say(format_args!(
                "{} startup: requested Mandy source outfit {} ({key:#018x}, look {}); source model is still streaming",
                self.name,
                look + 1,
                look
            ));
            return false;
        };
        let (native_look, _) = look_of(model.number, look as usize);
        self.ask_model_files_once(model.number, native_look, native_look.as_ptr() as usize);
        self.startup_outfit_prefetch_done.store(true, Relaxed);
        if let Ok(mut next) = self.startup_outfit_prefetch_next.lock() {
            *next = None;
        }
        say(format_args!(
            "{} startup: Mandy source outfit {} is resident ({key:#018x}, look {}); its files were requested once",
            self.name,
            look + 1,
            look
        ));
        true
    }

    /// Called from the game tick while the startup default handoff is still active. The 900 ms
    /// deadline prevents the single-slot VISE command bridge from being rewritten every frame.
    fn service_startup_outfit_prefetch(&self) {
        if !self.startup_default_pending.load(Relaxed)
            || self.startup_outfit_prefetch_done.load(Relaxed)
            || !self.startup_outfit_prefetch_due(std::time::Instant::now())
        {
            return;
        }
        self.prefetch_saved_default_outfit_source();
    }

    /// Make the source archive of a native-derived player outfit resident before another model
    /// composes it. Asking only for the destination model's look is not enough: component hashes
    /// from Mandy's archive are silently omitted until Mandy's matching native look was requested.
    fn request_saved_outfit_source(
        &self,
        clothing: &[(u32, u32)],
        model_generation: u64,
        outfit_generation: u64,
    ) -> bool {
        let Some(slot) = native_preset_slot_for_clothing(clothing) else {
            return true;
        };
        let Some(mandy) = roster::ALL.iter().find(|entry| entry.0 == "mandy") else {
            return true;
        };
        request_model(mandy.2);
        let Some(model) = lookup(mandy.2) else {
            self.wardrobe_retry_in_for(
                STARTUP_MODEL_RETRY_DELAY,
                model_generation,
                outfit_generation,
            );
            return false;
        };
        let (look, _) = look_of(model.number, slot.min(settings::NATIVE_PRESET_SLOTS - 1));
        let held = crate::native_loader::hold_look(MANDY_KEY, &look);
        if held.code != 0 {
            crate::native_loader::hold_all_outfits(MANDY_KEY);
        }
        self.ask_model_files_once(model.number, look, look.as_ptr() as usize);
        true
    }

    /// Garments from the selected model's own native/source look, without its current hair,
    /// make-up or accessories.
    fn selected_model_native_outfit(&self) -> Result<settings::SavedOutfit, String> {
        let id = self.selected_model_id().to_string();
        let (pieces, filed, look, _) = self.full_look_for(&id)?;
        let mut look_bytes = [0u8; 16];
        if look >= 0x1_0000 && mem::bytes(look, &mut look_bytes) {
            if let Some(key) = selected_model_key(&id) {
                hold_native_look(key, &look_bytes);
            }
        }
        let clothing = clothing_part(&pieces, ClothingPart::Whole);
        if clothing.is_empty() {
            return Err(format!(
                "{} 的自带模型没有可切换的衣服",
                self.selected_model_name()
            ));
        }
        Ok(settings::SavedOutfit {
            filed,
            pieces: clothing,
        })
    }

    /// Toggle between the selected model's native clothes and the player's current clothes.
    /// Returns `(applied_now, showing_model_outfit)`; a false `applied_now` means the exact
    /// composed outfit is queued for the normal automatic retry path.
    fn toggle_clothing_outfit(&self, was_panel_outfit: bool) -> Result<(bool, bool), String> {
        if !lead_owns_lucia_outfit_state(self.index) {
            return Err("切换衣服只对露西亚/Mandy 主角生效".into());
        }
        if self.naked.load(Relaxed) {
            return Err("裸装状态下不能切换衣服".into());
        }
        let current = self.current_default_outfit()?;
        let native = self.selected_model_native_outfit()?;
        let original = self
            .original_panel_outfit
            .lock()
            .ok()
            .and_then(|held| held.clone());
        let model_id = self.selected_model_id();
        let (next, apply_model) = plan_panel_outfit_toggle(
            model_id,
            &current,
            &native,
            original.as_ref(),
            was_panel_outfit,
        )?;
        let showing_model = next.showing_model;
        let target = if apply_model {
            next.model_outfit.clone()
        } else {
            next.player_outfit.clone()
        };
        let release_fixed = settings::fixed_preset();
        if !settings::select_user_preset() {
            return Err("无法保存服装切换状态；当前服装保持不变".into());
        }
        if release_fixed {
            self.preset_once.store(true, Relaxed);
        }
        if apply_model {
            self.remember_confirmed_game_outfit(
                next.player_outfit.filed,
                &next.player_outfit.pieces,
            );
        }
        self.using_panel_outfit.store(true, Relaxed);
        // Keep this exact target alive if its files are cold. The existing outfit retry owns
        // the saved hashes; a new choice or a load resets it before it can replace that choice.
        if let Ok(mut held) = self.model_switch_outfit.lock() {
            *held = Some(target);
        }
        let applied = self.apply_preserved_outfit();
        if applied && !apply_model {
            self.using_panel_outfit.store(false, Relaxed);
        }
        Ok((applied, showing_model))
    }

    /// Rebuild one saved garment set with the game's composer and apply it now. The currently
    /// selected model body and the player's current hair/make-up are retained.
    fn apply_saved_outfit(&self, saved: settings::SavedOutfit) -> bool {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        if self.startup_default_waits_for_saved_outfit() {
            say(format_args!(
                "{} wears: the saved default outfit waits for this load's original clothing to finish composing",
                self.name
            ));
            return false;
        }
        let saved_clothing = clothing_part(&saved.pieces, ClothingPart::Whole);
        if saved_clothing.is_empty() {
            self.wardrobe_retry_in_for(
                std::time::Duration::from_millis(250),
                request_model_generation,
                request_outfit_generation,
            );
            return false;
        }
        let (base, appearance, _, _, model_filed, selected_pieces) =
            match self.current_composition_layers() {
                Ok(layers) => layers,
                Err(reason) => {
                    self.wardrobe_retry_in_for(
                        std::time::Duration::from_millis(80),
                        request_model_generation,
                        request_outfit_generation,
                    );
                    say(format_args!(
                        "{} wears: default outfit waits for the current model: {reason}",
                        self.name
                    ));
                    return false;
                }
            };
        if base.is_empty() {
            self.wardrobe_retry_in_for(
                std::time::Duration::from_millis(80),
                request_model_generation,
                request_outfit_generation,
            );
            return false;
        }
        let selected_id = self.selected_model_id();
        let look_preserves_current = |look: usize| {
            look_pieces(look as u64).is_some_and(|pieces| {
                composition_has_identity(&pieces, &base)
                    && same_clothing_set(
                        &clothing_part(&pieces, ClothingPart::Whole),
                        &saved_clothing,
                    )
                    && same_clothing_set(
                        &player_appearance_baseline(&pieces, selected_id),
                        &appearance,
                    )
            })
        };
        if let Some(look) = self.native_look_for_clothing(&saved_clothing, &appearance) {
            if !self.generations_are_current(request_model_generation, request_outfit_generation) {
                return false;
            }
            self.clear_wardrobe_retry();
            let commit = OutfitRuntimeCommit {
                merge_base: Some(base.clone()),
                merge_appearance: Some(appearance.clone()),
                wardrobe_cache: Some((look, DEFAULT_CACHE_SLOT)),
                target_player: current_verified_lucia_player(),
                mark_wardrobe_sync: true,
                ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
            };
            self.begin_default_outfit_commit();
            let done =
                self.dress_player_with_commit(look, "the native saved default outfit", &commit);
            if !done {
                self.queue_look_retry(
                    look,
                    std::time::Duration::from_millis(30),
                    GUEST_MERGE_RETRIES,
                    Some(commit),
                );
            }
            return done;
        }
        let cached = self.wardrobe_look.load(Relaxed);
        if cached != 0
            && self.wardrobe_look_slot.load(Relaxed) == DEFAULT_CACHE_SLOT
            && !self.merge_stale.load(Relaxed)
            && look_preserves_current(cached)
        {
            let commit = OutfitRuntimeCommit {
                merge_base: Some(base.clone()),
                merge_appearance: Some(appearance.clone()),
                wardrobe_cache: Some((cached, DEFAULT_CACHE_SLOT)),
                target_player: current_verified_lucia_player(),
                mark_wardrobe_sync: true,
                ..self.runtime_commit_for(
                    cached,
                    request_model_generation,
                    request_outfit_generation,
                )
            };
            self.begin_default_outfit_commit();
            let done = self.dress_player_with_commit(cached, "the saved default outfit", &commit);
            if !done {
                self.queue_look_retry(
                    cached,
                    std::time::Duration::from_millis(30),
                    GUEST_MERGE_RETRIES,
                    Some(commit),
                );
            }
            return done;
        }
        if self.wardrobe_look_slot.load(Relaxed) == DEFAULT_CACHE_SLOT {
            if !self.generations_are_current(request_model_generation, request_outfit_generation) {
                return false;
            }
            self.clear_saved_outfit_cache();
        }
        // Preserve the selected model's stable physical identity and the player's current
        // appearance. Raw transient guest layers must not be carried into the player's own
        // outfit, or a borrowed source head/body can replace live/custom model parts.
        // The appearance guard is still used after composition; keep its borrowed clothing set
        // alive while the commit owns this small vector.
        let clothing = saved_clothing.clone();
        if !self.request_saved_outfit_source(
            &clothing,
            request_model_generation,
            request_outfit_generation,
        ) {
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
        if crate::overlay::progress_loading() {
            crate::overlay::update_progress(58, "正在合成已保存的默认服装");
        }
        let composed = self.compose_cached(&all, filed, 0x4445_4641_554c_5401, &required);
        let Some(look) = composed.look else {
            if crate::overlay::progress_loading() {
                crate::overlay::update_progress(72, "正在等待默认服装资源");
            }
            self.wardrobe_retry_in_for(
                if composed.busy {
                    std::time::Duration::from_millis(16)
                } else {
                    std::time::Duration::from_millis(100)
                },
                request_model_generation,
                request_outfit_generation,
            );
            return false;
        };
        if !look_preserves_current(look) {
            self.forget_invalid_composition(
                merge_signature(&all, filed, 0x4445_4641_554c_5401),
                look,
            );
            self.wardrobe_retry_in_for(
                std::time::Duration::from_millis(96),
                request_model_generation,
                request_outfit_generation,
            );
            say(format_args!(
                "{} wears: default outfit composition omitted the selected model's hair, make-up or accessory layers; retained the current appearance and queued another attempt",
                self.name
            ));
            return false;
        }
        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(all),
            merge_base: Some(base),
            merge_appearance: Some(appearance),
            wardrobe_cache: Some((look, DEFAULT_CACHE_SLOT)),
            target_player: current_verified_lucia_player(),
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        };
        if !composed.from_cache {
            say(format_args!(
                "{} wears: default outfit rebuilt from {} saved clothing pieces ({} composed pieces)",
                self.name,
                saved.pieces.len(),
                composed.count
            ));
        }
        self.begin_default_outfit_commit();
        let done = self.dress_player_with_commit(look, "the saved default outfit", &commit);
        if done {
            self.clear_wardrobe_retry();
            crate::overlay::finish_progress("默认服装已应用");
        } else {
            crate::overlay::update_progress(95, "正在等待游戏确认默认服装");
            self.queue_look_retry(
                look,
                std::time::Duration::from_millis(30),
                GUEST_MERGE_RETRIES,
                Some(commit),
            );
        }
        done
    }

    /// Capture only the garments visible immediately before a model rebuild. Hair, make-up and
    /// accessories stay with the selected model; these garments keep the player's current
    /// original outfit across the rebuild without persisting it as a panel preset.
    fn capture_model_switch_outfit(&self) {
        if self.index != 0 || self.naked.load(Relaxed) {
            return;
        }
        let Ok(mut saved) = self.model_switch_outfit.lock() else {
            return;
        };
        if saved.is_some() {
            return;
        }
        if let Ok(outfit) = self.current_default_outfit() {
            if !clothing_part(&outfit.pieces, ClothingPart::Whole).is_empty() {
                *saved = Some(outfit);
            }
        }
    }

    fn has_preserved_outfit(&self) -> bool {
        self.model_switch_outfit
            .lock()
            .is_ok_and(|saved| saved.is_some())
    }

    fn clear_preserved_outfit(&self) {
        if let Ok(mut saved) = self.model_switch_outfit.lock() {
            *saved = None;
        }
    }

    fn queue_preserved_outfit_retry(&self) {
        self.wardrobe_retry_in_for(
            std::time::Duration::from_millis(16),
            self.model_generation_now(),
            self.outfit_generation_now(),
        );
    }

    /// Apply the session-only garment capture after the target model has actually been accepted.
    /// The capture is retained across rebinds and cleared only after the outfit is installed.
    fn apply_preserved_outfit(&self) -> bool {
        let saved = self
            .model_switch_outfit
            .lock()
            .ok()
            .and_then(|held| held.clone());
        let Some(saved) = saved else {
            return true;
        };
        let restoring_original = self.original_panel_outfit.lock().is_ok_and(|original| {
            original
                .as_ref()
                .is_some_and(|outfit| same_clothing_set(&outfit.pieces, &saved.pieces))
        });
        let done = self.apply_saved_outfit(saved);
        if done {
            self.clear_preserved_outfit();
            if crate::overlay::progress_loading() {
                crate::overlay::finish_progress("衣服切换完成");
            }
            if restoring_original {
                self.using_panel_outfit.store(false, Relaxed);
            }
        } else if crate::overlay::progress_loading() {
            crate::overlay::update_progress(92, "正在等待游戏恢复切换前的服装");
        }
        done
    }

    /// Resolve one of the four supported fixed models or a saved custom slot to
    /// stable look pieces. The current player model is never replaced here; the composer applies
    /// this complete appearance to the already-safe player skeleton.
    fn full_look_for(&self, id: &str) -> Result<(Pieces, u32, usize, u32), String> {
        if id == "lucia" {
            if !self.known() || self.own_look.load(Relaxed) == 0 {
                return Err("原版露西亚模型记录尚未加载".into());
            }
            let model_look = self.own_look.load(Relaxed);
            let mut look_bytes = [0u8; 16];
            if mem::bytes(model_look, &mut look_bytes) {
                if !native_model_look_ready(LUCIA_KEY, &look_bytes) {
                    return Err("露西亚原版模型资源仍在加载，请稍后重试".to_string());
                }
            }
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
            let live_look = exact_photo(row, model);
            let persisted = photos::source_look(id).filter(|source| {
                row.matches(&source.look)
                    && mem::u32(model.record + RECORD_WARDROBE)
                        .is_none_or(|filed| filed == 0 || filed == row.filed)
            });
            let (look, persisted_pieces) = match live_look {
                Some(live) => (
                    live,
                    persisted
                        .filter(|source| source.look == live)
                        .map(|source| source.pieces),
                ),
                None => {
                    let source = persisted
                        .ok_or_else(|| "自定义模型与当前游戏版本校验不一致".to_string())?;
                    (source.look, Some(source.pieces))
                }
            };
            let model_look_ptr = self
                .stable_model_source_look(id, look)
                .ok_or_else(|| "无法保留自定义模型外观记录".to_string())?;
            if !native_model_look_ready(row.key, &look) {
                return Err("自定义模型源资源仍在加载，完成后会自动套用".to_string());
            }
            let cached = self.cached_model_source_pieces(id, model.number, row.filed, look);
            if cached.is_none() {
                self.ask_model_files_once(model.number, look, model_look_ptr);
            }
            // Always refresh the retained model/outfit reference. The Luau bridge coalesces
            // repeated requests and re-acquires the model if streaming or a save reload dropped
            // it, so a saved custom slot remains usable away from the scanned NPC.
            if let Some(pieces) = cached {
                self.remember_model_source_pieces(id, model.number, row.filed, look, &pieces);
                photos::remember_source_pieces(id, look, &pieces);
                return Ok((pieces, row.filed, model_look_ptr, model.number));
            }
            if let Some(pieces) = persisted_pieces {
                self.remember_model_source_pieces(id, model.number, row.filed, look, &pieces);
                return Ok((pieces, row.filed, model_look_ptr, model.number));
            }
            let Some(pieces) =
                look_pieces(model_look_ptr as u64).filter(|pieces| !pieces.is_empty())
            else {
                return Err("自定义模型外观仍在动态加载，完成后会自动套用".to_string());
            };
            self.remember_model_source_pieces(id, model.number, row.filed, look, &pieces);
            photos::remember_source_pieces(id, look, &pieces);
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
        let model_look_ptr = self
            .stable_model_source_look(id, look)
            .ok_or_else(|| "无法保留固定模型外观记录".to_string())?;
        if !native_model_look_ready(character.2, &look) {
            request_model_outfit(character.2, index as u32);
            return Err("模型源资源仍在加载，完成后会自动套用".to_string());
        }
        request_model_outfit(character.2, index as u32);
        let cached = self.cached_model_source_pieces(id, model.number, filed, look);
        if cached.is_none() {
            self.ask_model_files_once(model.number, look, model_look_ptr);
        }
        if let Some(pieces) = cached {
            return Ok((pieces, filed, model_look_ptr, model.number));
        }
        let Some(pieces) = look_pieces(model_look_ptr as u64).filter(|pieces| !pieces.is_empty())
        else {
            return Err("固定模型外观资源仍在加载，请再点一次".to_string());
        };
        self.remember_model_source_pieces(id, model.number, filed, look, &pieces);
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
        let expected_outfit = photos::by_id(id).map_or_else(
            || {
                if id == "lucia" {
                    0u32
                } else {
                    settings::look(self.index).min(MOST_LOOKS.saturating_sub(1)) as u32
                }
            },
            |row| row.index as u32,
        );
        if cached.model_outfit != expected_outfit {
            self.invalidate_live_model(id);
            return None;
        }
        if id == "lucia" {
            if !self.known() || self.own_look.load(Relaxed) == 0 {
                return None;
            }
        } else {
            let key = selected_model_key(id)?;
            request_model_outfit(key, cached.model_outfit);
        }
        if !live_model_archive_matches(&cached, self.current_model_filed()) {
            self.invalidate_live_model(id);
            return None;
        }
        if cached.outfit_filed != 0
            && mem::u32(cached.look + 4).is_some_and(|filed| filed != cached.outfit_filed)
        {
            self.invalidate_live_model(id);
            return None;
        }
        let cached_clothing = clothing_part(&cached.pieces, ClothingPart::Whole);
        if !composition_is_complete(&cached.pieces, &cached.base, &cached_clothing)
            || !selected_model_identity_complete(&cached.base, id)
            || !composition_preserves_hair_presence(&cached.pieces, &cached.model_baseline)
            || !composition_keeps_requested_hair(&cached.pieces, &cached.appearance)
        {
            self.invalidate_live_model(id);
            say(format_args!(
                "{} live model: discarded an incomplete cached appearance for {}; rebuilding its model identity and hair",
                self.name, id
            ));
            return None;
        }
        // Cache the composition, not the game's residency. Switching to Mandy/Bailey/custom
        // models can stream the previous model's mesh archive out. Re-request its ordinary native
        // look before handing back the cached composed look; skipping this caused Vicki to show
        // only hair, dress and teeth after a cached model switch.
        let mut model_look = [0u8; 16];
        if !mem::bytes(cached.model_look, &mut model_look) {
            self.invalidate_live_model(id);
            return None;
        }
        self.ask_model_files_once(cached.model_number, model_look, cached.model_look);
        Some(cached)
    }

    /// Publish the model identity represented by a cached appearance only after the caller has
    /// verified that the request which found the cache is still current. Mutating `look`, `filed`
    /// or the selected-model cache inside `take_cached_live_model` let a superseded click leave the
    /// old model identity behind even though the caller rejected the cache restore.
    fn adopt_cached_live_model_identity(
        &self,
        id: &str,
        cached: &LiveModelComposition,
        expected_model_generation: u64,
        expected_outfit_generation: u64,
    ) -> bool {
        if !self.generations_are_current(expected_model_generation, expected_outfit_generation)
            || self.selected_model_id() != id
        {
            return false;
        }
        let previous = (
            self.photo_kind.load(Relaxed),
            self.filed.load(Relaxed),
            self.looks.load(Relaxed),
            self.other_number.load(Relaxed),
            self.other_record.load(Relaxed),
            self.other.load(Relaxed),
            self.status.load(Relaxed),
            self.look.load(Relaxed),
            self.body_look.load(Relaxed),
        );
        if id == "lucia" {
            self.filed.store(0, Relaxed);
            self.look.store(self.own_look.load(Relaxed), Relaxed);
        } else {
            let Some(key) = selected_model_key(id) else {
                return false;
            };
            if self.sync_selected_model_cache(key).is_none() {
                return false;
            }
        }
        if !self.generations_are_current(expected_model_generation, expected_outfit_generation)
            || self.selected_model_id() != id
        {
            let (
                photo_kind,
                filed,
                looks,
                other_number,
                other_record,
                other,
                status,
                look,
                body_look,
            ) = previous;
            self.photo_kind.store(photo_kind, Relaxed);
            self.filed.store(filed, Relaxed);
            self.looks.store(looks, Relaxed);
            self.other_number.store(other_number, Relaxed);
            self.other_record.store(other_record, Relaxed);
            self.other.store(other, Relaxed);
            self.status.store(status, Relaxed);
            self.look.store(look, Relaxed);
            self.body_look.store(body_look, Relaxed);
            return false;
        }
        // This is part of the model identity, not just display state: `clothes_merged` includes it
        // in its cache key. Leaving a cached switch on the previous model's look made a Lucia
        // wardrobe request reuse the previous model's old composed clothes.
        self.look.store(cached.model_look, Relaxed);
        self.body_look.store(cached.model_look, Relaxed);
        true
    }

    fn live_model_version(id: &str) -> u64 {
        0x4c49_5645_4d4f_4445 ^ id.bytes().fold(0u64, |a, b| a.wrapping_mul(131) ^ b as u64)
    }

    fn live_model_commit(
        &self,
        id: &str,
        look: usize,
        model_look: usize,
        model_number: u32,
        filed: u32,
        pieces: &Pieces,
        base: &Pieces,
        appearance: &Pieces,
        target_player: Option<u64>,
        request_model_generation: u64,
        request_outfit_generation: u64,
    ) -> OutfitRuntimeCommit {
        let model_outfit = photos::by_id(id)
            .map(|row| row.index as u32)
            .unwrap_or_else(|| {
                if id == "lucia" {
                    0
                } else {
                    settings::look(self.index).min(MOST_LOOKS.saturating_sub(1)) as u32
                }
            });
        let live_model = LiveModelComposition {
            id: id.to_string(),
            look,
            model_look,
            model_number,
            model_outfit,
            model_archive_filed: filed,
            outfit_filed: filed,
            pieces: pieces.to_vec(),
            base: base.to_vec(),
            model_baseline: appearance.to_vec(),
            appearance: appearance.to_vec(),
        };
        OutfitRuntimeCommit {
            target_player,
            wearing_pieces: Some(pieces.to_vec()),
            model_order: Some(pieces.to_vec()),
            merge_base: Some(base.to_vec()),
            merge_appearance: Some(appearance.to_vec()),
            model_appearance: Some(appearance.to_vec()),
            game_outfit_appearance: Some(Vec::new()),
            clear_wardrobe_cache: true,
            live_model: Some(live_model),
            confirm_live_model: Some(id.to_string()),
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        }
    }

    /// Compose or reuse one complete live-model appearance and attempt it immediately. A freshly
    /// allocated composer state can take one frame to register its readable record; keep that
    /// exact pointer behind a short deferred commit instead of throwing it away or waiting for the
    /// slower source streaming retry.
    #[allow(clippy::too_many_arguments)]
    fn apply_live_model_pieces(
        &self,
        id: &str,
        what: &str,
        model_look: usize,
        model_number: u32,
        filed: u32,
        pieces: &Pieces,
        base: &Pieces,
        appearance: &Pieces,
        target_player: Option<u64>,
        request_model_generation: u64,
        request_outfit_generation: u64,
    ) -> Result<bool, String> {
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            return Err(format!("{what} 的旧合成结果已被新的模型或服装选择取代"));
        }
        let version = Self::live_model_version(id);
        crate::overlay::update_progress(52, "正在合成角色外观与服装");
        let composed = self.compose_cached(pieces, filed, version, base);
        let required_clothing = clothing_part(pieces, ClothingPart::Whole);
        let look = if let Some(look) = composed.look {
            let valid = look_pieces(look as u64).is_some_and(|actual| {
                composition_is_complete(&actual, base, &required_clothing)
                    && composition_keeps_requested_hair(&actual, appearance)
            });
            if !valid {
                self.forget_invalid_composition(merge_signature(pieces, filed, version), look);
                return Err(format!(
                    "{what} 的头、身体、皮肤、头发或服装资源尚未完整加载，已保留当前外观"
                ));
            }
            look
        } else {
            return Err(if composed.busy {
                "游戏合成器正忙，请稍后重试".into()
            } else {
                format!("{what} 的头、身体、皮肤、头发或服装资源尚未完整加载，已保留当前外观")
            });
        };
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            return Err(format!("{what} 的旧合成结果已被新的模型或服装选择取代"));
        }
        self.clear_live_model_retry();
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
        let commit = self.live_model_commit(
            id,
            look,
            model_look,
            model_number,
            filed,
            pieces,
            base,
            appearance,
            target_player,
            request_model_generation,
            request_outfit_generation,
        );
        crate::overlay::update_progress(92, "正在应用到当前角色");
        let done = self.dress_player_with_commit(look, what, &commit);
        if done {
            self.clear_merge_retry();
            if self.has_preserved_outfit() {
                crate::overlay::update_progress(82, "正在恢复切换前的服装");
            } else {
                crate::overlay::finish_progress("模型切换完成");
            }
        } else {
            self.queue_look_retry(look, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, Some(commit));
            crate::overlay::update_progress(95, "正在等待游戏确认模型");
        }
        if self.has_preserved_outfit() {
            self.queue_preserved_outfit_retry();
        }
        Ok(done)
    }

    #[cfg(test)]
    fn install_cached_live_model_runtime(&self, cached: &LiveModelComposition) {
        self.remember_visible_outfit_record(cached.look, &cached.pieces);
        self.remember_model_order(&cached.pieces);
        if let Ok(mut held) = self.merge_base.lock() {
            *held = cached.base.clone();
        }
        if let Ok(mut held) = self.merge_appearance.lock() {
            *held = cached.appearance.clone();
        }
        if let Ok(mut held) = self.model_appearance.lock() {
            *held = cached.model_baseline.clone();
        }
        self.merge_appearance_ready.store(true, Relaxed);
        self.remember_game_outfit_layers(&cached.appearance, &cached.appearance);
        self.clear_saved_outfit_cache();
        self.merge_current.store(cached.look, Relaxed);
    }

    fn apply_full_look_live(
        &self,
        id: &str,
        what: &str,
        validated_player: Option<u64>,
    ) -> Result<bool, String> {
        self.capture_model_switch_outfit();
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        let request_is_current =
            || self.generations_are_current(request_model_generation, request_outfit_generation);
        if !request_is_current() {
            return Err("新的模型或服装选择已取代本次模型请求，已保留最新选择".into());
        }
        if let Some(cached) = self.take_cached_live_model(id) {
            crate::overlay::update_progress(42, "正在复用已缓存的模型资源");
            if !request_is_current() {
                return Err("新的模型或服装选择已取代本次缓存恢复，已保留最新选择".into());
            }
            if !self.adopt_cached_live_model_identity(
                id,
                &cached,
                request_model_generation,
                request_outfit_generation,
            ) {
                return Err(format!("{what} 的模型档案仍在重新加载，已保留当前外观"));
            }
            if !request_is_current() {
                return Err("新的模型或服装选择已取代本次缓存恢复，已保留最新选择".into());
            }
            self.clear_live_model_retry();
            // The cached layer table is durable in mod memory even when the previous composer
            // pointer was reclaimed. Rebuild/reuse its state and try the accepted look immediately;
            // only a refusal queues another frame.
            return self.apply_live_model_pieces(
                id,
                what,
                cached.model_look,
                cached.model_number,
                cached.model_archive_filed,
                &cached.pieces,
                &cached.base,
                &cached.appearance,
                validated_player,
                request_model_generation,
                request_outfit_generation,
            );
        }
        crate::overlay::update_progress(
            28,
            format!("正在读取 {} 的模型档案", self.selected_model_name()),
        );
        let (pieces, target_filed, model_look, model_number) = self.full_look_for(id)?;
        if !request_is_current() {
            return Err("新的模型或服装选择已取代本次模型加载，已保留最新选择".into());
        }
        // A live switch back to Lucia must stop using the previous guest model's filing hash.
        // Keeping Vicki/Mandy's cached `filed` here makes the composer look for Lucia's parts in
        // the wrong wardrobe archive; the resulting look has the right model choice saved but
        // missing face/body layers in the current session.
        if id == "lucia" {
            self.filed.store(0, Relaxed);
            self.look.store(self.own_look.load(Relaxed), Relaxed);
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
        let composed_pieces = pieces.clone();
        if live_base.is_empty() {
            live_base = pieces
                .iter()
                .filter(|(component, _)| !is_guest_garment(*component))
                .copied()
                .collect();
        }
        if !selected_model_identity_complete(&live_base, id) {
            return Err(format!(
                "{what} 的头、身体或皮肤材质仍在加载，已保留当前外观"
            ));
        }
        self.apply_live_model_pieces(
            id,
            what,
            model_look,
            model_number,
            filed,
            &composed_pieces,
            &live_base,
            &live_appearance,
            validated_player,
            request_model_generation,
            request_outfit_generation,
        )
    }

    fn apply_custom_model_live(
        &self,
        slot: usize,
        validated_player: Option<u64>,
    ) -> Result<bool, String> {
        let id = photos::SLOTS
            .get(slot)
            .map(|row| row.0)
            .ok_or_else(|| "自定义模型槽不存在".to_string())?;
        if photos::get(slot).is_none() {
            return Err("这个自定义模型槽还没有保存模型".into());
        }
        self.apply_full_look_live(id, "the saved custom model", validated_player)
    }

    /// Rebuild a saved mod-side wardrobe outfit with the game's composer. The INI stores
    /// component hashes, so this works after a restart; a failed attempt while the outfit's
    /// files are still loading is retried later rather than rebuilding every frame.
    fn apply_wardrobe_preset(&self, slot: usize) -> bool {
        if !lead_owns_lucia_outfit_state(self.index) {
            return false;
        }
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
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
        let selected_id = settings::character(self.index).id;
        let selected_is_mandy = keeps_mandy_source_beauty(selected_id, settings::custom_model());
        let (base, appearance, _, _, model_filed, selected_pieces) =
            match self.current_composition_layers() {
                Ok(layers) => layers,
                Err(reason) => {
                    self.wardrobe_retry_in_for(
                        std::time::Duration::from_millis(80),
                        request_model_generation,
                        request_outfit_generation,
                    );
                    say(format_args!(
                        "{} wears: wardrobe preset {} waits for the selected model: {}",
                        self.name,
                        slot + 1,
                        reason
                    ));
                    return false;
                }
            };
        let (saved_base, saved_appearance, saved_clothing) =
            split_guest_layers_for_character(&saved.pieces, selected_id);
        // Mandy-native imports store a complete model look. Older player slots may contain only
        // clothing, so treat those exactly like portable garment slots instead of applying a
        // body-less collection of clothes.
        let use_complete_saved_look = selected_is_mandy
            && !saved_base.is_empty()
            && selected_model_identity_complete(&saved.pieces, "mandy");
        let (pieces, required_identity, committed_base, committed_appearance) =
            if use_complete_saved_look {
                let mut required = saved_base.clone();
                required.extend(saved_clothing.iter().copied());
                (saved.pieces.clone(), required, saved_base, saved_appearance)
            } else {
                let clothing = saved_clothing;
                if clothing.is_empty() {
                    self.wardrobe_retry_in_for(
                        std::time::Duration::from_millis(250),
                        request_model_generation,
                        request_outfit_generation,
                    );
                    return false;
                }
                if !self.request_saved_outfit_source(
                    &clothing,
                    request_model_generation,
                    request_outfit_generation,
                ) {
                    return false;
                }
                let order = self.inherited_model_order(&selected_pieces);
                let mut required = base.clone();
                required.extend(clothing.iter().copied());
                (
                    merge_inherited_model_order(&order, &base, &appearance, &clothing),
                    required,
                    base,
                    appearance,
                )
            };
        let cache_key = slot + 1;
        let expected_clothing = clothing_part(&pieces, ClothingPart::Whole);
        let cached = self.wardrobe_look.load(Relaxed);
        let cached_matches = cached != 0
            && self.wardrobe_look_slot.load(Relaxed) == cache_key
            && !self.merge_stale.load(Relaxed)
            && look_pieces(cached as u64).is_some_and(|cached_pieces| {
                cached_composition_matches(
                    &cached_pieces,
                    &required_identity,
                    &expected_clothing,
                    &committed_appearance,
                    selected_id,
                )
            });
        if cached_matches {
            let commit = OutfitRuntimeCommit {
                wearing_pieces: Some(pieces),
                merge_base: Some(committed_base),
                merge_appearance: Some(committed_appearance),
                wardrobe_cache: Some((cached, cache_key)),
                target_player: current_verified_lucia_player(),
                mark_wardrobe_sync: true,
                ..self.runtime_commit_for(
                    cached,
                    request_model_generation,
                    request_outfit_generation,
                )
            };
            let done =
                self.dress_player_with_commit(cached, "the selected mod wardrobe preset", &commit);
            if !done {
                self.queue_look_retry(
                    cached,
                    std::time::Duration::from_millis(32),
                    GUEST_MERGE_RETRIES,
                    Some(commit),
                );
            }
            return done;
        }
        if cached != 0 && self.wardrobe_look_slot.load(Relaxed) == cache_key {
            if !self.generations_are_current(request_model_generation, request_outfit_generation) {
                return false;
            }
            self.clear_saved_outfit_cache();
        }
        let filed = destination_filed(model_filed, saved.filed);
        let composed =
            self.compose_cached(&pieces, filed, 0x5741_5244_524f_4245, &required_identity);
        let Some(look) = composed.look else {
            if !self.generations_are_current(request_model_generation, request_outfit_generation) {
                return false;
            }
            self.wardrobe_look.store(0, Relaxed);
            self.wardrobe_look_slot.store(0, Relaxed);
            self.wardrobe_retry_in_for(
                if composed.busy {
                    std::time::Duration::from_millis(16)
                } else {
                    std::time::Duration::from_millis(250)
                },
                request_model_generation,
                request_outfit_generation,
            );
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
        if !look_pieces(look as u64)
            .is_some_and(|actual| composition_keeps_requested_hair(&actual, &committed_appearance))
        {
            self.forget_invalid_composition(
                merge_signature(&pieces, filed, 0x5741_5244_524f_4245),
                look,
            );
            self.wardrobe_look.store(0, Relaxed);
            self.wardrobe_look_slot.store(0, Relaxed);
            self.wardrobe_retry_in_for(
                std::time::Duration::from_millis(96),
                request_model_generation,
                request_outfit_generation,
            );
            say(format_args!(
                "{} wears: wardrobe preset {} omitted the current model's hairstyle; retained the complete appearance and queued another attempt",
                self.name,
                slot + 1
            ));
            return false;
        }
        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(pieces),
            merge_base: Some(committed_base),
            merge_appearance: Some(committed_appearance),
            wardrobe_cache: Some((look, cache_key)),
            target_player: current_verified_lucia_player(),
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        };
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
        let done = self.dress_player_with_commit(look, "the selected mod wardrobe preset", &commit);
        if done {
            self.clear_wardrobe_retry();
        } else {
            self.queue_look_retry(
                look,
                std::time::Duration::from_millis(32),
                GUEST_MERGE_RETRIES,
                Some(commit),
            );
        }
        done
    }

    fn clear_wardrobe_retry(&self) {
        if let Ok(mut due) = self.wardrobe_retry_due.lock() {
            *due = None;
        }
    }

    fn clear_merge_retry(&self) {
        if crate::native_loader::available() {
            crate::native_loader::cancel_all_retries();
        }
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
        self.clear_pending_outfit_commit();
        // The mark suppresses a second retry for the same game echo. Once a deliberate newer
        // transition clears the retry, that echo identity is no longer authoritative; keeping the
        // mark would make selecting the same outfit again silently skip its one-shot re-apply.
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
    }

    /// Explicit native Wear is latest-wins. Drop every older asynchronous outfit transition, but
    /// retain the already composed look for the native wardrobe candidate being confirmed.
    fn supersede_older_wardrobe_work(&self, keep_pending_commit: Option<usize>) {
        if crate::native_loader::available() {
            crate::native_loader::cancel_all_retries();
        }
        self.clear_guest_retry();
        self.clear_original_clothes_retry();
        self.clear_wardrobe_retry();
        self.clear_patch_retry();
        self.preset_retry.store(0, Relaxed);
        self.preset_once_retry.store(0, Relaxed);
        self.naked_retry.store(0, Relaxed);
        self.skin_retry.store(0, Relaxed);
        if let Ok(mut redo) = self.merge_redo.lock() {
            *redo = None;
        }
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
        if let Ok(mut pending) = self.pending_outfit_commit.lock() {
            if pending
                .as_ref()
                .is_none_or(|pending| Some(pending.commit.look) != keep_pending_commit)
            {
                *pending = None;
            }
        }
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.clear();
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

    /// The load's own Lucia outfit is still being rebuilt around the selected model. Keep that
    /// fully composed fallback visible until it finishes; starting the configured default now
    /// would let two asynchronous compositions overwrite each other.
    fn startup_default_waits_for_saved_outfit(&self) -> bool {
        self.startup_default_pending.load(Relaxed)
            && self
                .original_clothes_redo
                .lock()
                .is_ok_and(|pending| pending.is_some())
    }

    /// The persistent default is no longer a waiting rebuild. From this point its exact look owns
    /// the transaction, so an older save-outfit retry or local re-apply must not wake over it.
    fn begin_default_outfit_commit(&self) {
        self.startup_default_pending.store(false, Relaxed);
        self.cancel_startup_outfit_prefetch();
        self.clear_original_clothes_retry();
        if let Ok(mut mark) = self.local_reapply_mark.lock() {
            *mark = None;
        }
    }

    /// The save's original clothing has been fully applied. It may replace the temporarily empty
    /// model during load, but while a configured default waits it must leave that default retry
    /// armed. Later explicit game outfits still end the startup transaction normally.
    fn saved_outfit_fallback_applied(&self) {
        if !self.startup_default_pending.load(Relaxed) {
            self.clear_wardrobe_retry();
        }
    }

    fn clear_startup_default_pending(&self) {
        self.startup_default_pending.store(false, Relaxed);
        self.cancel_startup_outfit_prefetch();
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
        self.clear_startup_default_pending();
        self.cancel_startup_outfit_prefetch();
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
    fn clear_delayed_retries_preserving_outfit_cache(&self) {
        self.clear_guest_retry();
        if let Ok(mut pending) = self.native_preset_redo.lock() {
            *pending = None;
        }
        self.clear_merge_retry();
        self.clear_original_clothes_retry();
        self.clear_wardrobe_retry();
        self.clear_patch_retry();
        self.preset_retry.store(0, Relaxed);
        self.preset_once_retry.store(0, Relaxed);
        self.naked_retry.store(0, Relaxed);
        self.skin_retry.store(0, Relaxed);
        if let Ok(mut failed) = self.merge_failed.lock() {
            failed.clear();
        }
    }

    fn clear_delayed_retries(&self) {
        self.clear_delayed_retries_preserving_outfit_cache();
        self.clear_saved_outfit_cache();
    }

    fn cancel_delayed_retries(&self) {
        self.advance_outfit_generation();
        self.clear_delayed_retries();
    }

    /// Start one explicit clothing choice. It supersedes every older asynchronous transition, but
    /// keeps successful composed-look caches so re-applying the same preset remains immediate.
    fn begin_explicit_outfit_action(&self) {
        self.advance_outfit_generation();
        self.clear_preserved_outfit();
        self.clear_explicit_native_look();
        self.clear_delayed_retries_preserving_outfit_cache();
        self.clear_wardrobe_request_state();
        self.clear_wardrobe_confirmation();
        self.clear_transient_store_preview();
        self.clear_startup_default_pending();
        self.naked.store(false, Relaxed);
        self.naked_retry.store(0, Relaxed);
        release_naked_lower_tag();
    }

    fn cancel_delayed_applications(&self) {
        self.cancel_delayed_retries();
        if let Ok(mut pending) = self.wardrobe_pending.lock() {
            *pending = None;
        }
    }

    /// The game's initial saved outfit often arrives while the selected model's startup settle is
    /// still running. It supersedes ordinary delayed retries, but must not erase the pending
    /// configured-default rebuild: otherwise a load would stop on the save's partial outfit and
    /// never apply the user's saved default clothes. Preserve only that one startup deadline.
    fn cancel_delayed_applications_for_game_request(&self, preserve_wardrobe_burst: bool) {
        let startup_outfit = self.startup_settle_remaining();
        if preserve_wardrobe_burst {
            // A local native-wardrobe record is a multi-stage request. Cancel older asynchronous
            // work, but never advance its generation or erase its raw-layer state. The wardrobe's
            // first records often arrive while the model's startup default rebuild is still due;
            // preserving that stale deadline is what previously re-applied the default outfit in
            // the middle of entering the wardrobe and made the clothes change twice.
            self.clear_delayed_retries();
            self.clear_startup_default_pending();
            if startup_outfit.is_some() {
                self.arm_wardrobe_entry_guard();
                self.finish_startup_settle();
            }
            return;
        }
        self.cancel_delayed_retries();
        // Leaving a preview sequence is a new outfit transaction. Keeping the marker made a later
        // purchased/story look with the same identity look like another transient preview and
        // silently excluded it from player-outfit persistence.
        self.clear_transient_store_preview();
        // A store preview, story request or save request is not another stage of the native
        // wardrobe burst. Drop its transaction immediately instead of leaving it to be discovered
        // as stale after the player has already chosen something else.
        self.clear_wardrobe_request_state();
        if let Some(remaining) = startup_outfit {
            self.wardrobe_retry_in(remaining);
        }
    }

    fn cancel_pending_transitions(&self) {
        self.cancel_delayed_applications();
        self.clear_wardrobe_request_state();
        self.clear_transient_store_preview();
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
        } else if !has_hair_style(&held) && has_hair_style(&current) {
            // Repair a baseline that was frozen from a transient hairless clothing record. We
            // replace only when the new current appearance has actual hair; an intentionally
            // hairless current state never clears a previously good baseline.
            *held = current;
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
        if let Ok(mut pending) = self.pending_compositions.lock() {
            pending.clear();
        }
        self.clear_explicit_native_look();
        self.cancel_pending_transitions();
        self.clear_wardrobe_request_state();
        self.clear_wardrobe_confirmation();
        if let Ok(mut visible) = self.visible_outfit.lock() {
            *visible = None;
        }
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
        release_naked_lower_tag();
        self.live_model_applied.store(false, Relaxed);
        if let Ok(mut current) = self.live_model_id.lock() {
            *current = None;
        }
        if let Ok(mut target) = self.live_model_target_id.lock() {
            *target = None;
        }
        if let Ok(mut transient) = self.transient_store_look.lock() {
            *transient = None;
        }
        self.live_model_retries.store(0, Relaxed);
        self.applying_look.store(false, Relaxed);
    }

    fn begin_live_model_application(&self, id: &str) {
        let visible_model = self
            .live_model_id
            .lock()
            .ok()
            .and_then(|current| current.clone());
        let requested_model = self
            .live_model_target_id
            .lock()
            .ok()
            .and_then(|target| target.clone());
        let reclicking_same_model = visible_model
            .as_deref()
            .or(requested_model.as_deref())
            .is_some_and(|current| current == id);
        self.reset_character_runtime();
        self.clear_model_bound_look_state();
        if reclicking_same_model {
            // Re-selecting the model already on screen is an explicit request to rebuild it from
            // its native appearance. Switching away and back keeps the other model's snapshot
            // until eviction, which is what makes repeated A -> B -> A switches fast.
            self.invalidate_live_model(id);
        }
        // Set intent before composing: if streaming files are not ready yet, the tick loop keeps
        // retrying this exact model instead of falling back to the legacy put_on/take path. This
        // is deliberately not `live_model_applied`; only an accepted runtime commit publishes the
        // visible identity.
        self.set_live_model_target(id);
    }

    /// Drop outfit snapshots that belong to a model the player is leaving. Keeping them made a
    /// later Naked-off or preset-restore action bring back the previous model's outfit, and kept
    /// Vicki's base-skin flag alive after switching to another body.
    fn clear_model_bound_look_state(&self) {
        if let Ok(mut saved) = self.naked_back.lock() {
            *saved = None;
        }
        if let Ok(mut saved) = self.user_back.lock() {
            *saved = None;
        }
        self.skin_worn.store(false, Relaxed);
        self.skin_made.store(false, Relaxed);
        self.skin_stale.store(true, Relaxed);
        self.skin_retry.store(0, Relaxed);
        self.body_repair_done.store(false, Relaxed);
    }

    fn clear_live_model_retry(&self) {
        self.live_model_retries.store(0, Relaxed);
    }

    fn schedule_live_model_retry(&self, startup: bool) -> bool {
        let attempt = self.live_model_retries.fetch_add(1, Relaxed);
        if attempt >= LIVE_MODEL_RETRY_LIMIT {
            self.clear_wardrobe_retry();
            crate::overlay::cancel_progress();
            if let Ok(mut target) = self.live_model_target_id.lock() {
                *target = None;
            }
            say(format_args!(
                "{} protagonist: released the unfinished model target after the bounded retry window so the panel and saved clothing remain usable",
                self.name
            ));
            return false;
        }
        crate::overlay::update_progress(
            live_model_retry_progress(attempt + 1),
            format!("正在加载 {} 的模型资源", self.selected_model_name()),
        );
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
        self.clear_preserved_outfit();
        self.using_panel_outfit.store(false, Relaxed);
        if let Ok(mut held) = self.original_panel_outfit.lock() {
            *held = None;
        }
        self.reset_startup_outfit_prefetch();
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
        if let Ok(mut looks) = self.native_passthrough_looks.lock() {
            looks.clear();
        }
        if let Ok(mut looks) = self.model_source_looks.lock() {
            looks.clear();
        }
        if let Ok(mut requested) = self.model_source_files_requested.lock() {
            requested.clear();
        }
        if let Ok(mut sources) = self.model_source_compositions.lock() {
            sources.clear();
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
                    for held in states.drain(..) {
                        (c.clear)(held.state);
                        (c.release)(held.state);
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

    /// Prefer the look the game actually applied; `wearing_pieces` is updated by every successful
    /// dress hook, while `merge_current` can otherwise lag behind a native outfit change.
    fn current_visible_pieces_for_model(
        &self,
        selected_id: &str,
        base: &[(u32, u32)],
    ) -> Option<Pieces> {
        let required: Pieces = base
            .iter()
            .copied()
            .filter(|(component, _)| !is_guest_garment(*component))
            .collect();
        if required.is_empty() {
            return None;
        }
        let matches = |visible: &Pieces| {
            !visible.is_empty() && required.iter().all(|piece| visible.contains(piece)) && {
                let (visible_base, _, _) = split_guest_layers_for_character(visible, selected_id);
                !visible_base.is_empty()
            }
        };
        if let Some(visible) = self.visible_outfit_snapshot() {
            if matches(&visible.pieces) {
                return Some(visible.pieces);
            }
        }
        if let Some(worn) = self.wearing_pieces.lock().ok().map(|held| held.clone()) {
            if matches(&worn) {
                return Some(worn);
            }
        }
        let composed = self.merge_current.load(Relaxed);
        if composed >= 0x1_0000 {
            if let Some(current) = look_pieces(composed as u64) {
                if matches(&current) {
                    return Some(current);
                }
            }
        }
        None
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
                || self.live_model_targets_selection()
                || settings::character(self.index).key != 0)
        {
            // Never derive the base from the live ped's record here. With body: theirs that
            // record remains the complete model built at session start (often Mandy) even after
            // a live switch to Vicki/Bailey/a custom slot. Resolve the selected model's own
            // source look directly every time instead.
            let selected_id = self.selected_model_id();
            let (pieces, model_filed, _, _) = self.full_look_for(selected_id)?;
            self.remember_model_order(&pieces);
            let (mut base, source_appearance, source_clothing) =
                split_guest_layers_for_character(&pieces, selected_id);
            if base.is_empty() {
                base = pieces
                    .iter()
                    .filter(|(component, _)| !is_guest_garment(*component))
                    .copied()
                    .collect();
            }
            if base.is_empty() {
                return Err("当前模型的身体基础层尚未读取完成".into());
            }
            if !selected_model_identity_complete(&base, selected_id) {
                return Err(format!(
                    "{} 的头、身体或皮肤材质尚未全部加载，暂不应用残缺服装",
                    self.selected_model_name()
                ));
            }
            let visible = self.current_visible_pieces_for_model(selected_id, &base);
            let cached_model_appearance = self.live_models.lock().ok().and_then(|live| {
                live.iter()
                    .find(|entry| entry.id == selected_id)
                    .map(|entry| entry.appearance.clone())
            });
            let mut initial_appearance = visible
                .as_ref()
                .map(|current| split_guest_layers_for_character(current, selected_id).1)
                .or(cached_model_appearance)
                .unwrap_or_else(|| source_appearance.clone());
            restore_missing_native_hair(&mut initial_appearance, &source_appearance);
            let appearance = self.stable_appearance(initial_appearance);
            let clothing = visible
                .as_ref()
                .map(|current| clothing_part(current, ClothingPart::Whole))
                .unwrap_or(source_clothing);
            let selected_pieces = visible
                .as_ref()
                .map(|current| merge_inherited_model_order(current, &base, &appearance, &clothing))
                .unwrap_or(pieces);
            self.remember_session_model_presentation(&base, &appearance);
            return Ok((
                base,
                appearance,
                clothing,
                keeps_mandy_source_beauty(selected_id, settings::custom_model()),
                model_filed,
                selected_pieces,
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
        if !selected_model_identity_complete(&base, selected_id) {
            return Err(format!(
                "{} 的头、身体或皮肤材质尚未全部加载，请等人物完整显示后再试",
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
        self.wardrobe_retry_in_for(
            delay,
            self.model_generation_now(),
            self.outfit_generation_now(),
        );
    }

    fn wardrobe_retry_in_for(
        &self,
        delay: std::time::Duration,
        model_generation: u64,
        outfit_generation: u64,
    ) {
        if !self.generations_are_current(model_generation, outfit_generation) {
            return;
        }
        // A composed look already has a direct dress retry with its exact deferred state. Do not
        // start a second rebuild path in parallel: whichever finished last used to restore an old
        // preset or default over the player's newer choice.
        if self.has_pending_look_retry() {
            return;
        }
        if let Ok(mut due) = self.wardrobe_retry_due.lock() {
            if due.is_some() {
                return;
            }
            *due = Some(WardrobeRetry {
                due: std::time::Instant::now() + delay,
                model_generation,
                outfit_generation,
            });
        }
    }

    fn take_due_wardrobe_retry(&self) -> bool {
        let Ok(mut due) = self.wardrobe_retry_due.lock() else {
            return false;
        };
        let Some(retry) = *due else {
            return false;
        };
        if std::time::Instant::now() < retry.due {
            return false;
        }
        *due = None;
        if !self.generations_are_current(retry.model_generation, retry.outfit_generation) {
            say(format_args!(
                "{} wears: dropped a stale wardrobe/open-model retry from model generation {}",
                self.name, retry.model_generation
            ));
            return false;
        }
        true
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
        if !settings::save_user_preset(slot, settings::SavedOutfit { filed, pieces }) {
            say(format_args!(
                "{} wears: wardrobe preset {} could not be written; its previous contents were kept",
                self.name,
                slot + 1
            ));
            return false;
        }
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
            let held = crate::native_loader::hold_look(outfit.source_key, &source_look);
            if held.code != 0 {
                // Guest catalogues identify the look by its default-look index. If the exact
                // selector cannot be reconstructed without a resident source ped, retaining all
                // of that one source model's outfits is still bounded and keeps the selected
                // clothing independent of whether its NPC happens to be nearby.
                crate::native_loader::hold_all_outfits(outfit.source_key);
            }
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
            let ready = native_model_look_ready(MANDY_KEY, &look);
            self.ask_model_files_once(model.number, look, look.as_ptr() as usize);
            request_model_outfit(mandy.2, index as u32);
            ready
        } else {
            crate::native_loader::hold_all_outfits(MANDY_KEY);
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
                    if let Some(model_look) = self.stable_model_source_look(id, look) {
                        self.ask_model_files_once(model.number, look, model_look);
                    }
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
                let mut look = [0u8; 16];
                if mem::bytes(own, &mut look) {
                    self.ask_model_files_once(self.number.load(Relaxed) as u32, look, own);
                }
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
                self.ask_model_files_once(model.number, look, look.as_ptr() as usize);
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
        if self.index != 0 || !crate::overlay::is_open() || crate::overlay::is_player_outfits_tab()
        {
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
        left: u16,
        model_generation: u64,
        outfit_generation: u64,
    ) {
        if let Ok(mut pending) = self.guest_redo.lock() {
            // Keep the newest retry when a slow source lookup from an older click returns after
            // the player has already selected another outfit or model.
            if pending.as_ref().is_some_and(|current| {
                current.model_generation > model_generation
                    || current.outfit_generation > outfit_generation
            }) {
                return;
            }
            *pending = Some(GuestPending {
                outfit,
                part,
                due: std::time::Instant::now() + GUEST_SOURCE_RETRY_DELAY,
                left,
                model_generation,
                outfit_generation,
            });
        }
    }

    fn take_due_guest(
        &self,
    ) -> Option<(&'static roster::GuestOutfit, ClothingPart, u16, u64, u64)> {
        let mut pending = self.guest_redo.lock().ok()?;
        let due = pending
            .as_ref()
            .is_some_and(|request| std::time::Instant::now() >= request.due);
        if !due {
            return None;
        }
        let request = pending.take()?;
        if request.model_generation != self.model_generation_now()
            || request.outfit_generation != self.outfit_generation_now()
        {
            return None;
        }
        Some((
            request.outfit,
            request.part,
            request.left,
            request.model_generation,
            request.outfit_generation,
        ))
    }

    fn queue_native_preset_retry(
        &self,
        slot: usize,
        left: u8,
        model_generation: u64,
        outfit_generation: u64,
    ) {
        if let Ok(mut pending) = self.native_preset_redo.lock() {
            if pending.as_ref().is_some_and(|current| {
                current.model_generation > model_generation
                    || current.outfit_generation > outfit_generation
            }) {
                return;
            }
            let delay = if left > 140 {
                std::time::Duration::from_millis(16)
            } else if left > 80 {
                std::time::Duration::from_millis(32)
            } else {
                std::time::Duration::from_millis(64)
            };
            *pending = Some(NativePresetPending {
                slot,
                due: std::time::Instant::now() + delay,
                left,
                model_generation,
                outfit_generation,
            });
        }
    }

    fn take_due_native_preset(&self) -> Option<NativePresetPending> {
        let mut pending = self.native_preset_redo.lock().ok()?;
        let due = pending
            .as_ref()
            .is_some_and(|request| std::time::Instant::now() >= request.due);
        if !due {
            return None;
        }
        let request = pending.take()?;
        if request.model_generation != self.model_generation_now()
            || request.outfit_generation != self.outfit_generation_now()
        {
            return None;
        }
        Some(request)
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
        retries_left: u16,
    ) -> Result<GuestOutcome, String> {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        self.apply_guest_outfit_with_retries_for(
            outfit,
            part,
            retries_left,
            request_model_generation,
            request_outfit_generation,
        )
    }

    fn apply_guest_outfit_with_retries_for(
        &self,
        outfit: &'static roster::GuestOutfit,
        part: ClothingPart,
        retries_left: u16,
        request_model_generation: u64,
        request_outfit_generation: u64,
    ) -> Result<GuestOutcome, String> {
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            return Ok(GuestOutcome::Superseded);
        }
        if !self.composition_ready() {
            crate::overlay::update_progress(18, "正在等待当前模型就绪");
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
        crate::overlay::update_progress(32, "正在读取当前模型与服装");
        self.request_guest_source_once(outfit, retries_left == GUEST_SOURCE_RETRIES);
        let (source_pieces, under, source_number) = if let Some(pieces) =
            catalog::pieces(outfit.source_key, outfit.source_look)
        {
            // The decoded catalogue is independent of ped streaming: these are the
            // stable item:state pairs. The source model is still asked for when it is resident:
            // the catalogue supplies the composition while that request streams the garment
            // meshes/textures. Without this step the composer can return a valid but visibly
            // partial outfit (for example only a shoe and a top).
            let source_number = if let Some(source) = lookup(outfit.source_key) {
                self.request_guest_source_files_once(
                    outfit,
                    source.number,
                    retries_left < GUEST_SOURCE_RETRIES,
                );
                crate::overlay::update_progress(42, "正在加载来源角色的服装文件");
                source.number
            } else {
                crate::overlay::update_progress(
                    remaining_attempt_progress(retries_left, GUEST_SOURCE_RETRIES, 18, 56),
                    "正在加载来源角色资源",
                );
                0
            };
            (pieces.to_vec(), outfit.source_look as u32, source_number)
        } else {
            // Compatibility fallback for an incomplete catalogue/older build. A model
            // lookup is required only on this path; the stable catalogue above does not
            // use the 32-bit offline resource number.
            let Some(source) = lookup(outfit.source_key) else {
                if retries_left > 0 {
                    crate::overlay::update_progress(
                        remaining_attempt_progress(retries_left, GUEST_SOURCE_RETRIES, 18, 56),
                        "正在加载来源角色资源",
                    );
                    self.queue_guest_retry(
                        outfit,
                        part,
                        retries_left - 1,
                        request_model_generation,
                        request_outfit_generation,
                    );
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
            crate::overlay::update_progress(42, "正在加载来源角色的服装文件");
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
                    self.queue_guest_retry(
                        outfit,
                        part,
                        retries_left - 1,
                        request_model_generation,
                        request_outfit_generation,
                    );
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
        crate::overlay::update_progress(62, "正在合成服装与角色外观");
        let stale = self.merge_stale.load(Relaxed);
        let mut cached = if stale {
            None
        } else {
            self.merge_by_pieces.lock().ok().and_then(|made| {
                made.iter()
                    .find(|entry| entry.0 == signature)
                    .map(|entry| entry.1)
            })
        };
        if let Some(cached_look) = cached {
            let complete = look_pieces(cached_look as u64).is_some_and(|actual| {
                composition_is_complete(&actual, &base, &combined_clothing)
                    && composition_keeps_requested_hair(&actual, &appearance)
            });
            if !complete {
                self.forget_invalid_composition(signature, cached_look);
                cached = None;
                say(format_args!(
                    "{} wears: discarded an incomplete cached guest outfit for {}; its model body, garments or hairstyle are no longer fully resident",
                    self.name, outfit.id
                ));
            }
        }
        let look = if let Some(look) = cached {
            self.remember_made_look((0, 0, 0), look);
            look
        } else {
            let (produced, count, busy) = self.compose(&all, filed);
            let Some(look) = produced else {
                return Err(if busy {
                    "游戏合成器正忙，请稍后重试".to_string()
                } else {
                    format!(
                        "{} 这套服装合成失败（{} 个服装层），请稍后重试",
                        outfit.category, combined_clothing_len
                    )
                });
            };
            let produced_pieces = look_pieces(look as u64).unwrap_or_default();
            let produced_clothing = produced_pieces
                .iter()
                .copied()
                .filter(|(component, _)| is_guest_garment(*component))
                .collect::<Pieces>();
            let missing = missing_guest_coverage(&combined_clothing, &produced_clothing);
            let missing_identity = !composition_has_identity(&produced_pieces, &base);
            let missing_outerwear =
                !required_outerwear_is_present(&combined_clothing, &produced_pieces);
            let missing_hair = !composition_keeps_requested_hair(&produced_pieces, &appearance);
            if missing_identity || !missing.is_complete() || missing_outerwear || missing_hair {
                self.forget_invalid_composition(signature, look);
                let missing_names = missing.names();
                if retries_left > 0 {
                    crate::overlay::update_progress(
                        remaining_attempt_progress(retries_left, GUEST_SOURCE_RETRIES, 64, 88),
                        "正在加载服装纹理与部件",
                    );
                    self.queue_guest_retry(
                        outfit,
                        part,
                        retries_left - 1,
                        request_model_generation,
                        request_outfit_generation,
                    );
                    say(format_args!(
                        "{} wears: guest outfit {} is still streaming; {} (source model {}, source clothing [{}], composed clothing [{}]); retrying",
                        self.name,
                        outfit.id,
                        if missing_identity {
                            "the selected model has no complete head/body/skin identity in the composed look".to_string()
                        } else if missing_hair {
                            "the requested hairstyle was omitted or changed to an empty state".to_string()
                        } else if missing_outerwear {
                            "missing the requested outerwear layer".to_string()
                        } else {
                            format!("missing {missing_names}")
                        },
                        source_number,
                        shown(&source_clothing),
                        shown(&produced_clothing)
                    ));
                    return Ok(GuestOutcome::Pending);
                }
                say(format_args!(
                    "{} wears: guest outfit {} remained incomplete after {} source retries; {}. The previous outfit is kept (source clothing [{}], composed clothing [{}])",
                    self.name,
                    outfit.id,
                    GUEST_SOURCE_RETRIES,
                    if missing_identity {
                        "the selected model had no complete head/body/skin identity".to_string()
                    } else if missing_hair {
                        "the requested hairstyle was omitted or changed to an empty state".to_string()
                    } else if missing_outerwear {
                        "missing the requested outerwear layer".to_string()
                    } else {
                        format!("missing {missing_names}")
                    },
                    shown(&source_clothing),
                    shown(&produced_clothing)
                ));
                return Err(format!(
                    "{} 的{}资源没有完整加载，已保留当前衣服，请稍后重新选择",
                    outfit.category,
                    if missing_identity {
                        "人物头、身体或皮肤材质".to_string()
                    } else if missing_hair {
                        "当前选择的发型".to_string()
                    } else if missing_outerwear {
                        "外层服装".to_string()
                    } else {
                        missing_names
                    }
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
            self.remember_made_look((0, 0, 0), look);
            look
        };
        // Composition can take longer than the click that started it. Do not release the fixed
        // preset, mark the outfit as acquired, or replace a newer pending transaction when this
        // result has already been superseded.
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            say(format_args!(
                "{} wears: discarded a stale guest outfit composition for {} because a newer model or outfit request arrived",
                self.name, outfit.id
            ));
            return Ok(GuestOutcome::Superseded);
        }
        if settings::fixed_preset() {
            if !settings::select_user_preset() {
                return Err("无法保存服装预设状态，当前服装保持不变".to_string());
            }
            self.preset_once.store(true, Relaxed);
        }
        // The next guest look must start from the clothes that were just composed, not from
        // Mandy's original wardrobe captured when the session began. Without this, every later
        // whole outfit could retain the same old top, shorts and underwear as hidden layers.
        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(all),
            merge_base: Some(base),
            merge_appearance: Some(appearance),
            clear_wardrobe_cache: true,
            target_player: current_verified_lucia_player(),
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        };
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
        crate::overlay::update_progress(92, "正在应用到当前角色");
        if !self.dress_player_with_commit(look, "the selected guest outfit", &commit) {
            if acquired {
                announce_guest_outcome(outfit, GuestOutcome::Acquired);
            }
            self.queue_look_retry(look, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, Some(commit));
            crate::overlay::update_progress(95, "正在等待游戏确认服装");
            say(format_args!(
                "{} wears: guest outfit {} was composed; the first direct request was refused, so it will be retried automatically",
                self.name, outfit.id
            ));
            return Ok(GuestOutcome::Pending);
        }
        self.clear_merge_retry();
        crate::overlay::finish_progress("服装已应用");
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
    fn apply_native_preset(&self, slot: usize) -> Result<NativePresetOutcome, String> {
        self.apply_native_preset_with_retries(slot, NATIVE_PRESET_RETRIES)
    }

    fn apply_native_preset_with_retries(
        &self,
        slot: usize,
        retries_left: u8,
    ) -> Result<NativePresetOutcome, String> {
        let request_model_generation = self.model_generation_now();
        let request_outfit_generation = self.outfit_generation_now();
        if !self.composition_ready() {
            return Err(format!(
                "{} 人物模型尚未就绪",
                settings::character(self.index).name
            ));
        }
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
        if !self.prefetch_native_look(slot) && retries_left > 1 {
            self.queue_native_preset_retry(
                slot,
                retries_left - 1,
                request_model_generation,
                request_outfit_generation,
            );
            crate::overlay::update_progress(78, "正在等待原版套装源资源");
            return Ok(NativePresetOutcome::Pending);
        }
        // A clothing preset changes garments, not the player's beauty state. Even fixed Mandy must
        // keep the hairstyle, brows, lashes and make-up currently selected by the player; importing
        // Mandy's source look here previously changed gold hair to the preset's black hair.
        let appearance = current_appearance.clone();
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
        crate::overlay::update_progress(52, "正在合成角色与服装");
        let composed = self.compose_cached(&all, filed, 0x4e41_5449_5645_0001, &required);
        let look = if let Some(look) = composed.look {
            look
        } else {
            if !self.generations_are_current(request_model_generation, request_outfit_generation) {
                return Ok(NativePresetOutcome::Superseded);
            }
            if retries_left > 1 {
                self.queue_native_preset_retry(
                    slot,
                    retries_left - 1,
                    request_model_generation,
                    request_outfit_generation,
                );
                crate::overlay::update_progress(78, "正在等待原版套装资源");
                return Ok(NativePresetOutcome::Pending);
            }
            return Err(if composed.busy {
                "游戏合成器正忙，请稍后重试".to_string()
            } else {
                format!(
                    "{} 合成失败，已保留当前服装，请稍后重试",
                    crate::overlay::entry_label(slot)
                )
            });
        };
        if !look_pieces(look as u64)
            .is_some_and(|actual| composition_keeps_requested_hair(&actual, &appearance))
        {
            self.forget_invalid_composition(
                merge_signature(&all, filed, 0x4e41_5449_5645_0001),
                look,
            );
            return Err(format!(
                "{} 合成后缺少当前角色的发型，已保留当前外观；请稍后重试",
                crate::overlay::entry_label(slot)
            ));
        }
        // Releasing `PRESET_KIND` is a persistent side effect. It must only happen when the exact
        // request which composed this look still owns the current model and outfit generation.
        if !self.generations_are_current(request_model_generation, request_outfit_generation) {
            say(format_args!(
                "{} wears: discarded a stale native outfit {} composition because a newer model or outfit request arrived",
                self.name,
                slot + 1
            ));
            return Ok(NativePresetOutcome::Superseded);
        }
        // Native presets are one-shot compositions on the current model. Release an older fixed
        // preset only after the requested outfit composed successfully, so a failed load leaves
        // the previously selected preset and visible outfit intact.
        if !settings::select_user_preset() {
            return Err("无法保存服装预设状态，当前服装保持不变".to_string());
        }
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
        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(all),
            merge_base: Some(base),
            merge_appearance: Some(appearance),
            clear_wardrobe_cache: true,
            target_player: current_verified_lucia_player(),
            mark_wardrobe_sync: true,
            ..self.runtime_commit_for(look, request_model_generation, request_outfit_generation)
        };
        if !self.dress_player_with_commit(
            look,
            "the selected native outfit on the current model",
            &commit,
        ) {
            self.queue_look_retry(look, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, Some(commit));
            crate::overlay::update_progress(90, "正在应用到当前角色");
            say(format_args!(
                "{} wears: native outfit {} was composed for {}; the direct request was refused and will be retried",
                self.name,
                slot + 1,
                self.selected_model_name()
            ));
            return Ok(NativePresetOutcome::Pending);
        }
        self.clear_merge_retry();
        crate::overlay::finish_progress("服装已应用");
        say(format_args!(
            "{} wears: native outfit {} applied to {} with its own body and current player appearance",
            self.name,
            slot + 1,
                self.selected_model_name()
        ));
        Ok(NativePresetOutcome::Applied)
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
        if !settings::clear_user_preset(slot) {
            say(format_args!(
                "{} wears: wardrobe preset {} could not be cleared; its previous contents were kept",
                self.name,
                slot + 1
            ));
            return;
        }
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
            self.remember_visible_outfit_record(look, &pieces);
        }
    }

    /// Copy the look and its layers as one authoritative snapshot. Shop/wardrobe deltas use this
    /// pairing so a freshly visible garment set can never be interpreted with an older filing
    /// hash left behind by `merge_current`.
    fn remember_visible_outfit_record(&self, look: usize, pieces: &Pieces) {
        let mut bytes = [0u8; 16];
        if mem::bytes(look, &mut bytes) {
            if let Ok(mut visible) = self.visible_outfit.lock() {
                *visible = Some(VisibleOutfitRecord {
                    look: bytes,
                    pieces: pieces.to_vec(),
                });
            }
        } else if let Ok(mut visible) = self.visible_outfit.lock() {
            *visible = None;
        }
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces.to_vec();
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

/// Resolve the local player by its actual ped record. An exact lead record always wins over a
/// borrowed complete-model record, so Jason's own local ped can never be mistaken for Lucia just
/// because Lucia's Mandy record is also cached.
fn lead_for_ped_record<'a>(
    record: u64,
    leads: impl IntoIterator<Item = &'a Lead>,
) -> Option<&'a Lead> {
    if record == 0 {
        return None;
    }
    let mut borrowed = None;
    for lead in leads {
        if lead.record.load(Relaxed) as u64 == record {
            return Some(lead);
        }
        if borrowed.is_none() && lead.other_record.load(Relaxed) as u64 == record {
            borrowed = Some(lead);
        }
    }
    borrowed
}

/// Which lead owns the current local-player ped. `None` is a transient state while the game is
/// replacing the ped; known Jason ownership always wins over Lucia's cached borrowed record.
fn active_local_lead_index() -> Option<usize> {
    active_local_lead_index_for(local_player())
}

fn active_local_lead_index_for(player: u64) -> Option<usize> {
    if player == 0 {
        return None;
    }
    let record = mem::u64(player as usize + 0x20)?;
    lead_for_ped_record(record, LEADS.iter()).map(|lead| lead.index)
}

const LOCAL_OWNER_UNOBSERVED: isize = -2;
const LOCAL_OWNER_UNKNOWN: isize = -1;
static OBSERVED_LOCAL_OWNER: AtomicIsize = AtomicIsize::new(LOCAL_OWNER_UNOBSERVED);
static LAST_CONFIRMED_LOCAL_OWNER: AtomicIsize = AtomicIsize::new(LOCAL_OWNER_UNOBSERVED);

fn owner_code_as_option(code: isize) -> Option<usize> {
    usize::try_from(code).ok()
}

/// A live character/model transaction temporarily replaces the local ped record, so ownership can
/// read as `None` even though the panel is still operating on Lucia. Permit that narrow window
/// only after Lucia was the last confirmed local lead. Explicit Jason ownership, or a last
/// confirmed Jason lead, always keeps the panel closed.
fn panel_open_owner_allowed(
    active: Option<usize>,
    last_confirmed: Option<usize>,
    model_transaction_pending: bool,
) -> bool {
    match active {
        Some(owner) => owner == 0,
        None => model_transaction_pending && last_confirmed == Some(0),
    }
}

/// The `=` panel is part of Lucia's replacement UI. Do not even open its window while Jason owns
/// the local ped. A model transaction started from Lucia may temporarily hide its ped record from
/// the ownership resolver; that exact window may keep the panel usable, while a story handoff with
/// no active Lucia model transaction remains closed.
pub(crate) fn panel_can_open() -> bool {
    panel_open_owner_allowed(
        active_local_lead_index(),
        owner_code_as_option(LAST_CONFIRMED_LOCAL_OWNER.load(Relaxed)),
        LEADS[0].live_model_targets_selection(),
    )
}

fn lead_owns_active_local(active: Option<usize>, lead: usize) -> bool {
    active == Some(lead)
}

#[cfg(test)]
fn another_lead_owns_active_local(active: Option<usize>, lead: usize) -> bool {
    matches!(active, Some(active) if active != lead)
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
/// record through untouched, but only when it carries the current fixed model's complete body.
/// Lucia may pass through her own body layers; every other model must reject a mixed record that
/// still carries Lucia's body. Clothing-only records and custom/live models still use the
/// composer so their selected appearance cannot be replaced.
fn incoming_is_complete_selected_body(
    pieces: &[(u32, u32)],
    selected_body: &[(u32, u32)],
    selected_id: &str,
    custom_model: bool,
) -> bool {
    if custom_model
        || pieces
            .iter()
            .any(|(component, _)| belongs_to_another_complete_model(selected_id, *component))
        || (selected_id != "lucia" && lucias_body(pieces))
    {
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
    seen.iter()
        .any(|(_, whole)| lucias_body(whole) && pieces.iter().all(|p| whole.contains(p)))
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
    let mut identity = [0u8; 12];
    if !mem::bytes(asked as usize, &mut identity) {
        return None;
    }
    if let Ok(seen) = PIECES_SEEN.lock() {
        if let Some((_, pieces)) = seen.iter().find(|s| s.0 == identity) {
            return Some(pieces.clone());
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
            std::mem::transmute::<usize, Alloc>(at(0x01ad_8d40)),
            std::mem::transmute::<usize, OnState>(at(0x01ad_8a70)),
            std::mem::transmute::<usize, OnState>(at(0x0277_50b0)),
            std::mem::transmute::<usize, AddLook>(at(0x0277_5560)),
            std::mem::transmute::<usize, Get>(at(0x0277_2490)),
            std::mem::transmute::<usize, Lock>(at(0x0000_4b40)),
            std::mem::transmute::<usize, Lock>(at(0x04d9_dab0)),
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
    if let Some(read) = pieces.as_ref() {
        if let Ok(mut seen) = PIECES_SEEN.lock() {
            if seen.len() >= 4096 {
                seen.remove(0);
            }
            seen.push((identity, read.clone()));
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
            alloc: std::mem::transmute::<usize, unsafe extern "C" fn(*mut u32, *mut u8, u8)>(at(
                0x01ad_8d40,
            )),
            release: std::mem::transmute::<usize, unsafe extern "C" fn(u32)>(at(0x01ad_8a70)),
            clear: std::mem::transmute::<usize, unsafe extern "C" fn(u32)>(at(0x0277_50b0)),
            add: std::mem::transmute::<usize, unsafe extern "C" fn(*const u32, u32, u8, u8) -> u8>(
                at(0x01d8_e120),
            ),
            entry_of: std::mem::transmute::<usize, unsafe extern "C" fn(u32) -> u64>(at(
                0x0277_2490,
            )),
            recompute: std::mem::transmute::<usize, unsafe extern "C" fn(u64)>(at(0x0277_43b0)),
            make: std::mem::transmute::<
                usize,
                unsafe extern "C" fn(*mut u8, u64, u8, *const u8, *const u8, *const u8),
            >(at(0x007a_0e80)),
            lock: std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(at(0x0000_4b40)),
            unlock: std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(at(0x04d9_dab0)),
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
    if regs.rcx == local_player() && !lead_owns_active_local(active_local_lead_index(), 0) {
        return;
    }
    ready_early();
    let record = mem::u64(regs.rcx as usize + 0x20);
    // Once a live/custom model is active, the local ped can still carry the session-start fixed
    // model record while `other_record` already names the newly selected custom source. Route the
    // owning lead before record matching, otherwise the game applies the wardrobe request to the
    // stale fixed record and visibly switches the model back. The local player is not always
    // Lucia: a story switch can make Jason the local ped, and forcing LEADS[0] here replaced his
    // body with Mandy/Lucia's appearance.
    if regs.rcx == local_player() {
        let local_lead = record.and_then(|wanted| lead_for_ped_record(wanted, LEADS.iter()));
        if let Some(lead) = local_lead {
            if lead.known() && lead.selected_model_needs_original_clothes_base() {
                dress_selected_appearance(lead, regs);
                return;
            }
        }
    }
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
    // This mod replaces Lucia only. Leave every Jason dress request and its original body,
    // clothing, hair and accessories completely untouched.
    if lead.index != 0 {
        return;
    }
    if lead.applying_look.load(Relaxed) {
        // This hook is the synchronous echo of one of our own direct dress calls. The requested
        // look is already the selected model/outfit; re-composing or queueing a local retry here
        // creates a self-sustaining loop and flashes partial/default outfits on every cycle.
        return;
    }
    let wearing = lead.wearing();
    let selected_base = lead.selected_model_needs_original_clothes_base();
    let local_ped = regs.rcx == local_player();
    if local_ped && !lead_owns_active_local(active_local_lead_index(), lead.index) {
        return;
    }
    // Only the game's queued wardrobe/shop/outfit wrapper (`+0x19e4e60`, call site +0x19e4ec8)
    // emits the multi-stage confirmation burst seen in runtime logs. Direct APPLY_OUTFIT callers
    // build or refresh a ped synchronously and must never be debounced as wardrobe edits.
    let local_request =
        local_ped && BASE.load(Relaxed) != 0 && regs.ret == (at(WRAPPER_DRESS_SITE) + 5) as u64;
    if local_ped && !local_request {
        lead.clear_pending_wardrobe_request();
    }
    let (request_key, request_kind) = if regs.rdx >= 0x1_0000 {
        (
            mem::u64(regs.rdx as usize).unwrap_or(0),
            mem::u8(regs.rdx as usize + 8).unwrap_or(0) & 0xf,
        )
    } else {
        (0, 0)
    };
    let requested = if local_request {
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
            if !is_merged {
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
                        *redo = Some(LookRetry {
                            look: merged_look,
                            due: std::time::Instant::now() + MERGE_RETRY_DELAY,
                            attempts: GUEST_MERGE_RETRIES,
                            model_generation: generation,
                            outfit_generation: lead.outfit_generation_now(),
                            commit_expected: false,
                        });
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
            // The entry hook runs before the game performs the rewritten dress call. A pending
            // commit belongs to a specific request; when a newer choice already owns that slot,
            // do not let this older callback populate the visible/model caches before the game
            // even reports whether the rewritten look was accepted.
            let accepted_look_owns_runtime = matches!(
                lead.pending_commit_relation(applied as usize),
                PendingCommitRelation::None
            );
            let runtime_has_selected_model = !lead.selected_model_needs_original_clothes_base()
                || look_has_complete_selected_model(applied, lead.selected_model_id());
            if wearing && local_ped && accepted_look_owns_runtime && runtime_has_selected_model {
                lead.remember_player_look(applied);
            }
            if request_kind != 1
                && (local_ped || is_merged)
                && accepted_look_owns_runtime
                && runtime_has_selected_model
            {
                lead.merge_current.store(merged_look, Relaxed);
            }
        }
        None if regs.rcx == local_player() => {
            if regs.rcx == local_player() {
                let owns_runtime = matches!(
                    lead.pending_commit_relation(regs.rdx as usize),
                    PendingCommitRelation::None
                );
                let runtime_has_selected_model = !lead.selected_model_needs_original_clothes_base()
                    || look_has_complete_selected_model(regs.rdx, lead.selected_model_id());
                if wearing && owns_runtime && runtime_has_selected_model {
                    lead.remember_player_look(regs.rdx);
                    if request_kind != 1 && !lead.naked.load(Relaxed) {
                        let saved = lead.saved_player_look();
                        if saved != 0 && same_look_bytes(saved, regs.rdx) {
                            lead.merge_current.store(saved, Relaxed);
                        }
                    }
                } else if owns_runtime && runtime_has_selected_model {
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
            if n == 1 || n.is_multiple_of(1000) {
                say(format_args!("{} wears: a repeat of the last request for the same ped was left out ({n} so far)", lead.name));
            }
        }
    }
    *last = Some((asked, now));
}

/// Entry of the routine that builds a ped dressed: `ecx` the model number, `rdx` the appearance.
unsafe extern "C" fn build_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    if active_local_lead_index() == Some(1) {
        return;
    }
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
    // Never build Jason from a model or outfit selected for Lucia.
    if lead.index != 0 {
        return;
    }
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
    // Every new world/save begins with the game's own outfit. A remembered panel slot stays
    // selected for convenience, but only a fresh panel click may activate it again.
    settings::deactivate_preset_for_world();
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
        lead.startup_default_pending.store(false, Relaxed);
        let startup_wardrobe = lead_owns_lucia_outfit_state(lead.index)
            && (settings::wardrobe_preset()
                || (settings::custom_model().is_some() && !settings::restore()));
        if startup_wardrobe {
            if startup_model_needs_settle(
                lead.index,
                settings::character(lead.index).key,
                settings::restore(),
                settings::wardrobe_preset(),
                lead.index == 0 && settings::custom_model().is_some(),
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
        GuestOutcome::Pending | GuestOutcome::Superseded => {}
    }
}

/// A live-composed model must wait for its first complete build before an active panel outfit or
/// the panel's pose can be installed. Persisted default garments are never part of world startup.
fn startup_model_needs_settle(
    lead: usize,
    selected_key: u64,
    restore: bool,
    wardrobe_preset: bool,
    custom_model: bool,
) -> bool {
    if restore || lead != 0 || (selected_key == 0 && !custom_model) {
        return false;
    }
    wardrobe_preset || custom_model
}

fn supersedes_pending_transition(action: crate::overlay::PanelAction) -> bool {
    use crate::overlay::PanelAction as A;
    matches!(
        action,
        A::Apply
            | A::ApplyPlayerOutfit
            | A::Naked
            | A::ToggleOutfit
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

fn panel_action_allowed_during_model_transition(action: crate::overlay::PanelAction) -> bool {
    use crate::overlay::PanelAction as A;
    matches!(
        action,
        A::Close
            | A::SelectMandy
            | A::SelectLucia
            | A::SelectVicki
            | A::SelectBailey
            | A::SelectPhoto(_)
            | A::ConfirmPhoto(_)
            | A::ConfirmPreview
            | A::CancelPreview
    )
}

/// The modal on-screen panel. Its overlay thread owns the `=` key timer; this game thread only
/// consumes one deliberate mouse action at a time, so browsing never composes or loads an outfit.
fn preset_keys(lead: &Lead) {
    // Re-check ownership at consumption time, not only when the tick starts. A story handoff can
    // land between the frame gate and the queued click; an unresolved local ped is still a reject.
    let active_owner = active_local_lead_index();
    let owns_local = lead_owns_active_local(active_owner, lead.index);
    let model_transition = !owns_local
        && panel_open_owner_allowed(
            active_owner,
            owner_code_as_option(LAST_CONFIRMED_LOCAL_OWNER.load(Relaxed)),
            lead.live_model_targets_selection(),
        );
    if !owns_local && !model_transition {
        return;
    }
    // The overlay hides as soon as Apply is clicked or a slot is double-clicked. The action is
    // intentionally still consumed here on the game thread, where the composer and dress calls
    // are legal; requiring the panel to remain open added a game frame or more before the outfit
    // even started loading.
    let Some((action, slot)) = crate::overlay::take_action() else {
        return;
    };
    if model_transition && !panel_action_allowed_during_model_transition(action) {
        crate::overlay::set_status("模型仍在切换；本次仅处理新的模型选择，旧请求已忽略");
        return;
    }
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
                    lead.capture_model_switch_outfit();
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
                    lead.clear_model_bound_look_state();
                    lead.set_live_model_target(photos::SLOTS[i].0);
                    crate::overlay::set_open(false);
                    match lead.apply_custom_model_live(i, Some(local_player())) {
                        Ok(true) => crate::overlay::set_status(format!(
                            "{message}；已立即套用当前原版服装，并兼容原版服装槽"
                        )),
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
            if was_active {
                lead.capture_model_switch_outfit();
            }
            lead.invalidate_live_model(photos::SLOTS[i].0);
            let mut restored_base = false;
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
                    lead.clear_model_bound_look_state();
                    lead.invalidate_live_model(base);
                    restored_base = lead
                        .apply_full_look_live(
                            base,
                            "the restored fixed model",
                            Some(local_player()),
                        )
                        .unwrap_or(false);
                }
            }
            match photos::remove(i) {
                Ok(Some((_, true))) if was_active && restored_base => crate::overlay::set_status(
                    "已切回基础模型和当前原版服装，并删除该自定义槽位及其模组资源引用",
                ),
                Ok(Some((_, false))) if was_active => crate::overlay::set_status(
                    "已删除该槽位；当前角色或其他槽位仍使用此模型，因此保留资源引用",
                ),
                Ok(Some((_, true))) => {
                    crate::overlay::set_status("已删除该自定义模型槽位，并释放模组持有的资源引用")
                }
                Ok(Some((_, false))) => crate::overlay::set_status(
                    "已删除该槽位；其他槽位或当前角色仍使用该模型，因此保留资源引用",
                ),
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
                lead.clear_model_bound_look_state();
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
                crate::overlay::cancel_progress();
                crate::overlay::set_status("这个自定义槽还没有保存模型，请先扫描附近女性");
                return;
            }
            // The saved catalogue row is already immutable evidence from scanning. Do not require
            // `lookup()`/`photo_valid()` here: that check failed whenever streaming or a save
            // transition had unloaded the model, which made offline custom slots unselectable
            // before `full_look_for()` even got a chance to request them again.
            let was_fixed_preset = settings::fixed_preset();
            let base = settings::character(0).id;
            lead.capture_model_switch_outfit();
            if !matches!(base, "lucia" | "mandy" | "vicki" | "bailey") {
                let _ = settings::select_character(0, "mandy");
            }
            if !settings::select_custom_model_with_user_preset(Some(index)) {
                crate::overlay::cancel_progress();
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
            crate::overlay::update_progress(20, format!("正在读取 {name} 的模型外观"));
            match lead.apply_custom_model_live(index, Some(local_player())) {
                Ok(true) => {
                    if lead.has_preserved_outfit() {
                        crate::overlay::update_progress(82, "正在恢复切换前的服装");
                    } else {
                        crate::overlay::finish_progress(format!("{name} 已切换完成"));
                    }
                    crate::overlay::set_status(format!(
                        "已立即把 {name} 的完整外观套用到当前主角；无需重开游戏"
                    ));
                }
                Ok(false) => {
                    crate::overlay::update_progress(88, "正在等待游戏确认模型");
                    crate::overlay::set_status(format!("{name} 已合成，游戏正在自动应用到当前主角"))
                }
                Err(reason) => {
                    let retrying = lead.schedule_live_model_retry(false);
                    if retrying {
                        crate::overlay::update_progress(34, format!("正在加载 {name} 的模型资源"));
                    } else {
                        crate::overlay::cancel_progress();
                    }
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
            crate::overlay::cancel_progress();
            crate::overlay::set_status("该模型选项已删除；请选择固定模型或自定义槽");
            return;
        }
        if fixed_model_selection_is_already_visible(
            settings::custom_model(),
            settings::character(0).id,
            id,
            lead.live_model_matches_selection(),
            lead.composition_ready(),
        ) {
            crate::overlay::set_open(false);
            crate::overlay::finish_progress(format!("{name} 已是当前模型"));
            crate::overlay::set_status(format!(
                "当前已经是 {name}；已保留现在的衣服和发型，无需重复加载模型"
            ));
            say(format_args!(
                "{} protagonist: {} is already the visible live model; kept the current outfit without rebuilding",
                lead.name, name
            ));
            return;
        }
        let borrowed_body_in_world = settings::body_theirs(0) || lead.other.load(Relaxed) != 0;
        let was_fixed_preset = settings::fixed_preset();
        lead.capture_model_switch_outfit();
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
        crate::overlay::update_progress(20, format!("正在读取 {name} 的模型外观"));
        match lead.apply_full_look_live(id, "the selected fixed model", Some(local_player())) {
            Ok(true) if id == "lucia" && borrowed_body_in_world => {
                if lead.has_preserved_outfit() {
                    crate::overlay::update_progress(82, "正在恢复切换前的服装");
                } else {
                    crate::overlay::finish_progress("模型切换完成");
                }
                crate::overlay::set_status(
                    "已切回露西亚外观；本局底层仍在借用上一个角色记录，原版手机、剧情和动作需返回主菜单读取存档后才完整恢复。露西亚选择已保存，下次启动不再借用",
                )
            }
            Ok(true) => {
                if lead.has_preserved_outfit() {
                    crate::overlay::update_progress(82, "正在恢复切换前的服装");
                } else {
                    crate::overlay::finish_progress(format!("{name} 已切换完成"));
                }
                crate::overlay::set_status(format!(
                    "已立即切换为 {name} 的外观；下次读档将使用该固定完整模型"
                ))
            }
            Ok(false) => {
                crate::overlay::update_progress(88, "正在等待游戏确认模型");
                crate::overlay::set_status(format!("{name} 已合成，游戏正在自动应用到当前主角"))
            }
            Err(reason) => {
                let retrying = lead.schedule_live_model_retry(false);
                if retrying {
                    crate::overlay::update_progress(34, format!("正在加载 {name} 的模型资源"));
                } else {
                    crate::overlay::cancel_progress();
                }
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
        crate::overlay::set_status("角色资源尚未就绪，当前穿搭未改动");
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
            lead.capture_original_before_panel_preset();
            lead.begin_explicit_outfit_action();
            remember_user_before_preset(lead);
            let native = settings::is_native_slot(slot);
            let was_fixed_preset = settings::fixed_preset();
            if native {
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
                crate::overlay::update_progress(
                    18,
                    format!("正在准备 {}", crate::overlay::entry_label(slot)),
                );
                match lead.apply_native_preset(slot) {
                    Ok(NativePresetOutcome::Applied) => {
                        lead.using_panel_outfit.store(true, Relaxed);
                        crate::overlay::finish_progress("服装已应用");
                        crate::overlay::set_status(format!(
                            "已应用 {}；{} 的身体、当前玩家发型和妆容均保持不变",
                            crate::overlay::entry_label(slot),
                            lead.selected_model_name()
                        ));
                    }
                    Ok(NativePresetOutcome::Pending) => {
                        lead.using_panel_outfit.store(true, Relaxed);
                        crate::overlay::update_progress(92, "正在等待游戏确认服装");
                        crate::overlay::set_status(format!(
                            "{} 已合成，游戏正在自动应用",
                            crate::overlay::entry_label(slot)
                        ));
                    }
                    Ok(NativePresetOutcome::Superseded) => {}
                    Err(reason) => {
                        crate::overlay::cancel_progress();
                        crate::overlay::set_status(format!(
                            "未能应用 {}：{reason}",
                            crate::overlay::entry_label(slot)
                        ))
                    }
                }
            } else if let Some(outfit) = crate::overlay::guest_outfit(slot) {
                let part = crate::overlay::selected_part();
                crate::overlay::remember_guest_slot(slot);
                // The composer asks for source assets on this game thread, so return focus first
                // and let the game render while it waits instead of holding the modal over it.
                crate::overlay::set_open(false);
                crate::overlay::set_status(format!(
                    "正在直接加载 {} 的“{}”；不需要先遇到来源角色，当前模型的脸和身体保持固定",
                    crate::overlay::entry_label(slot),
                    part.label()
                ));
                crate::overlay::update_progress(
                    15,
                    format!("正在加载 {}", crate::overlay::entry_label(slot)),
                );
                match lead.apply_guest_outfit(outfit, part) {
                    Ok(outcome) => {
                        if outcome != GuestOutcome::Superseded {
                            lead.using_panel_outfit.store(true, Relaxed);
                        }
                        announce_guest_outcome(outfit, outcome);
                        if outcome == GuestOutcome::Pending {
                            crate::overlay::set_status(format!(
                                "{} 正在加载，请稍候；系统会自动换上，不要重复点击",
                                crate::overlay::entry_label(slot)
                            ));
                        } else if outcome == GuestOutcome::Superseded {
                            // A newer click/model already owns the status line. Do not overwrite
                            // it with a misleading loading message from the superseded request.
                            return;
                        }
                    }
                    Err(reason) => {
                        crate::overlay::cancel_progress();
                        crate::overlay::set_status(format!(
                            "未能应用 {}：{reason}",
                            crate::overlay::entry_label(slot)
                        ))
                    }
                }
                return;
            } else {
                crate::overlay::forget_guest_slot();
                lead.clear_merge_retry();
                let already_active =
                    settings::wardrobe_preset() && settings::wardrobe_slot() == slot;
                if !settings::select_wardrobe_preset(slot) {
                    crate::overlay::set_status("服装设置写入失败；原预设保持不变");
                    return;
                }
                crate::overlay::set_status(format!(
                    "正在应用 {}：面板已收起，游戏会立即加载；按 = 可重新打开",
                    crate::overlay::entry_label(slot)
                ));
                crate::overlay::update_progress(
                    18,
                    format!("正在应用 {}", crate::overlay::entry_label(slot)),
                );
                // A foreground modal window can sharply lower the game's frame rate. Returning
                // focus now lets the game load and apply the outfit at normal speed.
                crate::overlay::set_open(false);
                if already_active {
                    // Re-applying the already selected slot does not change `preset_state`, so
                    // the every-frame change detector intentionally does nothing. Run the action
                    // here so a second click still rebuilds the preset around the current model
                    // and appearance instead of looking completely ignored.
                    if lead.apply_wardrobe_preset(slot) {
                        crate::overlay::finish_progress("服装已应用");
                        crate::overlay::set_status(format!(
                            "已重新应用 {}",
                            crate::overlay::entry_label(slot)
                        ));
                    } else {
                        crate::overlay::update_progress(55, "正在加载服装配置");
                        crate::overlay::set_status(format!(
                            "{} 正在合成或等待资源；请勿重复点击，模组会自动重试",
                            crate::overlay::entry_label(slot)
                        ));
                    }
                }
            }
            say(format_args!(
                "{} wears: requested {} from the modal panel",
                lead.name,
                crate::overlay::entry_label(slot)
            ));
        }
        crate::overlay::PanelAction::SavePlayerOutfit => {
            match lead.save_current_to_player_slot(slot) {
                Ok(count) => crate::overlay::set_status(format!(
                    "已保存 {}（{count} 个服装组件），当前穿搭不变",
                    settings::slot_label(slot)
                )),
                Err(reason) => crate::overlay::set_status(reason),
            }
        }
        crate::overlay::PanelAction::ApplyPlayerOutfit => {
            if !settings::is_player_preset_slot(slot) || !settings::user_preset_filled(slot) {
                crate::overlay::cancel_progress();
                crate::overlay::set_status("这个套装槽还未保存");
                return;
            }
            lead.capture_original_before_panel_preset();
            let already_active = settings::wardrobe_preset() && settings::wardrobe_slot() == slot;
            // Apply through the saved player-slot path, never through the guest catalogue even
            // though the two lists use overlapping numeric indices.
            if !settings::select_wardrobe_preset(slot) {
                crate::overlay::cancel_progress();
                crate::overlay::set_status("无法选择这套衣服；当前穿搭不变");
                return;
            }
            lead.using_panel_outfit.store(true, Relaxed);
            crate::overlay::forget_guest_slot();
            lead.begin_explicit_outfit_action();
            crate::overlay::update_progress(18, format!("正在应用 {}", settings::slot_label(slot)));
            if already_active {
                if lead.apply_wardrobe_preset(slot) {
                    crate::overlay::finish_progress("套装已应用");
                } else {
                    crate::overlay::update_progress(58, "正在加载套装资源");
                    crate::overlay::set_status("套装资源加载中，游戏会自动重试");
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
            lead.begin_explicit_outfit_action();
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
        crate::overlay::PanelAction::ToggleOutfit => {
            let was_panel_outfit =
                settings::fixed_preset() || lead.using_panel_outfit.load(Relaxed);
            crate::overlay::forget_guest_slot();
            lead.begin_explicit_outfit_action();
            lead.naked.store(false, Relaxed);
            lead.naked_retry.store(0, Relaxed);
            crate::overlay::begin_progress("正在切换衣服");
            match lead.toggle_clothing_outfit(was_panel_outfit) {
                Ok((applied, showing_model)) => {
                    if applied {
                        crate::overlay::finish_progress("衣服切换完成");
                    } else {
                        crate::overlay::update_progress(62, "正在加载切换目标的服装资源");
                    }
                    say(format_args!(
                        "{} wears: outfit toggle switched to {} ({})",
                        lead.name,
                        if showing_model {
                            "the selected model's native clothes"
                        } else {
                            "the player's captured clothes"
                        },
                        if applied { "applied" } else { "queued" }
                    ));
                    crate::overlay::set_status(if applied {
                        if showing_model {
                            "已切换到模型自带衣服；再次点击可切回玩家衣服"
                        } else {
                            "已切换到玩家当前衣服；再次点击可切回模型自带衣服"
                        }
                    } else if showing_model {
                        "正在切换为模型自带衣服；资源就绪后会自动应用"
                    } else {
                        "正在切换为玩家当前衣服；资源就绪后会自动应用"
                    });
                }
                Err(reason) => {
                    crate::overlay::cancel_progress();
                    say(format_args!(
                        "{} wears: outfit toggle failed: {reason}",
                        lead.name
                    ));
                    crate::overlay::set_status(format!("未能切换衣服：{reason}"));
                }
            }
            crate::overlay::set_open(false);
        }
        crate::overlay::PanelAction::Close => crate::overlay::set_open(false),
        crate::overlay::PanelAction::OpenPlayerOutfits => {}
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
        crate::overlay::set_status(format!(
            "裸装不可用：{} 人物模型尚未完整显示",
            lead.selected_model_name()
        ));
        return;
    }
    lead.cancel_pending_transitions();
    lead.clear_preserved_outfit();
    if !lead.naked.load(Relaxed) {
        crate::overlay::begin_progress("正在加载裸装身体资源");
        let Some(look) = lead.naked_made() else {
            lead.naked_retry.store(NAKED_PREPARE_RETRY_FRAMES, Relaxed);
            say(format_args!(
                "{} wears: naked anatomy resources are loading; automatic preparation queued",
                lead.name
            ));
            crate::overlay::set_status("正在加载完整裸装身体资源；就绪后会自动开启，无需再次点击");
            return;
        };
        crate::overlay::update_progress(85, "正在应用完整裸装");
        lead.naked.store(true, Relaxed);
        say(format_args!("{} wears: naked on", lead.name));
        let dressed = lead.dress_player(look as usize, "the naked look");
        lead.mark_wardrobe_sync_needed();
        if !dressed {
            lead.naked_retry.store(NAKED_APPLY_RETRY_FRAMES, Relaxed);
            lead.submit_native_persistent_retry(
                look as usize,
                4,
                lead.model_generation_now(),
                lead.outfit_generation_now(),
            );
            crate::overlay::set_status(
                "裸装已开启，正在等待游戏加载裸装资源；资源就绪后会自动应用",
            );
            crate::overlay::update_progress(95, "正在等待游戏确认裸装");
        } else {
            crate::overlay::finish_progress("裸装已加载完成");
            crate::overlay::set_status("裸装已开启；再次点击“开 / 关 裸装”恢复之前的整套衣服");
        }
    } else {
        crate::overlay::begin_progress("正在恢复裸装前的服装");
        lead.naked.store(false, Relaxed);
        lead.naked_retry.store(0, Relaxed);
        release_naked_lower_tag();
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
        if lead.dress_player(back, "the outfit she wore") {
            lead.mark_wardrobe_sync_needed();
            crate::overlay::finish_progress("已恢复裸装前服装");
            crate::overlay::set_status("裸装已关闭，已恢复之前的整套衣服");
        } else if back >= 0x1_0000 {
            lead.queue_look_retry(back, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, None);
            crate::overlay::update_progress(95, "正在等待游戏恢复之前的服装");
            crate::overlay::set_status("裸装已关闭，正在等待游戏恢复之前的整套衣服");
        } else {
            crate::overlay::cancel_progress();
            crate::overlay::set_status("裸装已关闭，但没有找到可恢复的上一套衣服；请重新选择服装");
        }
    }
}

fn local_owner_code(active: Option<usize>) -> isize {
    active.map_or(LOCAL_OWNER_UNKNOWN, |index| index as isize)
}

fn unsafe_local_owner_transition(previous: isize, current: isize) -> bool {
    // UNKNOWN (-1) is a transient handoff state, not Jason. Treating it as a different confirmed
    // owner cancelled every queued outfit/model retry during the exact window in which the game
    // was rebuilding Lucia's ped, which made valid panel actions appear to hang for 1-3 seconds.
    // Only a positive confirmed owner (Jason) invalidates Lucia's delayed work.
    current > 0 && previous != current
}

/// Cancel Lucia's delayed work once when ownership moves away from her. Checking every frame is
/// intentionally avoided because cancellation advances the outfit generation; unknown ownership
/// merely pauses execution, while a confirmed Jason handoff invalidates every queued Lucia action.
fn suspend_lucia_after_unsafe_owner_transition(active: Option<usize>) -> bool {
    let current = local_owner_code(active);
    if active.is_some() {
        LAST_CONFIRMED_LOCAL_OWNER.store(current, Relaxed);
    }
    let previous = OBSERVED_LOCAL_OWNER.swap(current, Relaxed);
    if !unsafe_local_owner_transition(previous, current) {
        return false;
    }
    LEADS[0].cancel_pending_transitions();
    LEADS[0].clear_live_model_retry();
    true
}

/// The modal is owned by Lucia. If Jason becomes the local player, close it and consume a queued
/// click so the action cannot fire later when Lucia returns.
fn reject_panel_action_for_lead(active: &Lead) {
    let action = crate::overlay::take_action();
    let was_open = crate::overlay::is_open();
    let should_announce =
        was_open || action.is_some_and(|(action, _)| action != crate::overlay::PanelAction::Close);
    if !should_announce {
        return;
    }
    crate::overlay::set_open(false);
    let message = format!(
        "当前主控角色是{}；MandyLove++ 只作用于露西亚，杰森的模型和服装保持游戏原样",
        active.name
    );
    crate::overlay::set_status(message.clone());
    say(format_args!(
        "panel: rejected because {} is the active local player; Jason and Lucia remain isolated",
        active.name
    ));
}

/// During a ped handoff the game briefly exposes no resolvable local lead. Pause all action
/// consumption and discard visible clicks, but wait for a confirmed owner before invalidating
/// Lucia's retry state; the direct dress path independently rejects the unknown state.
fn discard_panel_action_while_local_owner_unknown() {
    let action = crate::overlay::take_action();
    let was_open = crate::overlay::is_open();
    if !was_open && action.is_none() {
        return;
    }
    crate::overlay::set_open(false);
    if action.is_some() {
        crate::overlay::set_status("当前主控角色正在切换；为避免作用到杰森，操作已取消");
        say(format_args!(
            "panel: rejected because the active local lead is unresolved during a ped handoff"
        ));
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
        lead.queue_look_retry(look, MERGE_RETRY_DELAY, GUEST_MERGE_RETRIES, None);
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

const VK_LBUTTON_I: i32 = 0x01;
const VK_RETURN_I: i32 = 0x0d;
const VK_SPACE_I: i32 = 0x20;
const VK_X_I: i32 = 0x58;

fn binding_virtual_key(name: &str) -> Option<i32> {
    let name = name.trim().trim_matches(['"', '\'']);
    if name.is_empty() {
        return None;
    }
    let lower = name.to_ascii_lowercase();
    let key = match lower.as_str() {
        "mouse1" => 0x01,
        "mouse2" => 0x02,
        "mouse3" => 0x04,
        "mouse4" => 0x05,
        "mouse5" => 0x06,
        "backspace" => 0x08,
        "tab" => 0x09,
        "enter" | "return" => 0x0d,
        "shift" => 0x10,
        "ctrl" | "control" => 0x11,
        "alt" => 0x12,
        "esc" | "escape" => 0x1b,
        "space" => 0x20,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "insert" => 0x2d,
        "delete" => 0x2e,
        _ if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() => {
            name.chars().next()?.to_ascii_uppercase() as i32
        }
        _ if lower.starts_with('f') => {
            let number = lower[1..].parse::<i32>().ok()?;
            if (1..=24).contains(&number) {
                0x6f + number
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(key)
}

fn wardrobe_apply_keys_from_bindings(text: &str) -> Vec<i32> {
    for raw_line in text.lines() {
        let line = raw_line.split(['#', ';']).next().unwrap_or("").trim();
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        if !name.trim().eq_ignore_ascii_case("X") {
            continue;
        }
        return value.split(',').filter_map(binding_virtual_key).collect();
    }
    Vec::new()
}

fn wardrobe_confirm_keys() -> Vec<i32> {
    let mut keys = vec![VK_LBUTTON_I, VK_RETURN_I, VK_SPACE_I, VK_X_I];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent() {
            for path in [
                root.join("bindings.ini"),
                root.join("Vodka").join("bindings.ini"),
                root.join("Larp").join("bindings.ini"),
            ] {
                if let Ok(text) = std::fs::read_to_string(path) {
                    keys.extend(wardrobe_apply_keys_from_bindings(&text));
                    break;
                }
            }
        }
    }
    keys.sort_unstable();
    keys.dedup();
    keys.truncate(24);
    keys
}

fn wardrobe_confirm_mask(keys: &[i32]) -> u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::Input::XboxController::{
        XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_X, XINPUT_STATE, XUSER_MAX_COUNT,
    };

    // SAFETY: these are read-only Win32/XInput queries. The gamepad scan handles controller slot
    // changes and does not alter any controller state.
    let keyboard_or_mouse = keys
        .iter()
        .any(|&key| key_pressed_or_pressed_since(unsafe { GetAsyncKeyState(key) }));
    let mut gamepad = false;
    for index in 0..XUSER_MAX_COUNT {
        let mut state = XINPUT_STATE::default();
        if unsafe { XInputGetState(index, &mut state) } == 0
            && state.Gamepad.wButtons & (XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_X) != 0
        {
            gamepad = true;
            break;
        }
    }
    u32::from(keyboard_or_mouse) | (u32::from(gamepad) << 1)
}

static WARDROBE_CONFIRM_MONITOR_STARTED: AtomicBool = AtomicBool::new(false);

/// Sample wardrobe Apply controls independently of the game's render/game-logic frame. Low frame
/// rates and the game's own GetAsyncKeyState queries can clear the press-since-last-poll bit before
/// the every-frame hook runs, which made valid original-Lucia clicks look like navigation.
fn start_wardrobe_confirm_monitor() {
    if WARDROBE_CONFIRM_MONITOR_STARTED.swap(true, Relaxed) {
        return;
    }
    match std::thread::Builder::new()
        .name("MandyLove wardrobe input".into())
        .spawn(|| {
            let mut keys = wardrobe_confirm_keys();
            let mut reload_at = std::time::Instant::now() + std::time::Duration::from_secs(1);
            let mut previous = wardrobe_confirm_mask(&keys);
            loop {
                if std::time::Instant::now() >= reload_at {
                    keys = wardrobe_confirm_keys();
                    reload_at = std::time::Instant::now() + std::time::Duration::from_secs(1);
                }
                let mask = if crate::overlay::is_open() {
                    0
                } else {
                    wardrobe_confirm_mask(&keys)
                };
                if mask & !previous != 0 && LAST_CONFIRMED_LOCAL_OWNER.load(Relaxed) == 0 {
                    LEADS[0].record_wardrobe_confirm();
                }
                previous = mask;
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
        }) {
        Ok(_) => say(format_args!(
            "native wardrobe Apply input monitor started at 4 ms ({} bindings)",
            wardrobe_confirm_keys().len()
        )),
        Err(error) => {
            WARDROBE_CONFIRM_MONITOR_STARTED.store(false, Relaxed);
            say(format_args!(
                "native wardrobe Apply input monitor could not start: {error}"
            ));
        }
    }
}

/// `GetAsyncKeyState`'s low bit records a press that happened since the previous query, even when
/// a short click was released before this frame's poll. The high bit covers a key still held down.
/// Checking only the high bit missed quick Wear/Apply clicks at low frame rates.
fn key_pressed_or_pressed_since(value: i16) -> bool {
    value as u16 & 0x8001 != 0
}

const SDL_GAMEPAD_BUTTON_SOUTH: i32 = 0;
const SDL_GAMEPAD_BUTTON_WEST: i32 = 2;

#[derive(Clone, Copy)]
struct Sdl3GamepadApi {
    get_gamepads: unsafe extern "C" fn(*mut i32) -> *mut u32,
    get_gamepad_from_id: unsafe extern "C" fn(u32) -> *mut std::ffi::c_void,
    get_gamepad_button: unsafe extern "C" fn(*mut std::ffi::c_void, i32) -> u8,
    free: unsafe extern "C" fn(*mut std::ffi::c_void),
}

static SDL3_GAMEPAD_API: OnceLock<Option<Sdl3GamepadApi>> = OnceLock::new();
static SDL_GAMEPAD_APPLY_DOWN: AtomicBool = AtomicBool::new(false);
static SDL_GAMEPAD_CONFIRM_LOGGED: AtomicBool = AtomicBool::new(false);

fn sdl3_gamepad_api() -> Option<&'static Sdl3GamepadApi> {
    SDL3_GAMEPAD_API
        .get_or_init(|| {
            use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

            let module_name = [
                b'S' as u16,
                b'D' as u16,
                b'L' as u16,
                b'3' as u16,
                b'.' as u16,
                b'd' as u16,
                b'l' as u16,
                b'l' as u16,
                0,
            ];
            let module = unsafe { GetModuleHandleW(module_name.as_ptr()) };
            if module.is_null() {
                return None;
            }
            let get_gamepads = unsafe { GetProcAddress(module, b"SDL_GetGamepads\0".as_ptr())? };
            let get_gamepad_from_id =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadFromID\0".as_ptr())? };
            let get_gamepad_button =
                unsafe { GetProcAddress(module, b"SDL_GetGamepadButton\0".as_ptr())? };
            let free = unsafe { GetProcAddress(module, b"SDL_free\0".as_ptr())? };
            // SAFETY: the symbols come from the SDL3 library loaded in this process.
            Some(unsafe {
                Sdl3GamepadApi {
                    get_gamepads: std::mem::transmute(get_gamepads),
                    get_gamepad_from_id: std::mem::transmute(get_gamepad_from_id),
                    get_gamepad_button: std::mem::transmute(get_gamepad_button),
                    free: std::mem::transmute(free),
                }
            })
        })
        .as_ref()
}

fn sdl3_gamepad_apply_down() -> bool {
    let Some(api) = sdl3_gamepad_api() else {
        return false;
    };
    let mut count = 0i32;
    let list = unsafe { (api.get_gamepads)(&mut count) };
    if list.is_null() {
        return false;
    }
    let mut pressed = false;
    for index in 0..count.max(0) as usize {
        let id = unsafe { list.add(index).read() };
        let gamepad = unsafe { (api.get_gamepad_from_id)(id) };
        if gamepad.is_null() {
            continue;
        }
        let south = unsafe { (api.get_gamepad_button)(gamepad, SDL_GAMEPAD_BUTTON_SOUTH) };
        let west = unsafe { (api.get_gamepad_button)(gamepad, SDL_GAMEPAD_BUTTON_WEST) };
        if south != 0 || west != 0 {
            pressed = true;
            break;
        }
    }
    unsafe { (api.free)(list.cast()) };
    pressed
}

/// Read PlayStation/Xbox pad confirm buttons through the SDL3 instance already loaded by Vodka.
/// XInput misses controllers that the host reads through SDL's HID backend, and LARP translates
/// keyboard Apply bindings into gamepad input without changing the physical key state we sample.
fn poll_sdl_wardrobe_confirm(active_local: Option<usize>) {
    let down = sdl3_gamepad_apply_down();
    let previous = SDL_GAMEPAD_APPLY_DOWN.swap(down, Relaxed);
    if down && !previous && active_local == Some(0) && !crate::overlay::is_open() {
        if !SDL_GAMEPAD_CONFIRM_LOGGED.swap(true, Relaxed) {
            say(format_args!(
                "native wardrobe Apply input captured from SDL3 gamepad"
            ));
        }
        LEADS[0].record_wardrobe_confirm();
    }
}

/// Before the game's every-frame removal of peds, on its own thread: acts on a change of a
/// lead's character or look, or of the mod on/off.
unsafe extern "C" fn tick(_regs: *mut Regs) {
    let tick = TICKS.fetch_add(1, Relaxed).wrapping_add(1);
    if tick == 1 {
        say(format_args!("the every-frame hook runs"));
        start_wardrobe_confirm_monitor();
    }
    if IN_TICK.swap(true, Relaxed) {
        return;
    }
    let active_local = active_local_lead_index();
    suspend_lucia_after_unsafe_owner_transition(active_local);
    if active_local.is_none()
        && LAST_CONFIRMED_LOCAL_OWNER.load(Relaxed) == 0
        && LEADS[0].service_due_verified_retry_during_unknown_owner()
    {
        IN_TICK.store(false, Relaxed);
        return;
    }
    poll_sdl_wardrobe_confirm(active_local);
    if !lead_owns_active_local(active_local, 0) {
        if panel_open_owner_allowed(
            active_local,
            owner_code_as_option(LAST_CONFIRMED_LOCAL_OWNER.load(Relaxed)),
            LEADS[0].live_model_targets_selection(),
        ) {
            // The render/ped record can stay unresolved while a model is streaming. The panel is
            // still Lucia's and must remain latest-wins: process another model selection instead
            // of discarding it, keep loading Naked anatomy, and let the C++ worker retry only
            // against the exact ped it captured (the native layer rejects pointer changes).
            preset_keys(&LEADS[0]);
            LEADS[0].prepare_naked_during_transition();
            let local = local_player();
            if local != 0 {
                LEADS[0].service_native_retry(Some(local));
            }
            IN_TICK.store(false, Relaxed);
            return;
        }
        if let Some(active) = active_local.and_then(|index| LEADS.get(index)) {
            reject_panel_action_for_lead(active);
        } else {
            discard_panel_action_while_local_owner_unknown();
        }
        IN_TICK.store(false, Relaxed);
        return;
    }
    if FIRST_WORLD_FRAME_PENDING.load(Relaxed)
        && lead_owns_active_local(active_local, 0)
        && FIRST_WORLD_FRAME_PENDING.swap(false, Relaxed)
        && settings::consume_first_entry()
    {
        bootstrap_first_install_world_frame();
    }
    if tick.is_multiple_of(30)
        && lead_owns_active_local(active_local, 0)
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
    if lead_owns_active_local(active_local, 0) {
        preset_keys(&LEADS[0]);
    } else if let Some(active) = active_local.and_then(|index| LEADS.get(index)) {
        reject_panel_action_for_lead(active);
    }
    if tick.is_multiple_of(30) && !settings::native_slots_imported() {
        LEADS[0].import_native_wardrobe_presets();
    }
    if crate::overlay::is_open() && lead_owns_active_local(active_local, 0) {
        LEADS[0].prefetch_panel_resources();
        if tick.is_multiple_of(30) {
            crate::overlay::redraw();
        }
    }
    for lead in &LEADS {
        if tick.is_multiple_of(120) {
            lead.prewarm_naked_sources();
        }
        lead.service_startup_outfit_prefetch();
        if let Some(pending) = lead.take_due_wardrobe_request() {
            lead.finish_wardrobe_request(pending, active_local);
        }
        if let Some(pending) = lead.take_due_patch_retry() {
            lead.finish_patch_retry(pending);
        }
        // A native look selected in the panel is a one-shot action. If the first direct dress
        // request raced the ped or its files, try again briefly without engaging the composer.
        let left = lead.preset_once_retry.load(Relaxed);
        if left > 0 {
            lead.preset_once_retry.store(left - 1, Relaxed);
            if left % 5 == 0 && lead.put_on() {
                lead.remember_explicit_native_look(lead.look.load(Relaxed));
                lead.preset_once_retry.store(0, Relaxed);
                crate::overlay::finish_progress("外观已应用");
                crate::overlay::set_status("所选 Mandy 原生服装已应用，游戏衣柜仍可正常换装");
            } else if left == 1 {
                lead.preset_once.store(false, Relaxed);
                lead.preset_once_retry.store(0, Relaxed);
                crate::overlay::cancel_progress();
                crate::overlay::set_status("所选服装暂未应用成功，请按 = 重新打开面板后再选择");
            }
        }
        // A guest source has been requested by its stable model number. Keep checking until the
        // ordinary look's files have arrived; no source ped needs to enter the world.
        if let Some((outfit, part, attempts, model_generation, outfit_generation)) =
            lead.take_due_guest()
        {
            match lead.apply_guest_outfit_with_retries_for(
                outfit,
                part,
                attempts,
                model_generation,
                outfit_generation,
            ) {
                Ok(outcome) => announce_guest_outcome(outfit, outcome),
                Err(reason) => {
                    crate::overlay::cancel_progress();
                    crate::overlay::set_status(format!("未能加载“{}”：{reason}", outfit.label,))
                }
            }
        }
        if let Some(retry) = lead.take_due_native_preset() {
            match lead.apply_native_preset_with_retries(retry.slot, retry.left) {
                Ok(NativePresetOutcome::Applied) => {
                    let label = settings::slot_label(retry.slot);
                    crate::overlay::set_status(format!("已应用 {label}"));
                }
                Ok(NativePresetOutcome::Pending | NativePresetOutcome::Superseded) => {}
                Err(reason) => {
                    crate::overlay::cancel_progress();
                    crate::overlay::set_status(format!(
                        "未能应用 {}：{reason}",
                        settings::slot_label(retry.slot)
                    ));
                }
            }
        }
        if let Some(pending) = lead.take_due_original_clothes_retry() {
            let fresh = pending.generation == lead.model_generation_now()
                && pending.outfit_generation == lead.outfit_generation_now()
                && !lead.naked.load(Relaxed)
                && pending.left > 0;
            let look = fresh.then(|| {
                lead.clothes_merged_from_parts_for(
                    pending.id,
                    pending.filed,
                    pending.pieces.clone(),
                    pending.rebuilt,
                    false,
                    true,
                    pending.generation,
                    pending.outfit_generation,
                )
            });
            let composed_look = look.flatten();
            if let Some(look) = composed_look {
                match lead.dress_pending_commit(
                    look as usize,
                    "the requested original Lucia outfit, after its selected model finished loading",
                ) {
                    DeferredDressOutcome::Applied => {
                        let startup_fallback = lead.startup_default_pending.load(Relaxed);
                        let clothing = clothing_part(&pending.pieces, ClothingPart::Whole);
                        lead.remember_confirmed_game_outfit(pending.filed, &clothing);
                        lead.saved_outfit_fallback_applied();
                        if startup_fallback {
                            crate::overlay::update_progress(82, "正在应用存档中的默认服装");
                            crate::overlay::set_status(
                                "存档中的露西亚原版服装已完整恢复；正在应用已保存的默认服装",
                            );
                        } else {
                            crate::overlay::finish_progress("原版服装已应用");
                            lead.queue_local_reapply_once(
                                look as usize,
                                pending.generation,
                                (u64::from(pending.id) << 32) | u64::from(pending.filed),
                                LOCAL_LOOK_SETTLE_DELAY,
                                LOCAL_LOOK_REAPPLIES,
                            );
                            crate::overlay::set_status("已换上露西亚原版衣服，并保留当前角色模型");
                        }
                    }
                    DeferredDressOutcome::Refused if fresh => {
                        if pending.left > 1 {
                            crate::overlay::update_progress(88, "正在等待游戏确认原版服装");
                            lead.requeue_original_clothes_retry(pending);
                        } else {
                            crate::overlay::cancel_progress();
                            lead.clear_pending_outfit_commit_at(
                                pending.generation,
                                pending.outfit_generation,
                            );
                        }
                    }
                    DeferredDressOutcome::Refused => {
                        lead.clear_pending_outfit_commit_at(
                            pending.generation,
                            pending.outfit_generation,
                        );
                    }
                    DeferredDressOutcome::Superseded => {
                        lead.clear_pending_outfit_commit_at(
                            pending.generation,
                            pending.outfit_generation,
                        );
                    }
                }
            } else if fresh {
                if pending.left > 1 {
                    crate::overlay::update_progress(66, "正在等待原版服装资源");
                    lead.requeue_original_clothes_retry(pending);
                } else {
                    crate::overlay::cancel_progress();
                    lead.clear_pending_outfit_commit_at(
                        pending.generation,
                        pending.outfit_generation,
                    );
                }
            } else {
                lead.clear_pending_outfit_commit_at(pending.generation, pending.outfit_generation);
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
        // Naked preparation waits for the anatomy-owner models, then keeps retrying a refused
        // direct dress call. The old path cleared this counter as soon as `naked` was false and
        // therefore discarded the request before those models could become resident.
        maintain_naked_lower_tag();
        let left = lead.naked_retry.load(Relaxed);
        if left > 0 {
            let remaining = left - 1;
            let mut applied_now = false;
            lead.naked_retry.store(remaining, Relaxed);
            if lead.naked.load(Relaxed) {
                let naked = lead.naked_look.load(Relaxed);
                let native_pending =
                    crate::native_loader::available() && crate::native_loader::retry_pending();
                if naked != 0 && remaining % 5 == 0 && !native_pending {
                    if lead.dress_player(naked, "the naked look, again") {
                        applied_now = true;
                        lead.naked_retry.store(0, Relaxed);
                    } else {
                        lead.submit_native_persistent_retry(
                            naked,
                            4,
                            lead.model_generation_now(),
                            lead.outfit_generation_now(),
                        );
                    }
                }
            } else if remaining % 5 == 0 {
                if let Some(look) = lead.naked_made() {
                    lead.naked.store(true, Relaxed);
                    crate::overlay::update_progress(85, "正在应用完整裸装");
                    say(format_args!(
                        "{} wears: naked anatomy ready; applying",
                        lead.name
                    ));
                    let dressed = lead.dress_player(look as usize, "the naked look");
                    lead.mark_wardrobe_sync_needed();
                    crate::overlay::set_open(false);
                    if dressed {
                        applied_now = true;
                        lead.naked_retry.store(0, Relaxed);
                        crate::overlay::finish_progress("裸装已加载完成");
                        crate::overlay::set_status(
                            "完整裸装已开启；再次点击“裸装”恢复之前的整套衣服",
                        );
                    } else {
                        lead.submit_native_persistent_retry(
                            look as usize,
                            4,
                            lead.model_generation_now(),
                            lead.outfit_generation_now(),
                        );
                        crate::overlay::update_progress(95, "正在等待游戏确认裸装");
                        crate::overlay::set_status("完整裸装已准备好，正在等待游戏应用身体资源");
                    }
                }
            }
            if remaining == 0 && lead.naked_retry.load(Relaxed) == 0 && !applied_now {
                let was_naked = lead.naked.swap(false, Relaxed);
                lead.naked_retry.store(0, Relaxed);
                release_naked_lower_tag();
                if was_naked {
                    say(format_args!(
                        "{} wears: the game refused the completed naked look; naked mode released",
                        lead.name
                    ));
                    crate::overlay::set_status(
                        "游戏未能接受完整裸装；已恢复原状态，请等待模型稳定后再试",
                    );
                } else {
                    say(format_args!(
                        "{} wears: full naked anatomy did not become available; worn look kept",
                        lead.name
                    ));
                    crate::overlay::set_status(
                        "完整裸装资源加载超时；请确认游戏已读完当前模型后再试",
                    );
                }
            }
        }
        // A composed look can be refused while the modal is yielding focus. Keep the made look
        // and ask again shortly; never rebuild it or report a failure on the first refusal.
        let current_generation = lead.model_generation_now();
        let current_outfit_generation = lead.outfit_generation_now();
        let native_retry_handled = lead.service_native_retry(current_verified_lucia_player());
        let applied_look = lead.merge_current.load(Relaxed);
        let due = if native_retry_handled {
            None
        } else {
            lead.merge_redo.lock().ok().and_then(|mut redo| {
                let due = match *redo {
                    Some(retry)
                        if retry.model_generation == current_generation
                            && retry.outfit_generation == current_outfit_generation
                            && std::time::Instant::now() >= retry.due =>
                    {
                        if !pending_look_still_current(retry.look, applied_look)
                            && !lead.has_pending_commit_for(retry.look)
                        {
                            // A newer default/preset/model look was applied successfully after this
                            // retry was queued. Replaying the old look would undo that success and
                            // alternate between the two appearances.
                            *redo = None;
                            lead.clear_pending_outfit_commit_for(
                                retry.look,
                                retry.model_generation,
                                retry.outfit_generation,
                            );
                            None
                        } else {
                            Some(retry)
                        }
                    }
                    Some(retry)
                        if retry.model_generation != current_generation
                            || retry.outfit_generation != current_outfit_generation =>
                    {
                        // A delayed hook from the previous model must never overwrite a newer choice.
                        *redo = None;
                        lead.clear_pending_outfit_commit_at(
                            retry.model_generation,
                            retry.outfit_generation,
                        );
                        None
                    }
                    _ => None,
                };
                if due.is_some() {
                    *redo = None;
                }
                due
            })
        };
        if let Some(retry) = due {
            if !lead.naked.load(Relaxed) && retry.look != 0 {
                let outcome = if !lead.composition_ready() {
                    DeferredDressOutcome::Refused
                } else if retry.commit_expected {
                    lead.dress_pending_commit(
                        retry.look,
                        "the selected composed look, again (its files loaded by now)",
                    )
                } else if lead.dress_player(
                    retry.look,
                    "the selected composed look, again (its files loaded by now)",
                ) {
                    DeferredDressOutcome::Applied
                } else {
                    DeferredDressOutcome::Refused
                };
                match outcome {
                    DeferredDressOutcome::Applied => {
                        crate::overlay::finish_progress("外观已应用");
                        crate::overlay::set_status(format!(
                            "所选服装已应用；{} 的身体和当前玩家发型保持不变",
                            lead.selected_model_name()
                        ));
                    }
                    DeferredDressOutcome::Refused if retry.attempts > 1 => {
                        crate::overlay::update_progress(95, "正在等待游戏确认外观");
                        if let Ok(mut redo) = lead.merge_redo.lock() {
                            *redo = Some(LookRetry {
                                due: std::time::Instant::now() + MERGE_RETRY_DELAY,
                                attempts: retry.attempts - 1,
                                ..retry
                            });
                        }
                    }
                    DeferredDressOutcome::Refused => {
                        crate::overlay::cancel_progress();
                        lead.clear_pending_outfit_commit_for(
                            retry.look,
                            retry.model_generation,
                            retry.outfit_generation,
                        );
                        // Preserve the selected fixed/custom generation. A refused look is retried
                        // without letting the legacy put_on/take path replace the model underneath
                        // it; only a new user choice or a world reset may clear live_model_applied.
                        crate::overlay::set_status(
                            "所选服装暂时被游戏拒绝；请走到开阔区域后按 = 重新选择",
                        );
                    }
                    DeferredDressOutcome::Superseded => {
                        lead.clear_pending_outfit_commit_for(
                            retry.look,
                            retry.model_generation,
                            retry.outfit_generation,
                        );
                    }
                }
            } else {
                lead.clear_pending_outfit_commit_for(
                    retry.look,
                    retry.model_generation,
                    retry.outfit_generation,
                );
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
                lead.mark_wardrobe_sync_needed();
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
                } else if lead.has_preserved_outfit() && lead.live_model_matches_selection() {
                    if lead.apply_preserved_outfit() {
                        lead.clear_wardrobe_retry();
                        if startup {
                            lead.finish_startup_settle();
                            say(format_args!(
                                "{} startup: restored the current original outfit on the rebuilt model",
                                lead.name
                            ));
                        }
                    } else if startup {
                        lead.delay_startup_settle();
                    }
                } else if let Some(slot) = lead_custom_slot(lead.index, settings::custom_model()) {
                    match lead.apply_custom_model_live(slot, None) {
                        Ok(true) => {
                            if lead.has_preserved_outfit() {
                                lead.queue_preserved_outfit_retry();
                            } else {
                                lead.clear_wardrobe_retry();
                                if startup {
                                    lead.finish_startup_settle();
                                    say(format_args!(
                                        "{} startup: rebuilt the saved custom model after it settled; original clothing remains in control",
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
                            if lead.has_preserved_outfit() {
                                lead.queue_preserved_outfit_retry();
                            } else {
                                lead.clear_wardrobe_retry();
                            }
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
                {
                    let id = lead.selected_model_id();
                    if matches!(id, "lucia" | "mandy" | "vicki" | "bailey") {
                        if lead
                            .apply_full_look_live(id, "the selected fixed model", None)
                            .is_err()
                        {
                            if !lead.schedule_live_model_retry(lead.startup_settle_blocking()) {
                                crate::overlay::set_status(
                                    "固定模型资源加载超时；请重新点击模型或重载存档",
                                );
                            }
                        } else {
                            if lead.has_preserved_outfit() {
                                lead.queue_preserved_outfit_retry();
                            } else {
                                lead.clear_wardrobe_retry();
                            }
                        }
                    }
                } else if lead_owns_lucia_outfit_state(lead.index) && settings::wardrobe_preset() {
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
        let live_model_current = lead.live_model_matches_selection();
        let live_model_requested = live_model_current || lead.live_model_targets_selection();
        let now = (
            key,
            settings::look(lead.index),
            settings::restore() || (key == 0 && custom_slot.is_none() && !live_model_requested),
            lead_outfit_preset_state(lead.index),
            custom_slot,
        );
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
        if selected_model_changed && !live_model_requested && !settings::restore() {
            lead.capture_model_switch_outfit();
        }
        if settings::restore() || (selected_model_changed && !live_model_requested) {
            lead.reset_character_runtime();
            lead.clear_model_bound_look_state();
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
                if !live_model_requested {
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
            if lead_owns_lucia_outfit_state(lead.index) && now.3 .0 == 2 {
                // The selected mod wardrobe slot owns the visible outfit.
                lead.apply_wardrobe_preset(now.3 .1 - 1);
            } else if lead.wearing() {
                if let Some(slot) = custom_slot {
                    let target_owned = lead.live_model_targets_selection();
                    if settings_watcher_starts_live_model(live_model_current, target_owned) {
                        lead.begin_live_model_application(photos::SLOTS[slot].0);
                        match lead.apply_custom_model_live(slot, None) {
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
                    }
                } else if legacy_model_path_allowed(live_model_requested) {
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
    crate::native_loader::configure(base, at(DRESS), at(OUTFIT_RECORD_OF));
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
        another_lead_owns_active_local, best_outfit_delta, body_lend_offsets,
        body_record_can_change, body_worn_leaves_to_game, cached_composition_matches, clothing,
        clothing_part, combine_guest_appearance, combine_guest_appearance_for,
        combine_guest_clothing, composition_has_identity, composition_is_complete,
        composition_keeps_requested_hair, composition_preserves_hair_presence, destination_filed,
        filed_from_look_identity, fixed_model_selection_is_already_visible, guest_anatomy,
        guest_beauty, incoming_is_complete_selected_body, is_guest_brows, is_guest_garment,
        is_guest_hair, is_guest_hair_accessory, is_guest_hair_color, is_guest_hair_style,
        is_guest_lashes, is_lucia_body_identity, is_naked_anatomy, is_native_outfit_base_layer,
        is_shop_cosmetic, keeps_mandy_source_beauty, known_complete_model_body,
        known_kind_one_component, lead_custom_slot, lead_for_ped_record, lead_outfit_preset_state,
        lead_owns_active_local, lead_owns_lucia_outfit_state, legacy_model_path_allowed,
        live_model_owner_matches, merge_appearance_patch, merge_inherited_model_order,
        merge_kind_one_layer, merge_lucia_clothes_appearance, merge_outfit_patch_layers,
        merge_signature, missing_guest_coverage, mutable_outfit_snapshot, naked_anatomy_for_base,
        naked_anatomy_is_present, native_look_matches, native_preset_slot_in, nonzero_look,
        normalize_mandy_body, normalize_selected_body, original_outfit_fallback_appearance,
        original_outfit_layers, outfit_delta, outfit_owned_appearance, outfit_patch_is_satisfied,
        panel_action_allowed_during_model_transition, panel_open_owner_allowed,
        patch_retry_owner_matches, pending_look_still_current, pieces_have_complete_selected_model,
        plan_outfit_toggle, player_appearance_baseline, raw_complete_record_decision,
        raw_wardrobe_layers, remaining_attempt_progress, remember_outfit_snapshot,
        remove_patch_sources, required_outerwear_is_present, restore_previous_outfit_appearance,
        restored_player_appearance, row_body_identity, same_clothing_set,
        saved_default_source_request, selected_model_identity_complete, selected_model_key,
        selected_model_needs_clothes_base, split_guest_layers, split_guest_layers_for,
        split_guest_layers_for_character, split_mandy_identity, split_requested_appearance,
        split_requested_appearance_for_character, startup_model_needs_settle,
        startup_outfit_prefetch_applicable, supersedes_pending_transition,
        transient_patch_may_persist_user_state, wardrobe_confirm_matches,
        wardrobe_confirm_matches_with_lead, wardrobe_layers_hold_complete_outfit,
        wardrobe_layers_patch, wardrobe_pieces_are_strict_subset, wardrobe_raw_decision,
        wardrobe_raw_layers_decision, wardrobe_record_is_small_item_change,
        wardrobe_record_may_commit, wardrobe_unconfirmed_preview_waits, ClothingPart, GameOutfitId,
        HeadAccessorySlot, Lead, LiveModelComposition, LookRetry, MergeState,
        MutableOutfitSnapshot, OriginalClothesPending, OutfitDelta, OutfitPatch, OutfitPatchRetry,
        OutfitRuntimeCommit, PendingCommitRelation, PendingComposition, PendingOutfitCommit,
        Pieces, RawWardrobeLayers, ShopOutfitHistory, WardrobeRawDecision, BAILEY_KEY,
        CATALOG_HAIR_STYLES, GUEST_HAIR, GUEST_SOURCE_RETRIES, JASON_KEY, LOCAL_LOOK_REAPPLIES,
        LOCAL_LOOK_SETTLE_DELAY, LUCIA_KEY, MANDY_KEY, MODEL_EYEWEAR, MODEL_FACECOVER,
        MODEL_HEADWEAR, NAKED_ANATOMY_OWNER_MODELS, NAKED_LOWER_ANATOMY, NAKED_PLAIN_VARIANT,
        NAKED_PUBIC_HAIR, NAKED_SKIN_COLOUR, NAKED_UPPER_ANATOMY, NATIVE_OUTFIT_BASE_LAYERS,
        NPC_HAIR_STYLES, SHARED_BODY_SKIN_LAYER, STARTUP_OUTFIT_PREFETCH_MAX_ATTEMPTS,
        STARTUP_OUTFIT_PREFETCH_RETRY_DELAY, VICKI_KEY, WARDROBE_CONFIRM_ECHO_GRACE,
        WARDROBE_CONFIRM_LEAD, WARDROBE_DELAYED_STAGE_CONFIRM_LEAD, WARDROBE_PREVIEW_TTL,
        WARDROBE_REQUEST_SETTLE_DELAY, WARDROBE_SMALL_ITEM_CONFIRM_LEAD,
    };
    use crate::roster;
    use crate::settings;
    use crate::zrox;
    use std::sync::atomic::Ordering::Relaxed;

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
        assert!(body_worn_leaves_to_game(1, 0x1122_3344, own_filed));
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
    fn saved_default_prefetch_uses_the_exact_mandy_source_look() {
        let clothing = vec![
            (0xdfbf_3156, 0x44e2_1c90),
            (0x0f04_1bfd, 0x44e2_1c90),
            (0xa285_e721, 0x44e2_1c90),
        ];
        let mut presets = vec![None; settings::NATIVE_PRESET_SLOTS];
        presets[6] = Some(settings::SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: vec![
                (0xda41_b1ae, 0x44e2_1c90),
                (0xdfbf_3156, 0x44e2_1c90),
                (0x0f04_1bfd, 0x44e2_1c90),
                (0xa285_e721, 0x44e2_1c90),
                (0x5d78_8b10, 0x44e2_1c90),
            ],
        });
        let saved = settings::SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: clothing.clone(),
        };

        assert_eq!(
            native_preset_slot_in(&clothing, &presets),
            Some(6),
            "the saved garments must resolve to their exact native source slot"
        );
        assert_eq!(
            saved_default_source_request(Some(&saved), &presets),
            Some((MANDY_KEY, 6)),
            "startup must pre-request Mandy's source look, not wait for default composition"
        );
    }

    #[test]
    fn saved_default_prefetch_is_skipped_without_a_native_source() {
        let presets = vec![None; settings::NATIVE_PRESET_SLOTS];
        let saved = settings::SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: vec![(0x1111_2222, 0x44e2_1c90)],
        };
        assert_eq!(saved_default_source_request(Some(&saved), &presets), None);
        assert_eq!(saved_default_source_request(None, &presets), None);
    }

    #[test]
    fn outfit_toggle_swaps_model_native_and_player_clothes_bidirectionally() {
        let native = settings::SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: vec![
                (0xdfbf_3156, 0x44e2_1c90),
                (0x0f04_1bfd, 0x44e2_1c90),
                (0xa285_e721, 0x44e2_1c90),
            ],
        };
        let player = settings::SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: vec![(0x0505_c0fb, 0x44e2_1c90), (0x2bef_8f94, 0x44e2_1c90)],
        };

        // First press while wearing player clothes: capture them and show model-native clothes.
        let (showing_model, apply_model) =
            plan_outfit_toggle("mandy", &player, &native, None, None).unwrap();
        assert!(apply_model);
        assert!(showing_model.showing_model);
        assert_eq!(showing_model.player_outfit, player);

        // Second press while wearing model-native clothes: show the captured player clothes.
        let (showing_player, apply_model) =
            plan_outfit_toggle("mandy", &native, &native, Some(&showing_model), None).unwrap();
        assert!(!apply_model);
        assert!(!showing_player.showing_model);
        assert_eq!(showing_player.player_outfit, player);

        // Third press while wearing player clothes: return to model-native clothes.
        let (_, apply_model) =
            plan_outfit_toggle("mandy", &player, &native, Some(&showing_player), None).unwrap();
        assert!(apply_model);

        // If the player changed outfit outside the button, the new visible outfit becomes the
        // player's side and the next press switches to model-native clothes.
        let changed_player = settings::SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: vec![(0x0505_c0fb, 0x44e2_1c90), (0xcd98_5a30, 0x44e2_1c90)],
        };
        let (recaptured, apply_model) = plan_outfit_toggle(
            "mandy",
            &changed_player,
            &native,
            Some(&showing_model),
            None,
        )
        .unwrap();
        assert!(apply_model);
        assert_eq!(recaptured.player_outfit, changed_player);

        // Starting while already in model-native clothes uses the persistent player fallback.
        let (fallback_state, apply_model) =
            plan_outfit_toggle("mandy", &native, &native, None, Some(&player)).unwrap();
        assert!(!apply_model);
        assert_eq!(fallback_state.player_outfit, player);
        assert!(plan_outfit_toggle("mandy", &native, &native, None, None).is_err());
    }

    #[test]
    fn outfit_toggle_never_treats_an_active_panel_preset_as_the_original() {
        let outfit = |item| settings::SavedOutfit {
            filed: 1,
            pieces: vec![(item, 2)],
        };
        let original = outfit(10);
        let native = outfit(20);
        let panel = outfit(30);
        let plan = |visible, original, is_panel| {
            super::plan_panel_outfit_toggle("vicki", visible, &native, original, is_panel)
        };
        let (restore, apply_model) = plan(&panel, Some(&original), true).unwrap();
        assert!(!apply_model);
        assert_eq!(restore.player_outfit, original);
        assert!(plan(&panel, None, true).is_err());
        let (show, apply_model) = plan(&original, None, false).unwrap();
        assert!(apply_model);
        assert_eq!(show.player_outfit, original);
        let (restore, apply_model) = plan(&native, Some(&original), true).unwrap();
        assert!(!apply_model);
        assert_eq!(restore.player_outfit, original);
    }

    #[test]
    fn startup_source_prefetch_is_rate_limited_until_its_retry_deadline() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.reset_startup_outfit_prefetch();
        let now = std::time::Instant::now();
        *lead.startup_outfit_prefetch_next.lock().unwrap() =
            Some(now + STARTUP_OUTFIT_PREFETCH_RETRY_DELAY);

        assert!(!lead.startup_outfit_prefetch_due(
            now + STARTUP_OUTFIT_PREFETCH_RETRY_DELAY - std::time::Duration::from_millis(1)
        ));
        assert!(lead.startup_outfit_prefetch_due(now + STARTUP_OUTFIT_PREFETCH_RETRY_DELAY));
    }

    #[test]
    fn completed_startup_source_prefetch_never_requests_again() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.reset_startup_outfit_prefetch();
        lead.startup_outfit_prefetch_done.store(true, Relaxed);

        assert!(!lead.startup_outfit_prefetch_due(
            std::time::Instant::now() + std::time::Duration::from_secs(60)
        ));
    }

    #[test]
    fn startup_source_prefetch_stops_at_its_attempt_limit() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.reset_startup_outfit_prefetch();
        lead.startup_outfit_prefetch_attempts
            .store(STARTUP_OUTFIT_PREFETCH_MAX_ATTEMPTS, Relaxed);
        *lead.startup_outfit_prefetch_next.lock().unwrap() = Some(std::time::Instant::now());

        assert!(!lead.startup_outfit_prefetch_due(std::time::Instant::now()));
    }

    #[test]
    fn startup_source_prefetch_is_disabled_for_restore_and_fixed_presets() {
        assert!(startup_outfit_prefetch_applicable(0, false, false));
        assert!(!startup_outfit_prefetch_applicable(0, true, false));
        assert!(!startup_outfit_prefetch_applicable(0, false, true));
        assert!(!startup_outfit_prefetch_applicable(1, false, false));
    }

    #[test]
    fn jason_local_record_wins_and_lucia_outfit_state_is_never_applied_to_him() {
        let lucia = Lead::new(0, "Lucia", LUCIA_KEY);
        let jason = Lead::new(1, "Jason", JASON_KEY);
        lucia.record.store(0x1000, Relaxed);
        lucia.other_record.store(0x3000, Relaxed);
        jason.record.store(0x2000, Relaxed);

        let leads = [&lucia, &jason];
        assert_eq!(
            lead_for_ped_record(0x2000, leads).map(|lead| lead.index),
            Some(1)
        );
        assert_eq!(
            lead_for_ped_record(0x1000, leads).map(|lead| lead.index),
            Some(0)
        );
        assert_eq!(
            lead_for_ped_record(0x3000, leads).map(|lead| lead.index),
            Some(0)
        );

        assert!(lead_owns_lucia_outfit_state(0));
        assert!(!lead_owns_lucia_outfit_state(1));
        assert_eq!(lead_outfit_preset_state(1), (0, 0));
        assert!(jason.toggle_clothing_outfit(false).is_err());
        assert!(!jason.apply_wardrobe_preset(0));
        assert!(jason.current_default_outfit().is_err());
        assert!(jason
            .save_current_to_player_slot(settings::USER_PRESET_START)
            .is_err());
    }

    #[test]
    fn jason_is_hard_excluded_from_panel_and_direct_dress_paths() {
        assert!(lead_owns_active_local(Some(0), 0));
        assert!(!lead_owns_active_local(None, 0));
        assert!(!lead_owns_active_local(Some(1), 0));
        assert!(another_lead_owns_active_local(Some(1), 0));
        assert!(!another_lead_owns_active_local(Some(0), 0));
        assert!(!another_lead_owns_active_local(None, 0));
        assert!(super::unsafe_local_owner_transition(
            super::LOCAL_OWNER_UNOBSERVED,
            1
        ));
        assert!(super::unsafe_local_owner_transition(0, 1));
        assert!(!super::unsafe_local_owner_transition(1, 1));
        assert!(!super::unsafe_local_owner_transition(1, 0));
        assert!(!super::unsafe_local_owner_transition(
            0,
            super::LOCAL_OWNER_UNKNOWN
        ));
        assert!(!super::unsafe_local_owner_transition(
            super::LOCAL_OWNER_UNOBSERVED,
            super::LOCAL_OWNER_UNKNOWN
        ));

        let lucia = Lead::new(0, "Lucia", LUCIA_KEY);
        assert!(!lucia.dress_player_raw(0x1_0000, "a test look without ownership"));
        let jason = Lead::new(1, "Jason", JASON_KEY);
        assert!(!jason.dress_player_raw(0x1_0000, "a test look"));
    }

    #[test]
    fn panel_opens_during_a_verified_lucia_model_transaction_only() {
        assert!(panel_open_owner_allowed(Some(0), Some(0), false));
        assert!(panel_open_owner_allowed(Some(0), Some(1), false));
        assert!(panel_open_owner_allowed(None, Some(0), true));

        assert!(!panel_open_owner_allowed(Some(1), Some(0), true));
        assert!(!panel_open_owner_allowed(None, Some(0), false));
        assert!(!panel_open_owner_allowed(None, Some(1), true));
        assert!(!panel_open_owner_allowed(None, None, true));
    }

    #[test]
    fn cancelling_the_startup_handoff_stops_source_prefetch() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.reset_startup_outfit_prefetch();
        lead.startup_default_pending.store(true, Relaxed);
        *lead.startup_outfit_prefetch_next.lock().unwrap() = Some(std::time::Instant::now());

        lead.clear_startup_default_pending();

        assert!(!lead.startup_default_pending.load(Relaxed));
        assert!(lead.startup_outfit_prefetch_done.load(Relaxed));
        assert!(lead.startup_outfit_prefetch_next.lock().unwrap().is_none());
    }

    #[test]
    fn beginning_the_default_commit_stops_source_prefetch() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.reset_startup_outfit_prefetch();
        lead.startup_default_pending.store(true, Relaxed);

        lead.begin_default_outfit_commit();

        assert!(!lead.startup_default_pending.load(Relaxed));
        assert!(lead.startup_outfit_prefetch_done.load(Relaxed));
        assert!(lead.startup_outfit_prefetch_next.lock().unwrap().is_none());
    }

    #[test]
    fn a_new_session_rearms_the_startup_source_prefetch_once() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.reset_startup_outfit_prefetch();
        lead.startup_outfit_prefetch_done.store(true, Relaxed);
        *lead.startup_outfit_prefetch_next.lock().unwrap() = Some(std::time::Instant::now());

        lead.reset_startup_outfit_prefetch();

        assert!(!lead.startup_outfit_prefetch_done.load(Relaxed));
        assert!(lead.startup_outfit_prefetch_next.lock().unwrap().is_none());
        assert_eq!(lead.startup_outfit_prefetch_attempts.load(Relaxed), 0);
        assert!(lead.startup_outfit_prefetch_due(std::time::Instant::now()));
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
    fn model_transition_accepts_latest_model_selection_but_not_outfit_apply() {
        use crate::overlay::PanelAction as A;
        for action in [
            A::Close,
            A::SelectMandy,
            A::SelectLucia,
            A::SelectVicki,
            A::SelectBailey,
            A::SelectPhoto(2),
        ] {
            assert!(panel_action_allowed_during_model_transition(action));
        }
        for action in [A::Apply, A::ApplyPlayerOutfit, A::Naked, A::ToggleOutfit] {
            assert!(!panel_action_allowed_during_model_transition(action));
        }
    }

    #[test]
    fn accepted_outfit_commit_updates_the_selected_models_cached_appearance() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let selected_id = lead.selected_model_id().to_string();
        let old_hair = (0x4ede_6da6, 0x44e2_1c90);
        let new_hair = (0x4f8b_73eb, 0x44e2_1c90);
        lead.live_models.lock().unwrap().push(LiveModelComposition {
            id: selected_id.clone(),
            look: 0x20_0000,
            model_look: 0x21_0000,
            model_number: 1,
            model_outfit: 0,
            model_archive_filed: 1,
            outfit_filed: 1,
            pieces: vec![old_hair],
            base: Vec::new(),
            model_baseline: vec![old_hair],
            appearance: vec![old_hair],
        });
        let commit = OutfitRuntimeCommit {
            look: 0x22_0000,
            merge_appearance: Some(vec![new_hair]),
            ..OutfitRuntimeCommit::default()
        };
        assert!(lead.commit_outfit_runtime(&commit));
        let live = lead.live_models.lock().unwrap();
        let cached = live.iter().find(|entry| entry.id == selected_id).unwrap();
        assert_eq!(cached.appearance, vec![new_hair]);
    }

    #[test]
    fn released_composer_address_is_removed_from_every_pending_owner() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let released = 0x41_0000usize;
        let kept = 0x42_0000usize;
        lead.merge_current.store(released, Relaxed);
        lead.wardrobe_look.store(released, Relaxed);
        lead.wardrobe_look_slot.store(3, Relaxed);
        lead.naked_look.store(released, Relaxed);
        *lead.explicit_native_look.lock().unwrap() = Some((
            released,
            std::time::Instant::now(),
            lead.model_generation_now(),
        ));
        *lead.pending_compositions.lock().unwrap() = vec![
            PendingComposition {
                signature: 1,
                look: released,
                since: std::time::Instant::now(),
            },
            PendingComposition {
                signature: 2,
                look: kept,
                since: std::time::Instant::now(),
            },
        ];
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: OutfitRuntimeCommit::new(released),
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: None,
        });
        *lead.merge_redo.lock().unwrap() = Some(LookRetry {
            look: released,
            due: std::time::Instant::now(),
            attempts: 8,
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            commit_expected: true,
        });
        lead.merge_by_pieces.lock().unwrap().push((7, released));
        lead.merge_by_pieces.lock().unwrap().push((8, kept));
        *lead.local_reapply_mark.lock().unwrap() = Some((released, lead.model_generation_now(), 9));

        lead.invalidate_released_composition_ptr(released);

        assert_eq!(lead.merge_current.load(Relaxed), 0);
        assert_eq!(lead.wardrobe_look.load(Relaxed), 0);
        assert_eq!(lead.naked_look.load(Relaxed), 0);
        assert!(lead.explicit_native_look.lock().unwrap().is_none());
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());
        assert!(lead.merge_redo.lock().unwrap().is_none());
        assert!(lead.local_reapply_mark.lock().unwrap().is_none());
        assert_eq!(
            lead.pending_compositions
                .lock()
                .unwrap()
                .iter()
                .map(|entry| entry.look)
                .collect::<Vec<_>>(),
            vec![kept]
        );
        assert_eq!(
            lead.merge_by_pieces
                .lock()
                .unwrap()
                .iter()
                .map(|(_, look)| *look)
                .collect::<Vec<_>>(),
            vec![kept]
        );
    }

    #[test]
    fn startup_settle_waits_for_models_but_never_for_a_persisted_default_outfit() {
        let selected = 0x9546_0bfd_b390_7738;
        assert!(startup_model_needs_settle(0, selected, false, true, false));
        assert!(startup_model_needs_settle(0, 0, false, false, true));
        assert!(!startup_model_needs_settle(0, selected, true, false, false));
        assert!(!startup_model_needs_settle(1, selected, false, true, false));
    }

    #[test]
    fn a_model_switch_outfit_is_session_only_and_explicit_clothing_clears_it() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let captured = settings::SavedOutfit {
            filed: 0xdf0a_8938,
            pieces: vec![(0xdfbf_3156, 0x44e2_1c90)],
        };
        *lead.model_switch_outfit.lock().unwrap() = Some(captured.clone());
        assert!(lead.has_preserved_outfit());

        lead.begin_explicit_outfit_action();
        assert!(!lead.has_preserved_outfit());

        *lead.model_switch_outfit.lock().unwrap() = Some(captured);
        lead.reset_session_runtime();
        assert!(
            !lead.has_preserved_outfit(),
            "a captured outfit must never leak into another world session"
        );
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
    fn game_outfit_identity_matches_the_exact_first_three_look_words() {
        let id = GameOutfitId {
            words: [0x1122_3344, 0x5566_7788, 0x99aa_bbcc, 0x0000_0000],
        };
        let mut look = [0u8; 16];
        look[0..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        look[4..8].copy_from_slice(&0x5566_7788u32.to_le_bytes());
        look[8..12].copy_from_slice(&0x99aa_bbccu32.to_le_bytes());
        assert!(id.matches_look(&look));
        look[11] ^= 0x80;
        assert!(!id.matches_look(&look));
    }

    #[test]
    fn pending_composition_retry_preserves_its_original_deadline() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let held = Box::new([0u8; 16]);
        let look = held.as_ptr() as usize;
        lead.merge_states.lock().unwrap().push(MergeState {
            state: 1,
            look: held,
            wardrobe_speculative: false,
        });
        let since = std::time::Instant::now()
            .checked_sub(std::time::Duration::from_millis(600))
            .unwrap_or_else(std::time::Instant::now);
        assert!(lead.restore_pending_composition(PendingComposition {
            signature: 0x1234,
            look,
            since,
        }));
        let restored = lead.take_pending_composition(0x1234).unwrap();
        assert_eq!(restored.look, look);
        assert_eq!(restored.since, since);
    }

    #[test]
    fn naked_anatomy_matches_every_fixed_and_recorded_model_body() {
        assert_eq!(NAKED_UPPER_ANATOMY.len(), 5);
        assert!(NAKED_UPPER_ANATOMY.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(NAKED_LOWER_ANATOMY.len(), 29);
        assert!(NAKED_LOWER_ANATOMY.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(NAKED_ANATOMY_OWNER_MODELS.len(), 8);

        let cases = [
            (
                "mandy",
                vec![(0x806b_7d17, 1), (0x2d33_8191, 1)],
                0x768f_20fb,
                0x2dd2_4e78,
            ),
            (
                "vicki",
                vec![(0x0e90_6361, 1), (0x322b_75c7, 1)],
                0xc4f3_abea,
                0x0d0f_4c0d,
            ),
            (
                "bailey",
                vec![(0x098b_b855, 1), (0xcd13_a1a6, 1)],
                0x768f_20fb,
                0x2dd2_4e78,
            ),
            (
                "lucia",
                vec![(0x492e_ee75, 1), (0x07d2_7af3, 1)],
                0xc132_81a0,
                0xd292_a2e0,
            ),
            (
                "recorded-custom",
                vec![(0xd80b_4e87, 1), (0x0855_75a3, 1)],
                0x1e03_60b1,
                0x2dd2_4e78,
            ),
        ];
        for (model, base, upper, lower) in cases {
            let anatomy = naked_anatomy_for_base(&base);
            assert_eq!(
                anatomy,
                vec![
                    (NAKED_SKIN_COLOUR, NAKED_PLAIN_VARIANT),
                    (upper, NAKED_PLAIN_VARIANT),
                    (lower, NAKED_PLAIN_VARIANT),
                    (NAKED_PUBIC_HAIR, NAKED_PLAIN_VARIANT),
                ],
                "{model} anatomy"
            );
            assert!(naked_anatomy_is_present(&anatomy, &anatomy));
            assert!(anatomy.iter().all(|piece| is_naked_anatomy(piece.0)));
            assert!(!is_naked_anatomy(0x0000_0000));
        }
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
    fn catalogue_salon_hairstyle_replaces_old_hair_without_touching_cosmetics() {
        // The 2026-12-25 02:08 recording selected Wavy High Ponytail & Braids. Its hash is in
        // the game's shop catalogue but absent from the guest-outfit and Z-ROX exports. It was
        // therefore appended as a clothing layer, growing the look from 45 to 46 pieces while
        // the previous hairstyle stayed on screen.
        let wavy_high_ponytail_and_braids = (0x0532_d9d4, 0x44e2_1c90);
        let old_hair = (0x140a_2f46, 0x44e2_1c90);
        let hair_colour = (0x0006_5737, 1);
        let makeup = (0x5821_a41a, 1);

        assert_eq!(CATALOG_HAIR_STYLES.len(), 232);
        assert!(CATALOG_HAIR_STYLES.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(is_guest_hair_style(wavy_high_ponytail_and_braids.0));
        assert!(is_shop_cosmetic(wavy_high_ponytail_and_braids.0));

        let mut appearance = vec![old_hair, hair_colour, makeup];
        assert!(merge_appearance_patch(
            &mut appearance,
            &[wavy_high_ponytail_and_braids],
            &[]
        ));
        assert!(!appearance.contains(&old_hair));
        assert!(appearance.contains(&wavy_high_ponytail_and_braids));
        assert!(appearance.contains(&hair_colour));
        assert!(appearance.contains(&makeup));
    }

    #[test]
    fn every_model_family_replaces_recognised_native_hair_with_a_salon_cut() {
        assert_eq!(NPC_HAIR_STYLES.len(), 183);
        assert!(NPC_HAIR_STYLES.windows(2).all(|pair| pair[0] < pair[1]));

        let native_hair = [
            ("lucia", 0x02b8_4ee7),           // Lucia
            ("mandy", 0x87d0_59e0),           // Mandy
            ("vicki", 0x49ac_91c5),           // Vicki
            ("bailey", 0x9b19_2bf8),          // Bailey
            ("recorded-custom", 0x0387_2713), // NPC-only hair absent from the shop catalogue
        ];
        let salon_cut = (0x0532_d9d4, 0x44e2_1c90);
        let colour = (0x0006_5737, 0x44e2_1c90);
        let makeup = (0x5821_a41a, 0x44e2_1c90);
        let accessory = (0xbcb9_eef9, 0x44e2_1c90);

        for (model, old_hair) in native_hair {
            assert!(
                is_guest_hair_style(old_hair),
                "{model} native hair {old_hair:#010x} must be classified as hair"
            );
            assert!(
                is_shop_cosmetic(old_hair),
                "{model} native hair classification"
            );

            let old_hair = (old_hair, 0x44e2_1c90);
            let mut appearance = vec![old_hair, colour, makeup, accessory];
            assert!(
                merge_appearance_patch(&mut appearance, &[salon_cut], &[]),
                "{model} salon replacement must be accepted"
            );
            assert!(!appearance.contains(&old_hair), "{model} kept old hair");
            assert!(
                appearance.contains(&salon_cut),
                "{model} missing salon hair"
            );
            assert!(appearance.contains(&colour), "{model} lost hair colour");
            assert!(appearance.contains(&makeup), "{model} lost make-up");
            assert!(appearance.contains(&accessory), "{model} lost accessory");
        }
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
    fn mandy_clothing_presets_keep_the_players_selected_gold_hair() {
        let current = [
            (0x49ac_91c5, 6), // player-selected Mandy gold hair
            (0x5821_a41a, 9), // player-selected make-up
            (0xbcb9_eef9, 4), // independent necklace
        ];
        let native_outfit = [
            (0x4f8b_73eb, 12), // the source outfit's black hair
            (0x4ede_6da6, 13), // source make-up
        ];
        assert_eq!(
            combine_guest_appearance_for(&current, &native_outfit, ClothingPart::Whole, false),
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
    fn recorded_barber_styles_replace_hair_without_becoming_garments() {
        let w = 0x44e2_1c90;
        let garment = (0x0505_c0fb, w);
        let accessory = (0xbcb9_eef9, w);
        let body = [(0xda41_b1ae, w), (0x9342_c964, w), (0xadb2_06b7, w)];
        let styles: &[&[(u32, u32)]] = &[
            &[(0x75e3_010b, w)],
            &[(0x79c7_07cf, w)],
            &[(0x140a_2f46, w), (0x391c_3f74, w)],
            &[(0x5ae9_0019, w)],
        ];
        for (selected, old_hair) in [("mandy", 0x4f8b_73eb), ("vicki", 0x49ac_91c5)] {
            let old_hair = (old_hair, w);
            let previous = [garment, accessory, old_hair];
            for &style in styles {
                let mut incoming = vec![garment, accessory];
                incoming.extend_from_slice(style);
                let requested = split_requested_appearance_for_character(&incoming, selected);
                assert!(style.iter().all(|p| requested.contains(p)));
                assert!(style.iter().all(|p| known_kind_one_component(p.0)));
                let clothing = original_outfit_layers(&incoming, &[], &requested);
                assert_eq!(clothing, vec![garment]);
                let appearance = merge_lucia_clothes_appearance(&[old_hair, accessory], &requested);
                let composed = merge_inherited_model_order(&[], &body, &appearance, &clothing);
                assert!(body.iter().all(|p| composed.contains(p)));
                assert!(composed.contains(&garment) && composed.contains(&accessory));
                assert!(style.iter().all(|p| composed.contains(p)));
                assert!(!composed.contains(&old_hair));

                let Some(WardrobeRawDecision::Patch(patch)) =
                    raw_complete_record_decision(&previous, &incoming, selected, &[])
                else {
                    panic!("a barber choice should be an appearance-only patch");
                };
                assert!(patch.added.is_empty() && patch.removed.is_empty());
                assert_eq!(patch.appearance_added, style);
                assert_eq!(patch.appearance_removed, vec![old_hair]);
            }
        }
    }

    #[test]
    fn recorded_barber_style_rejects_a_partial_or_stale_composition() {
        let w = 0x44e2_1c90;
        let first = (0x140a_2f46, w);
        let second = (0x391c_3f74, w);
        let model_hair = (0x49ac_91c5, w);
        let body = (0x2638_f118, w);
        let clothes = (0x0505_c0fb, w);
        let requested = [first, second];
        for incomplete in [
            vec![body, clothes],
            vec![body, clothes, model_hair],
            vec![body, clothes, first],
            vec![body, clothes, second],
            vec![body, clothes, first, (second.0, 1)],
        ] {
            assert!(!composition_keeps_requested_hair(&incomplete, &requested));
        }
        assert!(composition_keeps_requested_hair(
            &[body, clothes, first, second],
            &requested
        ));
        // A look that did not request hair must still allow headwear or a naturally bald model.
        assert!(composition_keeps_requested_hair(&[body, clothes], &[]));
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
    fn every_fixed_model_and_all_custom_slots_share_the_original_outfit_path() {
        let mut selectable = vec!["lucia", "mandy", "vicki", "bailey"];
        selectable.extend(crate::photos::SLOTS.iter().map(|row| row.0));
        assert_eq!(selectable.len(), 34);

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
    fn lucia_native_identity_is_valid_without_mandy_body_drawables() {
        let w = 0x44e2_1c90;
        // Captured from protagonist-swap.log, 2026-12-18 14:01:58. This is Lucia's own 30-layer
        // native look returned by the live model switch. It is complete even though it does not
        // contain Mandy's 806b7d17/2d338191 body drawables.
        let native_lucia = [
            (0x6539_db49, w),
            (0x18cd_978d, w),
            (0x4f4a_1246, w),
            (0xc370_5dc9, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0x9b09_8d4e, w),
            (0x144e_6ee3, w),
            (0x9a20_772d, w),
            (0x343c_3d48, w),
            (0x07d2_7af3, w),
            (0x492e_ee75, w),
            (0x4940_0ca6, w),
            (0x5ba5_864b, w),
            (0xc4a5_0ff5, w),
        ];
        assert!(selected_model_identity_complete(&native_lucia, "lucia"));

        let clothes_and_teeth_only = [
            (SHARED_BODY_SKIN_LAYER, w),
            (0x9a20_772d, w),
            (0x9b09_8d4e, w),
            (0x4f8b_73eb, w),
            (0xb274_ea8b, w),
        ];
        assert!(!selected_model_identity_complete(
            &clothes_and_teeth_only,
            "lucia"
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
            "mandy",
            false
        ));
        assert!(!incoming_is_complete_selected_body(
            &complete,
            &selected_body,
            "mandy",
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
            "mandy",
            false
        ));

        // Never pass through a mixed record that still carries a Lucia body layer.
        let mut mixed = complete.clone();
        mixed.push((super::LUCIA_BODY[0], w));
        assert!(!incoming_is_complete_selected_body(
            &mixed,
            &selected_body,
            "mandy",
            false
        ));

        // When the player explicitly selects original Lucia, her complete native record is already
        // the exact model the game asked to dress. It must keep its original look instead of being
        // unnecessarily re-filed through the composer. The same body remains invalid on Mandy.
        let lucia_body = vec![
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (0x9a20_772d, w),
            (0x9b09_8d4e, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        assert!(incoming_is_complete_selected_body(
            &lucia_body,
            &lucia_body,
            "lucia",
            false
        ));
        assert!(!incoming_is_complete_selected_body(
            &lucia_body,
            &lucia_body,
            "mandy",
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
    fn original_outfit_rejects_a_bald_composition_and_restores_retained_hair() {
        let selected_hair = (0x1cb2_a969, 0x44e2_1c90);
        let lucia_hair = (0x4f8b_73eb, 0x44e2_1c90);
        let retained_makeup = (0x5821_a41a, 0x44e2_1c90);
        let requested_makeup = (0x4ede_6da6, 0x44e2_1c90);
        let body = (0x2638_f118, 0x44e2_1c90);
        let garment = (0x0505_c0fb, 0x44e2_1c90);

        // Simulate a previous failed original-outfit pass that had already installed Lucia's hair.
        let retained = vec![lucia_hair, retained_makeup];
        let model_baseline = vec![selected_hair, retained_makeup];
        let requested = vec![lucia_hair, requested_makeup];
        let preferred = merge_lucia_clothes_appearance(&retained, &requested);
        let bald_but_body_complete = vec![body, requested_makeup, garment];
        assert!(composition_is_complete(
            &bald_but_body_complete,
            &[body],
            &[garment]
        ));
        assert!(!composition_keeps_requested_hair(
            &bald_but_body_complete,
            &preferred
        ));
        assert!(!composition_preserves_hair_presence(
            &bald_but_body_complete,
            &requested
        ));

        let with_source_hair = vec![body, lucia_hair, requested_makeup, garment];
        assert!(composition_keeps_requested_hair(
            &with_source_hair,
            &preferred
        ));

        let fallback = original_outfit_fallback_appearance(&retained, &model_baseline, &requested);
        assert!(fallback.contains(&selected_hair));
        assert!(fallback.contains(&requested_makeup));
        assert!(!fallback.contains(&lucia_hair));
        assert_eq!(fallback, vec![selected_hair, requested_makeup]);

        // A player-chosen replacement hairstyle still satisfies cached-model hair presence.
        assert!(composition_preserves_hair_presence(
            &with_source_hair,
            &fallback
        ));
    }

    #[test]
    fn guest_hair_must_keep_the_exact_component_and_state_pair() {
        let component = 0x1cb2_a969;
        let active = 0x44e2_1c90;
        let disabled = 1;
        let requested = [(component, active)];
        assert!(super::composition_keeps_requested_hair(
            &[(component, active)],
            &requested
        ));
        assert!(
            !super::composition_keeps_requested_hair(&[(component, disabled)], &requested),
            "a disabled/empty state with the same component hash is still a bald look"
        );
        assert!(!super::composition_preserves_hair_presence(
            &[(component, disabled)],
            &requested
        ));
        assert!(super::composition_preserves_hair_presence(
            &[(0x49ac_91c5, active)],
            &requested
        ));
        assert!(!super::composition_keeps_requested_hair(&[], &requested));
    }

    #[test]
    fn hairless_clothing_record_recovers_the_selected_models_native_hair() {
        let native_hair = (0x49ac_91c5, 0x44e2_1c90);
        let native = [native_hair];
        let mut clothing_only = vec![(0x2638_f118, 0x44e2_1c90)];
        super::restore_missing_native_hair(&mut clothing_only, &native);
        assert!(clothing_only.contains(&native_hair));

        // A real player hairstyle is never replaced by the model's original hair.
        let chosen_hair = (0x1cb2_a969, 0x44e2_1c90);
        let mut chosen = vec![chosen_hair];
        super::restore_missing_native_hair(&mut chosen, &native);
        assert!(chosen.contains(&chosen_hair));
        assert!(!chosen.contains(&native_hair));

        // A genuinely bald source and an intentionally hairless current state stay hairless.
        let mut hairless = Vec::new();
        super::restore_missing_native_hair(&mut hairless, &[]);
        assert!(hairless.is_empty());
    }

    #[test]
    fn original_outfit_fallback_prefers_model_hair_but_does_not_discard_retained_hair() {
        let retained_hair = (0x1cb2_a969, 0x44e2_1c90);
        let model_hair = (0x49ac_91c5, 0x44e2_1c90);
        let requested_hair = (0x4f8b_73eb, 0x44e2_1c90);
        let makeup = (0x4ede_6da6, 0x44e2_1c90);

        let with_model_hair = super::original_outfit_fallback_appearance(
            &[retained_hair],
            &[model_hair],
            &[requested_hair, makeup],
        );
        assert!(with_model_hair.contains(&model_hair));
        assert!(!with_model_hair.contains(&retained_hair));
        assert!(!with_model_hair.contains(&requested_hair));

        let with_retained_hair = super::original_outfit_fallback_appearance(
            &[retained_hair],
            &[],
            &[requested_hair, makeup],
        );
        assert!(with_retained_hair.contains(&retained_hair));
        assert!(!with_retained_hair.contains(&requested_hair));
    }

    #[test]
    fn old_save_look_missing_selected_model_hair_cannot_pass_through() {
        let lead = Lead::new(0, "test", 0x1234);
        let selected_hair = (0x1cb2_a969, 0x44e2_1c90);
        let body = (0x2638_f118, 0x44e2_1c90);
        let garment = (0x0505_c0fb, 0x44e2_1c90);
        *lead.model_appearance.lock().unwrap() = vec![selected_hair];

        assert!(
            !lead.selected_model_hair_preserved(&[body, garment]),
            "a stale save look with a complete body but no hair must be recombined"
        );
        assert!(lead.selected_model_hair_preserved(&[body, garment, selected_hair]));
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
        *lead.merge_redo.lock().unwrap() = Some(LookRetry {
            look,
            due: std::time::Instant::now(),
            attempts: 4,
            model_generation: generation,
            outfit_generation: lead.outfit_generation_now(),
            commit_expected: false,
        });

        lead.reset_character_runtime();
        assert_ne!(lead.model_generation_now(), generation);
        assert!(!lead.merge_made_in_current_generation(look));
        assert!(lead.merge_redo.lock().unwrap().is_none());
        assert!(!lead
            .applying_look
            .load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn refused_outfit_commit_keeps_the_visible_baseline_until_the_retry_is_accepted() {
        let lead = Lead::new(0, "test", 0x1234);
        let old_look = 0x31_0000;
        let new_look = 0x32_0000;
        lead.merge_current.store(old_look, Relaxed);
        *lead.wearing_pieces.lock().unwrap() = vec![(0x1000, 1)];
        *lead.merge_base.lock().unwrap() = vec![(0x2000, 1)];
        *lead.merge_appearance.lock().unwrap() = vec![(0x3000, 1)];

        let commit = OutfitRuntimeCommit {
            wearing_pieces: Some(vec![(0x4000, 2)]),
            model_order: Some(vec![(0x4000, 2)]),
            merge_base: Some(vec![(0x5000, 2)]),
            merge_appearance: Some(vec![(0x6000, 2)]),
            wardrobe_cache: Some((new_look, 3)),
            mark_wardrobe_sync: true,
            ..OutfitRuntimeCommit::new(new_look)
        };
        lead.queue_look_retry(new_look, std::time::Duration::ZERO, 4, Some(commit));
        assert!(lead
            .merge_redo
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|retry| retry.commit_expected));

        assert_eq!(lead.merge_current.load(Relaxed), old_look);
        assert_eq!(*lead.wearing_pieces.lock().unwrap(), vec![(0x1000, 1)]);
        assert_eq!(*lead.merge_base.lock().unwrap(), vec![(0x2000, 1)]);
        assert_eq!(*lead.merge_appearance.lock().unwrap(), vec![(0x3000, 1)]);
        assert!(lead.has_pending_commit_for(new_look));

        assert!(lead.install_pending_outfit_commit(new_look));
        assert_eq!(lead.merge_current.load(Relaxed), new_look);
        assert_eq!(*lead.wearing_pieces.lock().unwrap(), vec![(0x4000, 2)]);
        assert_eq!(*lead.merge_base.lock().unwrap(), vec![(0x5000, 2)]);
        assert_eq!(*lead.merge_appearance.lock().unwrap(), vec![(0x6000, 2)]);
        assert_eq!(lead.wardrobe_look.load(Relaxed), new_look);
        assert_eq!(lead.wardrobe_look_slot.load(Relaxed), 3);
        assert!(!lead.has_pending_commit_for(new_look));
    }

    #[test]
    fn an_accepted_direct_look_discards_a_different_deferred_transaction() {
        let lead = Lead::new(0, "test", 0x1234);
        let deferred = 0x33_0000;
        let accepted = 0x34_0000;
        lead.queue_look_retry(
            deferred,
            std::time::Duration::ZERO,
            4,
            Some(OutfitRuntimeCommit {
                merge_base: Some(vec![(0x3333, 1)]),
                ..OutfitRuntimeCommit::new(deferred)
            }),
        );
        assert!(lead.has_pending_commit_for(deferred));

        lead.commit_outfit_runtime(&OutfitRuntimeCommit {
            merge_base: Some(vec![(0x3434, 1)]),
            ..OutfitRuntimeCommit::new(accepted)
        });

        assert_eq!(lead.merge_current.load(Relaxed), accepted);
        assert_eq!(*lead.merge_base.lock().unwrap(), vec![(0x3434, 1)]);
        assert!(!lead.has_pending_commit_for(deferred));
        assert!(lead.merge_redo.lock().unwrap().is_none());
    }

    #[test]
    fn queueing_a_commitless_retry_also_discards_the_previous_transaction() {
        let lead = Lead::new(0, "test", 0x1234);
        let older = 0x37_0000;
        let newer = 0x38_0000;
        lead.queue_look_retry(
            older,
            std::time::Duration::ZERO,
            4,
            Some(OutfitRuntimeCommit {
                merge_base: Some(vec![(0x3737, 1)]),
                ..OutfitRuntimeCommit::new(older)
            }),
        );
        assert!(lead.has_pending_commit_for(older));

        lead.queue_look_retry(newer, std::time::Duration::ZERO, 4, None);

        assert!(!lead.has_pending_commit_for(older));
        assert!(!lead.has_pending_commit_for(newer));
        assert!(lead
            .merge_redo
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|retry| {
                retry.look == newer
                    && retry.model_generation == lead.model_generation_now()
                    && !retry.commit_expected
            }));
    }

    #[test]
    fn a_newer_outfit_generation_rejects_an_old_deferred_commit() {
        let lead = Lead::new(0, "test", 0x1234);
        let old_look = 0x41_0000;
        let stale_look = 0x42_0000;
        lead.merge_current.store(old_look, Relaxed);
        lead.queue_look_retry(
            stale_look,
            std::time::Duration::ZERO,
            8,
            Some(OutfitRuntimeCommit {
                merge_base: Some(vec![(0x7777, 1)]),
                ..OutfitRuntimeCommit::new(stale_look)
            }),
        );
        lead.advance_outfit_generation();

        assert!(!lead.has_pending_look_retry());
        assert!(!lead.install_pending_outfit_commit(stale_look));
        assert_eq!(lead.merge_current.load(Relaxed), old_look);
        assert!(lead.merge_base.lock().unwrap().is_empty());
    }

    #[test]
    fn runtime_commits_are_bound_to_the_generation_that_created_them() {
        let lead = Lead::new(0, "test", 0x1234);
        let old_look = 0x43_0000;
        let new_look = 0x44_0000;
        let old_commit = OutfitRuntimeCommit {
            wearing_pieces: Some(vec![(0x4300, 1)]),
            merge_base: Some(vec![(0x4310, 1)]),
            ..lead.runtime_commit(old_look)
        };
        lead.advance_outfit_generation();
        let new_commit = OutfitRuntimeCommit {
            wearing_pieces: Some(vec![(0x4400, 1)]),
            merge_base: Some(vec![(0x4410, 1)]),
            ..lead.runtime_commit(new_look)
        };

        assert!(!lead.commit_outfit_runtime(&old_commit));
        assert_eq!(lead.merge_current.load(Relaxed), 0);
        assert!(lead.wearing_pieces.lock().unwrap().is_empty());
        assert!(lead.merge_base.lock().unwrap().is_empty());

        assert!(lead.commit_outfit_runtime(&new_commit));
        assert_eq!(lead.merge_current.load(Relaxed), new_look);
        assert_eq!(*lead.wearing_pieces.lock().unwrap(), vec![(0x4400, 1)]);
        assert_eq!(*lead.merge_base.lock().unwrap(), vec![(0x4410, 1)]);
    }

    #[test]
    fn a_retry_with_a_stale_runtime_commit_is_never_queued_or_installed() {
        let lead = Lead::new(0, "test", 0x1234);
        let stale_look = 0x47_0000;
        let stale_commit = OutfitRuntimeCommit {
            wearing_pieces: Some(vec![(0x4700, 1)]),
            ..lead.runtime_commit(stale_look)
        };
        lead.advance_outfit_generation();

        lead.queue_look_retry(
            stale_look,
            std::time::Duration::ZERO,
            4,
            Some(stale_commit.clone()),
        );
        assert!(lead.merge_redo.lock().unwrap().is_none());
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());

        // Even a malformed/older writer that stamps a current wrapper around a stale commit must
        // not make installation report success.
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: stale_commit,
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: None,
        });
        assert!(!lead.install_pending_outfit_commit(stale_look));
        assert_eq!(lead.merge_current.load(Relaxed), 0);
        assert!(lead.wearing_pieces.lock().unwrap().is_empty());
    }

    #[test]
    fn a_deferred_look_only_owns_the_runtime_when_it_matches_that_commit() {
        let lead = Lead::new(0, "test", 0x1234);
        let committed = 0x45_0000;
        let stale = 0x46_0000;
        assert_eq!(
            lead.pending_commit_relation(committed),
            PendingCommitRelation::None
        );

        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: lead.runtime_commit(committed),
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: None,
        });

        assert_eq!(
            lead.pending_commit_relation(committed),
            PendingCommitRelation::Matching
        );
        assert_eq!(
            lead.pending_commit_relation(stale),
            PendingCommitRelation::Different
        );
    }

    #[test]
    fn a_superseded_pending_commit_cannot_block_a_direct_outfit_echo() {
        let lead = Lead::new(0, "test", 0x1234);
        let old_look = 0x49_0000;
        let accepted = 0x4a_0000;
        let old_sequence = lead.next_patch_request_sequence();
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: OutfitRuntimeCommit {
                merge_base: Some(vec![(0x4900, 1)]),
                ..lead.runtime_commit(old_look)
            },
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: Some(old_sequence),
        });
        lead.next_patch_request_sequence();

        assert_eq!(
            lead.pending_commit_relation(accepted),
            PendingCommitRelation::None
        );
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());

        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: lead.runtime_commit(old_look),
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: None,
        });
        lead.advance_outfit_generation();

        assert_eq!(
            lead.pending_commit_relation(accepted),
            PendingCommitRelation::None
        );
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());
    }

    #[test]
    fn a_fixed_preset_release_adopts_the_new_patch_ownership_token() {
        let lead = Lead::new(0, "test", 0x1234);
        let old_sequence = lead.next_patch_request_sequence();
        let mut retry = OutfitPatchRetry {
            patch: OutfitPatch {
                added: vec![(0x4b00, 1)],
                removed: Vec::new(),
                replace_tail: 0,
                tail_added: Vec::new(),
                force_clothing_added: false,
                preserve_visible_appearance: true,
                appearance_added: Vec::new(),
                appearance_removed: Vec::new(),
            },
            incoming_outfit: None,
            transient_store_preview: false,
            store_snapshot: None,
            owner_pieces: None,
            due: std::time::Instant::now(),
            attempts: 4,
            request_sequence: old_sequence,
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
        };

        lead.advance_outfit_generation();
        lead.next_patch_request_sequence();
        assert!(!lead.patch_retry_is_current(&retry));
        lead.adopt_patch_retry_after_reset(&mut retry);

        assert!(lead.patch_retry_is_current(&retry));
        assert_eq!(
            retry.request_sequence,
            lead.patch_request_sequence.load(Relaxed)
        );
    }

    #[test]
    fn a_superseded_patch_sequence_cannot_install_even_with_current_generations() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = 0x48_0000;
        let old_sequence = lead.next_patch_request_sequence();
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: OutfitRuntimeCommit {
                merge_base: Some(vec![(0x4800, 1)]),
                ..lead.runtime_commit(look)
            },
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: Some(old_sequence),
        });
        lead.next_patch_request_sequence();

        assert!(!lead.install_pending_outfit_commit(look));
        assert_eq!(lead.merge_current.load(Relaxed), 0);
        assert!(lead.merge_base.lock().unwrap().is_empty());
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());
    }

    #[test]
    fn a_native_wardrobe_burst_keeps_one_outfit_generation_across_its_stages() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x33u8; 16]));
        let look_ptr = look.as_ptr() as usize;
        let first = vec![(0x1000, 1), (0x2000, 1)];
        let second = vec![(0x1000, 1), (0x3000, 2)];

        lead.queue_wardrobe_request(1, 2, &first, look_ptr as u64);
        let generation = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .as_ref()
            .expect("first wardrobe stage queued")
            .outfit_generation;
        lead.queue_wardrobe_request(3, 4, &second, look_ptr as u64);
        let (id, outfit_generation) = {
            let pending = lead.wardrobe_pending.lock().unwrap();
            let pending = pending.as_ref().expect("later wardrobe stage queued");
            (pending.id, pending.outfit_generation)
        };
        assert_eq!(id, 3);
        assert_eq!(outfit_generation, generation);

        lead.cancel_pending_transitions();
        assert!(lead.wardrobe_pending.lock().unwrap().is_none());
        lead.queue_wardrobe_request(5, 6, &second, look_ptr as u64);
        assert!(lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|pending| pending.outfit_generation != generation));
    }

    #[test]
    fn a_new_native_wardrobe_burst_clears_an_older_deferred_commit() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x34u8; 16]));
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: lead.runtime_commit(0x55_0000),
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: None,
        });

        lead.queue_wardrobe_request(3, 4, &[(0x2000, 2)], look.as_ptr() as u64);

        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());
    }

    #[test]
    fn a_native_wardrobe_stage_cancels_an_older_original_clothes_rebuild() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x37u8; 16]));
        *lead.original_clothes_redo.lock().unwrap() = Some(OriginalClothesPending {
            id: 1,
            filed: 2,
            pieces: vec![(0x1000, 1)],
            rebuilt: true,
            due: std::time::Instant::now(),
            left: 4,
            generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
        });

        lead.queue_wardrobe_request(3, 4, &[(0x2000, 2)], look.as_ptr() as u64);

        assert!(lead.original_clothes_redo.lock().unwrap().is_none());
        assert!(lead.wardrobe_pending.lock().unwrap().is_some());
    }

    #[test]
    fn another_native_wardrobe_stage_does_not_invalidate_its_pending_transaction() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x34u8; 16]));
        let pieces = vec![(0x1000, 1), (0x2000, 1)];
        lead.queue_wardrobe_request(1, 2, &pieces, look.as_ptr() as u64);
        let generation = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .as_ref()
            .expect("wardrobe transaction")
            .outfit_generation;

        lead.cancel_delayed_applications_for_game_request(true);

        let pending = lead.wardrobe_pending.lock().unwrap();
        let pending = pending
            .as_ref()
            .expect("same wardrobe burst remains queued");
        assert_eq!(pending.outfit_generation, generation);
        assert_eq!(lead.outfit_generation_now(), generation);
    }

    #[test]
    fn store_preview_or_external_outfit_cancels_an_unfinished_wardrobe_burst() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x35u8; 16]));
        let pieces = vec![(0x1000, 1)];
        lead.queue_wardrobe_request(1, 2, &pieces, look.as_ptr() as u64);
        let wardrobe_generation = lead.outfit_generation_now();

        lead.cancel_delayed_applications_for_game_request(false);

        assert!(lead.wardrobe_pending.lock().unwrap().is_none());
        assert!(lead.outfit_generation_now() > wardrobe_generation);
    }

    #[test]
    fn an_explicit_outfit_choice_cancels_old_work_but_keeps_the_composition_cache() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x36u8; 16]));
        let pieces = vec![(0x1000, 1)];
        lead.queue_wardrobe_request(1, 2, &pieces, look.as_ptr() as u64);
        lead.wardrobe_look.store(0x37_0000, Relaxed);
        lead.wardrobe_look_slot.store(4, Relaxed);
        lead.queue_local_reapply_once(
            0x38_0000,
            lead.model_generation_now(),
            0x1234,
            std::time::Duration::ZERO,
            3,
        );
        let generation = lead.outfit_generation_now();

        lead.begin_explicit_outfit_action();

        assert!(lead.outfit_generation_now() > generation);
        assert!(lead.wardrobe_pending.lock().unwrap().is_none());
        assert!(lead.merge_redo.lock().unwrap().is_none());
        assert_eq!(lead.wardrobe_look.load(Relaxed), 0x37_0000);
        assert_eq!(lead.wardrobe_look_slot.load(Relaxed), 4);
    }

    #[test]
    fn a_newer_shop_patch_replaces_an_older_retry_and_explicit_choice_cancels_it() {
        let lead = Lead::new(0, "test", 0x1234);
        let patch = |component| OutfitPatch {
            added: vec![(component, 1)],
            removed: Vec::new(),
            replace_tail: 0,
            tail_added: Vec::new(),
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
        };

        assert!(lead.queue_patch_retry(
            patch(0x1000),
            None,
            false,
            None,
            std::time::Duration::ZERO,
            4,
        ));
        let stale_look = 0x42_0000;
        lead.queue_look_retry(
            stale_look,
            std::time::Duration::ZERO,
            4,
            Some(OutfitRuntimeCommit {
                merge_base: Some(vec![(0x4242, 1)]),
                ..OutfitRuntimeCommit::new(stale_look)
            }),
        );
        *lead.transient_store_look.lock().unwrap() = Some((
            [0x42; 12],
            lead.model_generation_now(),
            lead.outfit_generation_now(),
            None,
        ));
        assert!(lead.queue_patch_retry(
            patch(0x2000),
            None,
            false,
            None,
            std::time::Duration::ZERO,
            4,
        ));
        assert_eq!(
            lead.patch_retry
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .patch
                .added,
            vec![(0x2000, 1)]
        );
        assert!(!lead.has_pending_commit_for(stale_look));
        assert!(lead.transient_store_look.lock().unwrap().is_none());

        lead.begin_explicit_outfit_action();
        assert!(lead.patch_retry.lock().unwrap().is_none());
    }

    #[test]
    fn retry_kinds_cannot_wake_up_over_each_other() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let patch = OutfitPatch {
            added: vec![(0x7000, 1)],
            removed: Vec::new(),
            replace_tail: 0,
            tail_added: Vec::new(),
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
        };

        *lead.merge_redo.lock().unwrap() = Some(LookRetry {
            look: 0x71_0000,
            due: std::time::Instant::now(),
            attempts: 4,
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            commit_expected: false,
        });
        assert!(lead.queue_patch_retry(
            patch.clone(),
            None,
            false,
            None,
            std::time::Duration::ZERO,
            4,
        ));
        assert!(
            lead.merge_redo.lock().unwrap().is_none(),
            "a newer shop patch must cancel an older full-look retry"
        );

        lead.queue_look_retry(0x72_0000, std::time::Duration::ZERO, 4, None);
        assert!(
            lead.patch_retry.lock().unwrap().is_none(),
            "a newer explicit look must cancel an older shop-patch retry"
        );
        assert!(lead.merge_redo.lock().unwrap().is_some());
    }

    #[test]
    fn an_exhausted_shop_patch_retry_clears_its_commit_and_preview_marker() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = 0x61_0000;
        let request_sequence = lead.next_patch_request_sequence();
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: OutfitRuntimeCommit {
                merge_base: Some(vec![(0x6161, 1)]),
                ..OutfitRuntimeCommit::new(look)
            },
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: Some(request_sequence),
        });
        *lead.transient_store_look.lock().unwrap() = Some((
            [0x61; 12],
            lead.model_generation_now(),
            lead.outfit_generation_now(),
            Some(request_sequence),
        ));

        lead.requeue_patch_retry(
            OutfitPatchRetry {
                patch: OutfitPatch {
                    added: vec![(0x6161, 1)],
                    removed: Vec::new(),
                    replace_tail: 0,
                    tail_added: Vec::new(),
                    force_clothing_added: false,
                    preserve_visible_appearance: true,
                    appearance_added: Vec::new(),
                    appearance_removed: Vec::new(),
                },
                incoming_outfit: None,
                transient_store_preview: true,
                store_snapshot: None,
                owner_pieces: None,
                due: std::time::Instant::now(),
                attempts: 1,
                request_sequence,
                model_generation: lead.model_generation_now(),
                outfit_generation: lead.outfit_generation_now(),
            },
            std::time::Duration::ZERO,
        );

        assert!(!lead.has_pending_commit_for(look));
        assert!(lead.transient_store_look.lock().unwrap().is_none());
        assert!(lead.patch_retry.lock().unwrap().is_none());
    }

    #[test]
    fn an_external_game_request_clears_hidden_wardrobe_state_and_shop_retry() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = Box::leak(Box::new([0x62u8; 16]));
        lead.queue_wardrobe_request(1, 2, &[(0x1000, 1)], look.as_ptr() as u64);
        *lead.wardrobe_raw_state.lock().unwrap() = super::WardrobeRawState {
            entry: Some(RawWardrobeLayers {
                clothing: vec![(0x1000, 1)],
                appearance: Vec::new(),
            }),
            previous: Some(RawWardrobeLayers {
                clothing: vec![(0x1000, 1)],
                appearance: Vec::new(),
            }),
            ..super::WardrobeRawState::default()
        };
        lead.mark_wardrobe_sync_needed();
        lead.queue_patch_retry(
            OutfitPatch {
                added: vec![(0x2000, 1)],
                removed: Vec::new(),
                replace_tail: 0,
                tail_added: Vec::new(),
                force_clothing_added: false,
                preserve_visible_appearance: true,
                appearance_added: Vec::new(),
                appearance_removed: Vec::new(),
            },
            None,
            false,
            None,
            std::time::Duration::ZERO,
            4,
        );

        lead.cancel_delayed_applications_for_game_request(false);

        assert!(lead.wardrobe_pending.lock().unwrap().is_none());
        assert!(lead.patch_retry.lock().unwrap().is_none());
        assert_eq!(
            *lead.wardrobe_raw_state.lock().unwrap(),
            super::WardrobeRawState::default()
        );
        assert!(!lead.wardrobe_sync_needed.load(Relaxed));
    }

    #[test]
    fn an_old_look_callback_cannot_consume_a_newer_pending_commit() {
        let lead = Lead::new(0, "test", 0x1234);
        let newer = 0x51_0000;
        let older = 0x50_0000;
        lead.queue_look_retry(
            newer,
            std::time::Duration::ZERO,
            4,
            Some(OutfitRuntimeCommit {
                merge_base: Some(vec![(0x5151, 1)]),
                ..OutfitRuntimeCommit::new(newer)
            }),
        );

        assert!(!lead.install_pending_outfit_commit(older));
        assert!(lead.has_pending_commit_for(newer));
        assert!(lead.install_pending_outfit_commit(newer));
        assert_eq!(*lead.merge_base.lock().unwrap(), vec![(0x5151, 1)]);
    }

    #[test]
    fn a_new_game_session_drops_native_outfit_pointers_and_model_presentation() {
        let lead = Lead::new(0, "test", 0x1234);
        *lead.native_clothing_match.lock().unwrap() = Some((
            MANDY_KEY,
            vec![(0xdfbf_3156, 0x44e2_1c90)],
            Box::new([0x11u8; 16]),
        ));
        *lead.session_model_presentation.lock().unwrap() = vec![(0xda41_b1ae, 0x44e2_1c90)];

        lead.reset_session_runtime();

        assert!(lead.native_clothing_match.lock().unwrap().is_none());
        assert!(lead.session_model_presentation.lock().unwrap().is_empty());
    }

    #[test]
    fn source_look_files_are_requested_once_per_exact_model_and_look() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let first = [0x11u8; 16];
        let second = [0x22u8; 16];

        assert!(lead.claim_model_source_files_request(3853, first));
        assert!(!lead.claim_model_source_files_request(3853, first));
        assert!(lead.claim_model_source_files_request(3854, first));
        assert!(lead.claim_model_source_files_request(3853, second));

        lead.reset_session_runtime();
        assert!(lead.claim_model_source_files_request(3853, first));
    }

    #[test]
    fn model_source_layers_cache_exact_identity_and_reset_with_the_world() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let look = [0x33u8; 16];
        let pieces = vec![(0xda41_b1ae, 0x44e2_1c90), (0x9342_c964, 0x44e2_1c90)];
        lead.remember_model_source_pieces("mandy", 3853, 0xabc, look, &pieces);

        assert_eq!(
            lead.cached_model_source_pieces("mandy", 3853, 0xabc, look),
            Some(pieces)
        );
        assert!(lead
            .cached_model_source_pieces("mandy", 3854, 0xabc, look)
            .is_none());
        assert!(lead
            .cached_model_source_pieces("mandy", 3853, 0xabd, look)
            .is_none());
        assert!(lead
            .cached_model_source_pieces("vicki", 3853, 0xabc, look)
            .is_none());

        lead.reset_session_runtime();
        assert!(lead
            .cached_model_source_pieces("mandy", 3853, 0xabc, look)
            .is_none());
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
        assert_eq!(queued.look, 0x20_0000);
        assert!(queued.due >= before + LOCAL_LOOK_SETTLE_DELAY);
        assert_eq!(queued.attempts, LOCAL_LOOK_REAPPLIES);
        assert_eq!(queued.model_generation, generation);
        assert!(!queued.commit_expected);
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
        *lead.merge_redo.lock().unwrap() = Some(LookRetry {
            look: 0x30_0000,
            due: at,
            attempts: 7,
            model_generation: generation,
            outfit_generation: lead.outfit_generation_now(),
            commit_expected: false,
        });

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
        assert_eq!(queued.look, 0x30_0000);
        assert_eq!(queued.due, at);
        assert_eq!(queued.attempts, 7);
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
        let generation = lead.model_generation_now();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        *lead.startup_settle_due.lock().unwrap() = Some(deadline);
        assert!(lead.queue_local_reapply_once(
            0x20_0000,
            generation,
            0x1111_0000_2222_3333,
            LOCAL_LOOK_SETTLE_DELAY,
            LOCAL_LOOK_REAPPLIES,
        ));
        lead.preset_once_retry.store(60, Relaxed);
        lead.wardrobe_retry_in(std::time::Duration::ZERO);

        lead.cancel_delayed_applications_for_game_request(false);

        assert!(lead.merge_redo.lock().unwrap().is_none());
        assert!(lead.local_reapply_mark.lock().unwrap().is_none());
        assert_eq!(lead.preset_once_retry.load(Relaxed), 0);
        let retry = lead
            .wardrobe_retry_due
            .lock()
            .unwrap()
            .expect("startup default retry remains armed");
        assert!(retry.due >= deadline - std::time::Duration::from_millis(50));
    }

    #[test]
    fn startup_default_waits_for_the_saved_original_outfit_to_compose() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let w = 0x44e2_1c90;
        let pieces = vec![(0xda41_b1ae, w), (0xeaba_8bc0, w)];
        lead.startup_default_pending.store(true, Relaxed);
        assert!(lead.queue_original_clothes_retry(0x1111, 0x2222, &pieces, true));

        assert!(
            lead.startup_default_waits_for_saved_outfit(),
            "the default must not race a save outfit that is still composing"
        );

        lead.begin_default_outfit_commit();
        assert!(!lead.startup_default_pending.load(Relaxed));
        assert!(
            lead.original_clothes_redo.lock().unwrap().is_none(),
            "once the default owns the transaction, an older save retry cannot wake over it"
        );
        assert!(!lead.startup_default_waits_for_saved_outfit());
    }

    #[test]
    fn a_loaded_original_outfit_keeps_the_default_rebuild_armed() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.startup_default_pending.store(true, Relaxed);
        lead.wardrobe_retry_in(std::time::Duration::ZERO);

        lead.saved_outfit_fallback_applied();
        assert!(
            lead.wardrobe_retry_due.lock().unwrap().is_some(),
            "the fully restored save outfit is a fallback, not the configured default"
        );

        lead.clear_startup_default_pending();
        lead.wardrobe_retry_in(std::time::Duration::ZERO);
        lead.saved_outfit_fallback_applied();
        assert!(
            lead.wardrobe_retry_due.lock().unwrap().is_none(),
            "outside the startup handoff, an explicit original outfit still ends older retries"
        );
    }

    #[test]
    fn an_expired_wardrobe_retry_cannot_fire_under_a_newer_generation() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();
        lead.wardrobe_retry_in_for(
            std::time::Duration::ZERO,
            model_generation,
            outfit_generation,
        );
        assert!(lead.take_due_wardrobe_retry());

        lead.wardrobe_retry_in_for(
            std::time::Duration::ZERO,
            model_generation,
            outfit_generation,
        );
        lead.advance_outfit_generation();
        assert!(
            !lead.take_due_wardrobe_retry(),
            "an expired retry from the previous outfit generation must not rebuild it"
        );
        assert!(lead.wardrobe_retry_due.lock().unwrap().is_none());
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
    fn cached_wardrobe_output_must_not_keep_a_previous_extra_garment() {
        let w = 0x44e2_1c90;
        let model_head = (0x2638_f118, w);
        let saved_top = (0xeaba_8bc0, w);
        let stale_extra = (0xa285_e721, w);
        let current_hair = (0x4f8b_73eb, w);
        let expected_clothing = clothing_part(&[model_head, saved_top], ClothingPart::Whole);
        assert!(expected_clothing.contains(&saved_top));

        let exact = [model_head, saved_top, current_hair];
        assert!(cached_composition_matches(
            &exact,
            &[model_head, saved_top],
            &expected_clothing,
            &[current_hair],
            "mandy",
        ));

        let stale = [model_head, saved_top, stale_extra, current_hair];
        assert!(!cached_composition_matches(
            &stale,
            &[model_head, saved_top],
            &expected_clothing,
            &[current_hair],
            "mandy",
        ));
    }

    #[test]
    fn model_identity_requires_face_body_and_shared_skin_not_only_clothes_or_teeth() {
        let w = 0x44e2_1c90;
        let mandy_complete = [
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        assert!(selected_model_identity_complete(&mandy_complete, "mandy"));
        assert!(!selected_model_identity_complete(
            &mandy_complete[..3],
            "mandy"
        ));

        let vicki_missing_lower = [
            (0x0e90_6361, w),
            (0x322b_75c7, w),
            (0x9a20_772d, w),
            (0xd8e9_5667, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        assert!(!selected_model_identity_complete(
            &vicki_missing_lower,
            "vicki"
        ));
    }

    #[test]
    fn mixed_complete_model_bodies_are_rejected_and_normalized_to_the_selected_model() {
        let w = 0x44e2_1c90;
        let mixed = [
            (0x0e90_6361, w), // Vicki head
            (0x322b_75c7, w), // Vicki upper body
            (0x9a20_772d, w), // shared teeth
            (0xd8e9_5667, w), // Vicki eyes/body layer
            (0xe76e_e9cc, w), // Vicki lower body
            (SHARED_BODY_SKIN_LAYER, w),
            (0xda41_b1ae, w), // stale Mandy head
            (0x806b_7d17, w), // stale Mandy upper body
            (0x2638_f118, w), // stale Bailey body
        ];
        assert!(!selected_model_identity_complete(&mixed, "vicki"));

        let mut body = mixed.to_vec();
        normalize_selected_body(&mut body, "vicki");
        for own in [
            0x0e90_6361,
            0x322b_75c7,
            0x9a20_772d,
            0xd8e9_5667,
            0xe76e_e9cc,
            SHARED_BODY_SKIN_LAYER,
        ] {
            assert!(
                body.iter().any(|(component, _)| *component == own),
                "Vicki lost her own body layer {own:08x}"
            );
        }
        for foreign in [0xda41_b1ae, 0x806b_7d17, 0x2638_f118] {
            assert!(
                !body.iter().any(|(component, _)| *component == foreign),
                "Vicki kept a foreign body layer {foreign:08x}"
            );
        }
    }

    #[test]
    fn a_pre_switch_echo_cannot_become_the_selected_models_player_appearance() {
        let w = 0x44e2_1c90;
        let mandy_complete = [
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        assert!(pieces_have_complete_selected_model(
            &mandy_complete,
            "mandy"
        ));
        assert!(!pieces_have_complete_selected_model(
            &mandy_complete[..3],
            "mandy"
        ));
        assert!(!pieces_have_complete_selected_model(
            &[(0x0505_c0fb, w), (0xcd98_5a30, w)],
            "mandy"
        ));
    }

    #[test]
    fn a_visible_outerwear_request_cannot_pass_as_a_shirt_only_composition() {
        let w = 0x44e2_1c90;
        let identity = [
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        let top = (0x0505_c0fb, w);
        let outer = (0x8319_f09b, w);
        let bottom = (0xcd98_5a30, w);
        let requested = [top, outer, bottom];
        let mut shirt_and_trousers = identity.to_vec();
        shirt_and_trousers.extend([top, bottom]);
        assert!(!required_outerwear_is_present(
            &requested,
            &shirt_and_trousers
        ));
        assert!(!composition_is_complete(
            &shirt_and_trousers,
            &identity,
            &requested
        ));

        let mut complete = shirt_and_trousers;
        complete.push(outer);
        assert!(composition_is_complete(&complete, &identity, &requested));
    }

    #[test]
    fn only_mutating_panel_actions_cancel_older_transitions() {
        use crate::overlay::PanelAction as A;
        assert!(supersedes_pending_transition(A::Apply));
        assert!(supersedes_pending_transition(A::SelectVicki));
        assert!(supersedes_pending_transition(A::ToggleOutfit));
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
    fn observed_motorcycle_headgear_swaps_as_headwear_not_clothing() {
        let previous = vec![
            (0x46f4_d9d2, 0x9c78_3318),
            (0x7c0f_552b, 0x44e2_1c90),
            (0xd224_0e19, 0x44e2_1c90),
        ];
        let current = vec![
            (0xeb02_335a, 0x44e2_1c90),
            (0x7c0f_552b, 0x44e2_1c90),
            (0xd224_0e19, 0x44e2_1c90),
        ];
        assert_eq!(
            super::head_accessory_slot(0x46f4_d9d2),
            Some(HeadAccessorySlot::Headwear)
        );
        assert_eq!(
            super::head_accessory_slot(0xeb02_335a),
            Some(HeadAccessorySlot::Headwear)
        );
        let Some(WardrobeRawDecision::Patch(patch)) =
            raw_complete_record_decision(&previous, &current, "mandy", &[])
        else {
            panic!("headgear replacement must be a patch");
        };
        assert!(patch.added.is_empty());
        assert!(patch.removed.is_empty());
        assert_eq!(patch.appearance_added, vec![(0xeb02_335a, 0x44e2_1c90)]);
        assert_eq!(patch.appearance_removed, vec![(0x46f4_d9d2, 0x9c78_3318)]);
        let mut appearance = vec![(0x46f4_d9d2, 0x9c78_3318), (0x7c0f_552b, 0x44e2_1c90)];
        assert!(merge_appearance_patch(
            &mut appearance,
            &patch.appearance_added,
            &patch.appearance_removed
        ));
        assert!(!appearance.contains(&(0x46f4_d9d2, 0x9c78_3318)));
        assert!(appearance.contains(&(0xeb02_335a, 0x44e2_1c90)));
        assert!(appearance.contains(&(0x7c0f_552b, 0x44e2_1c90)));
    }

    #[test]
    fn helmet_hair_switch_is_still_a_single_item_confirmation() {
        let previous = vec![(0xa5b4_2fb1, 0x44e2_1c90)];
        let helmet = vec![(0xa5b4_2fb1, 0xd04e_7876), (0xfea7_bfee, 0x44e2_1c90)];
        assert!(wardrobe_record_is_small_item_change(
            &previous,
            &helmet,
            "mandy",
            &[]
        ));
        let full_outfit = vec![
            (0xa5b4_2fb1, 0xd04e_7876),
            (0xfea7_bfee, 0x44e2_1c90),
            (0x315c_9c28, 0x44e2_1c90),
        ];
        assert!(!wardrobe_record_is_small_item_change(
            &previous,
            &full_outfit,
            "mandy",
            &[]
        ));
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
    fn original_outfit_changes_drop_previous_appearance_layers() {
        let baseline = vec![
            (0x4f8b_73eb, 0x44e2_1c90), // selected model's own hairstyle
            (0xbdee_046e, 0x44e2_1c90), // selected model's own face material
        ];
        let previous_owned = vec![
            (0xdab7_309a, 0xd0e9_dcbf), // unclassified tropical shirt that stuck to the model
            (0x7fc0_bfba, 0x1122_3344), // unclassified old accessory layer
            (0xf6b9_14eb, 0xebfd_59b5), // previous outfit layer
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
            force_clothing_added: false,
            preserve_visible_appearance: false,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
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
    fn salon_preview_changes_hair_color_without_displacing_clothes_or_hair_companions() {
        let hair = (0x140a_2f46, 1);
        let dyed = (hair.0, 2);
        let companion = (0x391c_3f74, 1);
        let before = super::MutableOutfitSnapshot {
            order: vec![(0x00f9_06ae, 1), (0xf7b4_7268, 1), companion, hair],
            store_preview: true,
        };
        let mut after = before.clone();
        *after.order.last_mut().unwrap() = dyed;
        let Some(OutfitDelta::Apply(patch)) =
            best_outfit_delta(std::slice::from_ref(&before), &after)
        else {
            panic!("salon recolor should be an exact appearance edit");
        };
        assert_eq!(patch.appearance_added, vec![dyed]);
        assert_eq!(patch.appearance_removed, vec![hair]);
        assert!(patch.added.is_empty());
        assert!(patch.removed.is_empty());
        assert!(patch.tail_added.is_empty());
        assert_eq!(patch.replace_tail, 0);
        let mut visible = before.order.clone();
        assert_eq!(remove_patch_sources(&mut visible, "mandy", &patch), 0);
        assert_eq!(visible, before.order);
        let mut appearance = vec![hair, companion];
        assert!(merge_appearance_patch(
            &mut appearance,
            &patch.appearance_added,
            &patch.appearance_removed
        ));
        assert_eq!(appearance, vec![companion, dyed]);
    }

    #[test]
    fn native_salon_hair_and_nail_pages_become_appearance_deltas() {
        let old_hair = (0x0076_41f6, 1); // native hair style not in the guest-hair table
        let new_hair = (0x0091_ac53, 1);
        let old_nails = (0x00f9_e728, 1); // native fingernails page
        let new_nails = (0x027b_4b39, 1);
        assert!(is_guest_hair_style(old_hair.0));
        assert!(is_guest_hair_style(new_hair.0));
        assert!(is_guest_hair_color(0x0006_5737));
        assert!(is_shop_cosmetic(old_nails.0));
        assert!(known_kind_one_component(0x0cd0_abc7)); // native toenails page

        let before = MutableOutfitSnapshot {
            order: vec![
                (0x00f9_06ae, 1),
                (0xf7b4_7268, 1),
                (0x8ab6_2d01, 1),
                (0xdab7_309a, 1),
                (0x7cdc_6b56, 1),
                old_hair,
                old_nails,
            ],
            store_preview: true,
        };
        let mut after = before.clone();
        after.order[5] = new_hair;
        after.order[6] = new_nails;
        let Some(OutfitDelta::Apply(patch)) =
            best_outfit_delta(std::slice::from_ref(&before), &after)
        else {
            panic!("hair and nail salon choices should be recognized as a small appearance edit");
        };
        assert!(patch.added.is_empty());
        assert!(patch.removed.is_empty());
        assert_eq!(patch.appearance_added, vec![new_hair, new_nails]);
        assert_eq!(patch.appearance_removed, vec![old_hair, old_nails]);

        let mut appearance = vec![old_hair, old_nails];
        assert!(merge_appearance_patch(
            &mut appearance,
            &patch.appearance_added,
            &patch.appearance_removed
        ));
        assert_eq!(appearance, vec![new_hair, new_nails]);
    }

    #[test]
    fn switching_native_hairstyle_keeps_a_shared_supporting_mesh() {
        let old = (0x140a_2f46, 1);
        let new = (0x5ae9_0019, 1);
        let shared = (0x391c_3f74, 1);
        let Some(WardrobeRawDecision::Patch(patch)) =
            raw_complete_record_decision(&[old, shared], &[new, shared], "mandy", &[])
        else {
            panic!("hairstyle switch should not own the clothes");
        };
        assert_eq!(patch.appearance_added, vec![new, shared]);
        assert_eq!(patch.appearance_removed, vec![old]);
        let mut appearance = vec![old, shared];
        assert!(merge_appearance_patch(
            &mut appearance,
            &patch.appearance_added,
            &patch.appearance_removed
        ));
        assert_eq!(appearance, vec![new, shared]);
    }

    #[test]
    fn a_cosmetic_delta_does_not_reset_unrelated_makeup() {
        let old = (0x4ede_6da6, 1);
        let recolored = (old.0, 2);
        let other = (0x5821_a41a, 1);
        let tattoo = (0x01d2_e4c8, 1);
        let mut appearance = vec![old, other, tattoo];
        assert!(merge_appearance_patch(
            &mut appearance,
            &[recolored],
            &[old]
        ));
        assert_eq!(appearance, vec![other, tattoo, recolored]);
    }

    #[test]
    fn taking_off_a_shop_accessory_is_not_a_garment_removal() {
        let glasses = (MODEL_EYEWEAR[0], 1);
        let hat = (0x46f4_d9d2, 1);
        let before = super::MutableOutfitSnapshot {
            order: vec![(0x00f9_06ae, 1), (0xf7b4_7268, 1), hat, glasses],
            store_preview: true,
        };
        let mut after = before.clone();
        after.order.pop();
        let Some(OutfitDelta::Apply(patch)) =
            best_outfit_delta(std::slice::from_ref(&before), &after)
        else {
            panic!("taking off glasses should be an exact appearance edit");
        };
        assert!(patch.removed.is_empty());
        assert_eq!(patch.appearance_removed, vec![glasses]);
        let mut appearance = vec![hat, glasses];
        assert!(merge_appearance_patch(
            &mut appearance,
            &patch.appearance_added,
            &patch.appearance_removed
        ));
        assert_eq!(appearance, vec![hat]);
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
    fn native_base_layer_flicker_is_not_a_garment_edit() {
        assert!(NATIVE_OUTFIT_BASE_LAYERS
            .iter()
            .all(|component| is_native_outfit_base_layer(*component)));
        let before = vec![
            (0x315c_9c28, 0x44e2_1c90),
            (0xd224_0e19, 0x44e2_1c90),
            (0xf800_af82, 0x44e2_1c90),
            (0x6e37_4980, 0x44e2_1c90),
        ];
        let after = before
            .iter()
            .copied()
            .chain(
                NATIVE_OUTFIT_BASE_LAYERS
                    .into_iter()
                    .map(|component| (component, 0x44e2_1c90)),
            )
            .collect::<Vec<_>>();

        let before_layers = raw_wardrobe_layers(&before, &[]);
        let after_layers = raw_wardrobe_layers(&after, &[]);
        assert_eq!(before_layers, after_layers);
        assert_eq!(
            raw_complete_record_decision(&before, &after, "mandy", &[]),
            None
        );
        let before_snapshot = mutable_outfit_snapshot(&before, "mandy");
        let after_snapshot = mutable_outfit_snapshot(&after, "mandy");
        assert_eq!(
            outfit_delta(&before_snapshot, &after_snapshot),
            Some(OutfitDelta::Same)
        );
    }

    #[test]
    fn selecting_the_visible_fixed_model_does_not_trigger_a_reload() {
        assert!(fixed_model_selection_is_already_visible(
            None, "mandy", "mandy", true, true
        ));
        assert!(!fixed_model_selection_is_already_visible(
            None, "mandy", "vicki", true, true
        ));
        assert!(!fixed_model_selection_is_already_visible(
            Some(1),
            "mandy",
            "mandy",
            true,
            true
        ));
        assert!(!fixed_model_selection_is_already_visible(
            None, "mandy", "mandy", false, true
        ));
    }

    #[test]
    fn guest_progress_is_monotonic_and_never_reaches_completion_early() {
        let start = remaining_attempt_progress(300, 300, 18, 56);
        let middle = remaining_attempt_progress(150, 300, 18, 56);
        let end = remaining_attempt_progress(0, 300, 18, 56);
        assert_eq!(start, 18);
        assert!(start < middle && middle < end);
        assert_eq!(end, 56);
        assert!(GUEST_SOURCE_RETRIES >= 300);
    }

    #[test]
    fn native_base_flicker_does_not_mask_the_real_item_change() {
        let previous = vec![(0x315c_9c28, 0x44e2_1c90), (0xc803_c0b1, 0x44e2_1c90)];
        let current = vec![
            (0x315c_9c28, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0x776b_20b8, 0x44e2_1c90),
            (0x7cdc_6b56, 0x1e2f_0834),
        ];
        let Some(WardrobeRawDecision::Patch(patch)) =
            raw_complete_record_decision(&previous, &current, "mandy", &[])
        else {
            panic!("the real item change must still produce a patch");
        };
        assert_eq!(patch.added, vec![(0x7cdc_6b56, 0x1e2f_0834)]);
        assert!(patch.appearance_added.is_empty());
    }

    #[test]
    fn base_layer_at_the_tail_cannot_displace_a_real_shoe_change() {
        let previous = vec![
            (0x315c_9c28, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0x8ab6_2d01, 0x1e2f_0834),
            (0xe321_3548, 0x44e2_1c90),
        ];
        let current = vec![
            (0x315c_9c28, 0x44e2_1c90),
            (0xc803_c0b1, 0x44e2_1c90),
            (0x776b_20b8, 0x44e2_1c90),
            (0x7cdc_6b56, 0x1e2f_0834),
        ];
        let previous = mutable_outfit_snapshot(&previous, "mandy");
        let current = mutable_outfit_snapshot(&current, "mandy");
        let Some(OutfitDelta::Apply(patch)) = outfit_delta(&previous, &current) else {
            panic!("the real shoe change must produce a delta");
        };
        assert_eq!(patch.added, vec![(0x7cdc_6b56, 0x1e2f_0834)]);
        assert_eq!(patch.removed, vec![(0x8ab6_2d01, 0x1e2f_0834)]);
        assert_eq!(patch.tail_added, vec![(0x7cdc_6b56, 0x1e2f_0834)]);
        assert_eq!(patch.replace_tail, 1);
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
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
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
    fn identical_streaming_commands_are_coalesced_without_dropping_changes() {
        let now = std::time::Instant::now();
        let last = ("load_outfit".to_string(), 0xABCD, 3, now);
        assert!(super::preview_load_publish_is_duplicate(
            Some(&last),
            "load_outfit",
            0xABCD,
            3,
            now + std::time::Duration::from_millis(79)
        ));
        assert!(!super::preview_load_publish_is_duplicate(
            Some(&last),
            "load_outfit",
            0xABCD,
            3,
            now + super::PREVIEW_LOAD_PUBLISH_INTERVAL
        ));
        assert!(!super::preview_load_publish_is_duplicate(
            Some(&last),
            "load_outfit",
            0xABCD,
            4,
            now
        ));
        assert!(!super::preview_load_publish_is_duplicate(
            Some(&last),
            "load_outfit",
            0xABCE,
            3,
            now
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
    fn explicit_live_model_click_records_intent_without_claiming_the_model_is_visible() {
        use std::sync::atomic::Ordering::Relaxed;

        let lead = Lead::new(0, "test", 0x1234);
        let generation = lead.model_generation_now();
        lead.begin_live_model_application("bailey");
        assert_eq!(lead.model_generation_now(), generation + 1);
        assert!(!lead.live_model_applied.load(Relaxed));
        assert_eq!(
            lead.live_model_target_id.lock().unwrap().as_deref(),
            Some("bailey")
        );
    }

    #[test]
    fn an_explicit_live_model_transaction_survives_a_transient_record_reset() {
        let ped = 0x1234;

        assert!(live_model_owner_matches(0, None, ped, Some(ped)));
        assert!(live_model_owner_matches(0, Some(0), ped, Some(ped)));
        assert!(!live_model_owner_matches(0, Some(1), ped, Some(ped)));
        assert!(!live_model_owner_matches(0, None, ped + 8, Some(ped)));
        assert!(!live_model_owner_matches(1, None, ped, Some(ped)));
        assert!(!live_model_owner_matches(0, None, 0, Some(0)));
        assert!(!live_model_owner_matches(0, None, ped, None));
    }

    #[test]
    fn a_live_model_request_excludes_the_legacy_native_model_path() {
        assert!(legacy_model_path_allowed(false));
        assert!(!legacy_model_path_allowed(true));
    }

    #[test]
    fn an_accepted_runtime_commit_is_the_only_path_that_publishes_the_live_model() {
        let lead = Lead::new(0, "test", 0x1234);
        lead.begin_live_model_application("bailey");
        assert!(!lead.live_model_applied.load(Relaxed));

        let commit = OutfitRuntimeCommit {
            confirm_live_model: Some("bailey".to_string()),
            ..lead.runtime_commit(0x1_0000)
        };
        assert!(lead.commit_outfit_runtime(&commit));
        assert!(lead.live_model_applied.load(Relaxed));
        assert_eq!(
            lead.live_model_id.lock().unwrap().as_deref(),
            Some("bailey")
        );
        assert!(lead.live_model_target_id.lock().unwrap().is_none());
    }

    #[test]
    fn failed_live_model_streaming_stops_after_bounded_backoff() {
        let lead = Lead::new(0, "test", 0x1234);
        *lead.live_model_target_id.lock().unwrap() = Some("vicki".to_string());
        for _ in 0..super::LIVE_MODEL_RETRY_LIMIT {
            assert!(lead.schedule_live_model_retry(false));
        }
        assert!(!lead.schedule_live_model_retry(false));
        assert!(lead.wardrobe_retry_due.lock().unwrap().is_none());
        assert!(lead.live_model_target_id.lock().unwrap().is_none());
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
        let layers = |clothing: Vec<(u32, u32)>| RawWardrobeLayers {
            clothing,
            appearance: Vec::new(),
        };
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
        let base = layers(base);
        let white = layers(white);

        assert_eq!(
            wardrobe_raw_layers_decision(Some(&base), Some(&base), Some(&white), &white),
            WardrobeRawDecision::Full,
            "selecting a complete saved outfit must remain a full replacement"
        );
        let reset_clothing = base.clothing[..base.clothing.len() - 1].to_vec();
        let reset = layers(reset_clothing);
        assert_eq!(
            wardrobe_raw_layers_decision(Some(&base), Some(&white), Some(&reset), &reset),
            WardrobeRawDecision::Full,
            "after entry synchronization, a later subset is a real removal/selection"
        );
        let patch = wardrobe_layers_patch(&reset, &base).expect("base reset -> completed request");
        assert_eq!(patch.added, vec![(0x283d_ec85, w)]);
        assert!(patch.removed.is_empty());
        assert_eq!(
            wardrobe_raw_layers_decision(Some(&base), Some(&white), Some(&reset), &base),
            WardrobeRawDecision::Patch(patch)
        );

        // After the white outfit, the native UI can rebuild the burst from its stale pink entry
        // base. first -> final is the real one-slot edit and must project onto the world outfit.
        let mut changed_top = base.clothing.clone();
        changed_top.retain(|piece| piece.0 != 0xa285_e721);
        changed_top.push((0x62d2_e13b, w));
        let changed_top = layers(changed_top);
        let top_patch = match wardrobe_raw_layers_decision(
            Some(&base),
            Some(&white),
            Some(&base),
            &changed_top,
        ) {
            WardrobeRawDecision::Patch(patch) => patch,
            other => panic!("expected a one-slot garment patch, got {other:?}"),
        };
        assert_eq!(top_patch.added, vec![(0x62d2_e13b, w)]);
        assert_eq!(top_patch.removed, vec![(0xa285_e721, w)]);

        assert!(is_guest_garment(0x283d_ec85));
        assert!(is_guest_garment(0xedbb_4cec));

        // Real 19:50:16 Apply: the first stage already replaced four pink layers with the dark
        // outfit, and the final stage added 283dec85. That is a complete outfit, not a late-layer
        // patch over the old pink base.
        let pink = layers(vec![
            (0xf113_08d5, w),
            (0x58ed_26d1, w),
            (0xcb5b_a5db, w),
            (0x0f04_1bfd, w),
            (0xa285_e721, w),
            (0xedbb_4cec, 0x0ca9_532a),
            (0x283d_ec85, w),
        ]);
        let dark_first = layers(vec![
            (0xf113_08d5, w),
            (0x58ed_26d1, w),
            (0xcb5b_a5db, w),
            (0x0f04_1bfd, w),
            (0x5d85_91e7, 0x0ca9_532a),
            (0x62d2_e13b, w),
        ]);
        let mut dark_final_clothing = dark_first.clothing.clone();
        dark_final_clothing.push((0x283d_ec85, w));
        let dark_final = layers(dark_final_clothing);
        assert_eq!(
            wardrobe_raw_layers_decision(Some(&pink), Some(&pink), Some(&dark_first), &dark_final,),
            WardrobeRawDecision::Full
        );
    }

    #[test]
    fn complete_wardrobe_records_disambiguate_identical_filtered_layers() {
        let w = 0x44e2_1c90;
        let body = (0xda41_b1ae, w);
        let last_native_layer = (0x283d_ec85, w);
        let old_unknown_garment = (0xb274_ea8b, w);
        let new_unknown_garment = (0xd224_0e19, w);
        let filtered = RawWardrobeLayers {
            clothing: vec![last_native_layer],
            appearance: Vec::new(),
        };
        let previous = vec![body, last_native_layer, old_unknown_garment];
        let current = vec![body, last_native_layer, new_unknown_garment];

        let patch = match wardrobe_raw_decision(
            Some(&filtered),
            Some(&filtered),
            Some(&filtered),
            &filtered,
            Some(&previous),
            &current,
            "mandy",
            &[],
        ) {
            WardrobeRawDecision::Patch(patch) => patch,
            other => panic!("complete-record difference must be a patch, got {other:?}"),
        };
        assert_eq!(patch.removed, vec![old_unknown_garment]);
        assert_eq!(patch.added, vec![new_unknown_garment]);
        assert_eq!(patch.tail_added, vec![new_unknown_garment]);
        assert!(patch.force_clothing_added);
        assert!(patch.preserve_visible_appearance);

        let mut visible = previous;
        assert_eq!(remove_patch_sources(&mut visible, "mandy", &patch), 0);
        let (_, mut appearance, mut clothing) = split_guest_layers_for(&visible, true);
        assert!(merge_outfit_patch_layers(
            &mut appearance,
            &mut clothing,
            &visible,
            &patch,
            0,
            true,
        ));
        assert!(clothing.contains(&new_unknown_garment));
        assert!(!appearance.contains(&new_unknown_garment));
        assert!(!appearance.contains(&old_unknown_garment));
    }

    #[test]
    fn complete_record_body_only_changes_do_not_release_a_wardrobe_base() {
        let w = 0x44e2_1c90;
        let filtered = RawWardrobeLayers {
            clothing: vec![(0x283d_ec85, w)],
            appearance: Vec::new(),
        };
        let previous = vec![(0xda41_b1ae, w), (0x283d_ec85, w)];
        let current = vec![(0x9342_c964, w), (0x283d_ec85, w)];
        assert_eq!(
            wardrobe_raw_decision(
                Some(&filtered),
                Some(&filtered),
                Some(&filtered),
                &filtered,
                Some(&previous),
                &current,
                "mandy",
                &[],
            ),
            WardrobeRawDecision::Keep
        );
    }

    #[test]
    fn complete_record_presentation_only_changes_do_not_release_a_wardrobe_base() {
        let w = 0x44e2_1c90;
        let garment = (0x283d_ec85, w);
        let old_glasses = (MODEL_EYEWEAR[0], w);
        let new_glasses = (MODEL_EYEWEAR[1], w);
        let presentation = vec![(0xda41_b1ae, w), old_glasses, new_glasses];
        let previous = vec![(0xda41_b1ae, w), old_glasses, garment];
        let current = vec![(0xda41_b1ae, w), new_glasses, garment];
        let filtered = RawWardrobeLayers {
            clothing: vec![garment],
            appearance: Vec::new(),
        };

        assert_eq!(
            wardrobe_raw_decision(
                Some(&filtered),
                Some(&filtered),
                Some(&filtered),
                &filtered,
                Some(&previous),
                &current,
                "mandy",
                &presentation,
            ),
            WardrobeRawDecision::Keep
        );
    }

    #[test]
    fn a_transient_store_preview_never_persists_or_releases_user_state() {
        assert!(!transient_patch_may_persist_user_state(true));
        assert!(transient_patch_may_persist_user_state(false));

        let lead = Lead::new(0, "test", MANDY_KEY);
        let look = Box::leak(Box::new([0u8; 16]));
        look[8] = 3;
        let preview_sequence = lead.next_patch_request_sequence();
        lead.remember_transient_store_look(look.as_ptr() as usize, Some(preview_sequence));
        lead.remember_player_look(look.as_ptr() as u64);

        assert!(lead.naked_back.lock().unwrap().is_none());
        assert!(lead.wearing_pieces.lock().unwrap().is_empty());
    }

    #[test]
    fn a_retry_without_an_owner_cannot_attach_to_a_later_visible_outfit() {
        let w = 0x44e2_1c90;
        let visible = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        assert!(patch_retry_owner_matches(None, None));
        assert!(!patch_retry_owner_matches(None, Some(&visible)));
        assert!(patch_retry_owner_matches(Some(&visible), Some(&visible)));
    }

    #[test]
    fn an_older_retry_cleanup_cannot_erase_a_newer_retry_owned_state() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let old_sequence = lead.next_patch_request_sequence();
        let new_sequence = lead.next_patch_request_sequence();
        let new_look = 0x71_0000;
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: OutfitRuntimeCommit::new(new_look),
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: Some(new_sequence),
        });
        *lead.transient_store_look.lock().unwrap() = Some((
            [0x71; 12],
            lead.model_generation_now(),
            lead.outfit_generation_now(),
            Some(new_sequence),
        ));

        lead.discard_patch_retry_state(&OutfitPatchRetry {
            patch: OutfitPatch {
                added: vec![(0x7000, 1)],
                removed: Vec::new(),
                replace_tail: 0,
                tail_added: Vec::new(),
                force_clothing_added: false,
                preserve_visible_appearance: true,
                appearance_added: Vec::new(),
                appearance_removed: Vec::new(),
            },
            incoming_outfit: None,
            transient_store_preview: true,
            store_snapshot: None,
            owner_pieces: None,
            due: std::time::Instant::now(),
            attempts: 1,
            request_sequence: old_sequence,
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
        });

        assert!(lead.has_pending_commit_for(new_look));
        assert!(lead
            .transient_store_look
            .lock()
            .unwrap()
            .is_some_and(|(_, _, _, sequence)| sequence == Some(new_sequence)));
    }

    #[test]
    fn a_visible_patch_satisfaction_check_uses_the_authoritative_current_layers() {
        let w = 0x44e2_1c90;
        let old_top = (0xa285_e721, w);
        let new_top = (0x62d2_e13b, w);
        let patch = OutfitPatch {
            added: vec![new_top],
            removed: vec![old_top],
            replace_tail: 0,
            tail_added: Vec::new(),
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
        };
        assert!(outfit_patch_is_satisfied(
            &patch,
            &[(0xda41_b1ae, w), new_top]
        ));
        assert!(!outfit_patch_is_satisfied(
            &patch,
            &[(0xda41_b1ae, w), old_top]
        ));
    }

    #[test]
    fn wardrobe_appearance_delta_preserves_clothing_and_all_same_category_layers() {
        let w = 0x44e2_1c90;
        let clothing = vec![(0x00f9_06ae, w), (0xf7b4_7268, 0x0ca9_532a)];
        let old_glasses = MODEL_EYEWEAR[0];
        let new_glasses = (MODEL_EYEWEAR[1], w);
        let old_makeup = (0x4ede_6da6, 1);
        let new_makeup_1 = (0x4ede_6da6, w);
        let new_makeup_2 = (0x5821_a41a, w);
        assert!(zrox::is_makeup(old_makeup.0));
        assert!(zrox::is_makeup(new_makeup_2.0));
        let previous = RawWardrobeLayers {
            clothing: clothing.clone(),
            appearance: vec![(old_glasses, w), old_makeup],
        };
        let current = RawWardrobeLayers {
            clothing: clothing.clone(),
            appearance: vec![new_glasses, new_makeup_1, new_makeup_2],
        };
        let patch = match wardrobe_raw_layers_decision(
            Some(&previous),
            Some(&previous),
            Some(&previous),
            &current,
        ) {
            WardrobeRawDecision::Patch(patch) => patch,
            other => panic!("appearance-only edit must be a patch, got {other:?}"),
        };
        assert!(patch.added.is_empty());
        assert!(patch.removed.is_empty());
        assert!(patch.appearance_removed.contains(&(old_glasses, w)));
        assert!(patch.appearance_removed.contains(&old_makeup));
        assert!(patch.appearance_added.contains(&new_glasses));
        assert!(patch.appearance_added.contains(&new_makeup_1));
        assert!(patch.appearance_added.contains(&new_makeup_2));

        let mut visible_clothing = clothing.clone();
        let mut visible_appearance = vec![(old_glasses, w), old_makeup];
        assert!(merge_appearance_patch(
            &mut visible_appearance,
            &patch.appearance_added,
            &patch.appearance_removed,
        ));
        assert_eq!(visible_clothing, clothing);
        assert!(visible_appearance.contains(&new_glasses));
        assert!(visible_appearance.contains(&new_makeup_1));
        assert!(visible_appearance.contains(&new_makeup_2));
        assert!(!visible_appearance.contains(&(old_glasses, w)));
        assert!(!visible_appearance.contains(&old_makeup));
        // The appearance path must never append garments into the appearance list.
        visible_clothing.sort();
        assert!(visible_clothing.contains(&(0x00f9_06ae, w)));
    }

    #[test]
    fn raw_wardrobe_layers_separates_model_baseline_garments_and_portable_appearance() {
        let w = 0x44e2_1c90;
        let model = vec![
            (0xda41_b1ae, w), // model head identity
            (MODEL_EYEWEAR[0], w),
            (0x4ede_6da6, w),
        ];
        let new_glasses = (MODEL_EYEWEAR[1], w);
        let new_makeup = (0x5821_a41a, w);
        let pieces = vec![
            (0xda41_b1ae, w),
            (MODEL_EYEWEAR[0], w),
            (0x4ede_6da6, w),
            (0xf7b4_7268, 0x0ca9_532a),
            (0x00f9_06ae, w),
            new_glasses,
            new_makeup,
        ];
        let layers = raw_wardrobe_layers(&pieces, &model);
        assert_eq!(
            layers.clothing,
            vec![(0xf7b4_7268, 0x0ca9_532a), (0x00f9_06ae, w)]
        );
        assert!(layers.appearance.contains(&new_glasses));
        assert!(layers.appearance.contains(&new_makeup));
        assert!(!layers.appearance.contains(&(MODEL_EYEWEAR[0], w)));
        assert!(!layers.appearance.contains(&(0x4ede_6da6, w)));
        assert!(!layers.clothing.contains(&new_glasses));
    }

    #[test]
    fn raw_wardrobe_layers_keep_unclassified_original_garments() {
        let w = 0x44e2_1c90;
        let unknown_boot = (0xdead_beef, w);
        let model = vec![(0xda41_b1ae, w), (MODEL_EYEWEAR[0], w)];
        let pieces = vec![
            (0xda41_b1ae, w),
            (MODEL_EYEWEAR[0], w),
            (0xf7b4_7268, 0x0ca9_532a),
            unknown_boot,
        ];
        assert!(!is_guest_garment(unknown_boot.0));
        let layers = raw_wardrobe_layers(&pieces, &model);
        assert!(
            layers.clothing.contains(&unknown_boot),
            "unknown native wardrobe layers must survive so different previews do not collapse"
        );
        assert!(layers.clothing.contains(&(0xf7b4_7268, 0x0ca9_532a)));
        assert!(!layers.clothing.contains(&(0xda41_b1ae, w)));
        assert!(!layers.clothing.contains(&(MODEL_EYEWEAR[0], w)));
    }

    #[test]
    fn shop_outfit_history_expires_and_invalidates_on_model_change() {
        let w = 0x44e2_1c90;
        let snapshot = mutable_outfit_snapshot(&vec![(0x00f9_06ae, w), (0xf7b4_7268, w)], "mandy");
        let now = std::time::Instant::now();
        let mut history = ShopOutfitHistory::default();
        history.remember(snapshot, 7, now);
        assert!(history.fresh(7, now + std::time::Duration::from_millis(250)));
        assert!(!history.fresh(8, now + std::time::Duration::from_millis(250)));
        assert!(!history.fresh(7, now + super::STORE_PREVIEW_HISTORY_TTL));
        history.clear();
        assert!(history.entries.is_empty());
        assert!(!history.fresh(7, now));
    }

    #[test]
    fn pending_transition_clears_wardrobe_burst_and_store_history() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = [0x33u8; 16];
        lead.queue_wardrobe_request(
            0x1111,
            0xaaaa,
            &[(0x00f9_06ae, 0x44e2_1c90)],
            look.as_ptr() as u64,
        );
        lead.mark_wardrobe_sync_needed();
        lead.game_outfit_history.lock().unwrap().remember(
            mutable_outfit_snapshot(&vec![(0x00f9_06ae, 0x44e2_1c90)], "mandy"),
            lead.model_generation_now(),
            std::time::Instant::now(),
        );
        lead.cancel_pending_transitions();
        assert!(lead.wardrobe_pending.lock().unwrap().is_none());
        assert!(lead.wardrobe_raw_state.lock().unwrap().entry.is_none());
        assert!(!lead
            .wardrobe_sync_needed
            .load(std::sync::atomic::Ordering::Relaxed));
        assert!(lead.game_outfit_history.lock().unwrap().entries.is_empty());
    }

    #[test]
    fn startup_wardrobe_navigation_records_are_kept_off_the_ped() {
        let lead = Lead::new(0, "test", 0x1234);
        let w = 0x44e2_1c90;
        *lead.merge_base.lock().unwrap() = vec![(0xda41_b1ae, w)];
        *lead.merge_appearance.lock().unwrap() = vec![(0x4ede_6da6, w)];
        *lead.startup_settle_due.lock().unwrap() =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(1));

        let first = vec![(0xda41_b1ae, w), (0xdead_beef, w)];
        let second = vec![(0xda41_b1ae, w), (0xdead_beef, w), (0xdead_cafe, w)];
        let third = vec![(0xda41_b1ae, w), (0xdead_face, w)];
        assert!(lead.hold_wardrobe_entry_record(&first));
        assert!(lead.hold_wardrobe_entry_record(&second));
        assert!(
            !lead.hold_wardrobe_entry_record(&third),
            "the guard is exactly two records and must expire before a real saved outfit"
        );
        assert!(lead.startup_settle_due.lock().unwrap().is_none());

        let state = lead.wardrobe_raw_state.lock().unwrap();
        assert_eq!(state.entry_pieces.as_deref(), Some(first.as_slice()));
        assert_eq!(state.previous_pieces.as_deref(), Some(second.as_slice()));
        assert_eq!(state.entry_guard_left, 0);
        assert!(state.entry_guard_until.is_none());
    }

    #[test]
    fn panel_entry_sync_keeps_the_world_outfit_through_both_wardrobe_pages() {
        let lead = Lead::new(0, "test", 0x1234);
        let w = 0x44e2_1c90;
        *lead.merge_base.lock().unwrap() = vec![(0xda41_b1ae, w)];
        *lead.merge_appearance.lock().unwrap() = vec![(0x4ede_6da6, w)];
        lead.mark_wardrobe_sync_needed();

        let wardrobe_page = vec![(0xda41_b1ae, w), (0xdead_beef, w)];
        let clothing_page = vec![(0xda41_b1ae, w), (0xdead_beef, w), (0xdead_cafe, w)];
        let first_choice = vec![(0xda41_b1ae, w), (0xdead_face, w)];

        assert!(
            lead.hold_wardrobe_entry_record(&wardrobe_page),
            "the native wardrobe page must not replace the outfit already visible in the world"
        );
        assert!(
            lead.hold_wardrobe_entry_record(&clothing_page),
            "the clothing selection page is the second automatic navigation record"
        );
        assert!(
            !lead.hold_wardrobe_entry_record(&first_choice),
            "the first later Apply remains authoritative"
        );
        assert!(
            lead.wardrobe_sync_needed.load(Relaxed),
            "navigation suppression must not consume the marker needed for the real body-less Apply"
        );
    }

    #[test]
    fn a_fresh_panel_native_look_wins_over_a_stale_wardrobe_fallback() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let stale = 0x42_0000;
        let chosen = 0x43_0000;
        lead.merge_current.store(stale, Relaxed);
        lead.remember_explicit_native_look_at(chosen, std::time::Instant::now());

        assert_eq!(lead.current_explicit_native_look(), Some(chosen));
        assert_ne!(lead.current_explicit_native_look(), Some(stale));

        lead.begin_explicit_outfit_action();
        assert_eq!(
            lead.current_explicit_native_look(),
            None,
            "a newer outfit action must release the previous native-look ownership"
        );
    }

    #[test]
    fn an_expired_or_old_generation_panel_native_look_is_not_reused() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let expired = 0x44_0000;
        let now = std::time::Instant::now();
        lead.remember_explicit_native_look_at(
            expired,
            now - super::EXPLICIT_NATIVE_LOOK_TTL - std::time::Duration::from_millis(1),
        );
        assert_eq!(lead.current_explicit_native_look(), None);

        let old_generation = 0x45_0000;
        lead.remember_explicit_native_look_at(old_generation, now);
        lead.model_generation.fetch_add(1, Relaxed);
        assert_eq!(lead.current_explicit_native_look(), None);
    }

    #[test]
    fn an_external_outfit_echo_does_not_release_a_fresh_panel_native_look() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let chosen = 0x46_0000;
        lead.remember_explicit_native_look(chosen);

        lead.cancel_delayed_applications_for_game_request(false);

        assert_eq!(
            lead.current_explicit_native_look(),
            Some(chosen),
            "the stale wardrobe echo which triggered this cleanup must not disable its own repair"
        );
    }

    #[test]
    fn entering_the_native_wardrobe_cancels_the_stale_startup_default_rebuild() {
        let lead = Lead::new(0, "test", 0x1234);
        *lead.startup_settle_due.lock().unwrap() =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
        lead.startup_default_pending.store(true, Relaxed);

        lead.cancel_delayed_applications_for_game_request(true);

        assert!(
            lead.startup_settle_due.lock().unwrap().is_none(),
            "a real wardrobe entry supersedes the startup rebuild that was still waiting"
        );
        assert!(
            !lead.startup_default_pending.load(Relaxed),
            "a real wardrobe entry also ends the saved-default handoff"
        );
        let state = lead.wardrobe_raw_state.lock().unwrap();
        assert_eq!(state.entry_guard_left, super::WARDROBE_ENTRY_GUARD_RECORDS);
        assert!(state.entry_guard_until.is_some());
    }

    #[test]
    fn cached_model_runtime_restores_player_appearance_without_absorbing_it_into_baseline() {
        let w = 0x44e2_1c90;
        let baseline = vec![(MODEL_EYEWEAR[0], w), (0x4ede_6da6, w)];
        let mut appearance = baseline.clone();
        let new_glasses = (MODEL_EYEWEAR[1], w);
        let new_hair = (0x4f8b_73eb, w);
        appearance.push(new_glasses);
        appearance.push(new_hair);
        let mut pieces = baseline.clone();
        pieces.push((0xda41_b1ae, w));
        pieces.extend(appearance.iter().copied());
        let cached = LiveModelComposition {
            id: "mandy".to_string(),
            look: 0x1_0000,
            model_look: 0x2_0000,
            model_number: 3853,
            model_outfit: 0,
            model_archive_filed: 0xd7c0_cdff,
            outfit_filed: 0xd7c0_ce00,
            pieces,
            base: vec![(0xda41_b1ae, w)],
            model_baseline: baseline.clone(),
            appearance: appearance.clone(),
        };
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.install_cached_live_model_runtime(&cached);
        assert_eq!(*lead.model_appearance.lock().unwrap(), baseline);
        assert_eq!(*lead.merge_appearance.lock().unwrap(), appearance);
        let owned = lead.game_outfit_appearance.lock().unwrap().clone();
        assert!(owned.contains(&new_glasses));
        assert!(owned.contains(&new_hair));
        assert!(!owned.contains(&(MODEL_EYEWEAR[0], w)));
        assert!(!owned.contains(&(0x4ede_6da6, w)));
        assert_eq!(
            lead.merge_current
                .load(std::sync::atomic::Ordering::Relaxed),
            0x1_0000
        );
    }

    #[test]
    fn cached_model_identity_uses_the_archive_filed_not_the_outfit_filed() {
        let cached = LiveModelComposition {
            id: "lucia".to_string(),
            look: 0x1_0000,
            model_look: 0x2_0000,
            model_number: 1,
            model_outfit: 0,
            model_archive_filed: 0xaaaa_bbbb,
            outfit_filed: 0xcccc_dddd,
            pieces: vec![(0xda41_b1ae, 1)],
            base: vec![(0xda41_b1ae, 1)],
            model_baseline: vec![(0x4ede_6da6, 1)],
            appearance: vec![(0x4ede_6da6, 1)],
        };

        assert!(super::live_model_archive_matches(&cached, 0xaaaa_bbbb));
        assert!(
            !super::live_model_archive_matches(&cached, cached.outfit_filed),
            "a stored outfit hash must not invalidate an otherwise resident model archive"
        );
        assert!(!super::live_model_archive_matches(&cached, 0));
    }

    #[test]
    fn a_cached_identity_is_not_published_when_its_model_cannot_be_resolved() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.look.store(0x12_3400, Relaxed);
        lead.body_look.store(0x56_7800, Relaxed);
        let cached = LiveModelComposition {
            id: "missing-model".to_string(),
            look: 0x1_0000,
            model_look: 0x2_0000,
            model_number: 1,
            model_outfit: 0,
            model_archive_filed: 0xaaaa_bbbb,
            outfit_filed: 0xaaaa_bbbb,
            pieces: vec![(0xda41_b1ae, 1)],
            base: vec![(0xda41_b1ae, 1)],
            model_baseline: vec![(0x4ede_6da6, 1)],
            appearance: vec![(0x4ede_6da6, 1)],
        };

        assert!(!lead.adopt_cached_live_model_identity(
            "missing-model",
            &cached,
            lead.model_generation_now(),
            lead.outfit_generation_now(),
        ));
        assert_eq!(lead.look.load(Relaxed), 0x12_3400);
        assert_eq!(lead.body_look.load(Relaxed), 0x56_7800);
    }

    #[test]
    fn a_superseded_cached_identity_is_never_published() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.look.store(0x12_3400, Relaxed);
        lead.body_look.store(0x56_7800, Relaxed);
        lead.filed.store(0x90_ab00, Relaxed);
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();
        let cached = LiveModelComposition {
            id: "missing-model".to_string(),
            look: 0x1_0000,
            model_look: 0x2_0000,
            model_number: 1,
            model_outfit: 0,
            model_archive_filed: 0xaaaa_bbbb,
            outfit_filed: 0xaaaa_bbbb,
            pieces: vec![(0xda41_b1ae, 1)],
            base: vec![(0xda41_b1ae, 1)],
            model_baseline: vec![(0x4ede_6da6, 1)],
            appearance: vec![(0x4ede_6da6, 1)],
        };
        lead.advance_outfit_generation();

        assert!(!lead.adopt_cached_live_model_identity(
            "missing-model",
            &cached,
            model_generation,
            outfit_generation,
        ));
        assert_eq!(lead.look.load(Relaxed), 0x12_3400);
        assert_eq!(lead.body_look.load(Relaxed), 0x56_7800);
        assert_eq!(lead.filed.load(Relaxed), 0x90_ab00);
    }

    #[test]
    fn wardrobe_warmup_survives_an_exact_echo_and_wear_but_not_another_candidate() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let record = [0x17u8; 16];
        let pieces = [(0x00f9_06ae, 1)];
        let plan = wardrobe_warm_test_plan();
        let now = std::time::Instant::now();
        lead.queue_wardrobe_request(1, 2, &pieces, record.as_ptr() as u64);
        {
            let mut slot = lead.wardrobe_pending.lock().unwrap();
            let pending = slot.as_mut().unwrap();
            pending.first_seen = now - super::WARDROBE_PREVIEW_WARM_IDLE;
            pending.candidate_changed_at = pending.first_seen;
            assert!(pending.may_warm(now));
            pending.warmup =
                super::WardrobeWarmup::Ready(super::WardrobeWarmKey::new(pending, &plan));
            assert!(!pending.may_warm(now));
        }
        let mut echoed = record;
        echoed[15] = 99; // Unused record padding is not a change of clothes.
        lead.queue_wardrobe_request(1, 2, &pieces, echoed.as_ptr() as u64);
        lead.record_wardrobe_confirm();
        {
            let slot = lead.wardrobe_pending.lock().unwrap();
            let pending = slot.as_ref().unwrap();
            assert!(pending.confirmed_at.is_some());
            assert!(pending.due <= std::time::Instant::now());
            assert!(matches!(pending.warmup, super::WardrobeWarmup::Ready(_)));
            assert!(
                pending.composed_look.is_none(),
                "preparation is not a commit"
            );
        }
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());
        lead.queue_wardrobe_request(1, 2, &[(0x00f9_06ae, 2)], echoed.as_ptr() as u64);
        let slot = lead.wardrobe_pending.lock().unwrap();
        assert!(matches!(
            slot.as_ref().unwrap().warmup,
            super::WardrobeWarmup::Untried
        ));
    }

    fn wardrobe_warm_test_plan() -> super::OutfitPatchPlan {
        let base = vec![(0xda41_b1ae, 1), (0x9342_c964, 1)];
        let appearance = vec![(0x4ede_6da6, 1)];
        let clothing = vec![(0xa285_e721, 1)];
        super::OutfitPatchPlan {
            all: base
                .iter()
                .chain(&appearance)
                .chain(&clothing)
                .copied()
                .collect(),
            base,
            appearance,
            applied: super::AppliedOutfitPatch {
                added: clothing.clone(),
                ..Default::default()
            },
            clothing,
            owned_candidates: Vec::new(),
            replace_model_order: false,
            replaced_tail: 0,
            filed: 0x1234,
            version: 5,
        }
    }

    #[test]
    fn wardrobe_warmup_rejects_a_changed_base_archive_or_incomplete_result() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let record = [0x17u8; 16];
        lead.queue_wardrobe_request(3, 4, &[(0x00f9_06ae, 1)], record.as_ptr() as u64);
        let pending = lead.wardrobe_pending.lock().unwrap().clone().unwrap();
        let mut plan = wardrobe_warm_test_plan();
        let key = super::WardrobeWarmKey::new(&pending, &plan);
        assert!(key.matches(pending.generation, &plan));
        assert!(plan.accepts(&plan.all));
        assert!(
            !plan.accepts(&plan.all[1..]),
            "missing selected model layers"
        );
        assert!(
            !plan.accepts(&plan.all[..plan.all.len() - 1]),
            "missing requested item"
        );
        assert!(!key.matches(pending.generation.wrapping_add(1), &plan));
        plan.filed ^= 1;
        assert!(!key.matches(pending.generation, &plan));
        plan.filed ^= 1;
        plan.all[2].1 ^= 1; // Current hair changed while the outfit was being prepared.
        assert!(!key.matches(pending.generation, &plan));
        lead.reset_session_runtime();
        assert!(!lead.has_pending_wardrobe_request());
        assert!(!key.matches(lead.model_generation_now(), &wardrobe_warm_test_plan()));
    }

    #[test]
    fn wardrobe_warmup_never_promotes_a_reclaimed_or_replaced_game_state() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let identity = [0x11; 16];
        let state = super::MergeState {
            state: 1,
            look: Box::new(identity),
            wardrobe_speculative: true,
        };
        let look = state.look_ptr();
        lead.merge_states.lock().unwrap().push(state);
        assert_eq!(lead.wardrobe_composition_identity(look), Some(identity));
        assert!(!lead.promote_wardrobe_composition(look, [0x22; 16]));
        assert!(lead.pending_outfit_commit.lock().unwrap().is_none());
        assert!(lead.promote_wardrobe_composition(look, identity));
        assert_eq!(lead.wardrobe_composition_identity(look), None);
        assert_eq!(lead.merge_current.load(Relaxed), 0);

        lead.merge_states.lock().unwrap().clear();
        assert!(!lead.promote_wardrobe_composition(look, identity));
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
        let first_due = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .as_ref()
            .expect("first wardrobe request queued")
            .due;
        let first_seen = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .as_ref()
            .expect("first wardrobe request queued")
            .first_seen;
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
        assert_eq!(pending.first_pieces.len(), 1);
        assert_eq!(pending.pieces.len(), 2);
        assert_eq!(
            pending.due, first_due,
            "later stages must not postpone the first click's settle deadline"
        );
        assert_eq!(
            pending.first_seen, first_seen,
            "later stages must remain part of the same preview/Apply candidate"
        );
        assert!(first_due >= before + WARDROBE_REQUEST_SETTLE_DELAY);

        let retry_due = before + std::time::Duration::from_millis(25);
        {
            let mut queued = lead.wardrobe_pending.lock().unwrap();
            let queued = queued.as_mut().expect("request still queued");
            queued.attempts = super::ORIGINAL_CLOTHES_RETRIES - 2;
            queued.due = retry_due;
        }
        lead.queue_wardrobe_request(
            0x3333,
            0xcccc,
            &[(0x00f9_06ae, w), (0xf7b4_7268, w)],
            look_ptr,
        );
        let pending = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .clone()
            .expect("replacement request queued");
        assert_eq!(
            pending.due, retry_due,
            "a replacement request after a failed composition must keep its retry deadline"
        );
        assert_eq!(pending.attempts, super::ORIGINAL_CLOTHES_RETRIES);

        {
            let mut queued = lead.wardrobe_pending.lock().unwrap();
            queued.as_mut().unwrap().composed_look = Some(0x66_0000);
        }
        lead.queue_wardrobe_request(
            0x4444,
            0xdddd,
            &[(0x00f9_06ae, w), (0x283d_ec85, w), (0xf7b4_7268, w)],
            look_ptr,
        );
        let pending = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .clone()
            .expect("new latest stage queued");
        assert_eq!(
            pending.composed_look, None,
            "a changed native wardrobe stage must not reuse the previous stage's composed look"
        );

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

    #[test]
    fn a_shorter_native_echo_cannot_erase_the_complete_same_burst_outfit() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = [0x28u8; 16];
        let complete = vec![
            (0xa285_e721, 0x44e2_1c90),
            (0x5d85_91e7, 0x0ca9_532a),
            (0x7cdc_6b56, 0x1e2f_0834),
            (0x283d_ec85, 0x44e2_1c90),
        ];
        let partial = complete[..2].to_vec();

        lead.queue_wardrobe_request(0x1111, 0xaaaa, &complete, look.as_ptr() as u64);
        let first_seen = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .as_ref()
            .expect("complete record queued")
            .first_seen;
        lead.record_wardrobe_confirm();
        lead.queue_wardrobe_request(0x2222, 0xbbbb, &partial, look.as_ptr() as u64);
        assert_eq!(
            lead.wardrobe_pending
                .lock()
                .unwrap()
                .as_ref()
                .expect("same burst remains queued")
                .pieces,
            complete,
            "a shorter internal echo must not remove the complete outfit"
        );

        *lead.wardrobe_confirm_at.lock().unwrap() =
            Some(first_seen + std::time::Duration::from_millis(100));
        lead.queue_wardrobe_request(0x3333, 0xcccc, &partial, look.as_ptr() as u64);
        assert_eq!(
            lead.wardrobe_pending
                .lock()
                .unwrap()
                .as_ref()
                .expect("new confirmation remains queued")
                .pieces,
            partial,
            "a new physical confirmation may deliberately select fewer clothes"
        );
    }

    #[test]
    fn strict_subset_detection_keeps_changed_and_equal_size_garments() {
        let complete = vec![(0x1000, 1), (0x2000, 1), (0x3000, 2)];
        assert!(wardrobe_pieces_are_strict_subset(
            &[(0x1000, 1), (0x2000, 1)],
            &complete
        ));
        assert!(!wardrobe_pieces_are_strict_subset(&complete, &complete));
        assert!(!wardrobe_pieces_are_strict_subset(
            &[(0x1000, 1), (0x4000, 2)],
            &complete
        ));
    }

    #[test]
    fn wardrobe_navigation_requires_an_explicit_wear_for_each_selection() {
        let first_seen = std::time::Instant::now();
        assert!(!wardrobe_confirm_matches(
            first_seen,
            first_seen - WARDROBE_CONFIRM_LEAD - std::time::Duration::from_millis(1)
        ));
        assert!(!wardrobe_confirm_matches(
            first_seen,
            first_seen - WARDROBE_CONFIRM_LEAD + std::time::Duration::from_millis(1)
        ));
        assert!(wardrobe_confirm_matches(first_seen, first_seen));
        assert!(wardrobe_confirm_matches(
            first_seen,
            first_seen + std::time::Duration::from_millis(200)
        ));
        assert!(wardrobe_confirm_matches(
            first_seen,
            first_seen - WARDROBE_CONFIRM_ECHO_GRACE + std::time::Duration::from_millis(1)
        ));
        assert!(!wardrobe_confirm_matches(
            first_seen,
            first_seen - WARDROBE_CONFIRM_ECHO_GRACE - std::time::Duration::from_millis(1)
        ));
        assert!(!wardrobe_record_may_commit(false, false));
        assert!(wardrobe_record_may_commit(true, false));
        assert!(!wardrobe_record_may_commit(false, true));
    }

    #[test]
    fn a_stale_apply_does_not_confirm_a_later_single_accessory() {
        let w = 0x44e2_1c90;
        let body = (0xda41_b1ae, w);
        let previous = vec![
            body,
            (MODEL_EYEWEAR[0], w),
            (0x4ede_6da6, w),
            (0x00f9_06ae, w),
        ];
        let current = vec![
            body,
            (MODEL_EYEWEAR[1], w),
            (0x4ede_6da6, w),
            (0x00f9_06ae, w),
        ];
        assert!(wardrobe_record_is_small_item_change(
            &previous,
            &current,
            "mandy",
            &[]
        ));

        let first_seen = std::time::Instant::now();
        let wear = first_seen - std::time::Duration::from_millis(2654);
        assert_eq!(WARDROBE_SMALL_ITEM_CONFIRM_LEAD, WARDROBE_CONFIRM_LEAD);
        assert!(!wardrobe_confirm_matches(first_seen, wear));
        assert!(!wardrobe_confirm_matches_with_lead(
            first_seen,
            wear,
            WARDROBE_SMALL_ITEM_CONFIRM_LEAD
        ));
        assert!(!wardrobe_confirm_matches_with_lead(
            first_seen,
            first_seen - WARDROBE_SMALL_ITEM_CONFIRM_LEAD - std::time::Duration::from_millis(1),
            WARDROBE_SMALL_ITEM_CONFIRM_LEAD
        ));
    }

    #[test]
    fn a_complete_saved_outfit_does_not_use_the_accessory_window() {
        let w = 0x44e2_1c90;
        let previous = vec![(0xda41_b1ae, w), (0x00f9_06ae, w), (0x2bef_8f94, w)];
        let current = vec![
            (0xda41_b1ae, w),
            (0xeaba_8bc0, w),
            (0xf7b4_7268, w),
            (0x2905_7d56, w),
        ];
        assert!(!wardrobe_record_is_small_item_change(
            &previous,
            &current,
            "mandy",
            &[]
        ));
    }

    #[test]
    fn quick_click_is_seen_from_get_async_key_state_low_bit() {
        assert!(super::key_pressed_or_pressed_since(0x8000u16 as i16));
        assert!(super::key_pressed_or_pressed_since(0x0001));
        assert!(super::key_pressed_or_pressed_since(0x8001u16 as i16));
        assert!(!super::key_pressed_or_pressed_since(0));
    }

    #[test]
    fn larp_x_binding_enables_keyboard_x_and_space_as_apply_keys() {
        let keys = super::wardrobe_apply_keys_from_bindings("X = Space, X\nA = Shift, Enter\n");
        assert!(keys.contains(&super::VK_SPACE_I));
        assert!(keys.contains(&super::VK_X_I));
        assert_eq!(
            super::binding_virtual_key("Mouse1"),
            Some(super::VK_LBUTTON_I)
        );
        assert_eq!(super::binding_virtual_key("F"), Some(0x46));
        assert_eq!(super::binding_virtual_key("not-a-key"), None);
    }

    #[test]
    fn unknown_kind_one_layers_are_left_to_the_game() {
        let w = 0x44e2_1c90;
        assert!(known_kind_one_component(MODEL_EYEWEAR[0]));
        assert!(is_guest_garment(0x0505_c0fb));
        assert!(known_kind_one_component(0x4f8b_73eb));
        assert!(!known_kind_one_component(0x1357_2468));
        assert!(!known_kind_one_component(w));
    }

    #[test]
    fn an_inspected_wardrobe_preview_waits_for_a_late_apply() {
        assert!(wardrobe_unconfirmed_preview_waits(
            false,
            std::time::Duration::from_secs(2)
        ));
        assert!(!wardrobe_unconfirmed_preview_waits(
            true,
            std::time::Duration::from_secs(2)
        ));
        assert!(!wardrobe_unconfirmed_preview_waits(
            false,
            WARDROBE_PREVIEW_TTL
        ));
    }

    #[test]
    fn original_clothes_keep_mandy_vicki_and_bailey_complete_bodies() {
        let w = 0x44e2_1c90;
        let cases: [(&str, &[(u32, u32)]); 3] = [
            (
                "mandy",
                &[
                    (0xda41_b1ae, w),
                    (0x9342_c964, w),
                    (0x9a20_772d, w),
                    (0x806b_7d17, w),
                    (0x2d33_8191, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                ],
            ),
            (
                "vicki",
                &[
                    (0x0e90_6361, w),
                    (0x322b_75c7, w),
                    (0x9a20_772d, w),
                    (0xd8e9_5667, w),
                    (0xe76e_e9cc, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                ],
            ),
            (
                "bailey",
                &[
                    (0x098b_b855, w),
                    (0x2638_f118, w),
                    (0x3ece_9d7b, w),
                    (0x9a20_772d, w),
                    (0xcd13_a1a6, w),
                    (SHARED_BODY_SKIN_LAYER, w),
                ],
            ),
        ];
        let original_record = vec![
            (0x4110_2f7b, w),
            (0xe675_6d72, w),
            (0x5d6a_4f8c, w),
            (0x6440_87ce, w),
        ];

        for (selected_id, identity) in cases {
            let (base, appearance, _) = split_guest_layers_for_character(identity, selected_id);
            let presentation = identity.to_vec();
            let wearable = original_outfit_layers(&original_record, &presentation, &[]);
            let merged = merge_inherited_model_order(identity, &base, &appearance, &wearable);

            assert!(
                selected_model_identity_complete(&merged, selected_id),
                "{selected_id} lost its own head/body while an original Lucia outfit was applied"
            );
            assert_eq!(
                wearable, original_record,
                "{selected_id} must receive the requested original garments"
            );
        }
    }

    #[test]
    fn one_wear_confirm_is_consumed_by_one_wardrobe_burst() {
        let lead = Lead::new(0, "test", 0x1234);
        lead.record_wardrobe_confirm();
        let first_seen = lead
            .wardrobe_confirm_at()
            .expect("the physical Wear edge was recorded");

        lead.consume_wardrobe_confirm_with_lead(first_seen, WARDROBE_CONFIRM_LEAD);

        assert!(
            lead.wardrobe_confirm_at().is_none(),
            "the same click must not confirm later wardrobe stages after this burst commits"
        );
    }

    #[test]
    fn apply_after_inspecting_a_preview_binds_it_without_waiting_for_another_game_record() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = [0x2bu8; 16];
        let pieces = vec![(0xe043_fc8f, 0x44e2_1c90), (0xf7b4_7268, 0x0ca9_532a)];
        lead.queue_wardrobe_request(0x1111, 0xaaaa, &pieces, look.as_ptr() as u64);
        {
            let mut pending = lead.wardrobe_pending.lock().unwrap();
            let pending = pending.as_mut().expect("native preview queued");
            pending.first_seen = std::time::Instant::now() - std::time::Duration::from_secs(7);
            pending.due = std::time::Instant::now() + super::WARDROBE_PREVIEW_REPOLL;
        }

        lead.record_wardrobe_confirm();

        let pending = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .clone()
            .expect("confirmed native preview remains queued");
        assert!(pending.due <= std::time::Instant::now());
        assert!(pending.confirmed_at.is_some());
        assert!(pending.last_deferred_confirm.is_some());
        assert!(
            wardrobe_confirm_matches_with_lead(
                pending.first_seen,
                pending.confirmed_at.unwrap(),
                WARDROBE_CONFIRM_LEAD,
            ),
            "one Apply press after inspecting a preview must bind to that preview"
        );
    }

    #[test]
    fn a_followup_click_survives_the_stage_it_arrived_under() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = [0x29u8; 16];
        let pieces = vec![(0xe043_fc8f, 0x44e2_1c90), (0xf7b4_7268, 0x0ca9_532a)];
        lead.queue_wardrobe_request(0x1111, 0xaaaa, &pieces, look.as_ptr() as u64);
        let old_confirm = std::time::Instant::now() - std::time::Duration::from_secs(1);
        {
            let mut pending = lead.wardrobe_pending.lock().unwrap();
            let pending = pending.as_mut().expect("queued request");
            pending.confirmed = true;
            pending.confirmed_at = Some(old_confirm);
        }

        lead.record_wardrobe_confirm();
        let new_confirm = lead
            .wardrobe_confirm_at()
            .expect("follow-up click recorded");
        assert_ne!(old_confirm, new_confirm);
        assert!(lead.wardrobe_confirm_extended.load(Relaxed));

        lead.consume_wardrobe_confirmation_at(Some(old_confirm), std::time::Duration::ZERO);
        assert_eq!(
            lead.wardrobe_confirm_at(),
            Some(new_confirm),
            "completing the old retrying stage must not consume the newer Apply click"
        );
        lead.consume_wardrobe_confirmation_at(Some(new_confirm), std::time::Duration::ZERO);
        assert!(lead.wardrobe_confirm_at().is_none());
    }

    #[test]
    fn explicit_wear_is_immediate_and_supersedes_old_retries() {
        let lead = Lead::new(0, "test", 0x1234);
        let look = [0x2au8; 16];
        let pieces = vec![(0xe043_fc8f, 0x44e2_1c90), (0xf7b4_7268, 0x0ca9_532a)];
        lead.queue_wardrobe_request(0x1111, 0xaaaa, &pieces, look.as_ptr() as u64);
        assert!(lead.queue_original_clothes_retry(0x2222, 0xbbbb, &pieces, false));
        {
            let mut pending = lead.wardrobe_pending.lock().unwrap();
            let pending = pending.as_mut().expect("wardrobe preview queued");
            pending.due = std::time::Instant::now() + std::time::Duration::from_secs(1);
            pending.attempts = 1;
        }
        let old_outfit_generation = lead.outfit_generation_now();

        let before = std::time::Instant::now();
        lead.record_wardrobe_confirm();
        let after = std::time::Instant::now();
        let pending = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .clone()
            .expect("confirmed wardrobe request remains queued");
        assert!(
            pending.due >= before && pending.due <= after,
            "explicit Wear must be due immediately instead of waiting for the preview settle window"
        );
        assert_eq!(pending.attempts, super::ORIGINAL_CLOTHES_RETRIES);
        assert!(
            pending.outfit_generation > old_outfit_generation,
            "explicit Wear must invalidate older in-flight work and adopt the new generation"
        );
        assert!(
            lead.original_clothes_redo.lock().unwrap().is_none(),
            "the newer explicit Wear must cancel an older original-outfit retry"
        );
        assert!(
            lead.merge_redo.lock().unwrap().is_none(),
            "the newer explicit Wear must cancel an older delayed application"
        );
    }

    #[test]
    fn one_click_applies_its_followup_burst_stage_without_another_click() {
        let lead = Lead::new(0, "test", 0x1234);
        let first_look = [0x2bu8; 16];
        let final_look = [0x2cu8; 16];
        let preview = vec![(0xe043_fc8f, 0x44e2_1c90), (0x7b3d_17b9, 0x44e2_1c90)];
        let final_stage = vec![
            (0xe043_fc8f, 0x44e2_1c90),
            (0x7b3d_17b9, 0x44e2_1c90),
            (0x2532_6fd9, 0x44e2_1c90),
        ];

        lead.queue_wardrobe_request(0x1111, 0xaaaa, &preview, first_look.as_ptr() as u64);
        lead.record_wardrobe_confirm();
        let first = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .take()
            .expect("confirmed preview is queued");
        assert!(first.due <= std::time::Instant::now());
        let burst = lead.wardrobe_confirmation_lead(&first.pieces);
        lead.consume_wardrobe_confirmation_at(first.confirmed_at, burst);
        assert!(
            lead.wardrobe_confirm_at().is_some(),
            "the click must remain bound to its short native Apply burst"
        );

        let before = std::time::Instant::now();
        lead.queue_wardrobe_request(0x2222, 0xbbbb, &final_stage, final_look.as_ptr() as u64);
        let after = std::time::Instant::now();
        let next = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .clone()
            .expect("final burst stage is queued");
        assert!(next.confirmed_at.is_some());
        assert!(
            next.due >= before && next.due <= after,
            "the final layer must also apply immediately without waiting for a second Apply click"
        );

        *lead.wardrobe_burst_until.lock().unwrap() =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(1));
        assert!(
            lead.wardrobe_confirm_at().is_none(),
            "the inherited confirmation must expire after its bounded burst"
        );
    }

    #[test]
    fn a_stale_apply_does_not_confirm_a_delayed_stage() {
        let first_seen = std::time::Instant::now();
        let confirm_at = first_seen - std::time::Duration::from_millis(10_206);
        assert_eq!(WARDROBE_DELAYED_STAGE_CONFIRM_LEAD, WARDROBE_CONFIRM_LEAD);
        assert!(!wardrobe_confirm_matches_with_lead(
            first_seen,
            confirm_at,
            WARDROBE_CONFIRM_LEAD
        ));
        assert!(!wardrobe_confirm_matches_with_lead(
            first_seen,
            confirm_at,
            WARDROBE_DELAYED_STAGE_CONFIRM_LEAD
        ));
        assert!(!wardrobe_confirm_matches_with_lead(
            first_seen,
            first_seen - WARDROBE_DELAYED_STAGE_CONFIRM_LEAD - std::time::Duration::from_millis(1),
            WARDROBE_DELAYED_STAGE_CONFIRM_LEAD
        ));

        let lead = Lead::new(0, "test", 0x1234);
        lead.wardrobe_confirm_extended.store(true, Relaxed);
        assert_eq!(
            lead.wardrobe_confirmation_lead(&[]),
            WARDROBE_DELAYED_STAGE_CONFIRM_LEAD
        );
    }

    #[test]
    fn a_complete_model_body_does_not_turn_a_single_jacket_into_a_complete_outfit() {
        let w = 0x44e2_1c90;
        let presentation = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
        ];
        let jacket = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (0x315c_9c28, w), // decoded biker jacket from the 2026-12-18 exit echo
        ];
        let mut outfit = jacket.clone();
        outfit.extend([(0x00f9_06ae, w), (0x283d_ec85, w)]);

        let jacket_layers = raw_wardrobe_layers(&jacket, &presentation);
        let outfit_layers = raw_wardrobe_layers(&outfit, &presentation);
        assert!(!wardrobe_layers_hold_complete_outfit(&jacket_layers));
        assert!(wardrobe_layers_hold_complete_outfit(&outfit_layers));
        let jacket_has_complete_body =
            incoming_is_complete_selected_body(&jacket, &presentation, "mandy", false);
        let outfit_has_complete_body =
            incoming_is_complete_selected_body(&outfit, &presentation, "mandy", false);
        assert!(jacket_has_complete_body);
        assert!(outfit_has_complete_body);
        assert!(!wardrobe_record_may_commit(
            false,
            jacket_has_complete_body && wardrobe_layers_hold_complete_outfit(&jacket_layers)
        ));
        assert!(!wardrobe_record_may_commit(
            false,
            outfit_has_complete_body && wardrobe_layers_hold_complete_outfit(&outfit_layers)
        ));
        assert!(wardrobe_record_may_commit(true, false));
    }

    #[test]
    fn wardrobe_retry_preserves_the_exact_composed_look() {
        let lead = Lead::new(0, "test", 0x1234);
        let source = [0x23u8; 16];
        lead.queue_wardrobe_request(
            0x1111,
            0xaaaa,
            &[(0x00f9_06ae, 0x44e2_1c90)],
            source.as_ptr() as u64,
        );
        let mut pending = lead
            .wardrobe_pending
            .lock()
            .unwrap()
            .take()
            .expect("wardrobe transaction");
        let composed = 0x67_0000;
        pending.composed_look = Some(composed);

        lead.requeue_wardrobe_request(pending, super::WARDROBE_FILE_BIND_RETRY_DELAY);

        assert_eq!(
            lead.wardrobe_pending
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|pending| pending.composed_look),
            Some(composed),
            "the first failed bind must be retried without recomposing the character"
        );
    }

    #[test]
    fn visible_current_layers_win_over_the_model_source_outfit() {
        let w = 0x44e2_1c90;
        let base = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0xadb2_06b7, w),
            (0x9a20_772d, w),
        ];
        let source_top = (0xa285_e721, w);
        let worn_top = (0x62d2_e13b, w);
        let mut visible = base.clone();
        visible.push(worn_top);
        let lead = Lead::new(0, "test", MANDY_KEY);
        *lead.wearing_pieces.lock().unwrap() = visible.clone();

        let selected = lead
            .current_visible_pieces_for_model("mandy", &base)
            .expect("the visible outfit carries Mandy's complete body");
        assert_eq!(selected, visible);
        assert!(selected.contains(&worn_top));
        assert!(!selected.contains(&source_top));

        let other_model_base = vec![(0x1234_5678, w)];
        assert!(lead
            .current_visible_pieces_for_model("vicki", &other_model_base)
            .is_none());
    }

    #[test]
    fn visible_patch_owner_keeps_the_matching_look_identity() {
        let w = 0x44e2_1c90;
        let visible_pieces = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0xadb2_06b7, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (SHARED_BODY_SKIN_LAYER, w),
            (0x62d2_e13b, w),
        ];
        let lead = Lead::new(0, "test", MANDY_KEY);

        let mut visible_look = [0u8; 16];
        visible_look[..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        visible_look[4..8].copy_from_slice(&0xaabb_ccddu32.to_le_bytes());
        visible_look[8] = 3;
        *lead.visible_outfit.lock().unwrap() = Some(super::VisibleOutfitRecord {
            look: visible_look,
            pieces: visible_pieces.clone(),
        });

        let owner = lead
            .visible_patch_owner()
            .expect("the visible outfit has Mandy's complete body");
        assert_eq!(owner.pieces, visible_pieces);
        assert_eq!(
            owner.look.as_ref().map(filed_from_look_identity),
            Some(0xaabb_ccdd)
        );
    }

    #[test]
    fn native_outfit_shortcut_must_preserve_current_appearance() {
        let w = 0x44e2_1c90;
        let clothing = vec![(0xa285_e721, w), (0x5d85_91e7, 0x0ca9_532a)];
        let appearance = vec![(0x4ede_6da6, w), (0x5821_a41a, w), (MODEL_EYEWEAR[0], w)];
        let mut native = vec![
            (0xda41_b1ae, w),
            (0x9342_c964, w),
            (0x9a20_772d, w),
            (0x806b_7d17, w),
            (0x2d33_8191, w),
            (SHARED_BODY_SKIN_LAYER, w),
        ];
        native.extend(clothing.iter().copied());
        native.extend(appearance.iter().copied());
        assert!(native_look_matches(
            &native,
            &clothing,
            &appearance,
            "mandy"
        ));

        let changed_hair = vec![(0x4f8b_73eb, w), (MODEL_EYEWEAR[0], w)];
        assert!(!native_look_matches(
            &native,
            &clothing,
            &changed_hair,
            "mandy"
        ));
        let changed_clothes = vec![(0xa285_e721, w)];
        assert!(!native_look_matches(
            &native,
            &changed_clothes,
            &appearance,
            "mandy"
        ));
    }

    #[test]
    fn switching_models_preserves_the_target_cache_but_reclick_refreshes_it() {
        let w = 0x44e2_1c90;
        let cached = |id: &str| LiveModelComposition {
            id: id.to_string(),
            look: 0x1_0000,
            model_look: 0x2_0000,
            model_number: 3853,
            model_outfit: 0,
            model_archive_filed: 0xd7c0_cdff,
            outfit_filed: 0xd7c0_cdff,
            pieces: vec![(0xda41_b1ae, w)],
            base: vec![(0xda41_b1ae, w)],
            model_baseline: vec![(MODEL_EYEWEAR[0], w)],
            appearance: vec![(MODEL_EYEWEAR[0], w)],
        };
        let lead = Lead::new(0, "test", MANDY_KEY);
        {
            let mut live = lead.live_models.lock().unwrap();
            live.push(cached("mandy"));
            live.push(cached("vicki"));
        }
        *lead.live_model_id.lock().unwrap() = Some("mandy".to_string());
        lead.live_model_applied.store(true, Relaxed);

        lead.begin_live_model_application("vicki");
        assert!(lead
            .live_models
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.id == "vicki"));

        lead.begin_live_model_application("vicki");
        assert!(!lead
            .live_models
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.id == "vicki"));
        assert!(lead
            .live_models
            .lock()
            .unwrap()
            .iter()
            .any(|entry| entry.id == "mandy"));
    }

    #[test]
    fn switching_models_drops_old_look_snapshots_and_skin_markers() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        *lead.naked_back.lock().unwrap() = Some(Box::new([0x11; 16]));
        *lead.user_back.lock().unwrap() = Some(Box::new([0x22; 16]));
        lead.skin_state.store(0x1234, Relaxed);
        lead.skin_worn.store(true, Relaxed);
        lead.skin_made.store(true, Relaxed);
        lead.skin_retry.store(12, Relaxed);
        lead.body_repair_done.store(true, Relaxed);

        lead.begin_live_model_application("vicki");

        assert!(lead.naked_back.lock().unwrap().is_none());
        assert!(lead.user_back.lock().unwrap().is_none());
        assert!(!lead.skin_worn.load(Relaxed));
        assert!(!lead.skin_made.load(Relaxed));
        assert!(lead.skin_stale.load(Relaxed));
        assert_eq!(lead.skin_retry.load(Relaxed), 0);
        assert!(!lead.body_repair_done.load(Relaxed));
        assert_eq!(
            lead.skin_state.load(Relaxed),
            0x1234,
            "the old composer state remains recorded so base_skin can release it once"
        );
    }

    #[test]
    fn source_look_cache_reuses_its_pointer_and_is_released_on_session_reset() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let first = [0x11u8; 16];
        let second = [0x22u8; 16];
        let pointer = lead.stable_model_source_look("mandy", first).unwrap();
        assert_eq!(
            lead.stable_model_source_look("mandy", second).unwrap(),
            pointer
        );
        let mut stored = [0u8; 16];
        assert!(super::mem::bytes(pointer, &mut stored));
        assert_eq!(stored, second);
        let other = lead.stable_model_source_look("vicki", first).unwrap();
        assert_ne!(other, pointer);

        lead.reset_session_runtime();
        assert!(lead.model_source_looks.lock().unwrap().is_empty());
    }

    #[test]
    fn an_async_patch_fallback_never_returns_a_different_visible_look() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let pieces = vec![(0xda41_b1ae, 0x44e2_1c90)];
        let visible = Box::leak(Box::new([0u8; 16]));
        visible[..4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        visible[4..8].copy_from_slice(&0xaabb_ccddu32.to_le_bytes());
        visible[8] = 3;
        lead.remember_visible_outfit_record(visible.as_ptr() as usize, &pieces);
        lead.merge_current.store(visible.as_ptr() as usize, Relaxed);
        assert_eq!(
            lead.current_visible_fallback_look(),
            Some(visible.as_ptr() as u64)
        );

        let newer = Box::leak(Box::new([0u8; 16]));
        newer[..4].copy_from_slice(&0x5566_7788u32.to_le_bytes());
        newer[4..8].copy_from_slice(&0x99aa_bbccu32.to_le_bytes());
        newer[8] = 3;
        lead.remember_visible_outfit_record(newer.as_ptr() as usize, &pieces);
        assert_eq!(
            lead.current_visible_fallback_look(),
            None,
            "a stale merge_current must not replace the newer visible outfit after a failed patch"
        );
        assert_eq!(
            lead.rollback_look_for(0x77_0000),
            None,
            "a failed newer request must not roll back to an unverified merge_current pointer"
        );
    }

    #[test]
    fn runtime_commit_can_preserve_the_request_generation_after_composition() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();
        let commit = lead.runtime_commit_for(0x79_0000, model_generation, outfit_generation);

        lead.model_generation.fetch_add(1, Relaxed);
        lead.advance_outfit_generation();

        assert!(commit.model_generation != lead.model_generation_now());
        assert!(commit.outfit_generation != lead.outfit_generation_now());
        assert!(!lead.generations_are_current(commit.model_generation, commit.outfit_generation));
    }

    #[test]
    fn a_patch_cannot_adopt_a_newer_generation_when_its_retry_starts_late() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();
        let patch = OutfitPatch {
            added: vec![(0x9a93_3fc0, 0x44e2_1c90)],
            removed: Vec::new(),
            replace_tail: 0,
            tail_added: Vec::new(),
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
        };

        lead.advance_outfit_generation();
        let stale_generation = lead.apply_outfit_patch_to_current_for(
            patch.clone(),
            None,
            false,
            false,
            None,
            model_generation,
            outfit_generation,
        );
        assert!(matches!(
            stale_generation,
            super::PatchApplication::Superseded(None)
        ));

        let old_sequence = lead.next_patch_request_sequence();
        lead.next_patch_request_sequence();
        let stale_sequence = lead.apply_outfit_patch_to_current_for(
            patch,
            None,
            false,
            false,
            Some(old_sequence),
            lead.model_generation_now(),
            lead.outfit_generation_now(),
        );
        assert!(matches!(
            stale_sequence,
            super::PatchApplication::Superseded(None)
        ));
    }

    #[test]
    fn a_late_patch_retry_cannot_clear_a_newer_transaction() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let stale_model_generation = lead.model_generation_now();
        let stale_outfit_generation = lead.outfit_generation_now();
        let newer_look = 0x9b_0000;
        lead.advance_outfit_generation();
        *lead.pending_outfit_commit.lock().unwrap() = Some(PendingOutfitCommit {
            commit: lead.runtime_commit(newer_look),
            model_generation: lead.model_generation_now(),
            outfit_generation: lead.outfit_generation_now(),
            patch_request_sequence: None,
        });
        let patch = OutfitPatch {
            added: vec![(0x9b11_0000, 0x44e2_1c90)],
            removed: Vec::new(),
            replace_tail: 0,
            tail_added: Vec::new(),
            force_clothing_added: false,
            preserve_visible_appearance: true,
            appearance_added: Vec::new(),
            appearance_removed: Vec::new(),
        };

        assert!(!lead.queue_patch_retry_for(
            patch,
            None,
            false,
            None,
            std::time::Duration::ZERO,
            4,
            stale_model_generation,
            stale_outfit_generation,
        ));
        assert!(
            lead.pending_outfit_commit.lock().unwrap().is_some(),
            "a late old patch must not clear the newer commit"
        );
        assert!(
            lead.patch_retry.lock().unwrap().is_none(),
            "a late old patch must not replace the newer retry slot"
        );
    }

    #[test]
    fn an_original_outfit_retry_cannot_adopt_a_newer_generation() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();
        let pieces = vec![(0xda41_b1ae, 0x44e2_1c90)];

        lead.advance_outfit_generation();
        assert_eq!(
            lead.clothes_merged_from_parts_for(
                0xc17a_8277,
                0xee5b_9056,
                pieces,
                true,
                false,
                true,
                model_generation,
                outfit_generation,
            ),
            None
        );
    }

    #[test]
    fn a_guest_outfit_retry_cannot_adopt_a_newer_generation() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let outfit = &roster::GUEST_OUTFITS[0];
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();

        lead.advance_outfit_generation();
        assert_eq!(
            lead.apply_guest_outfit_with_retries_for(
                outfit,
                ClothingPart::Whole,
                4,
                model_generation,
                outfit_generation,
            ),
            Ok(super::GuestOutcome::Superseded)
        );
    }

    #[test]
    fn native_preset_retry_is_generation_tagged_and_cancelled_by_a_new_choice() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();
        lead.queue_native_preset_retry(2, 9, model_generation, outfit_generation);
        assert!(lead.native_preset_redo.lock().unwrap().is_some());
        lead.native_preset_redo
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .due = std::time::Instant::now() - std::time::Duration::from_millis(1);

        lead.advance_outfit_generation();
        assert!(lead.take_due_native_preset().is_none());
        assert!(lead.native_preset_redo.lock().unwrap().is_none());

        lead.queue_native_preset_retry(
            3,
            9,
            lead.model_generation_now(),
            lead.outfit_generation_now(),
        );
        lead.begin_explicit_outfit_action();
        assert!(lead.native_preset_redo.lock().unwrap().is_none());
    }

    #[test]
    fn an_authoritative_outfit_action_clears_the_store_preview_marker() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let look = Box::leak(Box::new([0u8; 16]));
        look[8] = 3;
        lead.remember_transient_store_look(look.as_ptr() as usize, Some(7));
        assert!(lead.transient_store_look.lock().unwrap().is_some());
        lead.begin_explicit_outfit_action();
        assert!(lead.transient_store_look.lock().unwrap().is_none());

        lead.remember_transient_store_look(look.as_ptr() as usize, Some(8));
        lead.cancel_delayed_applications_for_game_request(false);
        assert!(
            lead.transient_store_look.lock().unwrap().is_none(),
            "leaving the shop must not let a preview marker suppress the next real outfit"
        );
    }

    #[test]
    fn a_preview_marker_only_owns_its_original_patch_request() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let look = Box::leak(Box::new([0x44u8; 16]));
        let preview_sequence = lead.next_patch_request_sequence();
        lead.remember_transient_store_look(look.as_ptr() as usize, Some(preview_sequence));

        assert!(lead.is_current_transient_store_look(look.as_ptr() as u64));

        lead.next_patch_request_sequence();
        assert!(
            !lead.is_current_transient_store_look(look.as_ptr() as u64),
            "purchasing or selecting the same look through a newer request must not remain preview-only"
        );
    }

    #[test]
    fn queued_guest_and_original_outfit_retries_keep_their_request_generations() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let outfit = &roster::GUEST_OUTFITS[0];
        let model_generation = lead.model_generation_now();
        let outfit_generation = lead.outfit_generation_now();

        lead.queue_guest_retry(
            outfit,
            ClothingPart::Whole,
            4,
            model_generation,
            outfit_generation,
        );
        lead.queue_original_clothes_retry_for(
            0xc17a_8277,
            0xee5b_9056,
            &vec![(0xda41_b1ae, 0x44e2_1c90)],
            true,
            model_generation,
            outfit_generation,
        );
        {
            let mut guest = lead.guest_redo.lock().unwrap();
            guest.as_mut().unwrap().due = std::time::Instant::now();
        }
        {
            let mut original = lead.original_clothes_redo.lock().unwrap();
            let original = original.as_mut().unwrap();
            assert_eq!(original.generation, model_generation);
            assert_eq!(original.outfit_generation, outfit_generation);
            original.due = std::time::Instant::now();
        }
        lead.advance_outfit_generation();

        assert!(
            lead.take_due_guest().is_none(),
            "an old guest request must not be retried under a newer clothing choice"
        );
        assert!(
            lead.take_due_original_clothes_retry().is_none(),
            "an old original-Lucia outfit must not wake after a newer clothing choice"
        );
    }

    #[test]
    fn older_source_retries_cannot_replace_newer_retries() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        let outfit = &roster::GUEST_OUTFITS[0];
        let stale_model_generation = lead.model_generation_now();
        let stale_outfit_generation = lead.outfit_generation_now();
        lead.advance_outfit_generation();
        let current_model_generation = lead.model_generation_now();
        let current_outfit_generation = lead.outfit_generation_now();

        lead.queue_guest_retry(
            outfit,
            ClothingPart::Whole,
            4,
            current_model_generation,
            current_outfit_generation,
        );
        lead.queue_guest_retry(
            outfit,
            ClothingPart::Top,
            2,
            stale_model_generation,
            stale_outfit_generation,
        );
        let guest = lead.guest_redo.lock().unwrap();
        let pending_guest = guest.as_ref().expect("the newer guest retry remains");
        assert_eq!(pending_guest.part, ClothingPart::Whole);
        assert_eq!(pending_guest.outfit_generation, current_outfit_generation);
        drop(guest);

        lead.queue_original_clothes_retry_for(
            0xc17a_8277,
            0xee5b_9056,
            &vec![(0xda41_b1ae, 0x44e2_1c90)],
            true,
            current_model_generation,
            current_outfit_generation,
        );
        lead.queue_original_clothes_retry_for(
            0xc17a_8277,
            0xee5b_9056,
            &vec![(0xda41_b1ae, 0x44e2_1c90)],
            false,
            stale_model_generation,
            stale_outfit_generation,
        );
        let original = lead.original_clothes_redo.lock().unwrap();
        let original = original
            .as_ref()
            .expect("the newer original-outfit retry remains");
        assert!(original.rebuilt);
        assert_eq!(original.outfit_generation, current_outfit_generation);
    }

    #[test]
    fn repeated_store_navigation_a_b_a_uses_only_the_latest_delta() {
        let a = (
            0x00f9_06ae,
            0x44e2_1c90,
            0x18b3_299a,
            0x44e2_1c90,
            0xeaf0_2d25,
            0x1e2f_0834,
        );
        let b_shoes = (0x7cdc_6b56, 0x1e2f_0834);
        let mut snapshot_a =
            mutable_outfit_snapshot(&vec![(a.0, a.1), (a.2, a.3), (a.4, a.5)], "mandy");
        let mut snapshot_b =
            mutable_outfit_snapshot(&vec![(a.0, a.1), (a.2, a.3), b_shoes], "mandy");
        snapshot_a.store_preview = true;
        snapshot_b.store_preview = true;
        let mut history = Vec::new();
        remember_outfit_snapshot(&mut history, snapshot_a.clone());
        remember_outfit_snapshot(&mut history, snapshot_b);
        let OutfitDelta::Apply(patch) =
            best_outfit_delta(&history, &snapshot_a).expect("A -> B -> A is one inverse delta")
        else {
            panic!("returning to the first preview must not be treated as an identical outfit");
        };
        assert!(patch.added.contains(&(a.4, a.5)));
        assert!(patch.removed.contains(&b_shoes));
    }

    #[test]
    fn explicit_outfit_action_exits_naked_and_clears_stale_wardrobe_confirmation() {
        let lead = Lead::new(0, "test", MANDY_KEY);
        lead.naked.store(true, Relaxed);
        lead.naked_retry.store(250, Relaxed);
        *lead.wardrobe_confirm_at.lock().unwrap() = Some(std::time::Instant::now());
        *lead.wardrobe_burst_until.lock().unwrap() =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(1));
        lead.wardrobe_confirm_extended.store(true, Relaxed);

        lead.begin_explicit_outfit_action();

        assert!(
            !lead.naked.load(Relaxed),
            "choosing clothes must leave naked mode before any stale echo can restore it"
        );
        assert_eq!(lead.naked_retry.load(Relaxed), 0);
        assert!(lead.wardrobe_confirm_at.lock().unwrap().is_none());
        assert!(lead.wardrobe_burst_until.lock().unwrap().is_none());
        assert!(!lead.wardrobe_confirm_extended.load(Relaxed));
    }

    #[test]
    fn delayed_wardrobe_echo_needs_a_new_confirmation_to_replace_a_panel_preset() {
        let fixed = 0x70_0000;
        let user = 0x60_0000;
        let echoed = 0x61_0000;
        assert!(
            !super::panel_preset_accepts_native_outfit(false, user, echoed, true, fixed),
            "a delayed echo without a new Wear edge must keep the panel outfit and hairstyle"
        );
        assert!(super::panel_preset_accepts_native_outfit(
            true, user, echoed, true, fixed
        ));
    }

    #[test]
    fn rapid_wardrobe_navigation_waits_for_idle_before_speculative_composition() {
        let now = std::time::Instant::now();
        let base = super::WardrobePending {
            first_pieces: vec![(0x1000, 1)],
            id: 1,
            filed: 2,
            pieces: vec![(0x1000, 1)],
            look_bytes: [3; 16],
            first_seen: now,
            confirmed: false,
            confirmed_at: None,
            candidate_changed_at: now - std::time::Duration::from_millis(300),
            warmup: super::WardrobeWarmup::Untried,
            last_deferred_confirm: None,
            composed_look: None,
            due: now,
            generation: 1,
            outfit_generation: 1,
            attempts: 1,
        };
        assert!(
            !base.may_warm(now),
            "a candidate changed 300 ms ago is still part of a rapid scroll burst"
        );
        let idle = super::WardrobePending {
            candidate_changed_at: now - super::WARDROBE_PREVIEW_WARM_IDLE,
            ..base
        };
        assert!(idle.may_warm(now));
    }

    #[test]
    fn complete_outfit_cache_signature_is_stable_and_order_independent() {
        let first = vec![(0xda41_b1ae, 0x44e2_1c90), (0x49ac_91c5, 0x44e2_1c90)];
        let reordered = vec![first[1], first[0]];
        assert!(super::same_piece_set(&first, &reordered));
        assert_eq!(
            super::original_outfit_composition_signature(&first, 0x1234),
            super::original_outfit_composition_signature(&first, 0x1234)
        );
        assert_ne!(
            super::original_outfit_composition_signature(&first, 0x1234),
            super::original_outfit_composition_signature(&first, 0x5678)
        );
    }

    #[test]
    fn component_pack_sources_never_publish_an_unsupported_direct_outfit_request() {
        assert!(super::outfit_direct_load_supported(MANDY_KEY));
        assert!(super::outfit_direct_load_supported(LUCIA_KEY));
        assert!(!super::outfit_direct_load_supported(VICKI_KEY));
        assert!(!super::outfit_direct_load_supported(BAILEY_KEY));
        assert!(!super::outfit_direct_load_supported(0));
    }

    #[test]
    fn appearance_only_barber_record_preserves_every_current_garment() {
        let old_hair = (0x4f8b_73eb, 0x44e2_1c90);
        let new_hair = (0x1cb2_a969, 0x44e2_1c90);
        let shirt = (0x3fb1_79c9, 0x44e2_1c90);
        let trousers = (0x595d_fcfc, 0x44e2_1c90);
        let shoes = (0x5d85_91e7, 0x0ca9_532a);
        let barber_record = vec![(0xda41_b1ae, 0x44e2_1c90), new_hair];
        let current_clothing = vec![shirt, trousers, shoes];

        let kept = super::complete_outfit_wearable_layers(
            &barber_record,
            &[],
            &[new_hair],
            &[],
            &current_clothing,
        );

        assert_eq!(kept, current_clothing);
        assert!(!kept.contains(&old_hair));

        let replacement = vec![(0xbdee_046e, 0x44e2_1c90)];
        let changed = super::complete_outfit_wearable_layers(
            &[(0xbdee_046e, 0x44e2_1c90)],
            &[],
            &[],
            &replacement,
            &current_clothing,
        );
        assert_eq!(changed, replacement);
        assert!(!changed.contains(&shirt));
    }

    #[test]
    fn settings_watcher_never_restarts_a_panel_owned_model_transaction() {
        assert!(super::settings_watcher_starts_live_model(false, false));
        assert!(!super::settings_watcher_starts_live_model(false, true));
        assert!(!super::settings_watcher_starts_live_model(true, false));
        assert!(!super::settings_watcher_starts_live_model(true, true));
    }
}
