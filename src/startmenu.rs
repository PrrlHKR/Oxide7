//! The Start menu itself: a port of Open-Shell's Windows 7 and classic layouts, painted with its skins.
use crate::config::*;
use crate::gfx::*;
use crate::jump::Entry;
use crate::skin::{self, *};
use crate::startdata::{self, Data, Node};
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power { Shutdown, Restart, Sleep, Hibernate, LogOff, Lock, Switch }
#[derive(Clone, Debug)]
pub enum Act { None, Run { path: String, args: String }, Programs, Power(Power), Sub(Vec<Entry2>), Tree(String), Folder(String), More, RunDialog, Search }
/// Contents of cascading menus.
#[derive(Clone, Debug)]
pub struct Entry2 { pub text: String, pub icon: String, pub act: Act, pub sep: bool }
impl Entry2 {
    fn new(t: &str, icon: &str, act: Act) -> Entry2 { Entry2 { text: t.into(), icon: icon.into(), act, sep: false } }
    fn sep() -> Entry2 { Entry2 { text: String::new(), icon: String::new(), act: Act::None, sep: true } }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MK { Item, Sep, Header, Search, Shutdown, Programs, Tree { folder: bool, open: bool } }
#[derive(Clone, Debug)]
pub struct MItem { pub it: It, pub mk: MK, pub text: String, pub icon: String, pub act: Act, pub r: Rect4, pub split: bool, pub arrow: bool, pub col: u8, pub depth: i32, pub empty: bool }
#[derive(Clone, PartialEq, Debug)]
pub enum Mode { Normal, Programs, Search, Jump(String) }

/// A cascading menu window.
pub struct Sub { pub items: Vec<MItem>, pub w: i32, pub h: i32, pub hover: Option<usize>, pub scroll: i32, pub full: i32, pub parent: usize }

pub struct StartMenu {
    pub skin: Rc<Skin>, pub mode: Mode, pub query: String, pub items: Vec<MItem>, pub hover: Option<usize>, pub hover_arrow: bool, pub pressed: bool,
    pub data: Arc<Data>, pub pins: Vec<Node>, pub user: String, pub picture: Option<Icon>, pub jump: Vec<Entry>, pub open: HashSet<String>, pub menus: bool,
    pub scroll: i32, pub tree: Rect4, pub tree_full: i32, pub w: i32, pub h: i32, pub top: i32, pub max_h: i32,
    pub subs: Vec<Sub>, pub caret: bool, edit: Rect4, w1: i32, pic: (i32, i32),
}

fn node_entries(n: &Node) -> Vec<Entry2> {
    if n.children.is_empty() { return vec![Entry2::new("(Empty)", "", Act::None)]; }
    // Folders first in cascading menus, as in the classic Start menu.
    let mut v: Vec<&Node> = n.children.iter().collect();
    v.sort_by_key(|c| !c.folder);
    v.into_iter().map(|c| Entry2::new(&c.name, &c.path, if c.folder { Act::Sub(node_entries(c)) } else { Act::Run { path: c.path.clone(), args: String::new() } })).collect()
}
/// What opens beside an item, if anything does. Folders are read at that moment.
pub fn cascade(a: &Act) -> Option<Vec<Entry2>> {
    match a {
        Act::Sub(v) => Some(v.clone()),
        Act::Folder(p) => {
            let v: Vec<Entry2> = startdata::children(p).into_iter().map(|(n, p, folder)| Entry2::new(&n, &p, if folder { Act::Folder(p.clone()) } else { run(&p) })).collect();
            Some(if v.is_empty() { vec![Entry2::new("(Empty)", "", Act::None)] } else { v })
        }
        _ => None,
    }
}
fn run(p: &str) -> Act { Act::Run { path: p.into(), args: String::new() } }
pub fn power_entries(full: bool) -> Vec<Entry2> {
    let e = |t, p| Entry2::new(t, "", Act::Power(p));
    let mut v = vec![e("Switch user", Power::Switch), e("Log off", Power::LogOff), e("Lock", Power::Lock), Entry2::sep(), e("Restart", Power::Restart), e("Sleep", Power::Sleep), e("Hibernate", Power::Hibernate)];
    if full { v.push(e("Shut down", Power::Shutdown)); }
    v
}

impl StartMenu {
    pub fn new(skin: Rc<Skin>, data: Arc<Data>, pins: Vec<Node>, max_h: i32) -> StartMenu {
        StartMenu { picture: None, user: startdata::user_name(), skin, mode: Mode::Normal, query: String::new(), items: vec![], hover: None, hover_arrow: false, pressed: false, data, pins,
            jump: vec![], open: HashSet::new(), menus: false, scroll: 0, tree: [0; 4], tree_full: 0, w: 0, h: 0, top: 0, max_h, subs: vec![], caret: true, edit: [0; 4], w1: 0, pic: (0, 0) }
    }
    fn win7(&self) -> bool { self.skin.kind == Kind::Win7 }
    fn it(&self, k: It) -> &Item { &self.skin.items[&k] }
    fn item(&self, it: It, t: &str, icon: &str, act: Act, col: u8) -> MItem {
        MItem { it, mk: MK::Item, text: t.into(), icon: icon.into(), act, r: [0; 4], split: false, arrow: false, col, depth: 0, empty: false }
    }
    fn sep(&self, col: u8) -> MItem { MItem { mk: MK::Sep, ..self.item(if col == 0 { It::Main } else { It::Main2 }, "", "", Act::None, col) } }

    fn places(&self) -> Vec<MItem> {
        let home = std::env::var("USERPROFILE").unwrap_or_default();
        let m = |t: &str, p: &str| self.item(It::Main2, t, p, run(p), 1);
        let mut v = vec![m(&self.user, &home), m("Documents", "shell:Personal"), m("Pictures", "shell:My Pictures"), m("Music", "shell:My Music"), self.sep(1),
            m("Computer", "shell:MyComputerFolder"), self.sep(1), m("Control Panel", "shell:ControlPanelFolder"), m("Devices and Printers", "shell:::{A8A91A66-3A7D-4424-8D24-04E180695C7A}"),
            MItem { icon: "shell:::{17CD9488-1228-4B2F-88CE-4298E93E0966}".into(), ..m("Default Programs", "ms-settings:defaultapps") }, MItem { icon: "%SystemRoot%\\System32\\imageres.dll|94".into(), ..m("Help and Support", "https://support.microsoft.com/windows") }];
        if self.menus {
            v.insert(4, m("Recent Items", "shell:Recent"));
            for i in &mut v { if let Act::Run { path, .. } = &i.act { if !path.contains("settings") && !path.starts_with("http") && i.text != "Devices and Printers" { i.act = Act::Folder(path.clone()); i.arrow = true; } } }
        }
        if !self.win7() {
            v.push(MItem { act: Act::RunDialog, ..m("Run...", "") });
            v.push(self.sep(1));
            v.push(MItem { act: Act::Sub(power_entries(true)), arrow: true, ..m("Shut Down...", "") });
        }
        v
    }

