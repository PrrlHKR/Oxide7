//! Everything that opens from a bar: menus, previews, jump lists, flyouts, tooltips and the Start menu's window.
use crate::app::*;
use crate::config::*;
use crate::gfx::*;
use crate::jump::{self, Entry};
use crate::skin::Opacity;
use crate::startdata::{self, Node};
use crate::startmenu::{self, *};
use crate::tasks::{self, Win};
use crate::theme::{self, *};
use crate::util::*;
use crate::{shell, sys, tray};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    None, Launch(String, String, String), Activate(isize), Close(Vec<isize>), Show(Vec<isize>, i32), Pin(u32, bool), PinPath(String), UnpinPath(String), StartPin(String, bool),
    Lock, Arrange(&'static str, Option<Vec<isize>>), Undo, Desktop, TaskManager, Properties(usize), Toolbar(String), NewToolbar, SysCmd(isize, u32), TrayShown(String), Power(Power), Locate(String), Exit,
}
#[derive(Clone, Debug, Default)]
pub enum More { #[default] No, Items(Vec<MenuItem>), Folder(String) }
#[derive(Clone, Debug)]
pub struct MenuItem { pub text: String, pub cmd: Cmd, pub icon: String, pub checked: bool, pub disabled: bool, pub bold: bool, pub sep: bool, pub more: More }
impl MenuItem {
    pub fn new(t: &str, cmd: Cmd) -> Self { MenuItem { text: t.into(), cmd, icon: String::new(), checked: false, disabled: false, bold: false, sep: false, more: More::No } }
    fn sep() -> Self { MenuItem { sep: true, ..Self::new("", Cmd::None) } }
    fn check(self, on: bool) -> Self { MenuItem { checked: on, ..self } }
    fn off(self, off: bool) -> Self { MenuItem { disabled: off, ..self } }
    fn bold(self) -> Self { MenuItem { bold: true, ..self } }
}
#[derive(Clone)]
pub struct Row { pub text: String, pub icon: String, pub cmd: Cmd, pub r: R, pub header: bool, pub sep: bool }
pub struct Thumbs { pub wins: Vec<Win>, pub cells: Vec<R>, pub list: bool, pub ids: Vec<isize>, pub close: bool }
pub enum PK { Start(Box<StartMenu>), Sub(usize), Menu(Vec<MenuItem>, i32), Thumbs(Thumbs), Jump(Vec<Row>), Overflow(Vec<(u64, R)>), Volume(bool), Clock(i32), Address(String) }
pub struct Pop { pub h: HWND, pub kind: PK, pub owner: (usize, Hit), pub pinned: bool, pub x: i32, pub y: i32, pub w: i32, pub ht: i32, pub s: f32, pub hover: i32, pub since: Instant, pub down: bool, pub mouse: (f32, f32), shaped: (i32, i32, i32, i32), pub back: HWND, away: Option<Instant>, child: i32 }

const ROW: f32 = 22.0;

pub fn weekday(y: i32, m: i32, d: i32) -> i32 { let (y, m) = if m < 3 { (y - 1, m + 12) } else { (y, m) }; ((d + 13 * (m + 1) / 5 + y + y / 4 - y / 100 + y / 400) % 7 + 6) % 7 } // 0 Sunday
pub fn days_in(y: i32, m: i32) -> i32 { match m { 2 => if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 } }
fn month(off: i32) -> (i32, i32, i32) { let t = unsafe { GetLocalTime() }; let n = t.wYear as i32 * 12 + t.wMonth as i32 - 1 + off; (n.div_euclid(12), n.rem_euclid(12) + 1, if off == 0 { t.wDay as i32 } else { 0 }) }

impl App {
    fn open_pop(&mut self, kind: PK, owner: (usize, Hit), r: (i32, i32, i32, i32), s: f32, activate: bool) -> usize {
        let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | if activate { Default::default() } else { WS_EX_NOACTIVATE };
        let h = unsafe { CreateWindowExW(ex, w!("Oxide7Popup"), None, WS_POPUP, r.0, r.1, r.2, r.3, None, None, Some(inst()), None).unwrap_or_default() };
        shell::no_peek(h);
        self.pops.push(Pop { h, kind, owner, pinned: false, x: r.0, y: r.1, w: r.2, ht: r.3, s, hover: -1, since: Instant::now(), down: false, mouse: { let c = self.cursor(); ((c.x - r.0) as f32, (c.y - r.1) as f32) }, shaped: (0, 0, 0, 0), back: HWND::default(), away: None, child: -1 });
        let i = self.pops.len() - 1;
        self.draw_pop(i);
        unsafe { let _ = ShowWindow(h, if activate { SW_SHOW } else { SW_SHOWNA }); if activate { let _ = SetForegroundWindow(h); let _ = SetFocus(Some(h)); } }
        self.hide_tip();
        self.start_ticks();
        i
    }
    pub fn close_pops(&mut self, from: usize) {
        if self.pops.len() <= from { return; }
        if from == 0 { self.set_peek(0); }
        while self.pops.len() > from {
            let p = self.pops.pop().unwrap();
            unsafe {
                if let PK::Thumbs(t) = &p.kind { for i in &t.ids { let _ = DwmUnregisterThumbnail(*i); } }
                if let (PK::Sub(n), Some(Pop { kind: PK::Start(m), .. })) = (&p.kind, self.pops.first_mut()) { m.subs.truncate(*n); }
                let _ = DestroyWindow(p.h);
                if !p.back.is_invalid() { let _ = DestroyWindow(p.back); }
            }
        }
        if let Some(p) = self.pops.last_mut() { p.child = -1; }
        self.dirty();
        self.flush();
    }
    fn top_kind_start(&mut self) -> Option<&mut StartMenu> { match self.pops.first_mut().map(|p| &mut p.kind) { Some(PK::Start(m)) => Some(m), _ => None } }

    /// Screen position for a popup of this size next to a rectangle on a bar.
    fn beside(&self, bi: usize, a: R, w: i32, h: i32, gap: f32) -> (i32, i32, i32, i32) {
        let b = &self.bars[bi];
        let (g, m) = ((gap * b.s) as i32, b.mr);
        let (cx, cy) = (b.rect.left + (a.x + a.w / 2.0) as i32, b.rect.top + (a.y + a.h / 2.0) as i32);
        let (x, y) = match b.edge.0 { Edge::Bottom => (cx - w / 2, b.rect.top - h - g), Edge::Top => (cx - w / 2, b.rect.bottom + g), Edge::Left => (b.rect.right + g, cy - h / 2), Edge::Right => (b.rect.left - w - g, cy - h / 2) };
        let v = b.edge.0.vertical();
        let (gx, gy) = if v { (0, g) } else { (g, 0) };
        (x.min(m.right - w - gx).max(m.left + gx), y.min(m.bottom - h - gy).max(m.top + gy), w, h)
    }
    fn item_rect(&self, bi: usize, h: Hit) -> R { self.bars[bi].items.iter().find(|i| i.0 == h).map_or(R::new(0.0, 0.0, 1.0, 1.0), |i| i.1) }

    // ---------------------------------------------------------------- tooltip

    pub fn hide_tip(&mut self) { if self.tip_for != Hit::None { self.tip_for = Hit::None; unsafe { let _ = ShowWindow(self.tip, SW_HIDE); } } }
    pub fn show_tip(&mut self, bi: usize, hit: Hit) {
        self.tip_for = hit;
        let t = match hit {
            Hit::Orb => "Start".to_string(),
            Hit::Task(u, _) => self.group(u).map(|g| g.name()).unwrap_or_default(),
            Hit::Tray(k) => tray::ICONS.lock().unwrap().iter().find(|i| hash(&i.key) == k).map(|i| i.tip.clone()).unwrap_or_default(),
            Hit::Chevron => "Show hidden icons".into(),
            Hit::Clock => date_text(true, PCWSTR::null()),
            Hit::Desktop => "Show desktop".into(),
            Hit::Tool(i) => self.cfg.toolbars.get(i).map(|t| tool_name(t)).unwrap_or_default(),
            Hit::Sys(Sys::Volume) => if !self.sys.audio { "No audio output device is installed.".into() } else { format!("Speakers: {}{}", (self.sys.volume * 100.0).round(), if self.sys.muted { "% (muted)" } else { "%" }) },
            Hit::Sys(Sys::Network) => match self.sys.net { 0 => "Not connected".into(), 1 => "Network\nInternet access".into(), _ => format!("Wireless network\nSignal: {}%", self.sys.signal) },
            Hit::Sys(Sys::Flag) => "Action Center".into(),
            Hit::Sys(Sys::Battery) => format!("{}% {}", self.sys.battery.unwrap_or(0), if self.sys.charging { "available (plugged in)" } else { "remaining" }),
            _ => return,
        };
        if t.trim().is_empty() { return; }
        let s = self.bars[bi].s;
        let lines: Vec<&str> = t.lines().collect();
        let w = lines.iter().map(|l| self.fonts.measure(l, 12.0 * s, false).0).fold(0.0, f32::max).min(500.0 * s) + 14.0 * s;
        let lh = 15.0 * s;
        let (w, h) = (w.ceil() as i32, (lh * lines.len() as f32 + 7.0 * s).ceil() as i32);
        let mut c = Canvas::new(w, h);
        theme::tooltip(&mut c, s);
        for (i, l) in lines.iter().enumerate() { self.fonts.draw(&mut c, l, R::new(7.0 * s, 3.0 * s + lh * i as f32, w as f32 - 12.0 * s, lh), 12.0 * s, false, p_rgb(0x575757), Align::Left); }
        let (x, y, ..) = self.beside(bi, self.item_rect(bi, hit), w, h, 4.0);
        present(self.tip, &c.pm, x, y, 255);
        unsafe { let _ = SetWindowPos(self.tip, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); }
    }

    // ---------------------------------------------------------------- Start menu

