//! Each saved slot refers to one verified game wardrobe + look, even for a shared crowd model.
use crate::{mem, settings, wears};
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, OnceLock},
};

pub const SLOTS: [(&str, &str, &str); 30] = [
    ("custom01", "自定义模型 1", "现场扫描女性并保存"),
    ("custom02", "自定义模型 2", "现场扫描女性并保存"),
    ("custom03", "自定义模型 3", "现场扫描女性并保存"),
    ("custom04", "自定义模型 4", "现场扫描女性并保存"),
    ("custom05", "自定义模型 5", "现场扫描女性并保存"),
    ("custom06", "自定义模型 6", "现场扫描女性并保存"),
    ("custom07", "自定义模型 7", "自定义槽"),
    ("custom08", "自定义模型 8", "自定义槽"),
    ("custom09", "自定义模型 9", "自定义槽"),
    ("custom10", "自定义模型 10", "自定义槽"),
    ("custom11", "自定义模型 11", "自定义槽"),
    ("custom12", "自定义模型 12", "自定义槽"),
    ("custom13", "自定义模型 13", "自定义槽"),
    ("custom14", "自定义模型 14", "自定义槽"),
    ("custom15", "自定义模型 15", "自定义槽"),
    ("custom16", "自定义模型 16", "自定义槽"),
    ("custom17", "自定义模型 17", "自定义槽"),
    ("custom18", "自定义模型 18", "自定义槽"),
    ("custom19", "自定义模型 19", "自定义槽"),
    ("custom20", "自定义模型 20", "自定义槽"),
    ("custom21", "自定义模型 21", "自定义槽"),
    ("custom22", "自定义模型 22", "自定义槽"),
    ("custom23", "自定义模型 23", "自定义槽"),
    ("custom24", "自定义模型 24", "自定义槽"),
    ("custom25", "自定义模型 25", "自定义槽"),
    ("custom26", "自定义模型 26", "自定义槽"),
    ("custom27", "自定义模型 27", "自定义槽"),
    ("custom28", "自定义模型 28", "自定义槽"),
    ("custom29", "自定义模型 29", "自定义槽"),
    ("custom30", "自定义模型 30", "自定义槽"),
];

pub fn slot(id: &str) -> Option<usize> {
    if !id.starts_with("custom") {
        return None;
    }
    SLOTS.iter().position(|x| x.0 == id)
}

#[derive(Debug, PartialEq)]
pub struct Row {
    pub key: u64,
    pub filed: u32,
    pub kind: u32,
    pub index: usize,
    variation: u32,
    pub body: Vec<u32>,
    cue: &'static str,
}
impl Row {
    fn parse(line: &'static str) -> Option<Self> {
        let mut p = line.split_ascii_whitespace();
        let filed = u32::from_str_radix(p.next()?, 16).ok()?;
        let kind = u32::from_str_radix(p.next()?, 16).ok()?;
        let key = u64::from_str_radix(p.next()?, 16).ok()?;
        let index = p.next()?.parse().ok()?;
        let variation = u32::from_str_radix(p.next()?, 16).ok()?;
        let body = p
            .next()?
            .split(',')
            .map(|s| u32::from_str_radix(s, 16))
            .collect::<Result<Vec<_>, _>>()
            .ok()?;
        let cue = p.next()?;
        if p.next().is_some()
            || key == 0
            || settings::LEAD_KEYS.contains(&key)
            || filed == 0
            || index >= 128
            || body.len() < 3
        {
            return None;
        }
        Some(Self {
            key,
            filed,
            kind,
            index,
            variation,
            body,
            cue,
        })
    }
    pub fn matches(&self, look: &[u8; 16]) -> bool {
        look[..4] == self.kind.to_le_bytes()
            && look[4..8] == self.filed.to_le_bytes()
            && (look[8] & 15) == 4
    }
    fn encode(&self) -> String {
        format!(
            "{:08x} {:08x} {:016x} {} {:08x}",
            self.filed, self.kind, self.key, self.index, self.variation
        )
    }
}
type Look = &'static Row;
fn db() -> &'static HashMap<(u32, u32), Row> {
    static DB: OnceLock<HashMap<(u32, u32), Row>> = OnceLock::new();
    DB.get_or_init(|| {
        include_str!("npc-looks.tsv")
            .lines()
            .filter_map(Row::parse)
            .map(|r| ((r.filed, r.kind), r))
            .collect()
    })
}

