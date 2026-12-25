//! Moving through the app with a TV remote: arrows, OK (Enter) and Back. Only used in TV mode (`stremflix_rs::tv`).
//!
//! egui can move the focus with arrows too, but measures from center to center, so wide rows, buttons inside rows and
//! the header floating over the page send it to odd places. Here each arrow goes to the nearest widget that way.

use crate::*;
use egui::{Event, Id, Key, LayerId, Order, Rect};
use stremflix_rs::tv;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn of(k: Key) -> Option<Dir> {
        Some(match k {
            Key::ArrowUp => Dir::Up,
            Key::ArrowDown => Dir::Down,
            Key::ArrowLeft => Dir::Left,
            Key::ArrowRight => Dir::Right,
            _ => return None,
        })
    }

    fn across(self) -> bool {
        matches!(self, Dir::Left | Dir::Right)
    }
}

/// How long the player's controls stay after the last key.
pub(crate) const OSD_SECS: f64 = 5.0;

#[derive(Default)]
pub(crate) struct Nav {
    /// Arrow pressed since the last frame.
    dir: Option<Dir>,
    /// An arrow moved the focus this frame: egui saw no key, but the player's controls must stay up.
    pub(crate) moved: bool,
    /// Left and Right belong to the focused slider, or to seeking while no control is focused.
    keeps_across: bool,
    /// The focused text field's content, and whether it is a password.
    field: Option<(String, bool)>,
    /// Open the keyboard as soon as a text field is focused (the search button was pressed).
    pub(crate) type_now: bool,
    /// Text was filled in: press Enter in the field next.
    submit: bool,
    enter_down: bool,
    /// Focus per page and layer, to come back to.
    places: HashMap<(u64, LayerId), Id>,
    page: u64,
    /// Where the focus was, for when its widget is gone.
    last: Option<Rect>,
    /// Newly focused widget to scroll to, and whether nothing on the page is above it.
    scroll: Option<(Id, bool)>,
    /// Newly focused widget in a menu or dialog, to scroll into view there.
    reveal: Option<Id>,
    /// How many of the page layer's widgets come before the header's.
    pub(crate) header_from: usize,
    /// Focus the first widget below this height once there is one (a list the user asked for).
    pub(crate) below: Option<f32>,
    /// OK presses the player's Skip or Watch now button while no control is focused.
    pub(crate) offer: bool,
    /// Enter was pressed in an open menu.
    chose: bool,
}

/// A widget the focus can go to.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Spot {
    id: Id,
    rect: Rect,
}

impl Nav {
    /// Takes the keys the remote's navigation handles out of egui's input.
    pub(crate) fn hook(&mut self, input: &mut egui::RawInput, text: Option<String>) {
        if std::mem::take(&mut self.submit) {
            input.events.extend(press(Key::Enter, egui::Modifiers::NONE));
            return;
        }
        if let Some(id) = self.reveal.take() {
            input.events.push(Event::AccessKitActionRequest(egui::accesskit::ActionRequest { action: egui::accesskit::Action::ScrollIntoView, target_tree: egui::accesskit::TreeId::ROOT, target_node: id.accesskit_id(), data: None }));
        }
        // The dialog is open: this Enter was for it, not for the field.
        let mut typed = false;
        if self.type_now && self.field.is_some() {
            self.type_now = false;
            typed = self.ask();
        }
        input.events.retain_mut(|e| {
            let Event::Key { key, physical_key, pressed, modifiers, .. } = e else { return true };
            if *key == Key::BrowserBack {
                (*key, *physical_key) = (Key::Escape, None);
            }
            if let Some(d) = Dir::of(*key).filter(|_| !modifiers.any()) {
                if d.across() && self.keeps_across {
                    return true;
                }
                if *pressed {
                    self.dir = Some(d);
                }
                return false;
            }
            if *key == Key::Enter {
                // Held, it would press whatever is focused on the page it just opened.
                let again = *pressed && self.enter_down;
                self.enter_down = *pressed;
                if again || typed {
                    return false;
                }
                if *pressed && self.field.is_some() && self.ask() {
                    typed = true;
                    return false;
                }
            }
            true
        });
        if let Some(t) = text.filter(|_| self.field.is_some()) {
            input.events.extend(press(Key::A, egui::Modifiers::COMMAND));
            input.events.extend(press(Key::Backspace, egui::Modifiers::NONE));
            if !t.is_empty() {
                input.events.push(Event::Text(t));
            }
            self.submit = true;
        }
    }

