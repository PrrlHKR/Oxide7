//! The Windows 7 Aero look, drawn procedurally. No Microsoft artwork is included.
use crate::gfx::*;
use tiny_skia::PathBuilder;

pub fn px(s: f32) -> f32 { s.floor().max(1.0) }

fn glass_tint(c: &mut Canvas, r: R, rad: f32, color: [u8; 4], dark: f32) {
    let base = [color[0] as f32 / 255.0, color[1] as f32 / 255.0, color[2] as f32 / 255.0, 1.0];
    let k = color[3] as f32 / 255.0;
    let mut t = mix(base, black(1.0), dark);
    t[3] = match look() { 1 => 0.58 + 0.34 * k, 2 => 0.50 + 0.36 * k, _ => 0.18 + 0.60 * k };
    c.round(r, rad, Fill::Solid(t));
}

/// Slanted reflections that DWM paints over every sheet of glass.
fn reflections(c: &mut Canvas, h: f32, s: f32, a: f32) {
    let w = c.w();
    let mut x = -60.0 * s;
    let mut i = 0;
    while x < w {
        // Soft on the trailing side, crisp on the leading one, like light through a window.
        let bw = [190.0, 60.0, 280.0, 100.0][i % 4] * s;
        let k = a * [1.0, 0.6, 0.8, 1.2][i % 4];
        for j in 0..10 {
            let (p, q) = (x + bw * j as f32 / 10.0, x + bw * (j + 1) as f32 / 10.0);
            c.path(poly(&[(p + h, 0.0), (q + h, 0.0), (q, h), (p, h)]), Fill::V(0.0, h, &[(0.0, white(k * (0.25 + 0.75 * j as f32 / 9.0))), (1.0, white(k * 0.35 * (0.25 + 0.75 * j as f32 / 9.0)))]));
        }
        x += bw + [230.0, 60.0, 350.0, 130.0][i % 4] * s;
        i += 1;
    }
}

pub fn bar(c: &mut Canvas, s: f32, color: [u8; 4], top: bool) {
    let (w, h, l) = (c.w(), c.h(), px(s));
    let all = R::new(0.0, 0.0, w, h);
    glass_tint(c, all, 0.0, color, 0.0);
    reflections(c, h, s, 0.085);
    // Nearly flat: a little light under the edge, a hint of shade in the lower part.
    c.rect(all, Fill::V(0.0, h, &[(0.0, white(0.12)), (0.12, white(0.045)), (0.62, white(0.035)), (0.62, white(0.0)), (1.0, white(0.0))]));
    if top {
        c.rect(R::new(0.0, h - l, w, l), Fill::Solid(black(0.65)));
        c.rect(R::new(0.0, h - 2.0 * l, w, l), Fill::Solid(white(0.28)));
    } else {
        c.rect(R::new(0.0, 0.0, w, l), Fill::Solid(black(0.65)));
        c.rect(R::new(0.0, l, w, l), Fill::Solid(white(0.42)));
    }
}

#[derive(Default, Clone, Copy)]
pub struct BtnState {
    pub running: bool, pub active: bool, pub pressed: bool,
    pub hot: f32, pub mouse_x: f32, pub flash: f32, pub layers: u32,
    /// 0 none, 1 indeterminate, 2 normal, 4 error, 8 paused
    pub progress: u32, pub value: f32, pub phase: f32,
    pub color: Rgba,
}

fn btn_face(w: f32, h: f32, s: f32, st: &BtnState) -> Canvas {
    let mut c = Canvas::new(w as i32, h as i32);
    let l = px(s);
    let r = R::new(0.0, 0.0, w, h);
    let rad = 3.0 * s;
    let vis = if st.running { 1.0 } else { st.hot };
    if vis <= 0.0 { return c; }
    c.clip(rrect(r, rad));
    // Glass body, brightest in the upper left corner.
    let (t, m, b) = if st.pressed { (0.16, 0.06, 0.10) } else if st.active { (0.50, 0.36, 0.26) } else if st.running { (0.22, 0.13, 0.07) } else { (0.24, 0.12, 0.05) };
    let (t, m, b) = (t * vis, m * vis, b * vis);
    c.rect(r, Fill::V(0.0, h, &[(0.0, white(t)), (0.5, white(m)), (1.0, white(b))]));
    if !st.pressed { let g = w.min(62.0 * s) * 1.05; c.rect(r, Fill::Radial(0.0, 0.0, g, &[(0.0, white(if st.active { 0.50 } else { 0.38 } * vis)), (0.5, white(0.14 * vis)), (1.0, white(0.0))])); }
    if st.pressed { c.rect(r, Fill::Solid(black(0.18))); }
    if st.flash > 0.0 {
        let f = st.flash;
        c.rect(r, Fill::V(0.0, h, &[(0.0, rgba(0xFFD9A0, 0.75 * f)), (0.5, rgba(0xF7A23B, 0.75 * f)), (0.5, rgba(0xEE7F13, 0.85 * f)), (1.0, rgba(0xFFC45C, 0.9 * f))]));
    }
    if st.progress != 0 {
        let (hi, lo) = match st.progress { 4 => (0xFF9A8A, 0xD8200F), 8 => (0xFFF6A0, 0xE0C410), _ => (0xB4F5A8, 0x1FB52A) };
        let grad = [(0.0, rgba(hi, 0.80)), (0.5, rgba(lo, 0.62)), (0.5, rgba(lo, 0.80)), (1.0, rgba(hi, 0.80))];
        if st.progress == 1 {
            let bw = w * 0.5;
            let x = -bw + (w + bw) * st.phase;
            for i in 0..12 {
                let e = 1.0 - ((i as f32 + 0.5) / 6.0 - 1.0).abs();
                let g: Vec<_> = grad.iter().map(|&(p, k)| (p, [k[0], k[1], k[2], k[3] * e])).collect();
                c.rect(R::new(x + bw * i as f32 / 12.0, 0.0, bw / 12.0, h), Fill::V(0.0, h, &g));
            }
        } else {
            c.rect(R::new(0.0, 0.0, (w * st.value).round(), h), Fill::V(0.0, h, &grad));
        }
    }
    // Color hot-track: a light in the icon's color under the cursor.
    if st.hot > 0.0 && !st.pressed {
        let k = st.hot * if st.running { 1.0 } else { 0.55 };
        let a = mix(st.color, white(1.0), 0.35);
        let g = |x: f32| [a[0], a[1], a[2], x * k];
        let rr = w.min(80.0 * s) * 0.95;
        c.rect(r, Fill::Radial(st.mouse_x, h * 1.02, rr, &[(0.0, white(0.98 * k)), (0.16, white(0.55 * k)), (0.30, g(0.85)), (0.62, g(0.40)), (1.0, g(0.0))]));
        c.rect(R::new(0.0, 0.0, w, h * 0.5), Fill::V(0.0, h * 0.5, &[(0.0, white(0.18 * k)), (1.0, white(0.06 * k))]));
    }
    c.clip = None;
    c.frame(r, rad, Fill::Solid(rgba(0x00142A, 0.74 * vis)), l);
    let hi = if st.pressed { 0.14 } else if st.active { 0.85 } else { 0.60 };
    c.frame(r.inset(l), rad - l, Fill::V(0.0, h, &[(0.0, white(hi * vis)), (0.5, white(hi * 0.85 * vis)), (1.0, white(hi * 0.80 * vis))]), l);
    if st.pressed { c.rect(R::new(l * 2.0, l, w - 4.0 * l, l * 2.0), Fill::Solid(black(0.25))); }
    c
}

