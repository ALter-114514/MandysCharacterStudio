//! The mod's settings: `protagonist-swap.ini` beside the DLL, read again every second while the
//! game runs, and updated by the visible wardrobe/panel actions. For each of the two leads: which
//! character's look they wear, and which of that character's looks.
//!
//! Legacy `mandy-fitness.ini` data is no longer read or modified now that the panel exposes only
//! outfit and model choices.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// One piece of a composed outfit: component hash and wardrobe variant hash.
pub type ClothingPiece = (u32, u32);

/// A wardrobe outfit stored in the INI as stable component hashes. Runtime appearance
/// addresses cannot be persisted because the game allocates them anew on every launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedOutfit {
    pub filed: u32,
    pub pieces: Vec<ClothingPiece>,
}

/// Original-game grooming the player selected (fingernails, toenails and tattoos). Unlike the
/// per-model clothing backup, these layers belong to the player and follow every model switch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedGrooming {
    pub pieces: Vec<ClothingPiece>,
}

/// Stable, shareable state for one independent character profile. Runtime addresses, UI language,
/// Jason, account data and the save-specific original-outfit backup are intentionally excluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharacterProfileSnapshot {
    pub character_index: usize,
    pub custom_model: usize,
    pub look: usize,
    pub body_theirs: bool,
    pub preset_kind: u8,
    pub preset_active: bool,
    pub wardrobe_slot: usize,
    pub wardrobe_on: bool,
    pub lucia_clothes: bool,
    pub default_outfit: Option<SavedOutfit>,
    pub native_presets: Vec<Option<SavedOutfit>>,
    pub user_presets: Vec<Option<SavedOutfit>>,
    pub favorites: Vec<usize>,
    pub recents: Vec<usize>,
}

/// The mod-side wardrobe is one continuous 18-slot list. Slots 1-9 are populated from Mandy's
/// nine native looks as stable component hashes; slots 10-18 belong to the player's own outfits.
/// The two groups use separate storage, so importing Mandy can never occupy or overwrite a
/// player's saved clothes.
pub const NATIVE_PRESET_SLOTS: usize = 9;
pub const USER_PRESET_START: usize = NATIVE_PRESET_SLOTS;
pub const USER_PRESET_SLOTS: usize = 9;
pub const PRESET_SLOTS: usize = NATIVE_PRESET_SLOTS + USER_PRESET_SLOTS;
const OUTFIT_SLOT_COUNT: usize = NATIVE_PRESET_SLOTS + crate::roster::GUEST_OUTFITS.len();
const MAX_RECENT_OUTFITS: usize = 24;

pub fn is_player_preset_slot(index: usize) -> bool {
    (USER_PRESET_START..PRESET_SLOTS).contains(&index)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Wardrobe {
    Off,
    On,
    Auto,
}

/// A character a lead can wear the look of: the name in the file, the name in the menu, and the
/// game's 64-bit key of the character's model (0: the lead as the game has them). The keys are
/// those of Menyoo DX12 3.1.0's names.json (MIT), whose keys for cs_vicki and the two leads are
/// the ones this mod had already.
#[derive(Clone, Copy)]
pub struct Character {
    pub id: &'static str,
    pub name: &'static str,
    pub key: u64,
}

/// The leads: 0 Lucia, 1 Jason.
pub const LEADS: usize = 2;

/// The leads' own models (player_story000_00 and _01).
pub const LEAD_KEYS: [u64; LEADS] = [0x6b13_b6b4_3f95_9856, 0xfbf1_dae4_1545_b75d];
static ROSTERS: [OnceLock<Vec<Character>>; LEADS] = [OnceLock::new(), OnceLock::new()];

/// Protagonist build: Lucia's list is Lucia herself (index 0), followed by Mandy, Vicki, Bailey
/// Moore. Saved NPCs are resolved separately. Jason's list is Jason himself alone.
pub fn roster(lead: usize) -> &'static [Character] {
    ROSTERS[lead].get_or_init(|| {
        let mut list = vec![Character {
            id: ["lucia", "jason"][lead],
            name: ["Lucia (herself)", "Jason (himself)"][lead],
            key: 0,
        }];
        if lead == 0 {
            list.extend(crate::roster::ALL.iter().map(|c| Character {
                id: c.0,
                name: c.1,
                key: c.2,
            }));
        }
        list
    })
}

/// EXPERIMENTAL (alpha 1.5): the lead is built from the character's own model, skeleton and
/// all, where otherwise the lead keeps their own model and wears the character's look. Off
/// unless the file or the menu says so. See `wears::build_entered`.
static BODY: [AtomicBool; LEADS] = [AtomicBool::new(false), AtomicBool::new(false)];
/// alpha 2.65: the body switch is available again. `wears::body_lend` gives the character's
/// model record Lucia's identity, fighting style and the verified prototype data block before
/// the ped is built, so voice, melee, health, stamina and focus remain Lucia's while the model
/// and skeleton are Mandy's.
pub const BODY_SWITCH: bool = true;

/// Whether the lead is to be built from the character's own model (experimental).
pub fn body_theirs(lead: usize) -> bool {
    BODY_SWITCH && BODY[lead].load(Relaxed)
}

/// What the file says of the body switch, kept as it is while the switch is not offered.
fn body_text(lead: usize) -> &'static str {
    if BODY[lead].load(Relaxed) {
        "theirs"
    } else {
        "own"
    }
}
/// Mandy-only build: Lucia starts as Mandy (index 1), Jason as himself.
static CHARACTER: [AtomicUsize; LEADS] = [AtomicUsize::new(1), AtomicUsize::new(0)];
static LOOK: [AtomicUsize; LEADS] = [AtomicUsize::new(0), AtomicUsize::new(0)];
/// On unless the file says off: Lucia's 2 (the wardrobe's things go on, an outfit made for
/// Lucia herself does not), Jason's 1.
static WARDROBE: [AtomicU8; LEADS] = [AtomicU8::new(2), AtomicU8::new(1)];
static RESTORE: AtomicBool = AtomicBool::new(false);
/// The panel language is user-facing UI state, independent of game appearance settings.
/// 0 = Simplified Chinese (the existing default), 1 = English.
static UI_LANGUAGE: AtomicU8 = AtomicU8::new(0);
/// Panel presentation: 0 = compact list, 1 = radial wheel.
static UI_STYLE: AtomicU8 = AtomicU8::new(0);
/// "Swap places" (alpha 1.3): the character a lead plays as is shown as that lead wherever the
/// game has them, so that no scene shows the same character twice. On by default in the
/// Mandy-only build (Mandy's own story scenes show Lucia in her place).
static PLACES: AtomicBool = AtomicBool::new(true);
/// "Lucia's clothes" (Mandy Love): an outfit of Lucia's own is put on Mandy's body, clothes
/// only, while the wardrobe is on (`wears::Lead::clothes_merged`). On unless the file says off.
static LUCIA_CLOTHES: AtomicBool = AtomicBool::new(true);
/// Which fixed preset, if any, is isolated from the user's current wardrobe outfit.
const PRESET_USER: u8 = 0;
const PRESET_MANDY: u8 = 1;
const PRESET_WARDROBE: u8 = 2;
static PRESET_KIND: AtomicU8 = AtomicU8::new(PRESET_USER);
/// A remembered panel selection is only an active clothing override after an explicit panel
/// action. It is deliberately session-local, so a save load always starts from its native outfit.
static PRESET_ACTIVE: AtomicBool = AtomicBool::new(false);
/// The selected mod-side wardrobe slot (`lucia_preset_slot`).
static WARDROBE_SLOT: AtomicUsize = AtomicUsize::new(0);
/// Mandy's nine imported native outfits, in `lucia_native_preset_1` through `_9`.
static NATIVE_PRESETS: Mutex<Vec<Option<SavedOutfit>>> = Mutex::new(Vec::new());
/// The player's nine persistent outfits. The full slot vector keeps indices 10-18 compatible
/// with the 18-slot UI, while Mandy's slots are kept in `NATIVE_PRESETS`.
static USER_PRESETS: Mutex<Vec<Option<SavedOutfit>>> = Mutex::new(Vec::new());
/// The player's saved fallback clothes. Only stable component hashes are stored, so "设为默认"
/// and "切换衣服" survive a restart without writing a process address to disk. This value is never
/// auto-applied at world start; original game clothes keep priority until an explicit action.
static DEFAULT_OUTFIT: Mutex<Option<SavedOutfit>> = Mutex::new(None);
/// Pre-v0.1.63 single-model original-outfit record, kept only to migrate an existing installation.
/// New writes go to `ORIGINAL_OUTFITS`, one entry per selectable complete model or custom slot.
static ORIGINAL_OUTFIT: Mutex<Option<SavedOutfit>> = Mutex::new(None);
/// Independent original-game outfit and portable appearance memory for every selectable character:
/// four fixed models followed by the thirty custom model slots.
static ORIGINAL_OUTFITS: Mutex<Vec<Option<SavedOutfit>>> = Mutex::new(Vec::new());
/// Player-wide original-game nails and tattoos. `None` means the file has not supplied a record yet;
/// `Some(empty)` is a real record that was observed with no grooming layers.
static PORTABLE_GROOMING: Mutex<Option<SavedGrooming>> = Mutex::new(None);
const ORIGINAL_OUTFIT_FIXED_MODELS: [&str; 4] = ["lucia", "mandy", "vicki", "bailey"];
const ORIGINAL_OUTFIT_CUSTOM_SLOTS: usize = 30;
const ORIGINAL_OUTFIT_SLOT_COUNT: usize =
    ORIGINAL_OUTFIT_FIXED_MODELS.len() + ORIGINAL_OUTFIT_CUSTOM_SLOTS;
/// Persistent UX shortcuts for the complete outfit list. Values are zero-based wardrobe slots;
/// the INI stores readable one-based numbers. Favorites retain most-recently-marked order and
/// recents are newest-first, capped to keep both lists useful without unbounded file growth.
static FAVORITE_OUTFITS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static RECENT_OUTFITS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// One of the player-recorded full-appearance slots. These are applied through the game's
/// composer on top of the current safe player skeleton instead of hot-swapping model records.
static CUSTOM_MODEL: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PresetStorage {
    Native(usize),
    User(usize),
}

pub fn lucia_clothes() -> bool {
    LUCIA_CLOTHES.load(Relaxed)
}

pub fn ui_is_english() -> bool {
    UI_LANGUAGE.load(Relaxed) == 1
}

pub fn ui_is_wheel() -> bool {
    UI_STYLE.load(Relaxed) == 1
}

pub fn diagnostic_summary() -> String {
    let lucia = character(0);
    let jason = character(1);
    let custom =
        custom_model().map_or_else(|| "off".to_owned(), |slot| format!("slot {}", slot + 1));
    let (preset_kind, preset_slot) = preset_state();
    format!(
        "version: {}\r\n\
         mod_enabled: {}\r\n\
         lucia_character: {} ({})\r\n\
         lucia_complete_body: {}\r\n\
         lucia_custom_model: {}\r\n\
         lucia_look: {}\r\n\
         lucia_preset_kind: {}\r\n\
         lucia_preset_slot: {}\r\n\
         lucia_wardrobe_slot: {}\r\n\
         lucia_original_outfit_protected: {}\r\n\
         favorite_outfits: {}\r\n\
         recent_outfits: {}\r\n\
         jason_character: {} ({})\r\n\
         ui_language: {}\r\n\
         ui_style: {}\r\n\
         naked_active: {}\r\n",
        crate::VERSION,
        !restore(),
        lucia.id,
        lucia.name,
        body_theirs(0),
        custom,
        look(0),
        preset_kind,
        preset_slot,
        wardrobe_slot() + 1,
        original_outfit().is_some(),
        favorite_outfit_slots().len(),
        recent_outfit_slots().len(),
        jason.id,
        jason.name,
        if ui_is_english() { "en" } else { "zh" },
        if ui_is_wheel() { "wheel" } else { "list" },
        crate::wears::naked_on(),
    )
}

