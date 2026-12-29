//! Open-Shell skin engine: loads `.skin` / `.skin7` files (or a folder with their sources),
//! evaluates variations, options and conditions, and tints the bitmaps the way Open-Shell does.
use crate::gfx::*;
use crate::util::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{GetSysColor, SYS_COLOR_INDEX};
use windows::Win32::System::LibraryLoader::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Classic1, Classic2, Win7 }
pub type Rect4 = [i32; 4]; // left, top, right, bottom

pub struct SkBmp { pub pm: Pixmap, pub alpha: bool }
impl SkBmp { pub fn w(&self) -> i32 { self.pm.width() as i32 } pub fn h(&self) -> i32 { self.pm.height() as i32 } }
#[derive(Clone, Default)]
pub enum Bmp { #[default] None, Color(Rgba), Img(Rc<SkBmp>) }
impl Bmp { pub fn img(&self) -> Option<&Rc<SkBmp>> { if let Bmp::Img(b) = self { Some(b) } else { None } } }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opacity { Solid, Region, Alpha, Glass }

/// Every kind of item the skin can style separately.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum It { Main, MainSplit, MainNew, MainSep, Main2, Main2Split, Main2New, Main2Sep, Sub, SubSplit, SubNew, SubSep, SubSepSplit, Tree, TreeNew, ProgBtn, ProgBtnNew, Shutdown, ShutdownSearch, ShutdownJump, List, ListSplit, ListSep, ListSepSplit }

#[derive(Clone)]
pub struct Item {
    pub font: FontSpec, pub glow: i32, pub text: [Rgba; 4], pub shadow: [Option<Rgba>; 4], pub tpad: Rect4, pub ipad: Rect4,
    pub arrow_color: [Rgba; 2], pub sel: Bmp, pub sx: [i32; 6], pub sy: [i32; 3], pub arrow: Bmp, pub arrow_size: (i32, i32), pub apad: [i32; 2],
    pub frame: Bmp, pub fx: [i32; 3], pub fy: [i32; 3], pub foff: [i32; 2],
    pub sep: Bmp, pub sep_x: [i32; 3], pub sep_h: i32,
    // calculated
    pub h: i32, pub icon: i32, pub icon_top: i32, pub text_top: i32, pub line: i32, pub avg: i32,
}

#[derive(Clone, Debug)]
pub struct Opt { pub name: String, pub label: String, pub kind: OptKind, pub default: bool, pub cond: String, pub disabled: String, pub group: i32, pub value: bool, pub text: String, pub enabled: bool }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OptKind { Bool, Group, Number, Str, Color, Image }

pub struct Emblem { pub bmp: Rc<SkBmp>, pub pad: Rect4, pub h1: String, pub h2: String, pub v: String }
#[derive(Clone, Default)]
pub struct Sheet { pub bmp: Bmp, pub x: [i32; 9], pub y: [i32; 6], pub pad: Rect4, pub pattern: Bmp, pub emblem: Bmp }
#[derive(Clone, Default)]
pub struct SearchBg { pub bmp: Bmp, pub x: [i32; 9], pub y: [i32; 9], pub pad: Rect4, pub pattern: Bmp, pub emblem: Bmp }
#[derive(Clone, Default)]
pub struct Sliced { pub bmp: Bmp, pub x: [i32; 3], pub y: [i32; 3] }

pub struct Skin {
    pub kind: Kind, pub dpi: i32, pub variations: Vec<(i32, String)>, pub options: Vec<Opt>, pub about: String,
    pub items: HashMap<It, Item>,
    pub main_bg: Rgba, pub opacity: Opacity, pub main: Sheet, pub search: Sheet, pub jump: Sheet, pub pad2: Option<Rect4>,
    pub caption_font: FontSpec, pub caption_color: Rgba, pub caption_pad: Rect4,
    pub large: bool, pub icons2: bool, pub has_new: bool,
    pub sep_v: Bmp, pub sep_v_w: i32, pub sep_v_y: [i32; 3],
    pub emblems: Vec<Emblem>, pub patterns: Vec<Option<Rc<SkBmp>>>,
    pub search_pad: Rect4, pub search_frame: bool, pub search_bg: [SearchBg; 3], pub hint_font: FontSpec, pub search_text: [Rgba; 2], pub search_text_bg: Rgba, pub search_icon: Bmp,
    pub shutdown_pad: Rect4,
    pub user_bmp: Bmp, pub user_outside: bool, pub user_size: i32, pub user_frame: (Option<String>, [i32; 2]), pub user_offset: [i32; 2], pub user_alpha: f32, pub user_pad: [i32; 2],
    pub user_mask: Bmp, pub name_pos: Rect4, pub name_align: String, pub user_font: FontSpec, pub user_color: Rgba,
    pub programs_bg: Rgba, pub programs_indent: i32, pub programs_icon: Bmp, pub programs_icon_sel: Bmp,
    pub pager: Sliced, pub pager_arrows: Bmp, pub pin: Bmp,
    pub scroll_thumb: Sliced, pub scroll_bg: Sliced,
    pub sub: Sheet, pub sub_opacity: Opacity, pub sub_bg: Rgba, pub sub_pager: Sliced, pub sub_pager_arrows: Bmp, pub sub_offset: i32,
}

// ---------------------------------------------------------------- resources

enum Source { Module(HMODULE), Folder(PathBuf, HashMap<(String, i32), String>) }
impl Drop for Source { fn drop(&mut self) { if let Source::Module(m) = self { unsafe { let _ = FreeLibrary(*m); } } } }
impl Source {
    fn open(path: &Path) -> Option<Source> {
        if path.is_dir() {
            let rc = std::fs::read_dir(path).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("rc")))?;
            let mut m = HashMap::new();
            for l in decode(&std::fs::read(rc).ok()?).lines() {
                let mut t = l.split_whitespace();
                if let (Some(Ok(n)), Some(k)) = (t.next().map(|x| x.parse::<i32>()), t.next()) {
                    if let Some(f) = l.split('"').nth(1) { m.entry((k.to_uppercase(), n)).or_insert(f.replace("\\\\", "\\")); }
                }
            }
            return Some(Source::Folder(path.into(), m));
        }
        let f = w(&path.to_string_lossy());
        unsafe { LoadLibraryExW(p(&f), None, LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE).ok().map(Source::Module) }
    }
    fn get(&self, kind: &str, n: i32) -> Option<Vec<u8>> {
        match self {
            Source::Folder(d, m) => {
                let b = std::fs::read(d.join(m.get(&(kind.into(), n))?)).ok()?;
                // A .bmp file is the resource plus a 14 byte file header.
                Some(if kind == "BITMAP" { b.get(14..)?.to_vec() } else { b })
            }
            Source::Module(h) => unsafe {
                let k = w(kind);
                let k = if kind == "BITMAP" { PCWSTR(2 as *const u16) } else { p(&k) };
                let r = FindResourceW(Some(*h), PCWSTR(n as usize as *const u16), k);
                if r.is_invalid() { return None; }
                let g = LoadResource(Some(*h), r).ok()?;
                let ptr = LockResource(g) as *const u8;
                if ptr.is_null() { return None; }
                Some(std::slice::from_raw_parts(ptr, SizeofResource(Some(*h), r) as usize).to_vec())
            },
        }
    }
    fn image(&self, n: i32) -> Option<Raw> { self.get("BITMAP", n).and_then(|b| Raw::dib(&b)).or_else(|| Raw::png(&self.get("IMAGE", n)?)) }
}

