//! How a Finder window is laid out and drawn: the sidebar, the toolbar, and files as icons, a list,
//! columns or a gallery.

use super::window::*;
use super::work::Pictures;
use super::*;
use crate::ctx::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::files::*;
use crate::logic::framing::{lights, Lights, FIRST, LIGHTS};
use crate::logic::text::human_size;
use crate::sys::folder;
use crate::ui::menu::on_accent;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_STYLE};

pub const SIDE: f32 = 204.0;
const PAD: f32 = 7.0;
const BAR: f32 = 52.0;
const FOOT: f32 = 27.0;
const HEAD: f32 = 27.0;
pub const RADIUS: f32 = 18.0;
pub const LIGHT_ROW: f32 = 25.0;
const ROW: f32 = 26.0;
const COL: f32 = 236.0;
const COL_ROW: f32 = 25.0;
/// The details beside the last column.
const DETAIL: f32 = 264.0;
/// The gallery's strip of small pictures.
const STRIP: f32 = 104.0;
const STEP: f32 = 78.0;
const LABEL: Style = Style::new(12.0).medium().center();
const LINE: f32 = 15.5;
const CELL: Style = Style::new(12.5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    #[default]
    Icons,
    List,
    Columns,
    Gallery,
}

impl View {
    pub const ALL: [(View, &'static str, &'static str, Sym); 4] = [
        (View::Icons, "as Icons", "Ctrl+1", Sym::Grid),
        (View::List, "as List", "Ctrl+2", Sym::List),
        (View::Columns, "as Columns", "Ctrl+3", Sym::Columns),
        (View::Gallery, "as Gallery", "Ctrl+4", Sym::Gallery),
    ];
}

impl FileWindow {
    // ---- Where things are ----

    fn sheet(&self) -> Rect {
        let (w, h) = self.win.size();
        rect(SIDE, PAD, w - SIDE - PAD, h - PAD * 2.0)
    }

    /// The part that scrolls.
    pub fn contents(&self) -> Rect {
        let s = self.sheet();
        let top = BAR + if self.view == View::List { HEAD } else { 0.0 };
        rect(s.x, s.y + top, s.w, (s.h - top - FOOT).max(0.0))
    }

    pub fn grid(&self) -> Cells {
        Cells::fit(self.contents().w, self.icon.max(64.0) + 46.0, self.icon + 52.0, 12.0)
    }

    fn count(&self, c: usize) -> usize {
        self.cols[c].files.len()
    }

    /// Height of everything in a column.
    fn tall(&self, c: usize) -> f32 {
        let n = self.count(c);
        match self.view {
            View::Icons => self.grid().height(n),
            View::List => n as f32 * ROW + 10.0,
            View::Columns => n as f32 * COL_ROW + 12.0,
            View::Gallery => 0.0,
        }
    }

    fn col_x(&self, c: usize) -> f32 {
        self.contents().x + c as f32 * COL - self.slide.value
    }

    pub fn file_rect(&self, c: usize, i: usize) -> Rect {
        let (v, s) = (self.contents(), self.cols[c].scroll.value);
        match self.view {
            View::Icons => self.grid().cell(i).offset(v.x, v.y - s),
            View::List => rect(v.x + 8.0, v.y + 5.0 + i as f32 * ROW - s, v.w - 16.0, ROW),
            View::Columns => rect(self.col_x(c) + 6.0, v.y + 6.0 + i as f32 * COL_ROW - s, COL - 12.0, COL_ROW),
            View::Gallery => rect(v.x + 14.0 + i as f32 * STEP - self.slide.value, v.bottom() - STRIP + 12.0, STEP, STEP),
        }
    }

    /// Files at least partly in view.
    fn in_view(&self, c: usize) -> std::ops::Range<usize> {
        let (v, s, n) = (self.contents(), self.cols[c].scroll.value, self.count(c));
        let rows = |h: f32| ((s / h) as usize).min(n)..(((s + v.h) / h).ceil() as usize + 1).min(n);
        match self.view {
            View::Icons => self.grid().within(s, s + v.h, n),
            View::List => rows(ROW),
            View::Columns => rows(COL_ROW),
            View::Gallery => ((self.slide.value / STEP) as usize).min(n)..(((self.slide.value + v.w) / STEP).ceil() as usize + 1).min(n),
        }
    }

    /// The picture's place within an icon's cell.
    fn icon_rect(&self, cell: Rect) -> Rect {
        rect(cell.cx() - self.icon * 0.5, cell.y + 6.0, self.icon, self.icon)
    }

    fn label_rect(&self, cell: Rect) -> Rect {
        rect(cell.x + 2.0, cell.y + self.icon + 10.0, cell.w - 4.0, LINE * 2.0 + 2.0)
    }

    /// The part of a file to take hold of: its picture, or the start of its line.
    pub fn grip(&self, i: usize) -> Rect {
        let r = self.file_rect(self.at, i);
        match self.view {
            View::Icons => self.icon_rect(r),
            View::List | View::Columns => rect(r.x + 8.0, r.y, 90.0, r.h),
            View::Gallery => r,
        }
    }