    fn entry_items(&self, v: &[Entry], it: It, col: u8) -> Vec<MItem> {
        v.iter().map(|e| match e {
            Entry::Header(t) => MItem { mk: MK::Header, ..self.item(It::ListSep, t, "", Act::None, col) },
            Entry::Separator => MItem { mk: MK::Sep, ..self.item(It::ListSep, "", "", Act::None, col) },
            Entry::Link { title, path, args, icon, icon_index } => self.item(it, title, &if icon.is_empty() { path.clone() } else { format!("{icon}|{icon_index}") }, Act::Run { path: path.clone(), args: args.clone() }, col),
            Entry::File { title, path } => self.item(it, title, path, run(path), col),
        }).collect()
    }

    fn row_h(&self, m: &MItem) -> i32 { match m.mk { MK::Sep => self.it(m.it).sep_h, _ => self.it(m.it).h } }
    fn natural(&self, m: &MItem, f: &mut Fonts) -> i32 {
        let i = self.it(m.it);
        f.measure_f(&m.text, &i.font).0 as i32 + i.ipad[0] + i.ipad[2] + i.tpad[0] + i.tpad[2] + i.icon + if m.arrow || self.win7() { i.apad[0] + i.apad[1] + i.arrow_size.0 } else { 0 }
    }

    /// Rebuilds the item list and every rectangle for the current mode.
    pub fn layout(&mut self, f: &mut Fonts) {
        if self.win7() { self.layout7(f) } else { self.layout_classic(f) }
        self.hover = self.hover.filter(|&h| h < self.items.len());
    }

    fn layout7(&mut self, f: &mut Fonts) {
        let s = self.skin.clone();
        let (p1, p2) = (s.main.pad, s.pad2.unwrap_or(s.main.pad));
        let main = s.items[&It::Main].clone();
        let w1 = 40 * main.avg;
        let places = self.places();
        let shut = s.items[&It::Shutdown].clone();
        let sw = f.measure_f("Shut down", &shut.font).0 as i32 + shut.tpad[0] + shut.tpad[2] + shut.apad[0] + shut.apad[1] + shut.arrow_size.0;
        let w2 = places.iter().map(|m| self.natural(m, f)).max().unwrap_or(0).max(sw + s.shutdown_pad[0] + s.shutdown_pad[2]).max(24 * main.avg);
        let ub = s.user_bmp.img().map_or(0, |b| b.h());
        let y2 = if ub == 0 || s.user_size == 0 { 0 } else if s.user_outside { s.user_frame.1[0] + s.user_pad[1] - p2[1] } else { ub + s.user_pad[0] + s.user_pad[1] };
        let shut_h = shut.h + s.shutdown_pad[1] + s.shutdown_pad[3];
        let search_h = main.line * 12 / 8 + s.search_pad[1] + s.search_pad[3];
        let btn_h = s.items[&It::ProgBtn].h;
        let h2: i32 = y2.max(0) + places.iter().map(|m| self.row_h(m)).sum::<i32>() + shut_h;
        self.top = if ub > 0 && s.user_size > 0 && s.user_outside { (ub - s.user_frame.1[0]).max(0) } else { 0 };
        let limit = self.max_h - self.top;
        let min1 = 20 * s.items[&It::List].h + main.sep_h + btn_h + search_h;
        let total_h = (min1 + p1[1] + p1[3]).max(h2 + p2[1] + p2[3]).min(limit);
        let (bot1, bot2) = (total_h - p1[3], total_h - p2[3]);
        self.w1 = p1[0] + w1 + p1[2];
        self.w = self.w1 + p2[0] + w2 + p2[2];
        self.h = total_h;
        let c1 = [p1[0], p1[1], p1[0] + w1, bot1];
        let mut c2 = [self.w1 + p2[0], p2[1], self.w - p2[2], bot2];
        let ps = s.search.pad;
        let jp = s.jump.pad;
        if matches!(self.mode, Mode::Jump(_)) { c2 = [self.w1 + jp[0], jp[1], self.w - jp[2], total_h - jp[3]]; }
        self.pic = ((self.w1 + p2[0] + self.w - p2[2]) / 2, 0);
        // The search box keeps its place whatever the mode.
        let sb = [c1[0] + s.search_pad[0], bot1 - search_h + s.search_pad[1], c1[2] - s.search_pad[2], bot1 - s.search_pad[3]];
        let ih = sb[3] - sb[1];
        self.edit = [sb[0], sb[1], sb[2] - ih, sb[3]];
        if !s.search_frame { self.edit = [self.edit[0] + 1, self.edit[1] + 3, self.edit[2] - 1, self.edit[3] - 3]; }

        let mut v: Vec<MItem> = vec![];
        let search_top = bot1 - search_h;
        self.tree = [0; 4];
        let put = |v: &mut Vec<MItem>, mut m: MItem, x0: i32, x1: i32, y: &mut i32, h: i32| { m.r = [x0, *y, x1, *y + h]; *y += h; v.push(m); };
        match &self.mode {
            Mode::Search => {
                let area = [ps[0], ps[1], self.w - ps[2], search_top];
                let rows = self.results();
                let mut y = area[1];
                for m in rows { let h = self.row_h(&m); if y + h > area[3] { break; } put(&mut v, m, area[0], area[2], &mut y, h); }
            }
            Mode::Programs => {
                self.tree = [c1[0], c1[1], c1[2], search_top - btn_h - main.sep_h];
                let mut rows = vec![];
                let data = self.data.clone();
                self.tree_rows(&data.programs, 0, &mut rows);
                let th = s.items[&It::Tree].h;
                self.tree_full = rows.len() as i32 * th;
                self.scroll = self.scroll.clamp(0, (self.tree_full - (self.tree[3] - self.tree[1])).max(0));
                let bar = if self.tree_full > self.tree[3] - self.tree[1] { self.bar_w() } else { 0 };
                let mut y = self.tree[1] - self.scroll;
                for m in rows { put(&mut v, m, self.tree[0], self.tree[2] - bar, &mut y, th); }
            }
            _ => {
                let mut y = c1[1];
                let end = search_top - btn_h - main.sep_h;
                let jumps = startdata::JUMPS.lock().unwrap();
                let mut rows: Vec<MItem> = self.pins.iter().map(|n| self.item(It::Main, &n.name, &n.path, run(&n.path), 0)).collect();
                if !rows.is_empty() { rows.push(self.sep(0)); }
                rows.extend(self.data.frequent.iter().filter(|n| !self.pins.iter().any(|p| p.name == n.name)).map(|n| self.item(It::Main, &n.name, &n.path, run(&n.path), 0)));
                for mut m in rows {
                    let h = self.row_h(&m);
                    if y + h > end { break; }
                    if m.mk == MK::Item && jumps.contains_key(&m.icon) { m.split = true; m.arrow = true; }
                    put(&mut v, m, c1[0], c1[2], &mut y, h);
                }
            }
        }
        if self.mode != Mode::Search {
            let mut y = search_top - btn_h - main.sep_h;
            let sep = self.sep(0);
            put(&mut v, sep, c1[0], c1[2], &mut y, main.sep_h);
            let m = MItem { mk: MK::Programs, ..self.item(It::ProgBtn, if self.mode == Mode::Programs { "Back" } else { "All Programs" }, "", Act::Programs, 0) };
            put(&mut v, m, c1[0], c1[2], &mut y, btn_h);
        }
        let m = MItem { mk: MK::Search, ..self.item(It::Main, "", "", Act::Search, 0) };
        let mut y = search_top;
        put(&mut v, m, c1[0], c1[2], &mut y, search_h);
        // Second column
        let shut_it = match self.mode { Mode::Search => It::ShutdownSearch, Mode::Jump(_) => It::ShutdownJump, _ => It::Shutdown };
        if let Mode::Jump(_) = self.mode {
            let mut y = c2[1].max(if self.top > 0 { ub - self.top } else { 0 });
            for m in self.entry_items(&self.jump, It::List, 1) { let h = self.row_h(&m); if y + h > c2[3] - shut_h { break; } put(&mut v, m, c2[0], c2[2], &mut y, h); }
        } else if self.mode != Mode::Search {
            let mut y = c2[1] + y2.max(0);
            for m in places { let h = self.row_h(&m); if y + h > c2[3] - shut_h { break; } put(&mut v, m, c2[0], c2[2], &mut y, h); }
        }
        let x = self.w1 + p2[0] + s.shutdown_pad[0];
        let b = bot2 - s.shutdown_pad[3];
        let m = MItem { mk: MK::Shutdown, split: true, arrow: true, r: [x, b - shut.h, x + sw, b], ..self.item(shut_it, "Shut down", "", Act::Power(Power::Shutdown), 1) };
        v.push(m);
        self.items = v;
    }

