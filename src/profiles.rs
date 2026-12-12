//! Gerencia os perfis WireGuard salvos pelo usuário.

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
    /// Nomes dos perfis na ordem em que foram adicionados.
    profiles: Vec<String>,
    active: Option<String>,
}

fn load_index(app_dir: &Path) -> Index {
    std::fs::read_to_string(index_path(app_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    {
        let mut file = std::fs::File::create(&temporary)?;
        use std::io::Write;
        file.write_all(contents)?;
        file.sync_all()?;
    }
    #[cfg(windows)]
    if path.exists() {
        std::fs::remove_file(path)?;
    }
    std::fs::rename(&temporary, path)?;
    crate::platform::secure_file(path)?;
    Ok(())
}

fn save_index(app_dir: &Path, index: &Index) -> Result<()> {
    std::fs::create_dir_all(profiles_dir(app_dir))?;
    crate::platform::secure_directory(&profiles_dir(app_dir))?;
    let contents = serde_json::to_string_pretty(index)?;
    write_atomic(&index_path(app_dir), contents.as_bytes()).context("writing profiles.json")
}

/// Converte o nome do perfil para um formato seguro no sistema de arquivos.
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

/// Retorna os nomes dos perfis salvos na ordem de criação.
pub fn list(app_dir: &Path) -> Vec<String> {
    load_index(app_dir).profiles
}

/// Retorna o perfil atualmente ativo, se houver.
pub fn active(app_dir: &Path) -> Option<String> {
    load_index(app_dir).active
}

/// Salva o arquivo como perfil e marca-o como ativo.
pub fn save(app_dir: &Path, desired_name: &str, conf_text: &str) -> Result<String> {
    let slug = slugify(desired_name);
    std::fs::create_dir_all(profiles_dir(app_dir))?;
    crate::platform::secure_directory(&profiles_dir(app_dir))?;
    write_atomic(&conf_path(app_dir, &slug), conf_text.as_bytes())
        .with_context(|| format!("writing profile {slug}"))?;

    let mut index = load_index(app_dir);
    if !index.profiles.iter().any(|p| p == &slug) {
        index.profiles.push(slug.clone());
    }
    index.active = Some(slug.clone());
    save_index(app_dir, &index)?;
    Ok(slug)
}

/// Lê o conteúdo original do perfil salvo.
pub fn read(app_dir: &Path, name: &str) -> Result<String> {
    std::fs::read_to_string(conf_path(app_dir, name))
        .with_context(|| format!("reading saved profile '{name}'"))
}

/// Marca o perfil informado como ativo.
pub fn set_active(app_dir: &Path, name: &str) -> Result<()> {
    let mut index = load_index(app_dir);
    if !index.profiles.iter().any(|p| p == name) {
        anyhow::bail!("no saved profile named '{name}'");
    }
    index.active = Some(name.to_string());
    save_index(app_dir, &index)
}

/// Exclui um perfil salvo e limpa a seleção se ele estiver ativo.
pub fn delete(app_dir: &Path, name: &str) -> Result<()> {
    let _ = std::fs::remove_file(conf_path(app_dir, name));
    let mut index = load_index(app_dir);
    index.profiles.retain(|p| p != name);
    if index.active.as_deref() == Some(name) {
        index.active = None;
    }
    save_index(app_dir, &index)
}

/// Gera um nome único para um arquivo `.conf` importado.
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