fn decode(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) { return String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()); }
    String::from_utf8_lossy(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b)).into_owned()
}

/// Straight (not premultiplied) RGBA.
#[derive(Clone)]
struct Raw { w: i32, h: i32, px: Vec<[u8; 4]>, alpha: bool }
impl Raw {
    fn dib(b: &[u8]) -> Option<Raw> {
        let g32 = |o: usize| b.get(o..o + 4).map(|x| i32::from_le_bytes(x.try_into().unwrap()));
        let g16 = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes(x.try_into().unwrap()));
        let (hs, w, h, bpp, comp, used) = (g32(0)? as usize, g32(4)?, g32(8)?, g16(14)? as usize, g32(16)?, g32(32)? as usize);
        if hs < 40 || w <= 0 || w > 8192 || h == 0 || h.abs() > 8192 || !(comp == 0 || comp == 3) { return None; }
        let colors = if bpp <= 8 { if used > 0 { used.min(256) } else { 1 << bpp } } else { 0 };
        let pal = hs + if comp == 3 && hs == 40 { 12 } else { 0 };
        let data = pal + colors * 4;
        let stride = (w as usize * bpp).div_ceil(32) * 4;
        let mut px = Vec::with_capacity((w * h.abs()) as usize);
        for y in 0..h.abs() {
            let row = data + stride * if h > 0 { h - 1 - y } else { y } as usize;
            for x in 0..w as usize {
                px.push(match bpp {
                    32 => { let q = b.get(row + x * 4..row + x * 4 + 4)?; [q[2], q[1], q[0], q[3]] }
                    24 => { let q = b.get(row + x * 3..row + x * 3 + 3)?; [q[2], q[1], q[0], 255] }
                    1 | 4 | 8 => {
                        let v = *b.get(row + x * bpp / 8)? as usize;
                        let i = (v >> (8 - bpp - (x * bpp) % 8)) & ((1 << bpp) - 1);
                        let q = b.get(pal + i * 4..pal + i * 4 + 4)?;
                        [q[2], q[1], q[0], 255]
                    }
                    _ => return None,
                });
            }
        }
        // 24 bit artwork saved as 32 bit has an empty alpha channel: treat it as opaque.
        let alpha = bpp == 32 && px.iter().any(|p| p[3] != 0);
        if bpp == 32 && !alpha { for p in &mut px { p[3] = 255; } }
        Some(Raw { w, h: h.abs(), px, alpha })
    }
    fn png(b: &[u8]) -> Option<Raw> {
        let p = Pixmap::decode_png(b).ok()?;
        let px: Vec<[u8; 4]> = p.pixels().iter().map(|c| { let c = c.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
        let alpha = px.iter().any(|p| p[3] != 255);
        Some(Raw { w: p.width() as i32, h: p.height() as i32, px, alpha })
    }
    fn finish(self) -> Option<SkBmp> {
        let mut pm = Pixmap::new(self.w as u32, self.h as u32)?;
        for (d, s) in pm.data_mut().chunks_exact_mut(4).zip(&self.px) {
            let a = s[3] as u32;
            for i in 0..3 { d[i] = (s[i] as u32 * a / 255) as u8; }
            d[3] = s[3];
        }
        Some(SkBmp { pm, alpha: self.alpha })
    }
}

// ---------------------------------------------------------------- text format

/// Splits on commas outside quotes.
fn tokens(s: &str) -> Vec<String> {
    let (mut v, mut cur, mut q) = (vec![], String::new(), false);
    for c in s.chars() {
        match c { '"' => q = !q, ',' if !q => v.push(std::mem::take(&mut cur).trim().to_string()), _ => cur.push(c) }
    }
    v.push(cur.trim().to_string());
    v
}

/// Boolean expressions over option names. `None` is a syntax error. Like Open-Shell, AND and OR have equal precedence.
pub fn eval(cond: &str, on: &[String]) -> Option<bool> {
    let spaced = cond.replace('(', " ( ").replace(')', " ) ");
    let t: Vec<&str> = spaced.split_whitespace().collect();
    fn expr(t: &[&str], i: &mut usize, on: &[String]) -> Option<bool> {
        let mut v = atom(t, i, on)?;
        while let Some(op) = t.get(*i) {
            let and = op.eq_ignore_ascii_case("and");
            if !and && !op.eq_ignore_ascii_case("or") { break; }
            *i += 1;
            let r = atom(t, i, on)?;
            v = if and { v && r } else { v || r };
        }
        Some(v)
    }
    fn atom(t: &[&str], i: &mut usize, on: &[String]) -> Option<bool> {
        let x = *t.get(*i)?;
        *i += 1;
        if x.eq_ignore_ascii_case("not") { return atom(t, i, on).map(|v| !v); }
        if x == "(" { let v = expr(t, i, on)?; if *t.get(*i)? != ")" { return None; } *i += 1; return Some(v); }
        if x == ")" || x.eq_ignore_ascii_case("and") || x.eq_ignore_ascii_case("or") { return None; }
        Some(x.eq_ignore_ascii_case("true") || on.iter().any(|o| o.eq_ignore_ascii_case(x)))
    }
    let mut i = 0;
    let v = expr(&t, &mut i, on)?;
    (i == t.len()).then_some(v)
}

const ALIASES: &[(&str, &str)] = &[("main2_selection", "main_selection2"), ("main2_selection_mask", "main_selection_mask2"), ("main2_selection_slices_x", "main_selection_slices_x2"),
    ("main2_selection_slices_y", "main_selection_slices_y2"), ("main2_split_selection", "main_split_selection2"), ("main2_split_selection_mask", "main_split_selection_mask2"),
    ("main2_split_selection_slices_x", "main_split_selection_slices_x2"), ("main2_split_selection_slices_y", "main_split_selection_slices_y2"), ("main2_separator", "main_separator2"),
    ("main2_separator_slices_x", "main_separator_slices_x2"), ("main2_icon_frame", "main_icon_frame2"), ("main2_icon_frame_slices_x", "main_icon_frame_slices_x2"),
    ("main2_icon_frame_slices_y", "main_icon_frame_slices_y2"), ("main2_icon_frame_offset", "main_icon_frame_offset2"), ("main2_font", "main_font2"), ("main2_separator_font", "main_separator_font2"),
    ("main2_glow_size", "main_glow_size2"), ("main2_separator_glow_size", "main_separator_glow_size2"), ("main2_text_color", "main_text_color2"), ("main2_separator_text_color", "main_separator_text_color2"),
    ("main2_arrow", "main_arrow2"), ("main2_arrow_color", "main_arrow_color2"), ("main2_arrow_padding", "main_arrow_padding2"), ("main2_padding", "main_padding2"), ("main2_icon_padding", "main_icon_padding2"),
    ("main2_text_padding", "main_text_padding2"), ("main2_separator_text_padding", "main_separator_text_padding2"), ("main2_opacity", "main_opacity2"), ("main_separatorv_slices_y", "main_separator_slices_y")];

const LABELS: &[(i32, &str)] = &[
    (7001, "Black buttons on glass"),
    (7002, "Black text on glass"),
    (7003, "Caption"),
    (7004, "Center user name"),
    (7005, "Reduce glass color"),
    (7006, "Large font"),
    (7007, "Large font"),
    (7008, "No icons in second column"),
    (7009, "Disable glass transparency"),
    (7010, "Transparency level"),
    (7011, "Small icons"),
    (7012, "Solid color selection"),
    (7013, "3D border (requires Classic theme)"),
    (7014, "Show user picture"),
    (7015, "Show user name"),
    (7016, "White sub-menus"),
    (7017, "Default"),
    (7018, "Less transparent"),
    (7019, "More transparent"),
    (7020, "Blue"),
    (7021, "Olive green"),
    (7022, "Silver"),
    (7023, "Show icon frames"),
    (7024, "Shadows on glass"),
    (7025, "Opaque"),
    (7026, "Main menu color"),
    (7027, "Custom color (RRGGBB)"),
    (7028, "Sub-menu color"),
    (7029, "Custom color (RRGGBB)"),
    (7030, "Silver"),
    (7031, "Gold"),
    (7032, "Steel"),
    (7033, "Titanium"),
    (7034, "Image for first column"),
    (7035, "Image for second column"),
    (7036, "Text color for first column (RRGGBB)"),
    (7037, "Text color for second column (RRGGBB)"),
    (7038, "Text size"),
    (7039, "Menu theme"),
    (7040, "Light"),
    (7041, "Dark"),
    (7042, "Use system setting"),
    (7043, "Transparency style"),
    (7044, "Two-tone"),
    (7045, "Full glass"),
];
fn label(s: &str) -> String {
    let t = match s.strip_prefix('#').and_then(|n| n.trim().parse::<i32>().ok()) {
        Some(n) => LABELS.iter().find(|l| l.0 == n).map_or(format!("Option {n}"), |l| l.1.to_string()),
        None => s.to_string(),
    };
    t.split('#').next().unwrap_or("").trim().to_string()
}

const SYS: &[(&str, i32)] = &[("SystemScrollbar", 0), ("SystemBackground", 1), ("SystemActiveCaption", 2), ("SystemInactiveCaption", 3), ("SystemMenu", 4), ("SystemWindow", 5), ("SystemWindowFrame", 6),
    ("SystemMenuText", 7), ("SystemWindowText", 8), ("SystemCaptionText", 9), ("SystemActiveBorder", 10), ("SystemInactiveBorder", 11), ("SystemAppWorkspace", 12), ("SystemHighlight", 13),
    ("SystemHighlightText", 14), ("SystemBtnFace", 15), ("SystemBtnShadow", 16), ("SystemGrayText", 17), ("SystemBtnText", 18), ("SystemInactiveCaptionText", 19), ("SystemBtnHighlight", 20),
    ("System3DDKShadow", 21), ("System3DLight", 22), ("SystemInfoText", 23), ("SystemInfoBK", 24), ("SystemHotLight", 26), ("SystemGradientActiveCaption", 27), ("SystemGradientInactiveCaption", 28),
    ("SystemMenuHilight", 29), ("SystemMenuBar", 30)];

fn sys(i: i32) -> u32 { let c = unsafe { GetSysColor(SYS_COLOR_INDEX(i)) }; (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255) }

/// `$A|B|#hex`: first name the system knows wins. Returns 0xRRGGBB.
fn metro(names: &str) -> u32 {
    unsafe {
        type Set = unsafe extern "system" fn(BOOL, BOOL) -> i32;
        type Col = unsafe extern "system" fn(u32, u32, BOOL, u32) -> u32;
        type Ty = unsafe extern "system" fn(PCWSTR) -> i32;
        let ux = LoadLibraryW(w!("uxtheme.dll")).ok();
        let f = |n: usize| ux.and_then(|m| GetProcAddress(m, PCSTR(n as *const u8)));
        for n in names.split('|') {
            let n = n.trim().trim_start_matches('$');
            if let Some(h) = n.strip_prefix('#') { return u32::from_str_radix(h, 16).unwrap_or(0) & 0xFFFFFF; }
            if let Some(s) = SYS.iter().find(|s| s.0 == n) { return sys(s.1); }
            if let (Some(c), Some(t), Some(s)) = (f(95), f(96), f(98)) {
                let (c, t, s): (Col, Ty, Set) = (std::mem::transmute(c), std::mem::transmute(t), std::mem::transmute(s));
                let full = if n.starts_with("Immersive") { n.to_string() } else { format!("Immersive{n}") };
                let id = t(p(&w(&full)));
                if id >= 0 {
                    let v = c(s(false.into(), false.into()) as u32, id as u32, true.into(), 0);
                    return (v & 255) << 16 | (v & 0xFF00) | (v >> 16 & 255);
                }
            }
        }
        0
    }
}

#[derive(Clone, Copy)]
struct Tint { c: [i32; 3], a: i32 }
fn blend(px: &mut [u8], m: [u8; 3], t: &[Tint; 3]) {
    let w: Vec<i32> = (0..3).map(|i| m[i] as i32 * t[i].a).collect();
    let rest = (255 * 255 - w[0] - w[1] - w[2]).max(0);
    for i in 0..3 { px[i] = ((t[0].c[i] * w[0] + t[1].c[i] * w[1] + t[2].c[i] * w[2] + px[i] as i32 * rest) / (255 * 255)).clamp(0, 255) as u8; }
}

struct Loader { src: Source, map: HashMap<String, String>, dpi: i32, glass: [u8; 3] }
enum Id { None, Color(u32), Res(i32), File(String) }

impl Loader {
    fn raw(&self, n: &str) -> Option<&str> {
        let n = n.to_ascii_lowercase();
        let g = |k: &str| self.map.get(k).map(|s| s.as_str()).filter(|s| !s.is_empty());
        g(&n).or_else(|| ALIASES.iter().find(|a| a.0 == n).and_then(|a| g(a.1)))
    }
    fn scale(&self, n: i32, pct: i32) -> i32 {
        let d = self.dpi - 96;
        if d <= 0 { return n; }
        (n * (9600 + d * pct) + if n < 0 { -4800 } else { 4800 }) / 9600
    }
    fn nums<const N: usize>(&self, name: &str, scaled: bool) -> Option<[i32; N]> {
        let t = tokens(self.raw(name)?);
        let mut o = [0; N];
        let n = t.len().min(N);
        for i in 0..n { o[i] = t[i].split_whitespace().next().unwrap_or("0").parse().unwrap_or(0); }
        if scaled {
            let mut pct = 0;
            for (i, v) in o.iter_mut().enumerate().take(n) {
                if let Some(p) = t.get(n + i).and_then(|p| p.strip_suffix('%')) { pct = p.trim().parse::<i32>().unwrap_or(0).min(100); }
                *v = self.scale(*v, pct);
            }
        }
        Some(o)
    }
    fn color_token(t: &str) -> Option<(u32, i32)> {
        let t = t.trim();
        if let Some(n) = t.strip_prefix('$') { return Some((metro(n), 255)); }
        if let Some(h) = t.strip_prefix('#') {
            let h: String = h.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            let v = u32::from_str_radix(&h, 16).ok()?;
            return Some((v & 0xFFFFFF, if h.len() > 6 { (v >> 24) as i32 } else { 255 }));
        }
        t.parse::<u32>().ok().map(|v| (v & 0xFFFFFF, 255))
    }
    fn tints(&self, name: &str, bg: u32) -> [Tint; 3] {
        let t = |v: u32, a: i32| Tint { c: [(v >> 16 & 255) as i32, (v >> 8 & 255) as i32, (v & 255) as i32], a };
        let g = |i: i32| self.raw(&format!("{name}_tint{i}")).filter(|s| !s.eq_ignore_ascii_case("$default")).and_then(Self::color_token);
        let gl = self.glass;
        [g(1).map_or(Tint { c: gl.map(|x| x as i32), a: 255 }, |c| t(c.0, c.1)), g(2).map_or(t(bg, 255), |c| t(c.0, c.1)), g(3).map_or(t(0, 0), |c| t(c.0, c.1))]
    }
    fn colors(&self, name: &str, n: usize, bg: u32) -> Option<Vec<(u32, i32)>> {
        let t = tokens(self.raw(name)?);
        let mut v: Vec<(u32, i32)> = t.iter().take(n).filter_map(|x| Self::color_token(x)).collect();
        if v.is_empty() { return None; }
        if let Some(m) = self.raw(&format!("{name}_mask")) {
            let ts = self.tints(name, bg);
            for (c, m) in v.iter_mut().zip(tokens(m).iter().filter_map(|x| Self::color_token(x))) {
                let mut px = [(c.0 >> 16) as u8, (c.0 >> 8) as u8, c.0 as u8];
                blend(&mut px, [(m.0 >> 16) as u8, (m.0 >> 8) as u8, m.0 as u8], &ts);
                c.0 = (px[0] as u32) << 16 | (px[1] as u32) << 8 | px[2] as u32;
            }
        }
        while v.len() < n { v.push((0, 255)); }
        Some(v)
    }
    fn color(&self, name: &str, def: u32, bg: u32) -> u32 { self.colors(name, 1, bg).map_or(def, |v| v[0].0) }
    fn id(s: Option<&str>) -> Id {
        match s {
            None => Id::None,
            Some(s) if s.starts_with('#') || s.starts_with('$') => Self::color_token(s).map_or(Id::None, |c| Id::Color(c.0)),
            Some(s) if s.starts_with('@') => Id::File(s[1..].into()),
            Some(s) => match s.split(|c: char| !c.is_ascii_digit()).next().and_then(|n| n.parse().ok()) { Some(n) if n > 0 => Id::Res(n), _ => Id::None },
        }
    }
    fn image(&self, i: &Id) -> Option<Raw> { match i { Id::Res(n) => self.src.image(*n), Id::File(f) => Raw::png(&std::fs::read(expand(f)).ok()?), _ => None } }

    fn bmp(&self, name: &str, bg: u32) -> Bmp {
        let id = Self::id(self.raw(name));
        let mask = Self::id(self.raw(&format!("{name}_mask")));
        let mut img = match &id {
            Id::None => return Bmp::None,
            Id::Color(c) => {
                let rgb = [(c >> 16) as u8, (c >> 8) as u8, *c as u8];
                match self.image(&mask) {
                    // A plain color painted through a mask bitmap.
                    Some(m) => { let mut r = m.clone(); for p in &mut r.px { p[..3].copy_from_slice(&rgb); } r }
                    None => {
                        let mut px = rgb;
                        if let Id::Color(m) = mask { blend(&mut px, [(m >> 16) as u8, (m >> 8) as u8, m as u8], &self.tints(name, bg)); }
                        return Bmp::Color([px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0, 1.0]);
                    }
                }
            }
            i => match self.image(i) { Some(r) => r, None => return Bmp::None },
        };
        let ts = self.tints(name, bg);
        match &mask {
            Id::None => {}
            Id::Color(m) => for p in &mut img.px { blend(&mut p[..3], [(m >> 16) as u8, (m >> 8) as u8, *m as u8], &ts); },
            m => if let Some(m) = self.image(m).filter(|m| m.w == img.w && m.h == img.h) {
                for (p, q) in img.px.iter_mut().zip(&m.px) { blend(&mut p[..3], [q[0], q[1], q[2]], &ts); }
            },
        }
        // Symbols drawn dark on white paper; everything behind them is turned once the background is put together.
        if look() == 2 && ["_arrow", "programs_icon"].iter().any(|x| name.to_lowercase().contains(x)) {
            for p in img.px.iter_mut().filter(|p| p[3] > 0) { let q = letters([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, 1.0]); for j in 0..3 { p[j] = (q[j] * 255.0) as u8; } }
        }
        img.finish().map_or(Bmp::None, |b| Bmp::Img(Rc::new(b)))
    }
    fn slices<const N: usize>(&self, name: &str) -> [i32; N] { self.nums(name, false).unwrap_or([0; N]) }
    fn sliced(&self, name: &str, bg: u32) -> Sliced { Sliced { bmp: self.bmp(name, bg), x: self.slices(&format!("{name}_slices_X")), y: self.slices(&format!("{name}_slices_Y")) } }

    fn font(&self, s: Option<&str>, def: (&str, f32), scaled: bool) -> FontSpec {
        let t = s.map(tokens).unwrap_or_default();
        let family = t.first().filter(|x| !x.is_empty()).cloned().unwrap_or(def.0.into());
        let style = t.get(1).map(|x| x.to_lowercase()).unwrap_or_default();
        let size: f32 = t.get(2).and_then(|x| x.parse().ok()).unwrap_or(def.1);
        let pct = t.get(3).and_then(|p| p.strip_suffix('%')).and_then(|p| p.parse().ok()).unwrap_or(if scaled { 100 } else { 0 });
        FontSpec { family, px: (self.scale((size.abs() * 96.0) as i32, pct) / 72).max(6), weight: if style.starts_with("bold") { 700 } else { 400 }, italic: style.contains("italic") }
    }

    fn item(&self, n: &str, d: Option<&Item>, bg: u32) -> Item {
        let k = |s: &str| format!("{n}_{s}");
        let sc = |r: Rect4| r.map(|v| self.scale(v, 100));
        let base = d.cloned().unwrap_or_else(|| Item {
            font: self.font(None, ("Segoe UI", 9.0), true), glow: 0, text: [rgb(sys(7)), rgb(sys(14)), rgb(sys(17)), rgb(sys(14))], shadow: [None; 4],
            tpad: sc([1, 2, 8, 2]), ipad: sc([3, 3, 3, 3]), arrow_color: [rgb(sys(7)), rgb(sys(14))], sel: Bmp::Color(rgb(sys(13))), sx: [0; 6], sy: [0; 3],
            arrow: Bmp::None, arrow_size: (0, 0), apad: [self.scale(5, 100), self.scale(7, 100)], frame: Bmp::None, fx: [0; 3], fy: [0; 3], foff: [0; 2],
            sep: Bmp::None, sep_x: [0; 3], sep_h: self.scale(8, 100), h: 0, icon: 0, icon_top: 0, text_top: 0, line: 0, avg: 0 });
        let mut i = base;
        if let Some(f) = self.raw(&k("font")) { i.font = self.font(Some(f), ("Segoe UI", 9.0), true); }
        if let Some(g) = self.nums::<1>(&k("glow_size"), false) { i.glow = g[0]; }
        if let Some(c) = self.colors(&k("text_color"), 4, bg) { for j in 0..4 { i.text[j] = rgb(c[j].0); } if d.is_none() { i.arrow_color = [i.text[0], i.text[1]]; } }
        if self.raw(&k("text_shadow_color")) == Some("none") { i.shadow = [None; 4]; }
        else if let Some(c) = self.colors(&k("text_shadow_color"), 4, bg) { for j in 0..4 { i.shadow[j] = Some(rgb(c[j].0)); } }
        if let Some(p) = self.nums(&k("text_padding"), true) { i.tpad = p; }
        if let Some(p) = self.nums(&k("icon_padding"), true) { i.ipad = p; }
        if let Some(p) = self.nums(&k("arrow_padding"), true) { i.apad = p; }
        if let Some(c) = self.colors(&k("arrow_color"), 2, bg) { i.arrow_color = [rgb(c[0].0), rgb(c[1].0)]; }
        if self.raw(&k("selection")).is_some() { i.sel = self.bmp(&k("selection"), bg); i.sx = self.slices(&k("selection_slices_X")); i.sy = self.slices(&k("selection_slices_Y")); }
        if d.is_none() { i.arrow_size = if self.dpi >= 144 { (7, 13) } else { (4, 7) }; }
        if let Some(a) = self.raw(&k("arrow")) {
            i.arrow = if a == "0" { Bmp::None } else { self.bmp(&k("arrow"), bg) };
            i.arrow_size = match i.arrow.img() { Some(b) => (b.w(), b.h() / 2), None => if self.dpi >= 144 { (7, 13) } else { (4, 7) } };
        }
        if self.raw(&k("icon_frame")).is_some() {
            i.frame = self.bmp(&k("icon_frame"), bg);
            i.fx = self.slices(&k("icon_frame_slices_X"));
            i.fy = self.slices(&k("icon_frame_slices_Y"));
            i.foff = self.nums(&k("icon_frame_offset"), true).unwrap_or_default();
        }
        i
    }
    fn separator(&self, n: &str, i: &mut Item, from: Option<&Item>, bg: u32) {
        if self.raw(n).is_some() {
            i.sep = self.bmp(n, bg);
            i.sep_x = self.slices(&format!("{n}_slices_X"));
            i.sep_h = i.sep.img().map_or(self.scale(8, 100), |b| b.h());
        } else if let Some(f) = from { i.sep = f.sep.clone(); i.sep_x = f.sep_x; i.sep_h = f.sep_h; }
    }
    fn is(&self, n: &str) -> bool { self.raw(n).is_some_and(|s| s.trim().starts_with(|c: char| c.is_ascii_digit() && c != '0')) }
}

fn opacity(s: Option<&str>, has: bool) -> Opacity {
    if !has { return Opacity::Solid; }
    match s.unwrap_or("").to_lowercase().as_str() { "region" => Opacity::Region, "alpha" | "fullalpha" => Opacity::Alpha, "glass" | "fullglass" => Opacity::Glass, _ => Opacity::Solid }
}

impl Skin {
    /// `chosen` holds option values the user has set.
    pub fn load(path: &Path, kind: Kind, dpi: i32, variation: &str, chosen: &dyn Fn(&str) -> Option<String>, glass: [u8; 3], fonts: &mut Fonts) -> Option<Skin> {
        let src = Source::open(path)?;
        let clean = |t: String| t.lines().filter(|l| !l.starts_with(';')).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
        let mut lines = clean(decode(&src.get("SKIN", 1)?));
        let find = |lines: &[String], n: &str| lines.iter().rev().find_map(|l| { let (k, v) = l.split_once('=')?; k.trim().eq_ignore_ascii_case(n).then(|| v.trim().to_string()) }).filter(|s| !s.is_empty());

        let allowed = match kind { Kind::Classic1 => find(&lines, "Classic1_options"), Kind::Classic2 => find(&lines, "Classic2_options"), _ => None };
        let listed = |n: &str| allowed.as_ref().is_none_or(|a| a.split([',', ' ', '\t']).any(|t| t.eq_ignore_ascii_case(n)));
        let mut variations = vec![];
        if listed("variations") {
            for i in 1.. {
                let Some(v) = find(&lines, &format!("Variation{i}")) else { break };
                let t = tokens(&v);
                variations.push((t[0].parse().unwrap_or(0), label(t.get(1).map_or("", |s| s))));
            }
        }
        if let Some(v) = variations.iter().find(|v| v.1.eq_ignore_ascii_case(variation) && v.0 > 1) {
            if let Some(b) = src.get("SKIN", v.0) { lines.push("[TRUE]".into()); lines.extend(clean(decode(&b))); }
        }

        // Options
        let (mut options, mut group, mut names): (Vec<Opt>, i32, Vec<String>) = (vec![], -1, vec![]);
        for l in &lines {
            let up = l.to_uppercase();
            let Some((kw, rest)) = [("OPTION ", OptKind::Bool), ("OPTION_NUMBER ", OptKind::Number), ("OPTION_STRING ", OptKind::Str), ("OPTION_COLOR ", OptKind::Color), ("OPTION_IMAGE ", OptKind::Image)]
                .into_iter().find_map(|(p, k)| up.starts_with(p).then(|| (k, &l[p.len()..]))) else { continue };
            let Some((name, v)) = rest.split_once('=') else { continue };
            let t = tokens(v);
            let g = |i: usize| t.get(i).cloned().unwrap_or_default();
            let mut o = Opt { name: name.trim().into(), label: label(&g(0)), kind: kw, default: g(1).parse::<i32>().unwrap_or(0) != 0, cond: g(2), disabled: g(3), group: -1, value: false, text: String::new(), enabled: true };
            if o.label.is_empty() { continue; }
            if o.name == "RADIOGROUP" {
                group += 1;
                o.kind = OptKind::Group;
                o.group = group;
                names.extend(o.cond.split([' ', '\t', '|']).filter(|s| !s.is_empty()).map(String::from));
                o.cond.clear();
            } else {
                if !listed(&o.name) { continue; }
                if names.contains(&o.name) { o.group = group; o.cond.clear(); }
                if o.name == "TWO_COLUMNS" { o.cond = "FALSE".into(); o.disabled = ((kind == Kind::Classic2) as u8).to_string(); }
            }
            options.push(o);
        }
        let mut on: Vec<String> = vec!["SEARCHBOX".into()];
        if kind == Kind::Classic2 { on.push("TWO_COLUMNS".into()); }
        if dpi >= 144 { on.push("HIGH_DPI".into()); }
        for d in [240, 216, 192, 168, 144, 120] { if dpi >= d { on.push(format!("{d}_DPI")); break; } }
        for o in &mut options { if o.kind != OptKind::Group { let c = chosen(&o.name); o.value = match o.kind { OptKind::Bool => c.map_or(o.default, |v| v == "1"), _ => c.is_some() || o.default }; } }
        for g in 0..=group {
            let m: Vec<usize> = (0..options.len()).filter(|&i| options[i].group == g && options[i].kind != OptKind::Group).collect();
            if m.iter().filter(|&&i| options[i].value).count() != 1 {
                let d = m.iter().copied().find(|&i| options[i].default).or(m.first().copied());
                for i in m { options[i].value = Some(i) == d; }
            }
        }
        for o in &mut options {
            if o.kind == OptKind::Group { continue; }
            o.enabled = o.cond.is_empty() || eval(&o.cond, &on) == Some(true);
            let c = chosen(&o.name);
            if o.kind == OptKind::Bool { if o.group < 0 && !o.enabled { o.value = o.disabled == "1"; } }
            else {
                if o.group < 0 { o.value = o.enabled && c.is_some(); }
                o.text = if o.value { c.unwrap_or(o.disabled.clone()) } else { o.disabled.clone() };
                if o.kind == OptKind::Color { o.text = format!("#{}", o.text.trim_start_matches('#')); }
                if o.kind == OptKind::Image && !o.text.is_empty() { o.text = format!("@{}", o.text); }
            }
            if o.value { on.push(o.name.clone()); }
        }
        // Conditions, then macros
        let mut map = HashMap::new();
        let mut active = true;
        for l in &lines {
            if let Some(c) = l.strip_prefix('[') { active = c.find(']').is_some_and(|e| eval(&c[..e], &on) == Some(true)); continue; }
            if !active { continue; }
            if let Some((k, v)) = l.split_once('=') {
                let mut v = v.trim().to_string();
                if v.contains('@') { for o in options.iter().filter(|o| o.value && !matches!(o.kind, OptKind::Bool | OptKind::Group)) { v = v.replace(&format!("@{}@", o.name), &o.text); } }
                map.insert(k.trim().to_ascii_lowercase(), v);
            }
        }
        let l = Loader { src, map, dpi, glass };
        let win7 = kind == Kind::Win7;
        let menu = sys(4);
        let bg = l.color("Main_background", menu, menu);
        let sheet = |n: &str, pad: &str| {
            let (mut x, s) = ([0; 9], l.slices::<6>(&format!("{n}_slices_X")));
            x[if kind == Kind::Classic1 { 0 } else { 3 }..][..6].copy_from_slice(&s);
            // With three leading slices in front: caption, column one, column two.
            if kind != Kind::Classic1 { x = [0, 0, 0, s[0], s[1], s[2], s[3], s[4], s[5]]; }
            let suffix = n.strip_prefix("Main_bitmap").unwrap_or("");
            Sheet { bmp: l.bmp(n, bg), x, y: l.slices(&format!("{n}_slices_Y")), pad: l.nums(pad, true).unwrap_or_default(),
                pattern: l.bmp(&format!("Main_pattern{suffix}_mask"), 0), emblem: l.bmp(&format!("Main_emblem{suffix}_mask"), 0) }
        };
        let main = sheet("Main_bitmap", "Main_padding");
        let sub_bmp = l.bmp("Submenu_bitmap", l.color("Submenu_background", menu, menu));
        let sub_bg = l.color("Submenu_background", menu, menu);

        let mut it: HashMap<It, Item> = HashMap::new();
        let mut m1 = l.item("Main", None, bg);
        l.separator("Main_separator", &mut m1, None, bg);
        // Items inherit unspecified properties from a parent of the same family.
        let mut add = |k: It, n: &str, parent: &Item, bg: u32, sep: Option<&str>| { let mut i = l.item(n, Some(parent), bg); if let Some(s) = sep { l.separator(s, &mut i, Some(parent), bg); } it.insert(k, i.clone()); i };
        add(It::MainSplit, "Main_split", &m1, bg, None);
        let m1n = add(It::MainNew, "Main_new", &m1, bg, None);
        add(It::MainSep, "Main_separator", &m1, bg, None);
        let m2 = add(It::Main2, "Main2", &m1, bg, Some("Main2_separator"));
        add(It::Main2Split, "Main2_split", &m2, bg, None);
        add(It::Main2New, "Main2_new", &m2, bg, None);
        add(It::Main2Sep, "Main2_separator", &m2, bg, None);
        let mut sb = l.item("Submenu", None, sub_bg);
        l.separator("Submenu_separator", &mut sb, None, sub_bg);
        add(It::SubSplit, "Submenu_split", &sb, sub_bg, None);
        add(It::SubNew, "Submenu_new", &sb, sub_bg, None);
        let ss = add(It::SubSep, "Submenu_separator", &sb, sub_bg, None);
        add(It::SubSepSplit, "Submenu_separator_split", &ss, sub_bg, None);
        let pbg = l.colors("Programs_background", 1, bg).map_or((sys(5), 255), |c| c[0]);
        let mut shut = l.item("Shutdown", Some(&m1), bg);
        if l.raw("Shutdown_text_color").is_none() { shut.text = [rgb(sys(18)); 4]; }
        if l.raw("Shutdown_arrow_color").is_none() { shut.arrow_color = [rgb(sys(18)); 2]; }
        add(It::ShutdownSearch, "Shutdown_search", &shut, bg, None);
        add(It::ShutdownJump, "Shutdown_jump", &shut, bg, None);
        let li = add(It::List, "List", &m1, bg, None);
        let ls = add(It::ListSplit, "List_split", &li, bg, None);
        add(It::ListSep, "List_separator", &li, bg, Some("List_separator"));
        add(It::ListSepSplit, "List_separator_split", &ls, bg, None);
        add(It::ProgBtn, "Programs_button", &m1, pbg.0, None);
        add(It::ProgBtnNew, "Programs_button_new", &m1n, pbg.0, None);
        let tr = add(It::Tree, "Programs", &m1, pbg.0, None);
        add(It::TreeNew, "Programs_new", &tr, pbg.0, None);
        it.insert(It::Main, m1);
        it.insert(It::Sub, sb);
        it.insert(It::Shutdown, shut);
        for k in [It::ShutdownSearch, It::ShutdownJump] { let (x, y) = { let s = &it[&It::Shutdown]; (s.sx, s.sy) }; let i = it.get_mut(&k).unwrap(); i.sx = x; i.sy = y; }

        // Metrics
        let large = l.is("Main_large_icons") || l.raw("Main_icon_size").is_some_and(|s| s.eq_ignore_ascii_case("large"));
        let icons2 = !win7 && !l.is("Main_no_icons2") && !l.raw("Main2_icon_size").is_some_and(|s| s.eq_ignore_ascii_case("none"));
        let small = (16 * dpi + 48) / 96;
        let programs_icon = l.bmp("Programs_icon", pbg.0);
        for (k, i) in it.iter_mut() {
            (i.line, i.avg) = fonts.metrics(&i.font);
            use It::*;
            i.icon = match k {
                Main | MainSplit | MainNew | MainSep => if large { small * 2 } else { small },
                Main2 | Main2Split | Main2New | Main2Sep => if !icons2 { 0 } else if large { small * 2 } else { small },
                ProgBtn | ProgBtnNew => programs_icon.img().map_or(7, |b| b.h() / 2),
                Shutdown | ShutdownSearch | ShutdownJump => 0,
                _ => small,
            };
            let th = i.line + i.tpad[1] + i.tpad[3];
            let ih = if i.icon == 0 { 0 } else { i.icon + i.ipad[1] + i.ipad[3] };
            i.h = th.max(ih);
            i.icon_top = ((th - ih) / 2).max(0);
            i.text_top = ((ih - th) / 2).max(0);
        }

        let sbg = |n: &str, m: &str, def: Option<&SearchBg>| -> SearchBg {
            let suffix = n.strip_prefix("Search_background").unwrap_or("");
            let mut r = def.cloned().unwrap_or_default();
            if l.raw(n).is_some() { r.bmp = l.bmp(n, sys(5)); r.x = l.slices(&format!("{n}_slices_X")); r.y = l.slices(&format!("{n}_slices_Y")); }
            if let Some(p) = l.nums(&format!("{n}_padding"), true) { r.pad = p; }
            let _ = m;
            if l.raw(&format!("Search_pattern{suffix}_mask")).is_some() { r.pattern = l.bmp(&format!("Search_pattern{suffix}_mask"), 0); }
            if l.raw(&format!("Search_emblem{suffix}_mask")).is_some() { r.emblem = l.bmp(&format!("Search_emblem{suffix}_mask"), 0); }
            r
        };
        let s0 = sbg("Search_background", "", None);
        let search_bg = [s0.clone(), sbg("Search_background_search", "", Some(&s0)), sbg("Search_background_jump", "", Some(&s0))];
        let emblems = (1..=10).filter_map(|i| {
            let n = format!("Main_emblem{i}");
            let bmp = l.bmp(&n, 0).img()?.clone();
            let a = l.raw(&format!("{n}_alignH")).unwrap_or("center").to_lowercase();
            let mut a = a.split('|');
            let h1 = a.next().unwrap_or("center").trim().to_string();
            Some(Emblem { bmp, pad: l.nums(&format!("{n}_padding"), true).unwrap_or_default(), h2: a.next().map_or(h1.clone(), |s| s.trim().into()), h1, v: l.raw(&format!("{n}_alignV")).unwrap_or("center").to_lowercase() })
        }).collect();
        let user_bmp = l.bmp("User_bitmap", bg);
        let ub = user_bmp.img().map_or((0, 0), |b| (b.w(), b.h()));
        let mut user_size = l.nums::<1>("User_image_size", !win7).map_or(if win7 && ub.0 > 0 { 48 } else { 0 }, |v| v[0].clamp(0, 128));
        if win7 { user_size = user_size.min(ub.0).min(ub.1); }
        let uf = l.raw("User_frame_position").map(|s| tokens(s)).unwrap_or_default();
        let named = uf.first().filter(|s| s.to_lowercase().starts_with("center")).map(|s| s.to_lowercase());
        let uf_n = l.nums::<2>("User_frame_position", true).unwrap_or(if win7 { [36, 0] } else { [0, 0] });
        let opac = opacity(l.raw("Main_opacity"), main.bmp.img().is_some());
        Some(Skin {
            kind, dpi, variations, options, about: l.raw("About").unwrap_or("").into(),
            main_bg: rgb(bg), opacity: opac, search: if win7 { sheet("Main_bitmap_search", "Main_search_padding") } else { main.clone() },
            jump: if win7 { sheet("Main_bitmap_jump", "Main_jump_padding") } else { main.clone() }, main, pad2: l.nums("Main2_padding", true),
            caption_font: l.font(l.raw("Caption_font"), ("Segoe UI", 18.0), true), caption_color: rgb(l.color("Caption_text_color", 0xFFFFFF, bg)), caption_pad: l.nums("Caption_padding", true).unwrap_or_default(),
            large, icons2, has_new: l.raw("Main_new_selection").is_some(),
            sep_v: l.bmp("Main_separatorV", bg), sep_v_w: l.bmp("Main_separatorV", bg).img().map_or(l.scale(4, 100), |b| b.w()), sep_v_y: l.slices("Main_separatorV_slices_Y"),
            emblems, patterns: (1..=4).map(|i| l.bmp(&format!("Pattern{i}"), 0).img().cloned()).collect(),
            search_pad: l.nums("Search_padding", true).unwrap_or([4, 4, 4, 4].map(|v| l.scale(v, 100))), search_frame: l.raw("Search_frame").is_none_or(|s| s != "0"), search_bg,
            hint_font: l.raw("Search_hint_font").map_or_else(|| it[&It::Main].font.clone(), |f| l.font(Some(f), ("Segoe UI", 9.0), true)),
            search_text: l.colors("Search_text_color", 2, bg).map_or([rgb(sys(8)), rgb(sys(17))], |c| [rgb(c[0].0), rgb(c[1].0)]), search_text_bg: rgb(l.color("Search_text_background", sys(5), bg)),
            search_icon: l.bmp("Search_bitmap", 0), shutdown_pad: l.nums("Shutdown_padding", true).unwrap_or_default(),
            user_outside: l.is("User_bitmap_outside"), user_size, user_frame: (named, uf_n), user_offset: l.nums("User_image_offset", false).unwrap_or(if win7 { [(ub.0 - user_size) / 2, (ub.1 - user_size) / 2] } else { [2, 2] }),
            user_alpha: l.nums::<1>("User_image_alpha", false).map_or(1.0, |v| v[0] as f32 / 255.0), user_pad: l.nums("User_image_padding", true).unwrap_or([l.scale(-4, 100), l.scale(8, 100)]), user_mask: l.bmp("User_mask", 0),
            name_pos: l.nums("User_name_position", true).unwrap_or_default(), name_align: l.raw("User_name_align").unwrap_or("center").to_lowercase(), user_font: l.font(l.raw("User_font"), ("Segoe UI", 18.0), false),
            user_color: rgb(l.color("User_text_color", sys(7), bg)), user_bmp,
            programs_bg: if l.raw("Programs_background").is_some_and(|s| s.eq_ignore_ascii_case("transparent")) { [0.0; 4] } else { rgba(pbg.0, if pbg.1 == 0 { 1.0 } else { pbg.1 as f32 / 255.0 }) },
            programs_indent: l.nums::<1>("Programs_indent", true).map_or(0, |v| v[0]), programs_icon_sel: match l.bmp("Programs_icon_selected", pbg.0) { Bmp::None => programs_icon.clone(), b => b }, programs_icon,
            pager: l.sliced("Main_pager", bg), pager_arrows: l.bmp("Main_pager_arrows", bg), pin: l.bmp("Pin_bitmap", bg), scroll_thumb: l.sliced("Scrollbar_thumb", pbg.0), scroll_bg: l.sliced("Scrollbar_background", pbg.0),
            sub_opacity: opacity(l.raw("Submenu_opacity"), sub_bmp.img().is_some()), sub_bg: rgb(sub_bg),
            sub: { let x = l.slices::<3>("Submenu_bitmap_slices_X"); Sheet { bmp: sub_bmp, x: [0, 0, 0, x[0], x[1], x[2], 0, 0, 0], y: l.slices("Submenu_bitmap_slices_Y"), pad: l.nums("Submenu_padding", true).unwrap_or_default(), ..Default::default() } },
            sub_pager: l.sliced("Submenu_pager", sub_bg), sub_pager_arrows: l.bmp("Submenu_pager_arrows", sub_bg), sub_offset: l.nums::<1>("Submenu_offset", true).map_or(0, |v| v[0]),
            items: it,
        })
    }
}

impl Skin {
    /// Fits the colors of a skin to the light or dark look.
    pub fn suit(&mut self) {
        let solid = |b: &mut Bmp| if let Bmp::Color(c) = b { *c = paper(*c); };
        if look() == 2 {
            for i in self.items.values_mut() { i.text = i.text.map(letters); i.arrow_color = i.arrow_color.map(letters); solid(&mut i.sel); solid(&mut i.sep); }
            for c in [&mut self.main_bg, &mut self.sub_bg, &mut self.programs_bg, &mut self.search_text_bg] { *c = paper(*c); }
            for b in [&mut self.main.bmp, &mut self.search.bmp, &mut self.sub.bmp, &mut self.scroll_bg.bmp, &mut self.scroll_thumb.bmp] { solid(b); }
            for b in &mut self.search_bg { solid(&mut b.bmp); }
            self.search_text = self.search_text.map(letters);
            self.user_color = letters(self.user_color);
        } else if look() == 1 && self.kind == Kind::Win7 && matches!(self.opacity, Opacity::Glass | Opacity::Alpha) {
            // White text would be lost on pale glass.
            for (k, i) in &mut self.items {
                if matches!(k, It::Main2 | It::Main2Split | It::Main2New | It::Shutdown | It::ShutdownSearch | It::ShutdownJump) {
                    for c in i.text.iter_mut().chain(&mut i.arrow_color) { if lum(*c) > 0.6 { *c = ink(c[3]); } }
                    i.shadow = [None; 4];
                    i.glow = 0;
                }
            }
            if lum(self.user_color) > 0.6 { self.user_color = ink(1.0); }
        }
    }
}

/// Folders searched for skins, best first.
pub fn folders() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Ok(e) = std::env::current_exe() { if let Some(d) = e.parent() { v.push(d.join("Skins")); } }
    if let Ok(p) = std::env::var("ProgramFiles") { v.push(Path::new(&p).join("Open-Shell").join("Skins")); }
    v
}
pub fn list(win7: bool) -> Vec<(String, PathBuf)> {
    let ext = if win7 { "skin7" } else { "skin" };
    let mut v: Vec<(String, PathBuf)> = vec![];
    for d in folders() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)) {
                let n = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                if !v.iter().any(|x| x.0.eq_ignore_ascii_case(&n)) { v.push((n, p)); }
            }
        }
    }
    v.sort();
    v
}

