//! Drawing primitives: tiny-skia for shapes, GDI for hinted Segoe UI text, layered windows for output.
use std::collections::HashMap;
use tiny_skia::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub type Rgba = [f32; 4];
pub const fn rgb(v: u32) -> Rgba { rgba(v, 1.0) }
pub const fn rgba(v: u32, a: f32) -> Rgba {
    [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, a]
}
pub const fn white(a: f32) -> Rgba { [1.0, 1.0, 1.0, a] }
pub const fn black(a: f32) -> Rgba { [0.0, 0.0, 0.0, a] }

/// The look in use: 0 is 2009 (Windows 7 itself), 1 light, 2 dark.
pub static LOOK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn look() -> u8 { LOOK.load(std::sync::atomic::Ordering::Relaxed) }
/// Text and symbols that lie directly on the glass.
pub fn ink(a: f32) -> Rgba { if look() == 1 { rgba(0x18222E, a) } else { white(a) } }
fn turn(c: Rgba) -> Rgba {
    let l = (c[0].max(c[1]).max(c[2]) + c[0].min(c[1]).min(c[2])) / 2.0;
    let t = 0.15 + 0.80 * (1.0 - l);
    let f = |x: f32| (t + (x - l) * 0.9).clamp(0.0, 1.0);
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}
/// Colors of menus and flyouts are written for white paper; the dark look swaps light and dark and keeps the hue.
pub fn tone(c: Rgba) -> Rgba { if look() == 2 { turn(c) } else { c } }
/// For colors that come from a skin, which may be dark already.
pub fn paper(c: Rgba) -> Rgba { if look() == 2 && lum(c) > 0.5 { turn(c) } else { c } }
pub fn letters(c: Rgba) -> Rgba { if look() == 2 && lum(c) < 0.6 { turn(c) } else { c } }
pub fn lum(c: Rgba) -> f32 { 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2] }
fn col(c: Rgba) -> Color {
    let f = |x: f32| x.clamp(0.0, 1.0);
    Color::from_rgba(f(c[0]), f(c[1]), f(c[2]), f(c[3])).unwrap()
}
pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h }
    pub fn inset(&self, d: f32) -> R { R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
}

pub fn rrect(r: R, rad: f32) -> Option<Path> {
    if r.w <= 0.0 || r.h <= 0.0 { return None; }
    let rad = rad.min(r.w / 2.0).min(r.h / 2.0);
    let mut p = PathBuilder::new();
    if rad <= 0.0 {
        p.push_rect(Rect::from_xywh(r.x, r.y, r.w, r.h)?);
        return p.finish();
    }
    let k = rad * 0.4477;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    p.move_to(x0 + rad, y0);
    p.line_to(x1 - rad, y0);
    p.cubic_to(x1 - k, y0, x1, y0 + k, x1, y0 + rad);
    p.line_to(x1, y1 - rad);
    p.cubic_to(x1, y1 - k, x1 - k, y1, x1 - rad, y1);
    p.line_to(x0 + rad, y1);
    p.cubic_to(x0 + k, y1, x0, y1 - k, x0, y1 - rad);
    p.line_to(x0, y0 + rad);
    p.cubic_to(x0, y0 + k, x0 + k, y0, x0 + rad, y0);
    p.close();
    p.finish()
}

pub fn poly(pts: &[(f32, f32)]) -> Option<Path> {
    let mut p = PathBuilder::new();
    for (i, &(x, y)) in pts.iter().enumerate() { if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) } }
    p.close();
    p.finish()
}