    pub fn toggle_start(&mut self) {
        if self.pops.iter().any(|p| matches!(p.kind, PK::Start(_))) { return self.close_pops(0); }
        self.close_pops(0);
        // On the monitor being used, as the bar is on every one of them.
        let m = tasks::monitor_of(id(unsafe { GetForegroundWindow() }));
        let bi = self.bars.iter().position(|b| b.mon == m).unwrap_or(0);
        if self.cfg.autohide { self.bars[bi].slide = 0.0; }
        self.open_start(bi);
        self.dirty();
        self.flush();
    }
    pub fn open_start(&mut self, bi: usize) {
        let s = self.bars[bi].s;
        let dpi = (s * 96.0).round() as i32;
        if self.skin.as_ref().is_none_or(|k| k.dpi != dpi) { self.skin = startmenu::load_skin(&self.cfg, dpi, &mut self.fonts); }
        let Some(skin) = self.skin.clone() else { return };
        let b = &self.bars[bi];
        let max = (b.mr.bottom - b.mr.top) - if b.edge.0.vertical() { 0 } else { b.rect.bottom - b.rect.top };
        let pins: Vec<Node> = self.cfg.start_pins.iter().filter_map(|p| shell_item(p).map(|i| Node { name: item_name(&i, SIGDN_NORMALDISPLAY).trim_end_matches(".lnk").into(), path: p.clone(), ..Default::default() })).collect();
        let px = skin.user_size;
        let mut m = Box::new(StartMenu::new(skin, self.data.clone(), pins, max));
        m.open = self.open_folders.clone();
        m.menus = self.cfg.menus;
        startdata::load_jumps(m.pins.iter().chain(&m.data.frequent).map(|n| n.path.clone()).collect());
        if px > 0 { m.picture = startdata::user_picture(px); }
        m.layout(&mut self.fonts);
        let r = self.start_rect(bi, &m);
        self.open_pop(PK::Start(m), (bi, Hit::Orb), r, s, true);
    }
    fn start_rect(&self, bi: usize, m: &StartMenu) -> (i32, i32, i32, i32) {
        let b = &self.bars[bi];
        let h = m.h + m.top;
        let (x, y) = match b.edge.0 { Edge::Bottom => (b.mr.left, b.rect.top - h), Edge::Top => (b.mr.left, b.rect.bottom), Edge::Left => (b.rect.right, b.mr.top), Edge::Right => (b.rect.left - m.w, b.mr.top) };
        (x, y, m.w, h)
    }
    /// After the menu's contents changed: new size, new position, repaint.
    fn start_resized(&mut self) {
        let Some(PK::Start(m)) = self.pops.first().map(|p| &p.kind) else { return };
        let r = self.start_rect(self.pops[0].owner.0, m);
        let p = &mut self.pops[0];
        (p.x, p.y, p.w, p.ht) = r;
        p.shaped = (0, 0, 0, 0);
        self.draw_pop(0);
    }
    pub fn start_data_changed(&mut self) {
        let d = self.data.clone();
        let mut f = std::mem::replace(&mut self.fonts, Fonts::new());
        if let Some(m) = self.top_kind_start() { m.data = d; m.layout(&mut f); }
        self.fonts = f;
        self.start_resized();
    }
    pub fn start_results(&mut self) {
        let mut f = std::mem::replace(&mut self.fonts, Fonts::new());
        let mut hit = false;
        if let Some(m) = self.top_kind_start() { if m.mode == Mode::Search { m.layout(&mut f); hit = true; } }
        self.fonts = f;
        if hit { self.start_resized(); }
    }
    fn start_mode(&mut self, f: impl FnOnce(&mut StartMenu)) {
        self.close_pops(1);
        let mut fonts = std::mem::replace(&mut self.fonts, Fonts::new());
        if let Some(m) = self.top_kind_start() { f(m); m.layout(&mut fonts); }
        self.fonts = fonts;
        self.start_resized();
    }
    fn act(&mut self, a: Act, level: usize, idx: usize) {
        match a {
            Act::None | Act::Search => {}
            Act::Run { path, args } => { self.close_pops(0); launch(&expand(&path), &args, ""); }
            Act::Programs => self.start_mode(|m| { m.mode = if m.mode == Mode::Programs { Mode::Normal } else { Mode::Programs }; m.scroll = 0; m.hover = None; }),
            Act::Power(p) => self.exec(Cmd::Power(p)),
            Act::Sub(v) => self.open_sub(level, idx, &v),
            Act::Folder(p) => { self.close_pops(0); launch(&p, "", ""); }
            Act::Tree(p) => { if !self.open_folders.remove(&p) { self.open_folders.insert(p); } let o = self.open_folders.clone(); self.start_mode(move |m| m.open = o); }
            Act::More => { let q = self.top_kind_start().map(|m| m.query.clone()).unwrap_or_default(); self.close_pops(0); launch(&format!("search-ms:query={}", startdata::encode(&q)), "", ""); }
            Act::RunDialog => { self.close_pops(0); launch("shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}", "", ""); }
        }
    }
    /// Cascading menu next to item `idx` of level `level` (0 is the main menu).
    fn open_sub(&mut self, level: usize, idx: usize, v: &[Entry2]) {
        self.close_pops(level + 1);
        let (bi, s) = (self.pops[0].owner.0, self.pops[0].s);
        let mr = self.bars[bi].mr;
        let (px, py, pw) = (self.pops[level].x, self.pops[level].y, self.pops[level].w);
        let mut f = std::mem::replace(&mut self.fonts, Fonts::new());
        let Some(m) = self.top_kind_start() else { return };
        let sub = m.make_sub(v, idx, &mut f, mr.bottom - mr.top);
        let (r, off) = if level == 0 { let r = m.items[idx].r; ([r[0], r[1] + m.top, r[2], r[3] + m.top], m.top) } else { let s = &m.subs[level - 1]; (s.items[idx].r, -s.scroll) };
        let _ = off;
        let (sw, sh) = (sub.w, sub.h);
        m.subs.truncate(level);
        m.subs.push(sub);
        self.fonts = f;
        let edge = if level == 0 { px + r[2] } else { px + pw };
        let x = if edge + sw > mr.right { (px + if level == 0 { r[0] } else { 0 } - sw).max(mr.left) } else { edge };
        let y = (py + r[1]).min(mr.bottom - sh).max(mr.top);
        self.open_pop(PK::Sub(level), (bi, Hit::Orb), (x, y, sw, sh), s, false);
        self.pops[level].child = idx as i32;
        self.draw_pop(level);
    }

    // ---------------------------------------------------------------- menus

    fn menu_size(&mut self, v: &[MenuItem], s: f32) -> (i32, i32) {
        let w = v.iter().map(|i| self.fonts.measure(&i.text, 12.0 * s, i.bold).0).fold(0.0, f32::max).min(420.0 * s) + 70.0 * s;
        let h = v.iter().map(|i| if i.sep { 7.0 } else { ROW }).sum::<f32>() * s + 6.0 * s;
        (w.round() as i32, h.round() as i32)
    }
    pub fn open_menu(&mut self, bi: usize, v: Vec<MenuItem>, at: POINT, owner: Hit) {
        let s = self.bars[bi].s;
        let (w, h) = self.menu_size(&v, s);
        let (mr, r, e) = (self.bars[bi].mr, self.bars[bi].rect, self.bars[bi].edge.0);
        let on_bar = inside(&r, at);
        let mut y = if at.y + h > mr.bottom { at.y - h } else { at.y };
        let mut x = if at.x + w > mr.right { at.x - w } else { at.x };
        if on_bar { match e { Edge::Bottom => y = y.min(r.bottom - h), Edge::Right => x = x.min(r.right - w), _ => {} } }
        let first = self.pops.is_empty();
        self.open_pop(PK::Menu(v, 0), (bi, owner), (x.max(mr.left), y.max(mr.top), w, h.min(mr.bottom - mr.top)), s, first);
    }
    fn open_child(&mut self, i: usize, idx: usize) {
        self.close_pops(i + 1);
        let s = self.pops[i].s;
        let PK::Menu(v, sc) = &self.pops[i].kind else { return };
        let sub = match &v[idx].more { More::No => return, More::Items(v) => v.clone(), More::Folder(p) => folder_items(p) };
        let top = v[..idx].iter().map(|i| if i.sep { 7.0 } else { ROW }).sum::<f32>() * s - *sc as f32;
        let (px, py, pw, bi) = (self.pops[i].x, self.pops[i].y, self.pops[i].w, self.pops[i].owner.0);
        let (w, h) = self.menu_size(&sub, s);
        let mr = self.bars[bi].mr;
        let h = h.min(mr.bottom - mr.top);
        let x = if px + pw + w > mr.right { px - w + 3 } else { px + pw - 3 };
        let y = (py + top as i32).min(mr.bottom - h).max(mr.top);
        self.open_pop(PK::Menu(sub, 0), (bi, Hit::None), (x, y, w, h), s, false);
        self.pops[i].child = idx as i32;
        self.draw_pop(i);
    }

