//! Going from picture to picture with the arrow keys.

use egui::{Context, FocusDirection, Id, Key, Modifiers, Popup, Rect, Response, Ui};

use super::dialog::is_covered;

/// How far above and below what's seen pictures are there already, for a key
/// to go on to.
pub const REACH: f32 = 400.0;

/// The pictures of a page.
#[derive(Clone, Default)]
struct Steps {
    /// As of this time the window was painted.
    pass: u64,
    here: Vec<(Id, Rect)>,
    /// What an arrow has just gone to.
    reached: Option<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Left,
    Right,
    Up,
    Down,
}

impl Way {
    fn pressed(ui: &Context) -> Option<Self> {
        let keys = [
            (Key::ArrowLeft, Self::Left),
            (Key::ArrowRight, Self::Right),
            (Key::ArrowUp, Self::Up),
            (Key::ArrowDown, Self::Down),
        ];
        ui.input(|i| {
            let is_plain = i.modifiers == Modifiers::NONE;
            let pressed = keys.iter().find(|(key, _)| i.key_pressed(*key));
            pressed.filter(|_| is_plain).map(|(_, way)| *way)
        })
    }

    /// The nearest of these from there: in the same row, or in the next one
    /// that way as straight as it goes.
    fn from(self, from: Rect, all: &[(Id, Rect)]) -> Option<(Id, Rect)> {
        let start = from.center();
        let is_level = |rect: &Rect| rect.y_range().contains(start.y);
        let distance = |rect: &Rect| {
            let by = rect.center() - start;
            match self {
                Self::Left => -by.x,
                Self::Right => by.x,
                Self::Up => -by.y,
                Self::Down => by.y,
            }
        };
        let is_across = matches!(self, Self::Left | Self::Right);
        let there = |rect: &Rect| distance(rect) > 1.0 && is_level(rect) == is_across;
        let there = || all.iter().filter(|(_, rect)| there(rect));
        let nearest = there()
            .map(|(_, rect)| distance(rect))
            .min_by(f32::total_cmp)?;
        let row = there().filter(|(_, rect)| distance(rect) < nearest + 1.0);
        let aside = |rect: &Rect| (rect.center().x - start.x).abs();
        row.min_by(|(_, a), (_, b)| aside(a).total_cmp(&aside(b)))
            .copied()
    }
}

fn change<R>(ui: &Context, change: impl FnOnce(&mut Steps) -> R) -> R {
    ui.data_mut(|d| change(d.get_temp_mut_or_default(Id::unique("steps"))))
}

/// Has the arrow keys go to a picture.
pub fn step(picture: &Response) {
    let at = (picture.id, picture.rect);
    let pass = picture.ctx.cumulative_pass_nr();
    change(&picture.ctx, |steps| {
        if std::mem::replace(&mut steps.pass, pass) != pass {
            steps.here.clear();
        }
        steps.here.push(at);
    });
}

/// Where the arrow keys have just gone to.
pub(super) fn stepped_to(ui: &Context) -> Option<Rect> {
    change(ui, |steps| steps.reached)
}

/// To be called at the end of a page: goes where an arrow key says, and has
/// the page follow. `name` is the page's own. The keys may be a video's.
pub fn go_by_arrows(ui: &Ui, name: Id, has_keys: bool) {
    let steps = change(ui, std::mem::take);
    if let Some(reached) = steps.reached {
        let around = reached.expand(16.0);
        let below_bar = around.with_min_y(around.top() - super::BAR_HEIGHT);
        ui.scroll_to_rect(below_bar, None);
    }
    let Some(way) = Way::pressed(ui).filter(|_| has_keys) else {
        return;
    };
    let is_typing = ui.text_edit_focused();
    if is_covered(ui) || Popup::is_any_open(ui) || is_typing && way != Way::Down {
        return;
    }
    let last_id = name.with("last step");
    let last: Option<Id> = ui.data(|d| d.get_temp(last_id));
    let focused = ui.memory(egui::Memory::focused).filter(|_| !is_typing);
    let find = |id: Id| steps.here.iter().find(|(other, _)| *other == id).copied();
    let to = match focused {
        Some(focused) => find(focused).and_then(|(_, from)| way.from(from, &steps.here)),
        // Back on a page it goes on where it was.
        None => last.and_then(find).or_else(|| first(ui, &steps.here)),
    };
    let Some((id, rect)) = to else { return };
    ui.memory_mut(|m| {
        m.move_focus(FocusDirection::None);
        m.request_focus(id);
    });
    ui.data_mut(|d| d.insert_temp(last_id, id));
    change(ui, |steps| steps.reached = Some(rect));
    ui.request_repaint();
}

/// The first that can be seen.
fn first(ui: &Ui, all: &[(Id, Rect)]) -> Option<(Id, Rect)> {
    let mut seen = ui.clip_rect();
    seen.min.y += super::BAR_HEIGHT;
    let seen = all
        .iter()
        .filter(|(_, rect)| seen.contains(rect.center_top()));
    seen.min_by(|(_, a), (_, b)| {
        let by_row = a.top().total_cmp(&b.top());
        by_row.then(a.left().total_cmp(&b.left()))
    })
    .copied()
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2};

    use super::*;

    #[test]
    fn goes_to_the_next_one_that_way() {
        let at = |name, x, y| {
            let rect = Rect::from_min_size(pos2(x, y), vec2(100.0, 150.0));
            (Id::unique(name), rect)
        };
        // A row, and a grid below it that begins elsewhere.
        let all = [
            at("a", 0.0, 0.0),
            at("b", 110.0, 0.0),
            at("c", 40.0, 200.0),
            at("d", 150.0, 200.0),
            at("e", 40.0, 360.0),
        ];
        let go = |from: usize, way: Way| {
            let to = way.from(all[from].1, &all)?;
            all.iter().position(|(id, _)| *id == to.0)
        };
        assert_eq!(go(0, Way::Right), Some(1));
        assert_eq!(go(1, Way::Right), None);
        assert_eq!(go(1, Way::Left), Some(0));
        assert_eq!(go(1, Way::Down), Some(3));
        assert_eq!(go(3, Way::Down), Some(4));
        assert_eq!(go(4, Way::Up), Some(2));
        assert_eq!(go(0, Way::Up), None);
        assert_eq!(go(4, Way::Down), None);
    }
}