    /// Opens the system's keyboard for the focused field, where there is one.
    fn ask(&self) -> bool {
        self.field.as_ref().is_some_and(|(text, password)| tv::edit_text(if *password { "" } else { text }, *password))
    }

    /// Moves the focus; call before the page is drawn. `page` names what is shown.
    pub(crate) fn run(&mut self, ctx: &egui::Context, page: u64, player: bool) {
        self.moved = false;
        self.chose = egui::Popup::is_any_open(ctx) && !ctx.text_edit_focused() && ctx.input(|i| i.key_pressed(Key::Enter));
        let dir = self.dir.take();
        let focused = ctx.memory(|m| m.focused());
        let changed = std::mem::replace(&mut self.page, page) != page;
        if changed {
            (self.last, self.below) = (None, None);
        }
        let toasts = Id::unique("toasts");
        let base = LayerId::background();
        let top = ctx.memory(|m| m.areas().top_layer_id(Order::Foreground));
        // The layer in front (a dialog, a menu) holds the focus; toasts belong to the page.
        let (layer, spots, header) = ctx.viewport(|v| {
            let of = |l: &LayerId| -> Vec<Spot> { v.prev_pass.widgets.get_layer(*l).filter(|w| usable(w)).map(|w| Spot { id: w.id, rect: w.rect }).collect() };
            let mut front: Vec<LayerId> = v.prev_pass.widgets.layer_ids().filter(|l| l.order == Order::Foreground && l.id != toasts && !of(l).is_empty()).collect();
            front.sort_by_key(|l| Some(*l) != top);
            if let Some(l) = front.first() {
                return (*l, of(l), Vec::new());
            }
            let (mut page, mut header) = (Vec::new(), Vec::new());
            for (i, w) in v.prev_pass.widgets.get_layer(base).enumerate().filter(|(_, w)| usable(w)) {
                if !player && i >= self.header_from { &mut header } else { &mut page }.push(Spot { id: w.id, rect: w.rect });
            }
            page.extend(of(&LayerId::new(Order::Foreground, toasts)));
            (base, page, header)
        });
        let cur = focused.and_then(|f| spots.iter().chain(&header).find(|s| s.id == f)).copied();
        // On a page change the widgets are still the old page's: wait for the new one's.
        if changed {
            if let Some(f) = focused {
                ctx.memory_mut(|m| m.surrender_focus(f));
            }
            ctx.request_repaint();
            return;
        }
        if let Some(y) = self.below {
            if dir.is_some() {
                self.below = None;
            } else if let Some(s) = spots.iter().filter(|s| s.rect.top() >= y).min_by(|a, b| a.rect.top().total_cmp(&b.rect.top())).copied() {
                self.below = None;
                return self.go(ctx, layer, s, false, true);
            }
        }
        let screen = ctx.content_rect();
        let Some(cur) = cur else {
            // Nothing focused: where it was on this page, near there, or the first widget.
            let known = self.places.get(&(page, layer)).and_then(|id| spots.iter().chain(&header).find(|s| s.id == *id)).copied();
            let wait = player && layer == base;
            if wait && dir.is_none() {
                return;
            }
            let s = if wait {
                // Into the control row, at Play.
                spots.iter().max_by(|a, b| (a.rect.bottom() - a.rect.left()).total_cmp(&(b.rect.bottom() - b.rect.left()))).copied()
            } else {
                known
                    .or_else(|| self.last.filter(|_| layer == base).and_then(|l| spots.iter().min_by(|a, b| a.rect.center().distance(l.center()).total_cmp(&b.rect.center().distance(l.center())))).copied())
                    .or_else(|| first(&spots))
                    .or_else(|| dir.and_then(|_| first(&header)))
            };
            if let Some(s) = s {
                let top = layer == base && !spots.iter().any(|o| o.rect.bottom() <= s.rect.top());
                self.go(ctx, layer, s, top, true);
            }
            return;
        };
        self.last = Some(cur.rect);
        self.places.insert((page, layer), cur.id);
        let Some(dir) = dir else { return };
        self.moved = true;
        let in_header = header.iter().any(|s| s.id == cur.id);
        let next = if in_header {
            if dir == Dir::Down {
                // The page may have scrolled under the header: take what shows below it.
                let seen: Vec<Spot> = spots.iter().filter(|s| s.rect.top() >= HEADER_H * 0.6 && s.rect.top() < screen.bottom()).copied().collect();
                pick(&seen, cur, dir, screen)
            } else {
                pick(&header, cur, dir, screen)
            }
        } else {
            pick(&spots, cur, dir, screen).or_else(|| (dir == Dir::Up).then(|| pick(&header, Spot { rect: cur.rect.translate(vec2(0.0, screen.height())), ..cur }, dir, screen)).flatten())
        };
        if let Some(s) = next {
            let is_header = header.iter().any(|h| h.id == s.id);
            let top = layer == base && !is_header && !spots.iter().any(|o| o.id != s.id && o.rect.bottom() <= s.rect.top());
            self.go(ctx, layer, s, top, !is_header);
        }
    }

