//! Tampilan GUI NetRust (egui). Semua pekerjaan berat berjalan di thread terpisah
//! agar jendela tidak pernah "Not Responding", dan layar hanya digambar ulang bila perlu
//! (hemat CPU saat bermain).

use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Frame, Margin, RichText, Sense, Stroke, Ui};

use crate::{config, ping, procs, system};

// ---------- Palet warna ----------
const BG: Color32 = Color32::from_rgb(13, 17, 24);
const CARD: Color32 = Color32::from_rgb(22, 28, 38);
const CARD_HI: Color32 = Color32::from_rgb(32, 40, 54);
const TEXT: Color32 = Color32::from_rgb(232, 236, 242);
const MUTED: Color32 = Color32::from_rgb(138, 148, 164);
const ACCENT: Color32 = Color32::from_rgb(255, 70, 85);
const GOOD: Color32 = Color32::from_rgb(52, 211, 153);
const WARN: Color32 = Color32::from_rgb(250, 204, 21);
const BAD: Color32 = Color32::from_rgb(248, 113, 113);

const VERSION: &str = env!("CARGO_PKG_VERSION");
const INTERNET_TARGETS: [(&str, Ipv4Addr); 2] =
    [("Cloudflare 1.1.1.1", Ipv4Addr::new(1, 1, 1, 1)), ("Google 8.8.8.8", Ipv4Addr::new(8, 8, 8, 8))];
const MONITOR_CAP: usize = 120; // 120 sampel x 0.5 detik = 1 menit grafik

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Boost,
    Test,
    Monitor,
    Tips,
}

enum Msg {
    Status(Option<usize>),
    Activated(Result<system::ActivateReport, String>, Vec<procs::Proc>),
    Deactivated(Result<(), String>),
    Killed(usize),
    TestDone(Vec<(String, Option<ping::Stats>)>, bool),
}

struct Series {
    name: String,
    recent: VecDeque<Option<u32>>,
    sent: u32,
    lost: u32,
}

struct Monitor {
    stop: Arc<AtomicBool>,
    data: Arc<Mutex<Vec<Series>>>,
    started: Instant,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub struct App {
    admin: bool,
    tab: Tab,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    policies: Option<usize>,
    busy: Option<&'static str>,
    message: Option<(Color32, String)>,
    hogs: Vec<procs::Proc>,
    valorant: bool,
    last_proc_check: Instant,
    testing: bool,
    test_result: Option<(Vec<(String, Option<ping::Stats>)>, bool)>,
    monitor: Option<Monitor>,
    limit_mbps: f64,
    app_count: usize,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, admin: bool) -> Self {
        apply_theme(&cc.egui_ctx);
        let (tx, rx) = channel();
        let cfg = config::load();
        let app = Self {
            admin,
            tab: Tab::Boost,
            tx,
            rx,
            policies: None,
            busy: Some("Memeriksa status..."),
            message: None,
            hogs: Vec::new(),
            valorant: procs::is_running(system::VALORANT_EXE),
            last_proc_check: Instant::now(),
            testing: false,
            test_result: None,
            monitor: None,
            limit_mbps: cfg.limit_mbps,
            app_count: cfg.apps.len(),
        };
        app.spawn(&cc.egui_ctx, || Msg::Status(system::active_policies()));
        // Opsi pengembang (untuk screenshot dokumentasi): NETRUST_TAB=test|monitor|tips
        let mut app = app;
        match std::env::var("NETRUST_TAB").unwrap_or_default().as_str() {
            "test" => {
                app.tab = Tab::Test;
                app.start_test(&cc.egui_ctx);
            }
            "monitor" => {
                app.tab = Tab::Monitor;
                app.start_monitor(&cc.egui_ctx);
            }
            "tips" => app.tab = Tab::Tips,
            _ => {}
        }
        app
    }

    fn spawn(&self, ctx: &egui::Context, job: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }

    fn handle_messages(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Status(n) => {
                    self.policies = n;
                    self.busy = None;
                }
                Msg::Activated(res, hogs) => {
                    match res {
                        Ok(rep) => {
                            self.message = Some((
                                GOOD,
                                format!(
                                    "Mode Valorant aktif. {} aplikasi latar dibatasi. Restart Valorant jika sudah terbuka.",
                                    rep.limited.len()
                                ),
                            ));
                            self.hogs = hogs;
                        }
                        Err(e) => self.message = Some((BAD, format!("Gagal: {e}"))),
                    }
                    self.spawn(ctx, || Msg::Status(system::active_policies()));
                }
                Msg::Deactivated(res) => {
                    self.message = Some(match res {
                        Ok(()) => (MUTED, "Mode Valorant dimatikan. Jaringan kembali normal.".into()),
                        Err(e) => (BAD, format!("Gagal: {e}")),
                    });
                    self.hogs.clear();
                    self.spawn(ctx, || Msg::Status(system::active_policies()));
                }
                Msg::Killed(n) => {
                    self.message = Some((GOOD, format!("{n} proses pemakan bandwidth ditutup.")));
                    self.hogs.clear();
                }
                Msg::TestDone(r, gw) => {
                    self.testing = false;
                    self.test_result = Some((r, gw));
                }
            }
        }
    }

    // ---------- Aksi ----------

    fn toggle_mode(&mut self, ctx: &egui::Context) {
        let active = self.policies.unwrap_or(0) > 0;
        self.message = None;
        if active {
            self.busy = Some("Mengembalikan pengaturan...");
            self.spawn(ctx, || Msg::Deactivated(system::deactivate()));
        } else {
            self.busy = Some("Mengaktifkan Mode Valorant...");
            let cfg = config::load();
            self.limit_mbps = cfg.limit_mbps;
            self.app_count = cfg.apps.len();
            self.spawn(ctx, move || {
                let res = system::activate(&cfg);
                let hogs = procs::list()
                    .into_iter()
                    .filter(|p| cfg.apps.iter().any(|a| a.eq_ignore_ascii_case(&p.name)))
                    .collect();
                Msg::Activated(res, hogs)
            });
        }
    }

    fn start_test(&mut self, ctx: &egui::Context) {
        self.testing = true;
        self.test_result = None;
        self.spawn(ctx, || {
            let gw = ping::default_gateway();
            let mut targets: Vec<(String, Ipv4Addr)> = Vec::new();
            if let Some(g) = gw {
                targets.push((format!("Router {g}"), g));
            }
            for (n, a) in INTERNET_TARGETS {
                targets.push((n.to_string(), a));
            }
            let handles: Vec<_> = targets
                .into_iter()
                .map(|(name, addr)| thread::spawn(move || (name, ping::series(addr, 100, Duration::from_millis(100), 1000))))
                .collect();
            Msg::TestDone(handles.into_iter().filter_map(|h| h.join().ok()).collect(), gw.is_some())
        });
    }

    fn start_monitor(&mut self, ctx: &egui::Context) {
        let mut targets: Vec<(String, Ipv4Addr)> = Vec::new();
        if let Some(g) = ping::default_gateway() {
            targets.push((format!("Router {g}"), g));
        }
        targets.push(("Internet (1.1.1.1)".into(), INTERNET_TARGETS[0].1));

        let stop = Arc::new(AtomicBool::new(false));
        let data = Arc::new(Mutex::new(
            targets
                .iter()
                .map(|(n, _)| Series { name: n.clone(), recent: VecDeque::new(), sent: 0, lost: 0 })
                .collect::<Vec<_>>(),
        ));
        for (i, (_, addr)) in targets.into_iter().enumerate() {
            let (stop, data, ctx) = (stop.clone(), data.clone(), ctx.clone());
            thread::spawn(move || {
                let Some(mut p) = ping::Pinger::new() else { return };
                while !stop.load(Ordering::Relaxed) {
                    let t = Instant::now();
                    let r = p.ping(addr, 1000);
                    if let Ok(mut d) = data.lock() {
                        let s = &mut d[i];
                        s.sent += 1;
                        if r.is_none() {
                            s.lost += 1;
                        }
                        s.recent.push_back(r);
                        if s.recent.len() > MONITOR_CAP {
                            s.recent.pop_front();
                        }
                    }
                    ctx.request_repaint();
                    if let Some(rest) = Duration::from_millis(500).checked_sub(t.elapsed()) {
                        thread::sleep(rest);
                    }
                }
            });
        }
        self.monitor = Some(Monitor { stop, data, started: Instant::now() });
    }

    // ---------- Tampilan ----------

    fn header(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
            let c = rect.center();
            let p = ui.painter();
            p.circle_filled(c, 20.0, ACCENT);
            p.circle_stroke(c, 11.0, Stroke::new(3.0f32, Color32::WHITE));
            p.circle_filled(c, 4.0, Color32::WHITE);
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("NetRust").size(24.0).strong().color(TEXT));
                    ui.label(RichText::new(format!("v{VERSION}")).size(12.0).color(MUTED));
                });
                ui.label(RichText::new("Fokus koneksi untuk Valorant").size(13.0).color(MUTED));
            });
        });
    }

    fn status_row(&self, ui: &mut Ui) {
        let active = self.policies.unwrap_or(0) > 0;
        ui.columns(2, |cols| {
            status_chip(
                &mut cols[0],
                "MODE VALORANT",
                match self.policies {
                    None => ("Memeriksa...", MUTED),
                    Some(_) if active => ("AKTIF", GOOD),
                    Some(_) => ("NONAKTIF", MUTED),
                },
            );
            status_chip(
                &mut cols[1],
                "GAME VALORANT",
                if self.valorant { ("Berjalan", GOOD) } else { ("Tidak berjalan", MUTED) },
            );
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let items = [(Tab::Boost, "Boost"), (Tab::Test, "Tes Koneksi"), (Tab::Monitor, "Monitor"), (Tab::Tips, "Tips")];
        ui.horizontal(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let w = (ui.available_width() - gap * 3.0) / 4.0;
            for (tab, label) in items {
                let sel = self.tab == tab;
                let b = egui::Button::new(RichText::new(label).size(13.0).strong().color(if sel { Color32::WHITE } else { MUTED }))
                    .fill(if sel { ACCENT } else { CARD })
                    .stroke(Stroke::NONE)
                    .corner_radius(8)
                    .min_size(vec2(w, 34.0));
                if ui.add(b).clicked() {
                    self.tab = tab;
                }
            }
        });
    }

    fn tab_boost(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let active = self.policies.unwrap_or(0) > 0;
        if !self.admin {
            notice(ui, WARN, "Mode terbatas", "Buka ulang NetRust dan pilih 'Yes' pada dialog Administrator untuk memakai Mode Valorant.");
            ui.add_space(4.0);
        }

        // Tombol utama
        let (label, fill, stroke) = if active {
            ("MATIKAN MODE VALORANT", CARD_HI, Stroke::new(1.5f32, ACCENT))
        } else {
            ("AKTIFKAN MODE VALORANT", ACCENT, Stroke::NONE)
        };
        let enabled = self.admin && self.busy.is_none();
        let btn = egui::Button::new(RichText::new(label).size(17.0).strong().color(Color32::WHITE))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(12);
        if big(ui, enabled, btn, 58.0) {
            self.toggle_mode(ctx);
        }

        if let Some(b) = self.busy {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(ACCENT));
                ui.label(RichText::new(b).color(MUTED));
            });
        } else if let Some((c, m)) = &self.message {
            ui.label(RichText::new(m).color(*c));
        }

        // Tawaran menutup aplikasi pemakan bandwidth
        if !self.hogs.is_empty() {
            let mut names: Vec<String> = self.hogs.iter().map(|p| p.name.clone()).collect();
            names.sort_unstable();
            names.dedup();
            let mut close = false;
            let mut dismiss = false;
            card(ui, |ui| {
                ui.label(RichText::new("Aplikasi pemakan bandwidth terdeteksi").strong().color(WARN));
                ui.label(RichText::new(names.join(", ")).color(TEXT));
                ui.label(
                    RichText::new("Windows tidak bisa membatasi download mereka. Tutup sekarang agar tidak mengganggu game?")
                        .size(12.5)
                        .color(MUTED),
                );
                ui.horizontal(|ui| {
                    close = ui.add(small_btn("Tutup semua", ACCENT)).clicked();
                    dismiss = ui.add(small_btn("Biarkan", CARD_HI)).clicked();
                });
            });
            if close {
                let pids: Vec<u32> = self.hogs.iter().map(|p| p.pid).collect();
                self.spawn(ctx, move || Msg::Killed(pids.into_iter().filter(|&pid| procs::kill(pid)).count()));
                self.hogs.clear();
            }
            if dismiss {
                self.hogs.clear();
            }
        }

        ui.add_space(2.0);
        card(ui, |ui| {
            ui.label(RichText::new("Yang dilakukan Mode Valorant").strong().color(TEXT));
            ui.add_space(2.0);
            feature(ui, "Prioritas tertinggi untuk paket Valorant", "Tanda QoS DSCP 46, di WiFi masuk antrian 'Voice' (dikirim duluan).");
            feature(
                ui,
                &format!("Batasi upload {} aplikasi latar", self.app_count),
                &format!("Steam, OneDrive, torrent, dll maks. {} Mbps agar jalur tidak penuh.", self.limit_mbps),
            );
            feature(ui, "Aman untuk anti-cheat", "Tidak menyentuh file, memori, atau proses Valorant & Vanguard.");
            ui.add_space(4.0);
            if ui.add(small_btn("Edit daftar aplikasi", CARD_HI)).clicked() {
                config::open_in_editor();
            }
        });
        ui.label(
            RichText::new("Pertama kali dipakai: restart PC sekali agar prioritas berlaku penuh.").size(12.0).color(MUTED),
        );
    }

    fn tab_test(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.label(
            RichText::new("Mengirim 100 ping ke router dan internet untuk mencari sumber packet loss. Jangan download saat tes.")
                .color(MUTED),
        );
        let label = if self.testing { "MENGETES... (±10 detik)" } else { "MULAI TES" };
        let btn = egui::Button::new(RichText::new(label).size(16.0).strong().color(Color32::WHITE))
            .fill(ACCENT)
            .corner_radius(12);
        if big(ui, !self.testing, btn, 50.0) {
            self.start_test(ctx);
        }
        if self.testing {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(ACCENT));
                ui.label(RichText::new("Sedang mengukur...").color(MUTED));
            });
        }

        let Some((results, has_gw)) = &self.test_result else { return };
        if !has_gw {
            notice(ui, WARN, "Router tidak terdeteksi", "Pastikan PC terhubung ke jaringan.");
        }
        for (name, s) in results {
            card(ui, |ui| match s {
                Some(s) => stat_row(ui, name, s),
                None => {
                    ui.label(RichText::new(format!("{name}: gagal dites")).color(BAD));
                }
            });
        }
        let (color, title, detail) = diagnose(results, *has_gw);
        notice(ui, color, title, detail);
    }

    fn tab_monitor(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        ui.label(
            RichText::new("Biarkan berjalan sambil bermain. Loss di Router = masalah WiFi/LAN. Loss hanya di Internet = masalah ISP.")
                .color(MUTED),
        );
        let running = self.monitor.is_some();
        let (label, fill) = if running { ("HENTIKAN MONITOR", CARD_HI) } else { ("MULAI MONITOR", ACCENT) };
        let btn = egui::Button::new(RichText::new(label).size(16.0).strong().color(Color32::WHITE))
            .fill(fill)
            .stroke(if running { Stroke::new(1.5f32, ACCENT) } else { Stroke::NONE })
            .corner_radius(12);
        if big(ui, true, btn, 50.0) {
            if running {
                self.monitor = None;
            } else {
                self.start_monitor(ctx);
            }
        }

        let Some(m) = &self.monitor else { return };
        let secs = m.started.elapsed().as_secs();
        ui.label(RichText::new(format!("Berjalan {:02}:{:02}", secs / 60, secs % 60)).color(MUTED));
        let Ok(data) = m.data.lock() else { return };
        for s in data.iter() {
            card(ui, |ui| {
                let last: Vec<Option<u32>> = s.recent.iter().rev().take(20).copied().collect();
                let st = ping::Stats::from_samples(&last);
                let session = if s.sent == 0 { 0.0 } else { s.lost as f64 * 100.0 / s.sent as f64 };
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&s.name).strong().color(TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(format!("{:.0} ms", st.avg_ms)).color(TEXT));
                        ui.label(RichText::new(format!("loss {:.0}%", st.loss_pct())).strong().color(loss_color(st.loss_pct())));
                    });
                });
                sparkline(ui, &s.recent);
                ui.label(
                    RichText::new(format!("Sesi ini: {} ping, {} hilang ({:.1}%)", s.sent, s.lost, session))
                        .size(12.0)
                        .color(MUTED),
                );
            });
        }
    }

    fn tab_tips(&self, ui: &mut Ui) {
        let tips = [
            ("Pakai kabel LAN", "WiFi adalah penyebab packet loss nomor satu. Kabel hampir selalu menyelesaikannya."),
            ("WiFi 5 GHz & dekat router", "Jika harus WiFi, pakai jaringan 5 GHz dan hindari tembok tebal."),
            ("Cek perangkat lain", "HP/TV/PC lain yang download atau streaming ikut memenuhi jaringan."),
            ("Restart router", "Cabut listrik router 30 detik jika sudah lama menyala."),
            ("Update driver jaringan", "Ambil driver terbaru dari situs pabrikan laptop/motherboard."),
            ("Setelan Valorant", "Settings > General > Network Buffering: Moderate. Aktifkan stat Packet Loss di Settings > Video > Stats."),
            ("Loss setelah router?", "Itu masalah ISP. Hubungi ISP dengan bukti dari tab Tes Koneksi."),
        ];
        for (i, (t, d)) in tips.iter().enumerate() {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}", i + 1)).size(18.0).strong().color(ACCENT));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(*t).strong().color(TEXT));
                        ui.label(RichText::new(*d).size(12.5).color(MUTED));
                    });
                });
            });
        }
        ui.label(
            RichText::new("Catatan jujur: tidak ada aplikasi yang bisa memperbaiki sinyal WiFi buruk atau gangguan ISP. NetRust membantu memprioritaskan game dan menemukan sumber masalahnya.")
                .size(12.0)
                .color(MUTED),
        );
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_messages(ctx);
        if self.last_proc_check.elapsed() >= Duration::from_secs(3) {
            self.valorant = procs::is_running(system::VALORANT_EXE);
            self.last_proc_check = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_secs(3));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(16)))
            .show(ctx, |ui| {
                self.header(ui);
                ui.add_space(6.0);
                self.status_row(ui);
                ui.add_space(4.0);
                self.tabs(ui);
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                    Tab::Boost => self.tab_boost(ui, ctx),
                    Tab::Test => self.tab_test(ui, ctx),
                    Tab::Monitor => self.tab_monitor(ui, ctx),
                    Tab::Tips => self.tab_tips(ui),
                });
            });
    }
}