/// Task button background including the stacked edges of a multi-window group. Returns the face width.
pub fn button(c: &mut Canvas, r: R, s: f32, st: &BtnState) -> f32 {
    let (step, l) = ((4.0 * s).round(), px(s));
    let face = r.w - step * st.layers as f32;
    // The windows behind show as plain slivers as tall as the button, each ending in its own light and dark line.
    for i in 0..st.layers {
        let (x, k) = (r.x + face + step * i as f32, 1.0 - 0.35 * i as f32);
        c.rect(R::new(x, r.y, step, r.h), Fill::V(r.y, r.bottom(), &[(0.0, white((0.30 + 0.30 * st.hot) * k)), (1.0, white((0.12 + 0.20 * st.hot) * k))]));
        c.rect(R::new(x + step - 2.0 * l, r.y + l, l, r.h - 2.0 * l), Fill::Solid(white(0.48 * k)));
        c.rect(R::new(x + step - l, r.y, l, r.h), Fill::Solid(black(0.55 * k)));
        c.rect(R::new(x, r.y, step, l), Fill::Solid(black(0.55 * k)));
        c.rect(R::new(x, r.bottom() - l, step, l), Fill::Solid(black(0.45 * k)));
    }
    c.blit(&btn_face(face, r.h, s, st).pm, r.x, r.y, 1.0);
    face
}

/// The sheet of glass Aero Peek leaves in place of a window.
pub fn ghost(c: &mut Canvas, r: R, s: f32) {
    let l = px(s);
    c.round(r, 6.0 * s, Fill::V(r.y, r.bottom(), &[(0.0, white(0.10)), (0.25, white(0.035)), (1.0, white(0.05))]));
    c.frame(r, 6.0 * s, Fill::Solid(rgba(0x04182C, 0.65)), l);
    c.frame(r.inset(l), 5.0 * s, Fill::V(r.y, r.bottom(), &[(0.0, white(0.80)), (0.5, white(0.48)), (1.0, white(0.62))]), l);
}

