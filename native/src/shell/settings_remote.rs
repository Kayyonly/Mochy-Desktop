// while this computer steers a phone, the settings window leads with the phone's own settings, the ones the phone lets a controller change

use super::settings::{card_group, row_divider, slider_row};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY};
use crate::ui::{col, div, id, id_at, row, text, El, Ui};
use crate::widgets::hover;
use serde_json::Value;

// a slider sends while it's dragged, but no more often than this, so the phone isn't flooded
const SEND_EVERY: f32 = 0.3;

#[derive(Default)]
pub(crate) struct PhoneSettings {
    asked: bool,
    list: Option<Vec<Value>>,
    // a slider's latest value waiting for its turn to go, and when the last one went
    pending: Option<(String, Value)>,
    sent_at: f32,
}

impl PhoneSettings {
    // the settings window opened again, so they're asked for fresh
    pub fn reopened(&mut self) {
        self.asked = false;
    }

    pub fn arrived(&mut self, list: Vec<Value>) {
        self.list = Some(list);
    }
}

// the phone's settings in their sections, then a line saying the rest below are this computer's and stay as they are
pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, phone: &str) -> El<'a> {
    let now = ui.time();
    let state = &mut shell.phone_settings;
    if !state.asked {
        state.asked = true;
        shell.backend.link_remote_settings(None);
    }
    if let Some(change) = state.pending.take_if(|_| now - state.sent_at >= SEND_EVERY) {
        state.sent_at = now;
        shell.backend.link_remote_settings(Some(change));
    }
    let mut page = col().w_full().child(text(format!("{phone}'s settings"), bold(26.0, TEXT).tracking(-0.04)).margin(0.0, 0.0, 6.0, 6.0));
    let Some(list) = shell.phone_settings.list.clone() else {
        return page.child(text(format!("Asking {phone} for its settings..."), font(14.0, TEXT_SECONDARY)).margin(10.0, 0.0, 0.0, 6.0));
    };

    let mut section: Option<String> = None;
    let mut group: Option<El<'a>> = None;
    for (i, setting) in list.iter().enumerate() {
        let here = setting.get("section").and_then(Value::as_str).unwrap_or_default().to_string();
        if section.as_deref() != Some(here.as_str()) {
            if let Some(done) = group.take() {
                page = page.child(done);
            }
            page = page.child(section_title_owned(here.clone()));
            section = Some(here);
            group = Some(card_group());
        } else if let Some(g) = group.take() {
            group = Some(g.child(row_divider()));
        }
        let row_el = setting_row(shell, ui, i, setting, now);
        group = group.map(|g| g.child(row_el));
    }
    if let Some(done) = group {
        page = page.child(done);
    }
    page.child(text(format!("The settings below are this computer's. The ones {phone} doesn't have stay as they are here."), font(13.0, TEXT_SECONDARY).line_height(1.4)).margin(22.0, 0.0, 4.0, 6.0))
}

// a section heading in the phone's own words, styled like the window's own
fn section_title_owned<'a>(label: String) -> El<'a> {
    text(label, bold(12.5, TEXT_SECONDARY).tracking(0.01)).margin(18.0, 0.0, 8.0, 8.0)
}

// one setting as the phone describes it, a choice as a list of options or a slider with its range
fn setting_row<'a>(shell: &mut Shell, ui: &mut Ui, i: usize, setting: &Value, now: f32) -> El<'a> {
    let key = setting.get("key").and_then(Value::as_str).unwrap_or_default().to_string();
    let title = setting.get("title").and_then(Value::as_str).unwrap_or_default().to_string();
    match setting.get("type").and_then(Value::as_str) {
        Some("slider") => {
            let value = setting.get("value").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let min = setting.get("min").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let max = setting.get("max").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let step = setting.get("step").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            let (el, changed) = slider_row(ui, id_at("ps-slider", i), title, format!("{value:.0}"), value, min, max, step);
            if let Some(v) = changed {
                change(shell, i, &key, Value::from(v as f64), now, true);
            }
            el
        }
        _ => {
            let current = setting.get("value").and_then(Value::as_str).unwrap_or_default().to_string();
            let options: Vec<(String, String)> = setting
                .get("options")
                .and_then(Value::as_array)
                .map(|o| o.iter().filter_map(|opt| Some((opt.get("value")?.as_str()?.to_string(), opt.get("label")?.as_str()?.to_string()))).collect())
                .unwrap_or_default();
            let mut block = col().w_full().px(14.0).py(10.0).gap(4.0).child(text(title, bold(14.0, TEXT)).margin(0.0, 0.0, 4.0, 0.0));
            for (k, (value, label)) in options.into_iter().enumerate() {
                let me = id_at("ps-option", i * 64 + k);
                let on = value == current;
                if ui.clicked(me) && !on {
                    change(shell, i, &key, Value::from(value.clone()), now, false);
                }
                let lit = hover(ui, me);
                block = block.child(
                    row()
                        .id(me)
                        .h(40.0)
                        .px(12.0)
                        .radius(14.0)
                        .align_center()
                        .justify_between()
                        .bg(Color::WHITE.with_alpha(if on { 0.08 } else { 0.04 * lit }))
                        .child(text(label, font(13.5, TEXT)))
                        .child(
                            div()
                                .size(18.0, 18.0)
                                .radius(9.0)
                                .stroke(2.0, if on { Color::WHITE } else { Color::WHITE.with_alpha(0.3) })
                                .center()
                                .child_if(on, || div().size(8.0, 8.0).radius(4.0).bg(Color::WHITE)),
                        ),
                );
            }
            block
        }
    }
}

// shows the new value at once and sends it, a choice straight away and a slider no more often than every SEND_EVERY
fn change(shell: &mut Shell, i: usize, key: &str, value: Value, now: f32, sliding: bool) {
    let state = &mut shell.phone_settings;
    if let Some(slot) = state.list.as_mut().and_then(|l| l.get_mut(i)) {
        slot["value"] = value.clone();
    }
    if sliding && now - state.sent_at < SEND_EVERY {
        state.pending = Some((key.to_string(), value));
        return;
    }
    state.pending = None;
    state.sent_at = now;
    shell.backend.link_remote_settings(Some((key.to_string(), value)));
}

// the cover over this computer's own settings while a phone's are shown, taking their clicks so nothing here changes by mistake
pub(super) fn dead<'a>(body: El<'a>) -> El<'a> {
    div().w_full().child(body.opacity(0.35)).child(div().id(id("sp-dead")).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
}