// ---------- Komponen kecil ----------

fn apply_theme(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.override_text_color = Some(TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.weak_bg_fill = CARD_HI;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 54, 70);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0f32, Color32::from_rgb(70, 80, 98));
    v.widgets.active.weak_bg_fill = Color32::from_rgb(52, 62, 80);
    v.selection.bg_fill = ACCENT;
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 6.0);
        s.spacing.scroll.bar_width = 6.0;
    });
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    Frame::new().fill(CARD).corner_radius(CornerRadius::same(10)).inner_margin(Margin::same(12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn status_chip(ui: &mut Ui, title: &str, (value, color): (&str, Color32)) {
    card(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(title).size(11.0).color(MUTED));
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 4.5, color);
            ui.label(RichText::new(value).size(15.0).strong().color(color));
        });
    });
}

fn notice(ui: &mut Ui, color: Color32, title: &str, detail: &str) {
    Frame::new()
        .fill(color.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0f32, color.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().color(color));
            ui.label(RichText::new(detail).size(12.5).color(TEXT));
        });
}

fn feature(ui: &mut Ui, title: &str, detail: &str) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new("✔").color(GOOD).strong());
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(title).color(TEXT));
            ui.label(RichText::new(detail).size(12.0).color(MUTED));
        });
    });
}

