//! The application: one bar per monitor, the windows they list, and everything the mouse does to them.
use crate::config::*;
use crate::gfx::*;
use crate::popup::*;
use crate::startdata::{self, Data};
use crate::tasks::{self, Group, Win};
use crate::theme::{self, *};
use crate::util::*;
use crate::{dialog, keys, shell, sys, tray};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_REFRESH: u32 = WM_APP + 5;
pub const WM_DEACTIVATED: u32 = WM_APP + 6;
pub const WM_DATA: u32 = WM_APP + 7;
pub const WM_PICKED: u32 = WM_APP + 8;
pub const WM_APPBAR: u32 = WM_APP + 9;
pub static DATA: std::sync::Mutex<Option<Data>> = std::sync::Mutex::new(None);
pub static PICKED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Something on a bar the mouse can be over.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Hit { #[default] None, Orb, Task(u32, isize), Chevron, Tray(u64), Sys(Sys), Clock, Desktop, Tool(usize), Up, Down, Resize }

#[derive(Default)]
pub struct Bar {
    pub h: HWND, pub mon: isize, pub name: String, pub primary: bool, pub mr: RECT, pub s: f32, pub edge: Edge2,
    pub rect: RECT, pub rows: i32, pub items: Vec<(Hit, R)>, pub hover: Hit, pub press: Hit, pub hot: HashMap<Hit, f32>, pub mouse: (f32, f32),
    scroll: i32, scroll_max: i32, pub slide: f32, pub full: bool, bg: Option<Canvas>, dirty: bool, away: Option<Instant>, labels: bool, clock: Vec<String>, grips: Vec<R>, blurred: bool,
}
/// `Edge` with a default, so a bar can be taken out of the list while it is worked on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edge2(pub Edge);
impl Default for Edge2 { fn default() -> Self { Edge2(Edge::Bottom) } }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Drag { None, Maybe(POINT), Task(u32), Move, Size, Tray(u64) }

pub struct App {
    pub cfg: Config, pub ctl: HWND, pub bars: Vec<Bar>, pub fonts: Fonts, pub groups: Vec<Group>, pub sys: SysState, pub active: isize,
    pub pops: Vec<Pop>, pub tip: HWND, pub tip_for: Hit, pub data: Arc<Data>, pub test: bool, pub fake: POINT,
    drag: Drag, uid: u32, icon_px: i32, fast: bool, hover_at: Instant, pub close_at: Option<Instant>, pub peeking: isize, ghost: Vec<HWND>, pub desktop: bool, pub undo: Option<(String, Vec<(isize, WINDOWPLACEMENT)>)>,
    t0: Instant, tick: u32, last_tray: isize, shellhook: u32, created: u32, pub skin: Option<Rc<crate::skin::Skin>>, pub orb: Option<tiny_skia::Pixmap>, pub glass: [u8; 4], dbl: (Instant, Hit), pub start_time: Instant, pub limit: Option<Duration>, pub open_folders: std::collections::HashSet<String>,
}
thread_local! { static APP: RefCell<Option<App>> = const { RefCell::new(None) }; static CTL: std::cell::Cell<isize> = const { std::cell::Cell::new(0) }; }
/// Runs `f` unless the application is already busy further up the stack.
pub fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> { APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f))) }

pub fn hash(s: &str) -> u64 { use std::hash::*; let mut h = std::collections::hash_map::DefaultHasher::new(); s.hash(&mut h); h.finish() }
pub fn inside(r: &RECT, p: POINT) -> bool { p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom }
fn held(k: VIRTUAL_KEY) -> bool { unsafe { GetKeyState(k.0 as i32) < 0 } }
pub fn inst() -> HINSTANCE { unsafe { GetModuleHandleW(None).unwrap().into() } }

pub fn monitors() -> Vec<(isize, String, bool, RECT, f32)> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut i as *mut _ as *mut _).as_bool() {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            (*(l.0 as *mut Vec<_>)).push((m.0 as isize, from_w(&i.szDevice), i.monitorInfo.dwFlags & 1 != 0, i.monitorInfo.rcMonitor, x as f32 / 96.0));
        }
        true.into()
    }
    let mut v: Vec<(isize, String, bool, RECT, f32)> = vec![];
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    v.sort_by_key(|m| (!m.2, m.3.left, m.3.top));
    v
}
fn work_area(m: isize) -> RECT { unsafe { let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() }; let _ = GetMonitorInfoW(HMONITOR(m as *mut _), &mut i); i.rcWork } }

fn time_text(sec: bool) -> String { unsafe { let mut b = [0u16; 64]; GetTimeFormatEx(PCWSTR::null(), if sec { Default::default() } else { TIME_NOSECONDS }, None, PCWSTR::null(), Some(&mut b)); from_w(&b) } }
pub fn clock_time() -> String { time_text(true) }
pub fn date_text(long: bool, fmt: PCWSTR) -> String {
    unsafe { let mut b = [0u16; 128]; GetDateFormatEx(PCWSTR::null(), if !fmt.is_null() { Default::default() } else if long { DATE_LONGDATE } else { DATE_SHORTDATE }, None, fmt, Some(&mut b), PCWSTR::null()); from_w(&b) }
}

/// The ABE_ number of an edge.
fn side(e: Edge) -> u32 { match e { Edge::Left => 0, Edge::Top => 1, Edge::Right => 2, Edge::Bottom => 3 } }

impl App {
    pub fn cursor(&self) -> POINT { if self.test { return self.fake; } let mut p = POINT::default(); unsafe { let _ = GetCursorPos(&mut p); } p }
    pub fn color(&self) -> [u8; 4] { self.glass }
    /// Picks up a new accent color, theme or wallpaper.
    pub fn recolor(&mut self) {
        let l = crate::accent::look(&self.cfg);
        let same = LOOK.swap(l, std::sync::atomic::Ordering::Relaxed) == l;
        let g = crate::accent::glass(&self.cfg);
        if g == self.glass && same { return; }
        self.glass = g;
        self.skin = None;
        for b in &mut self.bars { b.bg = None; b.dirty = true; }
        self.flush();
        for i in 0..self.pops.len() { self.draw_pop(i); }
    }

    // ---------------------------------------------------------------- windows and groups

    fn px_for(&self) -> i32 { let s = self.bars.iter().map(|b| b.s).fold(1.0f32, f32::max); ((if self.cfg.small { 16.0 } else { 32.0 }) * s).round() as i32 }
    pub fn load_pins(&mut self) {
        let list = self.cfg.pins.clone().unwrap_or_else(tasks::windows_pins);
        let old = std::mem::take(&mut self.groups);
        for path in list {
            let Some(pin) = tasks::make_pin(&path) else { continue };
            self.uid += 1;
            let icon = icon_for(&path, self.icon_px).map(Rc::new);
            self.groups.push(Group { uid: self.uid, pin: Some(pin), wins: vec![], icon });
        }
        for w in old.into_iter().flat_map(|g| g.wins) { self.place(w); }
    }
    fn place(&mut self, w: Win) {
        let i = self.groups.iter().position(|g| g.pin.as_ref().is_some_and(|p| tasks::matches(p, &w))).or_else(|| self.groups.iter().position(|g| g.wins.first().is_some_and(|x| tasks::same_app(x, &w))));
        match i {
            Some(i) => self.groups[i].wins.push(w),
            None => { self.uid += 1; let icon = w.icon.clone(); self.groups.push(Group { uid: self.uid, pin: None, wins: vec![w], icon }); }
        }
    }
    pub fn refresh(&mut self) {
        let now = tasks::list_windows();
        let mut changed = false;
        for g in &mut self.groups {
            let n = g.wins.len();
            g.wins.retain(|w| now.contains(&w.hwnd));
            changed |= n != g.wins.len();
            for w in &mut g.wins { let m = tasks::monitor_of(w.hwnd); if m != w.monitor { w.monitor = m; changed = true; } }
        }
        for h in now.into_iter().rev() {
            if self.groups.iter().any(|g| g.wins.iter().any(|w| w.hwnd == h)) { continue; }
            let w = tasks::describe(h, self.icon_px);
            self.place(w);
            changed = true;
        }
        self.groups.retain(|g| g.pin.is_some() || !g.wins.is_empty());
        if changed { self.relayout(); self.sync_thumbs(); }
    }
    fn redescribe(&mut self, h: isize) {
        let px = self.icon_px;
        for g in &mut self.groups { for w in &mut g.wins { if w.hwnd == h {
            let t = title_of(hwnd(h));
            let icon = tasks::window_icon(w, px);
            if t == w.title && icon.is_none() { return; }
            w.title = t;
            if icon.is_some() { w.icon = icon; }
        } } }
        self.relayout();
    }
    pub fn group(&self, uid: u32) -> Option<&Group> { self.groups.iter().find(|g| g.uid == uid) }
    /// Windows of a group that a given bar shows.
    pub fn shown_wins(&self, g: &Group, b: &Bar) -> Vec<Win> {
        let orphan = |w: &Win| !self.bars.iter().any(|x| x.mon == w.monitor || (x.h == b.h && b.mon == w.monitor));
        g.wins.iter().filter(|w| match self.cfg.windows {
            Windows::All => true,
            Windows::Own => w.monitor == b.mon || b.primary && orphan(w),
            Windows::OwnAndPrimary => b.primary || w.monitor == b.mon,
        }).cloned().collect()
    }
    fn save_pins(&mut self) { self.cfg.pins = Some(self.groups.iter().filter_map(|g| g.pin.as_ref().map(|p| p.path.clone())).collect()); self.cfg.save(); }
    pub fn pin(&mut self, uid: u32, on: bool) {
        let Some(i) = self.groups.iter().position(|g| g.uid == uid) else { return };
        if on { let p = self.groups[i].launch_path(); let name = self.groups[i].name(); self.groups[i].pin = tasks::make_pin(&p).map(|mut p| { p.name = name; p }); }
        else { self.groups[i].pin = None; }
        self.groups.retain(|g| g.pin.is_some() || !g.wins.is_empty());
        self.save_pins();
        self.relayout();
    }
    pub fn pin_path(&mut self, path: &str) {
        let Some(pin) = tasks::make_pin(path) else { return };
        if self.groups.iter().any(|g| g.pin.as_ref().is_some_and(|p| p.path == pin.path)) { return; }
        if let Some(g) = self.groups.iter_mut().find(|g| g.pin.is_none() && g.wins.first().is_some_and(|w| tasks::matches(&pin, w))) { g.pin = Some(pin); }
        else { self.uid += 1; let icon = icon_for(path, self.icon_px).map(Rc::new); self.groups.push(Group { uid: self.uid, pin: Some(pin), wins: vec![], icon }); }
        self.save_pins();
        self.relayout();
    }

