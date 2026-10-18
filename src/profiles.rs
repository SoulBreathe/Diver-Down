//! Saved VPN profiles: lets a user keep several providers/servers imported
//! at once and switch between them without re-picking a `.conf` file every
//! time. Each profile is just the original `.conf` text, kept verbatim
//! under `<app_dir>/profiles/<name>.conf`; switching profiles rebuilds
//! `config.json` from the stored `.conf` and restarts the tunnel, exactly
//! like a fresh import would.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn profiles_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("profiles")
}

fn index_path(app_dir: &Path) -> PathBuf {
    profiles_dir(app_dir).join("profiles.json")
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    /// Order the profiles were added in, so the UI has a stable list order.
    profiles: Vec<String>,
    active: Option<String>,
}

fn load_index(app_dir: &Path) -> Index {
    std::fs::read_to_string(index_path(app_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_index(app_dir: &Path, index: &Index) -> Result<()> {
    std::fs::create_dir_all(profiles_dir(app_dir))?;
    std::fs::write(index_path(app_dir), serde_json::to_string_pretty(index)?)
        .context("writing profiles.json")
}

/// Turns a user-facing name (usually the `.conf` file's stem) into a safe
/// file name, so provider-supplied names with spaces/punctuation don't
/// break the on-disk layout.
fn slugify(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if slug.is_empty() {
        "profile".to_string()
    } else {
        slug
    }
}

fn conf_path(app_dir: &Path, slug: &str) -> PathBuf {
    profiles_dir(app_dir).join(format!("{slug}.conf"))
}

/// Names of every saved profile, in the order they were added.
pub fn list(app_dir: &Path) -> Vec<String> {
    load_index(app_dir).profiles
}

/// The currently active profile's name, if any.
pub fn active(app_dir: &Path) -> Option<String> {
    load_index(app_dir).active
}

/// Saves `conf_text` as a new profile (or overwrites an existing one with
/// the same name) and marks it active. Returns the stored name, which may
/// differ from `desired_name` if it needed to be slugified.
pub fn save(app_dir: &Path, desired_name: &str, conf_text: &str) -> Result<String> {
    let slug = slugify(desired_name);
    std::fs::create_dir_all(profiles_dir(app_dir))?;
    std::fs::write(conf_path(app_dir, &slug), conf_text)
        .with_context(|| format!("writing profile {slug}"))?;

    let mut index = load_index(app_dir);
    if !index.profiles.iter().any(|p| p == &slug) {
        index.profiles.push(slug.clone());
    }
    index.active = Some(slug.clone());
    save_index(app_dir, &index)?;
    Ok(slug)
}

/// Reads back a saved profile's `.conf` contents.
pub fn read(app_dir: &Path, name: &str) -> Result<String> {
    std::fs::read_to_string(conf_path(app_dir, name))
        .with_context(|| format!("reading saved profile '{name}'"))
}

/// Marks `name` as the active profile (does not rebuild config.json or
/// restart the tunnel -- the caller does that, same as a fresh import).
pub fn set_active(app_dir: &Path, name: &str) -> Result<()> {
    let mut index = load_index(app_dir);
    if !index.profiles.iter().any(|p| p == name) {
        anyhow::bail!("no saved profile named '{name}'");
    }
    index.active = Some(name.to_string());
    save_index(app_dir, &index)
}

/// Removes a saved profile. If it was the active one, clears `active`
/// without picking a new one -- the caller decides what (if anything) to
/// fall back to.
pub fn delete(app_dir: &Path, name: &str) -> Result<()> {
    let _ = std::fs::remove_file(conf_path(app_dir, name));
    let mut index = load_index(app_dir);
    index.profiles.retain(|p| p != name);
    if index.active.as_deref() == Some(name) {
        index.active = None;
    }
    save_index(app_dir, &index)
}

/// Picks a unique display name for a freshly imported `.conf` file, reusing
/// the file stem and disambiguating with a numeric suffix if a profile by
/// that name already exists (e.g. re-importing the same provider's file).
pub fn unique_name_for(app_dir: &Path, conf_path: &Path) -> String {
    let base = conf_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "profile".to_string());
    let existing = list(app_dir);
    let base_slug = slugify(&base);
    if !existing.contains(&base_slug) {
        return base;
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if !existing.contains(&slugify(&candidate)) {
            return candidate;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_list_and_switch() {
        let dir = std::env::temp_dir().join(format!("dt-profiles-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        save(&dir, "Provider A", "conf-a").unwrap();
        save(&dir, "Provider B", "conf-b").unwrap();

        assert_eq!(
            list(&dir),
            vec!["Provider_A".to_string(), "Provider_B".to_string()]
        );
        assert_eq!(active(&dir).as_deref(), Some("Provider_B"));

        set_active(&dir, "Provider_A").unwrap();
        assert_eq!(active(&dir).as_deref(), Some("Provider_A"));
        assert_eq!(read(&dir, "Provider_A").unwrap(), "conf-a");

        delete(&dir, "Provider_A").unwrap();
        assert_eq!(list(&dir), vec!["Provider_B".to_string()]);
        assert_eq!(active(&dir), None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
