//! Pengaturan Windows: kebijakan QoS (prioritas DSCP & batas upload) dan registry.
//! Semua perubahan bisa dikembalikan lewat `deactivate()`.

use std::fs;
use std::path::PathBuf;
use std::os::windows::process::CommandExt;
use std::process::Command;

use crate::config::{valid_exe, Config};

pub const VALORANT_EXE: &str = "VALORANT-Win64-Shipping.exe";
const PREFIX: &str = "NetRust_";

/// Jalankan program tanpa memunculkan jendela console (aplikasi GUI).
fn cmd(program: &str) -> Command {
    let mut c = Command::new(program);
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

const NLA_KEY: &str = r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\QoS";
const NLA_VALUE: &str = "Do not use NLA";

// ---------- PowerShell ----------

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// Jalankan skrip PowerShell via -EncodedCommand (aman dari masalah tanda kutip).
fn powershell(script: &str) -> Result<String, String> {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let out = cmd("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(base64(&utf16))
        .output()
        .map_err(|e| format!("gagal menjalankan PowerShell: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() {
        Ok(stdout)
    } else {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if stderr.is_empty() { stdout } else { stderr })
    }
}

// ---------- Registry ----------

fn reg_query(key: &str, value: &str) -> Option<String> {
    let out = cmd("reg").args(["query", key, "/v", value]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let toks: Vec<&str> = line.split_whitespace().collect();
        if let Some(i) = toks.iter().position(|t| t.starts_with("REG_")) {
            return Some(toks[i + 1..].join(" "));
        }
    }
    None
}

fn reg_set_sz(key: &str, value: &str, data: &str) -> bool {
    cmd("reg")
        .args(["add", key, "/v", value, "/t", "REG_SZ", "/d", data, "/f"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn reg_delete(key: &str, value: &str) -> bool {
    cmd("reg")
        .args(["delete", key, "/v", value, "/f"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

// ---------- Backup ----------

fn backup_path() -> PathBuf {
    let base = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    PathBuf::from(base).join("NetRust").join("backup.txt")
}

fn save_backup_once() {
    let p = backup_path();
    if p.exists() {
        return; // simpan nilai asli hanya sekali, jangan ditimpa saat aktivasi ulang
    }
    let nla = reg_query(NLA_KEY, NLA_VALUE).unwrap_or_else(|| "<none>".into());
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(&p, format!("nla={nla}\n"));
}

fn restore_backup() {
    let p = backup_path();
    let Ok(text) = fs::read_to_string(&p) else { return };
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("nla=") {
            if v == "<none>" {
                reg_delete(NLA_KEY, NLA_VALUE);
            } else {
                reg_set_sz(NLA_KEY, NLA_VALUE, v);
            }
        }
    }
    let _ = fs::remove_file(&p);
}

// ---------- API publik ----------

pub struct ActivateReport {
    pub limited: Vec<String>,
}

pub fn activate(cfg: &Config) -> Result<ActivateReport, String> {
    save_backup_once();
    // Wajib agar penandaan DSCP berlaku di PC rumahan (bukan anggota domain kantor).
    reg_set_sz(NLA_KEY, NLA_VALUE, "1");

    let bits = (cfg.limit_mbps * 1_000_000.0).round().max(8000.0) as u64;
    let mut s = String::from("$ErrorActionPreference='Stop'\n");
    s += &format!(
        "Get-NetQosPolicy -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like '{PREFIX}*' }} | Remove-NetQosPolicy -Confirm:$false\n"
    );
    // Prioritas tertinggi (DSCP 46 = Expedited Forwarding / WMM Voice di WiFi) untuk Valorant.
    s += &format!(
        "New-NetQosPolicy -Name '{PREFIX}Valorant' -AppPathNameMatchCondition '{VALORANT_EXE}' -DSCPAction 46 -NetworkProfile All | Out-Null\n"
    );
    let mut limited = Vec::new();
    for app in cfg.apps.iter().filter(|a| valid_exe(a)) {
        s += &format!(
            "New-NetQosPolicy -Name '{PREFIX}Limit_{app}' -AppPathNameMatchCondition '{app}' -ThrottleRateActionBitsPerSecond {bits} -NetworkProfile All | Out-Null\n"
        );
        limited.push(app.clone());
    }
    s += "Write-Output 'OK'\n";
    powershell(&s)?;
    Ok(ActivateReport { limited })
}

pub fn deactivate() -> Result<(), String> {
    let s = format!(
        "Get-NetQosPolicy -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like '{PREFIX}*' }} | Remove-NetQosPolicy -Confirm:$false\nWrite-Output 'OK'"
    );
    let r = powershell(&s);
    restore_backup();
    r.map(|_| ())
}

/// Jumlah kebijakan NetRust yang sedang terpasang (None jika gagal dicek).
pub fn active_policies() -> Option<usize> {
    let s = format!(
        "@(Get-NetQosPolicy -ErrorAction SilentlyContinue | Where-Object {{ $_.Name -like '{PREFIX}*' }}).Count"
    );
    powershell(&s).ok()?.trim().parse().ok()
}