    /// The Windows 7 taskbar menu, item for item.
    pub fn context_menu(&mut self, bi: usize, hit: Hit, at: POINT) {
        let mut v = vec![];
        let run = |t: &str, f: &str, a: &str| MenuItem::new(t, Cmd::Launch(f.into(), a.into(), String::new()));
        match hit {
            Hit::Orb => { v = vec![MenuItem::new("Properties", Cmd::Properties(1)), run("Open Windows Explorer", "explorer.exe", "")]; return self.open_menu(bi, v, at, hit); }
            Hit::Sys(Sys::Volume) => { v = vec![run("Open Volume Mixer", "sndvol.exe", ""), MenuItem::sep(), run("Playback devices", "control.exe", "mmsys.cpl,,0"), run("Recording devices", "control.exe", "mmsys.cpl,,1"), run("Sounds", "control.exe", "mmsys.cpl,,2")]; return self.open_menu(bi, v, at, hit); }
            Hit::Sys(Sys::Network) => { v = vec![run("Troubleshoot problems", "msdt.exe", "-id NetworkDiagnosticsNetworkAdapter"), run("Open Network and Sharing Center", "control.exe", "/name Microsoft.NetworkAndSharingCenter")]; return self.open_menu(bi, v, at, hit); }
            Hit::Sys(Sys::Flag) => { v = vec![run("Open Action Center", "control.exe", "/name Microsoft.ActionCenter"), run("Troubleshoot a problem", "control.exe", "/name Microsoft.Troubleshooting"), run("Open Windows Update", "ms-settings:windowsupdate", "")]; return self.open_menu(bi, v, at, hit); }
            Hit::Sys(Sys::Battery) => { v = vec![run("Adjust screen brightness", "ms-settings:display", ""), run("Power Options", "control.exe", "powercfg.cpl"), run("Windows Mobility Center", "mblctr.exe", "")]; return self.open_menu(bi, v, at, hit); }
            Hit::Desktop => { v = vec![MenuItem::new(if self.desktop { "Show open windows" } else { "Show desktop" }, Cmd::Desktop).bold(), MenuItem::new("Peek at desktop", Cmd::Toolbar("peek".into())).check(self.cfg.peek)]; return self.open_menu(bi, v, at, hit); }
            Hit::Clock => v.extend([run("Adjust date/time", "control.exe", "timedate.cpl"), MenuItem::new("Customize notification icons", Cmd::Properties(9)), MenuItem::sep()]),
            _ => {}
        }
        let mut tools: Vec<MenuItem> = crate::dialog::tools(&self.cfg).into_iter().map(|(k, n)| MenuItem::new(&n, Cmd::Toolbar(k.clone())).check(self.cfg.toolbars.contains(&k))).collect();
        tools.extend([MenuItem::sep(), MenuItem::new("New toolbar...", Cmd::NewToolbar)]);
        let any = tasks::list_windows().iter().any(|h| unsafe { !IsIconic(hwnd(*h)).as_bool() });
        v.push(MenuItem { more: More::Items(tools), ..MenuItem::new("Toolbars", Cmd::None) });
        v.push(MenuItem::sep());
        v.extend([MenuItem::new("Cascade windows", Cmd::Arrange("Cascade", None)).off(!any), MenuItem::new("Show windows stacked", Cmd::Arrange("Show Stacked", None)).off(!any), MenuItem::new("Show windows side by side", Cmd::Arrange("Show Side by Side", None)).off(!any)]);
        v.push(MenuItem::new(if self.desktop { "Show open windows" } else { "Show the desktop" }, Cmd::Desktop));
        if let Some((n, _)) = &self.undo { v.push(MenuItem::new(&format!("Undo {n}"), Cmd::Undo)); }
        v.extend([MenuItem::sep(), MenuItem::new("Start Task Manager", Cmd::TaskManager), MenuItem::sep(), MenuItem::new("Lock the taskbar", Cmd::Lock).check(self.cfg.locked), MenuItem::new("Properties", Cmd::Properties(0))]);
        self.open_menu(bi, v, at, hit);
    }
    /// Shift + right click: the window's own commands, or the group's.
    pub fn window_menu(&mut self, bi: usize, u: u32, h: isize, at: POINT) {
        let Some(g) = self.group(u) else { return };
        let ws: Vec<isize> = self.shown_wins(g, &self.bars[bi]).iter().map(|w| w.hwnd).filter(|w| h == 0 || *w == h).collect();
        let path = g.launch_path();
        let v = match ws.len() {
            0 => file_menu(&self.cfg, &path, self.pinned(&path)),
            1 => {
                let w = ws[0];
                let (st, min, max) = unsafe { (GetWindowLongPtrW(hwnd(w), GWL_STYLE) as u32, IsIconic(hwnd(w)).as_bool(), IsZoomed(hwnd(w)).as_bool()) };
                let c = |t: &str, k: u32, off: bool| MenuItem::new(t, Cmd::SysCmd(w, k)).off(off);
                vec![c("Restore", SC_RESTORE, !min && !max), c("Move", SC_MOVE, min || max), c("Size", SC_SIZE, min || max || st & WS_THICKFRAME.0 == 0), c("Minimize", SC_MINIMIZE, min || st & WS_MINIMIZEBOX.0 == 0), c("Maximize", SC_MAXIMIZE, max || st & WS_MAXIMIZEBOX.0 == 0), MenuItem::sep(), c("Close", SC_CLOSE, false).bold()]
            }
            _ => vec![MenuItem::new("Cascade", Cmd::Arrange("Cascade", Some(ws.clone()))), MenuItem::new("Show windows stacked", Cmd::Arrange("Show Stacked", Some(ws.clone()))), MenuItem::new("Show windows side by side", Cmd::Arrange("Show Side by Side", Some(ws.clone()))), MenuItem::sep(),
                MenuItem::new("Restore all windows", Cmd::Show(ws.clone(), SW_RESTORE.0)), MenuItem::new("Minimize all windows", Cmd::Show(ws.clone(), SW_MINIMIZE.0)), MenuItem::sep(), MenuItem::new("Close all windows", Cmd::Close(ws)).bold()],
        };
        self.open_menu(bi, v, at, Hit::Task(u, h));
    }
    fn pinned(&self, path: &str) -> bool { self.groups.iter().any(|g| g.pin.as_ref().is_some_and(|p| p.path.eq_ignore_ascii_case(path) || p.name == path.rsplit('\\').next().unwrap_or("").trim_end_matches(".lnk"))) }

    pub fn customize(&mut self) {
        self.close_pops(0);
        let (a, b) = self.tray_split();
        let mut v: Vec<MenuItem> = a.iter().map(|i| (i, true)).chain(b.iter().map(|i| (i, false))).map(|(i, on)| {
            let t = i.tip.lines().next().unwrap_or("").trim().to_string();
            MenuItem::new(if t.is_empty() { i.key.rsplit('\\').next().unwrap_or(&i.key) } else { &t }, Cmd::TrayShown(i.key.clone())).check(on)
        }).collect();
        if v.is_empty() { v.push(MenuItem::new("(No notification icons)", Cmd::None).off(true)); }
        let r = self.item_rect(0, Hit::Clock);
        let b = &self.bars[0].rect;
        let at = POINT { x: b.left + r.x as i32, y: b.top + r.y as i32 };
        self.open_menu(0, v, at, Hit::None);
    }

    pub fn exec(&mut self, c: Cmd) {
        if let Cmd::TrayShown(k) = &c {
            // Stays open so several icons can be ticked in a row.
            if self.cfg.shown.contains(k) { self.cfg.shown.retain(|x| x != k); } else { self.cfg.shown.push(k.clone()); }
            self.cfg.save();
            self.relayout();
            let shown = self.cfg.shown.clone();
            for p in &mut self.pops { if let PK::Menu(v, _) = &mut p.kind { for i in v { if let Cmd::TrayShown(k) = &i.cmd { i.checked = shown.contains(k); } } } }
            for i in 0..self.pops.len() { self.draw_pop(i); }
            return;
        }
        let bi = self.pops.first().map_or(0, |p| p.owner.0);
        self.close_pops(0);
        match c {
            Cmd::None | Cmd::TrayShown(_) => {}
            Cmd::Launch(f, a, v) => launch(&expand(&f), &a, &v),
            Cmd::Activate(h) => self.go(h),
            Cmd::Close(v) => for h in v { tasks::close(h); },
            Cmd::Show(v, k) => for h in v { unsafe { let _ = ShowWindowAsync(hwnd(h), SHOW_WINDOW_CMD(k)); } },
            Cmd::Pin(u, on) => self.pin(u, on),
            Cmd::PinPath(p) => self.pin_path(&p),
            Cmd::UnpinPath(p) => if let Some(u) = self.groups.iter().find(|g| g.pin.as_ref().is_some_and(|q| q.path.eq_ignore_ascii_case(&p) || q.name == p.rsplit('\\').next().unwrap_or("").trim_end_matches(".lnk"))).map(|g| g.uid) { self.pin(u, false) },
            Cmd::StartPin(p, on) => { self.cfg.start_pins.retain(|x| *x != p); if on { self.cfg.start_pins.push(p); } self.cfg.save(); }
            Cmd::Lock => { self.cfg.locked = !self.cfg.locked; self.cfg.save(); self.relayout(); }
            Cmd::Arrange(n, o) => self.arrange(n, o),
            Cmd::Undo => self.undo_arrange(),
            Cmd::Desktop => { shell::tray_command(shell::CMD_DESKTOP); self.desktop = !self.desktop; }
            Cmd::TaskManager => launch("taskmgr.exe", "", ""),
            Cmd::Properties(9) => self.customize(),
            Cmd::Properties(t) => self.open_dialog(bi, t),
            Cmd::Toolbar(k) if k == "peek" => { self.cfg.peek = !self.cfg.peek; self.cfg.save(); }
            Cmd::Toolbar(k) => { if self.cfg.toolbars.contains(&k) { self.cfg.toolbars.retain(|x| *x != k); } else { self.cfg.toolbars.push(k); } self.cfg.save(); self.relayout(); }
            Cmd::NewToolbar => pick_folder(id(self.ctl)),
            Cmd::SysCmd(h, k) => { if k == SC_MOVE || k == SC_SIZE { tasks::activate(h); } unsafe { let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(k as usize), LPARAM(0)); } }
            Cmd::Power(p) => power(p),
            Cmd::Locate(p) => { let t = load_link(&p).map(|l| l.target).filter(|t| !t.is_empty()).unwrap_or(p); launch("explorer.exe", &format!("/select,\"{t}\""), ""); }
            Cmd::Exit => unsafe { PostQuitMessage(0) },
        }
    }

    // ---------------------------------------------------------------- previews

