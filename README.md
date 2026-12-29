<p align="center"><img src="docs/images/hero.webp" width="100%" alt="The mouse runs along the taskbar, buttons light up in the color of their icon, the orb glows and the Start menu opens"></p>
<p align="center"><img src="assets/oxide7.png" width="96" alt=""></p>
<h1 align="center">Oxide7</h1>
<p align="center">It's 2009 again. The Windows 7 taskbar, Start menu and Flip 3D for Windows 10 and 11, rebuilt in Rust.</p>

Oxide7 takes the place of Explorer's taskbar while it runs and puts everything back when it exits. One native program:
no injected DLLs, no changed system files. The glass, the orb and every button are drawn in code, and the program contains no
Microsoft artwork.

> **State: 0.1, early.** Tested on Windows 10 22H2. Windows 11 is written for, but not tested yet.

## What it does

**The glass** is tinted by your Windows accent color, as Personalization did it then, or by the wallpaper the way Mica does.
Buttons light up under the mouse in the color of their icon, and several windows of one program stack up as extra edges.

**The orb** glows. Prefer another one? Use the Smoother orb or a picture of your own.

![The orb at rest, lit and pressed](docs/images/orb.png)

**Flip 3D** is back on <kbd>Win</kbd>+<kbd>Tab</kbd>, with live windows.

<p align="center"><img src="docs/images/flip3d.webp" width="100%" alt="Open windows lean back into the screen as a stack and turn one by one"></p>

**The Start menu** is a Rust port of Open-Shell's and reads its skins. Programs with recent files have an arrow; rest the
mouse on one to see its list. Folders such as Computer and Control Panel can open as popout menus.

**Four modes**: *2009* is Windows 7 as it was, *Light* and *Dark* bring it up to date, and *Follow Windows* switches between
those two along with Windows.

![The 2009, Light and Dark modes side by side](docs/images/modes.webp)

**Every display** gets a taskbar that lists all windows, only its own, or its own with everything on the main one. Each bar
can sit at any of the four edges.

**The rest of 2009**: Aero Peek, live thumbnails, jump lists, the notification area flyout, volume and clock flyouts,
toolbars, auto-hide, small icons, and the original right-click menu with Cascade, Stacked and Side by side.

<sub>The pictures are rendered by `oxide7 --demo`: the program's own drawing code over a made-up desktop with mock
windows. The wallpaper in them is Microsoft's, from Windows 7; it is not part of Oxide7 or its license.</sub>

## Run

Download the zip from the [latest release](https://github.com/PrrlHKR/Oxide7/releases/latest), unpack it anywhere and start
`oxide7.exe`, keeping the `Skins` folder beside it. The file is not signed, so Windows may warn about it the first time. To leave, right-click the taskbar > Properties > Exit taskbar.

If the original taskbar ever stays away after a crash, run `oxide7.exe --restore`. A small watchdog process normally does
that by itself.

*Properties > Start when I sign in* adds it to your own startup programs. Settings are in `oxide7.ini` beside the program.

## Keys

| Keys | Does |
|---|---|
| <kbd>Win</kbd> | opens this Start menu |
| <kbd>Shift</kbd>+<kbd>Win</kbd> | opens the Start menu of Windows |
| <kbd>Win</kbd>+<kbd>1</kbd> ... <kbd>0</kbd> | opens or switches to that program on the taskbar |
| <kbd>Win</kbd>+<kbd>Tab</kbd> | Flip 3D: Tab, arrows or the mouse wheel turn the stack, letting go of Win picks the front window, Esc cancels |
| <kbd>Ctrl</kbd>+<kbd>Win</kbd>+<kbd>Tab</kbd> | Flip 3D that stays open; Enter or a click picks a window |

Everything else with the Windows key stays as it was. Flip 3D can be turned off in *Properties > Appearance*, which gives
Win+Tab back to Task View.

Middle-click a taskbar button to open the program once more. Unlock the taskbar to drag it to another edge or height. All
settings are under right-click > Properties.

## Limits

- Tested on Windows 10 22H2 with two 4K displays at 150%. Windows 11 is written for, but not tested.
- Everything is drawn by hand to match Windows 7, so it is close, not pixel-identical.
- Flip 3D, Aero Peek and Shift+Win use undocumented parts of Windows that an update could change.
- Files cannot be dropped onto the taskbar or Start menu yet. Pin with right-click.

## Build

`cargo build --release` with the MSVC toolchain, then copy `Skins` next to `target/release/oxide7.exe`. `cargo test` runs the
tests. `oxide7.exe --preview DIR` draws every skin, and `--demo DIR` the frames of the pictures above.

## License and credits

GPL-3.0-only, see [LICENSE](LICENSE).

- The optional Smoother orb is ported from [Smoother](https://github.com/PrrlHKR/smoother) (GPL-3.0-only).
- Skins and the skin format are from [Open-Shell](https://github.com/Open-Shell/Open-Shell-Menu) (MIT, see
  `Skins/LICENSE.txt`).

Windows and Aero are trademarks of Microsoft. This project is not affiliated with or endorsed by Microsoft.
