// Everything the window reads. Nothing here asks for a password: when the boot
// partition is only open to root, the window asks for its content through the
// privileged helper.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::boot::{self, Entry};

pub const CMDLINE_PATH: &str = "/etc/kernel/cmdline";
pub const TOKEN_PATH: &str = "/etc/kernel/entry-token";
/// Written by systemd-boot at each start; everyone can read it.
const LOADER_INFO: &str = "/sys/firmware/efi/efivars/LoaderInfo-4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";

const ESP_CANDIDATES: [&str; 3] = ["/boot/efi", "/efi", "/boot"];

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The token kernel-install names the entries with.
pub fn entry_token() -> String {
    let token = read(TOKEN_PATH).trim().to_string();
    if token.is_empty() {
        read("/etc/machine-id").trim().to_string()
    } else {
        token
    }
}

/// The boot partition, and whether it could be looked into.
pub fn find_esp() -> Result<PathBuf, bool> {
    let mut closed = false;
    for candidate in ESP_CANDIDATES {
        let path = Path::new(candidate);
        match std::fs::metadata(path.join("loader").join("loader.conf")) {
            Ok(_) => return Ok(path.to_path_buf()),
            Err(e) => closed |= e.kind() == ErrorKind::PermissionDenied,
        }
    }
    Err(closed)
}

/// loader.conf and every entry file of the boot partition.
pub fn read_files(esp: &Path) -> std::io::Result<(String, Vec<(String, String)>)> {
    let loader = std::fs::read_to_string(esp.join("loader").join("loader.conf"))?;
    let mut entries = Vec::new();
    for file in std::fs::read_dir(esp.join("loader").join("entries"))? {
        let file = file?;
        let name = file.file_name().to_string_lossy().into_owned();
        if boot::valid_entry_file(&name) {
            entries.push((name, std::fs::read_to_string(file.path())?));
        }
    }
    Ok((loader, entries))
}

#[tauri::command]
pub fn boot_present() -> bool {
    // The variable is UTF-16 after four bytes of attributes.
    let info = std::fs::read(LOADER_INFO).unwrap_or_default();
    let text: String = info.iter().skip(4).filter(|b| **b != 0).map(|b| *b as char).collect();
    text.starts_with("systemd-boot") || find_esp().is_ok()
}

#[tauri::command]
pub fn read_cmdline() -> String {
    boot::read_cmdline_text(&read(CMDLINE_PATH))
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct BootState {
    unreadable: bool,
    token: String,
    default: String,
    timeout: String,
    console_mode: String,
    editor: String,
    auto_entries: String,
    auto_firmware: String,
    entries: Vec<Entry>,
}

fn state(loader: &str, files: &[(String, String)]) -> BootState {
    let token = entry_token();
    let get = |key: &str| boot::value_of(loader, key).unwrap_or_default().to_string();
    let mut entries: Vec<Entry> = files.iter().map(|(name, text)| boot::parse_entry(name, text, &token)).collect();
    boot::sort_entries(&mut entries);
    BootState {
        unreadable: false,
        default: get("default"),
        timeout: get("timeout"),
        console_mode: get("console-mode"),
        editor: get("editor"),
        auto_entries: get("auto-entries"),
        auto_firmware: get("auto-firmware"),
        entries,
        token,
    }
}

/// What the helper printed: `@@loader <line>` and `@@entry <file> <line>`.
fn from_dump(dump: &str) -> (String, Vec<(String, String)>) {
    let mut loader = String::new();
    let mut files: Vec<(String, String)> = Vec::new();
    for line in dump.lines() {
        if let Some(text) = line.strip_prefix("@@loader ") {
            loader.push_str(text);
            loader.push('\n');
        } else if let Some((name, text)) = line.strip_prefix("@@entry ").and_then(|rest| rest.split_once(' ')) {
            if files.last().map(|(n, _)| n != name).unwrap_or(true) {
                files.push((name.to_string(), String::new()));
            }
            if let Some((_, content)) = files.last_mut() {
                content.push_str(text);
                content.push('\n');
            }
        }
    }
    (loader, files)
}

/// The boot partition as it is on disk, or from `dump` when it was read as
/// administrator.
#[tauri::command]
pub fn get_boot_state(dump: Option<String>) -> BootState {
    if let Some(dump) = dump {
        let (loader, files) = from_dump(&dump);
        return state(&loader, &files);
    }
    let unreadable = match find_esp() {
        Ok(esp) => match read_files(&esp) {
            Ok((loader, files)) => return state(&loader, &files),
            Err(e) => e.kind() == ErrorKind::PermissionDenied,
        },
        Err(closed) => closed,
    };
    BootState { unreadable, token: entry_token(), ..BootState::default() }
}

/// A copy of the settings in the file the user chose, one section per file.
#[tauri::command]
pub fn save_boot_backup(path: String, dump: Option<String>) -> Result<(), String> {
    let target = Path::new(&path);
    if !target.is_absolute() || path.contains('\0') || target.is_dir() {
        return Err("Not a file".to_string());
    }
    if !target.parent().map(|p| p.is_dir()).unwrap_or(false) {
        return Err("The folder does not exist".to_string());
    }
    let (loader, files) = match dump {
        Some(dump) => from_dump(&dump),
        None => find_esp().ok().and_then(|esp| read_files(&esp).ok()).ok_or("The boot partition could not be read")?,
    };
    let mut text = format!("##### {CMDLINE_PATH}\n{}\n##### loader/loader.conf\n{loader}\n", read(CMDLINE_PATH));
    for (name, content) in files {
        text.push_str(&format!("##### loader/entries/{name}\n{content}\n"));
    }
    std::fs::write(target, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dump_of_the_helper_is_read_back() {
        let (loader, files) = from_dump("@@loader default x-*\nnoise\n@@entry a.conf title A\n@@entry a.conf options q\n@@entry b.conf title B\n");
        assert_eq!(loader, "default x-*\n");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].1, "title A\noptions q\n");
    }
}