fn parse_ui_language(value: &str) -> Option<u8> {
    match value.trim().to_ascii_lowercase().as_str() {
        "zh" | "zh-cn" | "chinese" | "0" => Some(0),
        "en" | "english" | "1" => Some(1),
        _ => None,
    }
}

fn parse_ui_style(value: &str) -> Option<u8> {
    match value.trim().to_ascii_lowercase().as_str() {
        "list" | "compact" | "0" => Some(0),
        "wheel" | "radial" | "wheel-menu" | "1" => Some(1),
        _ => None,
    }
}

/// Toggle the panel language and persist it without touching model or outfit choices.
pub fn toggle_ui_language() -> bool {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = UI_LANGUAGE.load(Relaxed);
    UI_LANGUAGE.store(u8::from(previous == 0), Relaxed);
    if save() {
        true
    } else {
        UI_LANGUAGE.store(previous, Relaxed);
        false
    }
}

pub fn set_ui_style(wheel: bool) -> bool {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = UI_STYLE.load(Relaxed);
    UI_STYLE.store(u8::from(wheel), Relaxed);
    if save() {
        true
    } else {
        UI_STYLE.store(previous, Relaxed);
        false
    }
}

/// Whether one of Mandy's untouched outfits is isolated from the user's current outfit.
pub fn native_preset() -> bool {
    PRESET_ACTIVE.load(Relaxed) && PRESET_KIND.load(Relaxed) == PRESET_MANDY
}

/// Whether a saved mod-side wardrobe slot is being shown.
pub fn wardrobe_preset() -> bool {
    PRESET_ACTIVE.load(Relaxed) && PRESET_KIND.load(Relaxed) == PRESET_WARDROBE
}

/// Whether either kind of fixed preset owns the visible outfit.
pub fn fixed_preset() -> bool {
    PRESET_ACTIVE.load(Relaxed) && PRESET_KIND.load(Relaxed) != PRESET_USER
}

/// Kind and slot together, for the every-frame change detector.
pub fn preset_state() -> (u8, usize) {
    let kind = if PRESET_ACTIVE.load(Relaxed) {
        PRESET_KIND.load(Relaxed)
    } else {
        PRESET_USER
    };
    let slot = if kind == PRESET_WARDROBE {
        wardrobe_slot() + 1
    } else {
        0
    };
    (kind, slot)
}

/// A new world/save always begins with the game's own outfit. The persisted slot selection stays
/// visible in the panel, but must be clicked again before it can override native clothes.
pub fn deactivate_preset_for_world() {
    PRESET_ACTIVE.store(false, Relaxed);
}

pub fn wardrobe_slot() -> usize {
    WARDROBE_SLOT.load(Relaxed).min(PRESET_SLOTS - 1)
}

pub fn is_native_slot(index: usize) -> bool {
    index < NATIVE_PRESET_SLOTS
}

pub fn slot_label(index: usize) -> String {
    let index = index.min(PRESET_SLOTS - 1);
    if is_native_slot(index) {
        format!("原版套装 {}/{}", index + 1, NATIVE_PRESET_SLOTS)
    } else {
        format!(
            "我的套装 {}/{}",
            index - USER_PRESET_START + 1,
            USER_PRESET_SLOTS
        )
    }
}

pub fn user_preset(index: usize) -> Option<SavedOutfit> {
    let index = index.min(PRESET_SLOTS - 1);
    if is_native_slot(index) {
        NATIVE_PRESETS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(index)
            .and_then(Clone::clone)
    } else {
        USER_PRESETS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(index)
            .and_then(Clone::clone)
    }
}

pub fn user_preset_filled(index: usize) -> bool {
    if index >= PRESET_SLOTS {
        return false;
    }
    let slots = if is_native_slot(index) {
        &NATIVE_PRESETS
    } else {
        &USER_PRESETS
    };
    slots
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(index)
        .is_some_and(Option::is_some)
}

/// Fill one empty Mandy-native slot. The caller supplies the exact slot so importing outfit 2
/// cannot try to write outfit 1 again. Player slots 10-18 use separate storage and are never
/// touched.
pub fn import_native_preset(index: usize, outfit: &SavedOutfit) -> bool {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let (changed, previous) = {
        let mut slots = NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        let previous = slots.get(index).cloned().flatten();
        (store_native_preset(&mut slots, index, outfit), previous)
    };
    if changed && !save() {
        let mut slots = NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        ensure_native_slots(&mut slots);
        slots[index] = previous;
        return false;
    }
    changed
}

pub fn native_slots_filled_count() -> usize {
    NATIVE_PRESETS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|slot| slot.is_some())
        .count()
}

pub fn native_slots_imported() -> bool {
    native_slots_filled_count() == NATIVE_PRESET_SLOTS
}

pub fn default_outfit() -> Option<SavedOutfit> {
    DEFAULT_OUTFIT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn original_outfit_slot_for_model(model_id: &str) -> Option<usize> {
    if let Some(index) = ORIGINAL_OUTFIT_FIXED_MODELS
        .iter()
        .position(|id| model_id.eq_ignore_ascii_case(id))
    {
        return Some(index);
    }
    let number = model_id
        .strip_prefix("custom")
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|slot| (1..=ORIGINAL_OUTFIT_CUSTOM_SLOTS).contains(slot))?;
    Some(ORIGINAL_OUTFIT_FIXED_MODELS.len() + number - 1)
}

fn original_outfit_key(slot: usize) -> Option<String> {
    if let Some(model_id) = ORIGINAL_OUTFIT_FIXED_MODELS.get(slot) {
        return Some(format!("lucia_original_outfit_{model_id}"));
    }
    let custom = slot.checked_sub(ORIGINAL_OUTFIT_FIXED_MODELS.len())?;
    (custom < ORIGINAL_OUTFIT_CUSTOM_SLOTS)
        .then(|| format!("lucia_original_outfit_custom_{:02}", custom + 1))
}

fn original_outfit_slot_for_key(key: &str) -> Option<usize> {
    let suffix = key.strip_prefix("lucia_original_outfit_")?;
    if let Some(index) = ORIGINAL_OUTFIT_FIXED_MODELS
        .iter()
        .position(|id| suffix.eq_ignore_ascii_case(id))
    {
        return Some(index);
    }
    let number = suffix
        .strip_prefix("custom_")
        .or_else(|| suffix.strip_prefix("custom"))
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|slot| (1..=ORIGINAL_OUTFIT_CUSTOM_SLOTS).contains(slot))?;
    Some(ORIGINAL_OUTFIT_FIXED_MODELS.len() + number - 1)
}

fn selected_original_model_id() -> String {
    if let Some(slot) = custom_model() {
        format!("custom{:02}", slot + 1)
    } else {
        character(0).id.to_owned()
    }
}

fn legacy_original_outfit() -> Option<SavedOutfit> {
    ORIGINAL_OUTFIT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The selected model's last genuine game-owned outfit and portable appearance.
pub fn original_outfit() -> Option<SavedOutfit> {
    original_outfit_for(&selected_original_model_id())
}

/// Read one model's independent original-game outfit memory.
pub fn original_outfit_for(model_id: &str) -> Option<SavedOutfit> {
    let slot = original_outfit_slot_for_model(model_id)?;
    ORIGINAL_OUTFITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(slot)
        .and_then(Clone::clone)
}

/// Read the original-game nails and tattoos that follow the player between model selections.
pub fn portable_grooming() -> Option<SavedGrooming> {
    PORTABLE_GROOMING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// Persist only the stable component hashes of original-game nails and tattoos. This does not
/// touch any model's independent original-clothing record.
pub fn remember_portable_grooming(grooming: SavedGrooming) -> bool {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = {
        let mut held = PORTABLE_GROOMING.lock().unwrap_or_else(|e| e.into_inner());
        if held.as_ref() == Some(&grooming) {
            return true;
        }
        held.replace(grooming)
    };
    if save() {
        true
    } else {
        *PORTABLE_GROOMING.lock().unwrap_or_else(|e| e.into_inner()) = previous;
        false
    }
}

/// Persist one model's genuine player-owned outfit and portable appearance. The value is component
/// hashes only, never a runtime address. Other models' records are never modified.
pub fn remember_original_outfit_for(model_id: &str, outfit: SavedOutfit) -> bool {
    let Some(slot) = original_outfit_slot_for_model(model_id) else {
        return false;
    };
    if outfit.filed == 0 || outfit.pieces.is_empty() {
        return false;
    }
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = {
        let mut slots = ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner());
        slots.resize(ORIGINAL_OUTFIT_SLOT_COUNT, None);
        if slots[slot].as_ref() == Some(&outfit) {
            return true;
        }
        slots[slot].replace(outfit)
    };
    if save() {
        true
    } else {
        ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner())[slot] = previous;
        false
    }
}

/// Seed one model's protection record only when that exact model has no confirmed native outfit.
pub fn remember_original_outfit_if_absent_for(model_id: &str, outfit: SavedOutfit) -> bool {
    if outfit.filed == 0 || outfit.pieces.is_empty() || original_outfit_for(model_id).is_some() {
        return true;
    }
    remember_original_outfit_for(model_id, outfit)
}

/// Remove a replaced/deleted custom slot's saved character-specific original outfit.
pub fn forget_original_outfit_for(model_id: &str) -> bool {
    let Some(slot) = original_outfit_slot_for_model(model_id) else {
        return false;
    };
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut slots = ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner());
    slots.resize(ORIGINAL_OUTFIT_SLOT_COUNT, None);
    if slots[slot].is_none() {
        return true;
    }
    let previous = slots[slot].take();
    drop(slots);
    if save() {
        true
    } else {
        ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner())[slot] = previous;
        false
    }
}

pub fn favorite_outfit_slots() -> Vec<usize> {
    FAVORITE_OUTFITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn recent_outfit_slots() -> Vec<usize> {
    RECENT_OUTFITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn is_favorite_outfit(index: usize) -> bool {
    FAVORITE_OUTFITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&index)
}

/// Toggle a favorite and return its new state. Invalid slots and failed file writes leave the
/// previous selection untouched.
pub fn toggle_favorite_outfit(index: usize) -> Option<bool> {
    if index >= OUTFIT_SLOT_COUNT {
        return None;
    }
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = FAVORITE_OUTFITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let now_favorite = {
        let mut slots = FAVORITE_OUTFITS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(position) = slots.iter().position(|&slot| slot == index) {
            slots.remove(position);
            false
        } else {
            slots.insert(0, index);
            true
        }
    };
    if save() {
        Some(now_favorite)
    } else {
        *FAVORITE_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = previous;
        None
    }
}

/// Record the most recently requested outfit. This is local UI history only and never changes the
/// selected model, clothing, game save or compatibility state.
pub fn record_recent_outfit(index: usize) -> bool {
    if index >= OUTFIT_SLOT_COUNT {
        return false;
    }
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = RECENT_OUTFITS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if previous.first() == Some(&index) {
        return true;
    }
    {
        let mut slots = RECENT_OUTFITS.lock().unwrap_or_else(|e| e.into_inner());
        slots.retain(|&slot| slot != index);
        slots.insert(0, index);
        slots.truncate(MAX_RECENT_OUTFITS);
    }
    if save() {
        true
    } else {
        *RECENT_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = previous;
        false
    }
}

/// 0 means a normal fixed protagonist; subsequent values are 1-based custom slots.
pub fn custom_model() -> Option<usize> {
    CUSTOM_MODEL
        .load(Relaxed)
        .checked_sub(1)
        .filter(|slot| *slot < crate::photos::SLOTS.len())
}

fn parse_custom_model(value: &str) -> Option<usize> {
    if matches!(value, "off" | "none" | "0" | "") {
        Some(0)
    } else {
        value
            .strip_prefix("custom")
            .unwrap_or(value)
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=crate::photos::SLOTS.len()).contains(n))
    }
}

