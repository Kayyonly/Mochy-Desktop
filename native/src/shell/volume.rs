// the full player's volume, a speaker disc that opens into a tall pill slider when it's tapped or dragged, with the level beside it

use super::Shell;
use crate::gfx::Color;
use crate::theme::bold;
use crate::ui::{div, icon, id, row, sub, text, Curve, El, Id, Ui};
use crate::widgets::{bounce, hover};

// the folded disc is as wide as the corner buttons under it, and the open pill stands tall above them
const WIDTH: f32 = 36.0;
const OPEN_HEIGHT: f32 = 168.0;

// how long the pill stays open after the last touch before it folds back into the speaker
const FOLD_AFTER: f32 = 2.2;

#[derive(Default)]
pub(crate) struct VolumeUi {
    open: bool,
    touched_at: f32,
    // when the player last drew it, so a pill left open as the player closed comes back folded
    drawn_at: f32,
    // where the pointer and the volume were when a drag began on the folded speaker, so it nudges from there instead of jumping
    nudge: Option<(f32, f32)>,
    // the volume moved in this drag and gets saved once it's let go
    unsaved: bool,
    // the saved volume has been read once, after that this window's own changes win over late settings replies
    restored: bool,
}

impl Shell {
    // the level saved last time comes back on the first settings that land
    pub(crate) fn restore_volume(&mut self) {
        if self.volume.restored {
            return;
        }
        self.volume.restored = true;
        self.player.set_volume(self.settings.player_volume as f32);
    }

    // the volume is the app's own, the same for every song, and it's kept with the settings for next launch
    pub(crate) fn save_volume(&mut self) {
        self.settings.player_volume = self.player.volume() as f64;
        self.backend.update_settings(self.settings.clone());
    }
}

// the speaker or the open pill, plus the level as a percentage beside it while it's open
pub(super) fn control<'a>(shell: &mut Shell, ui: &mut Ui, animate: bool) -> El<'a> {
    let me = id("fp-volume");
    let now = ui.time();
    let pointer_y = ui.input.pointer.map(|p| p.1);
    let dragging = ui.dragging(me);
    let reopened = now - shell.volume.drawn_at > 0.25;
    shell.volume.drawn_at = now;
    if reopened {
        shell.volume.open = false;
    }
    if ui.input.pressed && ui.hovered(me) {
        shell.volume.nudge = if shell.volume.open { None } else { pointer_y.map(|y| (y, shell.player.volume())) };
        shell.volume.open = true;
    }
    if dragging {
        if let Some(level) = dragged_level(ui, me, shell.volume.nudge, pointer_y) {
            if (level - shell.player.volume()).abs() > 0.001 {
                shell.player.set_volume(level);
                shell.volume.unsaved = true;
            }
        }
    } else if shell.volume.unsaved {
        shell.volume.unsaved = false;
        shell.save_volume();
    }
    if dragging || (shell.volume.open && ui.pointer_in(me)) {
        shell.volume.touched_at = now;
    }
    if shell.volume.open && !dragging && now - shell.volume.touched_at > FOLD_AFTER {
        shell.volume.open = false;
    }

    let level = shell.player.volume();
    let t = ui.anim(sub(me, 20), if shell.volume.open { 1.0 } else { 0.0 }, if animate && !reopened { 0.34 } else { 0.0 }, Curve::Ios);
    let held = ui.anim(sub(me, 21), if dragging { 1.0 } else { 0.0 }, 0.2, Curve::Ease);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.06, 0.92);
    let height = WIDTH + (OPEN_HEIGHT - WIDTH) * t;
    let speaker = if level <= 0.001 { "mute" } else { "volume" };

    let pill = div()
        .id(me)
        .size(WIDTH, height)
        .radius(WIDTH * 0.5)
        .no_shrink()
        .clip()
        .bg(Color::WHITE.with_alpha(0.18 + 0.1 * lit))
        .scale(press + (1.0 - press) * t)
        .child(div().absolute(None, Some(0.0), Some(0.0), Some(0.0)).h(height * level).bg(Color::WHITE.with_alpha((0.3 + 0.2 * held) * t)))
        .child_if(t < 0.99, || row().absolute(None, Some(0.0), Some(0.0), Some(0.0)).h(WIDTH).center().child(icon(speaker, 15.0, Color::WHITE.with_alpha(1.0 - t))));
    let percent = format!("{}%", (level * 100.0).round() as i32);
    row()
        .gap(10.0)
        .align_center()
        .child_if(t > 0.01, || text(percent, bold(15.0, Color::WHITE.with_alpha(0.7 * t))))
        .child(pill)
}

// true while the pill is open, so the corner buttons stay up around it
pub(super) fn is_open(shell: &Shell) -> bool {
    shell.volume.open
}

// seconds until an open pill folds itself away, so the event loop wakes for it
pub(super) fn fold_in(shell: &Shell, time: f32) -> Option<f32> {
    shell.volume.open.then(|| (FOLD_AFTER - (time - shell.volume.touched_at)).max(0.05))
}

// a drag that began on the folded speaker moves the level by how far it travels, one on the open pill puts it right under the pointer
fn dragged_level(ui: &Ui, me: Id, nudge: Option<(f32, f32)>, pointer_y: Option<f32>) -> Option<f32> {
    let y = pointer_y?;
    let level = match nudge {
        Some((from_y, from_level)) => from_level + (from_y - y) / OPEN_HEIGHT,
        None => {
            let r = ui.rect(me)?;
            (r.y + r.h - y) / r.h.max(1.0)
        }
    };
    Some(level.clamp(0.0, 1.0))
}