    // ---------------------------------------------------------------- bars

    pub fn build_bars(&mut self) {
        let ms = monitors();
        let want: Vec<_> = ms.into_iter().filter(|m| self.cfg.all_monitors || m.2).collect();
        while self.bars.len() > want.len() { let b = self.bars.pop().unwrap(); shell::appbar_remove(b.h); unsafe { let _ = DestroyWindow(b.h); } }
        for (i, m) in want.into_iter().enumerate() {
            if i == self.bars.len() {
                let h = unsafe { CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Oxide7"), w!("Taskbar"), WS_POPUP, m.3.left, m.3.top, 1, 1, None, None, Some(inst()), None).unwrap() };
                shell::no_peek(h);
                self.bars.push(Bar { h, ..Default::default() });
            }
            let b = &mut self.bars[i];
            (b.mon, b.name, b.primary, b.mr, b.s) = m;
        }
        self.icon_px = self.px_for();
        self.place_bars();
    }
    fn thickness(&self, b: &Bar) -> i32 {
        let row = if self.cfg.small { 30.0 } else { 40.0 };
        let v = self.cfg.sizes.get(&b.name).copied();
        if b.edge.0.vertical() { (v.unwrap_or(62).clamp(if self.cfg.small { 40 } else { 62 }, 400) as f32 * b.s).round() as i32 } else { (v.unwrap_or(1).clamp(1, 8) as f32 * row * b.s).round() as i32 }
    }
    /// Explorer trims a reservation that overlaps its own taskbar, so ours are made again once it is out of the way.
    pub fn reserve(&self) { if !self.cfg.autohide { for b in &self.bars { shell::appbar_pos(b.h, side(b.edge.0), b.rect); } } }
    /// Reserves screen space and positions every bar.
    pub fn place_bars(&mut self) {
        for i in 0..self.bars.len() {
            let mut b = std::mem::take(&mut self.bars[i]);
            b.edge = Edge2(self.cfg.edge(&b.name));
            let t = self.thickness(&b);
            b.rows = if b.edge.0.vertical() { 1 } else { self.cfg.sizes.get(&b.name).copied().unwrap_or(1).clamp(1, 8) };
            let mut r = b.mr;
            match b.edge.0 { Edge::Bottom => r.top = r.bottom - t, Edge::Top => r.bottom = r.top + t, Edge::Left => r.right = r.left + t, Edge::Right => r.left = r.right - t }
            b.rect = r;
            b.bg = None;
            b.blurred = false;
            if self.cfg.autohide { shell::appbar_remove(b.h); } else {
                b.slide = 0.0;
                shell::appbar_new(b.h, WM_APPBAR);
                shell::appbar_pos(b.h, side(b.edge.0), r);
            }
            self.bars[i] = b;
        }
        if let Some(b) = self.bars.iter().find(|b| b.primary).or(self.bars.first()) { tray::place(b.rect, side(b.edge.0), self.cfg.autohide, b.h); }
        self.relayout();
        for b in &self.bars { unsafe { let _ = ShowWindow(b.h, SW_SHOWNA); } }
    }

    pub fn relayout(&mut self) { for i in 0..self.bars.len() { let mut b = std::mem::take(&mut self.bars[i]); self.layout(&mut b); b.dirty = true; self.bars[i] = b; } self.flush(); }
    pub fn flush(&mut self) { for i in 0..self.bars.len() { if self.bars[i].dirty { let mut b = std::mem::take(&mut self.bars[i]); self.paint(&mut b); b.dirty = false; self.bars[i] = b; } } }
    pub fn dirty(&mut self) { for b in &mut self.bars { b.dirty = true; } }

    fn sys_list(&self) -> Vec<Sys> { let mut v = vec![Sys::Flag]; if self.sys.battery.is_some() { v.push(Sys::Battery); } v.extend([Sys::Network, Sys::Volume]); v }
    pub fn tray_split(&self) -> (Vec<tray::TrayIcon>, Vec<tray::TrayIcon>) {
        let v: Vec<_> = tray::ICONS.lock().unwrap().iter().filter(|i| !i.hidden && i.icon.is_some() && !tray::is_system(i)).cloned().collect();
        v.into_iter().partition(|i| self.cfg.shown.contains(&i.key))
    }

    fn layout(&mut self, b: &mut Bar) {
        let s = b.s;
        let vert = b.edge.0.vertical();
        let (bw, bh) = ((b.rect.right - b.rect.left) as f32, (b.rect.bottom - b.rect.top) as f32);
        // Work along the bar (u) and across it (v), then swap for vertical bars.
        let (len, th) = if vert { (bh, bw) } else { (bw, bh) };
        let mk = |u: f32, v: f32, a: f32, c: f32| if vert { R::new(v.round(), u.round(), c.round(), a.round()) } else { R::new(u.round(), v.round(), a.round(), c.round()) };
        let mut it: Vec<(Hit, R)> = vec![];
        b.grips.clear();
        let orb = if self.cfg.small { 46.0 } else { 54.0 } * s;
        it.push((Hit::Orb, mk(0.0, 0.0, orb, th)));
        let desk = 15.0 * s;
        it.push((Hit::Desktop, mk(len - desk, 0.0, desk, th)));
        let mut end = len - desk;
        // Clock
        let mut lines = vec![time_text(false)];
        let room = if vert { 3 } else { (th / (15.0 * s)) as usize };
        if room >= 3 { lines.push(date_text(false, w!("dddd"))); }
        if room >= 2 { lines.push(date_text(false, PCWSTR::null())); }
        let cw = lines.iter().map(|t| self.fonts.measure(t, 12.0 * s, false).0).fold(0.0, f32::max) + 14.0 * s;
        if vert && cw - 10.0 * s > th { lines.retain(|l| !l.is_empty()); if lines.len() > 2 { lines.remove(1); } }
        let ca = if vert { lines.len() as f32 * 15.0 * s + 8.0 * s } else { cw.max(58.0 * s) };
        end -= ca;
        it.push((Hit::Clock, mk(end, 0.0, ca, th)));
        b.clock = lines;
        // Notification area
        let (shown, hidden) = self.tray_split();
        let mut cells: Vec<Hit> = shown.iter().map(|i| Hit::Tray(hash(&i.key))).collect();
        cells.extend(self.sys_list().into_iter().map(Hit::Sys));
        let c = 24.0 * s;
        let per = if vert { ((th - 4.0 * s) / c).floor().max(1.0) } else if b.rows > 1 { (th / c).floor() } else { 1.0 } as usize;
        let n = cells.len().div_ceil(per);
        end -= n as f32 * c + if vert { 4.0 * s } else { 0.0 };
        for (i, h) in cells.iter().enumerate() {
            let (a, k) = (i / per, i % per);
            let used = if vert { per.min(cells.len() - a * per) as f32 * c } else { per as f32 * c };
            let v0 = if vert || per > 1 { (th - used) / 2.0 + k as f32 * c } else { (th - 24.0 * s) / 2.0 };
            it.push((*h, mk(end + a as f32 * c, v0, c, c)));
        }
        if !hidden.is_empty() {
            end -= 18.0 * s;
            it.push((Hit::Chevron, if vert { mk(end, (th - 24.0 * s) / 2.0, 18.0 * s, 24.0 * s) } else { mk(end, (th - 24.0 * s) / 2.0, 18.0 * s, 24.0 * s) }));
        }
        {
            let mut g = tray::ICONS.lock().unwrap();
            for i in g.iter_mut() { if b.primary { if let Some((_, r)) = it.iter().find(|x| x.0 == Hit::Tray(hash(&i.key)) || (x.0 == Hit::Chevron && !self.cfg.shown.contains(&i.key))) {
                i.rect = RECT { left: b.rect.left + r.x as i32, top: b.rect.top + r.y as i32, right: b.rect.left + r.right() as i32, bottom: b.rect.top + r.bottom() as i32 };
            } } }
        }
        // Toolbars
        let grip = if self.cfg.locked { 0.0 } else { 10.0 * s };
        for (i, t) in self.cfg.toolbars.clone().iter().enumerate().rev() {
            let name = tool_name(t);
            let a = if vert { 24.0 * s } else { match t.as_str() { "address" => 220.0 * s, "tablet" => 30.0 * s, _ => self.fonts.measure(&name, 12.0 * s, false).0 + 28.0 * s } };
            end -= a + 4.0 * s;
            it.push((Hit::Tool(i), mk(end, 2.0 * s, a, th - 4.0 * s)));
            if grip > 0.0 { end -= grip; b.grips.push(mk(end + 2.0 * s, 6.0 * s, 6.0 * s, th - 12.0 * s)); }
        }
        end -= 4.0 * s;
        // Tasks
        let mut start = orb + if vert || self.cfg.small { 2.0 * s } else { 6.0 * s };
        if grip > 0.0 { b.grips.push(mk(start + 1.0 * s, 6.0 * s, 6.0 * s, th - 12.0 * s)); start += grip; }
        let avail = (end - start).max(0.0);
        let mut btn: Vec<Hit> = vec![];
        let mut split: Vec<Hit> = vec![];
        for g in &self.groups {
            let ws = self.shown_wins(g, b);
            if ws.is_empty() { if g.pin.is_some() { btn.push(Hit::Task(g.uid, 0)); split.push(Hit::Task(g.uid, 0)); } continue; }
            btn.push(Hit::Task(g.uid, 0));
            split.extend(ws.iter().map(|w| Hit::Task(g.uid, w.hwnd)));
        }
        let row = th / b.rows as f32;
        let iw = if self.cfg.small { 44.0 } else { 62.0 } * s;
        let ih = if self.cfg.small { 30.0 } else { 48.0 } * s;
        let full = 162.0 * s;
        let is_pin = |h: &Hit| matches!(h, Hit::Task(_, 0));
        let wide = |v: &[Hit]| v.iter().map(|h| if is_pin(h) { iw } else { full }).sum::<f32>();
        b.labels = match self.cfg.combine { Combine::Always => false, Combine::Never => true, Combine::WhenFull => if vert { split.len() as f32 * ih <= avail } else { wide(&split) <= avail * b.rows as f32 } };
        let list = if b.labels { split } else { btn };
        b.scroll_max = 0;
        if vert {
            let cap = (avail / ih).floor().max(1.0) as i32;
            let n = list.len() as i32;
            let cap = if n > cap { ((avail - 20.0 * s) / ih).floor().max(1.0) as i32 } else { cap };
            b.scroll_max = (n - cap).max(0);
            b.scroll = b.scroll.clamp(0, b.scroll_max);
            for (i, h) in list.iter().enumerate().skip(b.scroll as usize).take(cap as usize) { it.push((*h, mk(start + (i as i32 - b.scroll) as f32 * ih, 0.0, ih - 3.0 * s, th))); }
            if b.scroll_max > 0 { it.push((Hit::Up, R::new(0.0, (end - 18.0 * s).round(), (th / 2.0).round(), (16.0 * s).round()))); it.push((Hit::Down, R::new((th / 2.0).round(), (end - 18.0 * s).round(), (th / 2.0).round(), (16.0 * s).round()))); }
        } else {
            let mut lw = full;
            if b.labels {
                let pins = list.iter().filter(|h| is_pin(h)).count() as f32;
                let rest = list.len() as f32 - pins;
                if rest > 0.0 { lw = ((avail * b.rows as f32 - pins * iw) / rest).clamp(iw * 1.2, full).floor(); }
            }
            let run = |avail: f32| {
                let (mut x, mut y, mut v) = (0.0, 0, vec![]);
                for h in &list { let w = if b.labels && !is_pin(h) { lw } else { iw }; if x + w > avail && x > 0.0 { x = 0.0; y += 1; } v.push((*h, x, y, w)); x += w; }
                (v, y + 1)
            };
            let (mut v, mut n) = run(avail);
            if n > b.rows { (v, n) = run(avail - 20.0 * s); it.push((Hit::Up, mk(end - 18.0 * s, 0.0, 16.0 * s, th / 2.0))); it.push((Hit::Down, mk(end - 18.0 * s, th / 2.0, 16.0 * s, th / 2.0))); }
            b.scroll_max = (n - b.rows).max(0);
            b.scroll = b.scroll.clamp(0, b.scroll_max);
            for (h, x, y, w) in v { let y = y - b.scroll; if y >= 0 && y < b.rows { it.push((h, mk(start + x, y as f32 * row, w - 3.0 * s, row))); } }
        }
        b.items = it;
        if !b.items.iter().any(|i| i.0 == b.hover) && b.hover != Hit::Resize { b.hover = Hit::None; }
    }

    pub fn is_active(&self, uid: u32, h: isize) -> bool { if h != 0 { self.active == h } else { self.group(uid).is_some_and(|g| g.wins.iter().any(|w| w.hwnd == self.active)) } }

    pub fn paint(&mut self, b: &mut Bar) {
        let s = b.s;
        let (w, h) = (b.rect.right - b.rect.left, b.rect.bottom - b.rect.top);
        let vert = b.edge.0.vertical();
        if b.bg.is_none() { b.bg = Some(theme::bar_edge(w, h, s, self.glass, b.edge.0)); }
        let mut c = Canvas::new(w, h);
        c.pm.clone_from(&b.bg.as_ref().unwrap().pm);
        for g in &b.grips { theme::grip(&mut c, *g, s); }
        let ink = ink(1.0);
        let (px, now) = (self.icon_px as f32 / self.px_scale() * s, self.t0.elapsed().as_secs_f32());
        let shown = self.tray_split().0;
        for (hit, r) in b.items.clone() {
            let hot = b.hot.get(&hit).copied().unwrap_or(0.0);
            let down = b.press == hit && b.hover == hit;
            match hit {
                Hit::Orb => {
                    let open = self.pops.iter().any(|p| matches!(p.kind, PK::Start(_)));
                    let rad = if self.cfg.small { 14.0 } else { 17.5 } * s;
                    let (ox, oy) = (r.x + r.w / 2.0, r.y + if vert { r.h / 2.0 } else { (r.h).min(40.0 * s).max(rad * 2.0) / 2.0 });
                    match &self.orb { Some(i) => theme::orb_image(&mut c, i, ox, oy, s * if self.cfg.small { 0.75 } else { 1.0 }, hot, down || open), None if self.cfg.orb == "smoother" => theme::orb_smoother(&mut c, ox, oy, rad, hot, down || open), None => theme::orb(&mut c, ox, oy, rad * 1.07, if open { 1.0 } else { hot }, down) }
                }
                Hit::Task(uid, hw) => {
                    let Some(g) = self.group(uid) else { continue };
                    let wins: Vec<Win> = self.shown_wins(g, b).into_iter().filter(|w| hw == 0 || w.hwnd == hw).collect();
                    let icon = if hw != 0 { wins.first().and_then(|w| w.icon.clone()).or(g.icon.clone()) } else { g.icon.clone().or(wins.first().and_then(|w| w.icon.clone())) };
                    let mut st = BtnState { running: !wins.is_empty(), pressed: down, hot, mouse_x: b.mouse.0 - r.x, layers: if hw == 0 { (wins.len().saturating_sub(1)).min(2) as u32 } else { 0 }, color: icon.as_ref().map_or(rgb(0x7FC8FF), |i| i.color), ..Default::default() };
                    st.active = st.running && wins.iter().any(|w| w.hwnd == self.active);
                    if let Some(f) = wins.iter().filter_map(|w| w.flash).max() { let t = f.elapsed().as_secs_f32(); st.flash = if t < 3.5 { 0.5 - 0.5 * (t * std::f32::consts::TAU).cos() } else { 0.85 }; }
                    if let Some(p) = tray::PROGRESS.lock().unwrap().as_ref() { if let Some((k, v)) = wins.iter().find_map(|w| p.get(&w.hwnd).filter(|x| x.0 != 0)) { (st.progress, st.value, st.phase) = (*k, *v, (now / 1.6).fract()); } }
                    let face = theme::button(&mut c, r, s, &st);
                    let off = if down { s.round() } else { 0.0 };
                    let label = hw != 0 && r.w > px + 24.0 * s;
                    let ix = if label { r.x + 8.0 * s } else { r.x + (face - px) / 2.0 } + off;
                    let iy = r.y + (r.h - px) / 2.0 + off;
                    if let Some(i) = &icon { c.icon(i, ix.round(), iy.round(), px, 1.0); }
                    if let Some(o) = tray::OVERLAY.lock().unwrap().as_ref() { if let Some(o) = wins.iter().find_map(|w| o.get(&w.hwnd)) { let k = (16.0 * s).min(px * 0.6); c.icon(o, (ix + px - k + 2.0 * s).round(), (iy + px - k + 2.0 * s).round(), k, 1.0); } }
                    if label { let x = ix + px + 6.0 * s; theme::glass_text(&mut c, &mut self.fonts, &wins[0].title.clone(), R::new(x, r.y + off, r.right() - x - 6.0 * s, r.h), 12.0 * s, s, hot, Align::Left); }
                }
                Hit::Chevron => {
                    theme::tray_hot(&mut c, r, s, hot, down);
                    if vert { let d = if b.edge.0 == Edge::Left { 1.0 } else { -1.0 }; let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0); c.path(poly(&[(x - 2.2 * s * d, y - 4.0 * s), (x + 2.2 * s * d, y), (x - 2.2 * s * d, y + 4.0 * s)]), Fill::Solid(ink)); }
                    else { theme::outlined(&mut c, r, s, |c| theme::chevron(c, r.x + r.w / 2.0, r.y + r.h / 2.0, s, b.edge.0 == Edge::Top)); }
                }
                Hit::Tray(k) => {
                    theme::tray_hot(&mut c, r, s, hot, down);
                    if let Some(i) = shown.iter().find(|i| hash(&i.key) == k).and_then(|i| i.icon.clone()) { let p = (16.0 * s).round(); let (x, y) = ((r.x + (r.w - p) / 2.0).round(), (r.y + (r.h - p) / 2.0).round());
                        match i.on_white() { Some(d) if look() == 1 => c.icon(&d, x, y, p, 1.0), Some(_) => theme::outlined(&mut c, R::new(x, y, p, p), s, |c| c.icon(&i, x, y, p, 1.0)), None => c.icon(&i, x, y, p, 1.0) } }
                }
                Hit::Sys(k) => { theme::tray_hot(&mut c, r, s, hot, down); theme::outlined(&mut c, r, s, |c| theme::sys_icon(c, k, (r.x + (r.w - 16.0 * s) / 2.0).round(), (r.y + (r.h - 16.0 * s) / 2.0).round(), s, &self.sys, ink)); }
                Hit::Clock => {
                    theme::tray_hot(&mut c, R::new(r.x + s, r.y + 3.0 * s, r.w - 2.0 * s, r.h - 6.0 * s), s, hot * 0.6, down);
                    let lh = (15.0 * s).round();
                    let y = r.y + (r.h - lh * b.clock.len() as f32) / 2.0;
                    for (i, t) in b.clock.iter().enumerate() { let tw = self.fonts.measure(t, 12.0 * s, false).0;
                        let fit = (12.0 * s * ((r.w - 6.0 * s) / tw).min(1.0)).floor();
                        theme::glass_text(&mut c, &mut self.fonts, t, R::new(r.x, (y + lh * i as f32).round(), r.w, lh), fit, s, hot, Align::Center); }
                }
                Hit::Desktop => theme::show_desktop(&mut c, r, s, hot, down),
                Hit::Tool(i) => {
                    let Some(t) = self.cfg.toolbars.get(i).cloned() else { continue };
                    let n = tool_name(&t);
                    if t == "address" && !vert {
                        let tw = 52.0 * s;
                        self.fonts.draw(&mut c, "Address", R::new(r.x, r.y, tw, r.h), 12.0 * s, false, ink, Align::Left);
                        let q = R::new(r.x + tw, (r.y + (r.h - 22.0 * s) / 2.0).round(), r.w - tw, (22.0 * s).round());
                        c.rect(q, Fill::Solid(tone(white(0.75 + 0.2 * hot))));
                        c.frame(q, 0.0, Fill::Solid(black(0.5)), theme::px(s));
                    } else if t == "tablet" {
                        theme::tray_hot(&mut c, r, s, hot, down);
                        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                        c.frame(R::new(x - 9.0 * s, y - 5.0 * s, 18.0 * s, 11.0 * s), 1.5 * s, Fill::Solid(ink), 1.3 * s);
                        for j in 0..3 { for k in 0..5 - (j == 2) as i32 * 2 { c.rect(R::new(x - 6.4 * s + (k + (j == 2) as i32) as f32 * 2.8 * s, y - 2.6 * s + j as f32 * 2.6 * s, 1.5 * s, 1.3 * s), Fill::Solid(ink)); } }
                    } else {
                        theme::tray_hot(&mut c, r, s, hot, down);
                        theme::glass_text(&mut c, &mut self.fonts, &format!("{n}  »"), R::new(r.x + 4.0 * s, r.y, r.w - 4.0 * s, r.h), 12.0 * s, s, hot, if vert { Align::Center } else { Align::Left });
                    }
                }
                Hit::Up | Hit::Down => {
                    theme::tray_hot(&mut c, r.inset(s), s, hot, down);
                    let can = if hit == Hit::Up { b.scroll > 0 } else { b.scroll < b.scroll_max };
                    let (x, y, d) = (r.x + r.w / 2.0, r.y + r.h / 2.0, if hit == Hit::Up { 1.0 } else { -1.0 });
                    c.path(poly(&[(x - 4.0 * s, y + 2.2 * s * d), (x, y - 2.2 * s * d), (x + 4.0 * s, y + 2.2 * s * d)]), Fill::Solid([ink[0], ink[1], ink[2], if can { 0.95 } else { 0.35 }]));
                }
                _ => {}
            }
        }
        let (dx, dy) = self.slide_offset(b);
        present(b.h, &c.pm, b.rect.left + dx, b.rect.top + dy, 255);
        if !b.blurred { b.blurred = true; shell::set_blur(b.h, true); }
    }
    fn px_scale(&self) -> f32 { self.bars.iter().map(|b| b.s).fold(1.0f32, f32::max) }
    fn slide_offset(&self, b: &Bar) -> (i32, i32) {
        if b.slide <= 0.0 { return (0, 0); }
        let e = b.slide * b.slide * (3.0 - 2.0 * b.slide);
        let (w, h) = ((b.rect.right - b.rect.left - 2) as f32 * e, (b.rect.bottom - b.rect.top - 2) as f32 * e);
        match b.edge.0 { Edge::Bottom => (0, h as i32), Edge::Top => (0, -h as i32), Edge::Left => (-w as i32, 0), Edge::Right => (w as i32, 0) }
    }

