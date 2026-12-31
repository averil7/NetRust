//! File konfigurasi sederhana `netrust_config.txt` di samping .exe.

use std::fs;
use std::path::PathBuf;

const DEFAULT_CONFIG: &str = "\
# NetRust - konfigurasi
# Baris diawali # adalah komentar.
#
# Batas UPLOAD (Mbps) untuk aplikasi latar belakang saat Mode Valorant aktif.
# Upload yang penuh (sync cloud, torrent seeding) adalah penyebab umum lag/packet loss.
limit_mbps=1
#
# Aplikasi latar belakang yang dibatasi uploadnya dan ditawarkan untuk ditutup.
# Tambah/hapus sesuai kebutuhan (nama file .exe, satu per baris).
app=steam.exe
app=EpicGamesLauncher.exe
app=Battle.net.exe
app=EADesktop.exe
app=upc.exe
app=OneDrive.exe
app=GoogleDriveFS.exe
app=Dropbox.exe
app=qbittorrent.exe
app=uTorrent.exe
app=BitTorrent.exe
app=IDMan.exe
";

pub struct Config {
    pub limit_mbps: f64,
    pub apps: Vec<String>,
}

pub fn path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("netrust_config.txt")
}

/// Hanya izinkan nama .exe yang aman (mencegah injeksi ke skrip PowerShell).
pub fn valid_exe(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && s.to_ascii_lowercase().ends_with(".exe")
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._- ".contains(c))
}

pub fn load() -> Config {
    let path = path();
    if !path.exists() {
        let _ = fs::write(&path, DEFAULT_CONFIG);
    }
    let text = fs::read_to_string(&path).unwrap_or_else(|_| DEFAULT_CONFIG.to_string());
    let mut cfg = Config { limit_mbps: 1.0, apps: Vec::new() };
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "limit_mbps" => {
                    if let Ok(n) = v.parse::<f64>() {
                        if n > 0.0 {
                            cfg.limit_mbps = n;
                        }
                    }
                }
                "app" if valid_exe(v) => cfg.apps.push(v.to_string()),
                _ => {}
            }
        }
    }
    cfg
}

/// Buka file konfigurasi di Notepad.
pub fn open_in_editor() {
    let p = path();
    if !p.exists() {
        let _ = fs::write(&p, DEFAULT_CONFIG);
    }
    let _ = std::process::Command::new("notepad.exe").arg(p).spawn();
}
