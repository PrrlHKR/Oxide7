//! Flip 3D: every open window as a live sheet in a stack that leans back into the screen.
//!
//! The sheets are thumbnails the compositor keeps up to date (the ones Alt+Tab uses), placed with DirectComposition,
//! so nothing is copied. It runs on a thread of its own from the first Win+Tab until a window is chosen.
use crate::util::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix4x4;

pub static ENABLED: AtomicBool = AtomicBool::new(true);
/// Stays open when the Windows key is let go (Ctrl+Win+Tab).
pub static STICKY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
const STEP: u32 = WM_APP + 50;
const DONE: u32 = WM_APP + 51;
const CANCEL: u32 = WM_APP + 52;

pub fn active() -> bool { ACTIVE.load(Relaxed) }
fn post(m: u32, v: isize) { let t = THREAD.load(Relaxed); if t != 0 { unsafe { let _ = PostThreadMessageW(t, m, WPARAM(0), LPARAM(v)); } } }
/// Opens the stack, or moves it on by one.
pub fn step(by: isize, sticky: bool) {
    if active() { return post(STEP, by); }
    ACTIVE.store(true, Relaxed);
    STICKY.store(sticky, Relaxed);
    std::thread::spawn(move || {
        let r = unsafe { run(by) };
        THREAD.store(0, Relaxed);
        ACTIVE.store(false, Relaxed);
        // Without the compositor's help the Task View of Windows is still better than nothing.
        if r.is_err() { crate::util::launch("explorer.exe", "shell:::{3080F90E-D7AD-11D9-BD98-0000947B0257}", ""); }
    });
}
pub fn finish() { post(DONE, 0); }
pub fn cancel() { post(CANCEL, 0); }

struct Sheet { h: isize, v: IDCompositionVisual, fx: IDCompositionEffectGroup, mx: IDCompositionMatrixTransform3D, thumb: isize, size: (f32, f32), center: (f32, f32) }
type Shared = unsafe extern "system" fn(HWND, HWND, u32, *mut DWM_THUMBNAIL_PROPERTIES, *mut core::ffi::c_void, *mut *mut core::ffi::c_void, *mut isize) -> HRESULT;

pub type M = [[f32; 4]; 4];
fn mul(a: &M, b: &M) -> M { let mut o = [[0.0; 4]; 4]; for i in 0..4 { for j in 0..4 { o[i][j] = (0..4).map(|k| a[i][k] * b[k][j]).sum(); } } o }
fn shift(x: f32, y: f32, z: f32) -> M { [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [x, y, z, 1.0]] }

