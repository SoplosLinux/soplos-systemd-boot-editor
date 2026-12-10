// Pure text work on the files of systemd-boot: loader.conf, the Type #1 entries
// of loader/entries and the kernel command line, with the checks every value
// goes through. Nothing here touches the disk, so all of it can be tested on
// plain strings; privileged.rs does the writing.
//
// Only text is edited. Kernels and boot loader binaries are never copied or
// changed, so what was signed for Secure Boot stays signed.

use serde::Serialize;

const MAX_CMDLINE: usize = 4096;
const MAX_ENTRY: usize = 4096;

/// The prefix of the files of the entries added from this program.
pub const CUSTOM_PREFIX: &str = "soplos-custom-";

const ENTRY_KEYS: [&str; 10] = ["title", "version", "sort-key", "machine-id", "linux", "initrd", "efi", "options", "devicetree", "architecture"];

/// A `key value` line of a loader file, comments and blank lines left out.
fn pair(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    line.split_once(char::is_whitespace).map(|(key, value)| (key, value.trim()))
}

pub fn value_of<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().filter_map(pair).find(|(k, _)| *k == key).map(|(_, v)| v)
}

/// A file name of loader/entries: no folders, plain characters only.
pub fn valid_entry_file(name: &str) -> bool {
    name.len() <= 200
        && name.ends_with(".conf")
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "._+-~".contains(c))
}

/// Whether a setting of loader.conf may be written. An empty value removes it.
pub fn validate_setting(key: &str, value: &str) -> Result<(), String> {
    let ok = match key {
        "timeout" => matches!(value, "menu-force" | "menu-hidden") || (!value.is_empty() && value.len() <= 4 && value.chars().all(|c| c.is_ascii_digit())),
        // The last booted entry, a pattern of one token, or one entry.
        "default" => {
            value == "@saved"
                || valid_entry_file(value)
                || value.strip_suffix("-*").is_some_and(|token| !token.is_empty() && token.len() <= 64 && token.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)))
        }
        "console-mode" => matches!(value, "" | "0" | "1" | "2" | "auto" | "max" | "keep"),
        "editor" | "auto-entries" | "auto-firmware" => matches!(value, "" | "yes" | "no"),
        _ => return Err(format!("Not a setting of this program: {key}")),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("The value of {key} is not valid"))
    }
}