/// Lookup one decoded catalogue row for unit tests and diagnostics. Runtime selection must still
/// go through [`by_id`], which additionally verifies that the saved slot still matches the row.
#[cfg(test)]
pub(crate) fn row_exact(filed: u32, kind: u32) -> Option<&'static Row> {
    db().get(&(filed, kind))
}

/// Every component that the decoded catalogue identifies as part of some model's head, eyes,
/// teeth, hands/feet or torso/body. This lets a player's free appearance keep arbitrary hair,
/// make-up, glasses and other accessories while rejecting body layers from a previously selected
/// model.
pub fn is_catalogue_body(component: u32) -> bool {
    static BODY: OnceLock<HashSet<u32>> = OnceLock::new();
    BODY.get_or_init(|| {
        db().values()
            .flat_map(|row| row.body.iter().copied())
            .collect()
    })
    .contains(&component)
}

fn decode(value: &str) -> Option<Look> {
    let mut p = value.split_ascii_whitespace();
    let row = db().get(&(
        u32::from_str_radix(p.next()?, 16).ok()?,
        u32::from_str_radix(p.next()?, 16).ok()?,
    ))?;
    (row.encode() == value).then_some(row)
}
type Saved = [Option<Look>; SLOTS.len()];
static SAVED: Mutex<Saved> = Mutex::new([None; SLOTS.len()]);
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SourceLook {
    pub look: [u8; 16],
    pub pieces: Vec<(u32, u32)>,
}
static SOURCES: OnceLock<Mutex<Vec<Option<SourceLook>>>> = OnceLock::new();

fn sources() -> &'static Mutex<Vec<Option<SourceLook>>> {
    SOURCES.get_or_init(|| Mutex::new((0..SLOTS.len()).map(|_| None).collect()))
}

fn source_path() -> Option<std::path::PathBuf> {
    Some(settings::file()?.with_file_name("mandy-model-cache.ini"))
}

fn encode_source(source: &SourceLook) -> String {
    let mut text = String::with_capacity(120 + source.pieces.len() * 12);
    for byte in source.look {
        text.push_str(&format!("{byte:02x}"));
    }
    for (component, state) in &source.pieces {
        text.push(' ');
        text.push_str(&format!("{component:08x}:{state:08x}"));
    }
    text
}

fn decode_source(value: &str) -> Option<SourceLook> {
    let mut fields = value.split_ascii_whitespace();
    let raw_look = fields.next()?;
    if raw_look.len() != 32 {
        return None;
    }
    let mut look = [0u8; 16];
    for (index, byte) in look.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&raw_look[index * 2..index * 2 + 2], 16).ok()?;
    }
    let mut pieces = Vec::new();
    for field in fields {
        let (component, state) = field.split_once(':')?;
        let piece = (
            u32::from_str_radix(component, 16).ok()?,
            u32::from_str_radix(state, 16).ok()?,
        );
        if !pieces.contains(&piece) {
            pieces.push(piece);
        }
    }
    (!pieces.is_empty()).then_some(SourceLook { look, pieces })
}

fn write_sources(cache: &[Option<SourceLook>]) -> Result<(), &'static str> {
    let mut text = String::new();
    for (index, item) in cache.iter().enumerate() {
        if let Some(source) = item {
            text.push_str(&format!("{} = {}\n", SLOTS[index].0, encode_source(source)));
        }
    }
    let dst = source_path().ok_or("找不到 MOD 目录")?;
    let tmp = dst.with_extension("ini.tmp");
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &dst))
        .map_err(|_| "未能写入 mandy-model-cache.ini")
}

pub(crate) fn source_look(id: &str) -> Option<SourceLook> {
    let index = slot(id)?;
    sources().lock().ok()?.get(index).and_then(Clone::clone)
}