/// Light spilling out around the orb while the mouse is over it.
fn halo(c: &mut Canvas, cx: f32, cy: f32, rad: f32, hot: f32) {
    if hot <= 0.0 { return; }
    let g = rad * 1.62;
    c.circle(cx, cy, g, Fill::Radial(cx, cy, g, &[(0.0, rgba(0xE8FBFF, hot)), (0.60, rgba(0xA6EBFF, 0.95 * hot)), (0.72, rgba(0x6FD6FF, 0.55 * hot)), (0.86, rgba(0x4BC0FF, 0.20 * hot)), (1.0, rgba(0x3AB4FF, 0.0))]));
}
/// The Start orb as Windows 7 shows it: a thin pale ring on the glass, frosted light over the upper half, dark water
/// below with cyan light at the bottom, and a small saturated flag. Lit, the four colors of the flag spill outwards.
pub fn orb(c: &mut Canvas, cx: f32, cy: f32, rad: f32, hot: f32, pressed: bool) {
    let r = rad * 0.92;
    let lights = [((-0.52, -0.38), 0xFF5A3C), ((0.62, -0.30), 0x4CE83A), ((-0.42, 0.52), 0x22C4FF), ((0.40, 0.58), 0xFFF08A)];
    if hot > 0.0 {
        c.circle(cx, cy, rad * 1.5, Fill::Radial(cx, cy, rad * 1.5, &[(0.0, rgba(0x9FE8FF, 0.45 * hot)), (0.62, rgba(0x9FE8FF, 0.34 * hot)), (1.0, rgba(0x9FE8FF, 0.0))]));
        for ((x, y), v) in lights { let (x, y, g) = (cx + x * rad * 1.15, cy + y * rad * 1.15, rad * 0.85); c.circle(x, y, g, Fill::Radial(x, y, g, &[(0.0, rgba(v, 0.62 * hot)), (0.45, rgba(v, 0.27 * hot)), (1.0, rgba(v, 0.0))])); }
    }
    // Ring: glass seen edge-on.
    c.circle(cx, cy, rad, Fill::V(cy - rad, cy + rad, &[(0.0, white(0.20)), (0.5, white(0.10)), (1.0, white(0.14))]));
    c.stroke(PathBuilder::from_circle(cx, cy, rad * 0.985), Fill::V(cy - rad, cy + rad, &[(0.0, rgba(0xD8ECFA, 0.62)), (0.5, rgba(0xBFE0F6, 0.42)), (1.0, rgba(0xBFE6FA, 0.50))]), rad * 0.036);
    let body = PathBuilder::from_circle(cx, cy, r);
    c.path(body.clone(), Fill::V(cy - r, cy + r, &[(0.0, rgb(0x35526C)), (0.45, rgb(0x16364F)), (0.55, rgb(0x0A2C48)), (0.78, rgb(0x0B4C78)), (1.0, rgb(0x0E86BE))]));
    c.path(body.clone(), Fill::Radial(cx, cy + r * 1.02, r * 1.02, &[(0.0, rgba(0x2FE6FF, 1.0)), (0.32, rgba(0x14BCEE, 0.82)), (0.68, rgba(0x0F7DB8, 0.36)), (1.0, rgba(0x0F6BA5, 0.0))]));
    // The colors of the flag light the ball a little always, and fill it when hot.
    c.clip(body.clone());
    for ((x, y), v) in lights { let (x, y, g, k) = (cx + x * r * 0.95, cy + y * r * 0.95, r * 0.95, 0.10 + 0.72 * hot); c.circle(x, y, g, Fill::Radial(x, y, g, &[(0.0, rgba(v, k)), (0.5, rgba(v, k * 0.55)), (1.0, rgba(v, 0.0))])); }
    c.clip = None;
    // Frosted light over the upper half, ending in a crisp horizon.
    let mut p = PathBuilder::new();
    let (w, t, h) = (r * 0.985, cy - r * 0.985, cy - r * 0.03);
    let k = 0.5523;
    p.move_to(cx - w, h);
    p.cubic_to(cx - w, h - (h - t) * k, cx - w * k, t, cx, t);
    p.cubic_to(cx + w * k, t, cx + w, h - (h - t) * k, cx + w, h);
    p.cubic_to(cx + w * 0.55, h + r * 0.09, cx - w * 0.55, h + r * 0.09, cx - w, h);
    p.close();
    let gloss = p.finish();
    let g = 1.0 - 0.30 * hot;
    c.path(gloss.clone(), Fill::V(t, h + r * 0.06, &[(0.0, white(0.90 * g)), (0.22, white(0.66 * g)), (0.60, white(0.47 * g)), (1.0, white(0.36 * g))]));
    // Flag: a hump on the left, a dip on the right, leaning forward.
    let f = rad * 0.51;
    let pt = |u: f32, v: f32| (cx + f * (u * 0.98 - v * 0.21) + rad * 0.02, cy + f * (v * 0.90 + (u * std::f32::consts::PI).sin() * 0.20 + u * 0.17) - rad * 0.02);
    let gap = 0.075;
    let pane = |u0: f32, v0: f32, grow: f32, dy: f32| {
        let (a, b, e, h) = (u0 - grow, u0 + 1.0 - gap + grow, v0 - grow, v0 + 1.0 - gap + grow);
        let mut p = vec![];
        for i in 0..=16 { let (x, y) = pt(a + (b - a) * i as f32 / 16.0, e); p.push((x, y + dy)); }
        for i in 0..=16 { let (x, y) = pt(b - (b - a) * i as f32 / 16.0, h); p.push((x, y + dy)); }
        poly(&p)
    };
    // Place, then where the light sits in the pane, then light, middle and edge color.
    let panes = [((-1.0, -1.0), (0.80, 0.95), 0xFFB83C, 0xF0641E, 0xCC2A04), ((gap, -1.0), (0.20, 0.75), 0xD2F560, 0x6CC21C, 0x1C7C10), ((-1.0, gap), (0.85, 0.20), 0xD6F3FF, 0x2C9EF2, 0x0650B4), ((gap, gap), (0.35, 0.30), 0xFFF36E, 0xFFCC00, 0xFF9400)];
    for q in [0.10, 0.07, 0.04] { for ((u, v), ..) in panes { c.path(pane(u, v, q, rad * 0.025), Fill::Solid(rgba(0x06263C, 0.24 * (1.0 - 0.6 * hot)))); } }
    for ((u, v), (lu, lv), hi, mid, lo) in panes {
        let q = |x: u32| mix(rgb(x), white(1.0), 0.14 * hot);
        let (lx, ly) = pt(u + lu, v + lv);
        c.path(pane(u, v, 0.0, 0.0), Fill::Radial(lx, ly, f * 1.10, &[(0.0, q(hi)), (0.42, q(mid)), (1.0, q(lo))]));
    }
    // Light where the four panes meet.
    let (gx, gy) = pt(gap / 2.0 - 0.04, gap / 2.0 - 0.04);
    c.circle(gx, gy, r * 0.62, Fill::Radial(gx, gy, r * 0.62, &[(0.0, rgba(0xF6FFFF, 0.72 + 0.20 * hot)), (0.22, rgba(0xE2FAFF, 0.42 + 0.24 * hot)), (0.55, rgba(0xBDF0FF, 0.13 + 0.16 * hot)), (1.0, rgba(0xBDF0FF, 0.0))]));
    // A breath of the frosting passes in front of the flag.
    c.path(gloss, Fill::V(t, h, &[(0.0, white(0.24)), (0.45, white(0.05)), (1.0, white(0.03))]));
    if pressed { c.path(body, Fill::Solid(rgba(0x03182C, 0.30))); }
}

