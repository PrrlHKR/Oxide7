//! "Taskbar and Start Menu Properties", built from native controls on its own thread.
use crate::config::*;
use crate::gfx::Fonts;
use crate::skin::OptKind;
use crate::util::*;
use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::*};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::ApplicationInstallationAndServicing::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_CONFIG: u32 = WM_APP + 3;
/// WPARAM 1: exit, 2: customize notification icons
pub const WM_DIALOG: u32 = WM_APP + 4;
pub static NEW: Mutex<Option<Config>> = Mutex::new(None);
static OPEN: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
enum Id { Tabs = 100, Look, Flip, Menus, Lock, Hide, Small, Monitor, Edge, Buttons, Peek, All, Windows, Boot, Customize, Win, Style, Skin, Variation, Options, Color, Tint, Level, Orb, Exit, Tools, Ok, Cancel, Apply, Label }
struct D { cfg: Config, ctl: isize, mons: Vec<(String, String)>, h: HWND, s: f32, font: HFONT, pages: [Vec<HWND>; 4], opts: Vec<String>, tools: Vec<(String, String)>, fonts: Fonts, fill: bool }
thread_local! { static DLG: RefCell<Option<D>> = const { RefCell::new(None) }; }

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub fn autostart() -> bool { reg_str(HKEY_CURRENT_USER, RUN, "oxide7").is_some() }
fn set_autostart(on: bool) {
    unsafe {
        let (k, v) = (w(RUN), w("oxide7"));
        if on {
            let Ok(e) = std::env::current_exe() else { return };
            let d = w(&format!("\"{}\"", e.display()));
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, p(&k), p(&v), REG_SZ.0, Some(d.as_ptr() as *const _), d.len() as u32 * 2);
        } else { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, p(&k), p(&v)); }
    }
}
fn get(h: HWND, i: Id) -> HWND { unsafe { GetDlgItem(Some(h), i as i32).unwrap_or_default() } }
fn send(h: HWND, m: u32, a: usize, b: isize) -> isize { unsafe { SendMessageW(h, m, Some(WPARAM(a)), Some(LPARAM(b))).0 } }

impl D {
    fn add(&mut self, page: Option<usize>, class: PCWSTR, text: &str, style: u32, r: [i32; 4], id: Id) -> HWND {
        unsafe {
            let s = |v: i32| (v as f32 * self.s).round() as i32;
            let t = w(text);
            let tab = if matches!(id, Id::Label) { WINDOW_STYLE(0) } else { WS_TABSTOP };
            let h = CreateWindowExW(if class.0 == WC_LISTVIEWW.0 { WS_EX_CLIENTEDGE } else { WINDOW_EX_STYLE(0) }, class, p(&t), WS_CHILD | WS_VISIBLE | tab | WINDOW_STYLE(style), s(r[0]), s(r[1]), s(r[2]), s(r[3]), Some(self.h), Some(HMENU(id as i32 as isize as *mut _)), None, None).unwrap_or_default();
            send(h, WM_SETFONT, self.font.0 as usize, 1);
            if let Some(p) = page { self.pages[p].push(h); }
            h
        }
    }
    fn check(&mut self, page: usize, t: &str, x: i32, y: i32, id: Id, on: bool) { let h = self.add(Some(page), w!("BUTTON"), t, BS_AUTOCHECKBOX as u32, [x, y, 340, 20], id); send(h, BM_SETCHECK, on as usize, 0); }
    fn label(&mut self, page: usize, t: &str, x: i32, y: i32, wd: i32) { self.add(Some(page), w!("STATIC"), t, 0, [x, y + 3, wd, if t.len() as i32 * 6 > wd { 34 } else { 17 }], Id::Label); }
    fn group(&mut self, page: usize, t: &str, y: i32, h: i32) { self.add(Some(page), w!("BUTTON"), t, BS_GROUPBOX as u32, [20, y, 376, h], Id::Label); }
    fn combo(&mut self, page: usize, v: &[&str], sel: usize, r: [i32; 3], id: Id) { let h = self.add(Some(page), w!("COMBOBOX"), "", CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0, [r[0], r[1], r[2], 260], id); fill_combo(h, v.iter().copied(), sel); }

