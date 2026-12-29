//! Taking over from Explorer's taskbar and giving it back.
use crate::util::*;
use std::sync::atomic::{AtomicIsize, Ordering::*};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub static REAL_TRAY: AtomicIsize = AtomicIsize::new(0);

fn each(class: PCWSTR, mut f: impl FnMut(HWND)) {
    unsafe {
        let me = GetCurrentProcessId();
        let mut h = None;
        while let Ok(n) = FindWindowExW(None, h, class, None) {
            if n.is_invalid() { break; }
            if pid_of(n) != me { f(n); }
            h = Some(n);
        }
    }
}
/// Explorer's own taskbar window, never ours.
pub fn real_tray() -> Option<HWND> {
    let c = hwnd(REAL_TRAY.load(Relaxed));
    if unsafe { IsWindow(Some(c)).as_bool() } { return Some(c); }
    let mut r = None;
    each(w!("Shell_TrayWnd"), |h| { if process_info(pid_of(h)).0.to_lowercase().ends_with("\\explorer.exe") { r = Some(h); } });
    if let Some(h) = r { REAL_TRAY.store(id(h), Relaxed); }
    r
}
pub fn hide_explorer() {
    unsafe {
        if let Some(h) = real_tray() { if IsWindowVisible(h).as_bool() { let _ = ShowWindowAsync(h, SW_HIDE); } }
        each(w!("Shell_SecondaryTrayWnd"), |h| if IsWindowVisible(h).as_bool() { let _ = ShowWindowAsync(h, SW_HIDE); });
    }
}
fn abd(h: HWND) -> APPBARDATA { APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() } }
pub fn explorer_state() -> u32 { unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd(HWND::default())) as u32 } }
pub fn set_explorer_state(s: u32) {
    let mut d = abd(real_tray().unwrap_or_default());
    d.lParam = LPARAM(s as isize);
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d); }
}
/// Put Explorer's taskbar back exactly as it was. Safe to call at any time.
pub fn restore_explorer() {
    let mut c = crate::config::Config::load();
    set_explorer_state(c.explorer_state.unwrap_or(ABS_ALWAYSONTOP));
    unsafe {
        if let Some(h) = real_tray() { let _ = ShowWindowAsync(h, SW_SHOWNA); }
        each(w!("Shell_SecondaryTrayWnd"), |h| { let _ = ShowWindowAsync(h, SW_SHOWNA); });
    }
    if c.explorer_state.take().is_some() { c.save(); }
}

pub fn appbar_new(h: HWND, msg: u32) { let mut d = abd(h); d.uCallbackMessage = msg; unsafe { SHAppBarMessage(ABM_NEW, &mut d); } }
pub fn appbar_remove(h: HWND) { unsafe { SHAppBarMessage(ABM_REMOVE, &mut abd(h)); } }
pub fn appbar_pos(h: HWND, edge: u32, rc: RECT) {
    let mut d = abd(h);
    d.uEdge = edge;
    d.rc = rc;
    unsafe { SHAppBarMessage(ABM_SETPOS, &mut d); }
}

/// A second copy of this program that restores Explorer if we ever die without cleaning up.
pub fn spawn_watchdog() {
    use std::os::windows::process::CommandExt;
    if let Ok(e) = std::env::current_exe() {
        let _ = std::process::Command::new(e).args(["--watchdog", &std::process::id().to_string()]).creation_flags(0x0800_0000).spawn();
    }
}
pub fn watchdog(pid: u32) {
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) { WaitForSingleObject(h, INFINITE); }
        if crate::config::Config::load().explorer_state.is_some() { restore_explorer(); }
    }
}

