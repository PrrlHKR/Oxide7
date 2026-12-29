//! `--demo DIR`: draws the pictures and animation frames of the README with the program's own drawing code, over a
//! made-up desktop. Nothing of the real desktop is captured.
use crate::{accent, config::*, flip, gfx::*, jump::Entry, startdata::{self, *}, startmenu::*, theme::*};
use std::sync::{atomic::Ordering::Relaxed, Arc};

const S: f32 = 1.25;
const W: i32 = 1280;
const H: i32 = 720;

/// The PNG given with `--wallpaper`, else a calm blue sky with bands of light.
fn wallpaper(w: i32, h: i32) -> Canvas {
    let file = std::env::args().skip_while(|a| a != "--wallpaper").nth(1);
    if let Some(p) = file.and_then(|f| tiny_skia::Pixmap::load_png(f).ok()) { let mut c = Canvas::new(w, h); c.blit(&p, 0.0, 0.0, 1.0); return c; }
    let (fw, fh) = (w as f32, h as f32);
    let mut c = Canvas::new(w, h);
    c.rect(R::new(0.0, 0.0, fw, fh), Fill::V(0.0, fh, &[(0.0, rgb(0x0B3F7A)), (0.55, rgb(0x1D7FC4)), (1.0, rgb(0x0C4C86))]));
    c.circle(fw * 0.62, fh * 0.52, fw * 0.55, Fill::Radial(fw * 0.62, fh * 0.52, fw * 0.55, &[(0.0, rgba(0x9BE8FF, 0.80)), (0.35, rgba(0x3FB4EE, 0.45)), (1.0, rgba(0x1D7FC4, 0.0))]));
    for (i, (y, tall, col)) in [(0.70, 0.20, 0x7FE0B8), (0.80, 0.16, 0xBFF4FF), (0.60, 0.13, 0x6FC8FF), (0.90, 0.20, 0x2FA36B)].into_iter().enumerate() {
        let wave = |x: f32, o: f32| fh * (y + o + 0.09 * (x * 3.4 + i as f32 * 1.7).sin() - 0.20 * x);
        for k in 0..6 {
            let g = tall * (1.0 - k as f32 / 6.0) / 2.0;
            let mut p = vec![];
            for n in 0..=48 { let x = n as f32 / 48.0; p.push((x * fw, wave(x, -g))); }
            for n in (0..=48).rev() { let x = n as f32 / 48.0; p.push((x * fw, wave(x, g))); }
            c.path(poly(&p), Fill::Solid(rgba(col, 0.045)));
        }
    }
    c
}
/// What the glass shows of the picture behind it.
fn blurred(c: &Canvas, r: i32) -> Canvas {
    let (w, h) = (c.pm.width() as usize, c.pm.height() as usize);
    let mut o = Canvas::new(w as i32, h as i32);
    for ch in 0..3 {
        let mut a: Vec<f32> = c.pm.data().iter().skip(ch).step_by(4).map(|v| *v as f32).collect();
        for _ in 0..3 { blur_edge(&mut a, w, h, r as usize); }
        for (i, v) in a.iter().enumerate() { o.pm.data_mut()[i * 4 + ch] = *v as u8; o.pm.data_mut()[i * 4 + 3] = 255; }
    }
    o
}
fn blur_edge(a: &mut [f32], w: usize, h: usize, r: usize) {
    let mut line = |from: usize, step: usize, n: usize| {
        let v: Vec<f32> = (0..n).map(|i| a[from + i * step]).collect();
        let at = |i: isize| v[i.clamp(0, n as isize - 1) as usize];
        let mut s: f32 = (-(r as isize)..=r as isize).map(at).sum();
        for i in 0..n { a[from + i * step] = s / (2 * r + 1) as f32; s += at((i + r + 1) as isize) - at(i as isize - r as isize); }
    };
    for y in 0..h { line(y * w, 1, w); }
    for x in 0..w { line(x, w, h); }
}
/// Puts a layer on the scene with the blur shining through its glass.
fn lay(c: &mut Canvas, back: &Canvas, l: &Canvas, x: i32, y: i32, a: f32) {
    let (w, h) = (c.pm.width() as i32, c.pm.height() as i32);
    let (lw, lh) = (l.pm.width() as i32, l.pm.height() as i32);
    let (s, b, d) = (l.pm.data(), back.pm.data(), c.pm.data_mut());
    for j in 0..lh { for i in 0..lw {
        let (u, v) = (x + i, y + j);
        if u < 0 || v < 0 || u >= w || v >= h { continue; }
        let (p, q) = (((j * lw + i) * 4) as usize, ((v * w + u) * 4) as usize);
        let k = s[p + 3] as f32 / 255.0;
        if k == 0.0 { continue; }
        // Rounded corners and shadows are thinner than any glass, so they get no blur.
        let g = if k > 0.25 { 1.0 } else { 0.0 };
        for n in 0..3 { let under = d[q + n] as f32 * (1.0 - g) + b[q + n] as f32 * g; d[q + n] = (d[q + n] as f32 * (1.0 - a) + (s[p + n] as f32 + under * (1.0 - k)) * a) as u8; }
    } }
}
fn cursor(c: &mut Canvas, x: f32, y: f32) {
    let p: Vec<(f32, f32)> = [(0.0, 0.0), (0.0, 17.0), (4.0, 13.4), (6.8, 19.6), (9.4, 18.4), (6.7, 12.4), (12.0, 12.0)].iter().map(|q| (x + q.0 * S, y + q.1 * S)).collect();
    c.path(poly(&p), Fill::Solid(white(1.0)));
    c.stroke(poly(&p), Fill::Solid(black(0.9)), 1.2);
}

