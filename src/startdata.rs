//! What the Start menu shows: programs, frequently used items, search results and icons.
//! Everything slow happens on worker threads.
use crate::gfx::Icon;
use crate::util::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering::*};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default)]
pub struct Node { pub name: String, pub path: String, pub folder: bool, pub children: Vec<Node> }
#[derive(Default)]
pub struct Data { pub programs: Node, pub frequent: Vec<Node>, pub settings: Vec<Node> }

pub static NOTIFY: AtomicIsize = AtomicIsize::new(0);
pub const WM_ICONS: u32 = WM_APP + 10;
pub const WM_RESULTS: u32 = WM_APP + 11;
fn post(m: u32) { let h = NOTIFY.load(Relaxed); if h != 0 { unsafe { let _ = PostMessageW(Some(hwnd(h)), m, WPARAM(0), LPARAM(0)); } } }

// ------------------------------------------------------------------ icons
type Key = (String, i32);
struct Cache { map: Mutex<HashMap<Key, Option<Arc<Icon>>>>, tx: Mutex<mpsc::Sender<Key>> }
static CACHE: OnceLock<Cache> = OnceLock::new();
fn cache() -> &'static Cache {
    CACHE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Key>();
        std::thread::spawn(move || {
            unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
            while let Ok(k) = rx.recv() {
                // Batch what is queued so the menu repaints once, not per icon.
                let mut batch = vec![k];
                while batch.len() < 24 { match rx.try_recv() { Ok(k) => batch.push(k), Err(_) => break } }
                for k in batch {
                    let i = load_icon(&k.0, k.1).map(Arc::new);
                    cache().map.lock().unwrap().insert(k, i);
                }
                post(WM_ICONS);
            }
        });
        Cache { map: Default::default(), tx: Mutex::new(tx) }
    })
}
/// `path` or `path,index` for an icon inside a file.
fn load_icon(path: &str, px: i32) -> Option<Icon> {
    if let Some((f, n)) = path.rsplit_once('|') { return file_icon(&expand(f), n.parse().unwrap_or(0), px); }
    icon_for(path, px)
}
/// Cached icon, or `None` while it loads in the background.
pub fn icon(path: &str, px: i32) -> Option<Arc<Icon>> {
    if path.is_empty() { return None; }
    let c = cache();
    let k = (path.to_string(), px);
    let mut m = c.map.lock().unwrap();
    if let Some(i) = m.get(&k) { return i.clone(); }
    m.insert(k.clone(), None);
    let _ = c.tx.lock().unwrap().send(k);
    None
}
/// For offline rendering: load synchronously.
pub fn icon_now(path: &str, px: i32) { let i = load_icon(path, px).map(Arc::new); cache().map.lock().unwrap().insert((path.into(), px), i); }

// ------------------------------------------------------------------ programs
fn folder(id: &GUID) -> Option<String> { unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(take) } }

fn scan(dir: &std::path::Path, into: &mut Node, depth: u32) {
    if depth > 6 { return; }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let raw = e.file_name().to_string_lossy().to_string();
        if raw.eq_ignore_ascii_case("desktop.ini") { continue; }
        let ps = p.to_string_lossy().to_string();
        let shown = || shell_item(&ps).map(|i| item_name(&i, SIGDN_NORMALDISPLAY)).filter(|s| !s.is_empty()).unwrap_or(raw.clone());
        if p.is_dir() {
            let name = shown();
            // Common and per-user Start menus are shown merged.
            let i = match into.children.iter().position(|c| c.folder && c.name.eq_ignore_ascii_case(&name)) {
                Some(i) => i,
                None => { into.children.push(Node { name, path: ps, folder: true, children: vec![] }); into.children.len() - 1 }
            };
            scan(&p, &mut into.children[i], depth + 1);
        } else {
            let low = raw.to_lowercase();
            if ![".lnk", ".url", ".appref-ms", ".exe"].iter().any(|x| low.ends_with(x)) { continue; }
            let n = shown();
            let name = [".lnk", ".url", ".appref-ms", ".exe"].iter().find_map(|x| n.to_lowercase().ends_with(x).then(|| n[..n.len() - x.len()].to_string())).unwrap_or(n);
            if !into.children.iter().any(|c| !c.folder && c.name.eq_ignore_ascii_case(&name)) { into.children.push(Node { name, path: ps, folder: false, children: vec![] }); }
        }
    }
}
/// Windows 7 order: programs first, then folders, both alphabetical.
fn tidy(n: &mut Node) {
    for c in &mut n.children { tidy(c); }
    n.children.retain(|c| !c.folder || !c.children.is_empty());
    n.children.sort_by_key(|c| (c.folder, c.name.to_lowercase()));
}
fn enumerate(parse: &str, max: usize) -> Vec<IShellItem> {
    unsafe {
        let Some(f) = shell_item(parse) else { return vec![] };
        let Ok(e) = f.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return vec![] };
        let mut v = vec![];
        loop {
            let mut a = [None];
            let mut n = 0;
            if e.Next(&mut a, Some(&mut n)).is_err() || n == 0 || v.len() >= max { break; }
            v.extend(a[0].take());
        }
        v
    }
}
pub fn programs() -> Node {
    let mut root = Node { name: "Programs".into(), folder: true, ..Default::default() };
    for id in [&FOLDERID_Programs, &FOLDERID_CommonPrograms] { if let Some(p) = folder(id) { scan(std::path::Path::new(&p), &mut root, 0); } }
    let mut apps = Node { name: "Apps".into(), folder: true, path: "shell:AppsFolder".into(), ..Default::default() };
    for i in enumerate("shell:AppsFolder", 1000) {
        let id = item_name(&i, SIGDN_PARENTRELATIVEPARSING);
        if id.contains('!') { apps.children.push(Node { name: item_name(&i, SIGDN_NORMALDISPLAY), path: format!("shell:AppsFolder\\{id}"), ..Default::default() }); }
    }
    root.children.push(apps);
    tidy(&mut root);
    root
}