    fn go(&mut self, ctx: &egui::Context, layer: LayerId, s: Spot, top: bool, scroll: bool) {
        ctx.memory_mut(|m| m.request_focus(s.id));
        self.last = Some(s.rect);
        self.places.insert((self.page, layer), s.id);
        self.scroll = scroll.then_some((s.id, top));
        ctx.request_repaint();
    }

    /// Scrolls the page to the newly focused widget; call at the end of the page's scroll area.
    pub(crate) fn scroll_page(&mut self, ui: &egui::Ui) {
        let Some((id, top)) = self.scroll.take() else { return };
        let Some(r) = ui.ctx().viewport(|v| v.this_pass.widgets.get(id).filter(|w| w.layer_id == ui.layer_id()).map(|w| w.rect)) else {
            // In a menu's or dialog's own scroll area.
            self.scroll = Some((id, top));
            return;
        };
        if top {
            ui.scroll_to_rect(Rect::from_min_size(ui.min_rect().min, vec2(1.0, 1.0)), Some(Align::TOP));
        } else {
            // Room for the header, a row's title, and a glimpse of what comes next.
            ui.scroll_to_rect(Rect::from_min_max(r.min - vec2(0.0, HEADER_H + 48.0), r.max + vec2(0.0, 44.0)), None);
        }
    }

    /// Notes what the focused widget does with keys; call after everything is drawn.
    pub(crate) fn after(&mut self, ctx: &egui::Context, player: bool, menu: bool) {
        // egui closes a menu after a click with the pointer only.
        if std::mem::take(&mut self.chose) {
            egui::Popup::close_all(ctx);
        }
        // Not taken by the page: its own area scrolls it into view, as for a screen reader.
        if let Some((id, _)) = self.scroll.take() {
            ctx.request_repaint();
            self.reveal = Some(id);
        }
        let focused = ctx.memory(|m| m.focused());
        let widget = focused.and_then(|f| ctx.viewport(|v| v.this_pass.widgets.get(f).copied()));
        let drags = widget.is_some_and(|w| w.sense.senses_drag());
        if let Some(w) = widget {
            // One clear ring for everything, to read from across the room.
            let mut r = w.rect;
            let card = r.width() < 200.0 && r.height() > 200.0;
            if card {
                r.max.y -= CAPTION_H;
            }
            let radius = if card { 14.0 } else { (r.height() / 2.0).min(if r.width() > 320.0 { 8.0 } else { 24.0 }) };
            let clip = if w.layer_id == LayerId::background() { ctx.content_rect() } else { w.interact_rect.expand(8.0) };
            let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("tv focus"))).with_clip_rect(clip);
            painter.rect_stroke(r.expand(2.0), radius + 2.0, egui::Stroke::new(3.0, Color32::WHITE), egui::StrokeKind::Middle);
            painter.rect_stroke(r.expand(4.5), radius + 4.5, egui::Stroke::new(2.0, Color32::from_black_alpha(140)), egui::StrokeKind::Middle);
        }
        let typing = ctx.text_edit_focused();
        self.keeps_across = !typing && (drags || player && !menu && focused.is_none());
        if !typing {
            self.field = None;
            return;
        }
        let (text, password) = ctx.output(|o| (o.events.iter().rev().find_map(|e| e.widget_info().current_text_value.clone()), o.ime.as_ref().map(|i| i.purpose == egui::IMEPurpose::Password)));
        // winit would open the keyboard for a field the focus only passes, and it would take the remote's keys.
        if cfg!(target_os = "android") {
            ctx.output_mut(|o| o.ime = None);
        }
        let field = self.field.get_or_insert_default();
        if let Some(t) = text {
            field.0 = t;
        }
        if let Some(p) = password {
            field.1 = p;
        }
        if self.type_now {
            ctx.request_repaint();
        }
    }
}