fn sys(p: &str) -> String { format!("{}\\{p}", std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())) }
/// (name, icon, how many windows)
fn apps() -> Vec<(&'static str, String, u32)> {
    vec![("File Explorer", sys("explorer.exe"), 3), ("Notepad", sys("System32\\notepad.exe"), 1), ("Paint", sys("System32\\mspaint.exe"), 1), ("Calculator", sys("System32\\calc.exe"), 0), ("Command Prompt", sys("System32\\cmd.exe"), 2), ("Task Manager", sys("System32\\taskmgr.exe"), 0)]
}
struct Scene { fonts: Fonts, glass: [u8; 4], wall: Canvas, back: Canvas }
impl Scene {
    fn new(look: Look) -> Scene {
        let cfg = Self::cfg(look);
        LOOK.store(accent::look(&cfg), Relaxed);
        let wall = wallpaper(W, H);
        let back = blurred(&wall, 9);
        Scene { fonts: Fonts::new(), glass: accent::glass(&cfg), wall, back }
    }
    fn cfg(look: Look) -> Config { Config { look, tint: Tint::Custom, ..Default::default() } }
    fn copy(&self) -> Canvas { let mut c = Canvas::new(W, H); c.blit(&self.wall.pm, 0.0, 0.0, 1.0); c }
    /// The taskbar with the mouse at `mx` (none when away), and how strongly each part glows.
    fn bar(&mut self, orb_hot: f32, hot: &[f32], mx: f32, active: usize) -> Canvas {
        let h = (40.0 * S) as i32;
        let mut c = bar_edge(W, h, S, self.glass, Edge::Bottom);
        let (fw, fh) = (W as f32, h as f32);
        let mut x = 60.0 * S;
        for (n, (_, icon, wins)) in apps().iter().enumerate() {
            let px = (32.0 * S).round();
            startdata::icon_now(icon, px as i32);
            let ic = startdata::icon(icon, px as i32);
            let w = (59.0 * S).round();
            let r = R::new(x.round(), 0.0, w, fh);
            let st = BtnState { running: *wins > 0, active: n == active, hot: hot[n], mouse_x: mx - r.x, layers: wins.saturating_sub(1).min(2), color: ic.as_ref().map_or(white(1.0), |i| i.color), ..Default::default() };
            let face = button(&mut c, r, S, &st);
            if let Some(i) = ic { c.icon(&i, (r.x + (face - px) / 2.0).round(), ((fh - px) / 2.0).round(), px, 1.0); }
            x += 62.0 * S;
        }
        orb(&mut c, 27.0 * S, fh / 2.0, 18.8 * S, orb_hot, false);
        let d = 15.0 * S;
        show_desktop(&mut c, R::new(fw - d, 0.0, d, fh), S, 0.0, false);
        let cx = fw - d - 74.0 * S;
        for (i, t) in ["10:09 AM", "10/22/2009"].iter().enumerate() { glass_text(&mut c, &mut self.fonts, t, R::new(cx, (5.0 + 15.0 * i as f32) * S, 72.0 * S, 15.0 * S), 12.0 * S, S, 0.0, Align::Center); }
        let st = SysState { volume: 0.7, muted: false, audio: true, net: 1, signal: 4, battery: None, charging: false };
        for (i, k) in [Sys::Flag, Sys::Network, Sys::Volume].into_iter().enumerate() {
            let r = R::new(cx - (76.0 - 24.0 * i as f32) * S, 12.0 * S, 16.0 * S, 16.0 * S);
            outlined(&mut c, r, S, |c| sys_icon(c, k, r.x.round(), r.y.round(), S, &st, ink(1.0)));
        }
        let r = R::new(cx - 98.0 * S, 12.0 * S, 16.0 * S, 16.0 * S);
        outlined(&mut c, r, S, |c| chevron(c, r.x + r.w / 2.0, r.y + r.h / 2.0, S, false));
        c
    }
    fn menu(&mut self, look: Look, jump: bool) -> (Canvas, i32) {
        let cfg = Self::cfg(look);
        let node = |n: &str, p: String| Node { name: n.into(), path: p, ..Default::default() };
        let mut list: Vec<Node> = apps().into_iter().map(|a| node(a.0, a.1)).collect();
        list.push(node("Character Map", sys("System32\\charmap.exe")));
        list.push(node("Registry Editor", sys("regedit.exe")));
        let rec = |v: &[&str]| -> Vec<Entry> { std::iter::once(Entry::Header("Recent".into())).chain(v.iter().map(|t| Entry::Link { title: t.to_string(), path: String::new(), args: String::new(), icon: sys("System32\\imageres.dll"), icon_index: if t.ends_with(".png") { 67 } else if t.contains('.') { 97 } else { 3 } })).collect() };
        let files = rec(&["Documents", "Pictures", "Projects", "Music", "Downloads"]);
        { let mut j = startdata::JUMPS.lock().unwrap(); j.clear(); j.insert(list[0].path.clone(), files.clone()); j.insert(list[1].path.clone(), rec(&["notes.txt"])); j.insert(list[2].path.clone(), rec(&["orb.png"])); }
        let sk = load_skin(&cfg, (96.0 * S) as i32, &mut self.fonts).expect("Windows Aero skin");
        let px = sk.user_size;
        let mut m = StartMenu::new(sk, Arc::new(Data { frequent: list.clone(), ..Default::default() }), vec![], H - 60);
        m.user = "User".into();
        let mut p = Canvas::new(px.max(1), px.max(1));
        let q = px as f32 / 2.0;
        p.rect(R::new(0.0, 0.0, q * 2.0, q * 2.0), Fill::V(0.0, q * 2.0, &[(0.0, rgb(0xEAF4FB)), (1.0, rgb(0x9CC4DE))]));
        gear(&mut p, q, q, q * 0.86);
        m.picture = Some(Icon::from_pixmap(p.pm));
        if jump { m.jump = files; m.mode = Mode::Jump(list[0].path.clone()); }
        m.layout(&mut self.fonts);
        if jump { m.hover = Some(0); }
        for i in &m.items { let px = m.skin.items[&i.it].icon; if px > 0 && !i.icon.is_empty() { startdata::icon_now(&i.icon, px); } }
        (m.paint(&mut self.fonts), m.top)
    }
}