pub(crate) fn remember_source_pieces(id: &str, look: [u8; 16], pieces: &[(u32, u32)]) -> bool {
    let Some(index) = slot(id) else {
        return false;
    };
    let Some(row) = get(index) else {
        return false;
    };
    if pieces.is_empty() || !row.matches(&look) {
        return false;
    }
    let current = SourceLook {
        look,
        pieces: pieces.to_vec(),
    };
    let Ok(mut cache) = sources().lock() else {
        return false;
    };
    if cache.get(index).and_then(Option::as_ref) == Some(&current) {
        return true;
    }
    let previous = cache[index].clone();
    cache[index] = Some(current);
    if write_sources(&cache).is_err() {
        cache[index] = previous;
        return false;
    }
    true
}

pub fn recorded(i: usize) -> bool {
    SAVED
        .lock()
        .is_ok_and(|s| s.get(i).is_some_and(Option::is_some))
}
pub fn get(i: usize) -> Option<Look> {
    SAVED.lock().ok()?.get(i).copied().flatten()
}
pub fn by_id(id: &str) -> Option<Look> {
    get(slot(id)?)
}
fn path() -> Option<std::path::PathBuf> {
    Some(settings::file()?.with_file_name("mandy-npcs.ini"))
}
pub fn load() {
    let _ = db();
    let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return;
    };
    let mut saved = [None; SLOTS.len()];
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if let Some(i) = slot(key.trim()) {
                saved[i] = decode(value.trim());
            }
        }
    }
    *SAVED.lock().unwrap_or_else(|e| e.into_inner()) = saved;
    let mut cached = vec![None; SLOTS.len()];
    if let Some(text) = source_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let Some(index) = slot(key.trim()) else {
                continue;
            };
            let Some(source) = decode_source(value.trim()) else {
                continue;
            };
            if saved
                .get(index)
                .and_then(|row| *row)
                .is_some_and(|row| row.matches(&source.look))
            {
                cached[index] = Some(source);
            }
        }
    }
    *sources().lock().unwrap_or_else(|e| e.into_inner()) = cached;
}
fn save(i: usize, row: Look) -> Result<(), &'static str> {
    let mut data = SAVED.lock().map_err(|_| "录入表忙")?;
    let mut copy = *data;
    copy[i] = Some(row);
    let mut text = String::new();
    for (n, item) in copy.iter().enumerate() {
        if let Some(entry) = item {
            text.push_str(&format!("{} = {}\n", SLOTS[n].0, entry.encode()));
        }
    }
    let dst = path().ok_or("找不到 MOD 目录")?;
    let tmp = dst.with_extension("ini.tmp");
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &dst))
        .map_err(|_| "未能写入 mandy-npcs.ini，原记录保留")?;
    *data = copy;
    if let Ok(mut cache) = sources().lock() {
        cache[i] = None;
        let _ = write_sources(&cache);
    }
    // A newly saved character must not inherit the original-game outfit remembered for the model
    // that previously occupied this custom slot.
    let _ = settings::forget_original_outfit_for(SLOTS[i].0);
    Ok(())
}

/// Delete one custom slot and ask the script-side streaming bridge to drop the model reference.
/// The game may still keep a model that is visibly in the world; only the mod-side reference and
/// cache are released, never live engine memory.
pub fn remove(i: usize) -> Result<Option<(u64, bool)>, &'static str> {
    if i >= SLOTS.len() {
        return Err("自定义模型槽不存在");
    }
    // Capture the active appearance before taking SAVED; settings::character() may read the
    // same table when the selected fixed character is itself a saved NPC.
    let active_model_key = settings::character(0).key;
    let active_custom_slot = settings::custom_model();
    let mut data = SAVED.lock().map_err(|_| "录入表忙")?;
    let mut copy = *data;
    let released = copy[i].map(|row| row.key);
    copy[i] = None;
    let mut text = String::new();
    for (n, item) in copy.iter().enumerate() {
        if let Some(entry) = item {
            text.push_str(&format!("{} = {}\n", SLOTS[n].0, entry.encode()));
        }
    }
    let dst = path().ok_or("找不到 MOD 目录")?;
    let tmp = dst.with_extension("ini.tmp");
    std::fs::write(&tmp, text)
        .and_then(|_| std::fs::rename(&tmp, &dst))
        .map_err(|_| "未能更新 mandy-npcs.ini，原记录保留")?;
    *data = copy;
    if let Ok(mut cache) = sources().lock() {
        cache[i] = None;
        let _ = write_sources(&cache);
    }
    let should_release = released.is_some_and(|key| {
        should_release_model(key, i, &copy, active_model_key, active_custom_slot)
    });
    if should_release {
        let key = released.expect("release decision requires a saved model key");
        wears::release_model(key);
    }
    let _ = settings::forget_original_outfit_for(SLOTS[i].0);
    Ok(released.map(|key| (key, should_release)))
}

