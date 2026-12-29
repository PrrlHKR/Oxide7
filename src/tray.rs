//! Notification area host. A window of class `Shell_TrayWnd` on its own thread receives every
//! Shell_NotifyIcon call, records it, and passes it on to Explorer so nothing is lost when we exit.
use crate::gfx::Icon;
use crate::shell::real_tray;
use crate::util::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering::*};
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct TrayIcon {
    pub hwnd: isize, pub uid: u32, pub guid: u128, pub cb: u32, pub version: u32,
    pub tip: String, pub hidden: bool, pub icon: Option<Arc<Icon>>, pub key: String,
    /// Screen rectangle, filled in by the bar for Shell_NotifyIconGetRect.
    pub rect: RECT,
}

pub static ICONS: Mutex<Vec<TrayIcon>> = Mutex::new(vec![]);
/// ITaskbarList3 progress: window -> (state, 0..=1)
pub static PROGRESS: Mutex<Option<HashMap<isize, (u32, f32)>>> = Mutex::new(None);
pub static OVERLAY: Mutex<Option<HashMap<isize, Arc<Icon>>>> = Mutex::new(None);
static NOTIFY: AtomicIsize = AtomicIsize::new(0);
pub static TRAY: AtomicIsize = AtomicIsize::new(0);
pub const WM_TRAY_CHANGED: u32 = WM_APP + 1;

fn changed() { unsafe { let _ = PostMessageW(Some(hwnd(NOTIFY.load(Relaxed))), WM_TRAY_CHANGED, WPARAM(0), LPARAM(0)); } }