/// A window for the Flip 3D scene.
fn window(f: &mut Fonts, glass: [u8; 4], back: &Canvas, title: &str, w: i32, h: i32, kind: usize) -> Canvas {
    let mut c = Canvas::new(w, h);
    c.blit(&back.pm, 0.0, 0.0, 1.0);
    let mut g = Canvas::new(w, h);
    glass_popup(&mut g, 1.0, glass);
    c.blit(&g.pm, 0.0, 0.0, 1.0);
    let (fw, fh) = (w as f32, h as f32);
    glass_text(&mut c, f, title, R::new(14.0, 2.0, 300.0, 28.0), 15.0, 1.0, 0.0, Align::Left);
    close_button(&mut c, R::new(fw - 50.0, 4.0, 42.0, 20.0), 1.0, true);
    let r = R::new(8.0, 32.0, fw - 16.0, fh - 40.0);
    c.rect(r, Fill::Solid(white(1.0)));
    match kind {
        0 => {
            c.rect(R::new(r.x, r.y, 170.0, r.h), Fill::Solid(rgb(0xF1F5FB)));
            for i in 0..8 { c.round(R::new(r.x + 18.0, r.y + 20.0 + 30.0 * i as f32, 110.0 - 9.0 * (i % 3) as f32, 9.0), 3.0, Fill::Solid(rgb(0xB9C9DC))); }
            for i in 0..15 { let (x, y) = (r.x + 200.0 + 105.0 * (i % 5) as f32, r.y + 24.0 + 110.0 * (i / 5) as f32); c.round(R::new(x, y + 6.0, 66.0, 48.0), 4.0, Fill::V(y, y + 54.0, &[(0.0, rgb(0xFFE9A6)), (1.0, rgb(0xF0BE4C))])); c.round(R::new(x, y, 28.0, 12.0), 3.0, Fill::Solid(rgb(0xF0BE4C))); c.round(R::new(x + 8.0, y + 64.0, 50.0, 7.0), 3.0, Fill::Solid(rgb(0xC4CBD3))); }
        }
        1 => for i in 0..18 { let k = [0.92, 0.80, 0.88, 0.45, 0.0, 0.90, 0.76][i % 7]; c.round(R::new(r.x + 18.0, r.y + 20.0 + 21.0 * i as f32, (r.w - 40.0) * k, 8.0), 3.0, Fill::Solid(rgb(0x8B97A5))); },
        2 => {
            let q = r.inset(26.0);
            c.rect(R::new(r.x, r.y, r.w, r.h), Fill::Solid(rgb(0xC9D6E6)));
            c.rect(q, Fill::V(q.y, q.bottom(), &[(0.0, rgb(0xFFB27A)), (0.55, rgb(0xFFE3B0)), (0.56, rgb(0x2B7A6B)), (1.0, rgb(0x123F45))]));
            c.circle(q.x + q.w * 0.66, q.y + q.h * 0.42, q.h * 0.12, Fill::Solid(rgb(0xFFF6DC)));
        }
        _ => { c.rect(r, Fill::Solid(rgb(0x0C0C0C))); for i in 0..14 { let k = [0.35, 0.62, 0.55, 0.20, 0.70][i % 5]; c.round(R::new(r.x + 14.0, r.y + 14.0 + 21.0 * i as f32, r.w * k, 7.0), 3.0, Fill::Solid(if i % 5 == 0 { rgb(0x7BD88F) } else { rgb(0xB8BEC6) })); } }
    }
    c.frame(r.inset(-1.0), 0.0, Fill::Solid(black(0.45)), 1.0);
    c
}
/// One sheet in perspective.
fn sheet(c: &mut Canvas, img: &Canvas, m: &flip::M, a: f32) {
    let (w, h) = (img.pm.width() as f32, img.pm.height() as f32);
    let (x0, x1, y0, y1) = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].iter().map(|p| flip::project(m, p.0, p.1)).fold((f32::MAX, f32::MIN, f32::MAX, f32::MIN), |b, p| (b.0.min(p.0), b.1.max(p.0), b.2.min(p.1), b.3.max(p.1)));
    let (cw, ch) = (c.pm.width() as i32, c.pm.height() as i32);
    let (s, d) = (img.pm.data(), c.pm.data_mut());
    // Two equations in x and y for every point of the screen.
    let back = |u: f32, v: f32| {
        let (a, b, e) = (m[0][0] - u * m[0][3], m[1][0] - u * m[1][3], u * m[3][3] - m[3][0]);
        let (p, q, g) = (m[0][1] - v * m[0][3], m[1][1] - v * m[1][3], v * m[3][3] - m[3][1]);
        let k = a * q - b * p;
        ((e * q - b * g) / k, (a * g - e * p) / k)
    };
    for y in (y0 as i32).max(0)..(y1 as i32 + 2).min(ch) { for x in (x0 as i32).max(0)..(x1 as i32 + 2).min(cw) {
        let (mut t, mut n) = ([0f32; 3], 0f32);
        for k in 0..9 {
            let (u, v) = back(x as f32 + (k % 3) as f32 / 3.0 + 0.17, y as f32 + (k / 3) as f32 / 3.0 + 0.17);
            if u < 0.0 || v < 0.0 || u >= w || v >= h { continue; }
            let i = ((v as usize) * w as usize + u as usize) * 4;
            for j in 0..3 { t[j] += s[i + j] as f32; }
            n += 1.0;
        }
        if n == 0.0 { continue; }
        let (o, k) = (((y * cw + x) * 4) as usize, n / 9.0 * a);
        for j in 0..3 { d[o + j] = (d[o + j] as f32 * (1.0 - k) + t[j] / n * k) as u8; }
    } }
}

