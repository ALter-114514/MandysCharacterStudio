//! Independent character profiles, portable profile files and clipboard share codes.
//!
//! A profile contains only stable model/outfit hashes and local selection state. It never contains
//! process addresses, credentials, game saves or the save-specific original-outfit backup.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

use crate::settings::{self, CharacterProfileSnapshot, SavedOutfit};

pub const PROFILE_KEYS: [(&str, &str); 5] = [
    ("mandy", "Mandy"),
    ("lucia", "原版露西亚"),
    ("vicki", "Vicki"),
    ("bailey", "Bailey Moore"),
    ("custom", "自定义模型"),
];

const MAGIC: &[u8; 4] = b"MCS1";
const CODE_PREFIX: &str = "MCS1.";
const MAX_CODE_LEN: usize = 512 * 1024;
const MAX_PROFILE_BYTES: usize = 384 * 1024;
const MAX_OUTFIT_PIECES: usize = 128;
const CF_UNICODETEXT: u32 = 13;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRecord {
    pub key: String,
    pub snapshot: CharacterProfileSnapshot,
}

fn key_code(key: &str) -> Option<u8> {
    if let Some(index) = PROFILE_KEYS
        .iter()
        .position(|(candidate, _)| *candidate == key)
    {
        return Some(index as u8);
    }
    let slot = key.strip_prefix("custom-")?.parse::<usize>().ok()?;
    (1..=crate::photos::SLOTS.len())
        .contains(&slot)
        .then_some(4)
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put_outfit(out: &mut Vec<u8>, outfit: &Option<SavedOutfit>) -> Result<(), String> {
    let Some(outfit) = outfit else {
        out.push(0);
        return Ok(());
    };
    if outfit.filed == 0 || outfit.pieces.is_empty() || outfit.pieces.len() > MAX_OUTFIT_PIECES {
        return Err("服装档案数据超出允许范围".to_owned());
    }
    out.push(1);
    put_u32(out, outfit.filed);
    put_u16(out, outfit.pieces.len() as u16);
    for &(component, wardrobe) in &outfit.pieces {
        put_u32(out, component);
        put_u32(out, wardrobe);
    }
    Ok(())
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn base64url_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(a >> 2) as usize] as char);
        out.push(TABLE[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b & 15) << 2) | (c >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(c & 63) as usize] as char);
        }
    }
    out
}

fn base64url_decode(value: &str) -> Option<Vec<u8>> {
    if value.len() > MAX_CODE_LEN {
        return None;
    }
    let mut values = Vec::with_capacity(value.len());
    for byte in value.bytes() {
        let decoded = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' => continue,
            _ => return None,
        };
        values.push(decoded);
    }
    if values.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    let mut index = 0;
    while index < values.len() {
        let a = values[index];
        let b = *values.get(index + 1)?;
        out.push((a << 2) | (b >> 4));
        if let Some(&c) = values.get(index + 2) {
            out.push((b << 4) | (c >> 2));
            if let Some(&d) = values.get(index + 3) {
                out.push((c << 6) | d);
            }
        }
        index += 4;
    }
    Some(out)
}