    fn thumb_layout(&mut self, bi: usize, ws: &[Win]) -> (i32, i32, Vec<R>, bool) {
        let b = &self.bars[bi];
        let (s, v) = (b.s, b.edge.0.vertical());
        let (p, cw, ch) = (10.0 * s, 216.0 * s, 160.0 * s);
        let n = ws.len() as f32;
        let room = if v { b.mr.bottom - b.mr.top } else { b.mr.right - b.mr.left } as f32 - 40.0 * s;
        let list = n * if v { ch } else { cw } > room;
        let cells: Vec<R> = (0..ws.len()).map(|i| { let i = i as f32; if list { R::new(p, p + i * 28.0 * s, 260.0 * s, 28.0 * s) } else if v { R::new(p, p + i * ch, cw, ch) } else { R::new(p + i * cw, p, cw, ch) } }).map(|r| R::new(r.x.round(), r.y.round(), r.w.round(), r.h.round())).collect();
        let l = cells.last().copied().unwrap_or(R::new(0.0, 0.0, 1.0, 1.0));
        ((l.right() + p) as i32, (l.bottom() + p) as i32, cells, list)
    }
    pub fn open_thumbs(&mut self, bi: usize, hit: Hit, pinned: bool) {
        self.close_pops(0);
        let Hit::Task(u, h) = hit else { return };
        let Some(g) = self.group(u) else { return };
        let wins: Vec<Win> = self.shown_wins(g, &self.bars[bi]).into_iter().filter(|w| h == 0 || w.hwnd == h).collect();
        if wins.is_empty() { return; }
        let (w, ht, cells, list) = self.thumb_layout(bi, &wins);
        let s = self.bars[bi].s;
        let r = self.beside(bi, self.item_rect(bi, hit), w, ht, 1.0);
        let i = self.open_pop(PK::Thumbs(Thumbs { wins, cells, list, ids: vec![], close: false }), (bi, hit), r, s, false);
        self.pops[i].pinned = pinned;
        self.attach(i);
    }
    /// Live window pictures supplied by the desktop compositor.
    fn attach(&mut self, i: usize) {
        let (h, s) = (self.pops[i].h, self.pops[i].s);
        let PK::Thumbs(t) = &mut self.pops[i].kind else { return };
        unsafe {
            for x in t.ids.drain(..) { let _ = DwmUnregisterThumbnail(x); }
            if t.list { return; }
            for (w, r) in t.wins.iter().zip(&t.cells) {
                let Ok(x) = DwmRegisterThumbnail(h, hwnd(w.hwnd)) else { continue };
                let z = DwmQueryThumbnailSourceSize(x).unwrap_or(SIZE { cx: 200, cy: 120 });
                let (aw, ah) = (200.0 * s, 120.0 * s);
                let k = (aw / z.cx.max(1) as f32).min(ah / z.cy.max(1) as f32).min(1.0);
                let (tw, th) = (z.cx as f32 * k, z.cy as f32 * k);
                let (x0, y0) = (r.x + (r.w - tw) / 2.0, r.y + 30.0 * s + (ah - th) / 2.0);
                let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY, rcDestination: RECT { left: x0 as i32, top: y0 as i32, right: (x0 + tw) as i32, bottom: (y0 + th) as i32 }, opacity: 255, fVisible: true.into(), ..Default::default() };
                let _ = DwmUpdateThumbnailProperties(x, &p);
                t.ids.push(x);
            }
        }
    }
    pub fn sync_thumbs(&mut self) {
        let Some((bi, hit)) = self.pops.first().filter(|p| matches!(p.kind, PK::Thumbs(_))).map(|p| p.owner) else { return };
        let pinned = self.pops[0].pinned;
        self.open_thumbs(bi, hit, pinned);
    }

    // ---------------------------------------------------------------- flyouts

    pub fn open_jump(&mut self, bi: usize, u: u32) {
        self.close_pops(0);
        let Some(g) = self.group(u) else { return };
        let s = self.bars[bi].s;
        let ws: Vec<isize> = self.shown_wins(g, &self.bars[bi]).iter().map(|w| w.hwnd).collect();
        let (path, pinned) = (g.launch_path(), g.pin.is_some());
        let f = (theme::FRAME * s).round();
        let w = 266.0 * s;
        let row = |text: String, icon: String, cmd: Cmd| Row { text, icon, cmd, r: R::default(), header: false, sep: false };
        let mut v: Vec<Row> = jump::build(g.aumid().as_deref(), &g.exe()).into_iter().map(|e| match e {
            Entry::Header(t) => Row { header: true, ..row(t, String::new(), Cmd::None) },
            Entry::Separator => Row { sep: true, ..row(String::new(), String::new(), Cmd::None) },
            Entry::Link { title, path, args, icon, icon_index } => { let i = if icon.is_empty() { path.clone() } else { format!("{icon}|{icon_index}") }; row(title, i, Cmd::Launch(path, args, String::new())) }
            Entry::File { title, path } => row(title, path.clone(), Cmd::Launch(path, String::new(), String::new())),
        }).collect();
        let n = v.len();
        v.push(row(g.name(), path.clone(), Cmd::Launch(path, String::new(), String::new())));
        v.push(row(if pinned { "Unpin this program from taskbar" } else { "Pin this program to taskbar" }.into(), "@pin".into(), Cmd::Pin(u, !pinned)));
        if !ws.is_empty() { v.push(row(if ws.len() > 1 { "Close all windows" } else { "Close window" }.into(), "@close".into(), Cmd::Close(ws))); }
        let mut y = f + 4.0 * s;
        let limit = (self.bars[bi].mr.bottom - self.bars[bi].mr.top) as f32 * 0.85;
        for (i, r) in v.iter_mut().enumerate() {
            if i == n { y += if n > 0 { 10.0 * s } else { 2.0 * s }; }
            let h = if r.sep { 8.0 } else if r.header { 26.0 } else { 24.0 } * s;
            if i < n && y > limit { r.r = R::new(0.0, 0.0, 0.0, 0.0); continue; }
            r.r = R::new((f + 5.0 * s).round(), y.round(), (w - 2.0 * f - 10.0 * s).round(), h.round());
            y += h;
        }
        let h = y + 6.0 * s + f;
        let r = self.beside(bi, self.item_rect(bi, Hit::Task(u, 0)), w as i32, h as i32, 0.0);
        self.open_pop(PK::Jump(v), (bi, Hit::Task(u, 0)), r, s, true);
    }
    pub fn open_overflow(&mut self, bi: usize) {
        let v = self.tray_split().1;
        if v.is_empty() { return; }
        let s = self.bars[bi].s;
        let (f, c) = ((theme::FRAME * s).round(), 32.0 * s);
        let cols = ((v.len() as f32).sqrt().ceil() as usize).clamp(3, 8);
        let cells: Vec<(u64, R)> = v.iter().enumerate().map(|(i, t)| (hash(&t.key), R::new((f + 10.0 * s + (i % cols) as f32 * c).round(), (f + 10.0 * s + (i / cols) as f32 * c).round(), c.round(), c.round()))).collect();
        let w = (cols as f32 * c + 20.0 * s + 2.0 * f).max(120.0 * s);
        let h = v.len().div_ceil(cols) as f32 * c + 20.0 * s + 34.0 * s + 2.0 * f;
        let r = self.beside(bi, self.item_rect(bi, Hit::Chevron), w as i32, h as i32, 8.0);
        self.open_pop(PK::Overflow(cells), (bi, Hit::Chevron), r, s, true);
    }
    pub fn open_volume(&mut self, bi: usize) {
        let s = self.bars[bi].s;
        let r = self.beside(bi, self.item_rect(bi, Hit::Sys(Sys::Volume)), (92.0 * s) as i32, (262.0 * s) as i32, 8.0);
        self.open_pop(PK::Volume(false), (bi, Hit::Sys(Sys::Volume)), r, s, true);
    }
    pub fn open_clock(&mut self, bi: usize) {
        let s = self.bars[bi].s;
        let r = self.beside(bi, self.item_rect(bi, Hit::Clock), (368.0 * s) as i32, (272.0 * s) as i32, 8.0);
        self.open_pop(PK::Clock(0), (bi, Hit::Clock), r, s, true);
    }
    pub fn open_tool(&mut self, bi: usize, i: usize) {
        let Some(t) = self.cfg.toolbars.get(i).cloned() else { return };
        let r = self.item_rect(bi, Hit::Tool(i));
        let s = self.bars[bi].s;
        match t.as_str() {
            "tablet" => launch(&expand("%CommonProgramFiles%\\microsoft shared\\ink\\TabTip.exe"), "", ""),
            "address" => { let q = self.beside(bi, r, (340.0 * s) as i32, (44.0 * s) as i32, 4.0); self.open_pop(PK::Address(String::new()), (bi, Hit::Tool(i)), q, s, true); }
            _ => {
                let v = folder_items(&t);
                let b = self.bars[bi].rect;
                let at = match self.bars[bi].edge.0 { Edge::Bottom => POINT { x: b.left + r.x as i32, y: b.top - self.menu_size(&v, s).1 }, Edge::Top => POINT { x: b.left + r.x as i32, y: b.bottom }, Edge::Left => POINT { x: b.right, y: b.top + r.y as i32 }, Edge::Right => POINT { x: b.left - self.menu_size(&v, s).0, y: b.top + r.y as i32 } };
                self.open_menu(bi, v, at, Hit::Tool(i));
            }
        }
    }

    // ---------------------------------------------------------------- painting

    pub fn draw_pop(&mut self, i: usize) {
        if i >= self.pops.len() { return; }
        let col = self.color();
        let mut f = std::mem::replace(&mut self.fonts, Fonts::new());
        let p = &self.pops[i];
        let (s, hover) = (p.s, p.hover);
        let mut c = Canvas::new(p.w, p.ht);
        let l = theme::px(s);
        let mut glass = true;
        let small = (16.0 * s).round();
        let link = |f: &mut Fonts, c: &mut Canvas, t: &str, r: R, hot: bool| f.draw(c, t, r, 12.0 * s, false, if hot { p_rgb(0x3399FF) } else { p_rgb(0x0066CC) }, Align::Center);
        match &p.kind {
            PK::Start(m) => { c = m.paint(&mut f); glass = matches!(m.skin.opacity, Opacity::Alpha | Opacity::Glass); }
            PK::Sub(n) => if let PK::Start(m) = &self.pops[0].kind { if let Some(x) = m.subs.get(*n) { c = m.paint_sub(x, (p.child >= 0).then_some(p.child as usize), &mut f); glass = matches!(m.skin.sub_opacity, Opacity::Alpha | Opacity::Glass); } },
            PK::Menu(v, sc) => {
                glass = false;
                theme::menu_bg(&mut c, s);
                let mut y = 3.0 * s - *sc as f32;
                for (n, m) in v.iter().enumerate() {
                    let h = if m.sep { 7.0 } else { ROW } * s;
                    let r = R::new(3.0 * s, y.round(), p.w as f32 - 6.0 * s, h.round());
                    y += h;
                    if r.bottom() < 0.0 || r.y > p.ht as f32 { continue; }
                    if m.sep { let k = (r.y + r.h / 2.0).round(); c.rect(R::new(30.0 * s, k, r.right() - 30.0 * s, l), Fill::Solid(p_rgb(0xE0E0E0))); c.rect(R::new(30.0 * s, k + l, r.right() - 30.0 * s, l), Fill::Solid(p_white(1.0))); continue; }
                    if hover == n as i32 || p.child == n as i32 { if m.disabled { c.round(r, 2.5 * s, Fill::Solid(p_rgba(0xDDDDDD, 0.6))); } else { theme::selection(&mut c, r, s, false); } }
                    let ink = if m.disabled { p_rgb(0x8A8A8A) } else { p_black(1.0) };
                    if m.checked {
                        let q = R::new(r.x + l, r.y + l, r.h - 2.0 * l, r.h - 2.0 * l);
                        c.round(q, 2.0 * s, Fill::Solid(p_rgb(0xE6EFF4))); c.frame(q, 2.0 * s, Fill::Solid(p_rgb(0xAECFF7)), l);
                        let (x, y) = (q.x + q.w / 2.0, q.y + q.h / 2.0);
                        c.line((x - 3.5 * s, y), (x - 1.0 * s, y + 3.0 * s), p_rgb(0x0C12A1), 1.7 * s); c.line((x - 1.0 * s, y + 3.0 * s), (x + 4.0 * s, y - 3.5 * s), p_rgb(0x0C12A1), 1.7 * s);
                    }
                    if let Some(ic) = startdata::icon(&m.icon, small as i32) { c.icon(&ic, (r.x + 5.0 * s).round(), (r.y + (r.h - small) / 2.0).round(), small, 1.0); }
                    f.draw(&mut c, &m.text, R::new(36.0 * s, r.y, r.right() - 56.0 * s, r.h), 12.0 * s, m.bold, ink, Align::Left);
                    if !matches!(m.more, More::No) { let (x, y) = (r.right() - 12.0 * s, r.y + r.h / 2.0); c.path(poly(&[(x, y - 3.5 * s), (x + 3.5 * s, y), (x, y + 3.5 * s)]), Fill::Solid(ink)); }
                }
            }
            PK::Thumbs(t) => {
                theme::glass_popup(&mut c, s, col);
                for (n, (w, r)) in t.wins.iter().zip(&t.cells).enumerate() {
                    let hot = hover == n as i32;
                    theme::thumb_cell(&mut c, *r, s, hot, w.hwnd == self.active);
                    let th = if t.list { r.h } else { 26.0 * s };
                    if let Some(ic) = &w.icon { c.icon(ic, (r.x + 8.0 * s).round(), (r.y + (th - small) / 2.0 + s).round(), small, 1.0); }
                    theme::glass_text(&mut c, &mut f, &w.title, R::new(r.x + 30.0 * s, r.y + s, r.w - 54.0 * s, th), 12.0 * s, s, if hot { 1.0 } else { 0.0 }, Align::Left);
                    if hot { theme::close_button(&mut c, close_rect(r, s, t.list), s, t.close); }
                }
            }
            PK::Jump(v) => {
                let n = v.iter().position(|r| r.icon == "@pin").unwrap_or(1).saturating_sub(1);
                let r = theme::flyout(&mut c, s, col, if n > 0 { p.ht as f32 - (theme::FRAME * s).round() - v[n].r.y + 6.0 * s } else { 0.0 });
                let _ = r;
                for (n, m) in v.iter().enumerate() {
                    if m.r.h == 0.0 { continue; }
                    if m.sep { c.rect(R::new(m.r.x + 4.0 * s, (m.r.y + m.r.h / 2.0).round(), m.r.w - 8.0 * s, l), Fill::Solid(p_rgb(0xDDE3EA))); continue; }
                    if m.header {
                        f.draw(&mut c, &m.text, R::new(m.r.x + 6.0 * s, m.r.y + 4.0 * s, m.r.w - 8.0 * s, m.r.h - 4.0 * s), 12.0 * s, false, p_rgb(0x1E3287), Align::Left);
                        let x = m.r.x + 12.0 * s + f.measure(&m.text, 12.0 * s, false).0;
                        if x < m.r.right() { c.rect(R::new(x, (m.r.y + 15.0 * s).round(), m.r.right() - x, l), Fill::Solid(p_rgb(0xD5DFE9))); }
                        continue;
                    }
                    if hover == n as i32 { theme::selection(&mut c, m.r, s, false); }
                    let (x, y) = ((m.r.x + 7.0 * s).round(), (m.r.y + (m.r.h - small) / 2.0).round());
                    match m.icon.as_str() {
                        "@pin" => { let k = p_rgb(0x5B7DA3); c.line((x + 3.0 * s, y + 13.0 * s), (x + 7.0 * s, y + 9.0 * s), k, 1.5 * s); c.path(poly(&[(x + 9.0 * s, y + 2.0 * s), (x + 14.0 * s, y + 7.0 * s), (x + 11.0 * s, y + 8.0 * s), (x + 9.0 * s, y + 12.0 * s), (x + 4.0 * s, y + 7.0 * s), (x + 8.0 * s, y + 5.0 * s)]), Fill::Solid(k)); }
                        "@close" => { let k = p_rgb(0xC0392B); c.line((x + 4.0 * s, y + 4.0 * s), (x + 12.0 * s, y + 12.0 * s), k, 2.2 * s); c.line((x + 12.0 * s, y + 4.0 * s), (x + 4.0 * s, y + 12.0 * s), k, 2.2 * s); }
                        ic => if let Some(ic) = startdata::icon(ic, small as i32) { c.icon(&ic, x, y, small, 1.0); }
                    }
                    f.draw(&mut c, &m.text, R::new(m.r.x + 30.0 * s, m.r.y, m.r.w - 36.0 * s, m.r.h), 12.0 * s, false, p_black(1.0), Align::Left);
                }
            }
            PK::Overflow(v) => {
                let r = theme::flyout(&mut c, s, col, 34.0 * s);
                let icons = tray::ICONS.lock().unwrap();
                for (n, (k, q)) in v.iter().enumerate() {
                    if hover == n as i32 { theme::selection(&mut c, q.inset(2.0 * s), s, false); }
                    if let Some(ic) = icons.iter().find(|i| hash(&i.key) == *k).and_then(|i| i.icon.clone()) { let dark = if look() == 2 { None } else { ic.on_white() }; c.icon(dark.as_ref().unwrap_or(&ic), (q.x + (q.w - small) / 2.0).round(), (q.y + (q.h - small) / 2.0).round(), small, 1.0); }
                }
                link(&mut f, &mut c, "Customize...", R::new(r.x, r.bottom() - 34.0 * s, r.w, 34.0 * s), hover == 1000);
            }
            PK::Volume(_) => {
                let r = theme::flyout(&mut c, s, col, 34.0 * s);
                let t = track(p.w as f32, s);
                theme::sys_icon(&mut c, Sys::Volume, r.x + r.w / 2.0 - 12.0 * s, r.y + 12.0 * s, 1.5 * s, &SysState { muted: false, audio: true, ..self.sys }, p_rgb(0x5A6B7C));
                c.rect(R::new(r.x + 8.0 * s, r.y + 46.0 * s, r.w - 16.0 * s, l), Fill::Solid(p_rgb(0xDDE3EA)));
                let q = R::new((t.x + t.w / 2.0 - 2.0 * s).round(), t.y, (4.0 * s).round(), t.h);
                c.rect(q, Fill::Solid(p_rgb(0xE7EAEA))); c.frame(q, 0.0, Fill::Solid(p_rgb(0xB0B7BD)), l);
                let y = (t.bottom() - t.h * self.sys.volume).round();
                c.rect(R::new(q.x + l, y, q.w - 2.0 * l, q.bottom() - y - l), Fill::Solid(p_rgb(0x4AA5DE)));
                for k in 0..11 { let yy = (t.y + t.h * k as f32 / 10.0).round(); c.rect(R::new(q.right() + 9.0 * s, yy, 4.0 * s, l), Fill::Solid(p_rgb(0xB0B7BD))); }
                let k = R::new((t.x + t.w / 2.0 - 10.0 * s).round(), (y - 5.0 * s).round(), (20.0 * s).round(), (10.0 * s).round());
                let hot = hover == 1 || p.down;
                c.round(k, 2.0 * s, Fill::V(k.y, k.bottom(), &if hot { [(0.0, p_rgb(0xEAF6FD)), (1.0, p_rgb(0xA7D9F5))] } else { [(0.0, p_rgb(0xF6F6F6)), (1.0, p_rgb(0xCFCFCF))] }));
                c.frame(k, 2.0 * s, Fill::Solid(p_rgb(if hot { 0x3C7FB1 } else { 0x707070 })), l);
                let m = mute_rect(p.w as f32, s);
                if hover == 2 { theme::selection(&mut c, m, s, false); }
                theme::sys_icon(&mut c, Sys::Volume, (m.x + (m.w - small) / 2.0).round(), (m.y + (m.h - small) / 2.0).round(), s, &self.sys, p_rgb(0x33517A));
                link(&mut f, &mut c, "Mixer", R::new(r.x, r.bottom() - 34.0 * s, r.w, 34.0 * s), hover == 3);
            }
            PK::Clock(off) => {
                let r = theme::flyout(&mut c, s, col, 38.0 * s);
                let t = unsafe { GetLocalTime() };
                f.draw(&mut c, &date_text(true, PCWSTR::null()), R::new(r.x, r.y + 8.0 * s, r.w, 20.0 * s), 12.0 * s, false, p_rgb(0x1E3287), Align::Center);
                let (y, m, today) = month(*off);
                let title = format!("{} {y}", month_name(m));
                f.draw(&mut c, &title, R::new(r.x + 10.0 * s, r.y + 38.0 * s, 196.0 * s, 20.0 * s), 12.0 * s, false, p_black(1.0), Align::Center);
                for (d, x) in [(-1.0, 22.0), (1.0, 194.0)] { let (x, yy) = (r.x + x * s, r.y + 48.0 * s); let hot = hover == if d < 0.0 { 1 } else { 2 }; c.path(poly(&[(x - 3.0 * s * d, yy - 5.0 * s), (x + 3.0 * s * d, yy), (x - 3.0 * s * d, yy + 5.0 * s)]), Fill::Solid(p_rgb(if hot { 0x3399FF } else { 0x444444 }))); }
                let first = first_day();
                let (cw, ch, x0, y0) = (28.0 * s, 17.0 * s, r.x + 10.0 * s, r.y + 62.0 * s);
                for d in 0..7 { f.draw(&mut c, &day_name((d + first) % 7), R::new(x0 + d as f32 * cw, y0, cw, ch), 11.0 * s, false, p_rgb(0x555555), Align::Center); }
                c.rect(R::new(x0, (y0 + ch).round(), cw * 7.0, l), Fill::Solid(p_rgb(0xD5DFE9)));
                let lead = (weekday(y, m, 1) - first).rem_euclid(7);
                let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                for k in 0..42 {
                    let d = k - lead + 1;
                    let q = R::new((x0 + (k % 7) as f32 * cw).round(), (y0 + ch * (1 + k / 7) as f32 + 3.0 * s).round(), cw.round(), ch.round());
                    let (t, dim) = if d < 1 { (days_in(py, pm) + d, true) } else if d > days_in(y, m) { (d - days_in(y, m), true) } else { (d, false) };
                    if !dim && d == today { theme::selection(&mut c, q, s, true); }
                    f.draw(&mut c, &t.to_string(), q, 12.0 * s, false, if dim { p_rgb(0xA5A5A5) } else { p_black(1.0) }, Align::Center);
                }
                let (cx, cy, rad) = (r.x + 282.0 * s, r.y + 104.0 * s, 60.0 * s);
                theme::analog_clock(&mut c, cx, cy, rad, (t.wHour % 12) as f32 + t.wMinute as f32 / 60.0, t.wMinute as f32 + t.wSecond as f32 / 60.0, t.wSecond as f32);
                f.draw(&mut c, &clock_time(), R::new(cx - 70.0 * s, cy + rad + 8.0 * s, 140.0 * s, 20.0 * s), 12.0 * s, false, p_black(1.0), Align::Center);
                link(&mut f, &mut c, "Change date and time settings...", R::new(r.x, r.bottom() - 38.0 * s, r.w, 38.0 * s), hover == 3);
            }
            PK::Address(t) => {
                let r = theme::flyout(&mut c, s, col, 0.0);
                let w = f.measure(t, 12.0 * s, false).0;
                let q = R::new(r.x + 6.0 * s, r.y, r.w - 12.0 * s, r.h);
                let off = (w + 4.0 * s - q.w).max(0.0);
                c.bounds = Some([q.x as i32, q.y as i32, q.right() as i32, q.bottom() as i32]);
                f.draw(&mut c, t, R::new(q.x - off, q.y, w + 20.0, q.h), 12.0 * s, false, p_black(1.0), Align::Left);
                c.bounds = None;
                c.rect(R::new((q.x + w - off + s).round(), q.y + 6.0 * s, l, q.h - 12.0 * s), Fill::Solid(p_black(1.0)));
            }
        }
        self.fonts = f;
        let p = &mut self.pops[i];
        present(p.h, &c.pm, p.x, p.y, 255);
        // The blur fills whole rectangles whatever the window region, so its sheet sits just inside the rounded outline.
        let inset = (3.0 * s).ceil() as i32;
        let top = if let PK::Start(m) = &p.kind { m.top } else { 0 };
        let at = (p.x + inset, p.y + top + inset, p.w - 2 * inset, p.ht - top - 2 * inset);
        if glass && p.shaped != at {
            p.shaped = at;
            unsafe {
                if p.back.is_invalid() { p.back = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("Oxide7Glass"), None, WS_POPUP, at.0, at.1, at.2, at.3, None, None, Some(inst()), None).unwrap_or_default(); shell::set_blur(p.back, true); shell::no_peek(p.back); }
                let _ = SetWindowPos(p.back, Some(p.h), at.0, at.1, at.2, at.3, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }

    // ---------------------------------------------------------------- input

    fn pop_hit(&self, i: usize, x: f32, y: f32) -> i32 {
        let p = &self.pops[i];
        let s = p.s;
        let r = R::new(0.0, 0.0, p.w as f32, p.ht as f32).inset((theme::FRAME * s).round());
        match &p.kind {
            PK::Menu(v, sc) => { let mut t = 3.0 * s - *sc as f32; for (n, m) in v.iter().enumerate() { let h = if m.sep { 7.0 } else { ROW } * s; if y >= t && y < t + h { return if m.sep { -1 } else { n as i32 }; } t += h; } -1 }
            PK::Thumbs(t) => t.cells.iter().position(|c| c.has(x, y)).map_or(-1, |n| n as i32),
            PK::Jump(v) => v.iter().position(|m| !m.sep && !m.header && m.r.has(x, y)).map_or(-1, |n| n as i32),
            PK::Overflow(v) => if y > r.bottom() - 34.0 * s { 1000 } else { v.iter().position(|c| c.1.has(x, y)).map_or(-1, |n| n as i32) },
            PK::Volume(_) => if y > r.bottom() - 34.0 * s { 3 } else if mute_rect(p.w as f32, s).has(x, y) { 2 } else if track(p.w as f32, s).inset(-8.0 * s).has(x, y) { 1 } else { -1 },
            PK::Clock(_) => if y > r.bottom() - 38.0 * s { 3 } else if (y - r.y - 48.0 * s).abs() < 12.0 * s { if x < r.x + 40.0 * s { 1 } else if (x - r.x - 194.0 * s).abs() < 16.0 * s { 2 } else { -1 } } else { -1 },
            PK::Sub(n) => match &self.pops[0].kind { PK::Start(m) => m.subs.get(*n).and_then(|b| b.items.iter().position(|q| q.mk != MK::Sep && !q.empty && (y as i32 + b.scroll) >= q.r[1] && (y as i32 + b.scroll) < q.r[3])).map_or(-1, |n| n as i32), _ => -1 },
            PK::Start(m) => m.hit(x as i32, y as i32).map_or(-1, |h| h.0 as i32),
            PK::Address(_) => -1,
        }
    }
    pub fn pop_mouse(&mut self, i: usize, m: u32, x: i32, y: i32, wheel: i32) {
        let (px, py) = (self.pops[i].x + x, self.pops[i].y + y);
        self.fake = POINT { x: px, y: py };
        let at = self.fake;
        let h = self.pop_hit(i, x as f32, y as f32);
        let s = self.pops[i].s;
        let left = m == WM_LBUTTONUP;
        // Volume knob follows the mouse while held
        if let PK::Volume(_) = self.pops[i].kind {
            if m == WM_LBUTTONDOWN && h == 1 { self.pops[i].down = true; unsafe { SetCapture(self.pops[i].h); } }
            if self.pops[i].down && matches!(m, WM_MOUSEMOVE | WM_LBUTTONDOWN) { let t = track(self.pops[i].w as f32, s); let v = ((t.bottom() - y as f32) / t.h).clamp(0.0, 1.0); self.sys.volume = v; sys::set_volume(v); if self.sys.muted { self.sys.muted = false; sys::set_mute(false); } self.draw_pop(i); self.dirty(); self.flush(); return; }
            if left && self.pops[i].down { self.pops[i].down = false; unsafe { let _ = ReleaseCapture(); } self.draw_pop(i); return; }
            if m == WM_MOUSEWHEEL { let v = (self.sys.volume + wheel as f32 / 120.0 * 0.02).clamp(0.0, 1.0); self.sys.volume = v; sys::set_volume(v); self.draw_pop(i); self.dirty(); self.flush(); return; }
        }
        let start = matches!(self.pops[i].kind, PK::Start(_));
        let mut arrow = false;
        if let PK::Start(k) = &mut self.pops[i].kind {
            arrow = k.hit(x, y).is_some_and(|h| h.1);
            // Dragging the scroll bar of the program list
            let bar = k.mode == Mode::Programs && k.tree_full > k.tree[3] - k.tree[1] && x >= k.tree[2] - k.bar_w() && x < k.tree[2] && y - k.top >= k.tree[1] && y - k.top < k.tree[3];
            let vis = k.tree[3] - k.tree[1];
            if m == WM_LBUTTONDOWN && bar { self.pops[i].down = true; unsafe { SetCapture(self.pops[i].h); } }
            let down = self.pops[i].down;
            if let PK::Start(k) = &self.pops[i].kind { if down && matches!(m, WM_LBUTTONDOWN | WM_MOUSEMOVE) { let v = (y - k.top - k.tree[1] - k.thumb().1 / 2) * (k.tree_full - vis) / (vis - k.thumb().1).max(1); return self.start_mode(|k| k.scroll = v); } }
            if left && down { self.pops[i].down = false; unsafe { let _ = ReleaseCapture(); } return; }
        }
        match m {
            WM_MOUSEMOVE => {
                let mut ch = h != self.pops[i].hover;
                let close = if let PK::Thumbs(t) = &mut self.pops[i].kind { let k = h >= 0 && close_rect(&t.cells[h as usize], s, t.list).inset(-2.0 * s).has(x as f32, y as f32); let c = k != t.close; t.close = k; c } else { false };
                if start && self.pops[i].mouse == (x as f32, y as f32) { return; }
                if let PK::Start(k) = &mut self.pops[i].kind {
                    ch |= k.hover_arrow != arrow;
                    // Keep the keyboard's choice until the mouse really points at something.
                    if h >= 0 || k.mode != Mode::Search { k.hover = (h >= 0).then_some(h as usize); k.hover_arrow = arrow; }
                }
                self.pops[i].mouse = (x as f32, y as f32);
                if h != self.pops[i].hover { self.pops[i].since = Instant::now(); self.pops[i].hover = h; if let PK::Sub(n) = self.pops[i].kind { if let Some(m) = self.top_kind_start() { if let Some(b) = m.subs.get_mut(n) { b.hover = (h >= 0).then_some(h as usize); } } } if let PK::Thumbs(_) = self.pops[i].kind { if h < 0 { self.set_peek(0); } } }
                if let PK::Overflow(v) = &self.pops[i].kind { if let Some(k) = v.get(h.max(0) as usize).filter(|_| h >= 0).map(|c| c.0) { if let Some(t) = icon_by(k) { tray::mouse(&t, None, false, false, at); } } }
                if ch || close { self.draw_pop(i); }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if i + 1 < self.pops.len() && !matches!(self.pops[i + 1].kind, PK::Sub(_)) { self.close_pops(i + 1); }
                self.pops[i].down = false;
                if let PK::Start(k) = &mut self.pops[i].kind { k.pressed = true; self.draw_pop(i); }
                if let PK::Overflow(v) = &self.pops[i].kind { if let Some(k) = v.get(h.max(0) as usize).filter(|_| h >= 0).map(|c| c.0) { if let Some(t) = icon_by(k) { tray::mouse(&t, Some(if m == WM_RBUTTONDOWN { tray::Btn::Right } else { tray::Btn::Left }), true, m == WM_LBUTTONDBLCLK, at); } } }
            }
            WM_MOUSEWHEEL => { let ht = self.pops[i].ht; match &mut self.pops[i].kind {
                PK::Start(k) if k.mode == Mode::Programs => { let d = k.skin.items[&crate::skin::It::Tree].h * 3 * wheel / 120; self.start_mode(|k| k.scroll -= d); }
                PK::Menu(v, sc) => { let full = v.iter().map(|i| if i.sep { 7.0 } else { ROW }).sum::<f32>() * s + 6.0 * s; let max = (full as i32 - ht).max(0); *sc = (*sc - wheel * 66 / 120).clamp(0, max); self.draw_pop(i); }
                PK::Sub(n) => { let n = *n; if let Some(m) = self.top_kind_start() { let b = &mut m.subs[n]; b.scroll = (b.scroll - wheel * 66 / 120).clamp(0, (b.full - b.h).max(0)); } self.draw_pop(i); }
                PK::Clock(o) => { *o -= wheel.signum(); self.draw_pop(i); }
                _ => {}
            } },
            WM_MBUTTONUP => if let PK::Thumbs(t) = &self.pops[i].kind { if h >= 0 { tasks::close(t.wins[h as usize].hwnd); } },
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let PK::Start(k) = &mut self.pops[i].kind { k.pressed = false; }
                if h < 0 { if start && !left { self.open_menu(self.pops[i].owner.0, vec![MenuItem::new("Properties", Cmd::Properties(1))], at, Hit::None); } return; }
                self.pop_click(i, h as usize, left, arrow, at);
            }
            _ => {}
        }
    }
    fn pop_click(&mut self, i: usize, h: usize, left: bool, arrow: bool, at: POINT) {
        let bi = self.pops[i].owner.0;
        match &mut self.pops[i].kind {
            PK::Start(m) => {
                let it = m.items[h].clone();
                if !left { return self.item_menu(bi, &it, at); }
                if it.mk == MK::Search { return self.start_query(String::new()); }
                if arrow {
                    if it.mk == MK::Shutdown { if self.pops.len() > 1 { return self.close_pops(1); } return self.open_sub(0, h, &startmenu::power_entries(false)); }
                    return self.start_jump(&it);
                }
                self.act(it.act, 0, h);
            }
            PK::Sub(n) => { let n = *n; let it = match &self.pops[0].kind { PK::Start(m) => m.subs[n].items[h].clone(), _ => return }; if left { self.act(it.act, n + 1, h); } else { self.item_menu(bi, &it, at); } }
            PK::Menu(v, _) => { let m = v[h].clone(); if m.disabled { return; } if !matches!(m.more, More::No) { if let More::Folder(p) = &m.more { if left && self.pops[i].child == h as i32 { let p = p.clone(); self.close_pops(0); return launch(&p, "", ""); } } return self.open_child(i, h); } self.exec(m.cmd); }
            PK::Thumbs(t) => { let (w, c) = (t.wins[h].hwnd, t.close); if c && left { tasks::close(w); } else if left { self.exec(Cmd::Activate(w)); } else { let Hit::Task(u, _) = self.pops[i].owner.1 else { return }; self.close_pops(0); self.window_menu(bi, u, w, at); } }
            PK::Jump(v) => { let c = v[h].cmd.clone(); if left { self.exec(c); } }
            PK::Overflow(v) => { if h == 1000 { return self.customize(); } if let Some(t) = icon_by(v[h].0) { tray::mouse(&t, Some(if left { tray::Btn::Left } else { tray::Btn::Right }), false, false, at); } }
            PK::Volume(_) => match h { 2 => { let m = !self.sys.muted; self.sys.muted = m; sys::set_mute(m); self.draw_pop(i); } 3 => { self.close_pops(0); launch("sndvol.exe", "", ""); } _ => {} },
            PK::Clock(o) => match h { 1 => { *o -= 1; self.draw_pop(i); } 2 => { *o += 1; self.draw_pop(i); } 3 => self.exec(Cmd::Launch("control.exe".into(), "timedate.cpl".into(), String::new())), _ => {} },
            PK::Address(_) => {}
        }
    }
    fn item_menu(&mut self, bi: usize, it: &MItem, at: POINT) {
        let Act::Run { path, .. } = &it.act else { return };
        let v = file_menu(&self.cfg, path, self.pinned(path));
        while matches!(self.pops.last().map(|p| &p.kind), Some(PK::Menu(..))) { let n = self.pops.len() - 1; self.close_pops(n); }
        self.open_menu(bi, v, at, Hit::None);
    }
    fn start_jump(&mut self, it: &MItem) {
        let Act::Run { path, .. } = &it.act else { return };
        let path = path.clone();
        let v = startdata::JUMPS.lock().unwrap().get(&path).cloned().unwrap_or_default();
        self.start_mode(move |m| if m.mode == Mode::Jump(path.clone()) { m.mode = Mode::Normal } else { m.jump = v; m.mode = Mode::Jump(path) });
    }
    fn start_query(&mut self, q: String) {
        self.close_pops(1);
        let mut f = std::mem::replace(&mut self.fonts, Fonts::new());
        if let Some(m) = self.top_kind_start() { m.set_query(q, &mut f); }
        self.fonts = f;
        self.start_resized();
    }

    pub fn pop_char(&mut self, ch: char) {
        if self.pops.iter().any(|p| matches!(p.kind, PK::Menu(..))) { return; }
        match self.pops.first_mut().map(|p| &mut p.kind) {
            Some(PK::Start(m)) => { let mut q = m.query.clone(); if ch == '\u{8}' { q.pop(); } else if ch >= ' ' && ch != '\u{7f}' { q.push(ch); } else { return; } self.start_query(q); }
            Some(PK::Address(t)) => { if ch == '\u{8}' { t.pop(); } else if ch >= ' ' && ch != '\u{7f}' { t.push(ch); } self.draw_pop(0); }
            _ => {}
        }
    }
    pub fn pop_key(&mut self, k: VIRTUAL_KEY) {
        let Some(last) = self.pops.len().checked_sub(1) else { return };
        if let PK::Menu(v, _) = &self.pops[last].kind {
            let n = v.len() as i32;
            let step = |mut h: i32, d: i32| { for _ in 0..n { h = (h + d).rem_euclid(n); if !v[h as usize].sep { break; } } h };
            match k {
                VK_DOWN => self.pops[last].hover = step(self.pops[last].hover, 1),
                VK_UP => self.pops[last].hover = step(if self.pops[last].hover < 0 { 0 } else { self.pops[last].hover }, -1),
                VK_RETURN | VK_RIGHT => { let h = self.pops[last].hover; if h >= 0 { if k == VK_RETURN || !matches!(v[h as usize].more, More::No) { self.pop_click(last, h as usize, true, false, POINT::default()); if let Some(p) = self.pops.get_mut(last + 1) { p.hover = 0; } } } return self.draw_pop(last + 1); }
                VK_ESCAPE | VK_LEFT => { if k == VK_ESCAPE || last > 0 { self.close_pops(last); } return; }
                _ => return,
            }
            self.pops[last].since = Instant::now();
            return self.draw_pop(last);
        }
        if let PK::Sub(n) = self.pops[last].kind {
            let PK::Start(m) = &mut self.pops[0].kind else { return };
            let b = &mut m.subs[n];
            let c = b.items.len() as i32;
            let mut h = b.hover.map_or(if k == VK_UP { 0 } else { -1 }, |h| h as i32);
            match k {
                VK_DOWN | VK_UP => { for _ in 0..c { h = (h + if k == VK_DOWN { 1 } else { -1 }).rem_euclid(c); if b.items[h as usize].mk != MK::Sep { break; } } b.hover = Some(h as usize); let r = b.items[h as usize].r; if r[1] < b.scroll { b.scroll = r[1]; } if r[3] > b.scroll + b.h { b.scroll = r[3] - b.h; } self.pops[last].hover = h; self.pops[last].since = Instant::now(); }
                VK_RETURN | VK_RIGHT if h >= 0 => { let a = b.items[h as usize].act.clone(); if k == VK_RETURN || matches!(a, Act::Sub(_)) { return self.act(a, n + 1, h as usize); } if let Some(v) = startmenu::cascade(&a) { return self.open_sub(n + 1, h as usize, &v); } }
                VK_LEFT | VK_ESCAPE => return self.close_pops(last),
                _ => return,
            }
            return self.draw_pop(last);
        }
        let hover0 = self.pops[0].hover;
        match &mut self.pops[0].kind {
            PK::Start(m) => {
                let it = m.hover.and_then(|h| m.items.get(h)).cloned();
                match k {
                    VK_ESCAPE => { if !m.query.is_empty() { return self.start_query(String::new()); } if m.mode != Mode::Normal { return self.start_mode(|m| m.mode = Mode::Normal); } self.close_pops(0); }
                    VK_DOWN | VK_TAB => { m.step(1); let s = m.scroll; self.start_mode(|m| m.scroll = s); }
                    VK_UP => { m.step(-1); let s = m.scroll; self.start_mode(|m| m.scroll = s); }
                    VK_LEFT | VK_RIGHT => {
                        if let (Some(h), Some(v), VK_RIGHT) = (m.hover, it.as_ref().filter(|_| k == VK_RIGHT).and_then(|i| startmenu::cascade(&i.act)), k) { return self.open_sub(0, h, &v); }
                        if let (Some(MK::Tree { folder: true, open }), Some(i)) = (it.as_ref().map(|i| i.mk), &it) { if open != (k == VK_RIGHT) { let a = i.act.clone(); return self.act(a, 0, 0); } }
                        m.other_column();
                        self.draw_pop(0);
                    }
                    VK_RETURN => if let (Some(i), Some(h)) = (it, m.hover) { self.act(i.act, 0, h); },
                    VK_DELETE => self.start_query(String::new()),
                    _ => {}
                }
            }
            PK::Address(t) => match k { VK_RETURN => { let t = t.trim().to_string(); self.close_pops(0); if !t.is_empty() { open_address(&t); } } VK_ESCAPE => self.close_pops(0), _ => {} },
            PK::Jump(v) => {
                let n = v.len() as i32;
                let mut h = hover0;
                match k {
                    VK_DOWN | VK_UP => { for _ in 0..n { h = (h + if k == VK_DOWN { 1 } else { -1 }).rem_euclid(n); let r = &v[h as usize]; if !r.sep && !r.header && r.r.h > 0.0 { break; } } self.pops[0].hover = h; self.draw_pop(0); }
                    VK_RETURN if h >= 0 => { let c = v[h as usize].cmd.clone(); self.exec(c); }
                    VK_ESCAPE => self.close_pops(0),
                    _ => {}
                }
            }
            PK::Volume(_) if matches!(k, VK_UP | VK_DOWN) => { let v = (self.sys.volume + if k == VK_UP { 0.02 } else { -0.02 }).clamp(0.0, 1.0); self.sys.volume = v; sys::set_volume(v); self.draw_pop(0); }
            _ => if k == VK_ESCAPE { self.close_pops(0); }
        }
    }

    /// Hover behavior: cascades opening, previews closing, Aero Peek.
    pub fn pops_tick(&mut self, cur: POINT) {
        if self.pops.is_empty() { return; }
        for i in 0..self.pops.len() {
            let p = &self.pops[i];
            let r = RECT { left: p.x, top: p.y, right: p.x + p.w, bottom: p.y + p.ht };
            if !inside(&r, cur) && p.hover >= 0 && !p.down && matches!(p.kind, PK::Thumbs(_) | PK::Overflow(_) | PK::Volume(_) | PK::Clock(_)) { self.pops[i].hover = -1; if matches!(self.pops[i].kind, PK::Thumbs(_)) { self.set_peek(0); } self.draw_pop(i); }
        }
        if let PK::Thumbs(t) = &self.pops[0].kind {
            let p = &self.pops[0];
            let b = &self.bars[p.owner.0];
            let g = (12.0 * p.s) as i32;
            let r = RECT { left: p.x - g, top: p.y - g, right: p.x + p.w + g, bottom: p.y + p.ht + g };
            let keep = inside(&r, cur) || b.hover == p.owner.1;
            let peek = (self.cfg.peek && p.hover >= 0 && !t.close && p.since.elapsed().as_millis() > 500).then(|| t.wins[p.hover as usize].hwnd);
            if keep { self.pops[0].away = None; if let Some(h) = peek { self.set_peek(h); } }
            else { let a = *self.pops[0].away.get_or_insert(Instant::now()); if a.elapsed().as_millis() > 350 { self.close_pops(0); } }
            return;
        }
        for i in 0..self.pops.len() {
            let p = &self.pops[i];
            let ms = p.since.elapsed().as_millis();
            if p.hover < 0 || ms < 350 || p.child == p.hover { continue; }
            let h = p.hover as usize;
            match &p.kind {
                PK::Menu(v, _) => { if !matches!(v[h].more, More::No) && !v[h].disabled { return self.open_child(i, h); } if p.child >= 0 { return self.close_child(i); } }
                PK::Start(m) => {
                    let menu = matches!(self.pops.last().map(|p| &p.kind), Some(PK::Menu(..)));
                    // Resting on a program with a jump list shows it on the right; any other program puts the places back.
                    if let (true, false, Some(it)) = (p.mouse.0 >= 0.0 && matches!(m.mode, Mode::Normal | Mode::Jump(_)), menu, m.items.get(h).filter(|i| i.col == 0 && matches!(i.mk, MK::Item | MK::Programs))) {
                        let open = matches!(&m.mode, Mode::Jump(j) if *j == it.icon);
                        if it.split && !open { let it = it.clone(); return self.start_jump(&it); }
                        if !it.split && m.mode != Mode::Normal { return self.start_mode(|m| m.mode = Mode::Normal); }
                    }
                    if m.query.is_empty() && p.mouse.0 >= 0.0 { match m.items.get(h) {
                        Some(MItem { act: a @ (Act::Sub(_) | Act::Folder(_)), .. }) if !menu => { let v = startmenu::cascade(a).unwrap_or_default(); return self.open_sub(0, h, &v); }
                        _ if p.child >= 0 && !matches!(self.pops.last().map(|p| &p.kind), Some(PK::Menu(..))) && m.items.get(h).is_some_and(|i| i.mk != MK::Shutdown) => return self.close_child(0),
                        _ => {}
                    } }
                }
                PK::Sub(n) => { let PK::Start(m) = &self.pops[0].kind else { return }; if let Some(v) = m.subs[*n].items.get(h).and_then(|i| startmenu::cascade(&i.act)) { return self.open_sub(n + 1, h, &v); } if p.child >= 0 { return self.close_child(i); } }
                _ => {}
            }
        }
    }
    fn close_child(&mut self, i: usize) { self.close_pops(i + 1); self.draw_pop(i); }
}

