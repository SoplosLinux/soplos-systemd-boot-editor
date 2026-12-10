// The privileged side. The window never writes a file of the boot loader: it
// sends a list of named operations, and this same binary, run by pkexec as
// `--run-ops <file>`, accepts only that closed list, checks every value again
// as root and runs each operation. Several operations travel in one pkexec
// call, so a batch asks for the password once.

use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::boot;
use super::boot_read::{entry_token, find_esp, read_files, CMDLINE_PATH};

const SNAPSHOT_UPDATE: &str = "/usr/sbin/systemd-boot-btrfs-update";

const MAX_OPS_FILE_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Setting {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Op {
    SaveLoader { settings: Vec<Setting> },
    SaveCmdline { cmdline: String },
    AddEntry { text: String },
    RemoveEntry { file: String },
    ReadBoot,
}

fn validate(op: &Op) -> Result<(), String> {
    match op {
        Op::SaveLoader { settings } => settings.iter().try_for_each(|s| boot::validate_setting(&s.key, &s.value)),
        Op::SaveCmdline { cmdline } => boot::validate_cmdline(cmdline),
        Op::AddEntry { text } => boot::validate_entry(text).map(|_| ()),
        Op::RemoveEntry { file } => {
            if boot::valid_entry_file(file) && file.starts_with(boot::CUSTOM_PREFIX) {
                Ok(())
            } else {
                Err(format!("Not an entry added by this program: {file}"))
            }
        }
        Op::ReadBoot => Ok(()),
    }
}

/// Writes beside the file and renames over it. The boot partition is FAT, where
/// the mode is the one of the mount.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(".new");
    let temp = PathBuf::from(name);
    let _ = std::fs::remove_file(&temp);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temp, path)
}

fn secure_boot_on() -> bool {
    std::fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").map(|v| v.get(4) == Some(&1)).unwrap_or(false)
}

/// Whether a binary carries no signature at all. False when sbverify is not
/// there to tell.
fn is_unsigned(file: &Path) -> bool {
    Command::new("/usr/bin/sbverify")
        .arg("--list")
        .arg(file)
        .output()
        .map(|o| [o.stdout, o.stderr].concat())
        .map(|text| String::from_utf8_lossy(&text).contains("No signature table present"))
        .unwrap_or(false)
}

fn esp() -> Result<PathBuf, String> {
    find_esp().map_err(|_| "No systemd-boot was found on the boot partition".to_string())
}

fn save_loader(settings: &[Setting]) -> Result<(), String> {
    let path = esp()?.join("loader").join("loader.conf");
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let changes: Vec<(String, String)> = settings.iter().map(|s| (s.key.clone(), s.value.clone())).collect();
    write_atomic(&path, &boot::apply_settings(&text, &changes)).map_err(|e| e.to_string())?;
    // A default chosen from the boot menu is kept by the firmware and wins
    // over loader.conf: it is cleared so the choice made here holds.
    if settings.iter().any(|s| s.key == "default") {
        let cleared = Command::new("/usr/bin/bootctl").args(["set-default", ""]).status();
        if !cleared.map(|s| s.success()).unwrap_or(false) {
            eprintln!("soplos-systemd-boot-editor: could not clear the default kept by the firmware");
        }
    }
    Ok(())
}

/// The parameters of the kernels to come, and of the entries already there.
/// Only the options line of each one changes: kernels are not copied again.
fn save_cmdline(cmdline: &str) -> Result<(), String> {
    let esp = esp()?;
    let token = entry_token();
    let (_, files) = read_files(&esp).map_err(|e| e.to_string())?;
    write_atomic(Path::new(CMDLINE_PATH), &format!("{}\n", cmdline.trim())).map_err(|e| format!("{CMDLINE_PATH}: {e}"))?;
    for (name, text) in files.iter().filter(|(name, _)| boot::is_kernel_entry(name, &token)) {
        write_atomic(&esp.join("loader").join("entries").join(name), &boot::set_options(text, cmdline)).map_err(|e| format!("{name}: {e}"))?;
        println!("Updated {name}");
    }
    // The entries of the Btrfs snapshots are made from the same line.
    if Path::new(SNAPSHOT_UPDATE).exists() && !Command::new(SNAPSHOT_UPDATE).status().map(|s| s.success()).unwrap_or(false) {
        eprintln!("soplos-systemd-boot-editor: the snapshot entries could not be updated");
    }
    Ok(())
}

fn add_entry(text: &str) -> Result<(), String> {
    let name = boot::validate_entry(text)?;
    let esp = esp()?;
    for (key, value) in boot::entry_files(text) {
        let file = esp.join(value.trim_start_matches('/'));
        if !file.is_file() {
            return Err(format!("The file of the entry does not exist on the boot partition: {value}"));
        }
        // The firmware would refuse it when chosen.
        if matches!(key, "efi" | "linux") && secure_boot_on() && is_unsigned(&file) {
            return Err(format!("Secure Boot is on and this file is not signed: {value}"));
        }
    }
    let target = esp.join("loader").join("entries").join(&name);
    if target.exists() {
        return Err("There is already an entry with that title".to_string());
    }
    write_atomic(&target, &format!("{}\n", text.trim())).map_err(|e| e.to_string())
}

