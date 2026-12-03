// dragging a row up or down a list to put it somewhere else, the row follows the pointer and the rows it passes slide out of its way

use super::{sub, Curve, Id, Ui};

// how far the pointer travels before a press on a grip counts as a drag
const DRAG_SLOP: f32 = 4.0;

// how long a row takes to slide out of the dragged one's way, and to settle once it's dropped
const MAKE_ROOM: f32 = 0.18;

// the grip held down, which row it belongs to, and where the pointer and the list were when it went down
#[derive(Clone, Copy)]
struct Held {
    from: usize,
    start_y: f32,
    start_scroll: f32,
    moved: bool,
}

// one list's drag this frame
#[derive(Clone, Copy, Default)]
pub struct Reorder {
    // the row being dragged, where it would land now, and how far it has moved
    pub dragging: Option<(usize, usize, f32)>,
    // a drag that just ended somewhere new, from, to, and how far it had moved when it was let go
    pub dropped: Option<(usize, usize, f32)>,
}

impl Ui {
    // reads the drag for one list, where row i is pulled by its grip and every row sits pitch below the last
    pub fn reorder(&mut self, list: Id, count: usize, pitch: f32, grip: impl Fn(usize) -> Id) -> Reorder {
        let memory = sub(list, 0xd7a9);
        let mut held = *self.memory::<Option<Held>>(memory);
        let pointer_y = self.input.pointer.map(|p| p.1);
        if held.is_none() && self.input.pressed {
            if let (Some(i), Some(y)) = ((0..count).find(|&i| self.hot == Some(grip(i))), pointer_y) {
                held = Some(Held { from: i, start_y: y, start_scroll: self.scroll_offset(list), moved: false });
            }
        }
        let mut out = Reorder::default();
        if let Some(h) = held.as_mut() {
            // scrolling the list while dragging carries the row along with the content
            let dy = pointer_y.unwrap_or(h.start_y) - h.start_y + self.scroll_offset(list) - h.start_scroll;
            h.moved |= dy.abs() > DRAG_SLOP;
            let to = (h.from as f32 + dy / pitch).round().clamp(0.0, count.saturating_sub(1) as f32) as usize;
            if self.input.down && h.from < count {
                out.dragging = h.moved.then_some((h.from, to, dy));
                self.moving = true;
            } else {
                if h.moved && to != h.from && h.from < count {
                    out.dropped = Some((h.from, to, dy));
                }
                held = None;
            }
        }
        *self.memory::<Option<Held>>(memory) = held;
        out
    }

    // how far row i should sit from its place this frame, keyed by the row's own identity so the slide carries over when the list reorders under it
    pub fn reorder_shift(&mut self, drag: &Reorder, i: usize, key: Id, pitch: f32) -> f32 {
        let anim = sub(key, 0x5_41f7);
        if let Some((from, to, dy)) = drag.dragging {
            if i == from {
                return self.anim(anim, dy, 0.0, Curve::Ease);
            }
            let room = match () {
                _ if from < to && i > from && i <= to => -pitch,
                _ if from > to && i >= to && i < from => pitch,
                _ => 0.0,
            };
            return self.anim(anim, room, MAKE_ROOM, Curve::Ease);
        }
        if let Some((from, to, dy)) = drag.dropped {
            // the list has already moved, so the others are where they were drawn and the dropped row eases the last bit into its spot
            let left = if i == to { dy - (to as f32 - from as f32) * pitch } else { 0.0 };
            return self.anim(anim, left, 0.0, Curve::Ease);
        }
        self.anim(anim, 0.0, MAKE_ROOM, Curve::Ease)
    }
}

impl Reorder {
    // whether row i is the one being dragged right now, to lift it above the others
    pub fn lifts(&self, i: usize) -> bool {
        self.dragging.is_some_and(|(from, _, _)| from == i)
    }
}