fn icon_by(k: u64) -> Option<tray::TrayIcon> { tray::ICONS.lock().unwrap().iter().find(|i| hash(&i.key) == k).cloned() }
fn close_rect(r: &R, s: f32, list: bool) -> R { let d = (16.0 * s).round(); R::new((r.right() - d - 6.0 * s).round(), (r.y + if list { (r.h - d) / 2.0 } else { 6.0 * s }).round(), d, d) }
fn track(w: f32, s: f32) -> R { R::new(w / 2.0 - 10.0 * s, (8.0 + 60.0) * s, 20.0 * s, 104.0 * s) }
fn mute_rect(w: f32, s: f32) -> R { R::new((w / 2.0 - 14.0 * s).round(), (184.0 * s).round(), (28.0 * s).round(), (26.0 * s).round()) }
fn locale(k: u32) -> String { unsafe { let mut b = [0u16; 80]; GetLocaleInfoEx(PCWSTR::null(), k, Some(&mut b)); from_w(&b) } }
/// Sunday is 0; Windows counts from Monday.
fn first_day() -> i32 { (locale(0x100C).parse::<i32>().unwrap_or(6) + 1) % 7 }
fn day_name(d: i32) -> String { locale(0x0060 + ((d + 6) % 7) as u32) }
fn month_name(m: i32) -> String { locale(0x0038 + m as u32 - 1) }