fn remove_entry(file: &str) -> Result<(), String> {
    std::fs::remove_file(esp()?.join("loader").join("entries").join(file)).map_err(|e| format!("{file}: {e}"))
}

fn read_boot() -> Result<(), String> {
    let (loader, files) = read_files(&esp()?).map_err(|e| e.to_string())?;
    // An empty file still has to be listed.
    println!("@@loader ");
    loader.lines().for_each(|line| println!("@@loader {line}"));
    for (name, text) in files {
        text.lines().for_each(|line| println!("@@entry {name} {line}"));
    }
    Ok(())
}

fn execute(op: &Op) -> bool {
    let result = match op {
        Op::SaveLoader { settings } => save_loader(settings),
        Op::SaveCmdline { cmdline } => save_cmdline(cmdline),
        Op::AddEntry { text } => add_entry(text),
        Op::RemoveEntry { file } => remove_entry(file),
        Op::ReadBoot => read_boot(),
    };
    result.map_err(|e| eprintln!("soplos-systemd-boot-editor: {e}")).is_ok()
}

/// Root side, called from main() before Tauri starts when pkexec re-invokes
/// this binary as `--run-ops <file>`. Returns the process exit code: 0 only
/// when every operation succeeded.
pub fn run_ops_file(path: &str) -> i32 {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) => {
            eprintln!("soplos-systemd-boot-editor: cannot read the operations file: {e}");
            return 1;
        }
    };
    // Only a regular file written by the user who authenticated is honoured.
    if !meta.file_type().is_file() || meta.len() > MAX_OPS_FILE_BYTES {
        eprintln!("soplos-systemd-boot-editor: refusing the operations file");
        return 1;
    }
    if let Ok(uid) = std::env::var("PKEXEC_UID") {
        if meta.uid().to_string() != uid {
            eprintln!("soplos-systemd-boot-editor: the operations file does not belong to the requesting user");
            return 1;
        }
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("soplos-systemd-boot-editor: cannot read the operations file: {e}");
            return 1;
        }
    };
    let _ = std::fs::remove_file(path);

    let ops: Vec<Op> = match serde_json::from_str(&text) {
        Ok(ops) => ops,
        Err(e) => {
            eprintln!("soplos-systemd-boot-editor: invalid operations: {e}");
            return 1;
        }
    };

    let mut results: Vec<bool> = Vec::with_capacity(ops.len());
    for (index, op) in ops.iter().enumerate() {
        let ok = match validate(op) {
            Ok(()) => execute(op),
            Err(e) => {
                eprintln!("soplos-systemd-boot-editor: refused operation {index}: {e}");
                false
            }
        };
        results.push(ok);
        // A failed step stops the batch: the later ones were meant to follow it.
        if !ok {
            break;
        }
    }
    for (index, ok) in results.iter().enumerate() {
        println!("@@op {index} {}", if *ok { "ok" } else { "fail" });
    }
    let _ = std::io::stdout().flush();
    if results.len() == ops.len() && results.iter().all(|ok| *ok) {
        0
    } else {
        1
    }
}

// ---- Tauri side: the user's window asks for a batch of operations.

use std::sync::atomic::{AtomicU64, Ordering};

use super::jobs::{failed_job, start_job};

static NEXT_FILE_ID: AtomicU64 = AtomicU64::new(1);

// The request file lives in the user's runtime directory when there is one
// (private to the user), and is created with create_new and mode 0600 so
// nobody can pre-create or read it.
fn write_ops_file(json: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let id = NEXT_FILE_ID.fetch_add(1, Ordering::SeqCst);
    let path = dir.join(format!("soplos-systemd-boot-editor-ops-{}-{id}-{nanos}.json", std::process::id()));
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&path)?;
    file.write_all(json.as_bytes())?;
    Ok(path)
}

/// Starts one pkexec job that runs every given operation, in order.
#[tauri::command]
pub fn run_privileged_ops(ops: Vec<Op>) -> u64 {
    if ops.is_empty() {
        return failed_job("No operations given".to_string());
    }
    if let Some(error) = ops.iter().find_map(|op| validate(op).err()) {
        return failed_job(error);
    }
    let json = match serde_json::to_string(&ops) {
        Ok(json) => json,
        Err(e) => return failed_job(format!("Could not encode the operations: {e}")),
    };
    let file = match write_ops_file(&json) {
        Ok(file) => file,
        Err(e) => return failed_job(format!("Could not write the request: {e}")),
    };
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| "soplos-systemd-boot-editor".to_string());
    start_job("pkexec", vec![exe, "--run-ops".to_string(), file.to_string_lossy().into_owned()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_known_operations_are_read() {
        assert!(serde_json::from_str::<Vec<Op>>(r#"[{"op":"read-boot"},{"op":"save-cmdline","cmdline":"root=x"}]"#).is_ok());
        assert!(serde_json::from_str::<Vec<Op>>(r#"[{"op":"run","command":"id"}]"#).is_err());
    }

    #[test]
    fn only_own_entries_are_removed() {
        assert!(validate(&Op::RemoveEntry { file: "soplos-custom-a.conf".into() }).is_ok());
        assert!(validate(&Op::RemoveEntry { file: "tyson-1.conf".into() }).is_err());
        assert!(validate(&Op::RemoveEntry { file: "soplos-custom-/../a.conf".into() }).is_err());
    }
}
