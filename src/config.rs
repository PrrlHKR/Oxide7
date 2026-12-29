//! Settings, stored as `oxide7.ini` next to the executable.
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Combine { Always, WhenFull, Never }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge { Bottom, Left, Top, Right }
impl Edge {
    pub const ALL: [Edge; 4] = [Edge::Bottom, Edge::Left, Edge::Top, Edge::Right];
    pub fn vertical(self) -> bool { matches!(self, Edge::Left | Edge::Right) }
    pub fn name(self) -> &'static str { match self { Edge::Bottom => "bottom", Edge::Left => "left", Edge::Top => "top", Edge::Right => "right" } }
}
/// Which windows each monitor's taskbar lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Windows { All, Own, OwnAndPrimary }
/// Source of the glass color.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tint { Accent, Mica, Custom }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartStyle { Win7, Classic2, Classic1 }

/// Colors of the bar, the menus and the Start menu. `Windows` follows its light or dark setting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look { Y2009, Light, Dark, Windows }

#[derive(Clone, Debug)]
pub struct Config {
    pub look: Look,
    /// Win+Tab shows Flip 3D instead of Task View.
    pub flip: bool,
    /// The right side of the Start menu opens folders as menus.
    pub menus: bool,
    pub small: bool,
    pub autohide: bool,
    pub peek: bool,
    pub locked: bool,
    pub winkey: bool,
    pub all_monitors: bool,
    pub windows: Windows,
    pub edges: BTreeMap<String, Edge>,
    /// Rows for horizontal bars, logical width for vertical ones.
    pub sizes: BTreeMap<String, i32>,
    /// "address", "links", "tablet", "desktop" or a folder path.
    pub toolbars: Vec<String>,
    pub combine: Combine,
    /// Glass color RGB plus intensity, Windows 7 "Sky" by default.
    pub color: [u8; 4],
    pub tint: Tint,
    /// Shell parsing names in order; `None` until changed, then the Windows pins are used.
    pub pins: Option<Vec<String>>,
    pub start_pins: Vec<String>,
    pub shown: Vec<String>,
    pub start: StartStyle,
    pub skin7: String,
    pub skin: String,
    pub variation: String,
    /// "skin/OPTION" -> value
    pub skin_options: BTreeMap<String, String>,
    /// Optional replacement orb image, three states stacked vertically.
    pub orb: String,
    /// Explorer's own taskbar state before we took over, present only while running.
    pub explorer_state: Option<u32>,
}

impl Default for Config {
    fn default() -> Self {
        Config { look: Look::Y2009, flip: true, menus: false, small: false, autohide: false, peek: true, locked: true, winkey: true, all_monitors: true, windows: Windows::OwnAndPrimary,
            edges: BTreeMap::new(), sizes: BTreeMap::new(), toolbars: vec![], combine: Combine::Always, color: [0x74, 0xB8, 0xFC, 0x6B], tint: Tint::Accent, pins: None, start_pins: vec![], shown: vec![],
            start: StartStyle::Win7, skin7: "Windows Aero".into(), skin: "Windows Aero".into(), variation: String::new(),
            skin_options: BTreeMap::new(), orb: String::new(), explorer_state: None }
    }
}

fn path() -> PathBuf {
    std::env::current_exe().map(|p| p.with_file_name("oxide7.ini")).unwrap_or_else(|_| "oxide7.ini".into())
}

impl Config {
    pub fn load() -> Self { std::fs::read_to_string(path()).map(|t| Self::parse(&t)).unwrap_or_default() }
    pub fn edge(&self, monitor: &str) -> Edge { self.edges.get(monitor).copied().unwrap_or(Edge::Bottom) }

