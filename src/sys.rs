//! Volume, network and battery state, polled away from the UI thread.
use crate::theme::SysState;
use crate::util::hwnd;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_SYS: u32 = WM_APP + 2;
pub static STATE: Mutex<Option<SysState>> = Mutex::new(None);
/// Requested volume (0..=1000), or MAX when nothing is pending.
static WANT: AtomicU32 = AtomicU32::new(u32::MAX);
static MUTE: AtomicU32 = AtomicU32::new(u32::MAX);
pub fn set_volume(v: f32) { WANT.store((v.clamp(0.0, 1.0) * 1000.0) as u32, Relaxed); }
pub fn set_mute(m: bool) { MUTE.store(m as u32, Relaxed); }

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?.Activate(CLSCTX_ALL, None).ok()
    }
}
/// (kind, signal): kind 0 none, 1 wired, 2 wireless
fn network() -> (u8, u8) {
    unsafe {
        let mut n = 64 * 1024u32;
        let mut buf = vec![0u64; n as usize / 8];
        let p = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        if GetAdaptersAddresses(AF_UNSPEC.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, Some(p), &mut n) != 0 { return (0, 0); }
        let (mut kind, mut a) = (0, p as *const IP_ADAPTER_ADDRESSES_LH);
        while !a.is_null() {
            let x = &*a;
            if x.OperStatus.0 == 1 && !x.FirstGatewayAddress.is_null() {
                match x.IfType { 71 => if kind == 0 { kind = 2 }, 24 => {}, _ => kind = 1 }
            }
            a = x.Next;
        }
        (kind, if kind == 2 { signal() } else { 0 })
    }
}
fn signal() -> u8 {
    unsafe {
        let (mut v, mut h) = (0, HANDLE::default());
        if WlanOpenHandle(2, None, &mut v, &mut h) != 0 { return 100; }
        let mut r = 100;
        let mut l = std::ptr::null_mut();
        if WlanEnumInterfaces(h, None, &mut l) == 0 {
            let list = &*l;
            for i in std::slice::from_raw_parts(list.InterfaceInfo.as_ptr(), list.dwNumberOfItems as usize) {
                let (mut n, mut d) = (0, std::ptr::null_mut());
                if WlanQueryInterface(h, &i.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut n, &mut d, None) == 0 {
                    r = (*(d as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes.wlanSignalQuality as u8;
                    WlanFreeMemory(d);
                }
            }
            WlanFreeMemory(l as *const _);
        }
        WlanCloseHandle(h, None);
        r
    }
}

pub fn start(ctl: isize) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut ep = endpoint();
        let mut st = SysState::default();
        for n in 0u64.. {
            if n % 40 == 0 { ep = endpoint(); (st.net, st.signal) = network(); }
            if n % 10 == 0 {
                let mut p = SYSTEM_POWER_STATUS::default();
                let ok = GetSystemPowerStatus(&mut p).is_ok();
                st.battery = (ok && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent);
                st.charging = p.ACLineStatus == 1;
            }
            st.audio = false;
            if let Some(e) = &ep {
                let (w, m) = (WANT.swap(u32::MAX, Relaxed), MUTE.swap(u32::MAX, Relaxed));
                if w != u32::MAX { let _ = e.SetMasterVolumeLevelScalar(w as f32 / 1000.0, std::ptr::null()); }
                if m != u32::MAX { let _ = e.SetMute(m != 0, std::ptr::null()); }
                if let Ok(v) = e.GetMasterVolumeLevelScalar() { st.audio = true; st.volume = v; }
                st.muted = e.GetMute().is_ok_and(|b| b.as_bool());
            }
            let changed = { let mut g = STATE.lock().unwrap(); let c = *g != Some(st); *g = Some(st); c };
            if changed { let _ = PostMessageW(Some(hwnd(ctl)), WM_SYS, WPARAM(0), LPARAM(0)); }
            std::thread::sleep(std::time::Duration::from_millis(50 + 50 * (WANT.load(Relaxed) == u32::MAX) as u64));
        }
    });
}
