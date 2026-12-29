//! `--preview DIR`: draws every skin and the taskbar art to PNG files without touching the desktop.
use crate::{config::*, gfx::*, skin, startdata, startmenu::*};
use std::rc::Rc;
use std::sync::Arc;
pub fn run(dir: &str) {
    let _ = std::fs::create_dir_all(dir);
    let mut f = Fonts::new();
    let data = Arc::new(startdata::load());
    println!("programs {} frequent {} settings {}", data.programs.children.len(), data.frequent.len(), data.settings.len());
    let save = |c: &Canvas, n: &str| { let mut b = Canvas::new(c.pm.width() as i32 + 40, c.pm.height() as i32 + 40); let (w, h) = (b.w(), b.h()); b.rect(R::new(0.0, 0.0, w, h), Fill::V(0.0, h, &[(0.0, rgb(0x2E6FA8)), (1.0, rgb(0x9CC46A))])); b.blit(&c.pm, 20.0, 20.0, 1.0); b.pm.save_png(format!("{dir}/{n}.png")).unwrap(); };
    let mut o = Canvas::new(1340, 760);
    let bg = crate::theme::bar_edge(1340, 760, 4.0, [0x00, 0x78, 0xD7, 0x6B], Edge::Bottom);
    o.blit(&bg.pm, 0.0, 0.0, 1.0);
    for (i, (h, p)) in [(0.0, false), (0.5, false), (1.0, false), (1.0, true)].into_iter().enumerate() {
        let x = 170.0 + 330.0 * i as f32;
        crate::theme::orb_smoother(&mut o, x, 165.0, 100.0, h, p);
        crate::theme::orb(&mut o, x, 495.0, 100.0, h, p);
        crate::theme::orb(&mut o, x - 60.0, 700.0, 28.2, h, p);
        crate::theme::orb(&mut o, x + 60.0, 700.0, 18.8, h, p);
    }
    save(&o, "orb");
    if dir.ends_with("orb") { return; }
    let pic = startdata::user_picture(96);
    println!("picture {}", pic.is_some());
    for st in [StartStyle::Win7, StartStyle::Classic2, StartStyle::Classic1] {
        for (n, _) in skin::list(st == StartStyle::Win7) {
            let cfg = Config { start: st, skin7: n.clone(), skin: n.clone(), ..Default::default() };
            let Some(s) = load_skin(&cfg, 144, &mut f) else { println!("FAILED {n}"); continue };
            let mut m = StartMenu::new(Rc::clone(&s), data.clone(), vec![], 1300);
            m.user = "User".into();
            m.picture = pic.clone();
            let modes: &[Mode] = if n == "Windows Aero" && st == StartStyle::Win7 { &[Mode::Normal, Mode::Programs, Mode::Search, Mode::Jump("x".into())] } else { &[Mode::Normal] };
            for md in modes {
                m.mode = md.clone();
                m.query = if *md == Mode::Search { "note".into() } else { String::new() };
                m.jump = if matches!(md, Mode::Jump(_)) { crate::jump::build(Some("Microsoft.Windows.Explorer"), "") } else { vec![] };
                m.layout(&mut f);
                m.hover = Some(1);
                for i in &m.items { if i.r[1] < m.h { let px = s.items[&i.it].icon; if px > 0 && !i.icon.is_empty() { startdata::icon_now(&i.icon, px); } } }
                let c = m.paint(&mut f);
                save(&c, &format!("{st:?}_{}_{}", n.replace(' ', "_"), format!("{md:?}").chars().take(4).collect::<String>()));
            }
        }
    }
}

/// `--icon FILE`: writes the program's icon in every size Windows asks for.
pub fn icon(file: &str) {
    let art: Vec<(u32, Vec<u8>)> = [16u32, 20, 24, 32, 40, 48, 64, 128, 256].into_iter().map(|n| {
        let mut c = Canvas::new(n as i32, n as i32);
        let h = n as f32 / 2.0;
        crate::theme::gear(&mut c, h, h, h * 0.98);
        (n, c.pm.encode_png().unwrap())
    }).collect();
    let mut o = vec![0, 0, 1, 0, art.len() as u8, 0];
    let mut at = 6 + 16 * art.len() as u32;
    for (n, p) in &art { o.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]); o.extend((p.len() as u32).to_le_bytes()); o.extend(at.to_le_bytes()); at += p.len() as u32; }
    for (_, p) in &art { o.extend(p); }
    if let Some((_, p)) = art.last() { let _ = std::fs::write(std::path::Path::new(file).with_extension("png"), p); }
    let _ = std::fs::write(file, o);
}