/// Optional user supplied orb: normal, hot and pressed frames stacked top to bottom.
pub fn orb_image(c: &mut Canvas, img: &tiny_skia::Pixmap, cx: f32, cy: f32, s: f32, hot: f32, pressed: bool) {
    let fh = img.height() / 3;
    let fw = img.width();
    if fh == 0 { return; }
    // The stock artwork is a 54 pixel frame at 96 dpi including its glow margin.
    let size = 54.0 * s;
    let mut draw = |n: u32, a: f32| {
        if a <= 0.0 { return; }
        let Some(r) = tiny_skia::IntRect::from_xywh(0, (n * fh) as i32, fw, fh) else { return };
        let Some(f) = img.clone_rect(r) else { return };
        let i = Icon { pm: f, color: white(1.0) };
        c.icon(&i, (cx - size / 2.0).round(), (cy - size / 2.0).round(), size.round(), a);
    };
    if pressed { return draw(2, 1.0); }
    draw(0, 1.0);
    draw(1, hot);
}
pub fn load_orb(path: &str) -> Option<tiny_skia::Pixmap> {
    if path.is_empty() { return None; }
    if path.to_lowercase().ends_with(".png") { return tiny_skia::Pixmap::load_png(path).ok(); }
    use windows::Win32::UI::WindowsAndMessaging::*;
    let w = crate::util::w(path);
    unsafe {
        let b = LoadImageW(None, crate::util::p(&w), IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE | LR_CREATEDIBSECTION).ok()?;
        let b = windows::Win32::Graphics::Gdi::HBITMAP(b.0);
        let i = Icon::from_hbitmap(b);
        let _ = windows::Win32::Graphics::Gdi::DeleteObject(b.into());
        i.map(|i| i.pm)
    }
}

/// White text on glass: a soft dark edge so it reads on anything, and a blue-white bloom as `hot` rises.
pub fn glass_text(c: &mut Canvas, f: &mut Fonts, t: &str, r: R, px: f32, s: f32, hot: f32, al: Align) {
    let (w, h) = (r.w.ceil() as i32 + 1, r.h.ceil() as i32 + 1);
    if w < 2 || h < 2 || t.is_empty() { return; }
    let mut m = Canvas::new(w, h);
    f.draw(&mut m, t, R::new(0.0, 0.0, r.w, r.h), px, false, white(1.0), al);
    let mut a: Vec<f32> = m.pm.data().chunks_exact(4).map(|p| p[3] as f32).collect();
    let k = (2.0 * s).round().max(1.0) as usize;
    for _ in 0..2 { blur(&mut a, w as usize, h as usize, k); }
    let put = |c: &mut Canvas, col: Rgba, gain: f32| {
        let mut g = Canvas::new(w, h);
        for (o, v) in g.pm.data_mut().chunks_exact_mut(4).zip(&a) {
            let q = (v / 255.0 * gain).min(1.0) * col[3];
            for j in 0..3 { o[j] = (col[j] * q * 255.0) as u8; }
            o[3] = (q * 255.0) as u8;
        }
        c.blit(&g.pm, r.x.round(), r.y.round(), 1.0);
    };
    if look() == 1 { put(c, white(0.70), 2.0); } else { put(c, rgba(0x061523, 0.62 * (1.0 - 0.6 * hot)), 1.9); }
    if hot > 0.0 { put(c, rgba(0x9FE4FF, 0.95 * hot), 2.6); }
    f.draw(c, t, r, px, false, ink(1.0), al);
}
fn blur(a: &mut [f32], w: usize, h: usize, k: usize) {
    let n = (2 * k + 1) as f32;
    let mut t = vec![0.0; w.max(h)];
    let mut line = |a: &mut [f32], start: usize, step: usize, len: usize| {
        let mut sum: f32 = (0..k.min(len)).map(|i| a[start + i * step]).sum();
        for i in 0..len {
            if i + k < len { sum += a[start + (i + k) * step]; }
            t[i] = sum / n;
            if i >= k { sum -= a[start + (i - k) * step]; }
        }
        for i in 0..len { a[start + i * step] = t[i]; }
    };
    for y in 0..h { line(a, y * w, 1, w); }
    for x in 0..w { line(a, x, w, h); }
}
/// Round light behind icons in the notification area.
pub fn bloom(c: &mut Canvas, r: R, a: f32) {
    if a <= 0.0 { return; }
    let (x, y, q) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w.max(r.h) * 0.72);
    c.circle(x, y, q, Fill::Radial(x, y, q, &[(0.0, rgba(0xF2FCFF, 0.70 * a)), (0.35, rgba(0xA9E5FF, 0.42 * a)), (1.0, rgba(0x6CCBFF, 0.0))]));
}

pub fn show_desktop(c: &mut Canvas, r: R, s: f32, hot: f32, pressed: bool) {
    let l = px(s);
    let a =  0.10 + 0.32 * hot;
    c.rect(r, Fill::Solid(rgba(0x04182C, 0.26 * (1.0 - hot))));
    c.rect(r, Fill::V(r.y, r.bottom(), &[(0.0, white(a * 1.6)), (0.5, white(a * 0.8)), (0.5, white(a * 0.35)), (1.0, white(a))]));
    if hot > 0.0 { let (x, y, q) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w.max(r.h) * 0.75); c.rect(r, Fill::Radial(x, y, q, &[(0.0, rgba(0xF4FDFF, 0.80 * hot)), (0.5, rgba(0xA9E5FF, 0.45 * hot)), (1.0, rgba(0x6CCBFF, 0.0))])); }
    if pressed { c.rect(r, Fill::Solid(black(0.3))); }
    c.frame(r, 0.0, Fill::Solid(black(0.55)), l);
    c.frame(r.inset(l), 0.0, Fill::Solid(white(0.30 + 0.25 * hot)), l);
}

/// Hover frame behind tray icons, the chevron and the clock.
pub fn tray_hot(c: &mut Canvas, r: R, s: f32, a: f32, pressed: bool) {
    if a <= 0.0 { return; }
    let l = px(s);
    let k = if pressed { 0.5 } else { 1.0 };
    c.clip(rrect(r, 2.0 * s));
    bloom(c, r, a * k);
    c.clip = None;
    c.round(r, 2.0 * s, Fill::V(r.y, r.bottom(), &[(0.0, white(0.30 * a * k)), (0.5, white(0.14 * a * k)), (0.5, white(0.06 * a * k)), (1.0, white(0.24 * a * k))]));
    c.frame(r, 2.0 * s, Fill::Solid(white(0.45 * a)), l);
}

