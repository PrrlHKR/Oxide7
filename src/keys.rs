//! The Windows key: alone it opens our menu, with Shift the original Start, with a digit the n-th taskbar program.
//!
//! A low level hook only decides; the action arrives at the UI thread as a registered hotkey on the unused
//! key code 0xE8, because receiving a hotkey is what lets a program take the foreground.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub static ENABLED: AtomicBool = AtomicBool::new(true);
/// Program number waiting for the next hotkey message; 0 means "toggle the Start menu".
pub static PENDING: AtomicU32 = AtomicU32::new(0);
/// Asks for the Start menu of Windows itself.
pub const NATIVE: u32 = 99;
/// The Windows key was let go while Flip 3D is up.
pub const FLIP: u32 = 98;
const MARK: usize = 0x5737_4241;
const DUMMY: u16 = 0xE8;
/// 0 up, 1 down and alone, 2 down with Shift only, 3 used in a combination
static WIN: AtomicU32 = AtomicU32::new(0);
static SWALLOW: AtomicUsize = AtomicUsize::new(0);

pub fn key(vk: u16, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: KEYBD_EVENT_FLAGS(if up { 2 } else { 0 } | if vk == 0x5B || vk == 0x5C { 1 } else { 0 }), time: 0, dwExtraInfo: MARK } } }
}
fn send(v: &[INPUT]) { unsafe { SendInput(v, size_of::<INPUT>() as i32); } }
fn down(k: u16) -> bool { unsafe { GetAsyncKeyState(k as i32) < 0 } }

/// What to do about a key. Pure so it can be tested.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Do { Pass, Menu, Native, Digit(u32), Eat }
pub fn decide(state: &mut u32, vk: u16, up: bool, shift: bool, eaten: &mut usize) -> Do {
    let win = vk == 0x5B || vk == 0x5C;
    if win && !up {
        if *state == 0 { *state = if shift { 2 } else { 1 }; }
        return Do::Pass;
    }
    if win {
        let s = std::mem::replace(state, 0);
        return match s { 1 => Do::Menu, 2 => Do::Native, _ => Do::Pass };
    }
    if *state == 0 { return Do::Pass; }
    if matches!(vk, 0x10 | 0xA0 | 0xA1) { if !up && *state == 1 { *state = 2; } return Do::Pass; }
    if (0x31..=0x39).contains(&vk) || vk == 0x30 {
        let bit = 1 << (vk - 0x30);
        if up { if *eaten & bit != 0 { *eaten &= !bit; return Do::Eat; } return Do::Pass; }
        *state = 3;
        if *eaten & bit != 0 { return Do::Eat; }
        *eaten |= bit;
        return Do::Digit(if vk == 0x30 { 10 } else { vk as u32 - 0x30 });
    }
    // Ctrl and Alt do not spoil Win+Ctrl+1, but they do spoil a lone tap.
    if !up { *state = 3; }
    Do::Pass
}

unsafe extern "system" fn hook(n: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if n == 0 && ENABLED.load(Relaxed) {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != MARK {
            let up = k.flags.contains(LLKHF_UP);
            let mut st = WIN.load(Relaxed);
            // A missed key-up (secure desktop, lock screen) must not leave us stuck.
            if st != 0 && !matches!(k.vkCode, 0x5B | 0x5C) && !down(0x5B) && !down(0x5C) { st = 0; }
            if let Some(r) = flip_key(k.vkCode as u16, up, &mut st) { WIN.store(st, Relaxed); if r { return LRESULT(1); } }
            let mut e = SWALLOW.load(Relaxed);
            let d = decide(&mut st, k.vkCode as u16, up, down(0x10), &mut e);
            WIN.store(st, Relaxed);
            SWALLOW.store(e, Relaxed);
            let vk = k.vkCode as u16;
            match d {
                Do::Pass => {}
                Do::Eat => return LRESULT(1),
                Do::Menu => { PENDING.store(0, Relaxed); send(&[key(DUMMY, false), key(DUMMY, true), key(vk, true)]); return LRESULT(1); }
                Do::Digit(n) => { PENDING.store(n, Relaxed); send(&[key(DUMMY, false), key(DUMMY, true)]); return LRESULT(1); }
                Do::Native => { PENDING.store(NATIVE, Relaxed); send(&[key(DUMMY, false), key(DUMMY, true), key(vk, true)]); return LRESULT(1); }
            }
        }
    }
    CallNextHookEx(None, n, wp, lp)
}