fn rot13(s: &str) -> String { s.chars().map(|c| match c { 'a'..='z' => ((c as u8 - b'a' + 13) % 26 + b'a') as char, 'A'..='Z' => ((c as u8 - b'A' + 13) % 26 + b'A') as char, _ => c }).collect() }
/// Most used shortcuts according to the shell's own usage counters.
pub fn frequent(max: usize, programs: &Node) -> Vec<Node> {
    let mut all = vec![];
    flatten(programs, &mut all);
    let mut v: Vec<(u32, u64, Node)> = vec![];
    unsafe {
        let mut k = HKEY::default();
        let sub = w(r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist\{F4E57C4B-2036-45F0-A9AB-443BCFE33D9F}\Count");
        if RegOpenKeyExW(HKEY_CURRENT_USER, p(&sub), None, KEY_READ, &mut k).is_err() { return vec![]; }
        for i in 0.. {
            let mut n = [0u16; 1024];
            let mut nl = n.len() as u32;
            let mut d = [0u8; 256];
            let mut dl = d.len() as u32;
            let r = RegEnumValueW(k, i, Some(PWSTR(n.as_mut_ptr())), &mut nl, None, None, Some(d.as_mut_ptr()), Some(&mut dl));
            if r == ERROR_NO_MORE_ITEMS { break; }
            if r.is_err() || dl < 68 { continue; }
            let name = rot13(&String::from_utf16_lossy(&n[..nl as usize])).to_lowercase();
            let tail = name.rsplit('\\').next().unwrap_or("").to_string();
            let count = u32::from_le_bytes(d[4..8].try_into().unwrap());
            let last = u64::from_le_bytes(d[60..68].try_into().unwrap());
            if count == 0 || !tail.ends_with(".lnk") { continue; }
            if let Some(a) = all.iter().find(|a| a.path.to_lowercase().ends_with(&format!("\\{tail}"))) {
                if !v.iter().any(|x| x.2.path == a.path) { v.push((count, last, a.clone())); }
            }
        }
        let _ = RegCloseKey(k);
    }
    v.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    v.into_iter().take(max).map(|x| x.2).collect()
}
pub fn flatten(n: &Node, out: &mut Vec<Node>) { for c in &n.children { if c.folder { flatten(c, out); } else { out.push(c.clone()); } } }

/// Jump lists of the programs in the menu, by path. Only programs that have one are here.
pub static JUMPS: std::sync::LazyLock<Mutex<HashMap<String, Vec<crate::jump::Entry>>>> = std::sync::LazyLock::new(Default::default);
pub fn load_jumps(paths: Vec<String>) {
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let v: HashMap<_, _> = paths.into_iter().filter_map(|p| {
            let i = crate::tasks::make_pin(&p)?;
            let v = crate::jump::build(i.aumid.as_deref(), &i.target);
            (!v.is_empty()).then_some((p, v))
        }).collect();
        *JUMPS.lock().unwrap() = v;
        post(crate::app::WM_DATA);
    });
}
/// Name, path and whether it opens further, for everything in a folder. A slow network place gives up quietly.
pub fn children(path: &str) -> Vec<(String, String, bool)> {
    let (tx, rx) = mpsc::channel();
    let q = path.to_string();
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let mut v: Vec<_> = enumerate(&q, 100).iter().filter_map(|i| {
            const FOLDER: u32 = 0x2000_0000; const STREAM: u32 = 0x0040_0000; const HIDDEN: u32 = 0x0008_0000;
            let a = unsafe { i.GetAttributes(windows::Win32::System::SystemServices::SFGAO_FLAGS(FOLDER | STREAM | HIDDEN)) }.map_or(0, |a| a.0);
            (a & HIDDEN == 0).then(|| (item_name(i, SIGDN_NORMALDISPLAY), item_name(i, SIGDN_DESKTOPABSOLUTEPARSING), a & (FOLDER | STREAM) == FOLDER))
        }).collect();
        if !q.contains("Recent") { v.sort_by_key(|x| (!x.2, x.0.to_lowercase())); }
        let _ = tx.send(v);
    });
    rx.recv_timeout(std::time::Duration::from_millis(1500)).unwrap_or_default()
}

