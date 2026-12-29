//! Where the glass gets its color: Windows' Personalization settings, the wallpaper the way Mica does it, or a fixed one.
use crate::config::{Config, Look, Tint};
use crate::util::*;
use std::sync::Mutex;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::UI::WindowsAndMessaging::*;

static WALL: Mutex<Option<(String, u64, [f32; 3])>> = Mutex::new(None);

fn dword(key: &str, val: &str) -> Option<u32> { reg_bytes(HKEY_CURRENT_USER, key, val).and_then(|b| b.get(..4).map(|x| u32::from_le_bytes(x.try_into().unwrap()))) }
/// The accent color chosen in Settings > Personalization > Colors.
pub fn accent() -> [u8; 3] {
    const K: &str = r"Software\Microsoft\Windows\DWM";
    if let Some(v) = dword(K, "AccentColor") { let b = v.to_le_bytes(); return [b[0], b[1], b[2]]; }
    dword(K, "ColorizationColor").map_or([0x74, 0xB8, 0xFC], |v| { let b = v.to_be_bytes(); [b[1], b[2], b[3]] })
}
/// Average wallpaper color, cached until the picture changes.
fn wallpaper() -> Option<[f32; 3]> {
    let mut b = [0u16; 520];
    unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, 520, Some(b.as_mut_ptr() as *mut _), Default::default()).ok()?; }
    let p = from_w(&b);
    let t = std::fs::metadata(&p).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let mut g = WALL.lock().unwrap();
    if let Some((q, u, c)) = &*g { if *q == p && *u == t { return Some(*c); } }
    let i = icon_for(&p, 96)?;
    let mut s = [0f32; 4];
    for q in i.pm.data().chunks_exact(4) { for j in 0..4 { s[j] += q[j] as f32; } }
    if s[3] <= 0.0 { return None; }
    let c = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
    *g = Some((p, t, c));
    Some(c)
}
/// Mica's recipe: the blurred wallpaper under a sheet of the theme's base color.
pub fn mica(wall: [f32; 3], light: bool) -> [u8; 3] {
    let (base, k) = if light { (0xF3 as f32 / 255.0, 0.5) } else { (0x20 as f32 / 255.0, 0.8) };
    let l = 0.3 * wall[0] + 0.59 * wall[1] + 0.11 * wall[2];
    // The blur layer is saturated before the tint goes on top.
    wall.map(|v| { let v = (l + (v - l) * 2.0).clamp(0.0, 1.0); ((v + (base - v) * k) * 255.0).round() as u8 })
}
fn windows_is_light() -> bool { dword(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "SystemUsesLightTheme").unwrap_or(0) != 0 }
/// Which look to draw: 0 for 2009, 1 light, 2 dark.
pub fn look(c: &Config) -> u8 { match c.look { Look::Y2009 => 0, Look::Light => 1, Look::Dark => 2, Look::Windows => if windows_is_light() { 1 } else { 2 } } }
pub fn glass(c: &Config) -> [u8; 4] {
    let look = look(c);
    let own = [c.color[0], c.color[1], c.color[2]];
    let v = match c.tint {
        Tint::Custom => own,
        Tint::Accent => accent(),
        Tint::Mica => { let light = match look { 1 => true, 2 => false, _ => windows_is_light() }; wallpaper().map_or_else(accent, |w| mica(w, light)) }
    };
    let v = match (c.tint == Tint::Mica, look) {
        (true, 1) => v,
        (true, _) => v.map(|x| (x as f32 * 0.75) as u8),
        // Paler: most of the way to white. Darker: a shadow of the same color.
        (_, 1) => v.map(|x| (x as f32 * 0.38 + 255.0 * 0.62) as u8),
        (_, 2) => aero(v).map(|x| (x as f32 * 0.36) as u8),
        _ => aero(v),
    };
    [v[0], v[1], v[2], c.color[3]]
}
/// What the color becomes inside the glass. Measured from Windows 7: grayed a little, and much darker.
fn aero(c: [u8; 3]) -> [u8; 3] {
    let gray = 0.30 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
    c.map(|x| ((x as f32 * 0.76 + gray * 0.24) * 0.55) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sky_matches_the_original() {
        // The default Windows 7 color 74B8FC measured as 4B6173 on real glass.
        for (a, b) in aero([0x74, 0xB8, 0xFC]).into_iter().zip([0x4B, 0x61, 0x73]) { assert!((a as i32 - b as i32).abs() <= 14, "{a} {b}"); }
    }
    #[test]
    fn mica_follows_theme() {
        assert_eq!(mica([0.5; 3], false), [51, 51, 51]);
        let l = mica([0.2, 0.4, 0.8], true);
        assert!(l[2] > l[1] && l[1] > l[0] && l[0] > 100);
    }
}
