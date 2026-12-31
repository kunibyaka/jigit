//! System tray integration.
//!
//! On Linux this implements the freedesktop/KDE StatusNotifierItem protocol
//! through `ksni`, which works on both Wayland and X11 panels. Other platforms
//! get a no-op handle so the rest of the app stays portable.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// Actions emitted by the tray icon and menu; processed on the GUI thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Refresh,
    MarkAllRead,
    OpenNotifications,
    OpenDownloads,
    OpenSettings,
    Quit,
}

#[derive(Clone)]
pub struct TrayHandle {
    #[cfg(target_os = "linux")]
    inner: Option<ksni::blocking::Handle<TrayState>>,
    actions: Arc<Mutex<VecDeque<TrayAction>>>,
}

impl TrayHandle {
    /// Start the tray service in the background. If no StatusNotifier host or
    /// D-Bus session is available the handle becomes a harmless no-op.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let actions = Arc::new(Mutex::new(VecDeque::new()));
        if std::env::var_os("JIGIT_DISABLE_TRAY").is_some_and(|value| !value.is_empty()) {
            return Self {
                #[cfg(target_os = "linux")]
                inner: None,
                actions,
            };
        }
        #[cfg(target_os = "linux")]
        {
            use ksni::blocking::TrayMethods;
            let state = TrayState {
                actions: Arc::clone(&actions),
                wake: Arc::new(wake),
                unread: 0,
            };
            let inner = match state.assume_sni_available(true).spawn() {
                Ok(handle) => Some(handle),
                Err(err) => {
                    eprintln!("jigit: system tray unavailable: {err}");
                    None
                }
            };
            Self { inner, actions }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = wake;
            Self { actions }
        }
    }

    pub fn is_active(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.inner.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// Drain pending tray actions (called once per GUI frame).
    pub fn take_actions(&self) -> Vec<TrayAction> {
        let mut queue = self
            .actions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queue.drain(..).collect()
    }

    /// Update the unread badge shown in the tooltip, title and menu.
    pub fn set_unread(&self, unread: usize) {
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.inner {
            handle.update(|state: &mut TrayState| {
                state.unread = unread;
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = unread;
    }

    /// Remove the tray icon from the panel (called on application exit).
    pub fn shutdown(&self) {
        #[cfg(target_os = "linux")]
        if let Some(handle) = &self.inner {
            handle.shutdown().wait();
        }
    }
}

#[cfg(target_os = "linux")]
pub struct TrayState {
    actions: Arc<Mutex<VecDeque<TrayAction>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    unread: usize,
}

#[cfg(target_os = "linux")]
impl TrayState {
    fn emit(&self, action: TrayAction) {
        if let Ok(mut queue) = self.actions.lock() {
            queue.push_back(action);
        }
        (self.wake)();
    }

    fn status_text(&self) -> Option<String> {
        (self.unread > 0).then(|| crate::tr_fmt!("{} unread notifications", self.unread))
    }
}

#[cfg(target_os = "linux")]
impl ksni::Tray for TrayState {
    fn id(&self) -> String {
        "jigit".into()
    }

    fn title(&self) -> String {
        match self.status_text() {
            Some(status) => format!("jigit — {status}"),
            None => "jigit".into(),
        }
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon {
            width: 64,
            height: 64,
            data: crate::icon::argb32(64),
        }]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            icon_name: "jigit".into(),
            icon_pixmap: self.icon_pixmap(),
            title: "jigit".into(),
            description: self
                .status_text()
                .unwrap_or_else(|| crate::i18n::tr("No unread notifications").to_owned()),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        self.emit(TrayAction::Show);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};
        let mut items: Vec<MenuItem<Self>> = Vec::new();
        items.push(
            StandardItem {
                label: crate::i18n::tr("Show Jigit").into(),
                icon_name: "window-new".into(),
                activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::Show)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: crate::i18n::tr("Notifications").into(),
                icon_name: "mail-unread".into(),
                activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::OpenNotifications)),
                ..Default::default()
            }
            .into(),
        );
        if let Some(status) = self.status_text() {
            items.push(
                StandardItem {
                    label: status,
                    enabled: false,
                    activate: Box::new(|_, _| {}),
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: crate::i18n::tr("Mark all read").into(),
                    activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::MarkAllRead)),
                    ..Default::default()
                }
                .into(),
            );
        }
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: crate::i18n::tr("Refresh all accounts").into(),
                icon_name: "view-refresh".into(),
                activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::Refresh)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: crate::i18n::tr("Downloads").into(),
                icon_name: "folder-download".into(),
                activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::OpenDownloads)),
                ..Default::default()
            }
            .into(),
        );
        items.push(
            StandardItem {
                label: crate::i18n::tr("Settings").into(),
                icon_name: "preferences-system".into(),
                activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::OpenSettings)),
                ..Default::default()
            }
            .into(),
        );
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: crate::i18n::tr("Quit Jigit").into(),
                icon_name: "application-exit".into(),
                activate: Box::new(|this: &mut Self, _| this.emit(TrayAction::Quit)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_tray_is_inactive_and_collects_actions() {
        // SAFETY: single-threaded unit test; env var only affects TrayHandle::start.
        unsafe {
            std::env::set_var("JIGIT_DISABLE_TRAY", "1");
        }
        let tray = TrayHandle::start(|| {});
        assert!(!tray.is_active());
        assert!(tray.take_actions().is_empty());
        tray.set_unread(3);
        tray.shutdown();
        // SAFETY: restore process environment for other tests.
        unsafe {
            std::env::remove_var("JIGIT_DISABLE_TRAY");
        }
    }
}
