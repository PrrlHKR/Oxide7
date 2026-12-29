//! Jump list contents: recent files through the documented API, tasks and custom
//! categories from the `.customDestinations-ms` files the shell stores per application.
use crate::util::*;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug)]
pub enum Entry { Header(String), Separator, Link { title: String, path: String, args: String, icon: String, icon_index: i32 }, File { title: String, path: String } }

/// CRC-64 (Jones, reflected) of the upper-cased UTF-16 application id names the file.
pub fn app_hash(id: &str) -> u64 {
    let mut c = u64::MAX;
    for u in id.to_uppercase().encode_utf16() {
        for b in u.to_le_bytes() {
            c ^= b as u64;
            for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0x92C6_4265_D321_39A4 } else { c >> 1 }; }
        }
    }
    c
}

/// Programs without an explicit id are identified by path, with well-known folders replaced by their GUID.
fn implicit_id(exe: &str) -> String {
    for (var, g) in [("ProgramFiles(x86)", "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"), ("ProgramFiles", "{6D809377-6AF0-444B-8957-A3773F02200E}")] {
        if let Ok(d) = std::env::var(var) {
            if exe.len() > d.len() && exe.is_char_boundary(d.len()) && exe[..d.len()].eq_ignore_ascii_case(&d) && exe.as_bytes()[d.len()] == b'\\' { return format!("{g}{}", &exe[d.len()..]); }
        }
    }
    let win = std::env::var("SystemRoot").unwrap_or_default();
    for (d, g) in [(format!("{win}\\System32"), "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"), (win, "{F38BF404-1D43-42F2-9305-67DE0B28FC23}")] {
        if !d.is_empty() && exe.len() > d.len() && exe.is_char_boundary(d.len()) && exe[..d.len()].eq_ignore_ascii_case(&d) { return format!("{g}{}", &exe[d.len()..]); }
    }
    exe.into()
}

fn recent(id: &str, frequent: bool, max: u32) -> Vec<Entry> {
    unsafe {
        let run = || -> Result<Vec<Entry>> {
            let l: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
            l.SetAppID(p(&w(id)))?;
            let a: IObjectArray = l.GetList(if frequent { ADLT_FREQUENT } else { ADLT_RECENT }, max)?;
            let mut v = vec![];
            for i in 0..a.GetCount()? {
                if let Ok(it) = a.GetAt::<IShellItem>(i) {
                    let path = item_name(&it, SIGDN_DESKTOPABSOLUTEPARSING);
                    if !path.is_empty() { v.push(Entry::File { title: item_name(&it, SIGDN_NORMALDISPLAY), path }); }
                } else if let Ok(l) = a.GetAt::<IShellLinkW>(i) { v.extend(link(&l)); }
            }
            Ok(v)
        };
        run().unwrap_or_default()
    }
}
fn link(l: &IShellLinkW) -> Option<Entry> {
    let k = read_link(l);
    let title = if !k.title.is_empty() { k.title } else if !k.desc.is_empty() { k.desc } else { std::path::Path::new(&k.target).file_stem()?.to_string_lossy().into() };
    (!k.target.is_empty()).then_some(Entry::Link { title, path: k.target, args: k.args, icon: k.icon, icon_index: k.icon_index })
}

/// (tasks, custom categories, wants recent, wants frequent)
fn custom(id: &str) -> Option<(Vec<Entry>, Vec<Entry>, bool, bool)> {
    unsafe {
        let f = format!(r"{}\Microsoft\Windows\Recent\CustomDestinations\{:x}.customDestinations-ms", std::env::var("APPDATA").ok()?, app_hash(id));
        let data = std::fs::read(f).ok()?;
        let s = SHCreateMemStream(Some(&data))?;
        let rd = |n: usize| -> Option<Vec<u8>> {
            let mut b = vec![0u8; n];
            let mut got = 0;
            (s.Read(b.as_mut_ptr() as *mut _, n as u32, Some(&mut got)).is_ok() && got as usize == n).then_some(b)
        };
        let u32_ = || rd(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let _version = u32_()?;
        let cats = u32_()?;
        u32_()?;
        let (mut tasks, mut cust, mut rec, mut freq) = (vec![], vec![], false, false);
        for _ in 0..cats.min(32) {
            let kind = u32_()?;
            if kind == 1 { match u32_()? { 1 => freq = true, 2 => rec = true, _ => {} } }
            else {
                if kind == 0 {
                    let n = u16::from_le_bytes(rd(2)?.try_into().unwrap()) as usize;
                    let t = from_w(&rd(n * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
                    let t = if t.starts_with('@') { let mut o = [0u16; 256]; if SHLoadIndirectString(p(&w(&t)), &mut o, None).is_ok() { from_w(&o) } else { t } } else { t };
                    cust.push(Entry::Header(t));
                }
                let n = u32_()?;
                let mut shown = 0;
                for _ in 0..n.min(256) {
                    let g = GUID::from_u128(u128::from_be_bytes({ let b = rd(16)?; let mut o: [u8; 16] = b.try_into().unwrap(); o[..4].reverse(); o[4..6].reverse(); o[6..8].reverse(); o }));
                    if g != ShellLink { return Some((tasks, cust, rec, freq)); }
                    let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                    l.cast::<IPersistStream>().ok()?.Load(&s).ok()?;
                    let e = link(&l);
                    if kind == 2 { tasks.push(e.unwrap_or(Entry::Separator)); } else if shown < 10 { if let Some(e) = e { cust.push(e); shown += 1; } }
                }
            }
            if u32_()? != 0xBABF_FBAB { break; }
        }
        Some((tasks, cust, rec, freq))
    }
}

pub fn build(aumid: Option<&str>, exe: &str) -> Vec<Entry> {
    let id = aumid.map(String::from).unwrap_or_else(|| implicit_id(exe));
    let mut v = vec![];
    let c = custom(&id);
    let has_custom = c.is_some();
    let (tasks, cust, rec, freq) = c.unwrap_or_default();
    if freq || id == "Microsoft.Windows.Explorer" {
        let f = recent(&id, true, 10);
        if !f.is_empty() { v.push(Entry::Header("Frequent".into())); v.extend(f); }
    } else if rec || !has_custom {
        let f = recent(&id, false, 10);
        if !f.is_empty() { v.push(Entry::Header("Recent".into())); v.extend(f); }
    }
    v.extend(cust);
    if !tasks.is_empty() { v.push(Entry::Header("Tasks".into())); v.extend(tasks); }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_hash() { assert_eq!(app_hash("Microsoft.Windows.Explorer"), 0xF01B_4D95_CF55_D32A); }
}
