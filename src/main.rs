//! NetRust - aplikasi ringan untuk memfokuskan koneksi ke Valorant & mendiagnosa packet loss.
#![windows_subsystem = "windows"]

mod app;
mod config;
mod ping;
mod procs;
mod system;

use eframe::egui;
use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn is_admin() -> bool {
    unsafe { IsUserAnAdmin() != 0 }
}

/// Jalankan ulang sebagai Administrator (muncul dialog UAC). `true` jika berhasil.
fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let r = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL)
    };
    r as isize > 32
}

fn main() -> eframe::Result<()> {
    // Dipakai uninstaller: kembalikan semua pengaturan jaringan tanpa membuka jendela.
    if std::env::args().nth(1).as_deref() == Some("--deactivate") {
        let _ = system::deactivate();
        return Ok(());
    }

    let admin = is_admin();
    if !admin && relaunch_as_admin() {
        return Ok(());
    }
    // Jika UAC ditolak, aplikasi tetap jalan dalam mode terbatas (tes & monitor saja).

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("NetRust")
            .with_inner_size([440.0, 620.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(app::icon()),
        ..Default::default()
    };
    eframe::run_native("NetRust", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, admin)))))
}