fn encode_profile(record: &ProfileRecord) -> Result<String, String> {
    settings::validate_character_profile(&record.key, &record.snapshot)?;
    let key = key_code(&record.key).ok_or_else(|| "未知角色档案槽位".to_owned())?;
    let mut payload = Vec::new();
    payload.extend_from_slice(MAGIC);
    payload.push(key);
    put_u16(&mut payload, record.snapshot.character_index as u16);
    put_u16(&mut payload, record.snapshot.custom_model as u16);
    put_u16(&mut payload, record.snapshot.look as u16);
    payload.push(
        u8::from(record.snapshot.body_theirs)
            | (u8::from(record.snapshot.preset_active) << 1)
            | (u8::from(record.snapshot.wardrobe_on) << 2)
            | (u8::from(record.snapshot.lucia_clothes) << 3),
    );
    payload.push(record.snapshot.preset_kind);
    put_u16(&mut payload, record.snapshot.wardrobe_slot as u16);
    put_outfit(&mut payload, &record.snapshot.default_outfit)?;
    payload.push(record.snapshot.native_presets.len() as u8);
    for outfit in &record.snapshot.native_presets {
        put_outfit(&mut payload, outfit)?;
    }
    payload.push(record.snapshot.user_presets.len() as u8);
    for outfit in &record.snapshot.user_presets {
        put_outfit(&mut payload, outfit)?;
    }
    put_u16(&mut payload, record.snapshot.favorites.len() as u16);
    for &slot in &record.snapshot.favorites {
        put_u16(&mut payload, slot as u16);
    }
    put_u16(&mut payload, record.snapshot.recents.len() as u16);
    for &slot in &record.snapshot.recents {
        put_u16(&mut payload, slot as u16);
    }
    if payload.len() > MAX_PROFILE_BYTES {
        return Err("档案数据过大，无法生成分享码".to_owned());
    }
    let checksum = fnv1a64(&payload);
    put_u64(&mut payload, checksum);
    Ok(format!("{CODE_PREFIX}{}", base64url_encode(&payload)))
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(count)?;
        let value = self.bytes.get(self.offset..end)?;
        self.offset = end;
        Some(value)
    }

    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn outfit(&mut self) -> Result<Option<SavedOutfit>, String> {
        match self.u8().ok_or_else(|| "档案数据被截断".to_owned())? {
            0 => Ok(None),
            1 => {
                let filed = self.u32().ok_or_else(|| "档案数据被截断".to_owned())?;
                let count = self.u16().ok_or_else(|| "档案数据被截断".to_owned())? as usize;
                if filed == 0 || count == 0 || count > MAX_OUTFIT_PIECES {
                    return Err("档案服装列表超出允许范围".to_owned());
                }
                let mut pieces = Vec::with_capacity(count);
                for _ in 0..count {
                    let component = self.u32().ok_or_else(|| "档案数据被截断".to_owned())?;
                    let wardrobe = self.u32().ok_or_else(|| "档案数据被截断".to_owned())?;
                    if component == 0 || wardrobe == 0 {
                        return Err("档案服装哈希包含无效零值".to_owned());
                    }
                    pieces.push((component, wardrobe));
                }
                Ok(Some(SavedOutfit { filed, pieces }))
            }
            _ => Err("档案服装存在标志格式无效".to_owned()),
        }
    }
}