pub enum Fill<'a> { Solid(Rgba), H(f32, f32, &'a [(f32, Rgba)]), V(f32, f32, &'a [(f32, Rgba)]), Radial(f32, f32, f32, &'a [(f32, Rgba)]) }
impl Fill<'_> {
    fn paint(&self) -> Option<Paint<'static>> {
        let mut p = Paint { anti_alias: true, ..Default::default() };
        let st = |s: &[(f32, Rgba)]| s.iter().map(|&(t, c)| GradientStop::new(t, col(c))).collect::<Vec<_>>();
        match self {
            Fill::Solid(c) => p.set_color(col(*c)),
            Fill::V(y0, y1, s) => p.shader = LinearGradient::new(Point::from_xy(0.0, *y0), Point::from_xy(0.0, *y1), st(s), SpreadMode::Pad, Transform::identity())?,
            Fill::H(x0, x1, s) => p.shader = LinearGradient::new(Point::from_xy(*x0, 0.0), Point::from_xy(*x1, 0.0), st(s), SpreadMode::Pad, Transform::identity())?,
            Fill::Radial(x, y, r, s) => p.shader = RadialGradient::new(Point::from_xy(*x, *y), Point::from_xy(*x, *y), *r, st(s), SpreadMode::Pad, Transform::identity())?,
        }
        Some(p)
    }
}

pub struct Canvas { pub pm: Pixmap, pub clip: Option<Mask>, /// Left, top, right, bottom limit for text and skin bitmaps.
    pub bounds: Option<[i32; 4]> }
impl Canvas {
    pub fn new(w: i32, h: i32) -> Canvas { Canvas { pm: Pixmap::new(w.max(1) as u32, h.max(1) as u32).unwrap(), clip: None, bounds: None } }
    pub fn w(&self) -> f32 { self.pm.width() as f32 }
    pub fn h(&self) -> f32 { self.pm.height() as f32 }
    pub fn clip(&mut self, p: Option<Path>) {
        self.clip = p.and_then(|p| {
            let mut m = Mask::new(self.pm.width(), self.pm.height())?;
            m.fill_path(&p, FillRule::Winding, true, Transform::identity());
            Some(m)
        });
    }
    pub fn path(&mut self, p: Option<Path>, f: Fill) {
        if let (Some(p), Some(paint)) = (p, f.paint()) {
            self.pm.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), self.clip.as_ref());
        }
    }
    pub fn stroke(&mut self, p: Option<Path>, f: Fill, width: f32) {
        if let (Some(p), Some(paint)) = (p, f.paint()) {
            let s = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
            self.pm.stroke_path(&p, &paint, &s, Transform::identity(), self.clip.as_ref());
        }
    }
    pub fn rect(&mut self, r: R, f: Fill) { self.path(rrect(r, 0.0), f) }
    pub fn round(&mut self, r: R, rad: f32, f: Fill) { self.path(rrect(r, rad), f) }
    /// A one-`lw` wide border lying just inside `r`.
    pub fn frame(&mut self, r: R, rad: f32, f: Fill, lw: f32) { self.stroke(rrect(r.inset(lw / 2.0), (rad - lw / 2.0).max(0.0)), f, lw) }
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), c: Rgba, w: f32) {
        let mut p = PathBuilder::new();
        p.move_to(a.0, a.1);
        p.line_to(b.0, b.1);
        self.stroke(p.finish(), Fill::Solid(c), w);
    }
    pub fn circle(&mut self, x: f32, y: f32, r: f32, f: Fill) { self.path(PathBuilder::from_circle(x, y, r), f) }
    pub fn blit(&mut self, src: &Pixmap, x: f32, y: f32, a: f32) {
        let p = PixmapPaint { opacity: a, ..Default::default() };
        self.pm.draw_pixmap(x as i32, y as i32, src.as_ref(), &p, Transform::identity(), self.clip.as_ref());
    }
    /// Draw an icon scaled into a square of `size`.
    pub fn icon(&mut self, i: &Icon, x: f32, y: f32, size: f32, a: f32) {
        let k = size / i.pm.width().max(i.pm.height()) as f32;
        let q = if (k - 1.0).abs() < 0.01 { FilterQuality::Nearest } else { FilterQuality::Bicubic };
        // Halve first when shrinking a lot, a single bicubic tap would alias.
        let mut src = std::borrow::Cow::Borrowed(&i.pm);
        let mut k = k;
        while k < 0.6 { src = std::borrow::Cow::Owned(half(&src)); k = size / src.width().max(src.height()) as f32; }
        let p = PixmapPaint { opacity: a, quality: q, ..Default::default() };
        let t = Transform::from_row(k, 0.0, 0.0, k, x.round(), y.round());
        self.pm.draw_pixmap(0, 0, src.as_ref().as_ref(), &p, t, self.clip.as_ref());
    }
}