    pub fn bar_w(&self) -> i32 { (17 * self.skin.dpi + 48) / 96 }

    fn tree_rows(&self, n: &Node, depth: i32, out: &mut Vec<MItem>) {
        for c in &n.children {
            let open = self.open.contains(&c.path);
            let act = if c.folder { Act::Tree(c.path.clone()) } else { run(&c.path) };
            out.push(MItem { mk: MK::Tree { folder: c.folder, open }, depth, ..self.item(It::Tree, &c.name, &c.path, act, 0) });
            if c.folder && open { self.tree_rows(c, depth + 1, out); }
        }
    }

    fn results(&self) -> Vec<MItem> {
        let mut all = vec![];
        startdata::flatten(&self.data.programs, &mut all);
        let mut v = vec![];
        let files = { let g = startdata::FILES.lock().unwrap(); if g.0 == self.query { g.1.clone() } else { vec![] } };
        for (t, hits) in [("Programs", startdata::find(&all, &self.query, 8)), ("Control Panel", startdata::find(&self.data.settings, &self.query, 5)), ("Files", files.into_iter().take(8).collect())] {
            if hits.is_empty() { continue; }
            v.push(MItem { mk: MK::Header, ..self.item(It::ListSep, &format!("{t} ({})", hits.len()), "", Act::None, 0) });
            v.extend(hits.iter().map(|n| self.item(It::List, &n.name, &n.path, run(&n.path), 0)));
        }
        if v.is_empty() { v.push(MItem { empty: true, ..self.item(It::List, "No items match your search.", "", Act::None, 0) }); }
        v.push(self.sep(0));
        v.push(self.item(It::List, "See more results", "", Act::More, 0));
        v
    }

    fn layout_classic(&mut self, f: &mut Fonts) {
        let s = self.skin.clone();
        let two = s.kind == Kind::Classic2;
        let p1 = s.main.pad;
        let p2 = s.pad2.unwrap_or(p1);
        let main = s.items[&It::Main].clone();
        let mut a: Vec<MItem> = vec![];
        if self.mode == Mode::Search { a = self.results().into_iter().filter(|m| m.mk != MK::Sep).collect(); }
        else {
            a.extend(self.pins.iter().map(|n| self.item(It::Main, &n.name, &n.path, run(&n.path), 0)));
            a.extend(self.data.frequent.iter().filter(|n| !self.pins.iter().any(|p| p.name == n.name)).take(if two { 7 } else { 4 }).map(|n| self.item(It::Main, &n.name, &n.path, run(&n.path), 0)));
            if !a.is_empty() { a.push(self.sep(0)); }
            a.push(MItem { arrow: true, ..self.item(It::Main, "Programs", "shell:Programs", Act::Sub(node_entries(&self.data.programs)), 0) });
            if !two { a.extend(self.places().into_iter().map(|mut m| { m.col = 0; m.it = It::Main; m })); }
        }
        a.push(MItem { mk: MK::Search, ..self.item(It::Main, "", "", Act::Search, 0) });
        let b = if two { self.places() } else { vec![] };
        let caption = if s.main.x[1] > 0 { (f.metrics(&s.caption_font).0 + s.caption_pad[0] + s.caption_pad[2]).max(s.main.x[0] + s.main.x[2]) } else { 0 };
        let border = if s.opacity == Opacity::Solid { 1 } else { 0 };
        let search_h = main.line * 12 / 8 + s.search_pad[1] + s.search_pad[3];
        let hh = |m: &MItem| if m.mk == MK::Search { search_h } else { self.row_h(m) };
        let wmax = |v: &[MItem], f: &mut Fonts, min: i32| v.iter().map(|m| self.natural(m, f)).max().unwrap_or(0).clamp(min, 60 * main.avg);
        let w1 = wmax(&a, f, 28 * main.avg).max(self.w1);
        let w2 = if two { wmax(&b, f, 18 * main.avg) } else { 0 };
        let h1 = a.iter().map(hh).sum::<i32>();
        let h2 = b.iter().map(hh).sum::<i32>();
        let x1 = border + caption + p1[0];
        let split = x1 + w1 + p1[2];
        let want = (h1 + p1[1] + p1[3]).max(if two { h2 + p2[1] + p2[3] } else { 0 }) + 2 * border;
        self.h = want.max(self.h.min(self.max_h)).min(self.max_h);
        self.w = split + if two { p2[0] + w2 + p2[2] } else { 0 } + border;
        self.top = 0;
        let pic = s.user_bmp.img().map_or(0, |b| b.w());
        self.pic = (match &s.user_frame.0 { Some(c) if c == "center1" => (split - pic) / 2, Some(c) if c == "center2" => (split + self.w - pic) / 2, Some(_) => (self.w - pic) / 2, None => s.user_frame.1[0] }, s.user_frame.1[1]);
        let mut y = border + p1[1];
        for m in &mut a {
            let h = if m.mk == MK::Search { y = self.h - border - p1[3] - search_h; search_h } else { self.row_h(m) };
            m.r = [x1, y, x1 + w1, y + h];
            y += h;
        }
        let n = a.len();
        // Search results that would collide with the box are dropped rather than overlapped.
        let lim = a[n - 1].r[1];
        let a2: Vec<MItem> = a.into_iter().filter(|m| m.mk == MK::Search || m.r[3] <= lim).collect();
        let sb = a2.last().unwrap().r;
        self.edit = [sb[0] + s.search_pad[0] + 3, sb[1] + s.search_pad[1], sb[2] - s.search_pad[2] - (sb[3] - sb[1] - s.search_pad[1] - s.search_pad[3]), sb[3] - s.search_pad[3]];
        let mut y = border + p2[1];
        let mut b = b;
        for m in &mut b { let h = self.row_h(m); m.r = [split + p2[0], y, split + p2[0] + w2, y + h]; y += h; }
        self.items = a2;
        self.items.extend(b);
        self.w1 = w1;
    }