pub fn decode_share_code(raw: &str) -> Result<ProfileRecord, String> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_CODE_LEN {
        return Err("分享码过长".to_owned());
    }
    let encoded = trimmed
        .strip_prefix(CODE_PREFIX)
        .ok_or_else(|| "不是 Mandy's Character Studio 分享码".to_owned())?;
    let bytes = base64url_decode(encoded).ok_or_else(|| "分享码 Base64 数据无效".to_owned())?;
    if bytes.len() < MAGIC.len() + 8 || bytes.len() > MAX_PROFILE_BYTES {
        return Err("分享码数据长度无效".to_owned());
    }
    let payload_len = bytes.len() - 8;
    let payload = &bytes[..payload_len];
    let expected = u64::from_le_bytes(bytes[payload_len..].try_into().unwrap());
    if fnv1a64(payload) != expected {
        return Err("分享码校验失败，内容可能被截断或修改".to_owned());
    }
    let mut reader = Reader {
        bytes: payload,
        offset: 0,
    };
    if reader.take(4) != Some(MAGIC) {
        return Err("分享码版本不受支持".to_owned());
    }
    let key_code = reader.u8().ok_or_else(|| "分享码缺少角色槽".to_owned())?;
    if key_code > 4 {
        return Err("分享码角色槽无效".to_owned());
    }
    let character_index = reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    let custom_model = reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    let key = if key_code < 4 {
        PROFILE_KEYS[key_code as usize].0.to_owned()
    } else {
        format!("custom-{custom_model}")
    };
    let look = reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    let flags = reader.u8().ok_or_else(|| "分享码被截断".to_owned())?;
    let preset_kind = reader.u8().ok_or_else(|| "分享码被截断".to_owned())?;
    let wardrobe_slot = reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    let default_outfit = reader.outfit()?;
    let native_count = reader.u8().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    let mut native_presets = Vec::with_capacity(native_count);
    for _ in 0..native_count {
        native_presets.push(reader.outfit()?);
    }
    let user_count = reader.u8().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    let mut user_presets = Vec::with_capacity(user_count);
    for _ in 0..user_count {
        user_presets.push(reader.outfit()?);
    }
    let favorite_count = reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    if favorite_count > 512 {
        return Err("分享码收藏数量无效".to_owned());
    }
    let mut favorites = Vec::with_capacity(favorite_count);
    for _ in 0..favorite_count {
        favorites.push(reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize);
    }
    let recent_count = reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize;
    if recent_count > 64 {
        return Err("分享码最近使用数量无效".to_owned());
    }
    let mut recents = Vec::with_capacity(recent_count);
    for _ in 0..recent_count {
        recents.push(reader.u16().ok_or_else(|| "分享码被截断".to_owned())? as usize);
    }
    if reader.offset != payload.len() {
        return Err("分享码包含无法识别的尾随数据".to_owned());
    }
    let snapshot = CharacterProfileSnapshot {
        character_index,
        custom_model,
        look,
        body_theirs: flags & 1 != 0,
        preset_kind,
        preset_active: flags & 2 != 0,
        wardrobe_slot,
        wardrobe_on: flags & 4 != 0,
        lucia_clothes: flags & 8 != 0,
        default_outfit,
        native_presets,
        user_presets,
        favorites,
        recents,
    };
    settings::validate_character_profile(&key, &snapshot)?;
    Ok(ProfileRecord { key, snapshot })
}

fn profile_root() -> Result<PathBuf, String> {
    let dll = crate::SELF_PATH
        .get()
        .ok_or_else(|| "无法确定 Mod 安装目录".to_owned())?;
    let mods = dll
        .parent()
        .ok_or_else(|| "无法确定 Mod 安装目录".to_owned())?;
    Ok(mods.join("character-profiles"))
}

fn profile_path(key: &str) -> Result<PathBuf, String> {
    key_code(key).ok_or_else(|| "未知角色档案槽位".to_owned())?;
    Ok(profile_root()?.join(format!("{key}.mcsprofile")))
}

fn export_root() -> Result<PathBuf, String> {
    Ok(profile_root()?.join("exports"))
}

fn read_code_file(path: &Path) -> Result<String, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("无法读取档案文件：{error}"))?;
    text.lines()
        .map(str::trim)
        .find(|line| line.starts_with(CODE_PREFIX))
        .map(str::to_owned)
        .ok_or_else(|| "档案文件中没有有效分享码".to_owned())
}

fn write_code_file(path: &Path, code: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("无法创建角色档案目录：{error}"))?;
    }
    let temp = path.with_extension("mcsprofile.tmp");
    let body = format!(
        "# Mandy's Character Studio character profile\n# Keep this file private only if you consider outfit names private.\n{code}\n"
    );
    std::fs::write(&temp, body).map_err(|error| format!("无法写入档案临时文件：{error}"))?;
    std::fs::rename(&temp, path).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("无法保存角色档案：{error}")
    })
}

pub fn save_record(record: &ProfileRecord) -> Result<PathBuf, String> {
    let code = encode_profile(record)?;
    let path = profile_path(&record.key)?;
    write_code_file(&path, &code)?;
    Ok(path)
}

pub fn save_current_profile(key: &str) -> Result<PathBuf, String> {
    let snapshot = settings::capture_character_profile(key)?;
    save_record(&ProfileRecord {
        key: key.to_owned(),
        snapshot,
    })
}