// ---------------------------------------------------------------- nine-slice painting

/// Nine-slice blit with nearest-neighbor stretching, exactly like Open-Shell's MarginsBlit.
/// `margins` is left, top, right, bottom. Without `alpha` the pixels replace what is there.
pub fn margins(c: &mut Canvas, src: &Pixmap, s: Rect4, d: Rect4, m: Rect4, alpha: bool) {
    let axis = |s0: i32, s1: i32, d0: i32, d1: i32, a: i32, b: i32| -> Vec<i32> {
        let n = d1 - d0;
        if n <= 0 { return vec![]; }
        let (mut x1, mut x2) = (a.min(n), (n - b).max(0));
        if x1 > x2 { x1 = (x1 + x2) / 2; x2 = x1; }
        (0..n).map(|i| {
            let seg = |o: i32, len: i32, from: i32, to: i32| if to > from { from + (o as i64 * (to - from) as i64 / len as i64) as i32 } else { -1 };
            if i < x1 { seg(i, x1, s0, s0 + a) } else if i < x2 { seg(i - x1, x2 - x1, s0 + a, s1 - b) } else { seg(i - x2, n - x2, s1 - b, s1) }
        }).collect()
    };
    let (xs, ys) = (axis(s[0], s[2], d[0], d[2], m[0], m[2]), axis(s[1], s[3], d[1], d[3], m[1], m[3]));
    let (sw, sh, dw, dh) = (src.width() as i32, src.height() as i32, c.pm.width() as i32, c.pm.height() as i32);
    let b = c.bounds.unwrap_or([0, 0, dw, dh]);
    let sp = src.data();
    let dp = c.pm.data_mut();
    for (j, &sy) in ys.iter().enumerate() {
        let y = d[1] + j as i32;
        if sy < 0 || sy >= sh || y < b[1].max(0) || y >= b[3].min(dh) { continue; }
        for (i, &sx) in xs.iter().enumerate() {
            let x = d[0] + i as i32;
            if sx < 0 || sx >= sw || x < b[0].max(0) || x >= b[2].min(dw) { continue; }
            let (so, o) = (((sy * sw + sx) * 4) as usize, ((y * dw + x) * 4) as usize);
            let q = &sp[so..so + 4];
            if alpha {
                let k = 255 - q[3] as u32;
                for n in 0..4 { dp[o + n] = (q[n] as u32 + (dp[o + n] as u32 * k + 127) / 255).min(255) as u8; }
            } else { dp[o..o + 4].copy_from_slice(q); }
        }
    }
}
pub fn sum(s: &[i32]) -> i32 { s.iter().sum() }