    // -------------------------------------------------------------- painting

    pub fn paint(&self, f: &mut Fonts) -> Canvas {
        let s = &self.skin;
        let mut c = self.background(f);
        for (n, m) in self.items.iter().enumerate() {
            if let MK::Tree { .. } = m.mk {
                if m.r[3] <= self.tree[1] || m.r[1] >= self.tree[3] { continue; }
                c.bounds = Some(self.tree);
            }
            let hot = self.hover == Some(n) || self.subs.first().is_some_and(|x| x.parent == n);
            if m.mk == MK::Search { self.paint_search(&mut c, f, m, self.hover == Some(n)); } else { paint_item(&mut c, f, s, m, hot, self.hover_arrow || !self.subs.is_empty(), self.pressed); }
            c.bounds = None;
        }
        let vis = self.tree[3] - self.tree[1];
        if self.mode == Mode::Programs && self.win7() && self.tree_full > vis {
            let (t, th) = self.thumb();
            let r = [self.tree[2] - self.bar_w(), self.tree[1], self.tree[2], self.tree[3]];
            let sl = |c: &mut Canvas, k: &Sliced, r: Rect4, def: Rgba| match k.bmp.img() {
                Some(b) if sum(&k.x) > 0 => margins(c, &b.pm, [0, 0, sum(&k.x), sum(&k.y)], r, [k.x[0], k.y[0], k.x[2], k.y[2]], true),
                _ => match &k.bmp { Bmp::Color(q) => fill(c, r, *q), _ => fill(c, r, def) },
            };
            sl(&mut c, &s.scroll_bg, r, tone(rgb(0xF0F0F0)));
            sl(&mut c, &s.scroll_thumb, [r[0] + 1, t, r[2] - 1, t + th], tone(rgb(0xCDCDCD)));
        }
        if self.top == 0 { return c; }
        let mut o = Canvas::new(self.w, self.h + self.top);
        o.blit(&c.pm, 0.0, self.top as f32, 1.0);
        if self.mode != Mode::Search { self.paint_user7(&mut o); }
        o
    }

    pub fn thumb(&self) -> (i32, i32) {
        let vis = self.tree[3] - self.tree[1];
        let th = (vis * vis / self.tree_full.max(1)).max(20);
        (self.tree[1] + (vis - th) * self.scroll / (self.tree_full - vis).max(1), th)
    }

    fn paint_user7(&self, c: &mut Canvas) {
        let s = &self.skin;
        let Some(b) = s.user_bmp.img() else { return };
        let (x, y) = (self.pic.0 - b.w() / 2, 0);
        // Hovering a place swaps the picture for that place's icon.
        if let Some(m) = self.hover.and_then(|h| self.items.get(h)).filter(|m| m.col == 1 && m.it == It::Main2 && !m.icon.is_empty()) {
            if let Some(i) = startdata::icon(&m.icon, s.user_size) { c.icon(&i, (x + s.user_offset[0]) as f32, (y + s.user_offset[1]) as f32, s.user_size as f32, 1.0); return; }
        }
        if let Some(p) = &self.picture { c.icon(p, (x + s.user_offset[0]) as f32, (y + s.user_offset[1]) as f32, s.user_size as f32, s.user_alpha); }
        stamp(c, b, [0, 0, b.w(), b.h()], x, y);
    }

    fn paint_search(&self, c: &mut Canvas, f: &mut Fonts, m: &MItem, hot: bool) {
        let s = &self.skin;
        let e = self.edit;
        let i = self.it(It::Main);
        let k = s.dpi as f32 / 96.0;
        if s.search_frame {
            let r = R::new((m.r[0] + s.search_pad[0]) as f32, (m.r[1] + s.search_pad[1]) as f32, (m.r[2] - m.r[0] - s.search_pad[0] - s.search_pad[2]) as f32, (m.r[3] - m.r[1] - s.search_pad[1] - s.search_pad[3]) as f32);
            c.rect(r, Fill::Solid(s.search_text_bg));
            c.frame(r, 0.0, Fill::Solid(tone(rgb(0x8E8F8F))), 1.0);
        } else { fill(c, e, s.search_text_bg); }
        let pad = (4.0 * k) as i32;
        let r = R::new((e[0] + pad) as f32, e[1] as f32, (e[2] - e[0] - pad) as f32, (e[3] - e[1]) as f32);
        if self.query.is_empty() {
            f.draw_f(c, if self.win7() { "Search programs and files" } else { "Search" }, r, &s.hint_font, s.search_text[1], Align::Left);
        } else {
            c.bounds = Some(e);
            let w = f.measure_f(&self.query, &i.font).0;
            let off = (w + 3.0 - r.w).max(0.0);
            f.draw_f(c, &self.query, R::new(r.x - off, r.y, w + 8.0, r.h), &i.font, s.search_text[0], Align::Left);
            c.bounds = None;
        }
        if self.caret {
            let w = if self.query.is_empty() { 0.0 } else { f.measure_f(&self.query, &i.font).0 };
            let x = (r.x + w).min(r.x + r.w - 2.0).round() as i32;
            fill(c, [x, e[1] + 2, x + k.floor() as i32, e[3] - 2], s.search_text[0]);
        }
        // Magnifier, or a cross once there is text to clear
        let q = (e[3] - e[1]) as f32;
        let (cx, cy, d) = (e[2] as f32 + q * 0.5, (e[1] + e[3]) as f32 / 2.0, 4.0 * k);
        let col = tone(if hot { rgb(0x1A6FC4) } else { rgb(0x5A7FA8) });
        if self.query.is_empty() {
            c.stroke(tiny_skia::PathBuilder::from_circle(cx + d * 0.25, cy - d * 0.25, d), Fill::Solid(col), 1.6 * k);
            c.line((cx - d * 0.5, cy + d * 0.5), (cx - d * 1.3, cy + d * 1.3), col, 2.2 * k);
        } else {
            c.line((cx - d * 0.8, cy - d * 0.8), (cx + d * 0.8, cy + d * 0.8), col, 1.8 * k);
            c.line((cx + d * 0.8, cy - d * 0.8), (cx - d * 0.8, cy + d * 0.8), col, 1.8 * k);
        }
    }