    pub fn parse(text: &str) -> Self {
        let mut c = Config::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let b = v == "1" || v == "true";
            if let Some(m) = k.strip_prefix("edge ") {
                if let Some(e) = Edge::ALL.into_iter().find(|e| e.name() == v) { c.edges.insert(m.into(), e); }
                continue;
            }
            if let Some(m) = k.strip_prefix("size ") { if let Ok(n) = v.parse() { c.sizes.insert(m.into(), n); } continue; }
            if let Some(m) = k.strip_prefix("option ") { c.skin_options.insert(m.into(), v.into()); continue; }
            match k {
                "small_icons" => c.small = b,
                "autohide" => c.autohide = b,
                "flip3d" => c.flip = b,
                "start_menus" => c.menus = b,
                "mode" => c.look = match v { "light" => Look::Light, "dark" => Look::Dark, "windows" => Look::Windows, _ => Look::Y2009 },
                "peek" => c.peek = b,
                "locked" => c.locked = b,
                "winkey" => c.winkey = b,
                "all_monitors" => c.all_monitors = b,
                "windows" => c.windows = match v { "all" => Windows::All, "own" => Windows::Own, _ => Windows::OwnAndPrimary },
                "combine" => c.combine = match v { "full" => Combine::WhenFull, "never" => Combine::Never, _ => Combine::Always },
                "start" => c.start = match v { "classic2" => StartStyle::Classic2, "classic1" => StartStyle::Classic1, _ => StartStyle::Win7 },
                "skin7" => c.skin7 = v.into(),
                "skin" => c.skin = v.into(),
                "variation" => c.variation = v.into(),
                "orb" => c.orb = v.into(),
                "color" => if v.len() == 8 { if let Ok(n) = u32::from_str_radix(v, 16) { c.color = n.to_be_bytes(); } },
                "color_from" => c.tint = match v { "mica" => Tint::Mica, "custom" => Tint::Custom, _ => Tint::Accent },
                "pins_custom" => if b && c.pins.is_none() { c.pins = Some(vec![]); },
                "pin" => c.pins.get_or_insert_with(Vec::new).push(v.into()),
                "toolbar" => c.toolbars.push(v.into()),
                "start_pin" => c.start_pins.push(v.into()),
                "shown" => c.shown.push(v.into()),
                "explorer_state" => c.explorer_state = v.parse().ok(),
                _ => {}
            }
        }
        c
    }

    pub fn to_text(&self) -> String {
        let b = |x: bool| x as u8;
        let mut t = format!("small_icons={}\nautohide={}\npeek={}\nlocked={}\nwinkey={}\nall_monitors={}\nwindows={}\ncombine={}\nstart={}\nskin7={}\nskin={}\nvariation={}\norb={}\ncolor={:08X}\ncolor_from={}\n",
            b(self.small), b(self.autohide), b(self.peek), b(self.locked), b(self.winkey), b(self.all_monitors),
            match self.windows { Windows::All => "all", Windows::Own => "own", Windows::OwnAndPrimary => "own+primary" },
            match self.combine { Combine::Always => "always", Combine::WhenFull => "full", Combine::Never => "never" },
            match self.start { StartStyle::Win7 => "win7", StartStyle::Classic2 => "classic2", StartStyle::Classic1 => "classic1" },
            self.skin7, self.skin, self.variation, self.orb, u32::from_be_bytes(self.color), match self.tint { Tint::Accent => "accent", Tint::Mica => "mica", Tint::Custom => "custom" });
        t += &format!("mode={}\nflip3d={}\nstart_menus={}\n", match self.look { Look::Y2009 => "2009", Look::Light => "light", Look::Dark => "dark", Look::Windows => "windows" }, b(self.flip), b(self.menus));
        for (m, e) in &self.edges { t += &format!("edge {m}={}\n", e.name()); }
        for (m, n) in &self.sizes { t += &format!("size {m}={n}\n"); }
        for x in &self.toolbars { t += &format!("toolbar={x}\n"); }
        for (k, v) in &self.skin_options { t += &format!("option {k}={v}\n"); }
        if let Some(p) = &self.pins {
            t += "pins_custom=1\n";
            for x in p { t += &format!("pin={x}\n"); }
        }
        for x in &self.start_pins { t += &format!("start_pin={x}\n"); }
        for x in &self.shown { t += &format!("shown={x}\n"); }
        if let Some(s) = self.explorer_state { t += &format!("explorer_state={s}\n"); }
        t
    }
    pub fn save(&self) { let _ = std::fs::write(path(), self.to_text()); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let mut c = Config { small: true, combine: Combine::Never, windows: Windows::Own, pins: Some(vec![]), shown: vec!["a.exe:1".into()],
            explorer_state: Some(2), color: [1, 2, 3, 4], tint: Tint::Mica, start: StartStyle::Classic1, ..Default::default() };
        c.edges.insert(r"\\.\DISPLAY2".into(), Edge::Left);
        c.sizes.insert("a".into(), 90);
        c.toolbars.push("desktop".into());
        c.skin_options.insert("Windows Aero/SMALL_ICONS".into(), "1".into());
        assert_eq!(format!("{c:?}"), format!("{:?}", Config::parse(&c.to_text())));
    }
}
