// windows and linux draw their own minimise, maximise and close at the top right since the window has no title bar, and the mac keeps its traffic lights

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::ui::{icon, id, row, Id, Ui};
use crate::widgets::{bounce, hover};

// one button's box, with the glyph in the middle
const BOX: f32 = 34.0;
const RIGHT: f32 = 18.0;
// lined up with the middle of the floating pill
const MIDDLE: f32 = 47.0;
const CLOSE_RED: Color = Color::hex(0xe81123);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowRequest {
    Minimize,
    ToggleMaximize,
    Close,
}

// how much room the buttons take from the top-right edge, so nothing else is drawn under them
pub(crate) const WIDTH: f32 = BOX * 3.0 + RIGHT;
pub(crate) const BOTTOM: f32 = MIDDLE + BOX * 0.5;

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if shell.mac {
        return;
    }
    if ui.clicked(id("win-min")) {
        shell.window_request = Some(WindowRequest::Minimize);
    }
    if ui.clicked(id("win-max")) {
        shell.window_request = Some(WindowRequest::ToggleMaximize);
    }
    if ui.clicked(id("win-close")) {
        shell.window_request = Some(WindowRequest::Close);
    }
}

pub(super) fn draw(shell: &Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32) {
    if shell.mac {
        return;
    }
    let max_glyph = if shell.maximized { "winRestore" } else { "winMax" };
    let bar = row()
        .child(button(ui, id("win-min"), "winMin", false))
        .child(button(ui, id("win-max"), max_glyph, false))
        .child(button(ui, id("win-close"), "winClose", true));
    ui.render(scene, text_system, bar, Rect::new(w - WIDTH, MIDDLE - BOX * 0.5, BOX * 3.0, BOX));
}

fn button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, close: bool) -> crate::ui::El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let bg = if close { CLOSE_RED.with_alpha(lit) } else { Color::WHITE.with_alpha(0.12 * lit) };
    row()
        .id(me)
        .size(BOX, BOX)
        .radius(10.0)
        .center()
        .bg(bg)
        .scale(press)
        .child(icon(glyph, 15.0, Color::WHITE.with_alpha(0.86 + 0.14 * lit)))
}