    fn background(&self, f: &mut Fonts) -> Canvas {
        let s = &self.skin;
        let n = if self.win7() { match self.mode { Mode::Search => 1, Mode::Jump(_) => 2, _ => 0 } } else { 0 };
        let sh = [&s.main, &s.search, &s.jump][n];
        let sb = &s.search_bg[n];
        let (w, h) = (self.w, self.h);
        let mut c = Canvas::new(w, h);
        let solid = s.opacity == Opacity::Solid;
        if solid || sh.bmp.img().is_none() { fill(&mut c, [0, 0, w, h], if let Bmp::Color(k) = sh.bmp { k } else { s.main_bg }); }
        let mut pat = Canvas::new(w, h);
        let mut emb = Canvas::new(w, h);
        let has_pat = s.patterns.iter().any(|p| p.is_some());
        let two = s.kind != Kind::Classic1;
        let split = if !two || self.mode == Mode::Search && self.win7() { w } else if self.win7() { self.w1 } else { self.items.iter().find(|m| m.col == 1).map_or(w, |m| m.r[0] - s.pad2.unwrap_or(s.main.pad)[0]) };
        let search = self.items.iter().find(|m| m.mk == MK::Search).map(|m| m.r);
        let ys = if self.win7() && sum(&sh.y[3..]) > 0 { search.map_or(h, |r| r[1] - sb.pad[1]) } else { h };
        let cap = if sh.x[1] > 0 && !self.win7() { (f.metrics(&s.caption_font).0 + s.caption_pad[0] + s.caption_pad[2]).max(sh.x[0] + sh.x[2]) } else { 0 };
        // Three horizontal bands (caption, first and second column) by one or two vertical ones.
        let blit = |c: &mut Canvas, b: &Bmp, alpha: bool| match b {
            Bmp::Img(b) => for (i, (x0, x1)) in [(0, cap), (cap, split), (split, w)].into_iter().enumerate() {
                let sx = sum(&sh.x[..i * 3]);
                let m = &sh.x[i * 3..i * 3 + 3];
                let whole = sum(&sh.x) == 0;
                if x1 <= x0 || (sum(m) == 0 && !(whole && i == 1)) { continue; }
                for (j, (y0, y1)) in [(0, ys), (ys, h)].into_iter().enumerate() {
                    if y1 <= y0 { continue; }
                    let sy = sum(&sh.y[..j * 3]);
                    let my = &sh.y[j * 3..j * 3 + 3];
                    let src = if whole { [0, 0, b.w(), b.h()] } else { [sx, sy, sx + sum(m), sy + sum(my)] };
                    margins(c, &b.pm, src, [x0, y0, x1, y1], [m[0], my[0], m[2], my[2]], alpha);
                }
            },
            Bmp::Color(k) => fill(c, [0, 0, w, h], *k),
            Bmp::None => {}
        };
        let alpha = solid && sh.bmp.img().is_some_and(|b| b.alpha);
        if sh.bmp.img().is_some() { blit(&mut c, &sh.bmp, alpha); }
        blit(&mut pat, &sh.pattern, false);
        blit(&mut emb, &sh.emblem, false);
        if let (Some(r), true) = (search, self.win7()) {
            let e = self.edit;

            let right = if self.mode == Mode::Search { w - s.search.pad[2] } else if n == 2 { w - s.jump.pad[2] } else { self.w1 - s.main.pad[2] };
            let xs = [r[0] - sb.pad[0], e[0], r[2], right + sb.pad[2]];
            let yy = [r[1] - sb.pad[1], e[1] - 2, e[3] + 2, r[3] + sb.pad[3]];
            let grid = |c: &mut Canvas, b: &Bmp| match b {
                Bmp::Img(b) => for j in 0..3 { for i in 0..3 {
                    let (sx, sy) = (sum(&sb.x[..i * 3]), sum(&sb.y[..j * 3]));
                    let (mx, my) = (&sb.x[i * 3..i * 3 + 3], &sb.y[j * 3..j * 3 + 3]);
                    margins(c, &b.pm, [sx, sy, sx + sum(mx), sy + sum(my)], [xs[i], yy[j], xs[i + 1], yy[j + 1]], [mx[0], my[0], mx[2], my[2]], b.alpha);
                } },
                Bmp::Color(k) => fill(c, [xs[0], yy[0], xs[3], yy[3]], *k),
                Bmp::None => {}
            };
            grid(&mut c, &sb.bmp);
            grid(&mut pat, &sb.pattern);
            grid(&mut emb, &sb.emblem);
        }
        if has_pat { patterns(&mut c, &pat, &s.patterns); }
        if split < w {
            if let Some(b) = s.sep_v.img() {
                margins(&mut c, &b.pm, [0, 0, b.w(), if sum(&s.sep_v_y) > 0 { sum(&s.sep_v_y) } else { b.h() }], [split, s.main.pad[1], split + b.w(), h - s.main.pad[3]], [0, s.sep_v_y[0], 0, s.sep_v_y[2]], true);
            } else if sh.bmp.img().is_none() { fill(&mut c, [split, s.main.pad[1], split + 1, h - s.main.pad[3]], black(0.2)); }
        }
        let masked = !matches!(sh.emblem, Bmp::None) || !matches!(sb.emblem, Bmp::None);
        for (i, e) in s.emblems.iter().enumerate() {
            let mut a = e.h1.as_str();
            if split == w && a.ends_with('2') { a = &e.h2; }
            let v = if e.v == "corner" { "bottom" } else { &e.v };
            if a == "corner" { a = "left"; }
            if a == "none" || v == "none" { continue; }
            let (ew, eh) = (e.bmp.w() + e.pad[0] + e.pad[2], e.bmp.h() + e.pad[1] + e.pad[3]);
            let (x0, x1) = if a.ends_with('1') { (0, split) } else if a.ends_with('2') { (split, w) } else { (0, w) };
            let x = if a.starts_with("left") { x0 } else if a.starts_with("right") { x1 - ew } else { (x0 + x1 - ew) / 2 } + e.pad[0];
            let y = match v { "top" => 0, "bottom" => h - eh, _ => (h - eh) / 2 } + e.pad[1];
            if masked && i < 4 {
                let mut p = e.bmp.pm.clone();
                let ch = [0usize, 1, 2, 3][i];
                for (j, q) in p.data_mut().chunks_exact_mut(4).enumerate() {
                    let (px, py) = (x + j as i32 % e.bmp.w(), y + j as i32 / e.bmp.w());
                    let k = if px < 0 || py < 0 || px >= w || py >= h { 0 } else { emb.pm.data()[((py * w + px) * 4) as usize + ch] as u32 };
                    for t in q { *t = (*t as u32 * k / 255) as u8; }
                }
                margins(&mut c, &p, [0, 0, e.bmp.w(), e.bmp.h()], [x, y, x + e.bmp.w(), y + e.bmp.h()], [0; 4], true);
            } else { stamp(&mut c, &e.bmp, [0, 0, e.bmp.w(), e.bmp.h()], x, y); }
        }
        if s.opacity == Opacity::Region { for q in c.pm.data_mut().chunks_exact_mut(4) { if q[3] > 0 { q[3] = 255; } } }
        if self.win7() && matches!(s.opacity, Opacity::Glass | Opacity::Alpha) { clear_glass(&mut c, s.dpi as f32 / 96.0); }
        if solid { c.frame(R::new(0.0, 0.0, w as f32, h as f32), 0.0, Fill::Solid(tone(rgb(0x808080))), 1.0); }
        darken(&mut c);
        if self.win7() && self.mode == Mode::Programs { fill(&mut c, self.tree, s.programs_bg); }
        if cap > 0 { self.caption(&mut c, f, cap); }
        if !self.win7() { self.classic_user(&mut c, f); }
        c
    }