fn open_address(t: &str) {
    let t = expand(t);
    if std::path::Path::new(&t).exists() || t.contains("://") || t.starts_with("shell:") || t.starts_with("\\\\") { return launch(&t, "", ""); }
    let (a, b) = t.split_once(' ').unwrap_or((&t, ""));
    if b.is_empty() && a.contains('.') && !a.to_lowercase().ends_with(".exe") && !a.contains('\\') { return launch(&format!("https://{a}"), "", ""); }
    launch(a, b, "");
}
fn power(p: Power) {
    match p {
        Power::Shutdown => launch("shutdown.exe", "/s /t 0", ""),
        Power::Restart => launch("shutdown.exe", "/r /t 0", ""),
        Power::Hibernate => launch("shutdown.exe", "/h", ""),
        Power::LogOff => launch("shutdown.exe", "/l", ""),
        Power::Switch => launch("tsdiscon.exe", "", ""),
        Power::Lock => launch("rundll32.exe", "user32.dll,LockWorkStation", ""),
        Power::Sleep => { std::thread::spawn(|| unsafe { let _ = windows::Win32::System::Power::SetSuspendState(false, false, false); }); }
    }
}
fn file_menu(cfg: &Config, path: &str, pinned: bool) -> Vec<MenuItem> {
    let run = |v: &str| Cmd::Launch(path.into(), String::new(), v.into());
    let mut v = vec![MenuItem::new("Open", run("")).bold()];
    let real = std::path::Path::new(path).is_file();
    if real { v.extend([MenuItem::new("Run as administrator", run("runas")), MenuItem::new("Open file location", Cmd::Locate(path.into()))]); }
    v.push(MenuItem::sep());
    if real || path.starts_with("shell:AppsFolder") {
        v.push(if pinned { MenuItem::new("Unpin from Taskbar", Cmd::UnpinPath(path.into())) } else { MenuItem::new("Pin to Taskbar", Cmd::PinPath(path.into())) });
        let on = cfg.start_pins.iter().any(|p| p == path);
        v.push(MenuItem::new(if on { "Unpin from Start Menu" } else { "Pin to Start Menu" }, Cmd::StartPin(path.into(), !on)));
        v.push(MenuItem::sep());
    }
    v.push(MenuItem::new("Properties", run("properties")));
    v
}
/// Folder contents as a cascading menu, for the Desktop, Links and custom toolbars.
fn folder_items(t: &str) -> Vec<MenuItem> {
    let env = |n: &str| std::env::var(n).unwrap_or_default();
    let known = |g: &GUID| unsafe { SHGetKnownFolderPath(g, KF_FLAG_DEFAULT, None).ok().map(take) };
    let dirs: Vec<String> = match t { "desktop" => [known(&FOLDERID_Desktop), known(&FOLDERID_PublicDesktop)].into_iter().flatten().collect(), "links" => vec![format!("{}\\Favorites\\Links", env("USERPROFILE"))], p => vec![p.into()] };
    let mut v: Vec<(bool, MenuItem)> = vec![];
    for d in dirs { for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        use std::os::windows::fs::MetadataExt;
        if e.metadata().is_ok_and(|m| m.file_attributes() & 6 != 0) { continue; }
        let p = e.path();
        let (s, n) = (p.to_string_lossy().to_string(), e.file_name().to_string_lossy().to_string());
        let low = n.to_lowercase();
        let n = if low.ends_with(".lnk") || low.ends_with(".url") { n[..n.len() - 4].to_string() } else { n };
        let dir = p.is_dir();
        v.push((!dir, MenuItem { icon: s.clone(), more: if dir { More::Folder(s.clone()) } else { More::No }, ..MenuItem::new(&n, Cmd::Launch(s, String::new(), String::new())) }));
    } }
    v.sort_by_key(|x| (x.0, x.1.text.to_lowercase()));
    let mut v: Vec<MenuItem> = v.into_iter().map(|x| x.1).collect();
    if t == "desktop" { v.splice(0..0, [("This PC", "shell:MyComputerFolder"), ("Recycle Bin", "shell:RecycleBinFolder")].map(|(n, p)| MenuItem { icon: p.into(), ..MenuItem::new(n, Cmd::Launch(p.into(), String::new(), String::new())) })); }
    if v.is_empty() { v.push(MenuItem::new("(Empty)", Cmd::None).off(true)); }
    v
}
/// "New Toolbar - Choose a folder", on its own thread because it is modal.
fn pick_folder(ctl: isize) {
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::Com::*;
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(d) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL) else { return };
        let _ = d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM);
        let _ = d.SetTitle(w!("New Toolbar - Choose a folder"));
        if d.Show(None).is_ok() { if let Ok(i) = d.GetResult() { *PICKED.lock().unwrap() = Some(item_name(&i, SIGDN_FILESYSPATH)); let _ = PostMessageW(Some(hwnd(ctl)), WM_PICKED, WPARAM(0), LPARAM(0)); } }
    });
}