pub fn load() -> Data {
    let programs = programs();
    let frequent = frequent(24, &programs);
    let settings = enumerate("shell:ControlPanelFolder", 200).iter().map(|i| Node { name: item_name(i, SIGDN_NORMALDISPLAY), path: item_name(i, SIGDN_DESKTOPABSOLUTEPARSING), ..Default::default() }).collect();
    Data { programs, frequent, settings }
}
pub fn load_async(f: impl FnOnce(Data) + Send + 'static) {
    std::thread::spawn(move || { unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); } f(load()); });
}

// ------------------------------------------------------------------ search
/// 0 no match; higher is better.
pub fn score(name: &str, q: &str) -> u32 {
    let n = name.to_lowercase();
    let mut s = 0;
    for w in q.to_lowercase().split_whitespace() {
        s += if n.starts_with(w) { 4 } else if n.split([' ', '-', '_', '(', '.']).any(|x| x.starts_with(w)) { 3 } else if w.chars().count() > 2 && n.contains(w) { 1 } else { return 0 };
    }
    s
}
pub fn find(nodes: &[Node], q: &str, max: usize) -> Vec<Node> {
    let mut v: Vec<(u32, &Node)> = nodes.iter().map(|n| (score(&n.name, q), n)).filter(|x| x.0 > 0).collect();
    v.sort_by_key(|x| (std::cmp::Reverse(x.0), x.1.name.len(), x.1.name.to_lowercase()));
    v.into_iter().take(max).map(|x| x.1.clone()).collect()
}
pub static FILES: Mutex<(String, Vec<Node>)> = Mutex::new((String::new(), vec![]));
static GEN: AtomicU64 = AtomicU64::new(0);
pub fn encode(q: &str) -> String { q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
/// Ask the Windows Search index for files. Results land in [`FILES`]; stale queries are dropped.
pub fn search_files(q: &str) {
    let gen = GEN.fetch_add(1, SeqCst) + 1;
    let q = q.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(180));
        if GEN.load(SeqCst) != gen { return; }
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let url = format!("search-ms:query={}&crumb=location:{}", encode(&q), encode(&home));
        let v = enumerate(&url, 12).iter().map(|i| Node { name: item_name(i, SIGDN_NORMALDISPLAY), path: item_name(i, SIGDN_FILESYSPATH), ..Default::default() }).filter(|n| !n.path.is_empty() && !n.path.to_lowercase().ends_with(".lnk")).collect();
        if GEN.load(SeqCst) == gen { *FILES.lock().unwrap() = (q, v); post(WM_RESULTS); }
    });
}

// ------------------------------------------------------------------ user
pub fn user_name() -> String {
    use windows::Win32::Security::Authentication::Identity::*;
    let mut b = [0u16; 256];
    let mut n = b.len() as u32;
    let s = unsafe { if GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) { from_w(&b) } else { String::new() } };
    if s.is_empty() { std::env::var("USERNAME").unwrap_or_default() } else { s }
}
pub fn user_picture(px: i32) -> Option<Icon> {
    unsafe {
        use windows::Win32::System::LibraryLoader::*;
        type F = unsafe extern "system" fn(PCWSTR, u32, *mut u16, u32) -> HRESULT;
        let mut b = [0u16; 520];
        if let Some(f) = GetModuleHandleW(w!("shell32.dll")).ok().and_then(|m| GetProcAddress(m, PCSTR(261 as *const u8))) {
            let f: F = std::mem::transmute(f);
            let _ = f(PCWSTR::null(), 0x8000_0000, b.as_mut_ptr(), 520);
        }
        for path in [from_w(&b), format!("{}\\Microsoft\\User Account Pictures\\user.png", std::env::var("ProgramData").unwrap_or_default())] {
            if path.is_empty() { continue; }
            let Some(i) = shell_item(&path) else { continue };
            let Ok(f) = i.cast::<IShellItemImageFactory>() else { continue };
            if let Ok(b) = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK) {
                let r = Icon::from_hbitmap(b);
                let _ = windows::Win32::Graphics::Gdi::DeleteObject(b.into());
                if r.is_some() { return r; }
            }
        }
        None
    }
}
/// Shortcuts pinned to Open-Shell's Start menu, so an existing setup carries over.
pub fn open_shell_pins() -> Vec<String> {
    let d = std::path::Path::new(&std::env::var("APPDATA").unwrap_or_default()).join("OpenShell").join("Pinned");
    let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path().to_string_lossy().to_string()).filter(|p| p.to_lowercase().ends_with(".lnk") && !p.to_lowercase().ends_with("startscreen.lnk")).collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranking() {
        assert!(score("Visual Studio Code", "code") > 0);
        assert!(score("Notepad", "note") > score("Sticky Notes", "note"));
        assert_eq!(score("Paint", "xyz"), 0);
        assert_eq!(score("Paint 3D", "paint x"), 0);
    }
    #[test]
    fn query_encoding() { assert_eq!(encode("a b&c"), "a%20b%26c"); }
}