fn press(key: Key, modifiers: egui::Modifiers) -> [Event; 2] {
    [true, false].map(|pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers })
}

fn usable(w: &egui::WidgetRect) -> bool {
    w.enabled && w.sense.is_focusable() && w.rect.is_finite() && w.rect.is_positive()
}

/// The leftmost widget of the top row.
fn first(spots: &[Spot]) -> Option<Spot> {
    let top = spots.iter().map(|s| s.rect.top()).min_by(f32::total_cmp)?;
    spots.iter().filter(|s| s.rect.top() < top + 24.0).min_by(|a, b| a.rect.left().total_cmp(&b.rect.left())).copied()
}

/// Whether `b` is a button inside the row or card `a`.
fn holds(a: Rect, b: Rect) -> bool {
    a.expand(1.0).contains_rect(b) && a.area() > b.area() * 1.2
}

/// Where an arrow leads from `cur`. Up and Down go to the nearest row and there to what is most in line; Left and Right
/// stay in the row. Buttons inside a row are reached with Right, and left again with Left, not when passing the row.
fn pick(spots: &[Spot], cur: Spot, dir: Dir, screen: Rect) -> Option<Spot> {
    let others = || spots.iter().filter(|s| s.id != cur.id);
    let parent = others().filter(|s| holds(s.rect, cur.rect)).min_by(|a, b| a.rect.area().total_cmp(&b.rect.area())).copied();
    let nearest = |it: &mut dyn Iterator<Item = &Spot>, score: &dyn Fn(Rect) -> f32| it.min_by(|a, b| score(a.rect).total_cmp(&score(b.rect))).copied();
    let c = cur.rect;
    if dir.across() {
        let ahead = |r: Rect| if dir == Dir::Right { r.left() - c.right() } else { c.left() - r.right() };
        let in_line = |r: Rect| r.y_range().intersection(c.y_range()).span() >= 0.3 * r.height().min(c.height());
        let score = |r: Rect| ahead(r).max(0.0) + 2.0 * (r.center().y - c.center().y).abs();
        if dir == Dir::Right
            && let Some(s) = nearest(&mut others().filter(|s| holds(c, s.rect)), &|r| r.left())
        {
            return Some(s);
        }
        if let Some(p) = parent {
            let sibling = nearest(&mut others().filter(|s| holds(p.rect, s.rect) && ahead(s.rect) > -8.0 && in_line(s.rect)), &score);
            if sibling.is_some() || dir == Dir::Left {
                return sibling.or(Some(p));
            }
        }
        return nearest(&mut others().filter(|s| ahead(s.rect) > -8.0 && in_line(s.rect) && !others().any(|o| holds(o.rect, s.rect))), &score);
    }
    // From a button inside a row, past the row.
    let from = parent.map_or(c, |p| p.rect);
    let ahead = |r: Rect| if dir == Dir::Down { r.top() - from.bottom() } else { from.top() - r.bottom() };
    let gap = |r: Rect| (r.left() - c.right()).max(c.left() - r.right()).max(0.0);
    let on_screen = |r: Rect| r.right() > screen.left() + 8.0 && r.left() < screen.right() - 8.0;
    nearest(&mut others().filter(|s| ahead(s.rect) > -8.0 && on_screen(s.rect) && !spots.iter().any(|o| holds(o.rect, s.rect))), &|r| ahead(r).max(0.0) + 0.5 * gap(r) + 0.05 * (r.center().x - c.center().x).abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(960.0, 540.0));

    fn spot(n: u64, x: f32, y: f32, w: f32, h: f32) -> Spot {
        Spot { id: Id::unique(n), rect: Rect::from_min_size(pos2(x, y), vec2(w, h)) }
    }

    #[test]
    fn arrows_follow_rows_of_cards() {
        // Two rows of cards; the second one is scrolled, with cards past both edges.
        let cards = [spot(1, 40.0, 100.0, 150.0, 220.0), spot(2, 200.0, 100.0, 150.0, 220.0), spot(3, -140.0, 400.0, 130.0, 220.0), spot(4, 20.0, 400.0, 150.0, 220.0), spot(5, 180.0, 400.0, 150.0, 220.0)];
        let go = |from: usize, d| pick(&cards, cards[from], d, SCREEN).map(|s| s.id);
        assert_eq!(go(0, Dir::Right), Some(cards[1].id));
        assert_eq!(go(1, Dir::Right), None, "never into another row");
        assert_eq!(go(0, Dir::Down), Some(cards[3].id));
        assert_eq!(go(1, Dir::Down), Some(cards[4].id));
        assert_eq!(go(4, Dir::Up), Some(cards[1].id));
        assert_eq!(go(3, Dir::Left), Some(cards[2].id), "past the edge, which scrolls it in");
        assert_eq!(go(0, Dir::Up), None);
    }

    #[test]
    fn a_button_inside_a_row_is_entered_with_right() {
        let s = [spot(1, 40.0, 100.0, 800.0, 80.0), spot(2, 650.0, 124.0, 150.0, 32.0), spot(3, 40.0, 184.0, 800.0, 80.0), spot(4, 650.0, 208.0, 150.0, 32.0)];
        let go = |from: usize, d| pick(&s, s[from], d, SCREEN).map(|s| s.id);
        assert_eq!(go(0, Dir::Down), Some(s[2].id), "rows, not the buttons in them");
        assert_eq!(go(0, Dir::Right), Some(s[1].id));
        assert_eq!(go(1, Dir::Left), Some(s[0].id));
        assert_eq!(go(1, Dir::Down), Some(s[2].id));
        assert_eq!(go(3, Dir::Up), Some(s[0].id));
    }

    fn key(key: Key, pressed: bool) -> Event {
        Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE }
    }

    #[test]
    fn hook_takes_arrows_and_held_enter_and_maps_back() {
        let mut nav = Nav::default();
        let mut run = |nav: &mut Nav, events| {
            let mut input = egui::RawInput { events, ..Default::default() };
            nav.hook(&mut input, None);
            input.events
        };
        assert!(run(&mut nav, vec![key(Key::ArrowDown, true), key(Key::ArrowDown, false)]).is_empty());
        assert_eq!(nav.dir, Some(Dir::Down));
        assert_eq!(run(&mut nav, vec![key(Key::BrowserBack, true)]), [key(Key::Escape, true)]);
        assert_eq!(run(&mut nav, vec![key(Key::Enter, true)]).len(), 1);
        assert!(run(&mut nav, vec![key(Key::Enter, true)]).is_empty(), "a key repeat");
        run(&mut nav, vec![key(Key::Enter, false)]);
        assert_eq!(run(&mut nav, vec![key(Key::Enter, true)]).len(), 1);
        nav.keeps_across = true;
        assert_eq!(run(&mut nav, vec![key(Key::ArrowLeft, true)]).len(), 1, "a slider keeps Left");
    }
}
