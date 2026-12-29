//! Small Win32 helpers shared by every module.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::gfx::Icon;

pub const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
pub const TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };

pub fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn p(s: &[u16]) -> PCWSTR { PCWSTR(s.as_ptr()) }
pub fn from_w(s: &[u16]) -> String { String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]) }
pub fn hwnd(h: isize) -> HWND { HWND(h as *mut _) }
pub fn id(h: HWND) -> isize { h.0 as isize }
pub fn take(s: PWSTR) -> String {
    unsafe {
        if s.is_null() { return String::new(); }
        let r = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as *const _));
        r
    }
}
pub fn build() -> u32 {
    use std::sync::OnceLock;
    static B: OnceLock<u32> = OnceLock::new();
    *B.get_or_init(|| reg_str(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.parse().ok()).unwrap_or(19045))
}
pub fn is_win11() -> bool { build() >= 22000 }

pub fn reg_bytes(root: HKEY, key: &str, val: &str) -> Option<Vec<u8>> {
    unsafe {
        let (k, v) = (w(key), w(val));
        let mut n = 0u32;
        if RegGetValueW(root, p(&k), p(&v), RRF_RT_ANY, None, None, Some(&mut n)).is_err() { return None; }
        let mut b = vec![0u8; n as usize + 2];
        n = b.len() as u32;
        if RegGetValueW(root, p(&k), p(&v), RRF_RT_ANY, None, Some(b.as_mut_ptr() as *mut _), Some(&mut n)).is_err() { return None; }
        b.truncate(n as usize);
        Some(b)
    }
}
pub fn reg_str(root: HKEY, key: &str, val: &str) -> Option<String> {
    let b = reg_bytes(root, key, val)?;
    Some(from_w(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
}

pub fn pid_of(h: HWND) -> u32 { let mut p = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut p)); } p }
pub fn class_of(h: HWND) -> String { let mut b = [0u16; 128]; let n = unsafe { GetClassNameW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }
pub fn title_of(h: HWND) -> String { let mut b = [0u16; 512]; let n = unsafe { GetWindowTextW(h, &mut b) }; String::from_utf16_lossy(&b[..n.max(0) as usize]) }

/// (exe path, packaged AUMID) of a process.
pub fn process_info(pid: u32) -> (String, Option<String>) {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return Default::default() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let exe = if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() };
        let mut b = [0u16; 512];
        let mut n = b.len() as u32;
        let aumid = (windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId(h, &mut n, Some(PWSTR(b.as_mut_ptr()))) == ERROR_SUCCESS).then(|| from_w(&b));
        let _ = CloseHandle(h);
        (exe, aumid)
    }
}

pub fn store_str(s: &IPropertyStore, k: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let v = s.GetValue(k).ok()?;
        let t = take(PropVariantToStringAlloc(&v).ok()?);
        (!t.is_empty()).then_some(t)
    }
}

pub fn shell_item(name: &str) -> Option<IShellItem> { let n = w(name); unsafe { SHCreateItemFromParsingName(p(&n), None).ok() } }
pub fn item_name(i: &IShellItem, k: SIGDN) -> String { unsafe { i.GetDisplayName(k).map(take).unwrap_or_default() } }
pub fn item_icon(i: &IShellItem, size: i32) -> Option<Icon> {
    unsafe {
        let f: IShellItemImageFactory = i.cast().ok()?;
        let b = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let r = Icon::from_hbitmap(b);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(b.into());
        r
    }
}
pub fn icon_for(name: &str, size: i32) -> Option<Icon> { item_icon(&shell_item(name)?, size) }

#[derive(Default, Clone, Debug)]
pub struct Link { pub target: String, pub args: String, pub icon: String, pub icon_index: i32, pub title: String, pub desc: String, pub aumid: Option<String> }
pub fn read_link(l: &IShellLinkW) -> Link {
    unsafe {
        let mut r = Link::default();
        let mut b = [0u16; 1024];
        if l.GetPath(&mut b, std::ptr::null_mut(), 0).is_ok() { r.target = from_w(&b); }
        b.fill(0);
        if l.GetArguments(&mut b).is_ok() { r.args = from_w(&b); }
        b.fill(0);
        if l.GetIconLocation(&mut b, &mut r.icon_index).is_ok() { r.icon = expand(&from_w(&b)); }
        b.fill(0);
        if l.GetDescription(&mut b).is_ok() { r.desc = from_w(&b); }
        if let Ok(s) = l.cast::<IPropertyStore>() {
            r.title = store_str(&s, &TITLE).unwrap_or_default();
            r.aumid = store_str(&s, &APP_ID);
        }
        for t in [&mut r.title, &mut r.desc] { if t.starts_with('@') {
            let mut o = [0u16; 512];
            if SHLoadIndirectString(p(&w(t)), &mut o, None).is_ok() { *t = from_w(&o); }
        } }
        r
    }
}
pub fn load_link(path: &str) -> Option<Link> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(p(&w(path)), STGM_READ).ok()?;
        Some(read_link(&l))
    }
}
pub fn expand(s: &str) -> String {
    let mut o = String::new();
    let mut it = s.split('%');
    o += it.next().unwrap_or("");
    while let Some(v) = it.next() {
        match (std::env::var(v), it.next()) {
            (Ok(x), Some(rest)) => { o += &x; o += rest; }
            (_, r) => { o += "%"; o += v; if let Some(r) = r { o += "%"; o += r; } }
        }
    }
    o
}
/// Icon number `index` (negative: resource id) of a file.
pub fn file_icon(path: &str, index: i32, size: i32) -> Option<Icon> {
    unsafe {
        let mut h = [HICON::default()];
        let path = w(path);
        let mut buf = [0u16; 260];
        for (a, b) in buf.iter_mut().take(259).zip(&path) { *a = *b; }
        if PrivateExtractIconsW(&buf, index, size, size, Some(&mut h), None, 0) == 0 || h[0].is_invalid() { return None; }
        let r = Icon::from_hicon(h[0]);
        let _ = DestroyIcon(h[0]);
        r
    }
}

/// Start something without ever blocking the taskbar.
pub fn launch(file: &str, args: &str, verb: &str) {
    let (f, a, v) = (file.to_string(), args.to_string(), verb.to_string());
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let (fw, aw, vw) = (w(&f), w(&a), w(&v));
        let dir = std::path::Path::new(&f).parent().filter(|d| d.is_absolute()).map(|d| w(&d.to_string_lossy()));
        let mut i = SHELLEXECUTEINFOW { cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC, lpFile: p(&fw), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        if !a.is_empty() { i.lpParameters = p(&aw); }
        if !v.is_empty() { i.lpVerb = p(&vw); }
        if let Some(d) = &dir { i.lpDirectory = p(d); }
        let _ = ShellExecuteExW(&mut i);
        CoUninitialize();
    });
}