/// Select a custom model and leave every clothing preset in the same atomic file write. A fixed
/// character selection uses the same rule through [`select_character`]; splitting the two writes
/// would let the once-a-second reloader observe `lucia_custom_model = 0` in between.
fn apply_custom_model_with_user_preset(slot: Option<usize>) -> (usize, u8, bool) {
    let value = slot.map_or(0, |index| index + 1);
    let previous_custom = CUSTOM_MODEL.swap(value, Relaxed);
    let previous_preset = PRESET_KIND.swap(PRESET_USER, Relaxed);
    let previous_active = PRESET_ACTIVE.swap(false, Relaxed);
    (previous_custom, previous_preset, previous_active)
}

pub fn select_custom_model_with_user_preset(slot: Option<usize>) -> bool {
    if slot.is_some_and(|i| i >= crate::photos::SLOTS.len()) {
        return false;
    }
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let (previous_custom, previous_preset, previous_active) =
        apply_custom_model_with_user_preset(slot);
    if save() {
        true
    } else {
        CUSTOM_MODEL.store(previous_custom, Relaxed);
        PRESET_KIND.store(previous_preset, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        false
    }
}

/// Whether Lucia has ever played as another character with this settings file. Only then does
/// the mod give her her own look back when she is herself again (`wears::Lead::worn`, "the way
/// back"). Before alpha 1.3.1 that ran for everyone, also with nothing chosen yet: a report of
/// 2026-12-06 (alpha 1.2 and 1.3, another build of the runtime, nobody chosen) crashed at every
/// load right after the mod had read an outfit of Lucia's own with only her head in it, which
/// that rule took for one made as another character.
static SWAPPED: [AtomicBool; LEADS] = [AtomicBool::new(false), AtomicBool::new(false)];
/// Held while the file is read or written, so that a read never puts back what the menu has
/// just changed.
static FILE: Mutex<()> = Mutex::new(());
/// Set only when this process creates a brand-new settings file (a fresh mod install). The first
/// world frame consumes it once to release stale runtime/model caches and show Mandy's initial
/// native look. Existing installations never take this reset path.
static FIRST_ENTRY_PENDING: AtomicBool = AtomicBool::new(false);

pub fn character_index(lead: usize) -> usize {
    CHARACTER[lead].load(Relaxed)
}

pub fn consume_first_entry() -> bool {
    FIRST_ENTRY_PENDING.swap(false, Relaxed)
}

pub fn character(lead: usize) -> Character {
    let base = roster(lead);
    let n = character_index(lead);
    if let Some(c) = base.get(n) {
        return *c;
    }
    let slot = n - base.len();
    if lead == 0 {
        if let Some(row) = crate::photos::get(slot) {
            let (id, name, _) = crate::photos::SLOTS[slot];
            return Character {
                id,
                name,
                key: row.key,
            };
        }
        return base[1];
    }
    base[0]
}

fn named_character_index(lead: usize, id: &str) -> Option<usize> {
    let base = roster(lead);
    base.iter()
        .position(|character| character.id == id)
        .or_else(|| {
            if lead != 0 {
                return None;
            }
            let slot = crate::photos::slot(id)?;
            crate::photos::get(slot).map(|_| base.len() + slot)
        })
}

/// Select one of the complete story-character models from the visible protagonist page. The
/// choice is written immediately, together with the full-body switch: Lucia herself uses her
/// native model, while all other roster entries use their own complete models and skeletons with
/// Lucia's identity and systems lent by `body_lend`. Choosing a character starts at that model's
/// ordinary look or a verified NPC variation so one model's look index cannot leak
/// into the next. The game applies a complete-model change on the next player build (load the
/// latest save or re-enter the world).
pub fn select_character(lead: usize, id: &str) -> bool {
    let Some(index) = named_character_index(lead, id) else {
        return false;
    };
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous_character = CHARACTER[lead].load(Relaxed);
    let previous_look = LOOK[lead].load(Relaxed);
    let previous_restore = RESTORE.load(Relaxed);
    let previous_body = BODY[lead].load(Relaxed);
    let previous_preset = PRESET_KIND.load(Relaxed);
    let previous_active = PRESET_ACTIVE.load(Relaxed);
    let previous_swapped = SWAPPED[lead].load(Relaxed);
    let previous_custom = CUSTOM_MODEL.load(Relaxed);
    CHARACTER[lead].store(index, Relaxed);
    LOOK[lead].store(crate::photos::by_id(id).map_or(0, |row| row.index), Relaxed);
    RESTORE.store(false, Relaxed);
    BODY[lead].store(character(lead).key != 0, Relaxed);
    PRESET_KIND.store(PRESET_USER, Relaxed);
    PRESET_ACTIVE.store(false, Relaxed);
    if lead == 0 {
        CUSTOM_MODEL.store(0, Relaxed);
    }
    if character(lead).key != 0 {
        SWAPPED[lead].store(true, Relaxed);
    }
    if save() {
        true
    } else {
        CHARACTER[lead].store(previous_character, Relaxed);
        LOOK[lead].store(previous_look, Relaxed);
        RESTORE.store(previous_restore, Relaxed);
        BODY[lead].store(previous_body, Relaxed);
        PRESET_KIND.store(previous_preset, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        SWAPPED[lead].store(previous_swapped, Relaxed);
        if lead == 0 {
            CUSTOM_MODEL.store(previous_custom, Relaxed);
        }
        false
    }
}

/// The independent profile slot currently represented by Lucia's lead state.
pub fn current_profile_key() -> String {
    let raw_custom = CUSTOM_MODEL.load(Relaxed);
    if raw_custom != 0 {
        return format!("custom-{raw_custom}");
    }
    match character(0).id {
        "lucia" => "lucia".to_owned(),
        "vicki" => "vicki".to_owned(),
        "bailey" => "bailey".to_owned(),
        "mandy" => "mandy".to_owned(),
        _ => format!("custom-{}", raw_custom.max(1)),
    }
}

fn valid_saved_outfit(outfit: &SavedOutfit) -> bool {
    outfit.filed != 0
        && !outfit.pieces.is_empty()
        && outfit.pieces.len() <= 128
        && outfit
            .pieces
            .iter()
            .all(|&(component, wardrobe)| component != 0 && wardrobe != 0)
}

fn valid_outfit_option(outfit: &Option<SavedOutfit>) -> bool {
    outfit.as_ref().is_none_or(valid_saved_outfit)
}

pub fn validate_character_profile(
    key: &str,
    snapshot: &CharacterProfileSnapshot,
) -> Result<(), String> {
    if snapshot.native_presets.len() != NATIVE_PRESET_SLOTS
        || snapshot.user_presets.len() != PRESET_SLOTS
        || snapshot
            .native_presets
            .iter()
            .chain(snapshot.user_presets.iter())
            .any(|outfit| !valid_outfit_option(outfit))
    {
        return Err("档案中的服装哈希库格式无效".to_owned());
    }
    if !valid_outfit_option(&snapshot.default_outfit) {
        return Err("档案中的默认服装格式无效".to_owned());
    }
    if snapshot.character_index >= roster(0).len()
        || snapshot.look >= 128
        || snapshot.wardrobe_slot >= PRESET_SLOTS
        || snapshot.preset_kind > PRESET_WARDROBE
    {
        return Err("档案中的角色或服装索引超出范围".to_owned());
    }
    match key {
        "custom" => {
            let slot = snapshot.custom_model;
            if !(1..=crate::photos::SLOTS.len()).contains(&slot) {
                return Err("自定义角色档案槽位不在 1–30 范围内".to_owned());
            }
            if crate::photos::get(slot - 1).is_none() {
                return Err(format!("本机尚未保存自定义模型槽 {slot}，无法导入该档案"));
            }
        }
        _ if key.starts_with("custom-") => {
            let requested = key
                .strip_prefix("custom-")
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|slot| (1..=crate::photos::SLOTS.len()).contains(slot))
                .ok_or_else(|| "自定义角色档案槽位编号无效".to_owned())?;
            if snapshot.custom_model != requested {
                return Err("自定义角色档案槽位与内容不一致".to_owned());
            }
            if crate::photos::get(requested - 1).is_none() {
                return Err(format!(
                    "本机尚未保存自定义模型槽 {requested}，无法导入该档案"
                ));
            }
        }
        "mandy" | "lucia" | "vicki" | "bailey" => {
            if snapshot.custom_model != 0
                || named_character_index(0, key) != Some(snapshot.character_index)
            {
                return Err("档案角色与槽位不匹配".to_owned());
            }
        }
        _ => return Err("未知角色档案槽位".to_owned()),
    }
    if snapshot.preset_active {
        match snapshot.preset_kind {
            PRESET_MANDY => {
                if snapshot.look >= NATIVE_PRESET_SLOTS {
                    return Err("档案中的原版服装索引超出范围".to_owned());
                }
            }
            PRESET_WARDROBE => {
                let filled = snapshot
                    .user_presets
                    .get(snapshot.wardrobe_slot)
                    .is_some_and(Option::is_some);
                if !filled {
                    return Err("档案选中的玩家套装槽为空".to_owned());
                }
            }
            PRESET_USER => {}
            _ => return Err("未知服装预设类型".to_owned()),
        }
    }
    let mut unique = Vec::new();
    for &slot in &snapshot.favorites {
        if slot >= OUTFIT_SLOT_COUNT || unique.contains(&slot) {
            return Err("档案收藏列表包含无效或重复项".to_owned());
        }
        unique.push(slot);
    }
    if snapshot.recents.len() > MAX_RECENT_OUTFITS {
        return Err("档案最近使用列表过长".to_owned());
    }
    let mut unique = Vec::new();
    for &slot in &snapshot.recents {
        if slot >= OUTFIT_SLOT_COUNT || unique.contains(&slot) {
            return Err("档案最近使用列表包含无效或重复项".to_owned());
        }
        unique.push(slot);
    }
    Ok(())
}

fn capture_character_profile_unlocked() -> CharacterProfileSnapshot {
    let native_presets = {
        let mut slots = NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        ensure_native_slots(&mut slots);
        slots.clone()
    };
    let user_presets = {
        let mut slots = USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        ensure_slots(&mut slots);
        slots.clone()
    };
    CharacterProfileSnapshot {
        character_index: CHARACTER[0].load(Relaxed),
        custom_model: CUSTOM_MODEL.load(Relaxed),
        look: LOOK[0].load(Relaxed),
        body_theirs: BODY[0].load(Relaxed),
        preset_kind: PRESET_KIND.load(Relaxed),
        preset_active: PRESET_ACTIVE.load(Relaxed),
        wardrobe_slot: WARDROBE_SLOT.load(Relaxed),
        wardrobe_on: WARDROBE[0].load(Relaxed) != 0,
        lucia_clothes: LUCIA_CLOTHES.load(Relaxed),
        default_outfit: DEFAULT_OUTFIT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        native_presets,
        user_presets,
        favorites: FAVORITE_OUTFITS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
        recents: RECENT_OUTFITS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
    }
}

pub fn capture_character_profile(key: &str) -> Result<CharacterProfileSnapshot, String> {
    let current = current_profile_key();
    if current != key && !(key == "custom" && current.starts_with("custom-")) {
        return Err("当前模型与所选档案不一致，请先切换到对应角色".to_owned());
    }
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let snapshot = capture_character_profile_unlocked();
    validate_character_profile(key, &snapshot)?;
    Ok(snapshot)
}

/// Apply one complete independent character profile. Save-specific original-outfit protection and
/// the UI language remain global; all appearance and per-character clothing libraries are restored
/// atomically, and a failed file write rolls the live settings back.
pub fn apply_character_profile(
    key: &str,
    snapshot: &CharacterProfileSnapshot,
) -> Result<(), String> {
    validate_character_profile(key, snapshot)?;
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let target_character = if key == "custom" || key.starts_with("custom-") {
        snapshot.character_index
    } else {
        named_character_index(0, key).ok_or_else(|| "未知角色档案槽位".to_owned())?
    };
    let previous_character = CHARACTER[0].swap(target_character, Relaxed);
    let previous_custom = CUSTOM_MODEL.swap(snapshot.custom_model, Relaxed);
    let previous_look = LOOK[0].swap(snapshot.look, Relaxed);
    let previous_body = BODY[0].swap(snapshot.body_theirs, Relaxed);
    let previous_kind = PRESET_KIND.swap(snapshot.preset_kind, Relaxed);
    let previous_active = PRESET_ACTIVE.swap(
        snapshot.preset_active && snapshot.preset_kind != PRESET_USER,
        Relaxed,
    );
    let previous_slot = WARDROBE_SLOT.swap(snapshot.wardrobe_slot, Relaxed);
    let previous_wardrobe = WARDROBE[0].swap(if snapshot.wardrobe_on { 2 } else { 0 }, Relaxed);
    let previous_clothes = LUCIA_CLOTHES.swap(snapshot.lucia_clothes, Relaxed);
    let previous_restore = RESTORE.swap(false, Relaxed);
    let previous_swapped = SWAPPED[0].swap(SWAPPED[0].load(Relaxed) || key != "lucia", Relaxed);
    let previous_default = std::mem::replace(
        &mut *DEFAULT_OUTFIT.lock().unwrap_or_else(|e| e.into_inner()),
        snapshot.default_outfit.clone(),
    );
    let previous_native = std::mem::replace(
        &mut *NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner()),
        snapshot.native_presets.clone(),
    );
    let previous_user = std::mem::replace(
        &mut *USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner()),
        snapshot.user_presets.clone(),
    );
    let previous_favorites = std::mem::replace(
        &mut *FAVORITE_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()),
        snapshot.favorites.clone(),
    );
    let previous_recent = std::mem::replace(
        &mut *RECENT_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()),
        snapshot.recents.clone(),
    );
    if save() {
        return Ok(());
    }
    CHARACTER[0].store(previous_character, Relaxed);
    CUSTOM_MODEL.store(previous_custom, Relaxed);
    LOOK[0].store(previous_look, Relaxed);
    BODY[0].store(previous_body, Relaxed);
    PRESET_KIND.store(previous_kind, Relaxed);
    PRESET_ACTIVE.store(previous_active, Relaxed);
    WARDROBE_SLOT.store(previous_slot, Relaxed);
    WARDROBE[0].store(previous_wardrobe, Relaxed);
    LUCIA_CLOTHES.store(previous_clothes, Relaxed);
    RESTORE.store(previous_restore, Relaxed);
    SWAPPED[0].store(previous_swapped, Relaxed);
    *DEFAULT_OUTFIT.lock().unwrap_or_else(|e| e.into_inner()) = previous_default;
    *NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner()) = previous_native;
    *USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner()) = previous_user;
    *FAVORITE_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = previous_favorites;
    *RECENT_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = previous_recent;
    Err("无法写入配置，当前状态已回滚".to_owned())
}

