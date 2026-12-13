use crate::gui::theme::{METRIC_CYAN, STATUS_ERROR, TEXT_MUTED, TEXT_PRIMARY};
use crate::{platform, singbox};
use eframe::egui;
use egui::text::{LayoutJob, TextFormat};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub fn collect_diagnostic_text(app_dir: &Path) -> String {
    let mut out = String::with_capacity(16 * 1024);
    for (label, path) in [
        ("events.log", app_dir.join("events.log")),
        ("sing-box.log", singbox::log_path(app_dir)),
        ("elevation.log", app_dir.join("elevation.log")),
        ("health.log", app_dir.join("health.log")),
    ] {
        out.push_str(&format!("=== {label} (last 4KB) ===\n"));
        match read_tail(&path, 4096) {
            Some(text) if !text.is_empty() => out.push_str(&text),
            _ => out.push_str("(vazio ou não encontrado)\n"),
        }
        out.push_str("\n\n");
    }
    out
}

pub fn export_diagnostic_file(app_dir: &Path, text: &str) -> anyhow::Result<PathBuf> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = app_dir.join(format!("diagnostic-{timestamp}.txt"));
    std::fs::write(&path, text)?;
    platform::secure_file(&path)?;
    Ok(path)
}

pub fn log_layout_job(line: &str) -> LayoutJob {
    let color = if line.contains("failed") || line.contains("blocked") || line.contains("erro") {
        STATUS_ERROR
    } else if line.contains("event=") {
        METRIC_CYAN
    } else if line.starts_with('[') || line.starts_with("===") {
        TEXT_MUTED
    } else {
        TEXT_PRIMARY
    };

    let mut job = LayoutJob::default();
    job.append(
        line,
        0.0,
        TextFormat {
            font_id: egui::FontId::monospace(11.0),
            color,
            ..Default::default()
        },
    );
    job
}

fn read_tail(path: &Path, max_bytes: usize) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let start = length.saturating_sub(max_bytes as u64);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut data = Vec::with_capacity((length - start) as usize);
    file.read_to_end(&mut data).ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}