/// Selection bar. `part`: whole item, or the left / right half of a split item with its state row.
pub fn selection(c: &mut Canvas, i: &Item, r: Rect4, part: Option<(bool, i32)>) {
    match &i.sel {
        Bmp::None => {}
        Bmp::Color(k) => {
            let q = R::new(r[0] as f32, r[1] as f32, (r[2] - r[0]) as f32, (r[3] - r[1]) as f32);
            if part.is_none_or(|p| p.1 > 0) { fill(c, r, *k); } else { c.frame(q, 0.0, Fill::Solid(*k), 1.0); }
        }
        Bmp::Img(b) => {
            let h = if sum(&i.sy) > 0 { sum(&i.sy) } else { b.h() };
            let (x0, sl, row) = match part { Some((true, st)) => (sum(&i.sx[..3]), &i.sx[3..6], st), Some((false, st)) => (0, &i.sx[..3], st), None => (0, &i.sx[..3], 0) };
            let w = if sum(sl) > 0 { sum(sl) } else { b.w() };
            let row = if (row + 1) * h <= b.h() { row } else { 0 };
            margins(c, &b.pm, [x0, h * row, x0 + w, h * (row + 1)], r, [sl[0], i.sy[0], sl[2], i.sy[2]], true);
        }
    }
}
/// Source-over fill of whole pixels that respects `bounds`.
pub fn fill(c: &mut Canvas, r: Rect4, k: Rgba) {
    let mut p = Pixmap::new(1, 1).unwrap();
    p.fill(tiny_skia::Color::from_rgba(k[0], k[1], k[2], k[3]).unwrap());
    margins(c, &p, [0, 0, 1, 1], r, [0; 4], true);
}
/// A whole bitmap, or one cell of it, at its own size.
pub fn stamp(c: &mut Canvas, b: &SkBmp, s: Rect4, x: i32, y: i32) { margins(c, &b.pm, s, [x, y, x + s[2] - s[0], y + s[3] - s[1]], [0; 4], true) }