#[repr(C)]
struct Accent { state: u32, flags: u32, color: u32, anim: u32 }
#[repr(C)]
struct Wca { attr: u32, data: *mut core::ffi::c_void, size: usize }
/// Aero style blur behind a layered window.
pub fn set_blur(h: HWND, on: bool) {
    unsafe {
        type F = unsafe extern "system" fn(HWND, *mut Wca) -> BOOL;
        let Ok(m) = GetModuleHandleW(w!("user32.dll")) else { return };
        if let Some(f) = GetProcAddress(m, s!("SetWindowCompositionAttribute")) {
            let f: F = std::mem::transmute(f);
            let mut a = Accent { state: if on { 3 } else { 0 }, flags: 0, color: 0, anim: 0 };
            let mut d = Wca { attr: 19, data: &mut a as *mut _ as *mut _, size: size_of::<Accent>() };
            let _ = f(h, &mut d);
        }
        // Windows 11 would otherwise round the corners itself.
        let v = 1u32;
        let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWINDOWATTRIBUTE(33), &v as *const _ as *const _, 4);
    }
}

/// Aero Peek. `target` null with `desktop` shows the desktop; `on` false ends the peek.
pub fn peek(on: bool, target: HWND, above: HWND, desktop: bool) {
    unsafe {
        type F = unsafe extern "system" fn(BOOL, HWND, HWND, u32, *mut RECT) -> HRESULT;
        let Ok(m) = GetModuleHandleW(w!("dwmapi.dll")) else { return };
        if let Some(f) = GetProcAddress(m, PCSTR(113 as *const u8)) {
            let f: F = std::mem::transmute(f);
            let _ = f(on.into(), target, above, if desktop { 1 } else { 3 }, std::ptr::null_mut());
        }
    }
}

pub fn tray_command(c: usize) { if let Some(h) = real_tray() { unsafe { let _ = PostMessageW(Some(h), WM_COMMAND, WPARAM(c), LPARAM(0)); } } }
pub const CMD_CASCADE: usize = 403;
pub const CMD_SIDE: usize = 404;
pub const CMD_STACK: usize = 405;
pub const CMD_DESKTOP: usize = 407;

/// The shell's own Start launcher (undocumented; the layout Windows 10 has had since 1607). Slot 3 shows it.
struct Launcher(IUnknown);
impl Launcher {
    unsafe fn slot(&self, n: usize) -> (*const core::ffi::c_void, *mut core::ffi::c_void) { let p = self.0.as_raw(); (*(*(p as *const *const *const core::ffi::c_void)).add(n), p) }
    unsafe fn show(&self) -> HRESULT { let (f, p) = self.slot(3); std::mem::transmute::<_, unsafe extern "system" fn(*mut core::ffi::c_void, i32, i32) -> HRESULT>(f)(p, 11, 0) }
}
fn launcher() -> Result<Launcher> {
    use windows::Win32::System::Com::*;
    unsafe {
        let s: IServiceProvider = CoCreateInstance(&GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239), None, CLSCTX_LOCAL_SERVER)?;
        let (mut p, iid) = (std::ptr::null_mut(), GUID::from_u128(0xd8d60399_a0f1_f987_5551_321fd1b49864));
        (s.vtable().QueryService)(s.as_raw(), &GUID::from_u128(0x6f86e01c_c649_4d61_be23_f1322ddeca9d), &iid, &mut p).ok()?;
        if p.is_null() { return Err(E_NOINTERFACE.into()); }
        let l = IUnknown::from_raw(p);
        let _ = CoAllowSetForegroundWindow(&l, None);
        Ok(Launcher(l))
    }
}
/// Opens (or closes) the Start menu that came with Windows, whatever else listens to the Windows key.
pub fn native_start() {
    std::thread::spawn(|| unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let r = launcher().and_then(|l| l.show().ok());
        if r.is_err() { crate::keys::replay(); }
    });
}

/// Keeps one of our windows on screen while Aero Peek turns all others to glass.
pub fn no_peek(h: HWND) {
    use windows::Win32::Graphics::Dwm::*;
    let on = BOOL(1);
    unsafe { let _ = DwmSetWindowAttribute(h, DWMWA_EXCLUDED_FROM_PEEK, &on as *const _ as *const _, 4); }
}
/// The visible frame of a window, without its invisible resize border.
pub fn frame(h: HWND) -> Option<RECT> {
    use windows::Win32::Graphics::Dwm::*;
    let mut r = RECT::default();
    unsafe { DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32).ok()?; }
    Some(r)
}