    fn build(&mut self) {
        let t = self.add(None, WC_TABCONTROLW, "", 0, [8, 8, 400, 440], Id::Tabs);
        for (i, n) in ["Taskbar", "Start Menu", "Toolbars", "Appearance"].iter().enumerate() {
            let mut n = w(n);
            let it = TCITEMW { mask: TCIF_TEXT, pszText: PWSTR(n.as_mut_ptr()), ..Default::default() };
            send(t, TCM_INSERTITEMW, i, &it as *const _ as isize);
        }
        let c = self.cfg.clone();
        self.group(0, "Taskbar appearance", 42, 158);
        self.check(0, "&Lock the taskbar", 34, 62, Id::Lock, c.locked);
        self.check(0, "A&uto-hide the taskbar", 34, 84, Id::Hide, c.autohide);
        self.check(0, "Use small &icons", 34, 106, Id::Small, c.small);
        self.label(0, "Taskbar location on", 34, 134, 120);
        let m: Vec<String> = self.mons.iter().map(|m| m.1.clone()).collect();
        self.combo(0, &m.iter().map(|s| s.as_str()).collect::<Vec<_>>(), 0, [154, 132, 110], Id::Monitor);
        self.combo(0, &["Bottom", "Left", "Top", "Right"], 0, [272, 132, 112], Id::Edge);
        self.label(0, "Taskbar &buttons:", 34, 166, 120);
        self.combo(0, &["Always combine, hide labels", "Combine when taskbar is full", "Never combine"], c.combine as usize, [154, 164, 230], Id::Buttons);
        self.group(0, "Multiple displays", 206, 78);
        self.check(0, "Show a taskbar on every &display", 34, 224, Id::All, c.all_monitors);
        self.label(0, "Each one lists", 34, 250, 90);
        self.combo(0, &["Windows from all displays", "Only windows on that display", "Its own windows; primary shows all"], c.windows as usize, [154, 248, 230], Id::Windows);
        self.group(0, "Notification area", 290, 50);
        self.label(0, "Choose which icons are shown.", 34, 308, 230);
        self.add(Some(0), w!("BUTTON"), "&Customize...", 0, [294, 307, 90, 24], Id::Customize);
        self.group(0, "Preview desktop with Aero Peek", 346, 46);
        self.check(0, "Use Aero &Peek to preview the desktop and windows", 34, 364, Id::Peek, c.peek);
        self.add(Some(0), w!("BUTTON"), "S&tart when I sign in", BS_AUTOCHECKBOX as u32, [34, 402, 240, 20], Id::Boot);
        send(get(self.h, Id::Boot), BM_SETCHECK, autostart() as usize, 0);
        self.add(Some(0), w!("BUTTON"), "E&xit taskbar", 0, [294, 400, 90, 24], Id::Exit);

        self.check(1, "The &Windows key opens this menu (Shift: the original)", 24, 46, Id::Win, c.winkey);
        for (t, y) in [("Menu &style:", 76), ("S&kin:", 106), ("&Variation:", 136), ("Skin &options:", 166)] { self.label(1, t, 24, y, 100); }
        self.combo(1, &["Windows 7 style", "Classic with two columns", "Classic style"], c.start as usize, [130, 74, 254], Id::Style);
        self.combo(1, &[], 0, [130, 104, 254], Id::Skin);
        self.combo(1, &[], 0, [130, 134, 254], Id::Variation);
        let l = self.add(Some(1), WC_LISTVIEWW, "", LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL, [130, 166, 254, 236], Id::Options);
        self.check(1, "Open &folders on the right side as menus", 24, 412, Id::Menus, c.menus);
        send(l, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, LVS_EX_CHECKBOXES as isize | LVS_EX_DOUBLEBUFFER as isize);
        let col = LVCOLUMNW { mask: LVCF_WIDTH, cx: (230.0 * self.s) as i32, ..Default::default() };
        send(l, LVM_INSERTCOLUMNW, 0, &col as *const _ as isize);

        self.label(2, "Select which toolbars to add to the taskbar.", 24, 46, 340);
        let l = self.add(Some(2), WC_LISTVIEWW, "", LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL, [24, 74, 360, 160], Id::Tools);
        send(l, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, LVS_EX_CHECKBOXES as isize);
        let col = LVCOLUMNW { mask: LVCF_WIDTH, cx: (330.0 * self.s) as i32, ..Default::default() };
        send(l, LVM_INSERTCOLUMNW, 0, &col as *const _ as isize);
        self.tools = tools(&c);
        for (i, (k, n)) in self.tools.iter().enumerate() { add_row(l, i, n, c.toolbars.contains(k)); }

        self.group(3, "Glass color", 42, 170);
        self.label(3, "Take the color from:", 34, 66, 130);
        self.combo(3, &["Windows accent color", "Wallpaper and theme (like Mica)", "A custom color"], c.tint as usize, [170, 64, 214], Id::Tint);
        self.label(3, "The first two follow Settings > Personalization as you change it.", 34, 94, 350);
        self.add(Some(3), w!("BUTTON"), "Custom &color...", 0, [170, 118, 110, 24], Id::Color);
        self.label(3, "Color &intensity:", 34, 156, 120);
        let t = self.add(Some(3), w!("msctls_trackbar32"), "", 0, [164, 152, 224, 30], Id::Level);
        send(t, TBM_SETRANGEMAX, 1, 255);
        send(t, TBM_SETPOS, 1, c.color[3] as isize);
        self.group(3, "Start button", 222, 94);
        self.label(3, "Look:", 34, 246, 130);
        self.combo(3, &["Windows 7 orb", "Smoother orb", "My own picture..."], match c.orb.as_str() { "" => 0, "smoother" => 1, _ => 2 }, [170, 244, 214], Id::Orb);
        self.label(3, "A picture is a PNG or BMP with the normal, hot and pressed states stacked from top to bottom.", 34, 272, 350);
        self.group(3, "Mode", 322, 58);
        self.label(3, "Colors:", 34, 346, 130);
        self.combo(3, &["2009 (Windows 7)", "Light", "Dark", "Follow Windows"], c.look as usize, [170, 344, 214], Id::Look);
        self.check(3, "Windows key + Tab opens &Flip 3D", 34, 398, Id::Flip, c.flip);
        for (t, x, id) in [("OK", 170, Id::Ok), ("Cancel", 252, Id::Cancel), ("&Apply", 334, Id::Apply)] { self.add(None, w!("BUTTON"), t, if id == Id::Ok { BS_DEFPUSHBUTTON as u32 } else { 0 }, [x, 456, 74, 24], id); }
        self.edge();
        self.skins();
        self.page(0);
    }
    fn page(&self, n: usize) { for (i, v) in self.pages.iter().enumerate() { for h in v { unsafe { let _ = ShowWindow(*h, if i == n { SW_SHOWNA } else { SW_HIDE }); } } } }
    fn edge(&self) {
        let m = send(get(self.h, Id::Monitor), CB_GETCURSEL, 0, 0).max(0) as usize;
        let e = self.mons.get(m).map_or(Edge::Bottom, |m| self.cfg.edge(&m.0));
        send(get(self.h, Id::Edge), CB_SETCURSEL, Edge::ALL.iter().position(|x| *x == e).unwrap_or(0), 0);
    }
    fn skins(&mut self) {
        let win7 = self.cfg.start == StartStyle::Win7;
        let v = crate::skin::list(win7);
        let cur = if win7 { &self.cfg.skin7 } else { &self.cfg.skin };
        fill_combo(get(self.h, Id::Skin), v.iter().map(|x| x.0.as_str()), v.iter().position(|x| x.0 == *cur).unwrap_or(0));
        self.options();
    }
    fn options(&mut self) {
        self.fill = true;
        let l = get(self.h, Id::Options);
        send(l, LVM_DELETEALLITEMS, 0, 0);
        self.opts.clear();
        if let Some(s) = crate::startmenu::load_skin(&self.cfg, 96, &mut self.fonts) {
            let sel = s.variations.iter().position(|v| v.1 == self.cfg.variation).unwrap_or(0);
            fill_combo(get(self.h, Id::Variation), s.variations.iter().map(|v| v.1.as_str()), sel);
            unsafe { let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(get(self.h, Id::Variation), !s.variations.is_empty()); }
            for o in s.options.iter().filter(|o| o.kind == OptKind::Bool || o.kind == OptKind::Group) {
                add_row(l, self.opts.len(), &o.label.replace("&&", "&"), o.value);
                self.opts.push(if o.kind == OptKind::Bool { o.name.clone() } else { String::new() });
            }
        }
        self.fill = false;
    }
    /// Copies the controls into the configuration.
    fn read(&mut self) {
        let h = self.h;
        let ck = |i| send(get(h, i), BM_GETCHECK, 0, 0) == 1;
        let sel = |i| send(get(h, i), CB_GETCURSEL, 0, 0).max(0) as usize;
        let c = &mut self.cfg;
        (c.locked, c.autohide, c.small, c.peek, c.all_monitors, c.winkey) = (ck(Id::Lock), ck(Id::Hide), ck(Id::Small), ck(Id::Peek), ck(Id::All), ck(Id::Win));
        c.flip = ck(Id::Flip);
        c.menus = ck(Id::Menus);
        c.look = [Look::Y2009, Look::Light, Look::Dark, Look::Windows][sel(Id::Look)];
        c.combine = [Combine::Always, Combine::WhenFull, Combine::Never][sel(Id::Buttons)];
        c.windows = [Windows::All, Windows::Own, Windows::OwnAndPrimary][sel(Id::Windows)];
        c.tint = [Tint::Accent, Tint::Mica, Tint::Custom][sel(Id::Tint)];
        c.color[3] = send(get(h, Id::Level), WM_USER, 0, 0).clamp(0, 255) as u8;
        let l = get(h, Id::Tools);
        c.toolbars = self.tools.iter().cloned().enumerate().filter(|(i, _)| checked(l, *i)).map(|x| x.1 .0).collect();
    }
    fn apply(&mut self) {
        self.read();
        if autostart() != (send(get(self.h, Id::Boot), BM_GETCHECK, 0, 0) == 1) { set_autostart(!autostart()); }
        *NEW.lock().unwrap() = Some(self.cfg.clone());
        unsafe { let _ = PostMessageW(Some(hwnd(self.ctl)), WM_CONFIG, WPARAM(0), LPARAM(0)); }
    }
    fn command(&mut self, id: i32, code: u32) {
        let dlg = self.h;
        let sel = |i| send(get(dlg, i), CB_GETCURSEL, 0, 0).max(0) as usize;
        let is = |i: Id| id == i as i32;
        if code == CBN_SELCHANGE {
            if is(Id::Monitor) { self.edge(); }
            if is(Id::Edge) { if let Some(m) = self.mons.get(sel(Id::Monitor)) { let e = Edge::ALL[sel(Id::Edge)]; if self.cfg.edge(&m.0).vertical() != e.vertical() { self.cfg.sizes.remove(&m.0); } self.cfg.edges.insert(m.0.clone(), e); } }
            if is(Id::Style) { self.cfg.start = [StartStyle::Win7, StartStyle::Classic2, StartStyle::Classic1][sel(Id::Style)]; self.skins(); }
            if is(Id::Skin) {
                let win7 = self.cfg.start == StartStyle::Win7;
                if let Some(s) = crate::skin::list(win7).into_iter().nth(sel(Id::Skin)) { if win7 { self.cfg.skin7 = s.0 } else { self.cfg.skin = s.0 } }
                self.cfg.variation.clear();
                self.options();
            }
            if is(Id::Variation) {
                let h = get(self.h, Id::Variation);
                let n = send(h, CB_GETLBTEXTLEN, sel(Id::Variation), 0).max(0) as usize;
                let mut b = vec![0u16; n + 1];
                send(h, CB_GETLBTEXT, sel(Id::Variation), b.as_mut_ptr() as isize);
                self.cfg.variation = from_w(&b);
                self.options();
            }
            return;
        }
        if code != BN_CLICKED { return; }
        if is(Id::Ok) || id == 1 { self.apply(); self.close(); }
        if is(Id::Apply) { self.apply(); }
        if is(Id::Cancel) || id == 2 { self.close(); }
        if is(Id::Exit) { unsafe { let _ = PostMessageW(Some(hwnd(self.ctl)), WM_DIALOG, WPARAM(1), LPARAM(0)); } self.close(); }
        if is(Id::Customize) { unsafe { let _ = PostMessageW(Some(hwnd(self.ctl)), WM_DIALOG, WPARAM(2), LPARAM(0)); } }
    }
    fn option_clicked(&mut self, row: usize, on: bool) {
        let Some(o) = self.opts.get(row).filter(|o| !o.is_empty()) else { return };
        let n = if self.cfg.start == StartStyle::Win7 { &self.cfg.skin7 } else { &self.cfg.skin };
        self.cfg.skin_options.insert(format!("{n}/{o}"), (on as u8).to_string());
        // Radio groups and dependent options may have changed with it.
        unsafe { let _ = PostMessageW(Some(self.h), WM_APP, WPARAM(0), LPARAM(0)); }
    }
    fn close(&self) { unsafe { let _ = PostMessageW(Some(self.h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
}
fn fill_combo<'a>(h: HWND, v: impl Iterator<Item = &'a str>, sel: usize) {
    send(h, CB_RESETCONTENT, 0, 0);
    for t in v { let t = w(t); send(h, CB_ADDSTRING, 0, t.as_ptr() as isize); }
    send(h, CB_SETCURSEL, sel, 0);
}
fn add_row(l: HWND, i: usize, t: &str, on: bool) {
    let mut t = w(t);
    let mut it = LVITEMW { mask: LVIF_TEXT, iItem: i as i32, pszText: PWSTR(t.as_mut_ptr()), ..Default::default() };
    send(l, LVM_INSERTITEMW, 0, &it as *const _ as isize);
    it.stateMask = LVIS_STATEIMAGEMASK;
    it.state = LIST_VIEW_ITEM_STATE_FLAGS(if on { 0x2000 } else { 0x1000 });
    send(l, LVM_SETITEMSTATE, i, &it as *const _ as isize);
}
fn checked(l: HWND, i: usize) -> bool { send(l, LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK.0 as isize) == 0x2000 }
/// Every toolbar on offer: the four built in ones, then folders the user added.
pub fn tools(c: &Config) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = [("address", "Address"), ("links", "Links"), ("tablet", "Tablet PC Input Panel"), ("desktop", "Desktop")].map(|x| (x.0.into(), x.1.into())).into();
    for t in &c.toolbars { if !v.iter().any(|x| x.0 == *t) { v.push((t.clone(), t.rsplit('\\').next().unwrap_or(t).into())); } }
    v
}

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            let (id, code) = ((wp.0 & 0xFFFF) as i32, (wp.0 >> 16) as u32);
            if id == Id::Color as i32 {
                // Modal, so nothing may stay borrowed.
                let c = DLG.with(|d| d.borrow().as_ref().map(|d| d.cfg.color)).unwrap_or_default();
                let mut cust = [COLORREF(0xFFFFFF); 16];
                let mut cc = CHOOSECOLORW { lStructSize: size_of::<CHOOSECOLORW>() as u32, hwndOwner: h, rgbResult: COLORREF(c[0] as u32 | (c[1] as u32) << 8 | (c[2] as u32) << 16), lpCustColors: cust.as_mut_ptr(), Flags: CC_RGBINIT | CC_FULLOPEN, ..Default::default() };
                if ChooseColorW(&mut cc).as_bool() { let v = cc.rgbResult.0.to_le_bytes(); DLG.with(|d| if let Some(d) = d.borrow_mut().as_mut() { d.cfg.color = [v[0], v[1], v[2], c[3]]; send(get(h, Id::Tint), CB_SETCURSEL, 2, 0); }); }
                return LRESULT(0);
            }
            if id == Id::Orb as i32 && code == CBN_SELCHANGE {
                let n = send(get(h, Id::Orb), CB_GETCURSEL, 0, 0);
                let mut b = [0u16; 520];
                let mut o = OPENFILENAMEW { lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: h, lpstrFilter: w!("Orb pictures\0*.png;*.bmp\0"), lpstrFile: PWSTR(b.as_mut_ptr()), nMaxFile: 520, Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR, ..Default::default() };
                let v = match n { 0 => Some(String::new()), 1 => Some("smoother".into()), _ => GetOpenFileNameW(&mut o).as_bool().then(|| from_w(&b)) };
                DLG.with(|d| if let Some(d) = d.borrow_mut().as_mut() {
                    if let Some(v) = v { d.cfg.orb = v; }
                    let sel = match d.cfg.orb.as_str() { "" => 0, "smoother" => 1, _ => 2 };
                    send(get(h, Id::Orb), CB_SETCURSEL, sel, 0);
                });
                return LRESULT(0);
            }
            DLG.with(|d| if let Ok(mut d) = d.try_borrow_mut() { if let Some(d) = d.as_mut() { d.command(id, code); } });
            LRESULT(0)
        }
        WM_APP => { DLG.with(|d| if let Ok(mut d) = d.try_borrow_mut() { if let Some(d) = d.as_mut() { d.options(); } }); LRESULT(0) }
        WM_NOTIFY => {
            let n = &*(lp.0 as *const NMHDR);
            DLG.with(|d| if let Ok(mut d) = d.try_borrow_mut() { if let Some(d) = d.as_mut() {
                if n.code == TCN_SELCHANGE { let i = send(n.hwndFrom, TCM_GETCURSEL, 0, 0); d.page(i.max(0) as usize); }
                if n.code == LVN_ITEMCHANGED && n.idFrom == Id::Options as usize && !d.fill {
                    let v = &*(lp.0 as *const NMLISTVIEW);
                    if (v.uNewState ^ v.uOldState) & LVIS_STATEIMAGEMASK.0 != 0 && v.uOldState & LVIS_STATEIMAGEMASK.0 != 0 { d.option_clicked(v.iItem as usize, v.uNewState & 0x2000 != 0); }
                }
            } });
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            // Labels sit on the white tab page.
            SetBkMode(HDC(wp.0 as *mut _), TRANSPARENT);
            LRESULT(GetStockObject(WHITE_BRUSH).0 as isize)
        }
        WM_CLOSE => { let _ = DestroyWindow(h); LRESULT(0) }
        WM_DESTROY => { OPEN.store(0, Relaxed); PostQuitMessage(0); LRESULT(0) }
        _ => DefWindowProcW(h, m, wp, lp),
    }
}