/// Replaces each key where it is written, keeping comments, appends the ones
/// the file did not have and drops those given an empty value.
pub fn apply_settings(original: &str, changes: &[(String, String)]) -> String {
    let mut done: Vec<&str> = Vec::new();
    let mut out = String::new();
    for line in original.lines() {
        match changes.iter().find(|(k, _)| pair(line).is_some_and(|(key, _)| key == k)) {
            Some((k, v)) => {
                if !done.contains(&k.as_str()) && !v.is_empty() {
                    out.push_str(&format!("{k} {v}\n"));
                }
                done.push(k);
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    for (k, v) in changes {
        if !done.contains(&k.as_str()) && !v.is_empty() {
            out.push_str(&format!("{k} {v}\n"));
        }
    }
    out
}

pub fn validate_cmdline(line: &str) -> Result<(), String> {
    if line.len() > MAX_CMDLINE || line.chars().any(char::is_control) || line.trim_start().starts_with('#') {
        return Err("The kernel command line is not valid".to_string());
    }
    if !line.split_whitespace().any(|word| word.starts_with("root=")) {
        return Err("The kernel command line has no root=".to_string());
    }
    Ok(())
}

/// The command line of /etc/kernel/cmdline, as kernel-install reads it.
pub fn read_cmdline_text(text: &str) -> String {
    text.lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a file is one kernel-install wrote for the kernels of this system.
pub fn is_kernel_entry(file: &str, token: &str) -> bool {
    !token.is_empty() && valid_entry_file(file) && file.strip_prefix(token).is_some_and(|rest| rest.starts_with('-'))
}

/// The entry with its `options` line replaced. A systemd.machine_id= that
/// kernel-install put there is kept.
pub fn set_options(entry: &str, cmdline: &str) -> String {
    let machine = value_of(entry, "options")
        .and_then(|old| old.split_whitespace().find(|w| w.starts_with("systemd.machine_id=")))
        .filter(|_| !cmdline.contains("systemd.machine_id="));
    let options = format!("{} {}", cmdline.trim(), machine.unwrap_or_default());
    let mut done = false;
    let mut out = String::new();
    for line in entry.lines() {
        if pair(line).is_some_and(|(key, _)| key == "options") {
            if !done {
                out.push_str(&format!("options    {}\n", options.trim_end()));
                done = true;
            }
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !done {
        out.push_str(&format!("options    {}\n", options.trim_end()));
    }
    out
}

/// The files of the boot partition an entry loads, with their key.
pub fn entry_files(entry: &str) -> Vec<(&str, &str)> {
    entry.lines().filter_map(pair).filter(|(k, _)| matches!(*k, "linux" | "initrd" | "efi" | "devicetree")).collect()
}

/// An entry typed by the user. Gives the name of its file.
pub fn validate_entry(text: &str) -> Result<String, String> {
    if text.len() > MAX_ENTRY || text.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err("The entry is not valid".to_string());
    }
    for line in text.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')) {
        if !pair(line).is_some_and(|(key, value)| ENTRY_KEYS.contains(&key) && !value.is_empty()) {
            return Err(format!("This line is not part of a boot entry: {line}"));
        }
    }
    if value_of(text, "linux").is_none() && value_of(text, "efi").is_none() {
        return Err("The entry needs a linux or an efi line".to_string());
    }
    if entry_files(text).iter().any(|(_, path)| !path.starts_with('/') || path.split('/').any(|p| p == "..")) {
        return Err("The paths of an entry start with / and are on the boot partition".to_string());
    }
    let title = value_of(text, "title").ok_or("The entry needs a title line")?;
    let mut slug: String = title.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    slug.truncate(60);
    let slug = slug.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if slug.is_empty() {
        return Err("The title needs at least one Latin letter or number".to_string());
    }
    Ok(format!("{CUSTOM_PREFIX}{slug}.conf"))
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub file: String,
    pub title: String,
    pub version: String,
    pub path: String,
    pub custom: bool,
    pub kernel: bool,
}

pub fn parse_entry(file: &str, text: &str, token: &str) -> Entry {
    let get = |key: &str| value_of(text, key).unwrap_or_default().to_string();
    let title = get("title");
    Entry {
        file: file.to_string(),
        title: if title.is_empty() { file.to_string() } else { title },
        version: get("version"),
        path: value_of(text, "linux").or_else(|| value_of(text, "efi")).unwrap_or_default().to_string(),
        custom: file.starts_with(CUSTOM_PREFIX),
        kernel: is_kernel_entry(file, token),
    }
}

/// Compares versions the way a person reads them: numbers by value.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |s: &str| {
        let mut out: Vec<(u64, String)> = Vec::new();
        for c in s.chars() {
            match (c.to_digit(10), out.last_mut()) {
                (Some(d), Some((n, text))) if text.is_empty() => *n = n.saturating_mul(10).saturating_add(d.into()),
                (Some(d), _) => out.push((d.into(), String::new())),
                (None, Some((_, text))) if !text.is_empty() => text.push(c),
                (None, _) => out.push((0, c.to_string())),
            }
        }
        out
    };
    parts(a).cmp(&parts(b))
}

/// Kernels first, newest first; then the rest by name.
pub fn sort_entries(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        b.kernel
            .cmp(&a.kernel)
            .then_with(|| if a.kernel { natural(&b.version, &a.version) } else { a.file.cmp(&b.file) })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = "# Boot Loader Specification type#1 entry\ntitle      Soplos Linux Tyson\nversion    7.3.8\noptions    root=UUID=1 ro quiet systemd.machine_id=abc\nlinux      /tyson/7.3.8/linux\ninitrd     /tyson/7.3.8/initrd\n";

    fn change(key: &str, value: &str) -> (String, String) {
        (key.into(), value.into())
    }

    #[test]
    fn loader_settings_are_checked() {
        for (key, value) in [("timeout", "5"), ("timeout", "menu-force"), ("default", "tyson-*"), ("default", "@saved"), ("default", "tyson-7.3.8.conf"), ("console-mode", "max")] {
            assert!(validate_setting(key, value).is_ok(), "{key} {value}");
        }
        for (key, value) in [("timeout", ""), ("default", "*"), ("default", "../x.conf"), ("editor", "yes\ndefault x"), ("secure-boot-enroll", "force")] {
            assert!(validate_setting(key, value).is_err(), "{key} {value}");
        }
    }

    #[test]
    fn loader_conf_keeps_comments() {
        let out = apply_settings("#timeout 3\n#console-mode keep\ndefault tyson-*\n", &[change("default", "@saved"), change("timeout", "5"), change("editor", "")]);
        assert_eq!(out, "#timeout 3\n#console-mode keep\ndefault @saved\ntimeout 5\n");
        assert_eq!(value_of(&out, "timeout"), Some("5"));
    }

    #[test]
    fn only_the_options_of_an_entry_change() {
        let out = set_options(ENTRY, "root=UUID=1 splash");
        assert!(out.contains("options    root=UUID=1 splash systemd.machine_id=abc\n"));
        assert!(out.contains("linux      /tyson/7.3.8/linux\n"));
        assert_eq!(out.lines().count(), ENTRY.lines().count());
    }

    #[test]
    fn kernel_entries_are_the_ones_of_the_token() {
        assert!(is_kernel_entry("tyson-7.3.8.conf", "tyson"));
        assert!(!is_kernel_entry("snapshot-timeshift-1.conf", "tyson"));
        assert!(!is_kernel_entry("tysonx-1.conf", "tyson"));
        assert!(!is_kernel_entry("tyson-1.conf", ""));
    }

    #[test]
    fn custom_entries_are_checked() {
        let name = validate_entry("title My System!\nefi /EFI/other/loader.efi\n").unwrap();
        assert_eq!(name, "soplos-custom-my-system.conf");
        assert!(valid_entry_file(&name));
        assert!(validate_entry("title A\nefi EFI/x.efi").is_err());
        assert!(validate_entry("title A\nefi /../x.efi").is_err());
        assert!(validate_entry("title A\ntimeout 0\nefi /x.efi").is_err());
        assert!(validate_entry("title A\noptions quiet").is_err());
        assert!(validate_entry("efi /x.efi").is_err());
    }

    #[test]
    fn entries_are_listed_newest_first() {
        let entry = |file: &str, version: &str| parse_entry(file, &format!("version {version}\n"), "tyson");
        let mut list = vec![entry("soplos-custom-a.conf", ""), entry("tyson-7.3.9.conf", "7.3.9"), entry("tyson-7.3.10.conf", "7.3.10")];
        sort_entries(&mut list);
        assert_eq!(list.iter().map(|e| e.file.as_str()).collect::<Vec<_>>(), ["tyson-7.3.10.conf", "tyson-7.3.9.conf", "soplos-custom-a.conf"]);
    }
}