fn half(p: &Pixmap) -> Pixmap {
    let (w, h) = ((p.width() / 2).max(1), (p.height() / 2).max(1));
    let mut o = Pixmap::new(w, h).unwrap();
    let (sw, sh, s) = (p.width(), p.height(), p.data());
    let d = o.data_mut();
    for y in 0..h { for x in 0..w { for c in 0..4 {
        let at = |xx: u32, yy: u32| s[((yy.min(sh - 1) * sw + xx.min(sw - 1)) * 4 + c) as usize] as u32;
        d[((y * w + x) * 4 + c) as usize] =
            ((at(x * 2, y * 2) + at(x * 2 + 1, y * 2) + at(x * 2, y * 2 + 1) + at(x * 2 + 1, y * 2 + 1) + 2) / 4) as u8;
    } } }
    o
}

#[derive(Clone)]
pub struct Icon { pub pm: Pixmap, pub color: Rgba }
impl Icon {
    /// White-only artwork, made for dark taskbars, in dark gray so it shows on a white panel.
    pub fn on_white(&self) -> Option<Icon> {
        let light = self.pm.data().chunks_exact(4).filter(|p| p[3] > 60).all(|p| p[..3].iter().all(|v| *v as u32 * 100 >= p[3] as u32 * 82));
        if !light { return None; }
        let mut pm = self.pm.clone();
        for p in pm.data_mut().chunks_exact_mut(4) { for i in 0..3 { p[i] = (p[3] as u32 * 80 / 255) as u8; } }
        Some(Icon { pm, color: self.color })
    }
    pub fn from_pixmap(pm: Pixmap) -> Icon {
        // Dominant color, weighted towards saturated pixels: drives the hot-track glow.
        let (mut s, mut n) = ([0f32; 3], 0f32);
        for p in pm.data().chunks_exact(4) {
            if p[3] < 128 { continue; }
            let c = [p[0] as f32, p[1] as f32, p[2] as f32];
            let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let w = 0.02 + ((mx - mn) / 255.0).powi(2);
            for i in 0..3 { s[i] += c[i] * w; }
            n += w;
        }
        let mut c = if n > 0.0 { s.map(|v| v / n / 255.0) } else { [0.6, 0.8, 1.0] };
        let mx = c[0].max(c[1]).max(c[2]).max(0.05);
        c = c.map(|v| v / mx);
        Icon { pm, color: [c[0], c[1], c[2], 1.0] }
    }

    /// `data` is top-down BGRA.
    fn from_bgra(w: u32, h: u32, mut data: Vec<u8>, premultiplied: bool) -> Option<Icon> {
        let mut pm = Pixmap::new(w, h)?;
        for p in data.chunks_exact_mut(4) {
            p.swap(0, 2);
            let a = p[3] as u32;
            for c in &mut p[..3] { *c = if premultiplied { (*c).min(a as u8) } else { ((*c as u32 * a + 127) / 255) as u8 }; }
        }
        pm.data_mut().copy_from_slice(&data);
        Some(Icon::from_pixmap(pm))
    }

    pub fn from_hbitmap(b: HBITMAP) -> Option<Icon> {
        let (w, h, d) = bits(b)?;
        Icon::from_bgra(w, h, d, true)
    }