pub fn chevron(c: &mut Canvas, cx: f32, cy: f32, s: f32, down: bool) {
    let d = if down { -1.0 } else { 1.0 };
    let (w, h) = (4.0 * s, 2.2 * s);
    c.path(poly(&[(cx - w, cy + h * d), (cx, cy - h * d), (cx + w, cy + h * d)]), Fill::Solid(ink(0.95)));
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sys { Flag, Battery, Network, Volume }

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct SysState {
    pub volume: f32, pub muted: bool, pub audio: bool,
    /// 0 disconnected, 1 wired, 2 wireless
    pub net: u8, pub signal: u8,
    pub battery: Option<u8>, pub charging: bool,
}

/// 16x16 logical system tray glyphs. `ink` is the main color.
pub fn sys_icon(c: &mut Canvas, k: Sys, x: f32, y: f32, s: f32, st: &SysState, ink: Rgba) {
    let p = |a: f32, b: f32| (x + a * s, y + b * s);
    let q = |a: f32, b: f32, w: f32, h: f32| R::new(x + a * s, y + b * s, w * s, h * s);
    let dim = [ink[0], ink[1], ink[2], ink[3] * 0.35];
    let cross = |c: &mut Canvas| {
        c.circle(x + 11.5 * s, y + 11.5 * s, 4.3 * s, Fill::V(y + 7.0 * s, y + 16.0 * s, &[(0.0, rgb(0xF27A6A)), (1.0, rgb(0xB3150A))]));
        let (a, b, e, f) = (p(9.8, 9.8), p(13.2, 13.2), p(13.2, 9.8), p(9.8, 13.2));
        c.line(a, b, white(1.0), 1.4 * s);
        c.line(e, f, white(1.0), 1.4 * s);
    };
    match k {
        Sys::Volume => {
            c.path(poly(&[p(1.0, 5.5), p(3.5, 5.5), p(7.5, 2.0), p(7.5, 14.0), p(3.5, 10.5), p(1.0, 10.5)]), Fill::Solid(ink));
            if st.muted || !st.audio { return cross(c); }
            for (i, r) in [2.6f32, 4.9, 7.2].into_iter().enumerate() {
                let mut b = PathBuilder::new();
                for j in 0..=8 {
                    let a = (-0.8 + 1.6 * j as f32 / 8.0f32) as f32;
                    let (px, py) = p(7.4 + r * a.cos(), 8.0 + r * a.sin());
                    if j == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
                }
                let on = st.volume > [0.0, 0.33, 0.66][i];
                c.stroke(b.finish(), Fill::Solid(if on { ink } else { dim }), 1.2 * s);
            }
        }
        Sys::Network if st.net == 2 => for i in 0..5 {
            let h = 3.0 + 2.6 * i as f32;
            let on = st.signal as f32 > i as f32 * 20.0;
            c.rect(q(1.0 + 3.0 * i as f32, 15.0 - h, 2.0, h), Fill::Solid(if on { ink } else { dim }));
        },
        Sys::Network => {
            c.frame(q(4.0, 2.0, 11.5, 8.5), s, Fill::Solid(ink), 1.2 * s);
            c.rect(q(5.8, 3.8, 7.9, 4.9), Fill::Solid(dim));
            c.rect(q(8.8, 10.5, 2.0, 2.0), Fill::Solid(ink));
            c.rect(q(6.5, 12.3, 6.5, 1.4), Fill::Solid(ink));
            c.path(rrect(q(0.8, 5.0, 2.6, 4.0), 0.4 * s), Fill::Solid(ink));
            c.rect(q(1.6, 9.0, 1.0, 5.2), Fill::Solid(ink));
            if st.net == 0 { cross(c); }
        }
        Sys::Flag => {
            c.line(p(3.2, 2.0), p(3.2, 14.6), ink, 1.3 * s);
            let mut b = PathBuilder::new();
            let (a0, a1, a2, a3) = (p(4.4, 2.6), p(7.0, 0.8), p(9.8, 4.6), p(13.6, 2.6));
            b.move_to(a0.0, a0.1);
            b.cubic_to(a1.0, a1.1, a2.0, a2.1, a3.0, a3.1);
            let (b0, b1, b2, b3) = (p(13.6, 9.2), p(9.8, 11.2), p(7.0, 7.4), p(4.4, 9.2));
            b.line_to(b0.0, b0.1);
            b.cubic_to(b1.0, b1.1, b2.0, b2.1, b3.0, b3.1);
            b.close();
            c.path(b.finish(), Fill::Solid(ink));
        }
        Sys::Battery => {
            c.frame(q(1.0, 4.5, 12.5, 7.5), s, Fill::Solid(ink), 1.2 * s);
            c.rect(q(13.7, 6.6, 1.4, 3.3), Fill::Solid(ink));
            let v = st.battery.unwrap_or(0) as f32 / 100.0;
            let k = if v < 0.12 { rgb(0xE8321E) } else { ink };
            c.rect(q(2.8, 6.3, 8.9 * v, 3.9), Fill::Solid(k));
            if st.charging { c.path(poly(&[p(8.5, 2.0), p(4.5, 9.0), p(7.4, 9.0), p(6.0, 14.6), p(10.6, 7.2), p(7.6, 7.2)]), Fill::Solid(rgb(0xFFD84A))); }
        }
    }
}

pub const FRAME: f32 = 8.0;

/// Glass sheet with rounded corners: thumbnails, and the frame around flyouts.
pub fn glass_popup(c: &mut Canvas, s: f32, color: [u8; 4]) {
    let l = px(s);
    let r = R::new(0.0, 0.0, c.w(), c.h());
    let rad = 7.0 * s;
    glass_tint(c, r, rad, color, 0.0);
    c.clip(rrect(r, rad));
    reflections(c, r.h, s, 0.10);
    c.rect(R::new(0.0, 0.0, r.w, 28.0 * s), Fill::V(0.0, 28.0 * s, &[(0.0, white(0.32)), (1.0, white(0.04))]));
    c.clip = None;
    c.frame(r, rad, Fill::Solid(black(0.70)), l);
    c.frame(r.inset(l), rad - l, Fill::Solid(white(0.62)), l);
}

/// White flyout body with the pale blue command strip at the bottom. Returns the content rect.
pub fn flyout(c: &mut Canvas, s: f32, color: [u8; 4], footer: f32) -> R {
    glass_popup(c, s, color);
    let l = px(s);
    let r = R::new(0.0, 0.0, c.w(), c.h()).inset((FRAME * s).round());
    c.rect(r, Fill::Solid(tone(white(1.0))));
    if footer > 0.0 {
        let f = R::new(r.x, r.bottom() - footer, r.w, footer);
        c.rect(f, Fill::Solid(tone(rgb(0xF1F5FB))));
        c.rect(R::new(f.x, f.y, f.w, l), Fill::Solid(tone(rgb(0xCCD9EA))));
    }
    c.frame(r.inset(-l), 0.0, Fill::Solid(black(0.45)), l);
    r
}

/// Light blue selection used in menus, jump lists and calendars.
pub fn selection(c: &mut Canvas, r: R, s: f32, strong: bool) {
    let l = px(s);
    let (a, b, e) = if strong { (0xDCEBFC, 0xC1DBFC, 0x7DA2CE) } else { (0xF5F9FE, 0xE3EEFB, 0xB8D6FB) };
    c.round(r, 2.5 * s, Fill::V(r.y, r.bottom(), &[(0.0, tone(rgb(a))), (1.0, tone(rgb(b)))]));
    c.frame(r, 2.5 * s, Fill::Solid(tone(rgb(e))), l);
    c.frame(r.inset(l), 1.5 * s, Fill::Solid(tone(white(0.6))), l);
}

pub fn thumb_cell(c: &mut Canvas, r: R, s: f32, hot: bool, active: bool) {
    if !hot && !active { return; }
    let l = px(s);
    let k = if hot { 1.0 } else { 0.55 };
    c.round(r, 3.0 * s, Fill::V(r.y, r.bottom(), &[(0.0, white(0.62 * k)), (0.3, rgba(0xD8EEFF, 0.42 * k)), (1.0, rgba(0xA8DBFF, 0.50 * k))]));
    c.frame(r, 3.0 * s, Fill::Solid(rgba(0x2C628B, 0.75 * k)), l);
    c.frame(r.inset(l), 2.0 * s, Fill::Solid(white(0.75 * k)), l);
}

pub fn close_button(c: &mut Canvas, r: R, s: f32, hot: bool) {
    let l = px(s);
    if hot {
        let (x, y, q) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w * 1.15);
        c.circle(x, y, q, Fill::Radial(x, y, q, &[(0.0, rgba(0xFF6A4A, 0.85)), (0.5, rgba(0xFF5A3A, 0.55)), (1.0, rgba(0xFF4A2A, 0.0))]));
        c.round(r, 2.0 * s, Fill::V(r.y, r.bottom(), &[(0.0, rgb(0xF0A898)), (0.5, rgb(0xD2553D)), (0.5, rgb(0xB92E12)), (1.0, rgb(0xE67A4A))]));
        c.frame(r, 2.0 * s, Fill::Solid(rgb(0x5B1408)), l);
    }
    let (x, y, d) = (r.x + r.w / 2.0, r.y + r.h / 2.0, 3.0 * s);
    for (w, k) in [(3.4 * s, black(0.65)), (1.8 * s, white(1.0))] {
        c.line((x - d, y - d), (x + d, y + d), k, w);
        c.line((x + d, y - d), (x - d, y + d), k, w);
    }
}

