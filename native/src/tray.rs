use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread::JoinHandle;
use std::time::Duration;

use ksni::menu::{MenuItem, StandardItem};
use ksni::{Category, Icon, Status, ToolTip, Tray, TrayMethods};
use tokio::sync::{mpsc, watch};

const ICON_32_PNG: &[u8] = include_bytes!("../assets/app-icons/32x32.png");
const ICON_128_PNG: &[u8] = include_bytes!("../assets/app-icons/128x128.png");

static TRAY_ICONS: LazyLock<Vec<Icon>> = LazyLock::new(decode_tray_icons);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow(Option<String>),
    HideWindow,
    ToggleWindow(Option<String>),
    PlayPause,
    Next,
    Previous,
    Quit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraySnapshot {
    pub window_visible: bool,
    pub window_focused: bool,
    pub playing: bool,
    pub has_track: bool,
    pub track_label: String,
    pub can_next: bool,
    pub can_prev: bool,
    pub can_control: bool,
}

pub struct TrayService {
    cmd_rx: mpsc::UnboundedReceiver<TrayCommand>,
    state_tx: Option<watch::Sender<TraySnapshot>>,
    online: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TrayService {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>, initial: TraySnapshot) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = watch::channel(initial.clone());
        let online = Arc::new(AtomicBool::new(false));
        let online_thread = online.clone();
        let thread = std::thread::Builder::new()
            .name("mochy-tray".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(run_tray(initial, cmd_tx, state_rx, wake, online_thread));
            })
            .ok();
        Self {
            cmd_rx,
            state_tx: Some(state_tx),
            online,
            thread,
        }
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Acquire)
    }

    pub fn poll_commands(&mut self) -> impl Iterator<Item = TrayCommand> + '_ {
        std::iter::from_fn(move || self.cmd_rx.try_recv().ok())
    }

    pub fn publish(&self, snapshot: TraySnapshot) {
        if let Some(tx) = &self.state_tx {
            let _ = tx.send(snapshot);
        }
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.online.store(false, Ordering::Release);
        // drop the watch sender first so the background loop exits cleanly before join
        self.state_tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct MochyTray {
    snapshot: TraySnapshot,
    cmd_tx: mpsc::UnboundedSender<TrayCommand>,
    wake: Arc<dyn Fn() + Send + Sync>,
    online: Arc<AtomicBool>,
}

impl MochyTray {
    fn send(&self, cmd: TrayCommand) {
        if self.cmd_tx.send(cmd).is_ok() {
            (self.wake)();
        }
    }
}

impl Tray for MochyTray {
    fn id(&self) -> String {
        "mochy".into()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn title(&self) -> String {
        "Mochy".into()
    }

    fn status(&self) -> Status {
        Status::Active
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        TRAY_ICONS.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon_name: String::new(),
            icon_pixmap: TRAY_ICONS.clone(),
            title: "Mochy".into(),
            description: format_tooltip(&self.snapshot),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let token = read_activation_token();
        self.send(TrayCommand::ToggleWindow(token));
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        if self.snapshot.can_control && self.snapshot.has_track {
            self.send(TrayCommand::PlayPause);
        }
    }

    fn watcher_online(&self) {
        self.online.store(true, Ordering::Release);
    }

    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.online.store(false, Ordering::Release);
        true
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        if self.snapshot.has_track && !self.snapshot.track_label.is_empty() {
            items.push(
                StandardItem {
                    label: escape_dbusmenu_label(&truncate_label(&self.snapshot.track_label, 48)),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }

        let (vis_label, vis_icon, hide_action) =
            if self.snapshot.window_visible && self.snapshot.window_focused {
                ("Hide Mochy", "view-conceal-symbolic", true)
            } else {
                ("Show Mochy", "view-restore-symbolic", false)
            };
        items.push(
            StandardItem {
                label: vis_label.into(),
                icon_name: vis_icon.into(),
                activate: Box::new(move |this: &mut Self| {
                    if hide_action {
                        this.send(TrayCommand::HideWindow);
                    } else {
                        let token = read_activation_token();
                        this.send(TrayCommand::ShowWindow(token));
                    }
                }),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);

        let (play_label, play_icon) = if self.snapshot.playing {
            ("Pause", "media-playback-pause-symbolic")
        } else {
            ("Play", "media-playback-start-symbolic")
        };
        items.push(
            StandardItem {
                label: play_label.into(),
                icon_name: play_icon.into(),
                enabled: self.snapshot.can_control && self.snapshot.has_track,
                activate: Box::new(|this: &mut Self| this.send(TrayCommand::PlayPause)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Next".into(),
                icon_name: "media-skip-forward-symbolic".into(),
                enabled: self.snapshot.can_control && self.snapshot.can_next,
                activate: Box::new(|this: &mut Self| this.send(TrayCommand::Next)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: "Previous".into(),
                icon_name: "media-skip-backward-symbolic".into(),
                enabled: self.snapshot.can_control && self.snapshot.can_prev,
                activate: Box::new(|this: &mut Self| this.send(TrayCommand::Previous)),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: "Quit".into(),
                icon_name: "application-exit-symbolic".into(),
                activate: Box::new(|this: &mut Self| this.send(TrayCommand::Quit)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

async fn run_tray(
    initial: TraySnapshot,
    cmd_tx: mpsc::UnboundedSender<TrayCommand>,
    mut state_rx: watch::Receiver<TraySnapshot>,
    wake: Arc<dyn Fn() + Send + Sync>,
    online: Arc<AtomicBool>,
) {
    let tray = MochyTray {
        snapshot: initial,
        cmd_tx,
        wake,
        online: online.clone(),
    };
    let Ok(handle) = tray.assume_sni_available(false).spawn().await else {
        online.store(false, Ordering::Release);
        return;
    };
    online.store(true, Ordering::Release);

    while state_rx.changed().await.is_ok() {
        let next = state_rx.borrow_and_update().clone();
        let _ = handle.update(|t| t.snapshot = next).await;
    }
    online.store(false, Ordering::Release);
    handle.shutdown().await;
}

fn read_activation_token() -> Option<String> {
    ksni::current_xdg_activation_token().or_else(|| {
        // some compositors deliver the activation token right after dispatching the tray action
        std::thread::sleep(Duration::from_millis(1));
        ksni::current_xdg_activation_token()
    })
}

pub fn decode_tray_icons() -> Vec<Icon> {
    [ICON_32_PNG, ICON_128_PNG]
        .into_iter()
        .filter_map(decode_png_argb32)
        .collect()
}

pub fn decode_png_argb32(bytes: &[u8]) -> Option<Icon> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    let mut data = img.into_raw();
    rgba_to_argb32(&mut data);
    Some(Icon {
        width: width as i32,
        height: height as i32,
        data,
    })
}

pub fn rgba_to_argb32(pixels: &mut [u8]) {
    for px in pixels.chunks_exact_mut(4) {
        px.rotate_right(1);
    }
}

pub fn escape_dbusmenu_label(label: &str) -> String {
    label.replace('_', "__")
}

pub fn truncate_label(label: &str, max_chars: usize) -> String {
    let mut chars = label.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

pub fn format_tooltip(snapshot: &TraySnapshot) -> String {
    if snapshot.has_track && !snapshot.track_label.is_empty() {
        snapshot.track_label.clone()
    } else {
        "Mochy Music".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_icons_decode_as_argb32() {
        let icons = decode_tray_icons();
        assert_eq!(icons.len(), 2);
        assert_eq!((icons[0].width, icons[0].height), (32, 32));
        assert_eq!((icons[1].width, icons[1].height), (128, 128));
        for icon in icons {
            assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
        }
    }

    #[test]
    fn rgba_to_argb32_swizzles_bytes() {
        let mut buf = vec![10, 20, 30, 255, 1, 2, 3, 128];
        rgba_to_argb32(&mut buf);
        assert_eq!(buf, vec![255, 10, 20, 30, 128, 1, 2, 3]);
    }

    #[test]
    fn escape_dbusmenu_label_doubles_underscores() {
        assert_eq!(escape_dbusmenu_label("lofi_beats_01"), "lofi__beats__01");
    }

    #[test]
    fn truncate_label_clips_long_titles() {
        assert_eq!(truncate_label("Short title", 20), "Short title");
        assert_eq!(truncate_label("Very long song name here", 9), "Very long…");
    }

    #[test]
    fn tooltip_falls_back_when_stopped() {
        let snap = TraySnapshot::default();
        assert_eq!(format_tooltip(&snap), "Mochy Music");
        let playing = TraySnapshot {
            has_track: true,
            track_label: "Bairan — Banjaare".into(),
            ..Default::default()
        };
        assert_eq!(format_tooltip(&playing), "Bairan — Banjaare");
    }
}