pub fn look(lead: usize) -> usize {
    if lead == 0 && character_index(lead) >= roster(lead).len() {
        return crate::photos::get(character_index(lead).saturating_sub(roster(lead).len()))
            .map_or(0, |row| row.index);
    }
    LOOK[lead].load(Relaxed)
}

/// Whether the game's own composed outfits (its wardrobe, barber, shops, a save's) go on a
/// lead who wears a character. AUTO is Lucia's only; for Jason it counts as ON.
pub fn wardrobe(lead: usize) -> Wardrobe {
    match WARDROBE[lead].load(Relaxed) {
        1 => Wardrobe::On,
        2 => Wardrobe::Auto,
        _ => Wardrobe::Off,
    }
}

/// The mod off: nobody is dressed in another look, and Lucia gets her own look back.
pub fn restore() -> bool {
    RESTORE.load(Relaxed)
}

/// Whether a lead has ever played as another character (see [`SWAPPED`]).
pub fn swapped(lead: usize) -> bool {
    SWAPPED[lead].load(Relaxed)
}

/// Whether the character a lead plays as is shown as that lead (the two swap places).
pub fn swap_places() -> bool {
    PLACES.load(Relaxed)
}

const HEAD: &str = "\
; The Protagonist Swap mod, multi-character build (no menu). Read again every second while the game runs: edit, save, it applies.
; mod: on, or off (both leads as the game has them; set off, save and load once before removing the mod).
; lucia = lucia, mandy, vicki, or bailey. These are the four supported fixed models.
; The protagonist panel also has thirty player-recorded custom model slots. They are applied as a
; complete safe appearance over the current player skeleton, and live switch without a reload.
; Use Toggle Outfit to switch between the selected model's native clothes and the player's
; currently worn clothes. Set Default supplies the player-side fallback when the model's native
; outfit is already being worn.
; lucia_look: the selected character's ordinary wardrobe look.
; wardrobe: off (always the look above) or on (the game's wardrobe, barber and shops on Mandy).
; lucia_clothes: on, Lucia's own outfits (the save's, the story's) go on Mandy's body, clothes only (needs wardrobe = on); off, Mandy's own outfit in their place.
; lucia_preset: remembers the last panel slot. It is NOT auto-applied on startup or save load;
; the game's original outfit stays visible until the player clicks a panel preset in that world.
; ui_language: zh (default) or en; the panel also has a language toggle.
; ui_style: list (default) or wheel; both use = to open and close the panel.
; Mandy's nine native clothes are an ADDITIVE preset list. They never replace, intercept or
; rename any of the game's original Saved-outfit rows.
; The mod-side panel has 18 persistent slots: wardrobe_1 through wardrobe_9 are Mandy's native
; clothes; wardrobe_10 through wardrobe_18 are the player's own saved clothes, stored separately.
; The 300 guest looks load directly from stable component:state records and never require their source ped
; to appear first. Mandy may carry the source look's hair, brows, lashes and classified make-up.
; Press = over the game to open the translated modal panel; select a slot, then click
; “Apply selected outfit” or double-click the slot.
; Applying activates that preset for the current world; changing clothes in the game wardrobe,
; switching models, or loading a save returns clothing priority to the game's original outfit.
; F9 remains Vodka's performance overlay and F10 remains Vodka's menu.
; lucia_preset_slot: the selected wardrobe preset number, 1 through 18.
; lucia_native_preset_1 ... _9: Mandy's native clothes imported as stable hashes.
; lucia_user_preset_1 ... _9: the player's own clothes saved as stable hashes.
; These store hashes, not process memory addresses, so outfits survive a restart.
; jason, jason_look, jason_wardrobe: Jason stays himself in this build.
; swap_places: on, Mandy's own place in the story is shown as Lucia (no doubles in scenes); off, as the game has them.
; lucia_body: theirs builds Lucia from Mandy's complete model and skeleton while lending Lucia's
; identity, voice, melee, health, stamina and focus to that record. own keeps the appearance-only
; model. Change it, save the file, then load a save. jason_body stays own in this build.
; lucia_default_outfit: legacy default outfit, preserved for compatibility.
; It never auto-overrides the save's original clothing at startup or model rebuild.
; lucia_original_outfit: legacy single-model backup used only for migration.
; lucia_original_outfit_lucia / _mandy / _vicki / _bailey and
; lucia_original_outfit_custom_01 ... _30: independent original-game clothes and portable
; appearance (hair, make-up, nails, tattoos, removable accessories) for each complete model.
; lucia_portable_grooming: original-game nails and tattoos shared by every selectable model.
; lucia_favorite_outfits: comma-separated one-based outfit cards marked with the star button.
; lucia_recent_outfits: comma-separated one-based recently requested outfit cards, newest first.
; lucia_custom_model: 0 for a fixed model, or 1 through 30 for a live-recorded appearance slot.
; lucia_was_swapped, jason_was_swapped: kept by the mod (yes once that lead has played as someone else: only then is their own look given back).
";

pub fn file() -> Option<PathBuf> {
    crate::SELF_PATH
        .get()
        .map(|p| p.with_file_name("protagonist-swap.ini"))
}

fn text_now() -> String {
    let head: String = HEAD.lines().map(|l| format!("{l}\r\n")).collect();
    let mut text = format!(
        "{head}mod = {}\r\nui_language = {}\r\nui_style = {}\r\nlucia = {}\r\nlucia_look = {}\r\nlucia_preset = {}\r\nlucia_preset_slot = {}\r\nwardrobe = {}\r\nlucia_clothes = {}\r\nlucia_custom_model = {}\r\nlucia_default_outfit = {}\r\nlucia_original_outfit = {}\r\nlucia_favorite_outfits = {}\r\nlucia_recent_outfits = {}\r\njason = {}\r\njason_look = {}\r\njason_wardrobe = {}\r\nswap_places = {}\r\nlucia_was_swapped = {}\r\njason_was_swapped = {}\r\nlucia_body = {}\r\njason_body = {}\r\n",
        if restore() { "off" } else { "on" },
        if ui_is_english() { "en" } else { "zh" },
        if ui_is_wheel() { "wheel" } else { "list" },
        character(0).id,
        look(0),
        preset_text(),
        wardrobe_slot() + 1,
        if wardrobe(0) == Wardrobe::Off { "off" } else { "on" },
        if lucia_clothes() { "on" } else { "off" },
        CUSTOM_MODEL.load(Relaxed),
        outfit_value(default_outfit().as_ref()),
        outfit_value(legacy_original_outfit().as_ref()),
        slot_list_value(&favorite_outfit_slots()),
        slot_list_value(&recent_outfit_slots()),
        character(1).id,
        look(1),
        if wardrobe(1) == Wardrobe::Off { "off" } else { "on" },
        if swap_places() { "on" } else { "off" },
        if swapped(0) { "yes" } else { "no" },
        if swapped(1) { "yes" } else { "no" },
        body_text(0),
        body_text(1),
    );
    let grooming = PORTABLE_GROOMING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    text.push_str(&format!(
        "lucia_portable_grooming = {}\r\n",
        grooming_value(grooming.as_ref())
    ));
    let originals = ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner());
    for slot in 0..ORIGINAL_OUTFIT_SLOT_COUNT {
        let Some(outfit) = originals.get(slot).and_then(Option::as_ref) else {
            continue;
        };
        if let Some(key) = original_outfit_key(slot) {
            text.push_str(&format!("{key} = {}\r\n", outfit_value(Some(outfit))));
        }
    }
    let native = NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
    for i in 0..NATIVE_PRESET_SLOTS {
        text.push_str(&format!(
            "lucia_native_preset_{} = {}\r\n",
            i + 1,
            outfit_value(native.get(i).and_then(Option::as_ref))
        ));
    }
    let slots = USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
    for i in USER_PRESET_START..PRESET_SLOTS {
        text.push_str(&format!(
            "lucia_user_preset_{} = {}\r\n",
            i - USER_PRESET_START + 1,
            outfit_value(slots.get(i).and_then(Option::as_ref))
        ));
    }
    text
}

fn summary() -> String {
    format!(
        "settings: mod {}, UI language {}, Lucia as {} look {}, preset {}, custom model {}, wardrobe slot {}, wardrobe {:?}, Lucia's clothes {}, Jason as {} look {}, wardrobe {:?}, swap places {}",
        if restore() { "OFF" } else { "ON" },
        if ui_is_english() { "English" } else { "Chinese" },
        character(0).name,
        look(0),
        preset_text(),
        custom_model().map_or_else(|| "off".to_string(), |slot| format!("slot {}", slot + 1)),
        wardrobe_slot() + 1,
        wardrobe(0),
        if lucia_clothes() { "ON" } else { "OFF" },
        character(1).name,
        look(1),
        wardrobe(1),
        if swap_places() { "ON" } else { "OFF" }
    )
}