pub fn tooltip(c: &mut Canvas, s: f32) {
    let r = R::new(0.0, 0.0, c.w(), c.h());
    c.round(r, 2.5 * s, Fill::V(0.0, r.h, &[(0.0, tone(white(1.0))), (1.0, tone(rgb(0xE4E5F0)))]));
    c.frame(r, 2.5 * s, Fill::Solid(tone(rgb(0x767676))), px(s));
}

pub fn menu_bg(c: &mut Canvas, s: f32) {
    let l = px(s);
    let r = R::new(0.0, 0.0, c.w(), c.h());
    c.rect(r, Fill::Solid(tone(rgb(0xF1F1F1))));
    let x = (29.0 * s).round();
    c.rect(R::new(x, 3.0 * s, l, r.h - 6.0 * s), Fill::Solid(tone(rgb(0xE2E3E3))));
    c.rect(R::new(x + l, 3.0 * s, l, r.h - 6.0 * s), Fill::Solid(tone(white(1.0))));
    c.frame(r, 0.0, Fill::Solid(tone(rgb(0x979797))), l);
}

pub fn analog_clock(c: &mut Canvas, cx: f32, cy: f32, r: f32, h: f32, m: f32, sec: f32) {
    use std::f32::consts::TAU;
    c.circle(cx, cy, r, Fill::V(cy - r, cy + r, &[(0.0, rgb(0xF4F7FA)), (0.5, rgb(0xA9B6C2)), (1.0, rgb(0xDDE5EC))]));
    c.stroke(PathBuilder::from_circle(cx, cy, r), Fill::Solid(rgb(0x7E8B98)), r * 0.02);
    c.circle(cx, cy, r * 0.88, Fill::Radial(cx, cy - r * 0.2, r * 1.2, &[(0.0, white(1.0)), (1.0, rgb(0xD5E3F0))]));
    c.stroke(PathBuilder::from_circle(cx, cy, r * 0.88), Fill::Solid(rgb(0x9AA8B5)), r * 0.02);
    let at = |t: f32, d: f32| (cx + r * d * (t * TAU).sin(), cy - r * d * (t * TAU).cos());
    for i in 0..60 {
        let t = i as f32 / 60.0;
        if i % 5 == 0 { c.line(at(t, 0.70), at(t, 0.80), rgb(0x3A4B5C), r * 0.035); }
        else { c.line(at(t, 0.78), at(t, 0.80), rgb(0x8896A5), r * 0.015); }
    }
    c.line(at(h / 12.0 + 0.5, 0.10), at(h / 12.0, 0.46), rgb(0x22303E), r * 0.065);
    c.line(at(m / 60.0 + 0.5, 0.12), at(m / 60.0, 0.68), rgb(0x22303E), r * 0.045);
    c.line(at(sec / 60.0 + 0.5, 0.16), at(sec / 60.0, 0.74), rgb(0x3E8FD0), r * 0.018);
    c.circle(cx, cy, r * 0.05, Fill::Solid(rgb(0x22303E)));
}