/// Visual styles without an embedded manifest: borrow the one inside shell32.
fn themed() {
    unsafe {
        let dir = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()) + "\\System32";
        let (f, d) = (w("shell32.dll"), w(&dir));
        let a = ACTCTXW { cbSize: size_of::<ACTCTXW>() as u32, dwFlags: 0x8 | 0x4, lpSource: p(&f), lpAssemblyDirectory: p(&d), lpResourceName: PCWSTR(124 as *const u16), ..Default::default() };
        if let Ok(c) = CreateActCtxW(&a) { let mut k = 0; let _ = ActivateActCtx(Some(c), &mut k); }
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_TAB_CLASSES | ICC_BAR_CLASSES | ICC_LISTVIEW_CLASSES | ICC_STANDARD_CLASSES });
    }
}

pub fn open(ctl: HWND, cfg: Config, mons: Vec<(String, String)>, at: POINT, s: f32, tab: usize) {
    let o = OPEN.load(Relaxed);
    if o != 0 { unsafe { let _ = SetForegroundWindow(hwnd(o)); } return; }
    let ctl = id(ctl);
    std::thread::spawn(move || unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        themed();
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: w!("Oxide7Properties"), hIcon: LoadIconW(Some(inst), PCWSTR(1 as *const u16)).unwrap_or_default(), hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as isize as *mut _), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        let mut r = RECT { right: (416.0 * s) as i32, bottom: (488.0 * s) as i32, ..Default::default() };
        let st = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let _ = windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, st, false, WS_EX_DLGMODALFRAME, (96.0 * s) as u32);
        let (wd, ht) = (r.right - r.left, r.bottom - r.top);
        let Ok(h) = CreateWindowExW(WS_EX_DLGMODALFRAME | WS_EX_APPWINDOW, w!("Oxide7Properties"), w!("Taskbar and Start Menu Properties"), st, at.x - wd / 2, at.y - ht / 2, wd, ht, None, None, Some(inst), None) else { return };
        OPEN.store(id(h), Relaxed);
        let font = CreateFontW(-(12.0 * s).round() as i32, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, Default::default(), Default::default(), CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let mut d = D { cfg, ctl, mons, h, s, font, pages: Default::default(), opts: vec![], tools: vec![], fonts: Fonts::new(), fill: false };
        d.build();
        send(get(h, Id::Tabs), TCM_SETCURSEL, tab, 0);
        d.page(tab);
        DLG.with(|x| *x.borrow_mut() = Some(d));
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(get(h, Id::Tabs)));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { if !IsDialogMessageW(h, &m).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); } }
        DLG.with(|x| *x.borrow_mut() = None);
        let _ = DeleteObject(font.into());
    });
}