/// Win+Tab and the keys that work while the stack is up. `Some(true)` means the key ends here.
fn flip_key(vk: u16, up: bool, st: &mut u32) -> Option<bool> {
    use crate::flip;
    let win = vk == 0x5B || vk == 0x5C;
    if vk == 9 && *st != 0 && flip::ENABLED.load(Relaxed) && !down(0x12) {
        if !up {
            // Windows sees a harmless combination instead of a lone Windows key.
            *st = 3;
            send(&[key(0xFF, false), key(0xFF, true)]);
            flip::step(if down(0x10) { -1 } else { 1 }, down(0x11));
        }
        return Some(true);
    }
    if !flip::active() { return None; }
    if win && up && !flip::STICKY.load(Relaxed) {
        // Through the hotkey, which gives us the right to bring a window to the front.
        *st = 0;
        PENDING.store(FLIP, Relaxed);
        send(&[key(DUMMY, false), key(DUMMY, true), key(vk, true)]);
        return Some(true);
    }
    match vk {
        0x1B => if !up { flip::cancel(); },
        0x0D | 0x20 => if !up { flip::finish(); },
        0x25 | 0x26 => if !up { flip::step(-1, false); },
        0x27 | 0x28 => if !up { flip::step(1, false); },
        _ => return None,
    }
    Some(true)
}

/// A clean tap of the Windows key that our own hook lets through.
pub fn replay() {
    let held: Vec<u16> = [0xA0, 0xA1].into_iter().filter(|&s| down(s)).collect();
    let mut v: Vec<INPUT> = held.iter().map(|&s| key(s, true)).collect();
    v.extend([key(0x5B, false), key(0x5B, true)]);
    v.extend(held.iter().map(|&s| key(s, false)));
    send(&v);
}

/// Registers the hotkeys on `ctl` (call on its thread) and starts the hook thread.
pub fn start(ctl: HWND) {
    unsafe {
        for m in 0..8 {
            let mods = MOD_WIN | if m & 1 != 0 { MOD_SHIFT } else { Default::default() } | if m & 2 != 0 { MOD_CONTROL } else { Default::default() } | if m & 4 != 0 { MOD_ALT } else { Default::default() };
            let _ = RegisterHotKey(Some(ctl), 100 + m, mods, DUMMY as u32);
        }
    }
    std::thread::spawn(|| unsafe {
        let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), GetModuleHandleW(None).ok().map(|m| m.into()), 0) else { return };
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(v: &[(u16, bool)]) -> Vec<Do> {
        let (mut s, mut e, mut shift) = (0, 0, false);
        v.iter().map(|&(k, up)| { let d = decide(&mut s, k, up, shift, &mut e); if k == 0xA0 { shift = !up; } d }).collect()
    }
    const W: u16 = 0x5B;
    #[test]
    fn lone_tap_and_repeat() { assert_eq!(run(&[(W, false), (W, false), (W, true)]), [Do::Pass, Do::Pass, Do::Menu]); }
    #[test]
    fn combos_stay_with_windows() { assert_eq!(run(&[(W, false), (0x45, false), (0x45, true), (W, true)]), [Do::Pass; 4]); }
    #[test]
    fn shift_either_order() {
        assert_eq!(run(&[(0xA0, false), (W, false), (W, true)])[2], Do::Native);
        assert_eq!(run(&[(W, false), (0xA0, false), (0xA0, true), (W, true)])[3], Do::Native);
        // Win+Shift+S is still the screenshot shortcut
        assert_eq!(run(&[(W, false), (0xA0, false), (0x53, false), (0x53, true), (W, true)]), [Do::Pass; 5]);
    }
    #[test]
    fn digits() { assert_eq!(run(&[(W, false), (0x32, false), (0x32, false), (0x32, true), (W, true), (0x32, false)]), [Do::Pass, Do::Digit(2), Do::Eat, Do::Eat, Do::Pass, Do::Pass]); }
}