/// The preset line written to the file. The selected Mandy look is also kept in `lucia_look`, so
/// older builds still see the same clothing if this DLL is replaced.
fn preset_text() -> String {
    const MANDY: [&str; 9] = [
        "mandy_1", "mandy_2", "mandy_3", "mandy_4", "mandy_5", "mandy_6", "mandy_7", "mandy_8",
        "mandy_9",
    ];
    match PRESET_KIND.load(Relaxed) {
        PRESET_MANDY => MANDY[look(0).min(MANDY.len() - 1)].to_string(),
        PRESET_WARDROBE => format!("wardrobe_{}", wardrobe_slot() + 1),
        _ => "user".to_string(),
    }
}

/// Leave Mandy's isolated native presets and let the saved/user wardrobe outfit take over again.
/// Clothing presets are independent from the selected protagonist model, so this must never clear
/// `CUSTOM_MODEL`; only an explicit model choice may change which model owns the body.
pub fn select_user_preset() -> bool {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = PRESET_KIND.swap(PRESET_USER, Relaxed);
    let previous_active = PRESET_ACTIVE.swap(false, Relaxed);
    if !save() {
        PRESET_KIND.store(previous, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        false
    } else {
        true
    }
}

/// Put one of Mandy's native looks on once without leaving a fixed-preset lock behind. The
/// selected look is stored as Lucia's current look, but `lucia_preset` stays `user`, so the
/// game's own wardrobe, shops and saved outfits can change the visible clothes afterwards. This
/// one-shot clothing action must not change the selected fixed or custom model.
#[cfg(test)]
pub fn select_native_look_once(index: usize) -> bool {
    let index = index.min(NATIVE_PRESET_SLOTS - 1);
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous_look = LOOK[0].swap(index, Relaxed);
    let previous_slot = WARDROBE_SLOT.swap(index, Relaxed);
    let previous_kind = PRESET_KIND.swap(PRESET_USER, Relaxed);
    let previous_active = PRESET_ACTIVE.swap(false, Relaxed);
    if !save() {
        LOOK[0].store(previous_look, Relaxed);
        WARDROBE_SLOT.store(previous_slot, Relaxed);
        PRESET_KIND.store(previous_kind, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        false
    } else {
        true
    }
}

/// Select and activate one of the mod-side wardrobe slots when it has an outfit. An empty slot
/// only changes the selected number, so the visible user outfit is never blanked while browsing.
/// Like every clothing action, it preserves the currently selected fixed or custom model.
pub fn select_wardrobe_preset(index: usize) -> bool {
    let index = index.min(PRESET_SLOTS - 1);
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous_slot = WARDROBE_SLOT.swap(index, Relaxed);
    let previous_kind = PRESET_KIND.load(Relaxed);
    let previous_active = PRESET_ACTIVE.load(Relaxed);
    // Selecting an empty slot must also leave an older fixed preset; otherwise the old preset's
    // lock remains active while the UI says the new slot is selected.
    let kind = wardrobe_preset_kind(index);
    PRESET_KIND.store(kind, Relaxed);
    PRESET_ACTIVE.store(kind != PRESET_USER, Relaxed);
    if !save() {
        WARDROBE_SLOT.store(previous_slot, Relaxed);
        PRESET_KIND.store(previous_kind, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        false
    } else {
        true
    }
}

fn wardrobe_preset_kind(index: usize) -> u8 {
    if user_preset_filled(index) {
        PRESET_WARDROBE
    } else {
        PRESET_USER
    }
}

/// Store an outfit without altering the active outfit, preset selection, or model.
pub fn record_player_outfit(index: usize, outfit: SavedOutfit) -> bool {
    if !is_player_preset_slot(index) || outfit.pieces.is_empty() {
        return false;
    }
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = {
        let mut slots = USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        ensure_slots(&mut slots);
        slots[index].replace(outfit)
    };
    if save() {
        true
    } else {
        USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner())[index] = previous;
        false
    }
}

/// Save the current outfit into a slot and make it the selected preset (legacy entry point).
#[allow(dead_code)]
pub fn save_user_preset(index: usize, outfit: SavedOutfit) -> bool {
    let index = index.clamp(USER_PRESET_START, PRESET_SLOTS - 1);
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous = {
        let mut slots = USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        ensure_slots(&mut slots);
        slots[index].replace(outfit)
    };
    let previous_slot = WARDROBE_SLOT.swap(index, Relaxed);
    let previous_kind = PRESET_KIND.swap(PRESET_WARDROBE, Relaxed);
    let previous_active = PRESET_ACTIVE.swap(true, Relaxed);
    if !save() {
        USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner())[index] = previous;
        WARDROBE_SLOT.store(previous_slot, Relaxed);
        PRESET_KIND.store(previous_kind, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        false
    } else {
        true
    }
}

/// Remove a slot. If it was on screen, return to the captured current user outfit.
#[allow(dead_code)]
pub fn clear_user_preset(index: usize) -> bool {
    let index = index.clamp(USER_PRESET_START, PRESET_SLOTS - 1);
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let previous_outfit = {
        let mut slots = USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        ensure_slots(&mut slots);
        slots[index].take()
    };
    let previous_slot = WARDROBE_SLOT.swap(index, Relaxed);
    let previous_kind = PRESET_KIND.load(Relaxed);
    let previous_active = PRESET_ACTIVE.load(Relaxed);
    if previous_kind == PRESET_WARDROBE {
        PRESET_KIND.store(PRESET_USER, Relaxed);
        PRESET_ACTIVE.store(false, Relaxed);
    }
    if !save() {
        USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner())[index] = previous_outfit;
        WARDROBE_SLOT.store(previous_slot, Relaxed);
        PRESET_KIND.store(previous_kind, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        false
    } else {
        true
    }
}

fn ensure_slots(slots: &mut Vec<Option<SavedOutfit>>) {
    slots.resize_with(PRESET_SLOTS, || None);
}

fn ensure_native_slots(slots: &mut Vec<Option<SavedOutfit>>) {
    slots.resize_with(NATIVE_PRESET_SLOTS, || None);
}

fn store_native_preset(
    slots: &mut Vec<Option<SavedOutfit>>,
    index: usize,
    outfit: &SavedOutfit,
) -> bool {
    if index >= NATIVE_PRESET_SLOTS || outfit.pieces.is_empty() {
        return false;
    }
    ensure_native_slots(slots);
    if slots[index].is_some() {
        return false;
    }
    slots[index] = Some(outfit.clone());
    true
}

/// Map a storage key to exactly one independent slot group. Legacy player key `_1` is moved
/// to player slot 10, while `_10` through `_18` remain accepted for already upgraded files.
fn preset_storage_for_key(key: &str) -> Option<PresetStorage> {
    if let Some(slot) = key
        .strip_prefix("lucia_native_preset_")
        .or_else(|| key.strip_prefix("native_preset_"))
        .and_then(|n| n.parse::<usize>().ok())
        .filter(|n| (1..=NATIVE_PRESET_SLOTS).contains(n))
    {
        return Some(PresetStorage::Native(slot - 1));
    }

    let slot = key
        .strip_prefix("lucia_user_preset_")
        .or_else(|| key.strip_prefix("user_preset_"))
        .and_then(|n| n.parse::<usize>().ok())?;
    if (1..=USER_PRESET_SLOTS).contains(&slot) {
        return Some(PresetStorage::User(USER_PRESET_START + slot - 1));
    }
    if (USER_PRESET_START + 1..=PRESET_SLOTS).contains(&slot) {
        return Some(PresetStorage::User(slot - 1));
    }
    None
}

fn outfit_value(outfit: Option<&SavedOutfit>) -> String {
    let Some(outfit) = outfit.filter(|o| !o.pieces.is_empty()) else {
        return "off".to_string();
    };
    let pieces = outfit
        .pieces
        .iter()
        .map(|(component, wardrobe)| format!("{component:08x}:{wardrobe:08x}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{:08x}|{pieces}", outfit.filed)
}

fn parse_outfit(value: &str) -> Option<SavedOutfit> {
    if matches!(value, "off" | "none" | "0" | "") {
        return None;
    }
    const MAX_OUTFIT_VALUE_LEN: usize = 4096;
    const MAX_OUTFIT_PIECES: usize = 128;
    if value.len() > MAX_OUTFIT_VALUE_LEN {
        return None;
    }
    let (filed, pieces) = value.split_once('|')?;
    if pieces.contains('|') {
        return None;
    }
    let hex32 = |s: &str| {
        let s = s.trim();
        let s = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        (!s.is_empty() && s.len() <= 8)
            .then(|| u32::from_str_radix(s, 16).ok())
            .flatten()
    };
    let filed = hex32(filed)?;
    if filed == 0 {
        return None;
    }
    let tokens: Vec<_> = pieces.split(',').collect();
    if tokens.is_empty() || tokens.len() > MAX_OUTFIT_PIECES {
        return None;
    }
    let pieces: Vec<ClothingPiece> = tokens
        .into_iter()
        .map(|piece| {
            let (component, wardrobe) = piece.trim().split_once(':')?;
            if wardrobe.contains(':') {
                return None;
            }
            let component = hex32(component)?;
            let wardrobe = hex32(wardrobe)?;
            (component != 0 && wardrobe != 0).then_some((component, wardrobe))
        })
        .collect::<Option<_>>()?;
    (!pieces.is_empty()).then_some(SavedOutfit { filed, pieces })
}

fn grooming_value(grooming: Option<&SavedGrooming>) -> String {
    let Some(grooming) = grooming else {
        return "off".to_owned();
    };
    if grooming.pieces.is_empty() {
        return "none".to_owned();
    }
    let mut pieces = grooming.pieces.clone();
    pieces.sort_unstable();
    pieces.dedup();
    pieces
        .into_iter()
        .map(|(component, wardrobe)| format!("{component:08x}:{wardrobe:08x}"))
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_grooming(value: &str) -> Option<Option<SavedGrooming>> {
    let value = value.trim();
    if matches!(value, "off" | "0" | "") {
        return Some(None);
    }
    if value == "none" {
        return Some(Some(SavedGrooming { pieces: Vec::new() }));
    }
    const MAX_GROOMING_VALUE_LEN: usize = 4096;
    const MAX_GROOMING_PIECES: usize = 128;
    if value.len() > MAX_GROOMING_VALUE_LEN {
        return None;
    }
    let hex32 = |s: &str| {
        let s = s.trim();
        let s = s
            .strip_prefix("0x")
            .or_else(|| s.strip_prefix("0X"))
            .unwrap_or(s);
        (!s.is_empty() && s.len() <= 8)
            .then(|| u32::from_str_radix(s, 16).ok())
            .flatten()
    };
    let tokens: Vec<_> = value.split(',').collect();
    if tokens.is_empty() || tokens.len() > MAX_GROOMING_PIECES {
        return None;
    }
    let mut pieces: Vec<ClothingPiece> = tokens
        .into_iter()
        .map(|piece| {
            let (component, wardrobe) = piece.trim().split_once(':')?;
            if wardrobe.contains(':') {
                return None;
            }
            let component = hex32(component)?;
            let wardrobe = hex32(wardrobe)?;
            (component != 0 && wardrobe != 0).then_some((component, wardrobe))
        })
        .collect::<Option<_>>()?;
    pieces.sort_unstable();
    pieces.dedup();
    Some(Some(SavedGrooming { pieces }))
}

fn slot_list_value(slots: &[usize]) -> String {
    if slots.is_empty() {
        return "off".to_owned();
    }
    slots
        .iter()
        .map(|slot| (slot + 1).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn parse_slot_list(value: &str, max_items: usize) -> Option<Vec<usize>> {
    let value = value.trim();
    if matches!(value, "off" | "none" | "0" | "") {
        return Some(Vec::new());
    }
    if value.len() > 2048 {
        return None;
    }
    let mut slots = Vec::new();
    for token in value.split(',') {
        let number = token.trim().parse::<usize>().ok()?;
        let slot = number.checked_sub(1)?;
        if slot >= OUTFIT_SLOT_COUNT {
            return None;
        }
        if !slots.contains(&slot) {
            slots.push(slot);
        }
        if slots.len() > max_items {
            return None;
        }
    }
    Some(slots)
}

/// Reads the file (writing one if there is none). Returns a line for the log when something
/// changed.
pub fn reload() -> Option<String> {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let path = file()?;
    let fresh_install = !path.exists();
    if fresh_install {
        let _ = std::fs::write(&path, text_now());
        FIRST_ENTRY_PENDING.store(true, Relaxed);
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let before = summary();
    // `lucia_preset = mandy_N` is authoritative for the selected native look. It is applied
    // after all lines so a nearby `lucia_look` can never override it by file order.
    let mut preset_selection: Option<u8> = None;
    let mut preset_look_selection: Option<usize> = None;
    let mut wardrobe_slot_selection: Option<usize> = None;
    let mut character_selection: Option<usize> = None;
    let mut look_selection = false;
    let mut migrate_removed = false;
    let mut parsed_native_slots = vec![None; NATIVE_PRESET_SLOTS];
    let mut parsed_slots = vec![None; PRESET_SLOTS];
    let mut parsed_default = None;
    let mut parsed_original = None;
    let mut parsed_original_slots = vec![None; ORIGINAL_OUTFIT_SLOT_COUNT];
    let mut parsed_grooming: Option<Option<SavedGrooming>> = None;
    let mut parsed_favorites: Option<Vec<usize>> = None;
    let mut parsed_recent: Option<Vec<usize>> = None;
    let mut custom_selection = None;
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
        let number = v.parse::<usize>().ok().filter(|n| *n < 128);
        let named = |lead: usize| named_character_index(lead, &v);
        match k.as_str() {
            "mod" => RESTORE.store(matches!(v.as_str(), "off" | "0"), Relaxed),
            "ui_language" | "language" => {
                if let Some(language) = parse_ui_language(&v) {
                    UI_LANGUAGE.store(language, Relaxed);
                }
            }
            "ui_style" | "panel_style" => {
                if let Some(style) = parse_ui_style(&v) {
                    UI_STYLE.store(style, Relaxed);
                }
            }
            "wardrobe" | "lucia_wardrobe" => WARDROBE[0].store(
                match v.as_str() {
                    // "on" is what "auto" was (and "auto" is still read): the menu has
                    // only OFF and ON for Lucia since 0.6.0.
                    "on" | "1" | "auto" => 2,
                    _ => 0,
                },
                Relaxed,
            ),
            "jason_wardrobe" => WARDROBE[1].store(
                if matches!(v.as_str(), "off" | "0") {
                    0
                } else {
                    1
                },
                Relaxed,
            ),
            "swap_places" => PLACES.store(matches!(v.as_str(), "on" | "1"), Relaxed),
            "lucia_clothes" => LUCIA_CLOTHES.store(!matches!(v.as_str(), "off" | "0"), Relaxed),
            "lucia_preset" | "preset" => {
                preset_look_selection = None;
                match v.as_str() {
                    "user" | "off" | "0" => preset_selection = Some(PRESET_USER),
                    "mandy" | "native" | "on" => {
                        preset_selection = Some(PRESET_MANDY);
                    }
                    _ => {
                        if let Some(n) = v
                            .strip_prefix("wardrobe_")
                            .or_else(|| v.strip_prefix("user_"))
                            .and_then(|n| n.parse::<usize>().ok())
                            .filter(|n| (1..=PRESET_SLOTS).contains(n))
                        {
                            WARDROBE_SLOT.store(n - 1, Relaxed);
                            // Slot contents may appear later in the same INI read. Resolve whether
                            // the locked preset is valid only after all slot lines have been parsed.
                            preset_selection = Some(PRESET_WARDROBE);
                            continue;
                        }
                        if let Some(n) = v
                            .strip_prefix("mandy_")
                            .or_else(|| v.strip_prefix("mandy"))
                            .and_then(|n| n.parse::<usize>().ok())
                            .filter(|n| (1..=9).contains(n))
                        {
                            look_selection = true;
                            preset_look_selection = Some(n - 1);
                            preset_selection = Some(PRESET_MANDY);
                        }
                    }
                }
            }
            "lucia_preset_slot" => {
                if let Some(n) = number.filter(|n| (1..=PRESET_SLOTS).contains(n)) {
                    wardrobe_slot_selection = Some(n - 1);
                }
            }
            "lucia_default_outfit" => parsed_default = parse_outfit(&v),
            "lucia_original_outfit" => parsed_original = parse_outfit(&v),
            "lucia_portable_grooming" => {
                if let Some(grooming) = parse_grooming(&v) {
                    parsed_grooming = Some(grooming);
                }
            }
            "lucia_favorite_outfits" => {
                if let Some(slots) = parse_slot_list(&v, OUTFIT_SLOT_COUNT) {
                    parsed_favorites = Some(slots);
                }
            }
            "lucia_recent_outfits" => {
                if let Some(slots) = parse_slot_list(&v, MAX_RECENT_OUTFITS) {
                    parsed_recent = Some(slots);
                }
            }
            "lucia_custom_model" => {
                custom_selection = parse_custom_model(&v);
            }
            "lucia_body" => BODY[0].store(v == "theirs", Relaxed),
            "jason_body" => BODY[1].store(v == "theirs", Relaxed),
            "lucia_was_swapped" => {
                // Never taken back by the file: once yes, yes.
                if matches!(v.as_str(), "yes" | "on" | "1") {
                    SWAPPED[0].store(true, Relaxed);
                }
            }
            "jason_was_swapped" => {
                if matches!(v.as_str(), "yes" | "on" | "1") {
                    SWAPPED[1].store(true, Relaxed);
                }
            }
            // `look` is alpha 4.0's name for Lucia's.
            "look" | "lucia_look" => {
                if let Some(n) = number {
                    LOOK[0].store(n, Relaxed);
                    look_selection = true;
                }
            }
            "jason_look" => {
                if let Some(n) = number {
                    LOOK[1].store(n, Relaxed);
                }
            }
            "lucia" => {
                if let Some(i) = named(0) {
                    character_selection = Some(i);
                } else if removed(&v) || v.starts_with("photo") {
                    migrate_removed = true;
                    character_selection = Some(1);
                }
            }
            "jason" => {
                if let Some(i) = named(1) {
                    CHARACTER[1].store(i, Relaxed);
                }
            }
            _ => {
                if let Some(slot) = original_outfit_slot_for_key(&k) {
                    parsed_original_slots[slot] = parse_outfit(&v);
                } else {
                    match preset_storage_for_key(&k) {
                        Some(PresetStorage::Native(slot)) => {
                            parsed_native_slots[slot] = parse_outfit(&v);
                        }
                        Some(PresetStorage::User(slot)) => {
                            parsed_slots[slot] = parse_outfit(&v);
                        }
                        None => {}
                    }
                }
            }
        }
    }
    if let Some(slot) = wardrobe_slot_selection {
        WARDROBE_SLOT.store(slot, Relaxed);
    }
    if let Some(index) = character_selection {
        CHARACTER[0].store(index, Relaxed);
        if migrate_removed || !look_selection {
            LOOK[0].store(0, Relaxed);
        }
        if migrate_removed || index >= roster(0).len() {
            BODY[0].store(true, Relaxed);
            if migrate_removed {
                preset_selection = Some(PRESET_USER);
            }
        }
    }
    {
        let mut slots = NATIVE_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        *slots = parsed_native_slots;
    }
    {
        let mut slots = USER_PRESETS.lock().unwrap_or_else(|e| e.into_inner());
        *slots = parsed_slots;
    }
    *DEFAULT_OUTFIT.lock().unwrap_or_else(|e| e.into_inner()) = parsed_default;
    if let Some(slots) = parsed_favorites {
        *FAVORITE_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = slots;
    }
    if let Some(slots) = parsed_recent {
        *RECENT_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = slots;
    }
    if let Some(custom) = custom_selection {
        CUSTOM_MODEL.store(custom, Relaxed);
    }
    let legacy_original = parsed_original;
    let migrated_legacy_original =
        legacy_original.is_some() && parsed_original_slots.iter().all(Option::is_none);
    if let Some(legacy) = legacy_original.as_ref() {
        // Only upgrade a file that has no per-model records yet. Once model-specific records are
        // present, the old single value is historical and must never be copied to a newly selected
        // model.
        if parsed_original_slots.iter().all(Option::is_none) {
            if let Some(slot) = original_outfit_slot_for_model(&selected_original_model_id()) {
                parsed_original_slots[slot] = Some(legacy.clone());
            }
        }
    }
    *ORIGINAL_OUTFIT.lock().unwrap_or_else(|e| e.into_inner()) = legacy_original;
    let mut seeded_grooming: Vec<ClothingPiece> = Vec::new();
    if parsed_grooming.is_none() {
        for outfit in parsed_original_slots.iter().flatten() {
            for &(component, wardrobe) in &outfit.pieces {
                if (crate::zrox::is_nails(component) || crate::zrox::is_tattoo(component))
                    && !seeded_grooming.contains(&(component, wardrobe))
                {
                    seeded_grooming.push((component, wardrobe));
                }
            }
        }
        seeded_grooming.sort_unstable();
    }
    *ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = parsed_original_slots;
    if let Some(grooming) = parsed_grooming {
        *PORTABLE_GROOMING.lock().unwrap_or_else(|e| e.into_inner()) = grooming;
    } else if PORTABLE_GROOMING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_none()
    {
        *PORTABLE_GROOMING.lock().unwrap_or_else(|e| e.into_inner()) = Some(SavedGrooming {
            pieces: seeded_grooming,
        });
    }
    if let Some(kind) = preset_selection {
        // A slot may refer to user presets parsed later in the file.
        let kind = if kind == PRESET_WARDROBE && !user_preset_filled(wardrobe_slot()) {
            PRESET_USER
        } else {
            kind
        };
        PRESET_KIND.store(kind, Relaxed);
        if kind == PRESET_USER || RESTORE.load(Relaxed) {
            PRESET_ACTIVE.store(false, Relaxed);
        }
    }
    if RESTORE.load(Relaxed) {
        PRESET_ACTIVE.store(false, Relaxed);
    }
    if preset_selection == Some(PRESET_MANDY) {
        if let Some(look) = preset_look_selection {
            // Apply after every ordinary `lucia_look` line so the preset wins regardless of
            // ordering in a hand-edited file.
            LOOK[0].store(look, Relaxed);
        }
    }
    // A file of an earlier version, or one written by hand, with a character for Lucia: she has
    // played as someone else. Kept in the file from here on.
    let mut save_migration = migrate_removed || migrated_legacy_original;
    for lead in 0..LEADS {
        if character(lead).key != 0 && !SWAPPED[lead].swap(true, Relaxed) {
            save_migration = true;
        }
    }
    if save_migration {
        save();
    }
    let after = summary();
    (after != before).then_some(after)
}

fn removed(id: &str) -> bool {
    matches!(
        id,
        "finalchapter"
            | "cassie"
            | "jenna"
            | "kingfishers"
            | "kolt"
            | "guardia"
            | "delights"
            | "tickets"
            | "pinkbeck"
            | "sports919"
            | "bondage919"
            | "blue919"
            | "bar919"
            | "red919"
            | "streetwoman"
            | "boutique"
    )
}

/// Writes the file with the current values (to a new file, then put in place, so that a read
/// never sees half of it). Called with [`FILE`] held.
fn save() -> bool {
    let Some(path) = file() else {
        return false;
    };
    let tmp = path.with_extension("ini.new");
    if std::fs::write(&tmp, text_now()).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
        true
    } else {
        let _ = std::fs::remove_file(&tmp);
        false
    }
}

fn validate_settings_text(text: &str) -> Result<(), String> {
    if text.is_empty() || text.len() > 1024 * 1024 {
        return Err("配置文件为空或过大".to_owned());
    }
    let mut saw_mod = false;
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or("").trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let value = value.trim();
        if key == "mod" {
            saw_mod = matches!(
                value.to_ascii_lowercase().as_str(),
                "on" | "off" | "1" | "0"
            );
        }
        if key == "lucia_default_outfit"
            || key == "lucia_original_outfit"
            || original_outfit_slot_for_key(&key).is_some()
        {
            let lower = value.to_ascii_lowercase();
            if !matches!(lower.as_str(), "off" | "none" | "0" | "")
                && parse_outfit(&lower).is_none()
            {
                return Err(format!("配置中的服装字段无效：{key}"));
            }
        }
        if key == "lucia_favorite_outfits" && parse_slot_list(&value, OUTFIT_SLOT_COUNT).is_none() {
            return Err("收藏列表格式无效".to_owned());
        }
        if key == "lucia_portable_grooming" && parse_grooming(&value.to_ascii_lowercase()).is_none()
        {
            return Err("配置中的原版指甲/纹身字段无效".to_owned());
        }
        if key == "lucia_recent_outfits" && parse_slot_list(&value, MAX_RECENT_OUTFITS).is_none() {
            return Err("最近使用列表格式无效".to_owned());
        }
        if key == "lucia_custom_model" && parse_custom_model(&value.to_ascii_lowercase()).is_none()
        {
            return Err("自定义模型槽格式无效".to_owned());
        }
    }
    if !saw_mod {
        return Err("配置中缺少有效的 mod 开关".to_owned());
    }
    Ok(())
}

fn settings_backup_dir() -> Option<PathBuf> {
    file()?
        .parent()
        .map(|parent| parent.join("settings-backups"))
}

fn latest_settings_backup() -> Option<PathBuf> {
    let dir = settings_backup_dir()?;
    let mut files: Vec<(SystemTime, String, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            if !name.starts_with("MandysCharacterStudio-settings-")
                || path.extension().and_then(|ext| ext.to_str()) != Some("ini")
            {
                return None;
            }
            let modified = entry.metadata().ok()?.modified().ok()?;
            Some((modified, name, path))
        })
        .collect();
    files.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    files.pop().map(|(_, _, path)| path)
}

/// Write a timestamped copy of the current settings. The copy contains stable component/model
/// hashes only and never contains a game save or a runtime pointer.
pub fn export_settings_backup() -> Result<PathBuf, String> {
    let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let settings_path = file().ok_or_else(|| "无法确定 Mod 配置目录".to_owned())?;
    if !save() {
        return Err("无法写入当前配置".to_owned());
    }
    let dir = settings_backup_dir().ok_or_else(|| "无法确定备份目录".to_owned())?;
    std::fs::create_dir_all(&dir).map_err(|error| format!("无法创建备份目录：{error}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut backup = dir.join(format!("MandysCharacterStudio-settings-{stamp}.ini"));
    let mut suffix = 1;
    while backup.exists() {
        backup = dir.join(format!(
            "MandysCharacterStudio-settings-{stamp}-{suffix}.ini"
        ));
        suffix += 1;
    }
    std::fs::copy(&settings_path, &backup).map_err(|error| format!("无法复制配置备份：{error}"))?;
    Ok(backup)
}

pub fn has_settings_backup() -> bool {
    latest_settings_backup().is_some()
}

/// Restore the newest validated settings backup. The current settings are never replaced by a
/// missing, oversized or malformed file, and the active game save is never touched.
pub fn restore_latest_settings_backup() -> Result<PathBuf, String> {
    let backup = latest_settings_backup().ok_or_else(|| "尚未导出配置备份".to_owned())?;
    let text =
        std::fs::read_to_string(&backup).map_err(|error| format!("无法读取配置备份：{error}"))?;
    validate_settings_text(&text)?;
    {
        let _held = FILE.lock().unwrap_or_else(|e| e.into_inner());
        let path = file().ok_or_else(|| "无法确定 Mod 配置目录".to_owned())?;
        let tmp = path.with_extension("ini.restore");
        if let Err(error) = std::fs::write(&tmp, &text) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("无法写入恢复配置：{error}"));
        }
        if let Err(error) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("无法替换当前配置：{error}"));
        }
    }
    reload();
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::{
        apply_custom_model_with_user_preset, consume_first_entry, deactivate_preset_for_world,
        ensure_slots, grooming_value, named_character_index, original_outfit_for,
        original_outfit_key, original_outfit_slot_for_key, original_outfit_slot_for_model,
        outfit_value, parse_grooming, parse_outfit, parse_slot_list, parse_ui_language,
        parse_ui_style, preset_state, preset_storage_for_key, roster, select_native_look_once,
        select_user_preset, select_wardrobe_preset, slot_label, slot_list_value,
        store_native_preset, validate_settings_text, wardrobe_preset, wardrobe_preset_kind,
        PresetStorage, SavedGrooming, SavedOutfit, CUSTOM_MODEL, FIRST_ENTRY_PENDING, LOOK,
        NATIVE_PRESET_SLOTS, ORIGINAL_OUTFITS, ORIGINAL_OUTFIT_SLOT_COUNT, OUTFIT_SLOT_COUNT,
        PRESET_ACTIVE, PRESET_KIND, PRESET_SLOTS, PRESET_USER, PRESET_WARDROBE, USER_PRESETS,
        USER_PRESET_START, WARDROBE_SLOT,
    };
    use std::sync::atomic::Ordering::Relaxed;

    #[test]
    fn a_fresh_install_bootstrap_is_consumed_exactly_once() {
        FIRST_ENTRY_PENDING.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(consume_first_entry());
        assert!(!consume_first_entry());
    }

    #[test]
    fn custom_model_slot_parser_keeps_legacy_ids_and_accepts_thirty() {
        for (number, (id, _, _)) in crate::photos::SLOTS.iter().enumerate() {
            assert_eq!(super::parse_custom_model(id), Some(number + 1));
            assert_eq!(crate::photos::slot(id), Some(number));
        }
        assert_eq!(super::parse_custom_model("30"), Some(30));
        assert_eq!(super::parse_custom_model("off"), Some(0));
        assert_eq!(super::parse_custom_model("custom31"), None);
        assert_eq!(super::parse_custom_model("custom00"), None);
    }

    #[test]
    fn original_outfits_have_independent_fixed_and_custom_model_keys() {
        let mut seen = Vec::new();
        for model in ["lucia", "mandy", "vicki", "bailey", "custom01", "custom30"] {
            let slot = original_outfit_slot_for_model(model).unwrap();
            let key = original_outfit_key(slot).unwrap();
            assert_eq!(original_outfit_slot_for_key(&key), Some(slot));
            assert!(!seen.contains(&key), "duplicate key for {model}: {key}");
            seen.push(key);
        }
        assert_eq!(original_outfit_slot_for_model("lucia"), Some(0));
        assert_eq!(original_outfit_slot_for_model("mandy"), Some(1));
        assert_eq!(original_outfit_slot_for_model("vicki"), Some(2));
        assert_eq!(original_outfit_slot_for_model("bailey"), Some(3));
        assert_eq!(original_outfit_slot_for_model("custom01"), Some(4));
        assert_eq!(
            original_outfit_slot_for_model("custom30"),
            Some(ORIGINAL_OUTFIT_SLOT_COUNT - 1)
        );
        assert_eq!(original_outfit_slot_for_model("custom31"), None);
        assert_eq!(
            original_outfit_slot_for_key("lucia_original_outfit_custom_30"),
            Some(ORIGINAL_OUTFIT_SLOT_COUNT - 1)
        );
    }

    #[test]
    fn original_outfits_store_each_model_independently() {
        let previous = ORIGINAL_OUTFITS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let mandy = SavedOutfit {
            filed: 0x1111_1111,
            pieces: vec![(0x0111_1111, 0x44e2_1c90)],
        };
        let vicki = SavedOutfit {
            filed: 0x2222_2222,
            pieces: vec![(0x0222_2222, 0x44e2_1c90)],
        };
        {
            let mut slots = ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner());
            slots.resize(ORIGINAL_OUTFIT_SLOT_COUNT, None);
            slots[original_outfit_slot_for_model("mandy").unwrap()] = Some(mandy.clone());
            slots[original_outfit_slot_for_model("vicki").unwrap()] = Some(vicki.clone());
        }
        assert_eq!(original_outfit_for("mandy"), Some(mandy));
        assert_eq!(original_outfit_for("vicki"), Some(vicki));
        assert_eq!(original_outfit_for("bailey"), None);
        assert_eq!(original_outfit_for("custom01"), None);
        *ORIGINAL_OUTFITS.lock().unwrap_or_else(|e| e.into_inner()) = previous;
    }

    #[test]
    fn clothing_presets_never_clear_the_selected_model() {
        let temp = std::env::temp_dir().join(format!(
            "protagonist-swap-settings-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&temp).unwrap();
        let _ = crate::SELF_PATH.set(temp.join("mandy-love.dll"));
        let previous_custom = CUSTOM_MODEL.swap(4, Relaxed);
        let previous_preset = PRESET_KIND.swap(PRESET_USER, Relaxed);
        let previous_active = PRESET_ACTIVE.swap(false, Relaxed);
        let previous_look = LOOK[0].swap(3, Relaxed);
        let previous_slot = WARDROBE_SLOT.swap(5, Relaxed);

        select_user_preset();
        assert_eq!(CUSTOM_MODEL.load(Relaxed), 4);
        select_native_look_once(2);
        assert_eq!(CUSTOM_MODEL.load(Relaxed), 4);
        select_wardrobe_preset(10);
        assert_eq!(CUSTOM_MODEL.load(Relaxed), 4);
        let slot = super::PRESET_SLOTS - 1;
        let old_outfit = super::user_preset(slot);
        let outfit = SavedOutfit {
            filed: 1,
            pieces: vec![(1, 2)],
        };
        let held = super::preset_state();
        assert!(!super::record_player_outfit(0, outfit.clone()));
        assert!(!super::record_player_outfit(slot + 1, outfit.clone()));
        assert!(super::record_player_outfit(slot, outfit.clone()));
        assert_eq!(super::user_preset(slot), Some(outfit));
        assert_eq!(super::preset_state(), held);
        assert_eq!(CUSTOM_MODEL.load(Relaxed), 4);
        USER_PRESETS.lock().unwrap()[slot] = old_outfit;

        apply_custom_model_with_user_preset(Some(2));
        assert_eq!(CUSTOM_MODEL.load(Relaxed), 3);
        assert_eq!(PRESET_KIND.load(Relaxed), PRESET_USER);
        assert!(!PRESET_ACTIVE.load(Relaxed));
        apply_custom_model_with_user_preset(None);
        assert_eq!(CUSTOM_MODEL.load(Relaxed), 0);
        assert_eq!(PRESET_KIND.load(Relaxed), PRESET_USER);
        assert!(!PRESET_ACTIVE.load(Relaxed));

        CUSTOM_MODEL.store(previous_custom, Relaxed);
        PRESET_KIND.store(previous_preset, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        LOOK[0].store(previous_look, Relaxed);
        WARDROBE_SLOT.store(previous_slot, Relaxed);
        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    fn selecting_an_empty_wardrobe_slot_releases_a_stale_fixed_preset_kind() {
        let _held = super::FILE.lock().unwrap();
        let index = USER_PRESET_START;
        let previous = {
            let mut slots = USER_PRESETS.lock().unwrap();
            ensure_slots(&mut slots);
            slots[index].take()
        };
        assert_eq!(wardrobe_preset_kind(index), PRESET_USER);
        {
            let mut slots = USER_PRESETS.lock().unwrap();
            slots[index] = Some(SavedOutfit {
                filed: 0x1234_5678,
                pieces: vec![(0x00f9_06ae, 0x44e2_1c90)],
            });
        }
        assert_ne!(wardrobe_preset_kind(index), PRESET_USER);
        USER_PRESETS.lock().unwrap()[index] = previous;
    }

    #[test]
    fn remembered_panel_selection_stays_inactive_until_clicked_again() {
        let _held = super::FILE.lock().unwrap();
        let previous_kind = PRESET_KIND.load(Relaxed);
        let previous_active = PRESET_ACTIVE.load(Relaxed);
        let previous_slot = WARDROBE_SLOT.load(Relaxed);

        PRESET_KIND.store(PRESET_WARDROBE, Relaxed);
        PRESET_ACTIVE.store(true, Relaxed);
        WARDROBE_SLOT.store(11, Relaxed);
        assert!(wardrobe_preset());
        assert_eq!(preset_state(), (PRESET_WARDROBE, 12));

        deactivate_preset_for_world();
        assert!(!wardrobe_preset());
        assert_eq!(preset_state(), (PRESET_USER, 0));
        assert_eq!(WARDROBE_SLOT.load(Relaxed), 11);

        PRESET_KIND.store(previous_kind, Relaxed);
        PRESET_ACTIVE.store(previous_active, Relaxed);
        WARDROBE_SLOT.store(previous_slot, Relaxed);
    }

    #[test]
    fn saved_outfit_round_trips_without_runtime_addresses() {
        let outfit = SavedOutfit {
            filed: 0xdf0a_8938,
            pieces: vec![(0xda41_b1ae, 0x44e2_1c90), (0xab51_fb35, 0x44e2_1c90)],
        };
        let text = outfit_value(Some(&outfit));
        assert_eq!(text, "df0a8938|da41b1ae:44e21c90,ab51fb35:44e21c90");
        assert_eq!(parse_outfit(&text), Some(outfit));
    }

    #[test]
    fn favorite_and_recent_slot_lists_use_bounded_one_based_values() {
        assert_eq!(slot_list_value(&[0, 8, 308]), "1,9,309");
        assert_eq!(slot_list_value(&[]), "off");
        assert_eq!(
            parse_slot_list("1, 9, 309", OUTFIT_SLOT_COUNT),
            Some(vec![0, 8, 308])
        );
        assert_eq!(parse_slot_list("off", 24), Some(Vec::new()));
        assert_eq!(parse_slot_list("0", 24), Some(Vec::new()));
        assert_eq!(parse_slot_list("310", OUTFIT_SLOT_COUNT), None);
        assert_eq!(parse_slot_list("1,invalid", 24), None);
        assert_eq!(parse_slot_list("1,2,1", 2), Some(vec![0, 1]));
        assert_eq!(parse_slot_list("1,2,3", 2), None);
    }

    #[test]
    fn settings_backup_validation_accepts_off_and_rejects_malformed_values() {
        assert!(validate_settings_text("mod = on\nlucia_default_outfit = off\n").is_ok());
        assert!(validate_settings_text("mod = on\nlucia_favorite_outfits = 1,9,309\n").is_ok());
        assert!(validate_settings_text("lucia_default_outfit = off\n").is_err());
        assert!(validate_settings_text("mod = maybe\n").is_err());
        assert!(validate_settings_text("mod = on\nlucia_favorite_outfits = 9999\n").is_err());
        assert!(validate_settings_text("mod = on\nlucia_default_outfit = invalid\n").is_err());
    }

    fn valid_character_profile(key: &str) -> super::CharacterProfileSnapshot {
        let character_index = roster(0)
            .iter()
            .position(|character| character.id == key)
            .unwrap();
        let outfit = SavedOutfit {
            filed: 0x1234_5678,
            pieces: vec![(0x00f9_06ae, 0x44e2_1c90)],
        };
        let mut native = vec![None; NATIVE_PRESET_SLOTS];
        native[0] = Some(outfit.clone());
        let mut user = vec![None; PRESET_SLOTS];
        user[USER_PRESET_START] = Some(outfit.clone());
        super::CharacterProfileSnapshot {
            character_index,
            custom_model: 0,
            look: 0,
            body_theirs: true,
            preset_kind: super::PRESET_MANDY,
            preset_active: true,
            wardrobe_slot: USER_PRESET_START,
            wardrobe_on: true,
            lucia_clothes: true,
            default_outfit: Some(outfit),
            native_presets: native,
            user_presets: user,
            favorites: vec![0, 8],
            recents: vec![8, 0],
        }
    }

    #[test]
    fn character_profiles_validate_role_bindings_and_stable_indices() {
        let mandy = valid_character_profile("mandy");
        assert!(super::validate_character_profile("mandy", &mandy).is_ok());
        assert!(super::validate_character_profile("vicki", &mandy).is_err());

        let mut duplicate_favorite = mandy.clone();
        duplicate_favorite.favorites = vec![2, 2];
        assert!(super::validate_character_profile("mandy", &duplicate_favorite).is_err());

        let mut empty_active_slot = mandy;
        empty_active_slot.preset_kind = super::PRESET_WARDROBE;
        empty_active_slot.wardrobe_slot = USER_PRESET_START + 1;
        assert!(super::validate_character_profile("mandy", &empty_active_slot).is_err());
    }

    #[test]
    fn empty_and_malformed_slots_are_ignored() {
        assert_eq!(parse_outfit("off"), None);
        assert_eq!(parse_outfit("df0a8938|"), None);
        assert_eq!(parse_outfit("not-an-outfit"), None);
        assert_eq!(parse_outfit("df0a8938|da41b1ae:44e21c90,broken"), None);
        assert_eq!(parse_outfit("df0a8938|da41b1ae:44e21c90,"), None);
        assert_eq!(parse_outfit("df0a8938|00000000:44e21c90"), None);
        assert_eq!(parse_outfit("00000000|da41b1ae:44e21c90"), None);
        assert_eq!(
            parse_outfit(&format!("df0a8938|{}", "a".repeat(4097))),
            None
        );
        assert_eq!(outfit_value(None), "off");
        assert_eq!(PRESET_SLOTS, 18);
    }

    #[test]
    fn native_and_player_slots_have_distinct_labels() {
        assert_eq!(NATIVE_PRESET_SLOTS, 9);
        assert_eq!(USER_PRESET_START, 9);
        assert_eq!(slot_label(0), "原版套装 1/9");
        assert_eq!(slot_label(8), "原版套装 9/9");
        assert_eq!(slot_label(9), "我的套装 1/9");
        assert_eq!(slot_label(17), "我的套装 9/9");
    }

    #[test]
    fn ui_language_parser_accepts_both_languages_and_keeps_unknown_values() {
        assert_eq!(parse_ui_language("zh"), Some(0));
        assert_eq!(parse_ui_language("ZH-CN"), Some(0));
        assert_eq!(parse_ui_language("en"), Some(1));
        assert_eq!(parse_ui_language("English"), Some(1));
        assert_eq!(parse_ui_language("auto"), None);
    }

    #[test]
    fn ui_style_parser_accepts_list_and_wheel_names() {
        assert_eq!(parse_ui_style("list"), Some(0));
        assert_eq!(parse_ui_style("compact"), Some(0));
        assert_eq!(parse_ui_style("wheel"), Some(1));
        assert_eq!(parse_ui_style("radial"), Some(1));
        assert_eq!(parse_ui_style("unknown"), None);
    }

    #[test]
    fn importing_mandy_only_mutates_the_native_storage() {
        let native_outfit = SavedOutfit {
            filed: 0x8241_e9c0,
            pieces: vec![(0xda41_b1ae, 0x44e2_1c90)],
        };
        let player_outfit = SavedOutfit {
            filed: 0xd7c0_cdff,
            pieces: vec![(0x9342_c964, 0x44e2_1c90)],
        };
        let mut native = vec![None; NATIVE_PRESET_SLOTS];
        let mut player = vec![None; PRESET_SLOTS];
        ensure_slots(&mut player);
        player[USER_PRESET_START] = Some(player_outfit.clone());

        assert!(store_native_preset(&mut native, 0, &native_outfit));
        assert_eq!(native[0], Some(native_outfit));
        assert_eq!(player[USER_PRESET_START], Some(player_outfit));
    }

    #[test]
    fn legacy_player_preset_one_migrates_to_player_slot_ten() {
        assert_eq!(
            preset_storage_for_key("lucia_user_preset_1"),
            Some(PresetStorage::User(USER_PRESET_START))
        );
        assert_eq!(
            preset_storage_for_key("lucia_user_preset_10"),
            Some(PresetStorage::User(USER_PRESET_START))
        );
        assert_eq!(
            preset_storage_for_key("lucia_native_preset_1"),
            Some(PresetStorage::Native(0))
        );
    }

    #[test]
    fn mandy_native_look_ids_are_not_reinterpreted_as_preset_hashes() {
        let native_look_ids: [u32; 9] = [
            0x8241_e9c0,
            0x181b_1544,
            0x6e97_c26c,
            0x6514_af66,
            0x52cf_0adb,
            0x4798_f46f,
            0x375a_53f2,
            0x2c29_3d90,
            0x19d7_98ed,
        ];
        for id in native_look_ids {
            assert_eq!(parse_outfit(&format!("{id:08x}")), None);
            assert_eq!(
                preset_storage_for_key(&format!("lucia_native_preset_{id:08x}")),
                None
            );
        }
    }

    #[test]
    fn nine_native_imports_keep_their_independent_slots() {
        let mut native = vec![None; NATIVE_PRESET_SLOTS];
        for index in 0..NATIVE_PRESET_SLOTS {
            let outfit = SavedOutfit {
                filed: 0x1000_0000 + index as u32,
                pieces: vec![(0x2000_0000 + index as u32, 0x44e2_1c90)],
            };
            assert!(store_native_preset(&mut native, index, &outfit));
        }
        for index in 0..NATIVE_PRESET_SLOTS {
            assert_eq!(
                native[index].as_ref().map(|outfit| outfit.filed),
                Some(0x1000_0000 + index as u32)
            );
        }
    }

    #[test]
    fn four_fixed_models_are_independent_of_npc_slots() {
        let characters = roster(0);
        assert_eq!(characters.len(), 4);
        assert_eq!(characters[0].id, "lucia");
        assert_eq!(characters[0].key, 0);
        assert_eq!(named_character_index(0, "mandy"), Some(1));
        assert_eq!(
            characters[named_character_index(0, "mandy").unwrap()].key,
            0x9546_0bfd_b390_7738
        );
        assert_eq!(named_character_index(0, "vicki"), Some(2));
        assert_eq!(
            characters[named_character_index(0, "vicki").unwrap()].key,
            0x6307_3d1e_e4a0_783a
        );
        assert_eq!(named_character_index(0, "bailey"), Some(3));
        assert_eq!(
            characters[named_character_index(0, "bailey").unwrap()].key,
            0xda23_469a_7cd6_714b
        );
        for removed in ["rita", "marissa", "erin", "courtney", "debora", "firewitch"] {
            assert_eq!(named_character_index(0, removed), None);
        }
        assert_eq!(named_character_index(0, "not-a-character"), None);
        for id in ["cassie", "guardia", "delights", "boutique", "finalchapter"] {
            assert!(super::removed(id));
            assert!(named_character_index(0, id).is_none());
        }
        assert_eq!(named_character_index(1, "photo01"), None);
    }

    #[test]
    fn portable_grooming_round_trips_as_stable_component_hashes() {
        let grooming = SavedGrooming {
            pieces: vec![(0x01d2_e4c8, 1), (0x027b_4b39, 1), (0x1c75_5e0f, 2)],
        };
        let encoded = grooming_value(Some(&grooming));
        assert_eq!(
            encoded,
            "01d2e4c8:00000001,027b4b39:00000001,1c755e0f:00000002"
        );
        assert_eq!(parse_grooming(&encoded), Some(Some(grooming)));
        assert_eq!(
            parse_grooming("none"),
            Some(Some(SavedGrooming { pieces: Vec::new() }))
        );
        assert_eq!(parse_grooming("off"), Some(None));
        assert_eq!(parse_grooming("not-a-piece"), None);
    }
}
