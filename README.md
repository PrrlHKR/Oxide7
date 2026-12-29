# Oxide7

![icon](assets/oxide7.png)

The Windows 7 taskbar, Start menu and Flip 3D for Windows 10 and 11, in Rust. It takes the place of Explorer's taskbar
while it runs and puts everything back when it exits. It injects nothing into other programs and contains no Microsoft
artwork.

## Run

Start `oxide7.exe` with the `Skins` folder beside it. To leave, right-click the taskbar > Properties > Exit taskbar.

If the original taskbar ever stays away after a crash, run `oxide7.exe --restore`. A small watchdog process normally does
that by itself.

*Properties > Start when I sign in* adds it to your own startup programs. Settings are in `oxide7.ini` beside the program.

## Keys

| Keys | Does |
|---|---|
| Win | opens this Start menu |
| Shift+Win | opens the Start menu of Windows |
| Win+1 ... Win+0 | opens or switches to that program on the taskbar |
| Win+Tab | Flip 3D: Tab, arrows or the mouse wheel turn the stack, letting go of Win picks the front window, Esc cancels |
| Ctrl+Win+Tab | Flip 3D that stays open; Enter or a click picks a window |

Everything else with the Windows key stays as it was. Flip 3D can be turned off in *Properties > Appearance*, which gives
Win+Tab back to Task View.

## Taskbar

Right-click it for the Windows 7 menu: Toolbars, Cascade, Stacked, Side by side, Show the desktop, Task Manager,
Lock the taskbar, Properties. Unlocked, drag an empty spot to another edge or another height. Middle-click a button to open
the program once more.

Properties has: auto-hide, small icons, edge for each display, button combining, a taskbar on every display and which
windows each lists (all; only its own; its own with everything on the main one), Aero Peek, toolbars, glass color (Windows
accent, Mica blend of wallpaper and theme, or custom), intensity, and the orb.

## Modes

*Properties > Appearance > Mode*:

- **2009**: Windows 7 as it was. The default.
- **Light**: pale glass with dark text.
- **Dark**: dark glass, menus, jump lists and Start menu.
- **Follow Windows**: light or dark, whichever Windows uses for its own taskbar.

The Properties window itself always uses the standard Windows colors.

## Start menu

Programs with recent files or tasks have an arrow; rest the mouse on one to see its list. *Open folders on the right side as
menus* turns Computer, Control Panel, Documents and the others into popout menus and adds Recent Items.

It reads Open-Shell skins (`.skin`, `.skin7`) from `Skins` beside the program and from an installed Open-Shell.

## Limits

- Tested on Windows 10 22H2 with two 4K displays at 150%. Windows 11 is written for, but not tested.
- Everything is drawn by hand to match Windows 7, so it is close, not pixel-identical.
- Flip 3D, Aero Peek and Shift+Win use undocumented parts of Windows that an update could change.
- Files cannot be dropped onto the taskbar or Start menu yet. Pin with right-click.

## Build

`cargo build --release` with the MSVC toolchain, then copy `Skins` next to `target/release/oxide7.exe`. `cargo test` runs the
tests. `oxide7.exe --preview DIR` draws every skin to PNG files.

## License and credits

GPL-3.0-only, see [LICENSE](LICENSE).

- The optional Smoother orb is ported from [Smoother](https://github.com/PrrlHKR/smoother) (GPL-3.0-only).
- Skins and the skin format are from [Open-Shell](https://github.com/Open-Shell/Open-Shell-Menu) (MIT, see
  `Skins/LICENSE.txt`).

Windows and Aero are trademarks of Microsoft. This project is not affiliated with or endorsed by Microsoft.
