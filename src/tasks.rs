//! Running windows, pinned programs and how they group into buttons.
use crate::gfx::Icon;
use crate::util::*;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct Win { pub hwnd: isize, pub title: String, pub aumid: Option<String>, pub exe: String, pub icon: Option<Rc<Icon>>, pub monitor: isize, pub flash: Option<std::time::Instant> }
#[derive(Clone, Debug)]
pub struct Pin { pub path: String, pub name: String, pub target: String, pub aumid: Option<String> }
pub struct Group { pub uid: u32, pub pin: Option<Pin>, pub wins: Vec<Win>, pub icon: Option<Rc<Icon>> }

impl Group {
    pub fn name(&self) -> String {
        if let Some(p) = &self.pin { return p.name.clone(); }
        let Some(w) = self.wins.first() else { return String::new() };
        if let Some(a) = w.aumid.as_ref().filter(|a| a.contains('!')) {
            if let Some(i) = shell_item(&format!("shell:AppsFolder\\{a}")) { return item_name(&i, SIGDN_NORMALDISPLAY); }
        }
        file_description(&w.exe).unwrap_or_else(|| w.title.clone())
    }
    pub fn aumid(&self) -> Option<String> { self.wins.iter().find_map(|w| w.aumid.clone()).or(self.pin.as_ref().and_then(|p| p.aumid.clone())) }
    pub fn exe(&self) -> String { self.wins.first().map(|w| w.exe.clone()).or(self.pin.as_ref().map(|p| p.target.clone())).unwrap_or_default() }
    /// What to run for "open another one".
    pub fn launch_path(&self) -> String {
        if let Some(p) = &self.pin { return p.path.clone(); }
        match self.aumid().filter(|a| a.contains('!')) { Some(a) => format!("shell:AppsFolder\\{a}"), None => self.exe() }
    }
}

pub fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::*;
    unsafe {
        let f = w(path);
        let n = GetFileVersionInfoSizeW(p(&f), None);
        if n == 0 { return None; }
        let mut b = vec![0u8; n as usize];
        GetFileVersionInfoW(p(&f), None, n, b.as_mut_ptr() as *mut _).ok()?;
        let (mut q, mut l) = (std::ptr::null_mut(), 0u32);
        let mut lang = 0x040904B0u32;
        if VerQueryValueW(b.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut q, &mut l).as_bool() && l >= 4 {
            let t = *(q as *const [u16; 2]);
            lang = (t[0] as u32) << 16 | t[1] as u32;
        }
        let k = w(&format!("\\StringFileInfo\\{lang:08x}\\FileDescription"));
        if !VerQueryValueW(b.as_ptr() as *const _, p(&k), &mut q, &mut l).as_bool() || l == 0 { return None; }
        let s = from_w(std::slice::from_raw_parts(q as *const u16, l as usize)).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

pub fn wants_button(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() { return false; }
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let app = ex.contains(WS_EX_APPWINDOW);
        if !app && (ex.contains(WS_EX_TOOLWINDOW) || ex.contains(WS_EX_NOACTIVATE)) { return false; }
        if !app && GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) { return false; }
        if !GetPropW(h, w!("ITaskList_Deleted")).is_invalid() { return false; }
        let mut c = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as *mut _, 4);
        if c != 0 { return false; }
        !matches!(class_of(h).as_str(), "Windows.UI.Core.CoreWindow" | "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

/// Top-level windows that belong on a taskbar, front to back.
pub fn list_windows() -> Vec<isize> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        if wants_button(h) { (*(l.0 as *mut Vec<isize>)).push(id(h)); }
        true.into()
    }
    let mut v: Vec<isize> = vec![];
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    v
}

pub fn monitor_of(h: isize) -> isize { unsafe { MonitorFromWindow(hwnd(h), MONITOR_DEFAULTTONEAREST).0 as isize } }

pub fn describe(h: isize, px: i32) -> Win {
    let hw = hwnd(h);
    let (exe, pkg) = process_info(pid_of(hw));
    let mut aumid = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hw).ok().and_then(|s| store_str(&s, &APP_ID)) }.or(pkg);
    if aumid.is_none() && exe.to_lowercase().ends_with("\\explorer.exe") { aumid = Some("Microsoft.Windows.Explorer".into()); }
    let mut w = Win { hwnd: h, title: title_of(hw), aumid, exe, icon: None, monitor: monitor_of(h), flash: None };
    w.icon = window_icon(&w, px);
    w
}

pub fn window_icon(win: &Win, px: i32) -> Option<Rc<Icon>> {
    unsafe {
        let h = hwnd(win.hwnd);
        if let Some(a) = win.aumid.as_ref().filter(|a| a.contains('!')) {
            if let Some(i) = icon_for(&format!("shell:AppsFolder\\{a}"), px) { return Some(Rc::new(i)); }
        }
        let get = |k: u32| {
            let mut r = 0usize;
            SendMessageTimeoutW(h, WM_GETICON, WPARAM(k as usize), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 80, Some(&mut r));
            r
        };
        let mut ic = get(ICON_BIG);
        if ic == 0 { ic = GetClassLongPtrW(h, GCLP_HICON); }
        if ic == 0 { ic = get(ICON_SMALL2); }
        if ic == 0 { ic = GetClassLongPtrW(h, GCLP_HICONSM); }
        let own = if ic != 0 { Icon::from_hicon(HICON(ic as *mut _)) } else { None };
        // Programs hand out 32 pixel icons; at higher scaling the executable usually has a sharper one.
        let host = win.exe.rsplit('\\').next().unwrap_or("").to_lowercase();
        let hosted = ["mmc.exe", "javaw.exe", "java.exe", "rundll32.exe", "pythonw.exe", "python.exe", "applicationframehost.exe"].contains(&host.as_str());
        if (own.is_none() || !hosted) && own.as_ref().is_none_or(|i| (i.pm.width() as i32) < px) {
            if let Some(i) = file_icon(&win.exe, 0, px) { return Some(Rc::new(i)); }
        }
        own.map(Rc::new)
    }
}