    // ---------------------------------------------------------------- mouse

    pub fn hit(&self, b: &Bar, x: f32, y: f32) -> Hit {
        if !self.cfg.locked {
            let (w, h) = ((b.rect.right - b.rect.left) as f32, (b.rect.bottom - b.rect.top) as f32);
            let d = match b.edge.0 { Edge::Bottom => y, Edge::Top => h - y, Edge::Left => w - x, Edge::Right => x };
            if d < 4.0 * b.s { return Hit::Resize; }
        }
        b.items.iter().rev().find(|i| i.1.has(x, y)).map_or(Hit::None, |i| i.0)
    }
    pub fn start_ticks(&mut self) { if !self.fast { self.fast = true; unsafe { SetTimer(Some(self.ctl), 1, 15, None); } } }

    pub fn bar_mouse(&mut self, bi: usize, m: u32, x: i32, y: i32, wheel: i32) {
        let at = POINT { x: self.bars[bi].rect.left + x, y: self.bars[bi].rect.top + y };
        let (dx, dy) = self.slide_offset(&self.bars[bi]);
        let at = POINT { x: at.x + dx, y: at.y + dy };
        self.fake = at;
        self.start_ticks();
        let hit = self.hit(&self.bars[bi], x as f32, y as f32);
        match m {
            WM_MOUSEMOVE => {
                if self.dragging(bi, at) { return; }
                let b = &mut self.bars[bi];
                b.mouse = (x as f32, y as f32);
                b.away = None;
                let fresh = b.hover != hit;
                b.hover = hit;
                b.dirty = true;
                if fresh { self.hover_at = Instant::now(); self.hide_tip(); }
                if let Hit::Tray(k) = hit { if let Some(i) = self.tray_by(k) { tray::mouse(&i, None, false, false, at); } }
                self.flush();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN | WM_RBUTTONDOWN => {
                self.hide_tip();
                let left = m == WM_LBUTTONDOWN || m == WM_LBUTTONDBLCLK;
                // A click on what opened a popup closes it again; anything else just closes it.
                let same = self.pops.first().is_some_and(|p| p.owner == (bi, hit) && !matches!(p.kind, PK::Thumbs(_)));
                if !matches!(hit, Hit::Task(..)) || !left { self.close_pops(0); }
                self.bars[bi].press = hit;
                if left { self.drag = Drag::Maybe(at); if !self.test { unsafe { SetCapture(self.bars[bi].h); } } }
                if left && !same { match hit {
                    // These react on press in Windows 7, everything else on release.
                    Hit::Orb => self.open_start(bi),
                    Hit::Chevron => self.open_overflow(bi),
                    Hit::Up | Hit::Down => { self.bars[bi].scroll += if hit == Hit::Up { -1 } else { 1 }; self.relayout(); }
                    Hit::Tool(i) => self.open_tool(bi, i),
                    _ => {}
                } }
                if same { self.bars[bi].press = Hit::None; }
                if let Hit::Tray(k) = hit { if let Some(i) = self.tray_by(k) {
                    let dbl = left && self.dbl.1 == hit && self.dbl.0.elapsed().as_millis() < unsafe { GetDoubleClickTime() } as u128;
                    self.dbl = (Instant::now(), if dbl { Hit::None } else { hit });
                    tray::mouse(&i, Some(btn_of(m)), true, dbl, at);
                } }
                self.bars[bi].dirty = true;
                self.flush();
            }
            WM_LBUTTONUP | WM_MBUTTONUP | WM_RBUTTONUP => {
                let press = std::mem::take(&mut self.bars[bi].press);
                if m == WM_LBUTTONUP { unsafe { let _ = ReleaseCapture(); } }
                let d = std::mem::replace(&mut self.drag, Drag::None);
                self.bars[bi].dirty = true;
                match d {
                    Drag::Task(_) => { if self.cfg.pins.is_some() || self.groups.iter().any(|g| g.pin.is_some()) { self.save_pins(); } self.relayout(); return; }
                    Drag::Move | Drag::Size => { self.cfg.save(); return; }
                    Drag::Tray(k) => { self.tray_drop(k, bi, at); return; }
                    _ => {}
                }
                if press == hit { self.click(bi, hit, m, at); }
                self.flush();
            }
            WM_MOUSEWHEEL => match hit {
                Hit::Sys(Sys::Volume) => { let v = (self.sys.volume + wheel as f32 / 120.0 * 0.02).clamp(0.0, 1.0); self.sys.volume = v; sys::set_volume(v); self.dirty(); self.flush(); }
                _ => if self.bars[bi].scroll_max > 0 { self.bars[bi].scroll -= wheel.signum(); self.relayout(); }
            },
            _ => {}
        }
    }
    fn tray_by(&self, k: u64) -> Option<tray::TrayIcon> { tray::ICONS.lock().unwrap().iter().find(|i| hash(&i.key) == k).cloned() }

    fn dragging(&mut self, bi: usize, at: POINT) -> bool {
        if let Drag::Maybe(p) = self.drag {
            if (at.x - p.x).abs().max((at.y - p.y).abs()) as f32 > 6.0 * self.bars[bi].s {
                self.drag = match self.bars[bi].press {
                    Hit::Task(u, _) => { self.close_pops(0); Drag::Task(u) }
                    Hit::Tray(k) => Drag::Tray(k),
                    Hit::Resize => Drag::Size,
                    Hit::None if !self.cfg.locked => Drag::Move,
                    _ => return false,
                };
            }
        }
        let (r, s, edge, mr) = { let b = &self.bars[bi]; (b.rect, b.s, b.edge.0, b.mr) };
        match self.drag {
            Drag::Task(u) => {
                let (x, y) = ((at.x - r.left) as f32, (at.y - r.top) as f32);
                if let Some(Hit::Task(o, _)) = self.bars[bi].items.iter().find(|i| i.1.has(x, y) && matches!(i.0, Hit::Task(..))).map(|i| i.0) {
                    if o != u {
                        let (a, b) = (self.groups.iter().position(|g| g.uid == u), self.groups.iter().position(|g| g.uid == o));
                        if let (Some(a), Some(b)) = (a, b) { let g = self.groups.remove(a); self.groups.insert(b, g); self.relayout(); }
                    }
                }
                self.bars[bi].hover = Hit::Task(u, 0);
                true
            }
            Drag::Move => {
                // Nearest edge of this monitor, measured so the diagonals are the boundaries.
                let (fx, fy) = ((at.x - mr.left) as f32 / (mr.right - mr.left) as f32, (at.y - mr.top) as f32 / (mr.bottom - mr.top) as f32);
                let d = [(1.0 - fy, Edge::Bottom), (fx, Edge::Left), (fy, Edge::Top), (1.0 - fx, Edge::Right)];
                let e = d.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
                if e != edge { self.set_edge(bi, e); }
                true
            }
            Drag::Size => {
                let name = self.bars[bi].name.clone();
                let d = match edge { Edge::Bottom => mr.bottom - at.y, Edge::Top => at.y - mr.top, Edge::Left => at.x - mr.left, Edge::Right => mr.right - at.x } as f32 / s;
                let v = if edge.vertical() { (d as i32).clamp(62, 400) } else { ((d / if self.cfg.small { 30.0 } else { 40.0 }).round() as i32).clamp(1, 8) };
                if self.cfg.sizes.get(&name) != Some(&v) { self.cfg.sizes.insert(name, v); self.place_bars(); }
                true
            }
            Drag::Tray(_) => true,
            _ => false,
        }
    }
    pub fn set_edge(&mut self, bi: usize, e: Edge) {
        let n = self.bars[bi].name.clone();
        if self.cfg.edge(&n).vertical() != e.vertical() { self.cfg.sizes.remove(&n); }
        self.cfg.edges.insert(n, e);
        self.place_bars();
    }
    /// Dropping a tray icon on the bar shows it permanently, dropping it elsewhere hides it in the overflow.
    pub fn tray_drop(&mut self, k: u64, bi: usize, at: POINT) {
        let Some(i) = self.tray_by(k) else { return };
        let on = self.bars.get(bi).is_some_and(|b| inside(&b.rect, at));
        self.cfg.shown.retain(|x| *x != i.key);
        if on { self.cfg.shown.push(i.key); }
        self.cfg.save();
        self.relayout();
    }

    fn click(&mut self, bi: usize, hit: Hit, m: u32, at: POINT) {
        let (left, right) = (m == WM_LBUTTONUP, m == WM_RBUTTONUP);
        if let Hit::Tray(k) = hit { if let Some(i) = self.tray_by(k) { tray::mouse(&i, Some(btn_of(m)), false, false, at); } return; }
        if right {
            if let Hit::Task(u, h) = hit { if held(VK_SHIFT) { return self.window_menu(bi, u, h, at); } return self.open_jump(bi, u); }
            return self.context_menu(bi, hit, at);
        }
        match hit {
            Hit::Task(u, h) => self.task_click(bi, u, h, left),
            Hit::Desktop if left => { self.set_peek(0); self.exec(Cmd::Desktop); }
            Hit::Clock if left => self.open_clock(bi),
            Hit::Sys(Sys::Volume) if left => self.open_volume(bi),
            Hit::Sys(Sys::Network) if left => launch("ms-availablenetworks:", "", ""),
            Hit::Sys(Sys::Flag) if left => launch("ms-actioncenter:", "", ""),
            Hit::Sys(Sys::Battery) if left => launch("ms-settings:batterysaver", "", ""),
            _ => {}
        }
    }
    fn task_click(&mut self, bi: usize, u: u32, h: isize, left: bool) {
        let Some(g) = self.group(u) else { return };
        let (path, exe) = (g.launch_path(), g.exe());
        let ws: Vec<isize> = self.shown_wins(g, &self.bars[bi]).iter().map(|w| w.hwnd).filter(|w| h == 0 || *w == h).collect();
        let thumbs = self.pops.first().is_some_and(|p| matches!(p.kind, PK::Thumbs(_)) && p.owner.1 == Hit::Task(u, h));
        if !left || held(VK_SHIFT) || ws.is_empty() {
            self.close_pops(0);
            another(&path, &exe, if left && held(VK_CONTROL) && held(VK_SHIFT) { "runas" } else { "" });
        } else if held(VK_CONTROL) || ws.len() == 1 {
            self.close_pops(0);
            let i = ws.iter().position(|&w| w == self.active);
            match i { Some(_) if ws.len() == 1 => tasks::minimize(ws[0]), Some(i) => self.go(ws[(i + 1) % ws.len()]), None => self.go(ws[0]) }
        } else if thumbs && self.pops[0].pinned { self.close_pops(0); } else { self.open_thumbs(bi, Hit::Task(u, h), true); }
    }
    pub fn go(&mut self, h: isize) { self.desktop = false; tasks::activate(h); }

    /// Win+digit
    pub fn nth(&mut self, n: usize, mods: u32) {
        let bi = 0;
        let mut seen = vec![];
        for (h, _) in self.bars.first().map(|b| b.items.clone()).unwrap_or_default() { if let Hit::Task(u, _) = h { if !seen.contains(&u) { seen.push(u); } } }
        let order: Vec<u32> = self.groups.iter().map(|g| g.uid).filter(|u| seen.contains(u)).collect();
        let Some(&u) = order.get(n - 1) else { return };
        if mods & MOD_ALT.0 != 0 { return self.open_jump(bi, u); }
        let Some(g) = self.group(u) else { return };
        let ws: Vec<isize> = g.wins.iter().map(|w| w.hwnd).collect();
        if ws.is_empty() || mods & MOD_SHIFT.0 != 0 { return another(&g.launch_path(), &g.exe(), if mods & MOD_CONTROL.0 != 0 { "runas" } else { "" }); }
        match ws.iter().position(|&w| w == self.active) { Some(_) if ws.len() == 1 => tasks::minimize(ws[0]), Some(i) => self.go(ws[(i + 1) % ws.len()]), None => self.go(ws[0]) }
    }

    // ---------------------------------------------------------------- time

    /// Runs every 15 ms while something moves or the mouse is around.
    fn fast_tick(&mut self) {
        let cur = self.cursor();
        let mut busy = !matches!(self.drag, Drag::None) || !self.pops.is_empty();
        let phase = tray::PROGRESS.lock().unwrap().as_ref().is_some_and(|p| p.values().any(|v| v.0 == 1));
        for i in 0..self.bars.len() {
            let (dx, dy) = self.slide_offset(&self.bars[i]);
            let mut r = self.bars[i].rect;
            (r.left, r.right, r.top, r.bottom) = (r.left + dx, r.right + dx, r.top + dy, r.bottom + dy);
            let over = inside(&r, cur);
            let owns = self.pops.first().is_some_and(|p| p.owner.0 == i);
            let flash = self.groups.iter().any(|g| g.wins.iter().any(|w| w.flash.is_some_and(|f| f.elapsed().as_secs_f32() < 3.6)));
            let hide = self.cfg.autohide;
            let dragging = self.drag != Drag::None;
            let b = &mut self.bars[i];
            if !over && b.press == Hit::None && b.hover != Hit::None { b.hover = Hit::None; b.dirty = true; }
            if over { busy = true; }
            let h = b.hover;
            if h != Hit::None { b.hot.entry(h).or_insert(0.0); }
            let mut moved = false;
            for (k, v) in b.hot.iter_mut() { let t = if *k == h { 1.0f32 } else { 0.0 }; if (*v - t).abs() > 0.001 { *v += (t - *v).clamp(-0.09, 0.14); moved = true; } }
            b.hot.retain(|k, v| *k == h || *v > 0.001);
            if moved || flash || phase { b.dirty = true; busy = true; }
            if hide {
                let keep = over || owns || dragging || flash;
                if keep { b.away = None; } else if b.away.is_none() { b.away = Some(Instant::now()); }
                let target = if b.away.is_some_and(|a| a.elapsed().as_millis() > 400) { 1.0 } else if keep { 0.0 } else { b.slide.round() };
                if b.slide != target { b.slide = if b.slide < target { (b.slide + 0.09).min(1.0) } else { (b.slide - 0.09).max(0.0) }; b.dirty = true; }
                if b.slide != target || b.slide < 1.0 { busy = true; }
            }
        }
        self.flush();
        self.hover_timers(cur);
        self.pops_tick(cur);
        if !busy && self.pops.is_empty() { self.fast = false; unsafe { let _ = KillTimer(Some(self.ctl), 1); } }
    }

    fn hover_timers(&mut self, cur: POINT) {
        if self.drag != Drag::None && !matches!(self.drag, Drag::Maybe(_)) { return; }
        let ms = self.hover_at.elapsed().as_millis();
        let Some(bi) = self.bars.iter().position(|b| b.hover != Hit::None) else {
            self.hide_tip();
            if self.peeking == -1 { self.set_peek(0); }
            return;
        };
        let hit = self.bars[bi].hover;
        let thumbs = self.pops.first().filter(|p| matches!(p.kind, PK::Thumbs(_))).map(|p| p.owner);
        let menu = self.pops.first().is_some() && thumbs.is_none();
        if menu { return; }
        if let Hit::Task(u, h) = hit {
            let has = self.group(u).is_some_and(|g| self.shown_wins(g, &self.bars[bi]).iter().any(|w| h == 0 || w.hwnd == h));
            if has { if thumbs != Some((bi, hit)) && ms > if thumbs.is_some() { 60 } else { 400 } && self.bars[bi].press == Hit::None { self.open_thumbs(bi, hit, false); } }
            else if thumbs.is_some() && ms > 60 { self.close_pops(0); }
            if has { self.hide_tip(); return; }
        }
        if hit == Hit::Desktop && self.cfg.peek && ms > 500 && self.peeking == 0 && !self.desktop { self.set_peek(-1); }
        if hit != Hit::Desktop && self.peeking == -1 { self.set_peek(0); }
        if ms > 600 && self.tip_for != hit { let _ = cur; self.show_tip(bi, hit); }
    }
    /// 0 none, -1 desktop, otherwise a window
    pub fn set_peek(&mut self, h: isize) {
        if self.peeking == h { return; }
        // The peeked window goes right below this one, so name the blur sheet, not the popup in front of it.
        let above = self.pops.first().map(|p| if p.back.is_invalid() { p.h } else { p.back }).or(self.bars.first().map(|b| b.h)).unwrap_or_default();
        if h == 0 { shell::peek(false, HWND::default(), HWND::default(), self.peeking == -1); }
        else { shell::peek(true, if h == -1 { HWND::default() } else { hwnd(h) }, above, h == -1); }
        self.ghosts(h == -1);
        self.peeking = h;
    }

    /// Outlines where the windows were, while the desktop shows through.
    fn ghosts(&mut self, on: bool) {
        for g in self.ghost.drain(..) { unsafe { let _ = DestroyWindow(g); } }
        if !on { return; }
        let Some(bar) = self.bars.first().map(|b| b.h) else { return };
        let wins: Vec<RECT> = tasks::list_windows().into_iter().map(hwnd).filter(|h| unsafe { !IsIconic(*h).as_bool() }).filter_map(shell::frame).collect();
        for m in monitors() {
            let (r, s) = (m.3, m.4);
            let mut c = Canvas::new(r.right - r.left, r.bottom - r.top);
            let mut any = false;
            for f in wins.iter().rev().filter(|f| f.left < r.right && f.right > r.left && f.top < r.bottom && f.bottom > r.top) { any = true; theme::ghost(&mut c, R::new((f.left - r.left) as f32, (f.top - r.top) as f32, (f.right - f.left) as f32, (f.bottom - f.top) as f32), s); }
            if !any { continue; }
            unsafe {
                let Ok(h) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("Oxide7Glass"), None, WS_POPUP, r.left, r.top, 1, 1, None, None, Some(inst()), None) else { continue };
                shell::no_peek(h);
                present(h, &c.pm, r.left, r.top, 255);
                let _ = SetWindowPos(h, Some(bar), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                self.ghost.push(h);
            }
        }
    }

    fn slow_tick(&mut self) {
        self.tick += 1;
        if self.limit.is_some_and(|l| self.start_time.elapsed() > l) { unsafe { PostQuitMessage(0); } return; }
        if let Some(h) = shell::real_tray() {
            if self.last_tray != id(h) { self.last_tray = id(h); shell::set_explorer_state(ABS_AUTOHIDE); self.place_bars(); }
        }
        shell::hide_explorer();
        tray::raise();
        self.refresh();
        self.fullscreen();
        if tray::prune() { self.relayout(); }
        let t = time_text(false);
        if self.bars.iter().any(|b| b.clock.first() != Some(&t)) { self.relayout(); }
        for p in 0..self.pops.len() { if matches!(self.pops[p].kind, PK::Clock(_)) { self.draw_pop(p); } }
        if self.cfg.autohide || self.bars.iter().any(|b| b.hover != Hit::None) { self.start_ticks(); }
        if self.tick % 5 == 0 { self.recolor(); }
        if self.tick % 600 == 0 { self.load_data(); }
    }
    pub fn load_data(&self) {
        let c = id(self.ctl);
        startdata::load_async(move |d| { *DATA.lock().unwrap() = Some(d); unsafe { let _ = PostMessageW(Some(hwnd(c)), WM_DATA, WPARAM(0), LPARAM(0)); } });
    }
    /// Step aside for games and full screen video on the same monitor.
    fn fullscreen(&mut self) {
        let f = unsafe { GetForegroundWindow() };
        let mut r = RECT::default();
        unsafe { let _ = GetWindowRect(f, &mut r); }
        let c = class_of(f);
        let shellish = matches!(c.as_str(), "Progman" | "WorkerW" | "Windows.UI.Core.CoreWindow" | "XamlExplorerHostIslandWindow" | "MultitaskingViewFrame" | "ForegroundStaging" | "Oxide7Popup") || pid_of(f) == std::process::id();
        let mon = tasks::monitor_of(id(f));
        // A maximized window with a caption only covers the bar while work areas settle.
        let max = unsafe { IsZoomed(f).as_bool() && GetWindowLongPtrW(f, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 };
        for b in &mut self.bars {
            let covers = !shellish && !max && !f.is_invalid() && mon == b.mon && r.left <= b.mr.left && r.top <= b.mr.top && r.right >= b.mr.right && r.bottom >= b.mr.bottom;
            // Another program in front on a different monitor leaves a covered bar as it is.
            let full = covers || b.full && mon != b.mon && !shellish;
            if full != b.full { b.full = full; unsafe { let _ = ShowWindow(b.h, if full { SW_HIDE } else { SW_SHOWNA }); } }
        }
    }

    fn foreground(&mut self) {
        let f = unsafe { GetForegroundWindow() };
        if pid_of(f) == std::process::id() { return; }
        let root = id(unsafe { GetAncestor(f, GA_ROOTOWNER) });
        let known = |a: &App, h: isize| a.groups.iter().any(|g| g.wins.iter().any(|w| w.hwnd == h));
        let a = if known(self, id(f)) { id(f) } else if known(self, root) { root } else { 0 };
        if a != self.active || a != 0 {
            self.active = a;
            if a != 0 { self.desktop = false; }
            for g in &mut self.groups { for w in &mut g.wins { if w.hwnd == a { w.flash = None; } } }
            self.dirty();
            self.flush();
        }
        self.fullscreen();
    }

    /// Keeps maximized windows honest after the bar moved.
    fn setting_changed(&mut self) {
        let now: Vec<_> = monitors().into_iter().filter(|m| self.cfg.all_monitors || m.2).collect();
        let same = now.len() == self.bars.len() && now.iter().zip(&self.bars).all(|(m, b)| m.0 == b.mon && m.1 == b.name && m.3 == b.mr && m.4 == b.s);
        if !same { self.close_pops(0); self.build_bars(); self.skin = None; self.load_pins(); self.refresh(); }
    }
    pub fn apply(&mut self, mut n: Config) {
        (n.pins, n.start_pins, n.shown, n.explorer_state) = (self.cfg.pins.clone(), self.cfg.start_pins.clone(), self.cfg.shown.clone(), self.cfg.explorer_state);
        let small = n.small != self.cfg.small;
        self.cfg = n;
        self.cfg.save();
        keys::ENABLED.store(self.cfg.winkey, std::sync::atomic::Ordering::Relaxed);
        crate::flip::ENABLED.store(self.cfg.flip, std::sync::atomic::Ordering::Relaxed);
        self.skin = None;
        self.orb = theme::load_orb(&self.cfg.orb);
        self.recolor();
        self.close_pops(0);
        self.build_bars();
        if small { let px = self.icon_px; for g in &mut self.groups { for w in &mut g.wins { w.icon = tasks::window_icon(w, px); } } self.load_pins(); }
        self.relayout();
        self.start_ticks();
    }
    pub fn open_dialog(&self, bi: usize, tab: usize) {
        let ms = monitors();
        let v = ms.iter().enumerate().map(|(i, m)| (m.1.clone(), format!("Display {}{}", i + 1, if m.2 { " (main)" } else { "" }))).collect();
        let b = &self.bars[bi];
        dialog::open(self.ctl, self.cfg.clone(), v, POINT { x: (b.mr.left + b.mr.right) / 2, y: (b.mr.top + b.mr.bottom) / 2 }, b.s, tab);
    }

    // ---------------------------------------------------------------- arranging windows

    pub fn arrange(&mut self, name: &str, only: Option<Vec<isize>>) {
        let all: Vec<isize> = tasks::list_windows().into_iter().filter(|h| only.as_ref().is_none_or(|o| o.contains(h)) && unsafe { !IsIconic(hwnd(*h)).as_bool() }).collect();
        let mut saved = vec![];
        for &h in &all {
            let mut p = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            unsafe { if GetWindowPlacement(hwnd(h), &mut p).is_ok() { saved.push((h, p)); } }
        }
        for m in monitors() {
            let v: Vec<HWND> = all.iter().filter(|h| tasks::monitor_of(**h) == m.0).map(|h| hwnd(*h)).collect();
            if v.is_empty() { continue; }
            let wa = work_area(m.0);
            // These calls wait for every window, so a hung program must not take the bar with it.
            let (n, ids) = (name.to_string(), v.iter().map(|h| id(*h)).collect::<Vec<_>>());
            std::thread::spawn(move || unsafe {
                let v: Vec<HWND> = ids.into_iter().map(hwnd).collect();
                for h in &v { if IsZoomed(*h).as_bool() { let _ = ShowWindow(*h, SW_RESTORE); } }
                match n.as_str() { "Cascade" => { CascadeWindows(None, MDITILE_ZORDER, Some(&wa), Some(&v)); } "Show Stacked" => { TileWindows(None, MDITILE_HORIZONTAL, Some(&wa), Some(&v)); } _ => { TileWindows(None, MDITILE_VERTICAL, Some(&wa), Some(&v)); } }
            });
        }
        self.undo = Some((name.into(), saved));
    }
    pub fn undo_arrange(&mut self) { if let Some((_, v)) = self.undo.take() { for (h, mut p) in v { p.flags |= WPF_ASYNCWINDOWPLACEMENT; unsafe { let _ = SetWindowPlacement(hwnd(h), &p); } } } }

    // ---------------------------------------------------------------- controller messages

    fn shell_event(&mut self, code: u32, h: isize) {
        match code & 0x7FFF {
            1 | 2 | 13 | 16 => self.refresh(),
            4 => { self.refresh(); self.foreground(); }
            6 => {
                if code & 0x8000 != 0 { let a = self.active; for g in &mut self.groups { for w in &mut g.wins { if w.hwnd == h && h != a && w.flash.is_none() { w.flash = Some(Instant::now()); } } } self.start_ticks(); self.dirty(); self.flush(); }
                else { self.redescribe(h); }
            }
            _ => {}
        }
    }
    fn message(&mut self, m: u32, wp: WPARAM, lp: LPARAM) {
        if m == self.shellhook { return self.shell_event(wp.0 as u32, lp.0); }
        if m == self.created && self.created != 0 { return shell::hide_explorer(); }
        match m {
            WM_TIMER if wp.0 == 1 => self.fast_tick(),
            WM_TIMER => self.slow_tick(),
            WM_REFRESH => { REFRESHING.store(false, std::sync::atomic::Ordering::Relaxed); self.refresh(); self.foreground(); }
            WM_DEACTIVATED => { let f = unsafe { GetForegroundWindow() }; if !self.pops.iter().any(|p| p.h == f) && !self.pops.first().is_some_and(|p| matches!(p.kind, PK::Thumbs(_))) { self.close_pops(0); } }
            WM_DATA => { if let Some(d) = DATA.lock().unwrap().take() { self.data = Arc::new(d); } self.start_data_changed(); }
            WM_PICKED => { if let Some(p) = PICKED.lock().unwrap().take() { if !self.cfg.toolbars.contains(&p) { self.cfg.toolbars.push(p); self.cfg.save(); self.relayout(); } } }
            sys::WM_SYS => { if let Some(s) = *sys::STATE.lock().unwrap() { let l = s.battery.is_some() != self.sys.battery.is_some(); self.sys = s; if l { self.relayout(); } } self.dirty(); self.flush(); for p in 0..self.pops.len() { if matches!(self.pops[p].kind, PK::Volume(_)) { self.draw_pop(p); } } }
            tray::WM_TRAY_CHANGED => { self.relayout(); if tray::PROGRESS.lock().unwrap().as_ref().is_some_and(|p| p.values().any(|v| v.0 == 1)) { self.start_ticks(); } for p in 0..self.pops.len() { if matches!(self.pops[p].kind, PK::Overflow(_)) { self.draw_pop(p); } } }
            startdata::WM_ICONS => for p in 0..self.pops.len() { self.draw_pop(p); },
            startdata::WM_RESULTS => self.start_results(),
            dialog::WM_CONFIG => { let n = dialog::NEW.lock().unwrap().take(); if let Some(n) = n { self.apply(n); } }
            // For the test script, which has no keyboard.
            dialog::WM_DIALOG if wp.0 >= 3 => if TEST.load(std::sync::atomic::Ordering::Relaxed) { match wp.0 { 3 => crate::flip::step(lp.0, false), 4 => crate::flip::finish(), _ => crate::flip::cancel() } },
            dialog::WM_DIALOG => if wp.0 == 1 { unsafe { PostQuitMessage(0); } } else { self.customize(); },
            WM_HOTKEY => { let n = keys::PENDING.swap(0, std::sync::atomic::Ordering::Relaxed); if n == 0 { self.toggle_start(); } else if n == keys::FLIP { crate::flip::finish(); } else if n == keys::NATIVE { self.close_pops(0); shell::native_start(); } else { self.nth(n as usize, lp.0 as u32 & 0xFFFF); } }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => { self.setting_changed(); self.recolor(); }
            WM_DWMCOLORIZATIONCOLORCHANGED => self.recolor(),
            _ => {}
        }
    }
}
fn btn_of(m: u32) -> tray::Btn { match m { WM_RBUTTONDOWN | WM_RBUTTONUP => tray::Btn::Right, WM_MBUTTONDOWN | WM_MBUTTONUP => tray::Btn::Middle, _ => tray::Btn::Left } }
pub fn tool_name(t: &str) -> String { match t { "address" => "Address".into(), "links" => "Links".into(), "tablet" => "Tablet PC Input Panel".into(), "desktop" => "Desktop".into(), t => t.trim_end_matches('\\').rsplit('\\').next().unwrap_or(t).into() } }

static REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Start one more of a program. Explorer would only bring up a window it already has, unless told otherwise.
fn another(path: &str, exe: &str, verb: &str) {
    if verb.is_empty() && exe.to_lowercase().ends_with("\\explorer.exe") { launch("explorer.exe", "/n,", ""); } else { launch(path, "", verb); }
}

/// Explorer brings its own taskbar back now and then, for example when a program flashes: send it away at once.
unsafe extern "system" fn shown_event(_: HWINEVENTHOOK, _: u32, h: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj != 0 { return; }
    let mut b = [0u16; 32];
    let n = GetClassNameW(h, &mut b) as usize;
    if matches!(String::from_utf16_lossy(&b[..n]).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") { let _ = ShowWindowAsync(h, SW_HIDE); }
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, _: u32, _: HWND, obj: i32, _: i32, _: u32, _: u32) {
    if obj == 0 && !REFRESHING.swap(true, std::sync::atomic::Ordering::Relaxed) { let _ = PostMessageW(Some(hwnd(CTL.get())), WM_REFRESH, WPARAM(0), LPARAM(0)); }
}

/// In test runs only input marked by the test script counts, so the person at the machine and the script stay apart.
pub static TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn foreign(wp: WPARAM) -> bool { TEST.load(std::sync::atomic::Ordering::Relaxed) && wp.0 & 0x8000 == 0 }

pub fn xy(lp: LPARAM) -> (i32, i32) { (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32) }

unsafe extern "system" fn ctl_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_ENDSESSION && wp.0 != 0 { shell::restore_explorer(); return LRESULT(0); }
    if m >= WM_APP || matches!(m, WM_TIMER | WM_HOTKEY | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED | WM_DWMCOLORIZATIONCOLORCHANGED) {
        // Busy further up the stack: come back later, except for timers which repeat anyway.
        if with(|a| a.message(m, wp, lp)).is_none() && m != WM_TIMER && !matches!(m, WM_SETTINGCHANGE) { let _ = PostMessageW(Some(h), m, wp, lp); }
        if m >= WM_APP || m == WM_TIMER || m == WM_HOTKEY { return LRESULT(0); }
    }
    DefWindowProcW(h, m, wp, lp)
}
unsafe extern "system" fn bar_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_APPBAR => { let _ = PostMessageW(Some(hwnd(CTL.get())), WM_REFRESH, WPARAM(0), LPARAM(0)); return LRESULT(0); }
        WM_SETCURSOR => {
            let c = with(|a| a.bars.iter().find(|b| b.h == h).map(|b| if b.hover == Hit::Resize { if b.edge.0.vertical() { IDC_SIZEWE } else { IDC_SIZENS } } else { IDC_ARROW })).flatten().unwrap_or(IDC_ARROW);
            SetCursor(LoadCursorW(None, c).ok());
            return LRESULT(1);
        }
        WM_MOUSEMOVE..=WM_MOUSEWHEEL => {
            if foreign(wp) { return LRESULT(0); }
            // A quick second press of these buttons is just another press.
            let m = match m { WM_MBUTTONDBLCLK => WM_MBUTTONDOWN, WM_RBUTTONDBLCLK => WM_RBUTTONDOWN, m => m };
            let (mut x, mut y) = xy(lp);
            if m == WM_MOUSEWHEEL { let mut p = POINT { x, y }; let _ = ScreenToClient(h, &mut p); (x, y) = (p.x, p.y); }
            with(|a| if let Some(i) = a.bars.iter().position(|b| b.h == h) { a.bar_mouse(i, m, x, y, (wp.0 >> 16) as i16 as i32); });
            return LRESULT(0);
        }
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    DefWindowProcW(h, m, wp, lp)
}

pub fn run(test: bool, limit: Option<u64>, takeover: bool) {
    TEST.store(test, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        let i = inst();
        for (n, f) in [(w!("Oxide7Controller"), ctl_proc as unsafe extern "system" fn(_, _, _, _) -> _), (w!("Oxide7"), bar_proc), (w!("Oxide7Popup"), pop_proc), (w!("Oxide7Glass"), glass_proc)] {
            RegisterClassW(&WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(f), hInstance: i, lpszClassName: n, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        }
        let ctl = CreateWindowExW(WS_EX_TOOLWINDOW, w!("Oxide7Controller"), None, WS_POPUP, 0, 0, 0, 0, None, None, Some(i), None).unwrap();
        CTL.set(id(ctl));
        startdata::NOTIFY.store(id(ctl), std::sync::atomic::Ordering::Relaxed);
        let mut cfg = Config::load();
        if takeover {
            // Save the original state before touching anything, so the watchdog can always undo it.
            if cfg.explorer_state.is_none() { cfg.explorer_state = Some(shell::explorer_state()); cfg.save(); }
            shell::spawn_watchdog();
        }
        if cfg.start_pins.is_empty() { cfg.start_pins = startdata::open_shell_pins(); }
        let tip = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("Oxide7Popup"), None, WS_POPUP, 0, 0, 1, 1, None, None, Some(i), None).unwrap();
        shell::no_peek(tip);
        keys::ENABLED.store(cfg.winkey, std::sync::atomic::Ordering::Relaxed);
        crate::flip::ENABLED.store(cfg.flip, std::sync::atomic::Ordering::Relaxed);
        LOOK.store(crate::accent::look(&cfg), std::sync::atomic::Ordering::Relaxed);
        let now = Instant::now();
        let mut a = App { cfg, ctl, bars: vec![], fonts: Fonts::new(), groups: vec![], sys: Default::default(), active: 0, pops: vec![], tip, tip_for: Hit::None, data: Default::default(), test, fake: POINT { x: -9999, y: -9999 },
            drag: Drag::None, uid: 0, icon_px: 32, fast: false, hover_at: now, close_at: None, peeking: 0, ghost: vec![], desktop: false, undo: None, t0: now, tick: 0, last_tray: shell::real_tray().map_or(0, id), shellhook: RegisterWindowMessageW(w!("SHELLHOOK")), created: RegisterWindowMessageW(w!("TaskbarCreated")),
            skin: None, orb: None, glass: [0; 4], dbl: (now, Hit::None), start_time: now, limit: limit.map(Duration::from_secs), open_folders: Default::default() };
        a.recolor();
        a.orb = theme::load_orb(&a.cfg.orb);
        tray::start(ctl);
        a.build_bars();
        // Our space is reserved first, so the work area never changes and no window jumps.
        if takeover { shell::set_explorer_state(ABS_AUTOHIDE); shell::hide_explorer(); a.reserve(); }
        a.load_pins();
        a.refresh();
        a.foreground();
        a.load_data();
        APP.with(|x| *x.borrow_mut() = Some(a));
        sys::start(id(ctl));
        keys::start(ctl);
        let _ = RegisterShellHookWindow(ctl);
        let mut hooks = vec![];
        for (x, y) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED)] { hooks.push(SetWinEventHook(x, y, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)); }
        if takeover { hooks.push(SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(shown_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)); shell::hide_explorer(); }
        SetTimer(Some(ctl), 2, 1000, None);
        if takeover { tray::announce(); }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
        // Orderly exit: release our space, drop our tray, hand everything back.
        for h in hooks { let _ = UnhookWinEvent(h); }
        if takeover { shell::restore_explorer(); }
        let a = APP.with(|x| x.borrow_mut().take());
        if let Some(mut a) = a { a.set_peek(0); a.close_pops(0); for b in &a.bars { shell::appbar_remove(b.h); let _ = DestroyWindow(b.h); } }
        tray::stop();
        if takeover { tray::announce(); }
    }
}