    pub fn in_label(&self, c: usize, i: usize, x: f32, y: f32) -> bool {
        let r = self.file_rect(c, i);
        match self.view {
            View::Icons => self.label_rect(r).contains(x, y),
            View::List => x > r.x + 30.0 && x < r.x + 260.0 && r.contains(x, y),
            View::Columns => x > r.x + 26.0 && r.contains(x, y),
            View::Gallery => false,
        }
    }

    pub fn column_at(&self, x: f32) -> Option<usize> {
        if self.view != View::Columns {
            return Some(self.at);
        }
        let i = (x - self.col_x(0)) / COL;
        (i >= 0.0 && (i as usize) < self.cols.len()).then_some(i as usize)
    }

    pub fn file_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if !self.contents().contains(x, y) {
            return None;
        }
        let c = self.column_at(x)?;
        let i = self.in_view(c).find(|i| self.file_rect(c, *i).contains(x, y))?;
        if self.view == View::Icons {
            // The space around an icon is background, for drawing a box from.
            let r = self.file_rect(c, i);
            let (a, b) = (self.icon_rect(r).inset(-5.0, -5.0), self.label_rect(r));
            if !a.contains(x, y) && !b.inset(6.0, 0.0).contains(x, y) {
                return None;
            }
        }
        Some((c, i))
    }

    /// A point in the window as a place in the contents, wherever they are scrolled to.
    pub fn inside(&self, x: f32, y: f32) -> (f32, f32) {
        let v = self.contents();
        (x - v.x, y - v.y + self.col().scroll.value)
    }

    pub fn files_in(&self, area: Rect) -> Vec<usize> {
        let (v, s) = (self.contents(), self.col().scroll.value);
        let hit = |r: Rect| r.x < area.right() && area.x < r.right() && r.y < area.bottom() && area.y < r.bottom();
        let n = self.count(self.at);
        let near = match self.view {
            View::Icons => self.grid().within(area.y, area.bottom(), n),
            _ => ((area.y / ROW - 1.0).max(0.0) as usize).min(n)..((area.bottom() / ROW + 1.0) as usize).min(n),
        };
        near.filter(|i| {
            let r = self.file_rect(self.at, *i).offset(-v.x, s - v.y);
            if self.view == View::Icons {
                hit(self.icon_rect(r)) || hit(self.label_rect(r).inset(8.0, 0.0))
            } else {
                hit(r)
            }
        })
        .collect()
    }

    /// How many files a press of Page Down passes.
    pub fn page(&self) -> i32 {
        let h = self.contents().h;
        let n = match self.view {
            View::Icons => (h / self.grid().h).floor().max(1.0) * self.grid().cols as f32,
            View::List => h / ROW - 1.0,
            View::Columns => h / COL_ROW - 1.0,
            View::Gallery => self.contents().w / STEP - 1.0,
        };
        n.max(1.0) as i32
    }

    // ---- Scrolling ----

    fn slide_room(&self) -> f32 {
        let w = match self.view {
            View::Columns => self.cols.len() as f32 * COL + if self.detail().is_some() { DETAIL } else { 0.0 },
            View::Gallery => self.count(self.at) as f32 * STEP + 28.0,
            _ => 0.0,
        };
        (w - self.contents().w).max(0.0)
    }

    pub fn clamp(&mut self) {
        let (h, room) = (self.contents().h, self.slide_room());
        for c in 0..self.cols.len() {
            let most = (self.tall(c) - h).max(0.0);
            let s = &mut self.cols[c].scroll;
            if s.target > most || s.target < 0.0 {
                s.snap(s.target.clamp(0.0, most));
            }
        }
        if self.slide.target > room {
            self.slide.snap(room);
        }
    }

    pub fn wheel(&mut self, cx: &Ctx, d: f32, x: f32, sideways: bool) {
        if self.view == View::Gallery || self.view == View::Columns && sideways {
            let room = self.slide_room();
            self.slide.go((self.slide.target - d * STEP * 2.0).clamp(0.0, room), cx.calm);
            return;
        }
        let c = self.column_at(x).unwrap_or(self.at);
        let most = (self.tall(c) - self.contents().h).max(0.0);
        let s = &mut self.cols[c].scroll;
        s.go((s.target - d * 96.0).clamp(0.0, most), cx.calm);
    }

    pub fn reveal(&mut self, cx: &Ctx, i: usize) {
        if self.view == View::Gallery {
            let to = (i as f32 + 0.5) * STEP + 14.0 - self.contents().w * 0.5;
            let room = self.slide_room();
            self.slide.go(to.clamp(0.0, room), cx.calm);
            return;
        }
        let v = self.contents();
        let (top, h) = {
            let r = self.file_rect(self.at, i);
            (r.y - v.y + self.col().scroll.value, r.h)
        };
        let most = (self.tall(self.at) - v.h).max(0.0);
        let s = &mut self.cols[self.at].scroll;
        let to = s.target.min(top - 6.0).max(top + h + 6.0 - v.h);
        s.go(to.clamp(0.0, most), cx.calm);
    }

    /// Slide along until the newest column can be seen.
    pub fn show_columns(&mut self, cx: &Ctx) {
        let room = self.slide_room();
        self.slide.go(room, cx.calm);
    }

    fn thumb(&self, c: usize) -> Option<Rect> {
        let (v, tall) = (self.contents(), self.tall(c));
        if tall <= v.h + 1.0 || v.h < 40.0 {
            return None;
        }
        let h = (v.h * v.h / tall).max(34.0);
        let y = v.y + 3.0 + (v.h - 6.0 - h) * (self.cols[c].scroll.value / (tall - v.h)).clamp(0.0, 1.0);
        let right = if self.view == View::Columns { self.col_x(c) + COL - 2.0 } else { v.right() - 2.0 };
        Some(rect(right - 9.0, y, 9.0, h))
    }

    pub fn drag_thumb(&mut self, c: usize, _x: f32, top: f32) {
        let Some(t) = self.thumb(c) else { return };
        let (v, tall) = (self.contents(), self.tall(c));
        let p = ((top - v.y - 3.0) / (v.h - 6.0 - t.h)).clamp(0.0, 1.0);
        self.cols[c].scroll.snap(p * (tall - v.h));
    }

    /// Where the window can be picked up: the gaps between things along the top.
    pub fn handles(&self) -> Vec<Rect> {
        let (s, w) = (self.sheet(), self.win.size().0);
        let top = self.side_top();
        let mut v = match self.capped {
            true => vec![rect(0.0, 0.0, SIDE, top)],
            false => vec![rect(FIRST + LIGHTS.0, 0.0, SIDE - FIRST - LIGHTS.0, top - 6.0), rect(0.0, top - 6.0, SIDE, 6.0)],
        };
        let mut x = SIDE;
        let mut row: Vec<Rect> = self.hits.iter().map(|h| h.1).filter(|r| r.x > SIDE && r.bottom() < s.y + BAR).collect();
        row.sort_by(|a, b| a.x.total_cmp(&b.x));
        for r in row.into_iter().chain([rect(w, 0.0, 0.0, 0.0)]) {
            if r.x > x {
                v.push(rect(x, 0.0, r.x - x, s.y + BAR));
            }
            x = x.max(r.right());
        }
        v
    }

    /// The file whose details go beside the last column.
    fn detail(&self) -> Option<&Entry> {
        self.single().filter(|e| self.view == View::Columns && self.at + 1 == self.cols.len() && !e.is_place())
    }

    // ---- Drawing ----

    pub fn draw(&mut self, cx: &mut Ctx, sh: &mut Shared) {
        self.icon = sh.prefs.icon;
        let m = cx.monitor_at(self.win.rect.l + self.win.rect.w() / 2, self.win.rect.t + self.win.rect.h() / 2);
        if self.plate.as_ref().is_none_or(|p| p.region != m.rect) {
            self.plate = cx.back.small.get(&m.handle).and_then(|px| {
                let p = Plate::scaled(&cx.gpu, m.rect, px.w, px.h, 7.0 * self.win.scale).ok()?;
                p.upload(&cx.gpu, &px.data);
                Some(p)
            });
        }
        let (w, h) = self.win.size();
        let radius = if self.zoomed { 0.1 } else { RADIUS };
        cx.glass(&self.win, self.plate.as_ref(), &[Shape::new(rect(0.0, 0.0, w, h), radius)], |l| {
            l.amount = l.amount.max(0.46);
            l.frost = 1.0;
            // The shadow is a window of its own.
            (l.shadow, l.outline) = (0.0, 0.0);
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let mut c = s.canvas(&gpu);
        let (paper, ink) = if cx.dark { (hex(0x1d1e22), Color::WHITE) } else { (Color::WHITE, hex(0x17181c)) };
        let mut hits = vec![];
        self.draw_sidebar(cx, sh, &mut c, &mut hits);
        let sheet = self.sheet();
        c.fill_round(sheet, 13.0, paper);
        c.stroke_round(sheet, 13.0, 1.0 / c.scale(), ink.alpha(0.07));
        self.draw_bar(cx, sh, &mut c, ink, &mut hits);
        let v = self.contents();
        c.push_clip(v);
        match self.view {
            View::Icons => self.draw_icons(cx, sh, &mut c, ink, paper),
            View::List => self.draw_list(cx, sh, &mut c, ink, paper),
            View::Columns => self.draw_columns(cx, sh, &mut c, ink, paper),
            View::Gallery => self.draw_gallery(cx, sh, &mut c, ink),
        }
        if let Some((a, b)) = self.marquee {
            let o = (v.x, v.y - self.col().scroll.value);
            let r = rect(a.0.min(b.0) + o.0, a.1.min(b.1) + o.1, (a.0 - b.0).abs(), (a.1 - b.1).abs());
            c.fill(r, cx.accent.alpha(0.14));
            c.stroke_round(r, 2.0, 1.0, cx.accent.alpha(0.55));
        }
        for i in 0..self.cols.len() {
            if let Some(t) = self.thumb(i) {
                let on = self.hover == Some(Hit::Thumb(i));
                c.fill_round(t.inset(if on { 1.0 } else { 2.5 }, 0.0), 4.0, ink.alpha(if on { 0.34 } else { 0.20 }));
                hits.push((Hit::Thumb(i), t.inset(-3.0, 0.0)));
            }
        }
        c.pop_clip();
        if self.view == View::List {
            self.draw_head(cx, sh, &c, ink, &mut hits);
        }
        if self.drop_on.as_deref() == Some(self.place()) {
            c.stroke_round(v.inset(3.0, 3.0), 10.0, 2.0, cx.accent.alpha(0.8));
        }
        self.draw_foot(&c, ink, &mut hits);
        let _ = c.end();
        let _ = s.present(&gpu);
        self.hits = hits;
    }

    fn draw_sidebar(&self, cx: &Ctx, sh: &Shared, c: &mut Canvas, hits: &mut Vec<(Hit, Rect)>) {
        let luma = self.plate.as_ref().map_or(if cx.dark { 0.15 } else { 0.85 }, |p| p.luma.get());
        let ink = cx.ink(luma).fade(if self.active { 1.0 } else { 0.72 });
        let able = unsafe { GetWindowLongPtrW(self.win.hwnd, GWL_STYLE) } != 0;
        let look = Lights {
            active: self.active,
            hover: self.near,
            pressed: match self.hover {
                Some(Hit::Light(b)) if self.pressing() => Some(b),
                _ => None,
            },
            able: [able; 3],
            dark: cx.dark,
        };
        if !self.capped {
            if let Ok(b) = image::to_bitmap(&lights(&look, c.scale()), c.gpu) {
                c.bitmap(&b, rect(FIRST - LIGHTS.1 * 0.5, LIGHT_ROW - LIGHTS.1 * 0.5, LIGHTS.0, LIGHTS.1).snap(c.scale()), 1.0);
            }
        }
        let (h, top) = (self.win.size().1, self.side_top());
        c.push_clip(rect(0.0, top - 2.0, SIDE, h - top - 6.0));
        let mut y = top + 2.0 - self.side_scroll.min(self.side_room(sh));
        let here = self.place();
        for (title, list, up) in [("Favorites", &sh.favorites, true), ("Locations", &sh.locations, false)] {
            if list.is_empty() {
                continue;
            }
            c.text(title, rect(18.0, y, SIDE - 36.0, 22.0), Style::new(11.0).semi(), ink.alpha(0.50));
            y += 23.0;
            for (i, p) in list.iter().enumerate() {
                let r = rect(9.0, y, SIDE - 18.0, 28.0);
                let hit = if up { Hit::Favorite(i) } else { Hit::Location(i) };
                let (on, over) = (p.path.eq_ignore_ascii_case(here), self.hover == Some(hit));
                if self.drop_on.as_deref() == Some(p.path.as_str()) && folder::is_path(&p.path) && !on {
                    c.fill_round(r, 8.0, cx.accent.alpha(0.55));
                } else if on || over {
                    c.fill_round(r, 8.0, ink.alpha(if on { 0.13 } else { 0.06 }));
                }
                // The accent keeps its colour on glass only if it stands out there.
                let tint = if (cx.accent.luma() - luma).abs() > 0.30 { cx.accent } else { ink.alpha(0.78) };
                c.symbol(p.sym, rect(r.x + 9.0, r.cy() - 8.5, 17.0, 17.0), tint);
                let room = r.w - 40.0 - if p.eject { 22.0 } else { 0.0 };
                c.text(&p.name, rect(r.x + 33.0, r.y, room, r.h), Style::new(13.0).medium(), ink.alpha(0.92));
                hits.push((hit, r));
                if p.eject {
                    let e = rect(r.right() - 27.0, r.cy() - 10.0, 20.0, 20.0);
                    let lit = self.hover == Some(Hit::Eject(i));
                    if lit {
                        c.fill_round(e, 6.0, ink.alpha(0.14));
                    }
                    c.symbol(Sym::Eject, e.inset(4.0, 4.0), ink.alpha(if lit { 0.95 } else { 0.55 }));
                    hits.push((Hit::Eject(i), e));
                }
                y += 29.0;
            }
            y += 12.0;
        }
        c.pop_clip();
        // Rows scrolled under the window's buttons must not catch their clicks.
        hits.retain(|h| h.1.y >= top - 6.0);
    }

    /// Where the sidebar's list begins: below the window's buttons, if they are in here.
    fn side_top(&self) -> f32 {
        if self.capped {
            12.0
        } else {
            50.0
        }
    }

    fn side_room(&self, sh: &Shared) -> f32 {
        let n = sh.favorites.len() + sh.locations.len();
        (self.side_top() + n as f32 * 29.0 + 82.0 - self.win.size().1).max(0.0)
    }

    fn draw_bar(&self, cx: &Ctx, sh: &Shared, c: &mut Canvas, ink: Color, hits: &mut Vec<(Hit, Rect)>) {
        let s = self.sheet();
        let mid = s.y + BAR * 0.5;
        let hover = self.hover;
        let lit = |h: Hit| hover == Some(h);
        // Going back and forth.
        let nav = rect(s.x + 12.0, mid - 15.0, 64.0, 30.0);
        c.fill_round(nav, 15.0, ink.alpha(0.055));
        let (back, ahead) = self.can();
        for (i, (h, sym, can)) in [(Hit::Back, Sym::Left, back), (Hit::Ahead, Sym::Right, ahead)].into_iter().enumerate() {
            let r = rect(nav.x + i as f32 * 32.0, nav.y, 32.0, 30.0);
            if lit(h) && can {
                c.fill_round(r.inset(2.0, 2.0), 13.0, ink.alpha(0.08));
            }
            c.symbol_w(sym, Rect::from_center(r.cx(), r.cy(), 15.0, 15.0), ink.alpha(if can { 0.82 } else { 0.26 }), 1.25);
            hits.push((h, r));
        }
        // From the right: searching, actions, order, view.
        let mut x = s.right() - 12.0;
        let calm = ink.alpha(0.055);
        match &self.search {
            Some(f) => {
                let w = 214.0f32.min(s.w * 0.4);
                x -= w;
                let r = rect(x, mid - 15.0, w, 30.0);
                c.fill_round(r, 15.0, calm);
                c.stroke_round(r, 15.0, 1.5, cx.accent.alpha(if self.active { 0.85 } else { 0.3 }));
                c.symbol(Sym::Search, rect(r.x + 10.0, r.cy() - 7.5, 15.0, 15.0), ink.alpha(0.55));
                f.draw(cx, c, rect(r.x + 32.0, r.y, r.w - 60.0, r.h), Style::new(13.0), ink, "Search");
                hits.push((Hit::Search, r));
                let q = Rect::from_center(r.right() - 16.0, r.cy(), 16.0, 16.0);
                c.circle(q.cx(), q.cy(), 7.5, ink.alpha(if lit(Hit::Clear) { 0.42 } else { 0.26 }));
                c.symbol_w(Sym::Close, q.inset(3.8, 3.8), if cx.dark { hex(0x1d1e22) } else { Color::WHITE }, 2.0);
                hits.push((Hit::Clear, q.inset(-4.0, -4.0)));
            }
            None => {
                x -= 32.0;
                button(c, rect(x, mid - 15.0, 32.0, 30.0), Sym::Search, lit(Hit::Search), ink, calm);
                hits.push((Hit::Search, rect(x, mid - 15.0, 32.0, 30.0)));
            }
        }
        for (h, sym) in [(Hit::More, Sym::More), (Hit::Sort, Sym::Sort)] {
            x -= 40.0;
            button(c, rect(x, mid - 15.0, 32.0, 30.0), sym, lit(h), ink, calm);
            hits.push((h, rect(x, mid - 15.0, 32.0, 30.0)));
        }
        let wide = s.w > 470.0;
        if wide {
            x -= 8.0 + 132.0;
            let all = rect(x, mid - 15.0, 132.0, 30.0);
            c.fill_round(all, 15.0, calm);
            for (i, (v, _, _, sym)) in View::ALL.into_iter().enumerate() {
                let r = rect(all.x + i as f32 * 33.0, all.y, 33.0, 30.0);
                let on = self.view == v;
                if on || lit(Hit::View(v)) {
                    let face = if on {
                        if cx.dark {
                            Color::WHITE.alpha(0.20)
                        } else {
                            Color::BLACK.alpha(0.11)
                        }
                    } else {
                        ink.alpha(0.05)
                    };
                    c.fill_round(r.inset(2.5, 2.5), 12.5, face);
                }
                c.symbol(sym, Rect::from_center(r.cx(), r.cy(), 16.0, 16.0), ink.alpha(if on { 0.95 } else { 0.62 }));
                hits.push((Hit::View(v), r));
            }
        }
        let title = match &self.search {
            Some(f) if self.finding() => format!("Searching “{}”", f.text.trim()),
            _ => self.col().title.clone(),
        };
        let left = nav.right() + 14.0;
        c.text(
            &title,
            rect(left, s.y, (x - left - 12.0).max(0.0), BAR),
            Style::new(15.0).semi(),
            ink.alpha(if self.active { 0.92 } else { 0.5 }),
        );
        let _ = sh;
    }

    fn message(&self, c: &Canvas, ink: Color, area: Rect, i: usize) {
        let col = &self.cols[i];
        let text = match &col.error {
            Some(e) => e.as_str(),
            None if !col.files.is_empty() => return,
            None if col.loading => "Loading…",
            None if self.finding() => "No matches",
            None if col.place == folder::BIN => "Trash is empty",
            None => "Nothing here yet",
        };
        c.text(text, rect(area.x + 20.0, area.y + area.h * 0.42, area.w - 40.0, 48.0), Style::new(13.0).center(), ink.alpha(0.42));
    }

    /// How a picked file is marked. Grey when the keyboard is somewhere else.
    fn mark(&self, cx: &Ctx, ink: Color, c: usize) -> (Color, Color) {
        if self.active && c == self.at {
            (cx.accent, on_accent(cx.accent))
        } else {
            (ink.alpha(0.13), ink)
        }
    }

    fn draw_icons(&self, cx: &mut Ctx, sh: &mut Shared, c: &mut Canvas, ink: Color, paper: Color) {
        let v = self.contents();
        self.message(c, ink, v, 0);
        let mut labels = self.labels.borrow_mut();
        for i in self.in_view(0) {
            let cell = self.file_rect(0, i);
            let e = &self.cols[0].files[i];
            let (r, l) = (self.icon_rect(cell), self.label_rect(cell));
            let on = self.cols[0].picks.has(i);
            let over = self.drop_on.as_deref() == Some(e.path.as_str());
            if on || over {
                c.fill_round(r.inset(-5.0, -5.0), 9.0, if over { cx.accent.alpha(0.35) } else { ink.alpha(0.10) });
            }
            picture(c, sh, e, r, ink);
            if self.renaming(0, i) {
                self.draw_rename(cx, c, rect(l.x - 6.0, l.y - 1.0, l.w + 12.0, 22.0), LABEL, ink, paper, true);
                continue;
            }
            let (a, b) = labels.entry(e.name.clone()).or_insert_with(|| two_lines(&e.name, |s| c.measure(s, LABEL, 4000.0).0 <= l.w - 8.0));
            let (fill, text) = self.mark(cx, ink, 0);
            for (n, s) in [&*a, &*b].into_iter().filter(|s| !s.is_empty()).enumerate() {
                let q = rect(l.x, l.y + n as f32 * LINE, l.w, LINE);
                if on {
                    let w = c.measure(s, LABEL, 4000.0).0 + 10.0;
                    c.fill_round(Rect::from_center(q.cx(), q.cy(), w, LINE + 1.0), 4.5, fill);
                }
                c.text(s, q, LABEL, if on { text } else { ink.alpha(if e.hidden { 0.5 } else { 0.92 }) });
            }
        }
    }

    /// Left edge and width of each column of the list.
    fn heads(&self) -> Vec<(SortBy, &'static str, f32, f32)> {
        let v = self.contents();
        let (l, w) = (v.x + 16.0, v.w - 32.0);
        let mut rest = vec![];
        if w > 360.0 {
            rest.push((SortBy::Date, "Date Modified", 178.0));
        }
        if w > 470.0 {
            rest.push((SortBy::Size, "Size", 82.0));
        }
        if w > 620.0 {
            rest.push((SortBy::Kind, "Kind", 150.0));
        }
        let name = w - rest.iter().map(|r| r.2).sum::<f32>();
        let mut out = vec![(SortBy::Name, "Name", l, name)];
        let mut x = l + name;
        for (s, n, w) in rest {
            out.push((s, n, x, w));
            x += w;
        }
        out
    }

    fn draw_head(&self, _cx: &Ctx, sh: &Shared, c: &Canvas, ink: Color, hits: &mut Vec<(Hit, Rect)>) {
        let v = self.contents();
        let y = v.y - HEAD;
        for (i, (s, n, x, w)) in self.heads().into_iter().enumerate() {
            let r = rect(x, y, w, HEAD);
            let on = sh.prefs.sort == s;
            if i > 0 {
                c.fill(rect(x - 8.0, y + 7.0, 1.0, HEAD - 14.0).snap(c.scale()), ink.alpha(0.12));
            }
            let st = if on { Style::new(11.5).semi() } else { Style::new(11.5).medium() };
            c.text(n, rect(x, y, w - 24.0, HEAD), st, ink.alpha(if on { 0.85 } else { 0.55 }));
            if on {
                // Names count up, and everything else counts down, until turned around.
                let up = (s == SortBy::Name || s == SortBy::Kind) != sh.prefs.down;
                let sym = if up { Sym::Up } else { Sym::Down };
                c.symbol_w(sym, rect(r.right() - 24.0, r.cy() - 5.0, 10.0, 10.0), ink.alpha(0.6), 1.5);
            }
            hits.push((Hit::Header(s), r));
        }
        c.fill(rect(v.x + 10.0, v.y - 1.0, v.w - 20.0, 1.0).snap(c.scale()), ink.alpha(0.09));
    }

    fn draw_list(&self, cx: &mut Ctx, sh: &mut Shared, c: &mut Canvas, ink: Color, paper: Color) {
        let v = self.contents();
        self.message(c, ink, v, 0);
        let (heads, now) = (self.heads(), folder::now_seconds());
        for i in self.in_view(0) {
            let (r, e) = (self.file_rect(0, i), &self.cols[0].files[i]);
            let on = self.cols[0].picks.has(i);
            let over = self.drop_on.as_deref() == Some(e.path.as_str());
            let (fill, text) = self.mark(cx, ink, 0);
            if on || over {
                // Neighbours that are both picked run together.
                let (above, below) = (i > 0 && self.cols[0].picks.has(i - 1), self.cols[0].picks.has(i + 1));
                let face = if over { cx.accent.alpha(0.35) } else { fill };
                c.fill_round(r, 7.0, face);
                if above && on {
                    c.fill(rect(r.x, r.y, r.w, 8.0), face);
                }
                if below && on {
                    c.fill(rect(r.x, r.bottom() - 8.0, r.w, 8.0), face);
                }
            } else if i % 2 == 1 {
                c.fill_round(r, 7.0, ink.alpha(0.028));
            }
            let text = if on { text } else { ink };
            let dim = if on { text.fade(0.85) } else { ink.alpha(0.55) };
            picture(c, sh, e, rect(r.x + 7.0, r.cy() - 9.5, 19.0, 19.0), ink);
            for (s, _, x, w) in &heads {
                let q = rect(*x, r.y, w - 18.0, r.h);
                match s {
                    SortBy::Name if self.renaming(0, i) => {
                        self.draw_rename(cx, c, rect(r.x + 27.0, r.y + 2.0, (w - 24.0).min(420.0), r.h - 4.0), CELL, ink, paper, false)
                    }
                    SortBy::Name => {
                        let q = rect(r.x + 33.0, r.y, x + w - r.x - 46.0, r.h);
                        c.text(&e.name, q, CELL.medium(), if e.hidden { text.fade(0.55) } else { text });
                    }
                    SortBy::Date => c.text(&e.changed.map_or("--".into(), |t| when(t, now)), q, CELL.tabular(), dim),
                    SortBy::Size => c.text(&size_of(e), q, CELL.right().tabular(), dim),
                    SortBy::Kind => c.text(&e.kind, rect(q.x, q.y, *w - 4.0, q.h), CELL, dim),
                }
            }
        }
    }

    fn draw_columns(&self, cx: &mut Ctx, sh: &mut Shared, c: &mut Canvas, ink: Color, paper: Color) {
        let v = self.contents();
        for n in 0..self.cols.len() {
            let x = self.col_x(n);
            if x > v.right() || x + COL < v.x {
                continue;
            }
            self.message(c, ink, rect(x, v.y, COL, v.h), n);
            c.fill(rect(x + COL - 1.0, v.y, 1.0, v.h).snap(c.scale()), ink.alpha(0.08));
            c.push_clip(rect(x, v.y, COL, v.h));
            for i in self.in_view(n) {
                let (r, e) = (self.file_rect(n, i), &self.cols[n].files[i]);
                let on = self.cols[n].picks.has(i);
                let over = self.drop_on.as_deref() == Some(e.path.as_str());
                let (fill, text) = self.mark(cx, ink, n);
                if on || over {
                    c.fill_round(r, 6.5, if over { cx.accent.alpha(0.35) } else { fill });
                }
                let text = if on { text } else { ink };
                picture(c, sh, e, rect(r.x + 5.0, r.cy() - 9.0, 18.0, 18.0), ink);
                if self.renaming(n, i) {
                    self.draw_rename(cx, c, rect(r.x + 24.0, r.y + 1.0, r.w - 28.0, r.h - 2.0), CELL, ink, paper, false);
                    continue;
                }
                c.text(&e.name, rect(r.x + 29.0, r.y, r.w - 48.0, r.h), CELL.medium(), if e.hidden { text.fade(0.55) } else { text });
                if e.is_place() {
                    c.symbol_w(Sym::Right, rect(r.right() - 15.0, r.cy() - 5.0, 10.0, 10.0), text.fade(0.5), 1.5);
                }
            }
            c.pop_clip();
        }
        if let Some(e) = self.detail().cloned() {
            let x = self.col_x(self.cols.len());
            self.draw_detail(sh, c, &e, rect(x, v.y, DETAIL.max(v.right() - x), v.h), ink);
        }
    }

    fn draw_detail(&self, sh: &mut Shared, c: &Canvas, e: &Entry, a: Rect, ink: Color) {
        let big = (a.h * 0.46).min(a.w - 60.0).clamp(64.0, 230.0);
        let r = Rect::from_center(a.cx(), a.y + 22.0 + big * 0.5, big, big);
        picture(c, sh, e, r, ink);
        let (x, w) = (a.x + 22.0, a.w - 44.0);
        let mut y = r.bottom() + 12.0;
        let h = c.measure(&e.name, Style::new(14.0).semi().center().wrapped(), w).1.min(60.0);
        c.text(&e.name, rect(x, y, w, h), Style::new(14.0).semi().center().wrapped(), ink.alpha(0.92));
        y += h + 4.0;
        c.text(&[e.kind.clone(), size_of(e)].join("  ·  "), rect(x, y, w, 18.0), Style::new(12.0).center(), ink.alpha(0.5));
        y += 32.0;
        let now = folder::now_seconds();
        for (k, t) in [("Modified", e.changed.map(|t| when(t, now))), ("Where", parent(&e.path).map(str::to_string))] {
            if let Some(t) = t {
                c.text(k, rect(x, y, 70.0, 20.0), Style::new(11.5), ink.alpha(0.45));
                c.text(&t, rect(x + 64.0, y, w - 64.0, 20.0), Style::new(11.5).right(), ink.alpha(0.8));
                c.fill(rect(x, y + 22.0, w, 1.0).snap(c.scale()), ink.alpha(0.07));
                y += 26.0;
            }
        }
    }

    fn draw_gallery(&self, cx: &mut Ctx, sh: &mut Shared, c: &mut Canvas, ink: Color) {
        let v = self.contents();
        self.message(c, ink, rect(v.x, v.y, v.w, v.h - STRIP), 0);
        if let Some(e) = self.col().picks.at.and_then(|i| self.cols[0].files.get(i)).cloned() {
            let side = if v.w > 640.0 { 230.0 } else { 0.0 };
            let a = rect(v.x, v.y, v.w - side, v.h - STRIP);
            let big = (a.h - 52.0).min(a.w - 60.0).clamp(60.0, 620.0);
            picture(c, sh, &e, Rect::from_center(a.cx(), a.cy(), big, big), ink);
            if side > 0.0 {
                c.fill(rect(a.right(), v.y + 10.0, 1.0, a.h - 20.0).snap(c.scale()), ink.alpha(0.08));
                let (x, w, now) = (a.right() + 18.0, side - 34.0, folder::now_seconds());
                let st = Style::new(14.0).semi().wrapped();
                let h = c.measure(&e.name, st, w).1.min(80.0);
                c.text(&e.name, rect(x, v.y + 24.0, w, h), st, ink.alpha(0.92));
                let mut y = v.y + 32.0 + h;
                for t in [e.kind.clone(), size_of(&e), e.changed.map_or(String::new(), |t| when(t, now))] {
                    c.text(&t, rect(x, y, w, 20.0), Style::new(12.0), ink.alpha(0.52));
                    y += 21.0;
                }
            }
        }
        let y = v.bottom() - STRIP;
        c.fill(rect(v.x + 10.0, y, v.w - 20.0, 1.0).snap(c.scale()), ink.alpha(0.08));
        for i in self.in_view(0) {
            let (r, e) = (self.file_rect(0, i), &self.cols[0].files[i]);
            if self.cols[0].picks.has(i) {
                c.fill_round(r.inset(1.0, 1.0), 10.0, if self.active { cx.accent.alpha(0.30) } else { ink.alpha(0.12) });
            }
            picture(c, sh, e, r.inset(7.0, 7.0), ink);
        }
    }

    fn draw_foot(&self, c: &Canvas, ink: Color, hits: &mut Vec<(Hit, Rect)>) {
        let s = self.sheet();
        let y = s.bottom() - FOOT;
        c.fill(rect(s.x + 10.0, y, s.w - 20.0, 1.0).snap(c.scale()), ink.alpha(0.07));
        let col = self.col();
        let (n, k) = (col.files.len(), col.picks.set.len());
        let bytes: u64 = col.picks.set.iter().filter_map(|i| col.files.get(*i)?.size).sum();
        let mut text = match k {
            0 => format!("{n} item{}", if n == 1 { "" } else { "s" }),
            _ => format!("{k} of {n} selected"),
        };
        if k > 0 && bytes > 0 {
            text += &format!(", {}", human_size(bytes));
        } else if let Some(f) = self.free {
            text += &format!(", {} available", human_size(f));
        }
        let st = Style::new(11.5);
        let tw = c.measure(&text, st, 600.0).0;
        c.text(&text, rect(s.right() - tw - 16.0, y, tw + 2.0, FOOT), st, ink.alpha(0.5));
        let (mut x, end) = (s.x + 14.0, s.right() - tw - 30.0);
        let crumbs = self.crumbs();
        // When the path is too long, the beginning goes first.
        let widths: Vec<f32> = crumbs.iter().map(|p| c.measure(&p.0, st, 160.0).0.min(160.0) + 36.0).collect();
        let mut from = 0;
        while from + 1 < crumbs.len() && widths[from..].iter().sum::<f32>() > end - x {
            from += 1;
        }
        for i in from..crumbs.len() {
            let last = i + 1 == crumbs.len();
            let r = rect(x, y + 3.0, widths[i] - 12.0, FOOT - 5.0);
            if r.right() > end {
                break;
            }
            if self.hover == Some(Hit::Crumb(i)) && !last {
                c.fill_round(r.inset(-3.0, 1.0), 5.0, ink.alpha(0.07));
            }
            c.symbol(crate::sys::picture::symbol(&crumbs[i].1), rect(r.x, r.cy() - 6.5, 13.0, 13.0), ink.alpha(0.5));
            c.text(&crumbs[i].0, rect(r.x + 18.0, r.y, r.w - 18.0, r.h), st, ink.alpha(if last { 0.75 } else { 0.5 }));
            if !last {
                c.symbol_w(Sym::Right, rect(r.right() + 2.0, r.cy() - 4.0, 8.0, 8.0), ink.alpha(0.35), 1.6);
            }
            hits.push((Hit::Crumb(i), r));
            x += widths[i];
        }
    }

    fn renaming(&self, c: usize, i: usize) -> bool {
        self.rename.as_ref().is_some_and(|r| (r.0, r.1) == (c, i))
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rename(&self, cx: &Ctx, c: &mut Canvas, r: Rect, st: Style, ink: Color, paper: Color, centred: bool) {
        let Some((_, _, f)) = &self.rename else { return };
        let plain = Style { align: Align::Left, ..st };
        let tw = c.measure(&f.text, plain, 4000.0).0;
        c.fill_round(r.inset(-2.0, -2.0), 7.0, cx.accent.alpha(0.45));
        c.fill_round(r, 5.5, paper);
        let inner = r.inset(5.0, 0.0);
        let x = if centred { inner.x + ((inner.w - tw) * 0.5).max(0.0) } else { inner.x };
        f.draw(cx, c, rect(x, r.y, inner.right() - x, r.h), plain, ink, "");
    }
}

/// A round-ended toolbar button.
fn button(c: &Canvas, r: Rect, s: Sym, lit: bool, ink: Color, calm: Color) {
    c.fill_round(r, 15.0, if lit { ink.alpha(0.11) } else { calm });
    c.symbol(s, Rect::from_center(r.cx(), r.cy(), 16.0, 16.0), ink.alpha(0.78));
}

/// A file's picture, or a faint stand-in until it is ready.
pub fn picture(c: &Canvas, sh: &mut Shared, e: &Entry, r: Rect, ink: Color) {
    let px = (r.w * c.scale()).round() as u32;
    let Shared { pics, work, .. } = sh;
    let pics: &mut Pictures = pics;
    match pics.get(work, e, px) {
        Some(b) => c.bitmap(&b, r.snap(c.scale()), if e.hidden { 0.5 } else { 1.0 }),
        None => c.symbol(if e.is_place() { Sym::Folder } else { Sym::File }, r.inset(r.w * 0.08, r.w * 0.08), ink.alpha(0.14)),
    }
}

fn size_of(e: &Entry) -> String {
    e.size.map_or("--".into(), human_size)
}