fn should_release_model(
    key: u64,
    removed_slot: usize,
    remaining: &Saved,
    active_model_key: u64,
    active_custom_slot: Option<usize>,
) -> bool {
    key != 0
        && active_custom_slot != Some(removed_slot)
        && active_model_key != key
        && !remaining.iter().flatten().any(|row| row.key == key)
}

fn pos(row: &[u8]) -> Option<[f32; 3]> {
    let f = |i| Some(f32::from_le_bytes(row.get(i..i + 4)?.try_into().ok()?));
    let c = |i| Some(i16::from_le_bytes(row.get(i..i + 2)?.try_into().ok()?) as f32);
    let v = [f(112)? + 32.0 * c(124)?, f(116)? + 32.0 * c(126)?, f(120)?];
    v.iter().all(|v| v.is_finite()).then_some(v)
}
fn ptr(addr: usize) -> Option<usize> {
    let v = mem::u64(addr)? as usize;
    (0x10000..0x8000_0000_0000).contains(&v).then_some(v)
}

#[derive(Clone, Copy, Debug)]
struct Nearby {
    row: Look,
    distance: f32,
    entity: usize,
    generation: u32,
}

// Called only for a deliberate user scan on the game's tick, never from the window thread.
fn scan(base: usize) -> Option<Vec<Nearby>> {
    let player = ptr(base + 0xab56e38)?;
    let pool = ptr(base + 0xabb6918)?;
    let origin = ptr(pool)?;
    let cap = mem::u32(pool + 12)? as usize;
    if mem::u32(pool + 8)? != 256 || !(1..4096).contains(&cap) {
        return None;
    }
    let flags = ptr(pool + 40)?;
    let mask = mem::u32(pool + 48)?;
    let stride = mem::u32(base + 0xabbeecc)? as usize;
    if !(19..=512).contains(&stride) || mask == 0 {
        return None;
    }
    let map = ptr(base + 0xabbeed8)?;
    let comp = ptr(base + 0xabbeee8)? + 18 * 16;
    let start = ptr(comp)?;
    let width = mem::u64(comp + 8)? as usize;
    if !(72..=65536).contains(&width) {
        return None;
    }
    let mut bytes = vec![0; 256 * cap];
    let mut bits = vec![0; 4 * cap];
    let mut me = [0u8; 128];
    if !mem::bytes(origin, &mut bytes)
        || !mem::bytes(flags, &mut bits)
        || !mem::bytes(player, &mut me)
    {
        return None;
    }
    let [x, y, z] = pos(&me)?;
    let mut out = Vec::new();
    for (i, r) in bytes.chunks_exact(256).enumerate() {
        let entity = origin + i * 256;
        let generation = u32::from_le_bytes(bits[i * 4..i * 4 + 4].try_into().ok()?);
        if generation & mask != mask || r[48] != 3 || entity == player {
            continue;
        }
        let Some([a, b, c]) = pos(r) else { continue };
        let distance = ((a - x).powi(2) + (b - y).powi(2) + (c - z).powi(2)).sqrt();
        if !(0.05..=12.0).contains(&distance) {
            continue;
        }
        let Some(record) = ptr(entity + 32) else {
            continue;
        };
        let Some(filed) = mem::u32(record + 0x21c) else {
            continue;
        };
        let mut slot = [0; 2];
        if !mem::bytes(map + 2 * (i * stride + 18), &mut slot) {
            continue;
        }
        let slot = u16::from_le_bytes(slot);
        if slot == u16::MAX {
            continue;
        }
        let loc = start + width * slot as usize;
        if mem::u32(loc + 68) != Some(filed) {
            continue;
        }
        let Some(kind) = mem::u32(loc + 64) else {
            continue;
        };
        let Some(row) = db().get(&(filed, kind)) else {
            continue;
        };
        if wears::photo_record(row.key) == Some(record)
            && mem::u32(flags + 4 * i) == Some(generation)
        {
            out.push(Nearby {
                row,
                distance,
                entity,
                generation,
            });
        }
    }
    out.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    Some(out)
}

