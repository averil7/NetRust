//! Ping ICMP lewat Windows API (IcmpSendEcho) + deteksi gateway router.
//! Tidak bergantung pada bahasa output perintah `ping`.

use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetBestRoute, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, ICMP_ECHO_REPLY, MIB_IPFORWARDROW,
};

fn to_raw(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

/// Alamat router (next hop menuju internet).
pub fn default_gateway() -> Option<Ipv4Addr> {
    unsafe {
        let mut row: MIB_IPFORWARDROW = std::mem::zeroed();
        if GetBestRoute(to_raw(Ipv4Addr::new(8, 8, 8, 8)), 0, &mut row) != 0 {
            return None;
        }
        let gw = Ipv4Addr::from(row.dwForwardNextHop.to_ne_bytes());
        if gw.is_unspecified() {
            None
        } else {
            Some(gw)
        }
    }
}

/// Satu "sesi" ICMP yang bisa dipakai berulang kali.
pub struct Pinger {
    handle: *mut c_void,
    buf: Vec<u64>, // u64 supaya alignment ICMP_ECHO_REPLY aman
}

impl Pinger {
    pub fn new() -> Option<Self> {
        let handle = unsafe { IcmpCreateFile() } as *mut c_void;
        if handle.is_null() || handle == INVALID_HANDLE_VALUE as *mut c_void {
            return None;
        }
        let bytes = std::mem::size_of::<ICMP_ECHO_REPLY>() + 32 + 8 + 64;
        Some(Self { handle, buf: vec![0u64; bytes / 8 + 1] })
    }

    /// Kirim satu ping. `Some(rtt_ms)` jika ada balasan, `None` jika hilang (packet loss).
    pub fn ping(&mut self, addr: Ipv4Addr, timeout_ms: u32) -> Option<u32> {
        let payload = [0x61u8; 32];
        unsafe {
            let n = IcmpSendEcho(
                self.handle as _,
                to_raw(addr),
                payload.as_ptr() as *const c_void,
                payload.len() as u16,
                std::ptr::null(),
                self.buf.as_mut_ptr() as *mut c_void,
                (self.buf.len() * 8) as u32,
                timeout_ms,
            );
            if n == 0 {
                return None;
            }
            let rep = &*(self.buf.as_ptr() as *const ICMP_ECHO_REPLY);
            if rep.Status == 0 {
                Some(rep.RoundTripTime)
            } else {
                None
            }
        }
    }
}

impl Drop for Pinger {
    fn drop(&mut self) {
        unsafe {
            IcmpCloseHandle(self.handle as _);
        }
    }
}

#[derive(Clone, Debug)]
pub struct Stats {
    pub sent: u32,
    pub received: u32,
    pub avg_ms: f64,
    pub max_ms: u32,
    pub jitter_ms: f64,
}

impl Stats {
    pub fn from_samples(samples: &[Option<u32>]) -> Self {
        let ok: Vec<u32> = samples.iter().flatten().copied().collect();
        let sent = samples.len() as u32;
        let received = ok.len() as u32;
        let avg_ms = if ok.is_empty() { 0.0 } else { ok.iter().map(|&v| v as f64).sum::<f64>() / ok.len() as f64 };
        let max_ms = ok.iter().copied().max().unwrap_or(0);
        let jitter_ms = if ok.len() < 2 {
            0.0
        } else {
            ok.windows(2).map(|w| (w[1] as f64 - w[0] as f64).abs()).sum::<f64>() / (ok.len() - 1) as f64
        };
        Self { sent, received, avg_ms, max_ms, jitter_ms }
    }

    pub fn loss_pct(&self) -> f64 {
        if self.sent == 0 {
            0.0
        } else {
            (self.sent - self.received) as f64 * 100.0 / self.sent as f64
        }
    }
}

/// Ping berulang ke satu alamat.
pub fn series(addr: Ipv4Addr, count: u32, interval: Duration, timeout_ms: u32) -> Option<Stats> {
    let mut p = Pinger::new()?;
    let mut samples = Vec::with_capacity(count as usize);
    for i in 0..count {
        samples.push(p.ping(addr, timeout_ms));
        if i + 1 < count {
            thread::sleep(interval);
        }
    }
    Some(Stats::from_samples(&samples))
}