/// Bar background for any screen edge; vertical bars are the horizontal art turned on its side.
pub fn bar_edge(w: i32, h: i32, s: f32, color: [u8; 4], edge: crate::config::Edge) -> Canvas {
    use crate::config::Edge::*;
    let vert = edge.vertical();
    let mut c = if vert { Canvas::new(h, w) } else { Canvas::new(w, h) };
    bar(&mut c, s, color, matches!(edge, Top | Left));
    if !vert { return c; }
    let mut o = Canvas::new(w, h);
    let (src, dst) = (c.pm.data(), o.pm.data_mut());
    for y in 0..h as usize { for x in 0..w as usize {
        let (a, b) = ((x * h as usize + y) * 4, (y * w as usize + x) * 4);
        dst[b..b + 4].copy_from_slice(&src[a..a + 4]);
    } }
    o
}

/// Dotted grip shown while the taskbar is unlocked.
pub fn grip(c: &mut Canvas, r: R, s: f32) {
    let d = px(1.0 * s);
    let across = r.w > r.h;
    let n = (if across { r.w } else { r.h } / (4.0 * s)) as i32;
    for i in 0..n { for j in 0..2 {
        let (a, b) = (i as f32 * 4.0 * s, j as f32 * 4.0 * s);
        let (x, y) = if across { (r.x + a, r.y + b) } else { (r.x + b, r.y + a) };
        c.rect(R::new((x + d).round(), (y + d).round(), d, d), Fill::Solid(black(0.5)));
        c.rect(R::new(x.round(), y.round(), d, d), Fill::Solid(white(0.8)));
    } }
}

/// The glass orb from Smoother (github.com/PrrlHKR/smoother, `crates/shell/src/ui.rs`), ported from Direct2D at
/// the request of its author. `lit` is laid over the plain ball as it fades in.
pub fn orb_smoother(c: &mut Canvas, x: f32, y: f32, q: f32, hot: f32, pressed: bool) {
    halo(c, x, y, q, hot);
    ball(c, x, y, q, false, 1.0);
    if hot > 0.0 {
        let n = (q * 3.2).ceil() as i32;
        let mut o = Canvas::new(n, n);
        ball(&mut o, n as f32 / 2.0, n as f32 / 2.0, q, true, 1.0);
        c.blit(&o.pm, x - n as f32 / 2.0, y - n as f32 / 2.0, hot);
    }
    if pressed { c.circle(x, y, q, Fill::Solid(rgba(0x03182C, 0.38))); }
}
fn ball(c: &mut Canvas, x: f32, y: f32, q: f32, lit: bool, k: f32) {
    use std::f32::consts::{PI, TAU};
    // The room around the ball, for its glow.
    let out = q / (0.5 - 0.16) / 2.0;
    if lit { c.circle(x, y, out, Fill::Radial(x, y, out, &[(0.0, rgb(0x6fd0ff)), (0.66, rgba(0x6fd0ff, 0.75)), (0.8, rgba(0x6fd0ff, 0.25)), (1.0, rgba(0x6fd0ff, 0.0))])); }
    else { c.circle(x, y, out, Fill::Radial(x, y + q * 0.03, q * 1.14, &[(0.0, black(0.26)), (0.87, black(0.22)), (0.94, black(0.08)), (1.0, black(0.0))])); }
    c.circle(x, y, q, Fill::Solid(rgb(if lit { 0x1c5f96 } else { 0x0b2038 })));
    c.circle(x, y, q * 0.955, Fill::Solid(rgb(if lit { 0xc8efff } else { 0x86a9c6 })));
    let s = if lit { [0xd8fbff, 0x62ccf5, 0x1f7fc4, 0x0e4a86] } else { [0x8fe0fb, 0x2f8fc9, 0x12508c, 0x07264d] };
    c.circle(x, y, q * 0.91, Fill::Radial(x, y + q * 0.95, q * 1.75, &[(0.0, rgb(s[0])), (0.32, rgb(s[1])), (0.7, rgb(s[2])), (1.0, rgb(s[3]))]));
    // The flag: `u` along it, `v` down. It waves, and leans a little.
    let (w, h) = (q * 1.12, q);
    let at = |u: f32, v: f32| { let wave = (u * TAU).sin() * q * 0.085; (x + (u - 0.5) * w - (v - 0.5) * q * 0.16, y + (v - 0.5) * h * (1.0 - 0.1 * (0.5 - u)) - wave) };
    let pane = |u: (f32, f32), v: (f32, f32), grow: f32| -> Vec<(f32, f32)> {
        const N: usize = 14;
        let (a, b) = (u.0 - grow, u.1 + grow);
        let along = |i: usize| a + (b - a) * i as f32 / N as f32;
        (0..=N).map(|i| at(along(i), v.0 - grow)).chain((0..=N).rev().map(|i| at(along(i), v.1 + grow))).collect()
    };
    let shape = |c: &mut Canvas, p: &[(f32, f32)], a: Rgba, b: Rgba| {
        let (t, l) = p.iter().fold((f32::MAX, f32::MIN), |m, q| (m.0.min(q.1), m.1.max(q.1)));
        c.path(poly(p), Fill::V(t, l, &[(0.0, a), (1.0, b)]));
    };
    let panes = [((0.0, 0.47), (0.0, 0.46), 0xff9a5c, 0xe03c1a), ((0.53, 1.0), (0.0, 0.46), 0xc6ec6a, 0x5aa81e), ((0.0, 0.47), (0.54, 1.0), 0x8fd4ff, 0x1f74cf), ((0.53, 1.0), (0.54, 1.0), 0xffe98a, 0xf7ab12)];
    for (u, v, ..) in panes { shape(c, &pane(u, v, 0.03), black(0.28 * k), black(0.4 * k)); }
    for (u, v, a, b) in panes { shape(c, &pane(u, v, 0.0), rgb(a), rgb(b)); }
    // What the glass reflects from above, down to a soft bow.
    const N: usize = 40;
    let (g, side) = (q * 0.86, 0.12f32);
    let arc = (0..=N).map(|i| PI + side - (PI + 2.0 * side) * i as f32 / N as f32).map(|t| (x + g * t.cos(), y - g * t.sin()));
    let (left, right, low) = (x - g * side.cos(), x + g * side.cos(), y + g * side.sin());
    let bow = (0..=N).map(|i| i as f32 / N as f32).map(|t| (right + (left - right) * t, low - (t * PI).sin() * q * 0.2));
    shape(c, &arc.chain(bow).collect::<Vec<_>>(), white(if lit { 0.72 } else { 0.6 }), white(0.06));
}