    /// Converts without taking ownership of the handle.
    pub fn from_hicon(i: HICON) -> Option<Icon> {
        unsafe {
            let mut ii = ICONINFO::default();
            GetIconInfo(i, &mut ii).ok()?;
            let color = if ii.hbmColor.is_invalid() { None } else { bits(ii.hbmColor) };
            let mask = bits(ii.hbmMask);
            let _ = DeleteObject(ii.hbmColor.into());
            let _ = DeleteObject(ii.hbmMask.into());
            let (mw, _, m) = mask?;
            let (w, h, mut d) = match color {
                Some(c) => c,
                None => { // Monochrome: AND mask on top, XOR mask below.
                    let h = m.len() as u32 / 4 / mw / 2;
                    let n = (mw * h * 4) as usize;
                    let mut d = m[n..].to_vec();
                    for (p, q) in d.chunks_exact_mut(4).zip(m.chunks_exact(4)) { p[3] = if q[0] == 0 { 255 } else { 0 }; }
                    return Icon::from_bgra(mw, h, d, false);
                }
            };
            if d.chunks_exact(4).all(|p| p[3] == 0) {
                for (p, q) in d.chunks_exact_mut(4).zip(m.chunks_exact(4)) { p[3] = if q[0] == 0 { 255 } else { 0 }; }
            }
            Icon::from_bgra(w, h, d, false)
        }
    }
}

fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h,
        biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

fn bits(b: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 { return None; }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 2048 || h > 4096 { return None; }
        let mut d = vec![0u8; (w * h * 4) as usize];
        let mut bi = header(w, h);
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(d.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n != 0).then_some((w as u32, h as u32, d))
    }
}