#[cfg(test)]
mod tests {
    use super::*;
    fn on(s: &[&str]) -> Vec<String> { s.iter().map(|x| x.to_string()).collect() }
    #[test]
    fn conditions() {
        let o = on(&["USER_IMAGE", "HIGH_DPI"]);
        assert_eq!(eval("USER_IMAGE AND HIGH_DPI", &o), Some(true));
        assert_eq!(eval("NOT TWO_COLUMNS AND (USER_NAME OR USER_IMAGE)", &o), Some(true));
        assert_eq!(eval("USER_NAME AND NOT USER_IMAGE", &o), Some(false));
        assert_eq!(eval("not not true", &o), Some(true));
        assert_eq!(eval("(USER_IMAGE", &o), None);
        assert_eq!(eval("AND", &o), None);
        assert_eq!(eval("", &o), None);
    }
    #[test]
    fn quoted_tokens() { assert_eq!(tokens("\"Segoe UI, x\",normal, -9"), ["Segoe UI, x", "normal", "-9"]); }
    #[test]
    fn slices_keep_corners() {
        let mut s = Pixmap::new(3, 1).unwrap();
        s.data_mut().copy_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255]);
        let mut c = Canvas::new(6, 1);
        margins(&mut c, &s, [0, 0, 3, 1], [0, 0, 6, 1], [1, 0, 1, 0], false);
        let px: Vec<&[u8]> = c.pm.data().chunks(4).collect();
        assert_eq!(px[0], [255, 0, 0, 255]);
        assert!(px[1..5].iter().all(|p| *p == [0, 255, 0, 255]));
        assert_eq!(px[5], [0, 0, 255, 255]);
    }
    #[test]
    fn every_installed_skin_loads() {
        let mut f = Fonts::new();
        for (win7, kinds) in [(true, &[Kind::Win7][..]), (false, &[Kind::Classic1, Kind::Classic2])] {
            for (n, path) in list(win7) { for &k in kinds { for dpi in [96, 144, 192] {
                let s = Skin::load(&path, k, dpi, "", &|_| None, [0x74, 0xB8, 0xFC], &mut f).unwrap_or_else(|| panic!("{n} {k:?}"));
                assert!(s.items[&It::Main].h > 0 && s.items[&It::Sub].h > 0, "{n}");
            } } }
        }
    }
}