pub fn run(dir: &str) {
    let _ = std::fs::create_dir_all(dir);
    let save = |c: &Canvas, n: &str| { let _ = c.pm.save_png(format!("{dir}/{n}.png")); };
    let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    let bar_y = H - (40.0 * S) as i32;
    for (n, l) in [("2009", Look::Y2009), ("light", Look::Light), ("dark", Look::Dark)] {
        let mut s = Scene::new(l);
        let mut c = s.copy();
        let (m, _) = s.menu(l, false);
        let b = s.bar(1.0, &[0.0; 6], -99.0, 1);
        lay(&mut c, &s.back, &m, 0, bar_y - m.pm.height() as i32, 1.0);
        lay(&mut c, &s.back, &b, 0, bar_y, 1.0);
        save(&c, &format!("mode-{n}"));
    }
    // The mouse runs along the buttons, reaches the orb, and the menu opens.
    let mut s = Scene::new(Look::Y2009);
    let (menu, jump) = (s.menu(Look::Y2009, false).0, s.menu(Look::Y2009, true).0);
    let key = [(0.0, 760.0, 470.0), (0.6, 545.0, 700.0), (1.5, 300.0, 698.0), (2.4, 100.0, 700.0), (2.9, 36.0, 698.0), (4.2, 36.0, 698.0), (4.9, 120.0, 70.0), (7.2, 124.0, 72.0), (7.8, 760.0, 470.0)];
    let (mut heat, mut orb_heat) = ([0f32; 6], 0f32);
    for i in 0..156 {
        let t = i as f32 / 20.0;
        let k = key.windows(2).find(|k| t < k[1].0).unwrap_or(&key[key.len() - 2..]);
        let e = ease((t - k[0].0) / (k[1].0 - k[0].0));
        let (x, y) = (k[0].1 + (k[1].1 - k[0].1) * e, k[0].2 + (k[1].2 - k[0].2) * e);
        for (n, h) in heat.iter_mut().enumerate() { let a = 60.0 * S + 62.0 * S * n as f32; let on = y > bar_y as f32 && x >= a && x < a + 59.0 * S; *h += ((on as u8) as f32 - *h) * 0.32; }
        let open = ease((t - 3.4) / 0.2) * (1.0 - ease((t - 7.1) / 0.2));
        let on = (y > bar_y as f32 && x < 54.0 * S) || open > 0.0;
        orb_heat += ((on as u8) as f32 - orb_heat) * 0.28;
        let mut c = s.copy();
        if open > 0.0 { lay(&mut c, &s.back, if t > 5.4 { &jump } else { &menu }, 0, bar_y - menu.pm.height() as i32, open); }
        let b = s.bar(orb_heat, &heat, x, 1);
        lay(&mut c, &s.back, &b, 0, bar_y, 1.0);
        cursor(&mut c, x, y);
        save(&c, &format!("bar-{i:03}"));
    }
    // Flip 3D, with the same placement as the real one.
    let g = s.glass;
    let mut icons = s.copy();
    let b = s.bar(0.0, &[0.0; 6], -99.0, 9);
    lay(&mut icons, &s.back, &b, 0, bar_y, 1.0);
    let desk = s.copy();
    let scr = (W as f32, H as f32);
    let set: Vec<(Canvas, (f32, f32))> = [("Documents", 760, 470, 0, 470.0, 300.0), ("notes.txt - Notepad", 640, 440, 1, 760.0, 380.0), ("sunset.png - Paint", 720, 470, 2, 560.0, 330.0), ("Command Prompt", 680, 400, 3, 820.0, 300.0)].into_iter()
        .map(|(t, w, h, k, x, y)| (window(&mut s.fonts, g, &s.back, t, w, h, k), (x, y))).chain(std::iter::once((desk, (scr.0 / 2.0, scr.1 / 2.0)))).collect();
    let n = set.len();
    let gap = (0.62 / (n as f32 - 1.0)).min(0.15);
    for i in 0..150 {
        let t = i as f32 / 25.0;
        let e = ease((t - 0.5) / 0.35) * (1.0 - ease((t - 5.4) / 0.35));
        let pos: f32 = (0..5).map(|j| ease((t - 1.3 - 0.75 * j as f32) / 0.45)).sum();
        let mut c = Canvas::new(W, H);
        c.blit(&icons.pm, 0.0, 0.0, 1.0);
        c.rect(R::new(0.0, 0.0, scr.0, bar_y as f32), Fill::Solid(black(0.28 * e)));
        let mut order: Vec<(usize, f32, f32)> = (0..n).map(|k| { let (d, a) = flip::slot(k, n, pos); (k, d, a) }).collect();
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (k, d, a) in order { let (im, at) = &set[k]; let size = (im.pm.width() as f32, im.pm.height() as f32); sheet(&mut c, im, &flip::place(size, *at, scr, e, d * gap), if k == n - 1 { a * e } else { a }); }
        save(&c, &format!("flip-{i:03}"));
    }
    // The orb, large.
    let mut c = Canvas::new(900, 260);
    c.blit(&s.back.pm, 0.0, -460.0, 1.0);
    for (i, (h, p)) in [(0.0, false), (1.0, false), (1.0, true)].into_iter().enumerate() { orb(&mut c, 150.0 + 300.0 * i as f32, 130.0, 84.0, h, p); }
    save(&c, "orb");
}