    fn caption(&self, c: &mut Canvas, f: &mut Fonts, cap: i32) {
        let s = &self.skin;
        let t = if crate::util::is_win11() { "Windows 11" } else { "Windows 10" };
        let len = c.pm.height() as i32;
        let mut h = Canvas::new(len, cap);
        f.draw_f(&mut h, t, R::new((s.caption_pad[3] + 6) as f32, s.caption_pad[0] as f32, len as f32, (cap - s.caption_pad[0] - s.caption_pad[2]) as f32), &s.caption_font, s.caption_color, Align::Left);
        // Rotate a quarter turn anticlockwise so it reads upwards.
        let mut v = Canvas::new(cap, len);
        let (src, dst) = (h.pm.data(), v.pm.data_mut());
        for y in 0..cap { for x in 0..len {
            let (a, b) = (((y * len + x) * 4) as usize, (((len - 1 - x) * cap + y) * 4) as usize);
            dst[b..b + 4].copy_from_slice(&src[a..a + 4]);
        } }
        c.blit(&v.pm, 0.0, 0.0, 1.0);
    }
    fn classic_user(&self, c: &mut Canvas, f: &mut Fonts) {
        let s = &self.skin;
        if s.user_size > 0 {
            let (x, y) = self.pic;
            if let Some(p) = &self.picture { c.icon(p, (x + s.user_offset[0]) as f32, (y + s.user_offset[1]) as f32, s.user_size as f32, s.user_alpha); }
            if let Some(b) = s.user_bmp.img() { stamp(c, b, [0, 0, b.w(), b.h()], x, y); }
        }
        let n = s.name_pos;
        if n != [0; 4] {
            let fix = |v: i32, m: i32| if v < 0 { m + v } else { v };
            let (l, t, r, b) = (fix(n[0], self.w), fix(n[1], self.h), if n[2] <= 0 { self.w + n[2] } else { n[2] }, fix(n[3], self.h));
            let al = if s.name_align.starts_with("left") { Align::Left } else if s.name_align.starts_with("right") { Align::Right } else { Align::Center };
            f.draw_f(c, &self.user, R::new(l as f32, t as f32, (r - l) as f32, (b - t) as f32), &s.user_font, s.user_color, al);
        }
    }

    // -------------------------------------------------------------- cascading menus

    pub fn make_sub(&self, v: &[Entry2], parent: usize, f: &mut Fonts, max_h: i32) -> Sub {
        let s = &self.skin;
        let (i, p) = (self.it(It::Sub), s.sub.pad);
        let b = if s.sub_opacity == Opacity::Solid { 1 } else { 0 };
        let w = v.iter().filter(|e| !e.sep).map(|e| f.measure_f(&e.text, &i.font).0 as i32).max().unwrap_or(0).min(60 * i.avg) + i.ipad[0] + i.ipad[2] + i.icon + i.tpad[0] + i.tpad[2] + i.apad[0] + i.apad[1] + i.arrow_size.0;
        let mut y = p[1] + b;
        let items = v.iter().map(|e| {
            let h = if e.sep { i.sep_h } else { i.h };
            let m = MItem { mk: if e.sep { MK::Sep } else { MK::Item }, arrow: matches!(e.act, Act::Sub(_) | Act::Folder(_)), empty: matches!(e.act, Act::None), r: [p[0] + b, y, p[0] + b + w, y + h], ..self.item(It::Sub, &e.text, &e.icon, e.act.clone(), 0) };
            y += h;
            m
        }).collect();
        let full = y + p[3] + b;
        Sub { items, w: w + p[0] + p[2] + 2 * b, h: full.min(max_h), hover: None, scroll: 0, full, parent }
    }
    pub fn paint_sub(&self, sub: &Sub, child: Option<usize>, f: &mut Fonts) -> Canvas {
        let s = &self.skin;
        let mut c = Canvas::new(sub.w, sub.h);
        let solid = s.sub_opacity == Opacity::Solid;
        let all = [0, 0, sub.w, sub.h];
        if solid || s.sub.bmp.img().is_none() { fill(&mut c, all, s.sub_bg); }
        if let Some(b) = s.sub.bmp.img() {
            let (x, y) = (&s.sub.x[3..6], &s.sub.y[..3]);
            margins(&mut c, &b.pm, if sum(x) > 0 { [0, 0, sum(x), sum(y)] } else { [0, 0, b.w(), b.h()] }, all, [x[0], y[0], x[2], y[2]], solid && b.alpha);
        }
        if s.sub_opacity == Opacity::Region { for q in c.pm.data_mut().chunks_exact_mut(4) { if q[3] > 0 { q[3] = 255; } } }
        darken(&mut c);
        if solid { c.frame(R::new(0.0, 0.0, sub.w as f32, sub.h as f32), 0.0, Fill::Solid(tone(rgb(0x979797))), 1.0); }
        c.bounds = Some([0, s.sub.pad[1], sub.w, sub.h - s.sub.pad[3]]);
        for (n, m) in sub.items.iter().enumerate() {
            let mut m = m.clone();
            m.r[1] -= sub.scroll;
            m.r[3] -= sub.scroll;
            if m.r[3] > 0 && m.r[1] < sub.h { paint_item(&mut c, f, s, &m, sub.hover == Some(n) || child == Some(n), false, false); }
        }
        c
    }

    // -------------------------------------------------------------- input