/// Tombol besar selebar jendela dengan teks di tengah.
fn big(ui: &mut Ui, enabled: bool, btn: egui::Button<'_>, h: f32) -> bool {
    let w = ui.available_width();
    ui.add_enabled_ui(enabled, |ui| ui.add_sized([w, h], btn)).inner.clicked()
}

fn small_btn(label: &str, fill: Color32) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.to_string()).strong().color(Color32::WHITE)).fill(fill).corner_radius(8)
}

fn loss_color(pct: f64) -> Color32 {
    if pct == 0.0 {
        GOOD
    } else if pct < 2.0 {
        WARN
    } else {
        BAD
    }
}

fn stat_row(ui: &mut Ui, name: &str, s: &ping::Stats) {
    let loss = s.loss_pct();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).strong().color(TEXT));
            ui.label(
                RichText::new(format!("rata-rata {:.0} ms  ·  max {} ms  ·  jitter {:.1} ms", s.avg_ms, s.max_ms, s.jitter_ms))
                    .size(12.0)
                    .color(MUTED),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(format!("{loss:.0}%")).size(22.0).strong().color(loss_color(loss)));
        });
    });
}

fn sparkline(ui: &mut Ui, data: &VecDeque<Option<u32>>) {
    let w = ui.available_width();
    let h = 48.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, CornerRadius::same(6), BG);
    let max = data.iter().flatten().copied().max().unwrap_or(1).max(20) as f32;
    let step = w / (MONITOR_CAP - 1) as f32;
    let offset = MONITOR_CAP.saturating_sub(data.len());
    let mut pts = Vec::new();
    let flush = |pts: &mut Vec<egui::Pos2>| {
        if pts.len() > 1 {
            p.add(egui::Shape::line(std::mem::take(pts), Stroke::new(1.5f32, GOOD)));
        }
        pts.clear();
    };
    for (i, s) in data.iter().enumerate() {
        let x = rect.left() + (i + offset) as f32 * step;
        match s {
            Some(v) => pts.push(pos2(x, rect.bottom() - 5.0 - (*v as f32 / max) * (h - 10.0))),
            None => {
                flush(&mut pts);
                p.line_segment([pos2(x, rect.top() + 3.0), pos2(x, rect.bottom() - 3.0)], Stroke::new(2.0f32, BAD));
            }
        }
    }
    flush(&mut pts);
}