/// Where a sheet goes. `t` runs from 0 (its place on the desktop) to 1 (in the stack), `depth` counts sheets back from the front.
pub fn place(size: (f32, f32), center: (f32, f32), scr: (f32, f32), t: f32, depth: f32) -> M {
    let (w, h) = scr;
    let k = 1.0 + ((0.47 * w / size.0).min(0.56 * h / size.1).min(0.62) - 1.0) * t;
    let (yaw, tilt, d) = (0.62 * t, 0.21 * t, 1.75 * w);
    let mix = |a: f32, b: f32| a + (b - a) * t;
    // Around its own middle, back along its own normal, turned, tilted towards the viewer, then set on the screen.
    let own = mul(&shift(-size.0 / 2.0, -size.1 / 2.0, 0.0), &[[k, 0.0, 0.0, 0.0], [0.0, k, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, -depth * w * t, 1.0]]);
    let (s, c) = yaw.sin_cos();
    let turn = [[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let (s, c) = tilt.sin_cos();
    let lean = [[1.0, 0.0, 0.0, 0.0], [0.0, c, -s, 0.0], [0.0, s, c, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let at = shift(mix(center.0 - w / 2.0, 0.15 * w), mix(center.1 - h / 2.0, 0.06 * h), 0.0);
    let eye = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, -1.0 / d], [0.0, 0.0, 0.0, 1.0]];
    mul(&mul(&mul(&mul(&mul(&own, &turn), &lean), &at), &eye), &shift(w / 2.0, h / 2.0, 0.0))
}
pub fn project(m: &M, x: f32, y: f32) -> (f32, f32) {
    let v: Vec<f32> = (0..4).map(|j| x * m[0][j] + y * m[1][j] + m[3][j]).collect();
    (v[0] / v[3], v[1] / v[3])
}
fn inside(m: &M, size: (f32, f32), p: (f32, f32)) -> bool {
    let q = [project(m, 0.0, 0.0), project(m, size.0, 0.0), project(m, size.0, size.1), project(m, 0.0, size.1)];
    (0..4).all(|i| { let (a, b) = (q[i], q[(i + 1) % 4]); (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0) >= 0.0 })
}
/// Place in the stack and opacity of sheet `i` when the stack has been turned to `pos`.
/// The one that leaves the front flies towards the viewer, then comes back at the far end.
pub fn slot(i: usize, n: usize, pos: f32) -> (f32, f32) {
    let r = (i as f32 - pos).rem_euclid(n as f32);
    let f = r - (n as f32 - 1.0);
    if n < 2 || f <= 0.0001 || f > 0.9999 { return (if f > 0.9999 && n > 1 { 0.0 } else { r }, 1.0); }
    if f > 0.4 { (f - 1.0, (f - 0.4) / 0.6) } else { (n as f32 - 1.0, 1.0 - f / 0.4) }
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEWHEEL => { post(STEP, if (wp.0 >> 16) as i16 > 0 { -1 } else { 1 }); LRESULT(0) }
        WM_CLOSE => LRESULT(0),
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

unsafe fn run(by: isize) -> Result<()> {
    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    // Make the message queue before anyone posts to it.
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    THREAD.store(GetCurrentThreadId(), Relaxed);

    let Some(mon) = crate::app::monitors().into_iter().find(|m| m.2) else { return Err(E_FAIL.into()) };
    let r = mon.3;
    let scr = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let inst: HINSTANCE = GetModuleHandleW(None)?.into();
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: w!("Oxide7Flip"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(windows::Win32::Graphics::Gdi::GetStockObject(windows::Win32::Graphics::Gdi::BLACK_BRUSH).0), ..Default::default() });
    let make = |ex: WINDOW_EX_STYLE| CreateWindowExW(ex | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Oxide7Flip"), None, WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(inst), None);
    struct Own(HWND);
    impl Drop for Own { fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.0); } } }
    let night = Own(make(WS_EX_LAYERED)?);
    let stage = Own(make(WS_EX_NOREDIRECTIONBITMAP)?);
    SetLayeredWindowAttributes(night.0, COLORREF(0), 0, LWA_ALPHA)?;

    let mut d3d = None;
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None)?;
    let dxgi: IDXGIDevice = d3d.ok_or(E_FAIL)?.cast()?;
    let dc: IDCompositionDesktopDevice = DCompositionCreateDevice3(&dxgi)?;
    let target = dc.CreateTargetForHwnd(stage.0, true)?;
    let root = dc.CreateVisual()?;
    target.SetRoot(&root)?;
    let shared: Shared = std::mem::transmute(GetProcAddress(GetModuleHandleW(w!("dwmapi.dll"))?, PCSTR(147 as *const u8)).ok_or(E_NOTIMPL)?);
    let sheet = |h: HWND, src: RECT, center: (f32, f32)| -> Result<Sheet> {
        let (w, ht) = (src.right - src.left, src.bottom - src.top);
        const ENABLE_3D: u32 = 0x0400_0000;
        let mut p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D, rcDestination: RECT { left: 0, top: 0, right: w, bottom: ht }, rcSource: src, opacity: 255, fVisible: true.into(), fSourceClientAreaOnly: false.into() };
        let (mut v, mut thumb) = (std::ptr::null_mut(), 0isize);
        shared(stage.0, h, 2, &mut p, dc.as_raw(), &mut v, &mut thumb).ok()?;
        if v.is_null() { return Err(E_FAIL.into()); }
        let v = IDCompositionVisual::from_raw(v);
        let (fx, mx) = (dc.CreateEffectGroup()?, dc.CreateMatrixTransform3D()?);
        fx.SetTransform3D(&mx)?;
        v.SetEffect(&fx)?;
        Ok(Sheet { h: id(h), v, fx, mx, thumb, size: (w as f32, ht as f32), center })
    };
    let (vx, vy) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
    let desk = RECT { left: r.left - vx, top: r.top - vy, right: r.right - vx, bottom: r.bottom - vy };
    let mid = (scr.0 / 2.0, scr.1 / 2.0);
    let back = sheet(GetShellWindow(), desk, mid).ok();
    let mut sheets: Vec<Sheet> = crate::tasks::list_windows().into_iter().map(hwnd).filter(|h| !IsIconic(*h).as_bool()).take(14).filter_map(|h| {
        let (f, mut o) = (crate::shell::frame(h)?, RECT::default());
        GetWindowRect(h, &mut o).ok()?;
        // Leave out the invisible resize border.
        let src = RECT { left: f.left - o.left, top: f.top - o.top, right: f.right - o.left, bottom: f.bottom - o.top };
        if src.right - src.left < 2 || src.bottom - src.top < 2 { return None; }
        sheet(h, src, ((f.left + f.right) as f32 / 2.0 - r.left as f32, (f.top + f.bottom) as f32 / 2.0 - r.top as f32)).ok()
    }).collect();
    // The desktop is the last sheet, as it was then.
    if let Ok(s) = sheet(GetShellWindow(), desk, mid) { sheets.push(s); }
    if sheets.is_empty() { return Err(E_FAIL.into()); }
    let n = sheets.len();
    // Many windows stand closer together, so the last one still fits on the screen.
    let gap = (0.62 / (n as f32 - 1.0).max(1.0)).min(0.15);
    let under = Some(hwnd(crate::tray::bar())).filter(|b| IsWindow(Some(*b)).as_bool()).unwrap_or(HWND_TOPMOST);
    let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
    crate::shell::no_peek(stage.0);
    crate::shell::no_peek(night.0);

    let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    let (mut pos, mut goal, mut t) = (0.0f32, by as f32, 0.0f32);
    let (mut leaving, mut chosen) = (false, None::<usize>);
    let mut last = Instant::now();
    let mut shown = false;
    loop {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            match msg.message {
                STEP if !leaving => goal += msg.lParam.0 as f32,
                DONE if !leaving => { leaving = true; chosen = Some((goal.round() as isize).rem_euclid(n as isize) as usize); }
                CANCEL if !leaving => { leaving = true; goal = (goal / n as f32).round() * n as f32; }
                WM_LBUTTONUP if !leaving => {
                    let (x, y) = crate::app::xy(msg.lParam);
                    let mut order: Vec<(usize, f32)> = (0..n).map(|i| (i, slot(i, n, pos).0)).collect();
                    order.sort_by(|a, b| a.1.total_cmp(&b.1));
                    chosen = order.iter().map(|o| o.0).find(|&i| inside(&place(sheets[i].size, sheets[i].center, scr, 1.0, slot(i, n, pos).0 * gap), sheets[i].size, (x as f32, y as f32)));
                    leaving = true;
                    if let Some(i) = chosen { goal = pos + slot(i, n, pos).0; }
                }
                _ => { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            }
            if leaving { if let Some(i) = chosen.take() {
                // Bring the window up behind the stage, so it is there when the stack folds back.
                if sheets[i].h == id(GetShellWindow()) { crate::shell::tray_command(crate::shell::CMD_DESKTOP); } else { crate::tasks::activate(sheets[i].h); }
            } }
        }
        let dt = last.elapsed().as_secs_f32().min(0.05);
        last = Instant::now();
        t = (t + if leaving { -dt } else { dt } / 0.26).clamp(0.0, 1.0);
        if leaving && t <= 0.0 { break; }
        let speed = ((goal - pos).abs() * 9.0).max(1.2);
        pos = if (goal - pos).abs() <= speed * dt { goal } else { pos + (goal - pos).signum() * speed * dt };

        let e = ease(t);
        let mut order: Vec<(usize, f32, f32)> = (0..n).map(|i| { let (d, a) = slot(i, n, pos); (i, d, a) }).collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        root.RemoveAllVisuals()?;
        let put = |s: &Sheet, m: M, a: f32| -> Result<()> {
            s.mx.SetMatrix(&Matrix4x4 { M11: m[0][0], M12: m[0][1], M13: m[0][2], M14: m[0][3], M21: m[1][0], M22: m[1][1], M23: m[1][2], M24: m[1][3], M31: m[2][0], M32: m[2][1], M33: m[2][2], M34: m[2][3], M41: m[3][0], M42: m[3][1], M43: m[3][2], M44: m[3][3] })?;
            s.fx.SetOpacity2(a)?;
            root.AddVisual(&s.v, false, None)
        };
        if let Some(b) = &back { put(b, shift(0.0, 0.0, 0.0), 0.72 * e)?; }
        for (i, d, a) in order {
            let s = &sheets[i];
            // The desktop sheet only exists inside the stack.
            let a = if s.h == id(GetShellWindow()) { a * e } else { a };
            put(s, place(s.size, s.center, scr, e, d * gap), a)?;
        }
        dc.Commit()?;
        SetLayeredWindowAttributes(night.0, COLORREF(0), (e * 255.0) as u8, LWA_ALPHA)?;
        if !shown {
            shown = true;
            SetWindowPos(night.0, Some(under), 0, 0, 0, 0, f)?;
            SetWindowPos(stage.0, Some(under), 0, 0, 0, 0, f)?;
        }
        let _ = DwmFlush();
    }
    for s in sheets.iter().chain(&back) { let _ = DwmUnregisterThumbnail(s.thumb); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCR: (f32, f32) = (1920.0, 1080.0);
    #[test]
    fn starts_where_the_window_is() {
        let m = place((800.0, 600.0), (500.0, 400.0), SCR, 0.0, 3.0);
        for (p, q) in [((0.0, 0.0), (100.0, 100.0)), ((800.0, 600.0), (900.0, 700.0))] { let g = project(&m, p.0, p.1); assert!((g.0 - q.0).abs() < 0.1 && (g.1 - q.1).abs() < 0.1, "{g:?}"); }
    }
    #[test]
    fn stack_leans_like_the_original() {
        let s = (1600.0, 900.0);
        let (a, b) = (place(s, (960.0, 540.0), SCR, 1.0, 0.0), place(s, (960.0, 540.0), SCR, 1.0, 0.6));
        let (tl, tr, bl, br) = (project(&a, 0.0, 0.0), project(&a, s.0, 0.0), project(&a, 0.0, s.1), project(&a, s.0, s.1));
        assert!(bl.1 - tl.1 > br.1 - tr.1, "left edge is the near one");
        assert!(br.1 < bl.1, "far edge sits higher");
        let (p, q) = (project(&a, 800.0, 450.0), project(&b, 800.0, 450.0));
        assert!(q.0 < p.0 && q.1 < p.1, "goes back up and to the left");
        assert!(inside(&a, s, p) && !inside(&a, s, (0.0, 0.0)));
    }
    #[test]
    fn slots_wrap() {
        assert_eq!(slot(0, 4, 0.0), (0.0, 1.0));
        assert_eq!(slot(0, 4, 1.0), (3.0, 1.0));
        assert_eq!(slot(3, 4, -1.0), (0.0, 1.0));
        let (d, a) = slot(0, 4, 0.3);
        assert!(d < 0.0 && a < 1.0);
    }
}