pub fn make_pin(path: &str) -> Option<Pin> {
    let item = shell_item(path)?;
    let name = item_name(&item, SIGDN_NORMALDISPLAY);
    if let Some(a) = path.strip_prefix("shell:AppsFolder\\") {
        return Some(Pin { path: path.into(), name, target: String::new(), aumid: Some(a.into()) });
    }
    if !path.to_lowercase().ends_with(".lnk") { return Some(Pin { path: path.into(), name, target: path.into(), aumid: None }); }
    let l = load_link(path)?;
    let mut aumid = unsafe { SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(p(&w(path)), None, GPS_DEFAULT).ok().and_then(|s| store_str(&s, &APP_ID)) }.or(l.aumid);
    if aumid.is_none() && path.to_lowercase().ends_with("file explorer.lnk") { aumid = Some("Microsoft.Windows.Explorer".into()); }
    Some(Pin { path: path.into(), name: name.trim_end_matches(".lnk").into(), target: l.target, aumid })
}

/// The pins of the real Windows taskbar, in order, from the `Favorites` item list.
pub fn windows_pins() -> Vec<String> {
    let Some(b) = reg_bytes(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband", "Favorites") else { return vec![] };
    let mut v = vec![];
    for (s, e) in favorites(&b) {
        unsafe {
            let pidl = b[s..e].as_ptr() as *const ITEMIDLIST;
            let Ok(i) = SHCreateItemFromIDList::<IShellItem>(pidl) else { continue };
            let path = item_name(&i, SIGDN_FILESYSPATH);
            let name = if path.is_empty() { item_name(&i, SIGDN_DESKTOPABSOLUTEPARSING) } else { path };
            // Packaged apps come back as "::{4234d49b-...}\AUMID".
            let name = match name.rsplit_once('\\') { Some((a, b)) if a.to_lowercase().contains("4234d49b-0245-4df3-b780-3893943456e1") => format!("shell:AppsFolder\\{b}"), _ => name };
            if !name.is_empty() && shell_item(&name).is_some() { v.push(name); }
        }
    }
    v
}
/// Byte ranges of the item lists: each entry is a zero byte, a u32 size, then the list; 0xFF ends it.
fn favorites(b: &[u8]) -> Vec<(usize, usize)> {
    let (mut o, mut v) = (0, vec![]);
    while o + 5 <= b.len() && b[o] == 0 {
        let n = u32::from_le_bytes(b[o + 1..o + 5].try_into().unwrap()) as usize;
        let (s, e) = (o + 5, o + 5 + n);
        // Every item list has to end in a zero terminator inside its own bounds.
        if n < 2 || e > b.len() || !valid_pidl(&b[s..e]) { break; }
        v.push((s, e));
        o = e;
    }
    v
}
fn valid_pidl(b: &[u8]) -> bool {
    let mut o = 0;
    while o + 2 <= b.len() {
        let n = u16::from_le_bytes([b[o], b[o + 1]]) as usize;
        if n == 0 { return true; }
        if n < 2 { return false; }
        o += n;
    }
    false
}

pub fn matches(pin: &Pin, w: &Win) -> bool {
    if let (Some(a), Some(b)) = (&pin.aumid, &w.aumid) { return a.eq_ignore_ascii_case(b); }
    !pin.target.is_empty() && pin.target.eq_ignore_ascii_case(&w.exe)
}
pub fn same_app(a: &Win, b: &Win) -> bool {
    match (&a.aumid, &b.aumid) { (Some(x), Some(y)) => x.eq_ignore_ascii_case(y), (None, None) => !a.exe.is_empty() && a.exe.eq_ignore_ascii_case(&b.exe), _ => false }
}

pub fn activate(h: isize) {
    unsafe {
        let h = hwnd(h);
        if IsIconic(h).as_bool() { let _ = ShowWindowAsync(h, SW_RESTORE); }
        let t = GetLastActivePopup(h);
        let t = if !t.is_invalid() && IsWindowVisible(t).as_bool() { t } else { h };
        if !SetForegroundWindow(t).as_bool() { SwitchToThisWindow(t, true); }
    }
}
pub fn minimize(h: isize) { unsafe { let _ = ShowWindowAsync(hwnd(h), SW_MINIMIZE); } }
pub fn close(h: isize) { unsafe { let _ = PostMessageW(Some(hwnd(h)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)); } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn favorites_stops_on_garbage() {
        let item = [0u8, 6, 0, 0, 0, 4, 0, 9, 9, 0, 0];
        let mut b = item.to_vec();
        b.extend(item);
        b.push(0xFF);
        assert_eq!(favorites(&b), vec![(5, 11), (16, 22)]);
        assert_eq!(favorites(&[0, 255, 255, 0, 0, 1]), vec![]);
        // Terminator missing
        assert_eq!(favorites(&[0, 4, 0, 0, 0, 200, 0, 1, 1]), vec![]);
    }
}