fn diagnose(results: &[(String, Option<ping::Stats>)], has_gw: bool) -> (Color32, &'static str, &'static str) {
    let router = if has_gw { results.first().and_then(|r| r.1.as_ref()) } else { None };
    let inet_loss = results
        .iter()
        .skip(has_gw as usize)
        .filter_map(|r| r.1.as_ref())
        .map(|s| s.loss_pct())
        .fold(0.0, f64::max);
    match router {
        Some(r) if r.loss_pct() >= 2.0 || r.avg_ms > 15.0 || r.jitter_ms > 10.0 => (
            BAD,
            "Masalah di jaringan lokal (PC → router)",
            "Biasanya karena WiFi: sinyal lemah, terhalang tembok, atau channel ramai. Solusi terbaik: kabel LAN. Jika WiFi, pakai 5 GHz dan dekatkan ke router.",
        ),
        _ if inet_loss >= 2.0 => (
            WARN,
            "Loss terjadi setelah router (ISP / internet)",
            "Cek perangkat lain yang download/streaming. Jika tetap loss saat semua diam, laporkan ke ISP dengan hasil tes ini.",
        ),
        _ => (
            GOOD,
            "Koneksi stabil",
            "Jika loss muncul saat bermain, jalankan tab Monitor sambil main untuk melihat di mana loss terjadi.",
        ),
    }
}

/// Ikon jendela: lingkaran merah dengan crosshair putih.
pub fn icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
            let d = (dx * dx + dy * dy).sqrt();
            let px = if d < 7.0 || (16.0..21.0).contains(&d) {
                [255, 255, 255, 255]
            } else if d < 31.0 {
                [255, 70, 85, 255]
            } else {
                [0, 0, 0, 0]
            };
            rgba[(y * n + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}