pub fn load_profile(key: &str) -> Result<ProfileRecord, String> {
    let path = profile_path(key)?;
    let record = decode_share_code(&read_code_file(&path)?)?;
    if record.key != key {
        return Err(format!(
            "档案内容属于 {}，与所选槽位 {} 不一致",
            PROFILE_KEYS
                .iter()
                .find(|(candidate, _)| *candidate == record.key)
                .map_or(record.key.as_str(), |(_, label)| *label),
            PROFILE_KEYS
                .iter()
                .find(|(candidate, _)| *candidate == key)
                .map_or(key, |(_, label)| *label)
        ));
    }
    Ok(record)
}

pub fn has_profile_file(key: &str) -> bool {
    profile_path(key).is_ok_and(|path| path.is_file())
}

pub fn apply_profile(key: &str) -> Result<(), String> {
    let record = load_profile(key)?;
    settings::apply_character_profile(&record.key, &record.snapshot)
}

pub fn share_code_for(key: &str) -> Result<String, String> {
    encode_profile(&load_profile(key)?)
}

pub fn export_profile(key: &str) -> Result<(PathBuf, String), String> {
    let code = share_code_for(key)?;
    let dir = export_root()?;
    std::fs::create_dir_all(&dir).map_err(|error| format!("无法创建导出目录：{error}"))?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut path = dir.join(format!("{key}-{stamp}.mcsprofile"));
    let mut suffix = 1;
    while path.exists() {
        path = dir.join(format!("{key}-{stamp}-{suffix}.mcsprofile"));
        suffix += 1;
    }
    write_code_file(&path, &code)?;
    Ok((path, code))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Open the native Windows file picker and decode the selected `.mcsprofile`.
pub fn choose_profile_file(owner: HWND) -> Result<Option<ProfileRecord>, String> {
    const MAX_PATH_CHARS: usize = 32768;
    let filter = wide(
        "Mandy's Character Studio Profile (*.mcsprofile)\0*.mcsprofile\0All files (*.*)\0*.*\0",
    );
    let title = wide("Import Mandy's Character Studio profile");
    let extension = wide("mcsprofile");
    let mut buffer = vec![0u16; MAX_PATH_CHARS];
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: title.as_ptr(),
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        lpstrDefExt: extension.as_ptr(),
        ..Default::default()
    };
    let selected = unsafe { GetOpenFileNameW(&mut dialog) != 0 };
    if !selected {
        return Ok(None);
    }
    let length = buffer.iter().position(|&value| value == 0).unwrap_or(0);
    let path = String::from_utf16_lossy(&buffer[..length]);
    let record = decode_share_code(&read_code_file(Path::new(&path))?)?;
    Ok(Some(record))
}

fn clipboard_write(text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let bytes = wide.len() * std::mem::size_of::<u16>();
    if bytes > 4 * 1024 * 1024 {
        return Err("分享码超过剪贴板大小限制".to_owned());
    }
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        if !opened {
            return Err("剪贴板正被其他程序占用".to_owned());
        }
        if EmptyClipboard() == 0 {
            CloseClipboard();
            return Err("无法清空剪贴板".to_owned());
        }
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if handle.is_null() {
            CloseClipboard();
            return Err("无法分配剪贴板内存".to_owned());
        }
        let pointer = GlobalLock(handle) as *mut u16;
        if pointer.is_null() {
            GlobalFree(handle);
            CloseClipboard();
            return Err("无法写入剪贴板内存".to_owned());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), pointer, wide.len());
        GlobalUnlock(handle);
        if SetClipboardData(CF_UNICODETEXT, handle).is_null() {
            GlobalFree(handle);
            CloseClipboard();
            return Err("无法设置剪贴板文本".to_owned());
        }
        CloseClipboard();
    }
    Ok(())
}