fn rd32(b: &[u8], o: usize) -> u32 { b.get(o..o + 4).map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap())) }
fn rdw(b: &[u8], o: usize, n: usize) -> String {
    from_w(&b.get(o..(o + n * 2).min(b.len())).unwrap_or(&[]).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
}

// SHELLTRAYDATA: signature, message, then a NOTIFYICONDATAW whose handles are always 32 bits wide.
pub const D: usize = 8;
fn notify_icon(b: &[u8]) -> Option<bool> {
    if rd32(b, 0) != 0x3475_3423 { return None; }
    let msg = rd32(b, 4);
    let (h, uid, flags) = (rd32(b, D + 4) as i32 as isize, rd32(b, D + 8), rd32(b, D + 12));
    let guid = if flags & 0x20 != 0 { b.get(D + 936..D + 952).map_or(0, |g| u128::from_le_bytes(g.try_into().unwrap())) } else { 0 };
    let mut v = ICONS.lock().unwrap();
    let pos = v.iter().position(|i| if guid != 0 && i.guid != 0 { i.guid == guid } else { i.hwnd == h && i.uid == uid });
    match msg {
        0 | 1 => {
            let i = match pos {
                Some(i) => i,
                None => {
                    // A modify for something we never saw is still worth showing if it carries an image.
                    if msg == 1 && flags & 2 == 0 { return Some(false); }
                    if unsafe { !IsWindow(Some(hwnd(h))).as_bool() } { return Some(false); }
                    let exe = process_info(pid_of(hwnd(h))).0;
                    let exe = exe.rsplit('\\').next().unwrap_or("").to_lowercase();
                    let key = if guid != 0 { format!("{exe}:{guid:032x}") } else { format!("{exe}:{uid}") };
                    v.push(TrayIcon { hwnd: h, uid, guid, cb: 0, version: 0, tip: String::new(), hidden: false, icon: None, key, rect: RECT::default() });
                    v.len() - 1
                }
            };
            let t = &mut v[i];
            t.hwnd = h;
            t.uid = uid;
            if flags & 1 != 0 { t.cb = rd32(b, D + 16); }
            if flags & 2 != 0 { t.icon = Icon::from_hicon(HICON(rd32(b, D + 20) as i32 as isize as *mut _)).map(Arc::new); }
            if flags & 4 != 0 { t.tip = rdw(b, D + 24, 128); }
            if flags & 8 != 0 { if rd32(b, D + 284) & 1 != 0 { t.hidden = rd32(b, D + 280) & 1 != 0; } }
        }
        2 => { v.remove(pos?); }
        4 => { let ver = rd32(b, D + 800); v[pos?].version = if ver > 4 { 0 } else { ver }; }
        _ => return Some(true),
    }
    drop(v);
    changed();
    Some(true)
}

fn icon_rect(b: &[u8]) -> Option<isize> {
    let msg = rd32(b, 4);
    let (h, uid) = (rd32(b, 16) as i32 as isize, rd32(b, 20));
    let guid = b.get(24..40).map_or(0, |g| u128::from_le_bytes(g.try_into().unwrap()));
    let v = ICONS.lock().unwrap();
    let i = v.iter().find(|i| (guid != 0 && i.guid == guid) || (i.hwnd == h && i.uid == uid))?;
    let r = i.rect;
    let (x, y) = match msg { 1 => (r.left, r.top), 2 => (r.right, r.bottom), _ => return None };
    Some(((x as u16 as u32) | ((y as u16 as u32) << 16)) as i32 as isize)
}

/// Where the primary bar is: rectangle, edge, auto-hide, window.
static BAR: Mutex<(RECT, u32, bool, isize)> = Mutex::new((RECT { left: 0, top: 0, right: 0, bottom: 0 }, 3, false, 0));

/// SHAppBarMessage calls arrive as APPBARDATA (40 bytes, 32 bit window), the message, a shared memory block for the
/// answer and the id of the caller. The block only opens in the process that owns the tray window, so Explorer gets one of its own.
unsafe fn appbar(b: &[u8], wp: WPARAM) -> isize {
    use windows::Win32::UI::Shell::{SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared};
    const N: usize = 40;
    if b.len() < 60 { return 0; }
    let msg = rd32(b, 40);
    let (rect, edge, autohide, bar) = *BAR.lock().unwrap();
    match msg {
        4 => return autohide as isize,
        7 | 11 if !autohide => return 0,
        7 | 11 if rd32(b, 12) == edge => return bar,
        _ => {}
    }
    let Some(t) = real_tray() else { return 0 };
    let send = |b: &[u8]| {
        let c = COPYDATASTRUCT { dwData: 0, cbData: b.len() as u32, lpData: b.as_ptr() as *mut _ };
        let mut r = 0usize;
        SendMessageTimeoutW(t, WM_COPYDATA, wp, LPARAM(&c as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut r));
        r as isize
    };
    let theirs = HANDLE(u64::from_le_bytes(b[48..56].try_into().unwrap()) as usize as *mut _);
    if theirs.is_invalid() { return send(b); }
    let me = std::process::id();
    let p = SHLockShared(theirs, me) as *mut u8;
    if p.is_null() { return send(b); }
    let data = std::slice::from_raw_parts_mut(p, N);
    let pid = pid_of(t);
    let copy = SHAllocShared(Some(p as *const _), N as u32, pid);
    let mut r = 0;
    if !copy.is_invalid() {
        let mut own = b.to_vec();
        own[48..56].copy_from_slice(&(copy.0 as usize as u64).to_le_bytes());
        r = send(&own);
        let q = SHLockShared(copy, pid) as *const u8;
        if !q.is_null() { data.copy_from_slice(std::slice::from_raw_parts(q, N)); let _ = SHUnlockShared(q as *const _); }
        let _ = SHFreeShared(copy, pid);
    }
    if msg == 5 {
        // "Where is the taskbar?" is about ours.
        data[12..16].copy_from_slice(&edge.to_le_bytes());
        for (i, v) in [rect.left, rect.top, rect.right, rect.bottom].into_iter().enumerate() { data[16 + i * 4..20 + i * 4].copy_from_slice(&v.to_le_bytes()); }
        r = 1;
    }
    let _ = SHUnlockShared(p as *const _);
    r
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COPYDATA => {
            let c = &*(lp.0 as *const COPYDATASTRUCT);
            let b = if c.lpData.is_null() { &[][..] } else { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) };
            let mine = match c.dwData { 1 => notify_icon(b), _ => None };
            if c.dwData == 0 { return LRESULT(appbar(b, wp)); }
            if c.dwData == 3 { if let Some(r) = icon_rect(b) { return LRESULT(r); } }
            let mut r = 0usize;
            if let Some(t) = real_tray() { SendMessageTimeoutW(t, m, wp, lp, SMTO_ABORTIFHUNG, 3000, Some(&mut r)); }
            LRESULT(if mine == Some(true) { 1 } else { r as isize })
        }
        WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
        _ if m == WM_COMMAND || m == WM_SYSCOMMAND || (m >= WM_USER && m < 0x8000) => {
            if let Some(t) = real_tray() { let _ = PostMessageW(Some(t), m, wp, lp); }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

/// Receives ITaskbarList3 calls (progress, overlay icons), then hands them to Explorer.
unsafe extern "system" fn band_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m >= WM_USER && m < 0x8000 {
        let win = wp.0 as isize;
        match m - WM_USER {
            64 => {
                PROGRESS.lock().unwrap().get_or_insert_default().entry(win).and_modify(|e| { e.1 = lp.0 as f32 / 65534.0; if e.0 < 2 { e.0 = 2 } }).or_insert((2, lp.0 as f32 / 65534.0));
                changed();
            }
            65 => {
                let mut g = PROGRESS.lock().unwrap();
                let g = g.get_or_insert_default();
                if lp.0 == 0 { g.remove(&win); } else { g.entry(win).or_insert((0, 0.0)).0 = lp.0 as u32; }
                changed();
            }
            79 => {
                let mut g = OVERLAY.lock().unwrap();
                let g = g.get_or_insert_default();
                match (lp.0 != 0).then(|| Icon::from_hicon(HICON(lp.0 as *mut _))).flatten() { Some(i) => { g.insert(win, Arc::new(i)); } None => { g.remove(&win); } }
                changed();
            }
            _ => {}
        }
        if let Some(t) = real_tray() {
            let b = GetPropW(t, w!("TaskbandHWND"));
            if !b.is_invalid() { let _ = PostMessageW(Some(HWND(b.0)), m, wp, lp); }
        }
        return LRESULT(1);
    }
    DefWindowProcW(h, m, wp, lp)
}

pub fn start(notify: HWND) {
    NOTIFY.store(id(notify), Relaxed);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let inst = GetModuleHandleW(None).unwrap().into();
        for (n, f) in [(w!("Shell_TrayWnd"), proc as unsafe extern "system" fn(_, _, _, _) -> _), (w!("TrayNotifyWnd"), proc), (w!("MSTaskListWClass"), band_proc)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), hInstance: inst, lpszClassName: n, ..Default::default() });
        }
        let t = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(inst), None).unwrap();
        let _ = CreateWindowExW(Default::default(), w!("TrayNotifyWnd"), None, WS_CHILD, 0, 0, 0, 0, Some(t), None, Some(inst), None);
        let band = CreateWindowExW(Default::default(), w!("MSTaskListWClass"), None, WS_CHILD, 0, 0, 0, 0, Some(t), None, Some(inst), None).unwrap();
        let _ = SetPropW(t, w!("TaskbandHWND"), Some(HANDLE(band.0)));
        // Programs running at a lower integrity level must still reach us.
        for (win, m) in [(t, WM_COPYDATA), (t, WM_USER + 372), (band, WM_USER + 50), (band, WM_USER + 64), (band, WM_USER + 65), (band, WM_USER + 79)] {
            let _ = ChangeWindowMessageFilterEx(win, m, MSGFLT_ALLOW, None);
        }
        TRAY.store(id(t), Relaxed);
        raise();
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
    });
    let _ = rx.recv();
}
/// FindWindow returns the topmost match, so ours has to stay above Explorer's.
pub fn raise() {
    unsafe {
        let t = hwnd(TRAY.load(Relaxed));
        if FindWindowW(w!("Shell_TrayWnd"), None).ok() != Some(t) {
            let _ = SetWindowPos(t, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
    }
}
/// Window of the primary bar.
pub fn bar() -> isize { BAR.lock().unwrap().3 }
pub fn place(r: RECT, edge: u32, autohide: bool, bar: HWND) {
    *BAR.lock().unwrap() = (r, edge, autohide, id(bar));
    unsafe { let _ = SetWindowPos(hwnd(TRAY.load(Relaxed)), Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); }
}
pub fn stop() { unsafe { let _ = SendMessageTimeoutW(hwnd(TRAY.load(Relaxed)), WM_CLOSE, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None); } }

/// Ask every program to register its tray icon again.
pub fn announce() {
    unsafe {
        let m = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = SendNotifyMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
    }
}
/// Drop icons whose owner has gone. Returns whether any were removed.
pub fn prune() -> bool {
    let mut v = ICONS.lock().unwrap();
    let n = v.len();
    v.retain(|i| unsafe { IsWindow(Some(hwnd(i.hwnd))).as_bool() });
    n != v.len()
}

/// Volume, network, power and Action Center: the bar draws its own Windows 7 versions of these.
pub fn is_system(i: &TrayIcon) -> bool {
    let g = i.guid.to_le_bytes();
    let d1 = u32::from_le_bytes(g[..4].try_into().unwrap());
    (0x7820AE73..=0x7820AE78).contains(&d1)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn { Left, Right, Middle }
pub fn mouse(i: &TrayIcon, b: Option<Btn>, down: bool, dbl: bool, at: POINT) {
    unsafe {
        let h = hwnd(i.hwnd);
        let post = |m: u32| {
            let (wp, lp) = if i.version >= 4 {
                (((at.x as u16 as usize) | ((at.y as u16 as usize) << 16)), ((m & 0xFFFF) | ((i.uid & 0xFFFF) << 16)) as isize)
            } else { (i.uid as usize, m as isize) };
            let _ = SendNotifyMessageW(h, i.cb, WPARAM(wp), LPARAM(lp));
        };
        let Some(b) = b else { return post(WM_MOUSEMOVE) };
        let _ = AllowSetForegroundWindow(pid_of(h));
        match (b, down) {
            (Btn::Left, true) => post(if dbl { WM_LBUTTONDBLCLK } else { WM_LBUTTONDOWN }),
            (Btn::Left, false) => { post(WM_LBUTTONUP); if i.version >= 3 && !dbl { post(WM_USER); } }
            (Btn::Right, true) => post(WM_RBUTTONDOWN),
            (Btn::Right, false) => { post(WM_RBUTTONUP); if i.version >= 3 { post(WM_CONTEXTMENU); } }
            (Btn::Middle, d) => post(if d { WM_MBUTTONDOWN } else { WM_MBUTTONUP }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::NOTIFYICONDATAW;
    #[test]
    fn offsets_match_the_32_bit_layout() {
        // hWnd and hIcon shrink from 8 to 4 bytes (plus padding) against the native 64 bit struct.
        assert_eq!(std::mem::offset_of!(NOTIFYICONDATAW, szTip) - 16, 24);
        assert_eq!(std::mem::offset_of!(NOTIFYICONDATAW, dwState) - 16, 280);
        assert_eq!(std::mem::offset_of!(NOTIFYICONDATAW, Anonymous) - 16, 800);
        assert_eq!(std::mem::offset_of!(NOTIFYICONDATAW, guidItem) - 16, 936 - 4 + 4);
    }
}
