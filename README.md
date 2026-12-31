<div align="center">

<img src="docs/screenshot-boost.png" width="300" alt="NetRust"/>

# NetRust

**Fokus koneksi untuk Valorant: kurangi lag & temukan sumber packet loss.**

Ringan, satu klik, ditulis dengan Rust 🦀

[![Download](https://img.shields.io/badge/Download-NetRust--Setup.exe-ff4655?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/averil7/NetRust/releases/latest/download/NetRust-Setup.exe)

![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D6?style=flat-square&logo=windows)
![Rust](https://img.shields.io/badge/Rust-egui-B7410E?style=flat-square&logo=rust)
![Size](https://img.shields.io/badge/ukuran-~3%20MB-34d399?style=flat-square)
![License](https://img.shields.io/badge/license-MIT-blue?style=flat-square)

</div>

---

## ✨ Fitur

| | Fitur | Keterangan |
|---|---|---|
| 🎯 | **Mode Valorant** | Satu tombol untuk memberi prioritas tertinggi ke trafik Valorant |
| 📉 | **Batasi aplikasi latar** | Upload Steam, OneDrive, torrent, IDM, dll dibatasi agar jalur internet tidak penuh |
| 🧹 | **Tutup pemakan bandwidth** | Mendeteksi aplikasi yang sedang download dan menawarkan untuk menutupnya |
| 🩺 | **Tes Packet Loss** | 100 ping ke router & internet, lalu diagnosa otomatis: masalah WiFi/LAN atau ISP? |
| 📈 | **Monitor Live** | Grafik ping real-time saat bermain; lihat persis kapan dan di mana loss terjadi |
| 🛡️ | **Aman untuk Vanguard** | Tidak menyentuh file, memori, atau proses Valorant/Vanguard sama sekali |
| ↩️ | **Bisa dikembalikan** | Satu klik untuk mengembalikan semua pengaturan ke normal |

## 📸 Tampilan

<div align="center">
<img src="docs/screenshot-boost.png" width="260" alt="Boost"/>
<img src="docs/screenshot-test.png" width="260" alt="Tes Koneksi"/>
<img src="docs/screenshot-monitor.png" width="260" alt="Monitor"/>
</div>

## 🚀 Cara Pakai

1. **Download** [`NetRust-Setup.exe`](https://github.com/averil7/NetRust/releases/latest/download/NetRust-Setup.exe)
2. **Klik dua kali**, pilih **Yes** pada dialog Windows, lalu **Yes** untuk memasang
3. Buka **NetRust** dari Desktop, klik **AKTIFKAN MODE VALORANT**
4. Main Valorant seperti biasa 🎮

> 💡 **Pertama kali dipakai**, restart PC sekali agar prioritas berlaku penuh.
> Jika Valorant sudah terbuka saat Mode Valorant diaktifkan, restart Valorant-nya.

<details>
<summary><b>Tidak mau install? Pakai versi portable</b></summary>

Download `NetRust.exe` dari halaman [Releases](https://github.com/averil7/NetRust/releases/latest), lalu langsung jalankan. Tidak perlu instalasi.
</details>

<details>
<summary><b>Windows SmartScreen memblokir?</b></summary>

Aplikasi baru yang belum punya sertifikat tanda tangan digital akan memunculkan peringatan *"Windows protected your PC"*. Klik **More info → Run anyway**. Kode sumbernya terbuka di repo ini.
</details>

## 🔍 Cara Kerja

```
            ┌───────────────── PC kamu ─────────────────┐
Valorant ──►│ DSCP 46 (prioritas tertinggi / WMM Voice) │ ──► Router ──► Server Riot
Steam    ──►│ upload dibatasi 1 Mbps                    │
OneDrive ──►│ upload dibatasi 1 Mbps                    │
            └───────────────────────────────────────────┘
```

- **Prioritas DSCP 46 (Expedited Forwarding)**: memakai kebijakan QoS bawaan Windows. Paket Valorant
  diberi tanda prioritas tertinggi. Di WiFi, paket ini masuk antrian **Voice (WMM)** sehingga dikirim
  lebih dulu; router yang mendukung QoS juga akan mendahulukannya.
- **Batas upload**: upload yang penuh (sync cloud, torrent seeding) adalah salah satu penyebab utama
  lag & packet loss. Daftar aplikasi & batasnya bisa diubah lewat tombol **Edit daftar aplikasi**.
- **Diagnosa**: membandingkan loss ke router vs ke internet:
  - Loss di **router** → masalah jaringan lokal (biasanya WiFi) → pakai kabel LAN / WiFi 5 GHz
  - Loss hanya di **internet** → masalah ISP → hubungi ISP dengan bukti dari NetRust

<details>
<summary><b>Detail teknis perubahan sistem</b></summary>

| Perubahan | Dikembalikan oleh |
|---|---|
| Kebijakan QoS `NetRust_*` (`New-NetQosPolicy`) | Tombol *Matikan Mode Valorant* / uninstall |
| Registry `HKLM\...\Tcpip\QoS\Do not use NLA = 1` (agar DSCP berlaku di PC non-domain) | Nilai asli dicadangkan di `%ProgramData%\NetRust\backup.txt` dan dipulihkan |

Konfigurasi: `netrust_config.txt` di folder instalasi (`limit_mbps=` dan daftar `app=`).
</details>

## ⚠️ Batasan (jujur saja)

Tidak ada aplikasi yang bisa memperbaiki **sinyal WiFi yang buruk** atau **gangguan dari ISP**.
NetRust membantu memprioritaskan game di PC-mu dan **menunjukkan sumber masalahnya**, supaya kamu tahu
harus memperbaiki apa. Windows juga hanya bisa membatasi *upload*; untuk *download*, NetRust menawarkan
menutup aplikasinya.

## 🛠️ Build dari Source

Butuh [Rust](https://rustup.rs) (toolchain MSVC atau GNU).

```powershell
git clone https://github.com/averil7/NetRust
cd NetRust
powershell -ExecutionPolicy Bypass -File build.ps1
```

Hasil ada di folder `dist\`: `NetRust.exe` (portable) dan `NetRust-Setup.exe` (installer).

```
src/
├── main.rs     # entry point & elevasi Administrator
├── app.rs      # tampilan GUI (egui)
├── system.rs   # kebijakan QoS & registry (aktif/nonaktif)
├── ping.rs     # ping ICMP via Windows API, statistik loss/jitter
├── procs.rs    # deteksi & menutup aplikasi pemakan bandwidth
└── config.rs   # netrust_config.txt
installer/      # NetRust-Setup.exe (memasang, shortcut, uninstaller)
```

## 📄 Lisensi

[MIT](LICENSE). Bebas dipakai dan dimodifikasi.

<div align="center"><sub>NetRust bukan produk resmi dan tidak berafiliasi dengan Riot Games. VALORANT adalah merek dagang Riot Games, Inc.</sub></div>