    pub fn hit(&self, x: i32, y: i32) -> Option<(usize, bool)> {
        let y = y - self.top;
        let n = self.items.iter().position(|m| {
            if !(x >= m.r[0] && x < m.r[2] && y >= m.r[1] && y < m.r[3]) { return false; }
            match m.mk { MK::Sep | MK::Header => false, MK::Tree { .. } => y >= self.tree[1] && y < self.tree[3], _ => !m.empty }
        })?;
        let m = &self.items[n];
        Some((n, m.split && x >= split_x(self.it(m.it), m.r)))
    }
    pub fn set_query(&mut self, q: String, f: &mut Fonts) {
        self.query = q;
        self.subs.clear();
        self.mode = if self.query.trim().is_empty() { Mode::Normal } else { startdata::search_files(&self.query); Mode::Search };
        self.layout(f);
        // The best match is preselected so Enter starts it.
        self.hover = if self.mode == Mode::Search { self.items.iter().position(|m| m.mk == MK::Item && !m.empty) } else { None };
        self.hover_arrow = false;
    }
    /// Move the selection with the keyboard.
    pub fn step(&mut self, d: i32) {
        let ok = |m: &MItem| !matches!(m.mk, MK::Sep | MK::Header | MK::Search) && !m.empty;
        let col = self.hover.map_or(0, |h| self.items[h].col);
        let v: Vec<usize> = (0..self.items.len()).filter(|&i| ok(&self.items[i]) && self.items[i].col == col).collect();
        if v.is_empty() { return; }
        let p = self.hover.and_then(|h| v.iter().position(|&i| i == h));
        let n = match p { Some(p) => (p as i32 + d).rem_euclid(v.len() as i32), None if d > 0 => 0, None => v.len() as i32 - 1 };
        self.hover = Some(v[n as usize]);
        self.hover_arrow = false;
        let r = self.items[v[n as usize]].r;
        if matches!(self.items[v[n as usize]].mk, MK::Tree { .. }) {
            if r[1] < self.tree[1] { self.scroll -= self.tree[1] - r[1]; } else if r[3] > self.tree[3] { self.scroll += r[3] - self.tree[3]; }
        }
    }
    pub fn other_column(&mut self) {
        let Some(h) = self.hover else { return };
        let (c, y) = (self.items[h].col, self.items[h].r[1]);
        self.hover = (0..self.items.len()).filter(|&i| self.items[i].col != c && !matches!(self.items[i].mk, MK::Sep | MK::Header | MK::Search)).min_by_key(|&i| (self.items[i].r[1] - y).abs()).or(self.hover);
    }
}

fn split_x(i: &Item, r: Rect4) -> i32 { r[2] - i.apad[0] - i.apad[1] - 1 - i.arrow_size.0 }

fn patterns(c: &mut Canvas, mask: &Canvas, pats: &[Option<Rc<SkBmp>>]) {
    let w = mask.pm.width() as usize;
    let d = c.pm.data_mut();
    for (n, m) in mask.pm.data().chunks_exact(4).enumerate() {
        let (x, y) = (n % w, n / w);
        let mut o = [0u32; 4];
        for (i, p) in pats.iter().enumerate() {
            let (Some(p), k) = (p, m[i] as u32) else { continue };
            // Masks are drawn opaque, so the fourth channel only counts when a fourth pattern exists.
            if k == 0 { continue; }
            let (pw, ph) = (p.w() as usize, p.h() as usize);
            let q = &p.pm.data()[((y % ph) * pw + x % pw) * 4..][..4];
            for j in 0..4 { o[j] += q[j] as u32 * k; }
        }
        let o = o.map(|v| (v / 255).min(255));
        if o[3] == 0 { continue; }
        for j in 0..4 { d[n * 4 + j] = (o[j] + d[n * 4 + j] as u32 * (255 - o[3]) / 255).min(255) as u8; }
    }
}

pub fn paint_item(c: &mut Canvas, f: &mut Fonts, s: &Skin, m: &MItem, hot: bool, hot_arrow: bool, pressed: bool) {
    let r = m.r;
    let split_kind = match m.it { It::Main if m.split => It::MainSplit, It::Main2 if m.split => It::Main2Split, It::Sub if m.split => It::SubSplit, It::List if m.split => It::ListSplit, k => k };
    let i = &s.items[&split_kind];
    let shutdown = m.mk == MK::Shutdown;
    let sx = split_x(i, r);
    if m.mk == MK::Sep || m.mk == MK::Header {
        let mut x = r[0];
        if !m.text.is_empty() {
            x += i.ipad[0] + i.tpad[0];
            let tw = f.measure_f(&m.text, &i.font).0 as i32;
            f.draw_f(c, &m.text, R::new(x as f32, (r[1] + i.tpad[1]) as f32, (r[2] - x) as f32, (r[3] - r[1] - i.tpad[1] - i.tpad[3]) as f32), &i.font, i.text[0], Align::Left);
            x += tw + i.tpad[2];
        }
        if x >= r[2] { return; }
        let y = (r[1] + r[3] - i.sep_h) / 2;
        match i.sep.img() {
            Some(b) if sum(&i.sep_x) > 0 => margins(c, &b.pm, [0, 0, sum(&i.sep_x), b.h()], [x, y, r[2], y + b.h()], [i.sep_x[0], b.h(), i.sep_x[2], 0], true),
            _ => { let y = (r[1] + r[3]) / 2; let k = i.text[0]; fill(c, [x, y, r[2], y + 1], [k[0], k[1], k[2], 0.22]); }
        }
        return;
    }
    let mut arrow_hot = hot;
    if m.split && (hot || shutdown) {
        let (l, a) = if shutdown { (if hot && !hot_arrow { if pressed { 2 } else { 1 } } else { 0 }, if hot { if pressed && hot_arrow { 2 } else { 1 } } else { 0 }) }
            else { (!hot_arrow as i32, hot_arrow as i32) };
        arrow_hot = a > 0;
        if shutdown && !matches!(i.sel, Bmp::Img(_)) {
            for (q, st) in [([r[0], r[1], sx, r[3]], l), ([sx, r[1], r[2], r[3]], a)] {
                let q = R::new(q[0] as f32, q[1] as f32, (q[2] - q[0]) as f32, (q[3] - q[1]) as f32);
                c.rect(q, Fill::Solid(rgb([0xF0F0F0, 0xE3F0FB, 0xCCE0F2][st as usize])));
                c.frame(q, 0.0, Fill::Solid(tone(rgb(0x808080))), 1.0);
            }
        } else {
            selection(c, i, [r[0], r[1], sx, r[3]], Some((false, l)));
            selection(c, i, [sx, r[1], r[2], r[3]], Some((true, a)));
        }
    } else if hot { selection(c, i, r, None); }
    let col = i.text[if m.empty { 2 } else if hot && !(m.split && hot_arrow) { 1 } else { 0 }];
    let indent = if m.mk != MK::Programs && matches!(m.mk, MK::Tree { .. }) { m.depth * (i.icon + i.ipad[2]) } else { 0 };
    let (ix, iy) = (r[0] + i.ipad[0] + indent, r[1] + i.ipad[1] + i.icon_top);
    let mut tx = r[0] + i.ipad[0] + i.ipad[2] + i.tpad[0] + i.icon + indent;
    if m.mk == MK::Programs {
        let back = m.text == "Back";
        match (if hot { &s.programs_icon_sel } else { &s.programs_icon }).img() {
            Some(b) => { let h = b.h() / 2; stamp(c, b, [0, if back { h } else { 0 }, b.w(), h + if back { h } else { 0 }], ix, iy); tx += b.w() - i.icon; }
            None => {
                let k = s.dpi as f32 / 96.0;
                let (x, y, d) = (r[0] as f32 + i.apad[0] as f32 + 4.0 * k, (r[1] + r[3]) as f32 / 2.0, if back { -1.0 } else { 1.0 });
                c.path(poly(&[(x - 2.0 * k * d, y - 4.0 * k), (x + 2.0 * k * d, y), (x - 2.0 * k * d, y + 4.0 * k)]), Fill::Solid(i.arrow_color[hot as usize]));
                tx = r[0] + i.apad[0] + (14.0 * k) as i32 + i.tpad[0];
            }
        }
    } else if i.icon > 0 {
        if let Some(b) = i.frame.img() {
            let q = [ix - i.foff[0], iy - i.foff[1], ix + i.icon + i.foff[0], iy + i.icon + i.foff[1]];
            margins(c, &b.pm, [0, 0, sum(&i.fx), sum(&i.fy)], q, [i.fx[0], i.fy[0], i.fx[2], i.fy[2]], true);
        }
        if let Some(ic) = startdata::icon(&m.icon, i.icon) {
            let b = c.bounds;
            if let Some(b) = b { c.clip(rrect(R::new(b[0] as f32, b[1] as f32, (b[2] - b[0]) as f32, (b[3] - b[1]) as f32), 0.0)); }
            c.icon(&ic, ix as f32, iy as f32, i.icon as f32, 1.0);
            c.clip = None;
        }
    }
    let ar = if m.arrow { i.apad[0] + i.apad[1] + i.arrow_size.0 } else { 0 };
    let tr = R::new(tx as f32, (r[1] + i.tpad[1]) as f32, (r[2] - ar - i.tpad[2] - tx) as f32, (r[3] - r[1] - i.tpad[1] - i.tpad[3]) as f32);
    if let Some(k) = i.shadow[(hot && !m.empty) as usize] { f.draw_f(c, &m.text, R::new(tr.x + 1.0, tr.y + 1.0, tr.w, tr.h), &i.font, k, Align::Left); }
    f.draw_f(c, &m.text, tr, &i.font, col, Align::Left);
    // As in Windows 7, an arrow marks the programs that have something to show.
    if m.arrow {
        let (aw, ah) = i.arrow_size;
        let (x, y) = (r[2] - i.apad[1] - aw, (r[1] + r[3] - ah) / 2);
        match i.arrow.img() {
            Some(b) => stamp(c, b, [0, if arrow_hot { ah } else { 0 }, aw, ah + if arrow_hot { ah } else { 0 }], x, y),
            None => { let (x, y, w, h) = (x as f32, y as f32, aw as f32, ah as f32); c.path(poly(&[(x, y), (x + w, y + h / 2.0), (x, y + h)]), Fill::Solid(i.arrow_color[arrow_hot as usize])); }
        }
    }
}

pub fn load_skin(cfg: &Config, dpi: i32, fonts: &mut Fonts) -> Option<Rc<Skin>> {
    let kind = match cfg.start { StartStyle::Win7 => Kind::Win7, StartStyle::Classic2 => Kind::Classic2, StartStyle::Classic1 => Kind::Classic1 };
    let name = if kind == Kind::Win7 { &cfg.skin7 } else { &cfg.skin };
    let v = skin::list(kind == Kind::Win7);
    let g = crate::accent::glass(cfg);
    let glass = [g[0], g[1], g[2]];
    let mut order: Vec<_> = v.iter().filter(|x| x.0.eq_ignore_ascii_case(name)).chain(v.iter().filter(|x| x.0 == "Windows Aero")).chain(v.iter()).collect();
    order.dedup();
    order.into_iter().find_map(|(n, p)| Skin::load(p, kind, dpi, &cfg.variation, &|o| cfg.skin_options.get(&format!("{n}/{o}")).cloned(), glass, fonts)).map(|mut s| { s.suit(); Rc::new(s) })
}

/// Skins paint their own tint over the blur, denser than Windows 7 did. Thin it, lay a slanted reflection on the
/// see-through parts, and finish with the dark and light outline of an Aero frame.
fn clear_glass(c: &mut Canvas, k: f32) {
    let (w, h) = (c.pm.width() as usize, c.pm.height() as usize);
    let keep = if look() == 0 { 0.76 } else { 1.0 };
    // Dark text needs a milky glass.
    let pale = if look() == 1 { 0.50 } else { 0.0 };
    for (i, q) in c.pm.data_mut().chunks_exact_mut(4).enumerate() {
        if q[3] == 0 || q[3] == 255 { continue; }
        let d = ((i % w) as f32 + (i / w) as f32 * 0.55) / (w as f32);
        // Two bands of light: a wide soft one and a narrow one beside it, both fading downwards.
        let band = |a: f32, b: f32| if d > a && d < b { ((d - a) / (b - a)).powf(1.5) } else { 0.0 };
        let light = (0.13 * band(0.62, 0.98) + 0.08 * band(1.02, 1.12)) * (1.0 - 0.6 * (i / w) as f32 / h as f32);
        for t in q.iter_mut() { let v = *t as f32 * keep; let v = v + (255.0 - v) * pale; *t = (v + (255.0 - v) * light) as u8; }
    }
    let (r, l) = (R::new(0.0, 0.0, w as f32, h as f32), k.floor().max(1.0));
    c.frame(r, 6.0 * k, Fill::Solid(rgba(0x04182C, 0.70)), l);
    c.frame(r.inset(l), 5.0 * k, Fill::Solid(white(0.42)), l);
}

/// The dark look: whatever is solid and light behind the text becomes dark, glass stays glass.
fn darken(c: &mut Canvas) {
    if look() != 2 { return; }
    for q in c.pm.data_mut().chunks_exact_mut(4) {
        if q[3] < 250 { continue; }
        let k = paper([q[0] as f32 / 255.0, q[1] as f32 / 255.0, q[2] as f32 / 255.0, 1.0]);
        for j in 0..3 { q[j] = ((k[j] * 255.0) as u8).min(q[3]); }
    }
}
