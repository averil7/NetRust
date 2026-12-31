//! NetRust-Setup.exe - installer sederhana tanpa dependensi eksternal.
//! - Tanpa argumen  : memasang NetRust ke Program Files + shortcut Desktop & Start Menu
//! - `/uninstall`   : menghapus NetRust (dipanggil dari Settings > Apps)
#![windows_subsystem = "windows"]

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, SW_SHOWNORMAL,
};

/// Aplikasi utama dibawa di dalam installer.
static APP_EXE: &[u8] = include_bytes!("../../target/release/netrust.exe");

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TITLE: &str = "NetRust Setup";
const APP_NAME: &str = "NetRust";
const UNINSTALL_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\NetRust";
const NO_WINDOW: u32 = 0x0800_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn msg(text: &str, flags: u32) -> i32 {
    let (t, c) = (wide(text), wide(TITLE));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), flags) }
}

fn ask(text: &str) -> bool {
    msg(text, MB_YESNO | MB_ICONQUESTION) == IDYES
}

fn shell_open(file: &Path, verb: &str, params: &str) -> bool {
    let (v, f, p) = (wide(verb), wide(&file.to_string_lossy()), wide(params));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), v.as_ptr(), f.as_ptr(), p.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
    r as isize > 32
}

fn run(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .creation_flags(NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn powershell(script: &str) -> bool {
    let utf16: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    run("powershell.exe", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &base64(&utf16)])
}

fn install_dir() -> PathBuf {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    PathBuf::from(pf).join(APP_NAME)
}

/// Lokasi shortcut untuk semua user: (Desktop, Start Menu).
fn shortcut_paths() -> (PathBuf, PathBuf) {
    let public = std::env::var("PUBLIC").unwrap_or_else(|_| r"C:\Users\Public".into());
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    (
        PathBuf::from(public).join("Desktop").join("NetRust.lnk"),
        PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs\NetRust.lnk"),
    )
}

fn ps_quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', "''"))
}

fn stop_running_app() {
    run("taskkill", &["/IM", "NetRust.exe", "/F"]);
    std::thread::sleep(std::time::Duration::from_millis(400));
}

fn install() -> Result<PathBuf, String> {
    let dir = install_dir();
    let exe = dir.join("NetRust.exe");
    let uninstaller = dir.join("uninstall.exe");

    stop_running_app();
    fs::create_dir_all(&dir).map_err(|e| format!("Tidak bisa membuat folder {}:\n{e}", dir.display()))?;
    fs::write(&exe, APP_EXE).map_err(|e| format!("Tidak bisa menyalin NetRust.exe:\n{e}"))?;
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if me != uninstaller {
        fs::copy(&me, &uninstaller).map_err(|e| format!("Tidak bisa menyalin uninstaller:\n{e}"))?;
    }

    // Shortcut Desktop & Start Menu
    let (desk, start) = shortcut_paths();
    let mut script = String::from("$s = New-Object -ComObject WScript.Shell\n");
    for lnk in [&desk, &start] {
        script += &format!(
            "$l = $s.CreateShortcut({}); $l.TargetPath = {}; $l.WorkingDirectory = {}; $l.Description = 'Fokus koneksi untuk Valorant'; $l.Save()\n",
            ps_quote(lnk),
            ps_quote(&exe),
            ps_quote(&dir)
        );
    }
    if !powershell(&script) {
        return Err("NetRust terpasang, tetapi shortcut gagal dibuat.".into());
    }

    // Daftar di Settings > Apps (agar bisa di-uninstall seperti aplikasi biasa)
    let k = UNINSTALL_KEY;
    let exe_s = exe.to_string_lossy().to_string();
    let uninst = format!("\"{}\" /uninstall", uninstaller.to_string_lossy());
    let size_kb = ((APP_EXE.len() + fs::metadata(&me).map(|m| m.len() as usize).unwrap_or(0)) / 1024).to_string();
    let dir_s = dir.to_string_lossy().to_string();
    let entries: [(&str, &str, &str); 9] = [
        ("DisplayName", "REG_SZ", "NetRust"),
        ("DisplayVersion", "REG_SZ", VERSION),
        ("Publisher", "REG_SZ", "NetRust"),
        ("DisplayIcon", "REG_SZ", &exe_s),
        ("InstallLocation", "REG_SZ", &dir_s),
        ("UninstallString", "REG_SZ", &uninst),
        ("EstimatedSize", "REG_DWORD", &size_kb),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
    ];
    for (name, ty, data) in entries {
        run("reg", &["add", k, "/v", name, "/t", ty, "/d", data, "/f"]);
    }
    Ok(exe)
}

fn uninstall() {
    if !ask("Hapus NetRust dari komputer ini?\n\nSemua pengaturan jaringan NetRust juga akan dikembalikan ke normal.") {
        return;
    }
    let dir = install_dir();
    let exe = dir.join("NetRust.exe");

    stop_running_app();
    // Kembalikan pengaturan jaringan (hapus kebijakan QoS & pulihkan registry).
    if exe.exists() {
        let _ = Command::new(&exe).arg("--deactivate").creation_flags(NO_WINDOW).status();
    }

    let (desk, start) = shortcut_paths();
    let _ = fs::remove_file(desk);
    let _ = fs::remove_file(start);
    run("reg", &["delete", UNINSTALL_KEY, "/f"]);
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let _ = fs::remove_dir_all(PathBuf::from(pd).join(APP_NAME));
    let _ = fs::remove_file(&exe);
    let _ = fs::remove_file(dir.join("netrust_config.txt"));

    msg("NetRust telah dihapus dari komputer ini.", MB_OK | MB_ICONINFORMATION);

    // uninstall.exe sedang berjalan: hapus foldernya beberapa detik setelah proses ini selesai.
    let _ = Command::new("cmd")
        .args(["/c", &format!("ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{}\"", dir.display())])
        .creation_flags(NO_WINDOW)
        .spawn();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let uninstall_mode = args.iter().any(|a| a.eq_ignore_ascii_case("/uninstall"));

    if unsafe { IsUserAnAdmin() } == 0 {
        if let Ok(me) = std::env::current_exe() {
            if shell_open(&me, "runas", &args.join(" ")) {
                return;
            }
        }
        msg("Setup membutuhkan izin Administrator.\nJalankan lagi dan pilih 'Yes' pada dialog Windows.", MB_OK | MB_ICONERROR);
        return;
    }

    if uninstall_mode {
        uninstall();
        return;
    }

    let update = install_dir().join("NetRust.exe").exists();
    let question = format!(
        "{} NetRust v{VERSION}?\n\nNetRust membantu memprioritaskan koneksi Valorant dan mencari sumber packet loss.\n\nLokasi: {}\nShortcut: Desktop & Start Menu",
        if update { "Perbarui" } else { "Pasang" },
        install_dir().display()
    );
    if !ask(&question) {
        return;
    }
    match install() {
        Ok(exe) => {
            if ask("NetRust berhasil dipasang!\n\nShortcut sudah ada di Desktop dan Start Menu.\nBuka NetRust sekarang?") {
                shell_open(&exe, "open", "");
            }
        }
        Err(e) => {
            msg(&format!("Instalasi gagal:\n\n{e}"), MB_OK | MB_ICONERROR);
        }
    }
}
