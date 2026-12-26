//! Local, privacy-conscious diagnostics export.
//!
//! The report contains settings, the mod/runtime logs and the two Luau workers.
//! It deliberately does not copy saves, account identifiers or game archives.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_COPY_BYTES: u64 = 16 * 1024 * 1024;

fn copy_if_present(source: &Path, destination: &Path, copied: &mut Vec<String>) {
    let Ok(metadata) = std::fs::metadata(source) else {
        return;
    };
    if !metadata.is_file() || metadata.len() > MAX_COPY_BYTES {
        return;
    }
    let Some(name) = source.file_name() else {
        return;
    };
    let target = destination.join(name);
    if std::fs::copy(source, target).is_ok() {
        copied.push(name.to_string_lossy().into_owned());
    }
}

fn export_to(mods_dir: &Path, stamp: u128, summary: &str) -> Result<PathBuf, String> {
    let root = mods_dir.join("diagnostics");
    let report = root.join(format!("MandysCharacterStudio-{stamp}"));
    std::fs::create_dir_all(&report).map_err(|error| format!("无法创建诊断目录：{error}"))?;
    std::fs::write(report.join("summary.txt"), summary)
        .map_err(|error| format!("无法写入诊断摘要：{error}"))?;

    let mut copied = Vec::new();
    for name in [
        "protagonist-swap.log",
        "protagonist-swap.ini",
        "mandy-npcs.ini",
        "mandy-model-cache.ini",
        "mandy-fitness.ini",
    ] {
        copy_if_present(&mods_dir.join(name), &report, &mut copied);
    }
    let vodka_root = mods_dir.parent().unwrap_or(mods_dir);
    copy_if_present(&vodka_root.join("vise.log"), &report, &mut copied);
    copy_if_present(&vodka_root.join("vise.ini"), &report, &mut copied);
    for script in ["mandy_live_preview.luau", "protagonist_voice.luau"] {
        copy_if_present(
            &vodka_root.join("scripts").join(script),
            &report,
            &mut copied,
        );
    }

    let readme = format!(
        "Mandy's Character Studio diagnostic report\r\n\
         Created: {stamp}\r\n\
         Included files: {}\r\n\r\n\
         This report intentionally excludes save files, account identifiers and game archives.\r\n",
        if copied.is_empty() {
            "(none found)".to_owned()
        } else {
            copied.join(", ")
        }
    );
    std::fs::write(report.join("README.txt"), readme)
        .map_err(|error| format!("无法写入诊断说明：{error}"))?;
    Ok(report)
}

pub(crate) fn export(summary: &str) -> Result<PathBuf, String> {
    let Some(dll) = crate::SELF_PATH.get() else {
        return Err("无法确定 Mod 安装目录".to_owned());
    };
    let mods_dir = dll
        .parent()
        .ok_or_else(|| "无法确定 Mod 安装目录".to_owned())?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    export_to(mods_dir, stamp, summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_worker_observes_identity_without_writing_action_point_state() {
        let script = include_str!("../scripts/protagonist_voice.luau");
        assert!(script.contains("preserving native playable voice"));
        assert!(script.contains("observing playable action-point identity"));
        assert!(!script.contains("PLAYER::_CLEAR_PLAYER_ACTION_POINT_APPEARANCE"));
        assert!(!script.contains("PLAYER::_CLEAR_PLAYER_ACTION_POINT_CHARACTER_VOICE"));
        assert!(!script.contains("PLAYER::_CLEAR_PLAYER_ACTION_POINT_DIALOGUE_CONTEXT"));
        assert!(!script.contains("PLAYER::_SET_PLAYER_ACTION_POINT_APPEARANCE"));
        assert!(!script.contains("PLAYER::_SET_PLAYER_ACTION_POINT_CHARACTER_VOICE"));
        assert!(!script.contains("AUDIO::SET_AMBIENT_VOICE_NAME"));
        assert!(!script.contains("\"player_lucia\""));
    }

    #[test]
    fn report_includes_summary_and_relevant_files_only() {
        let root = std::env::temp_dir().join(format!(
            "mandy-diagnostics-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mods = root.join("Vodka").join("mods");
        let scripts = root.join("Vodka").join("scripts");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(mods.join("protagonist-swap.log"), "log").unwrap();
        std::fs::write(root.join("Vodka").join("vise.log"), "vise").unwrap();
        std::fs::write(scripts.join("protagonist_voice.luau"), "voice").unwrap();
        std::fs::write(mods.join("save.dat"), "not copied").unwrap();

        let report = export_to(&mods, 123, "summary").unwrap();
        assert!(report.join("summary.txt").is_file());
        assert!(report.join("protagonist-swap.log").is_file());
        assert!(report.join("vise.log").is_file());
        assert!(report.join("protagonist_voice.luau").is_file());
        assert!(!report.join("save.dat").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