#[derive(Default)]
struct Pick {
    slot: Option<usize>,
    options: Vec<Nearby>,
    index: usize,
}
static PICK: Mutex<Pick> = Mutex::new(Pick {
    slot: None,
    options: Vec::new(),
    index: 0,
});
pub fn reset() {
    *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Pick::default();
}
pub fn focus(i: usize) {
    *PICK.lock().unwrap_or_else(|e| e.into_inner()) = Pick {
        slot: Some(i),
        ..Pick::default()
    };
}
pub fn current() -> Option<usize> {
    PICK.lock().ok()?.slot
}
pub fn candidate_count(slot: usize) -> usize {
    PICK.lock()
        .ok()
        .filter(|pick| pick.slot == Some(slot))
        .map_or(0, |pick| pick.options.len())
}
pub fn active_candidate_count() -> usize {
    PICK.lock()
        .ok()
        .filter(|pick| pick.slot.is_some())
        .map_or(0, |pick| pick.options.len())
}
pub fn candidate_summary(slot: usize) -> Option<String> {
    let p = PICK.lock().ok()?;
    if p.slot != Some(slot) {
        return None;
    }
    let candidate = p.options.get(p.index)?;
    Some(format!(
        "{}/{} · {:.1}m · #{}",
        p.index + 1,
        p.options.len(),
        candidate.distance,
        candidate.row.index
    ))
}
pub fn active_candidate_summary() -> Option<String> {
    let p = PICK.lock().ok()?;
    p.slot?;
    let candidate = p.options.get(p.index)?;
    Some(format!(
        "{}/{} · {:.1}m · #{}",
        p.index + 1,
        p.options.len(),
        candidate.distance,
        candidate.row.index
    ))
}
pub fn next() {
    let mut p = PICK.lock().unwrap_or_else(|e| e.into_inner());
    if !p.options.is_empty() {
        p.index = (p.index + 1) % p.options.len();
    }
}
pub fn describe() -> String {
    let p = PICK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(i) = p.slot else {
        return "选择自定义槽后查找附近女性".into();
    };
    if let Some(c) = p.options.get(p.index) {
        return format!(
            "{} · 候选 {}/{} · {:.1} 米 · {}",
            SLOTS[i].1,
            p.index + 1,
            p.options.len(),
            c.distance,
            c.row.cue,
        );
    }
    if let Some(row) = get(i) {
        if settings::custom_model() == Some(i) {
            return format!("{} · 使用中 · 造型 {}", SLOTS[i].1, row.index);
        }
        format!("{} · 已保存 · 造型 {}", SLOTS[i].1, row.index)
    } else {
        format!("{} · 空槽", SLOTS[i].1)
    }
}
pub fn search(base: usize, i: usize) -> String {
    let Some(found) = scan(base) else {
        return "暂时无法读取附近人物，请进入世界后重试".into();
    };
    let mut p = PICK.lock().unwrap_or_else(|e| e.into_inner());
    if p.slot != Some(i) {
        return "已切换目标，请重新查找".into();
    }
    p.options = found;
    p.index = 0;
    if p.options.is_empty() {
        "12 米内没有可保存的女性角色，原记录保留".into()
    } else {
        "已找到附近角色；用“下一个候选”核对，再点“确认保存”。".into()
    }
}
pub fn confirm(base: usize, i: usize) -> Result<String, &'static str> {
    let mut p = PICK.lock().map_err(|_| "请重新选择照片")?;
    if p.slot.is_none() {
        return Err("请先扫描附近角色");
    }
    let c = p
        .options
        .get(p.index)
        .copied()
        .ok_or("请先查找附近人物并核对候选")?;
    let found = scan(base).ok_or("请进入游戏世界后重新查找")?;
    if !found
        .iter()
        .any(|a| a.entity == c.entity && a.generation == c.generation && a.row == c.row)
    {
        return Err("该人物已离开或造型已变，原记录保留。请重新查找");
    }
    if !wears::photo_valid(c.row) {
        return Err("模型和实际造型校验失败，原记录保留");
    }
    save(i, c.row)?;
    p.options.clear();
    crate::log(&format!("NPC {} recorded {}", SLOTS[i].0, c.row.encode()));
    Ok(format!("已保存到 {}；现在可直接套用到玩家身上", SLOTS[i].1))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deleting_a_custom_slot_does_not_release_a_shared_or_active_model() {
        let row = db().values().next();
        let Some(row) = row else {
            panic!("decoded NPC catalogue is empty");
        };
        let key = row.key;
        let mut remaining: Saved = [None; SLOTS.len()];
        remaining[1] = Some(row);
        assert!(!should_release_model(key, 0, &remaining, 0, None));
        remaining[1] = None;
        assert!(!should_release_model(key, 0, &remaining, key, None));
        assert!(!should_release_model(key, 0, &remaining, 0, Some(0)));
        assert!(should_release_model(key, 0, &remaining, 0, None));
    }

    #[test]
    fn all_records_round_trip_and_are_unambiguous() {
        assert!(db().len() > 10000);
        assert_eq!(db().len(), include_str!("npc-looks.tsv").lines().count());
        for r in db().values() {
            assert_eq!(decode(&r.encode()), Some(r));
        }
        assert_eq!(db().values().filter(|r| r.filed == 0x778938c0).count(), 127);
        assert!(decode("1b7b5555 3f4d392b 9842d04f666e29ba 1 8d468f22").is_none());
    }

    #[test]
    fn source_look_cache_round_trips_exact_model_and_layers() {
        let row = &db()[&(0x778938c0, 0x3f4d392b)];
        let mut look = [0u8; 16];
        look[..4].copy_from_slice(&row.kind.to_le_bytes());
        look[4..8].copy_from_slice(&row.filed.to_le_bytes());
        look[8] = 4;
        let source = SourceLook {
            look,
            pieces: vec![
                (0x9083_1591, 0x44e2_1c90),
                (0x9a20_772d, 0x44e2_1c90),
                (0x2d33_8191, 0x44e2_1c90),
            ],
        };
        let encoded = encode_source(&source);
        assert_eq!(decode_source(&encoded), Some(source.clone()));
        assert!(row.matches(&source.look));
        assert!(decode_source("short").is_none());
        assert!(decode_source(&format!("{encoded} broken")).is_none());
    }
    #[test]
    fn same_model_other_face_is_not_a_match() {
        let first = &db()[&(0x778938c0, 0x3f4d392b)];
        let second = &db()[&(0x778938c0, 0xdc7e739b)];
        let mut bytes = [0; 16];
        bytes[..4].copy_from_slice(&first.kind.to_le_bytes());
        bytes[4..8].copy_from_slice(&first.filed.to_le_bytes());
        bytes[8] = 4;
        assert_eq!(first.key, second.key);
        assert!(first.matches(&bytes));
        assert!(!second.matches(&bytes));
        bytes[4] ^= 1;
        assert!(!first.matches(&bytes));
    }
    #[test]
    fn cell_positions_and_slot_bounds() {
        let mut p = [0; 128];
        p[124..126].copy_from_slice(&(-2_i16).to_le_bytes());
        assert_eq!(pos(&p), Some([-64.0, 0.0, 0.0]));
        assert_eq!(slot("custom01"), Some(0));
        assert_eq!(slot("custom06"), Some(5));
        assert_eq!(slot("photo06"), None);
        assert_eq!(slot("custom07"), Some(6));
        assert_eq!(slot("custom30"), Some(29));
        assert_eq!(slot("custom31"), None);
        assert!(get(30).is_none());
    }
}