fn clipboard_read() -> Result<String, String> {
    unsafe {
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(std::ptr::null_mut()) != 0 {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        if !opened {
            return Err("剪贴板正被其他程序占用".to_owned());
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        if handle.is_null() {
            CloseClipboard();
            return Err("剪贴板中没有文本".to_owned());
        }
        let pointer = GlobalLock(handle) as *const u16;
        if pointer.is_null() {
            CloseClipboard();
            return Err("无法读取剪贴板文本".to_owned());
        }
        let mut text = String::new();
        let mut length = 0usize;
        while length < MAX_CODE_LEN {
            let unit = *pointer.add(length);
            if unit == 0 {
                break;
            }
            length += 1;
        }
        if length == 0 || length >= MAX_CODE_LEN {
            GlobalUnlock(handle);
            CloseClipboard();
            return Err("剪贴板文本为空或过长".to_owned());
        }
        let slice = std::slice::from_raw_parts(pointer, length);
        text.push_str(&String::from_utf16_lossy(slice));
        GlobalUnlock(handle);
        CloseClipboard();
        Ok(text)
    }
}

pub fn copy_share_code(key: &str) -> Result<String, String> {
    let code = share_code_for(key)?;
    clipboard_write(&code)?;
    Ok(code)
}

pub fn read_share_code_clipboard() -> Result<ProfileRecord, String> {
    decode_share_code(&clipboard_read()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(key: &str) -> CharacterProfileSnapshot {
        let character_index = settings::roster(0)
            .iter()
            .position(|character| character.id == key)
            .unwrap();
        let outfit = SavedOutfit {
            filed: 0x1234_5678,
            pieces: vec![(0x00f9_06ae, 0x44e2_1c90), (0x00f9_06ae, 0x44e2_1c90)],
        };
        let mut native = vec![None; settings::NATIVE_PRESET_SLOTS];
        native[0] = Some(outfit.clone());
        let mut user = vec![None; settings::PRESET_SLOTS];
        user[settings::USER_PRESET_START] = Some(outfit.clone());
        CharacterProfileSnapshot {
            character_index,
            custom_model: 0,
            look: 0,
            body_theirs: true,
            preset_kind: 1,
            preset_active: true,
            wardrobe_slot: settings::USER_PRESET_START,
            wardrobe_on: true,
            lucia_clothes: true,
            default_outfit: Some(outfit),
            native_presets: native,
            user_presets: user,
            favorites: vec![0, 8, 9],
            recents: vec![9, 0],
        }
    }

    #[test]
    fn share_codes_round_trip_and_reject_corruption() {
        let record = ProfileRecord {
            key: "mandy".to_owned(),
            snapshot: snapshot("mandy"),
        };
        let code = encode_profile(&record).unwrap();
        assert!(code.starts_with(CODE_PREFIX));
        assert_eq!(decode_share_code(&code).unwrap(), record);
        let mut corrupted = code.into_bytes();
        let last = corrupted.len() - 2;
        corrupted[last] = if corrupted[last] == b'A' { b'B' } else { b'A' };
        assert!(decode_share_code(std::str::from_utf8(&corrupted).unwrap()).is_err());
    }

    #[test]
    fn base64url_is_bounded_and_round_trips_arbitrary_bytes() {
        for length in 0..80 {
            let bytes: Vec<u8> = (0..length)
                .map(|index| (index as u8).wrapping_mul(37).wrapping_add(11))
                .collect();
            assert_eq!(base64url_decode(&base64url_encode(&bytes)).unwrap(), bytes);
        }
        assert!(base64url_decode("A").is_none());
        assert!(base64url_decode("!!!!").is_none());
    }

    #[test]
    fn custom_profile_keys_are_isolated_by_saved_model_slot() {
        assert_eq!(key_code("custom-1"), Some(4));
        assert_eq!(key_code("custom-30"), Some(4));
        assert_eq!(key_code("custom-0"), None);
        assert_eq!(key_code("custom-31"), None);
        assert_eq!(key_code("mandy"), Some(0));
    }
}