/// Push a canvas to a layered window at the given screen position.
pub fn present(hwnd: HWND, pm: &Pixmap, x: i32, y: i32, alpha: u8) {
    unsafe {
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        let dc = CreateCompatibleDC(None);
        let mut p = std::ptr::null_mut();
        if let Ok(b) = CreateDIBSection(Some(dc), &header(w, h), DIB_RGB_COLORS, &mut p, None, 0) {
            let out = std::slice::from_raw_parts_mut(p as *mut u32, (w * h) as usize);
            for (o, s) in out.iter_mut().zip(pm.data().chunks_exact(4)) {
                *o = u32::from_le_bytes([s[2], s[1], s[0], s[3]]);
            }
            let old = SelectObject(dc, b.into());
            let bf = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 1 };
            let _ = UpdateLayeredWindow(hwnd, None, Some(&POINT { x, y }), Some(&SIZE { cx: w, cy: h }), Some(dc),
                Some(&POINT::default()), COLORREF(0), Some(&bf), ULW_ALPHA);
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(dc);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align { Left, Center, Right }

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FontSpec { pub family: String, pub px: i32, pub weight: i32, pub italic: bool }
impl FontSpec { pub fn ui(px: f32, bold: bool) -> Self { FontSpec { family: "Segoe UI".into(), px: px.round() as i32, weight: if bold { 700 } else { 400 }, italic: false } } }

const TW: i32 = 1600;
const TH: i32 = 160;
pub struct Fonts { dc: HDC, bits: *mut u32, cache: HashMap<FontSpec, HFONT> }
impl Fonts {
    pub fn new() -> Fonts {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut p = std::ptr::null_mut();
            let b = CreateDIBSection(Some(dc), &header(TW, TH), DIB_RGB_COLORS, &mut p, None, 0).expect("text surface");
            SelectObject(dc, b.into());
            SetTextColor(dc, COLORREF(0xFFFFFF));
            SetBkMode(dc, TRANSPARENT);
            Fonts { dc, bits: p as *mut u32, cache: HashMap::new() }
        }
    }
    fn select(&mut self, f: &FontSpec) {
        let h = match self.cache.get(f) {
            Some(h) => *h,
            None => unsafe {
                let n = crate::util::w(&f.family);
                let h = CreateFontW(-f.px, 0, 0, 0, f.weight, f.italic as u32, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                    CLIP_DEFAULT_PRECIS, FONT_QUALITY(6), 0, PCWSTR(n.as_ptr()));
                self.cache.insert(f.clone(), h);
                h
            },
        };
        unsafe { SelectObject(self.dc, h.into()); }
    }
    pub fn measure(&mut self, t: &str, px: f32, bold: bool) -> (f32, f32) { self.measure_f(t, &FontSpec::ui(px, bold)) }
    pub fn measure_f(&mut self, t: &str, f: &FontSpec) -> (f32, f32) {
        self.select(f);
        let u: Vec<u16> = t.encode_utf16().collect();
        let mut s = SIZE::default();
        unsafe { let _ = GetTextExtentPoint32W(self.dc, &u, &mut s); }
        (s.cx as f32, s.cy as f32)
    }
    /// (line height, average character width)
    pub fn metrics(&mut self, f: &FontSpec) -> (i32, i32) {
        self.select(f);
        let mut m = TEXTMETRICW::default();
        unsafe { let _ = GetTextMetricsW(self.dc, &mut m); }
        (m.tmHeight, m.tmAveCharWidth)
    }
    pub fn draw(&mut self, c: &mut Canvas, t: &str, r: R, px: f32, bold: bool, color: Rgba, al: Align) { self.draw_f(c, t, r, &FontSpec::ui(px, bold), color, al) }
    /// Single line, vertically centered in `r`, ellipsized when too long.
    /// ClearType with natural spacing where the background is solid; on glass there is no color to blend
    /// the three stripes with, so their average is used there and nothing gets colored fringes.
    pub fn draw_f(&mut self, c: &mut Canvas, t: &str, r: R, f: &FontSpec, color: Rgba, al: Align) {
        let mut u: Vec<u16> = t.encode_utf16().take(1024).collect();
        if u.is_empty() || r.w < 1.0 { return; }
        let (tw, th) = self.measure_f(t, f);
        let w = (tw.min(r.w).ceil() as i32 + 6).min(TW);
        let h = (th as i32).min(TH);
        let mut rc = RECT { left: 2, top: 0, right: (r.w as i32 + 2).min(w), bottom: h };
        unsafe {
            for y in 0..h { std::slice::from_raw_parts_mut(self.bits.add((y * TW) as usize), w as usize).fill(0); }
            DrawTextW(self.dc, &mut u, &mut rc, DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            let _ = GdiFlush();
        }
        let tw = tw.min(r.w);
        let x0 = match al { Align::Left => r.x, Align::Center => r.x + (r.w - tw) / 2.0, Align::Right => r.right() - tw }.round() as i32;
        let y0 = (r.y + (r.h - th) / 2.0).round() as i32;
        let (cw, ch) = (c.pm.width() as i32, c.pm.height() as i32);
        let clip = c.bounds;
        let d = c.pm.data_mut();
        for y in 0..h { for x in 0..w {
            let (px, py) = (x0 + x - 2, y0 + y);
            if px < 0 || py < 0 || px >= cw || py >= ch { continue; }
            if let Some(b) = clip { if px < b[0] || py < b[1] || px >= b[2] || py >= b[3] { continue; } }
            let v = unsafe { *self.bits.add((y * TW + x) as usize) };
            if v & 0xFFFFFF == 0 { continue; }
            let rgb = [16, 8, 0].map(|k| (v >> k & 255) as f32 / 255.0 * color[3]);
            let mean = (rgb[0] + rgb[1] + rgb[2]) / 3.0;
            let o = ((py * cw + px) * 4) as usize;
            let cov = if d[o + 3] == 255 { rgb } else { [mean; 3] };
            for i in 0..3 { d[o + i] = (color[i] * cov[i] * 255.0 + d[o + i] as f32 * (1.0 - cov[i])).round().min(255.0) as u8; }
            d[o + 3] = (mean * 255.0 + d[o + 3] as f32 * (1.0 - mean)).round().min(255.0) as u8;
            for i in 0..3 { d[o + i] = d[o + i].min(d[o + 3]); }
        } }
    }
}