/// Backing sheet for popups: black paint is what the compositor treats as clear glass.
pub unsafe extern "system" fn glass_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows::Win32::Graphics::Gdi::*;
    match m {
        WM_ERASEBKGND => { let mut r = RECT::default(); let _ = GetClientRect(h, &mut r); FillRect(HDC(wp.0 as *mut _), &r, HBRUSH(GetStockObject(BLACK_BRUSH).0)); return LRESULT(1); }
        WM_NCHITTEST => return LRESULT(HTTRANSPARENT as isize),
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}

pub unsafe extern "system" fn pop_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = |a: &App| a.pops.iter().position(|p| p.h == h);
    match m {
        WM_ACTIVATE if wp.0 & 0xFFFF == 0 => { with(|_| ()); post_ctl(WM_DEACTIVATED); }
        WM_MOUSEACTIVATE => if with(|a| at(a).is_some_and(|i| i > 0 || matches!(a.pops[i].kind, PK::Thumbs(_)))).unwrap_or(true) { return LRESULT(MA_NOACTIVATE as isize); },
        WM_MOUSEMOVE..=WM_MOUSEWHEEL => {
            if foreign(wp) { return LRESULT(0); }
            let (mut x, mut y) = xy(lp);
            if m == WM_MOUSEWHEEL { let mut p = POINT { x, y }; let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p); (x, y) = (p.x, p.y); }
            with(|a| {
                // The wheel goes to the focused window; send it to the popup under the pointer.
                let i = if m == WM_MOUSEWHEEL { let c = a.cursor(); a.pops.iter().rposition(|p| c.x >= p.x && c.x < p.x + p.w && c.y >= p.y && c.y < p.y + p.ht).inspect(|&i| { x = c.x - a.pops[i].x; y = c.y - a.pops[i].y; }) } else { at(a) };
                if let Some(i) = i { a.pop_mouse(i, m, x, y, (wp.0 >> 16) as i16 as i32); }
            });
            return LRESULT(0);
        }
        WM_CHAR => { if let Some(c) = char::from_u32(wp.0 as u32) { with(|a| a.pop_char(c)); } return LRESULT(0); }
        WM_KEYDOWN => { with(|a| a.pop_key(VIRTUAL_KEY(wp.0 as u16))); return LRESULT(0); }
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}
fn post_ctl(m: u32) { let c = startdata::NOTIFY.load(std::sync::atomic::Ordering::Relaxed); unsafe { let _ = PostMessageW(Some(hwnd(c)), m, WPARAM(0), LPARAM(0)); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar() {
        assert_eq!(weekday(2024, 2, 29), 4); // Thursday
        assert_eq!(weekday(2026, 1, 1), 4);
        assert_eq!(weekday(2000, 1, 1), 6);
        assert_eq!((days_in(1900, 2), days_in(2000, 2), days_in(2023, 11)), (28, 29, 30));
    }
}

// Popups are written for white paper.
fn p_rgb(v: u32) -> Rgba { tone(rgb(v)) }
fn p_rgba(v: u32, a: f32) -> Rgba { tone(rgba(v, a)) }
fn p_white(a: f32) -> Rgba { tone(white(a)) }
fn p_black(a: f32) -> Rgba { tone(black(a)) }