/// Draws white symbols with a soft dark edge around them, so they stand out on any glass.
pub fn outlined(c: &mut Canvas, r: R, s: f32, draw: impl Fn(&mut Canvas)) {
    if look() == 1 { return draw(c); }
    let mut m = Canvas::new(c.pm.width() as i32, c.pm.height() as i32);
    draw(&mut m);
    let (w, h) = (c.pm.width() as i32, c.pm.height() as i32);
    let q = (s * 1.4).round().max(1.0) as i32;
    let (x0, y0, x1, y1) = ((r.x as i32 - q).max(0), (r.y as i32 - q).max(0), (r.right() as i32 + q).min(w), (r.bottom() as i32 + q).min(h));
    let src = m.pm.data();
    let dst = c.pm.data_mut();
    for y in y0..y1 { for x in x0..x1 {
        let mut a = 0f32;
        for j in -q..=q { for i in -q..=q {
            let (u, v) = (x + i, y + j);
            if u < 0 || v < 0 || u >= w || v >= h { continue; }
            let d = ((i * i + j * j) as f32).sqrt() / (q as f32 + 0.6);
            if d < 1.0 { a = a.max(src[((v * w + u) * 4 + 3) as usize] as f32 / 255.0 * (1.0 - d * d)); }
        } }
        let o = ((y * w + x) * 4) as usize;
        let k = 1.0 - a * 0.62;
        for n in 0..3 { dst[o + n] = (dst[o + n] as f32 * k) as u8; }
        dst[o + 3] = (255.0 - (255.0 - dst[o + 3] as f32) * k).round() as u8;
    } }
    c.blit(&m.pm, 0.0, 0.0, 1.0);
}

/// The program's icon: a rusty gear around a drop of Aero glass with the four colors in it.
pub fn gear(c: &mut Canvas, cx: f32, cy: f32, rad: f32) {
    use std::f32::consts::TAU;
    let n = if rad < 13.0 { 8 } else { 12 };
    let ring = |k: f32| {
        let mut p = vec![];
        for i in 0..n { for (a, r) in [(-0.30, 0.80), (-0.17, 1.0), (0.17, 1.0), (0.30, 0.80)] {
            let t = (i as f32 + a) / n as f32 * TAU;
            p.push((cx + rad * r * k * t.sin(), cy - rad * r * k * t.cos()));
        } }
        poly(&p)
    };
    c.path(ring(1.0), Fill::Solid(rgb(0x5A1E08)));
    c.path(ring(0.945), Fill::V(cy - rad, cy + rad, &[(0.0, rgb(0xFFB27A)), (0.35, rgb(0xE8692A)), (0.65, rgb(0xC2430F)), (1.0, rgb(0x8E2C0A))]));
    c.circle(cx, cy, rad * 0.63, Fill::Solid(rgb(0x4A1806)));
    let r = rad * 0.57;
    c.circle(cx, cy, r, Fill::V(cy - r, cy + r, &[(0.0, rgb(0x2D5878)), (0.5, rgb(0x0C3454)), (1.0, rgb(0x12A0DC))]));
    let (q, g) = (r * 0.52, r * 0.07);
    for (x, y, v) in [(-1.0, -1.0, 0xFF6A2A), (1.0, -1.0, 0x8CD42A), (-1.0, 1.0, 0x38ACFF), (1.0, 1.0, 0xFFD21E)] {
        let (a, b) = (if x < 0.0 { cx - q - g } else { cx + g }, if y < 0.0 { cy - q - g } else { cy + g });
        c.round(R::new(a, b, q, q), q * 0.12, Fill::Solid(rgb(v)));
    }
    if rad > 10.0 {
        c.clip(PathBuilder::from_circle(cx, cy, r));
        c.circle(cx, cy - r * 0.95, r * 1.05, Fill::V(cy - r, cy + r * 0.1, &[(0.0, white(0.62)), (1.0, white(0.12))]));
        c.clip = None;
    }
}
