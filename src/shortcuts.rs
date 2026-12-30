//! Configurable keyboard shortcuts.

use egui::{Context, Event, Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ShortcutAction {
    Dashboard,
    Repositories,
    Issues,
    PullRequests,
    Notifications,
    LastUpdates,
    Downloads,
    Settings,
    Refresh,
    Search,
    CopyRepoLink,
    CommandPalette,
    Back,
}

impl ShortcutAction {
    pub const ALL: [Self; 13] = [
        Self::Dashboard,
        Self::Repositories,
        Self::Issues,
        Self::PullRequests,
        Self::Notifications,
        Self::LastUpdates,
        Self::Downloads,
        Self::Settings,
        Self::Refresh,
        Self::Search,
        Self::CopyRepoLink,
        Self::CommandPalette,
        Self::Back,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Open Dashboard",
            Self::Repositories => "Open Repositories",
            Self::Issues => "Open Issues",
            Self::PullRequests => "Open Pull requests",
            Self::Notifications => "Open Notifications",
            Self::LastUpdates => "Open Last updates",
            Self::Downloads => "Open Downloads",
            Self::Settings => "Open Settings",
            Self::Refresh => "Refresh all accounts",
            Self::Search => "Focus search",
            Self::CopyRepoLink => "Copy current repository link",
            Self::CommandPalette => "Open command palette",
            Self::Back => "Go back / clear search",
        }
    }

    pub fn default_binding(self) -> &'static str {
        match self {
            Self::Dashboard => "Ctrl+1",
            Self::Repositories => "Ctrl+2",
            Self::Issues => "Ctrl+3",
            Self::PullRequests => "Ctrl+4",
            Self::Notifications => "Ctrl+5",
            Self::LastUpdates => "Ctrl+6",
            Self::Downloads => "Ctrl+7",
            Self::Settings => "Ctrl+,",
            Self::Refresh => "Ctrl+R",
            Self::Search => "Ctrl+F",
            Self::CopyRepoLink => "Ctrl+Shift+C",
            Self::CommandPalette => "Ctrl+K",
            Self::Back => "Esc",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

impl KeyChord {
    pub fn from_event(key: Key, modifiers: Modifiers) -> Option<Self> {
        if is_modifier_key(key) {
            return None;
        }
        Some(Self {
            ctrl: modifiers.ctrl || modifiers.command || modifiers.mac_cmd,
            alt: modifiers.alt,
            shift: modifiers.shift,
            key,
        })
    }

    pub fn matches_modifiers(self, modifiers: Modifiers) -> bool {
        let ctrl = modifiers.ctrl || modifiers.command || modifiers.mac_cmd;
        ctrl == self.ctrl && modifiers.alt == self.alt && modifiers.shift == self.shift
    }

    pub fn format(self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_owned());
        }
        if self.alt {
            parts.push("Alt".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        parts.push(display_key(self.key).to_owned());
        parts.join("+")
    }

    /// True when this shortcut would steal ordinary typing from a focused
    /// text field (letters/punctuation without Ctrl or Alt).
    pub fn conflicts_with_text_editing(self) -> bool {
        !self.ctrl && !self.alt && !is_function_key(self.key)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct KeyBindings {
    pub bindings: BTreeMap<ShortcutAction, String>,
}

impl Default for KeyBindings {
    fn default() -> Self {
        let bindings = ShortcutAction::ALL
            .into_iter()
            .map(|action| (action, action.default_binding().to_owned()))
            .collect();
        Self { bindings }
    }
}

impl KeyBindings {
    pub fn binding(&self, action: ShortcutAction) -> &str {
        self.bindings
            .get(&action)
            .map(String::as_str)
            .filter(|binding| !binding.trim().is_empty())
            .unwrap_or_else(|| action.default_binding())
    }

    pub fn set(&mut self, action: ShortcutAction, binding: String) {
        self.bindings.insert(action, binding);
    }

    pub fn reset_action(&mut self, action: ShortcutAction) {
        self.bindings
            .insert(action, action.default_binding().to_owned());
    }

    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    pub fn normalize(&mut self) {
        for action in ShortcutAction::ALL {
            let valid = self
                .bindings
                .get(&action)
                .and_then(|binding| parse_binding(binding))
                .is_some();
            if !valid {
                self.reset_action(action);
            }
        }
    }

    /// Find another action already using `binding`, if any.
    pub fn conflict(&self, action: ShortcutAction, binding: &str) -> Option<ShortcutAction> {
        let chord = parse_binding(binding)?;
        ShortcutAction::ALL
            .into_iter()
            .filter(|other| *other != action)
            .find(|other| parse_binding(self.binding(*other)) == Some(chord))
    }

    pub fn is_default(&self, action: ShortcutAction) -> bool {
        parse_binding(self.binding(action)) == parse_binding(action.default_binding())
    }
}

pub fn parse_binding(text: &str) -> Option<KeyChord> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let key_token = parts.pop()?;
    let key = Key::from_name(key_token).or_else(|| {
        let upper = key_token.to_ascii_uppercase();
        Key::from_name(&upper)
    })?;
    if is_modifier_key(key) {
        return None;
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" | "mod" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            _ => return None,
        }
    }
    Some(KeyChord {
        ctrl,
        alt,
        shift,
        key,
    })
}

/// Consume an exact key chord from the current frame's input events.
pub fn consume_chord(ctx: &Context, chord: KeyChord) -> bool {
    ctx.input_mut(|input| {
        let Some(index) = input.events.iter().position(|event| {
            matches!(
                event,
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if *key == chord.key && chord.matches_modifiers(*modifiers)
            )
        }) else {
            return false;
        };
        input.events.remove(index);
        true
    })
}

/// Consume the next non-modifier key press while recording a shortcut.
pub fn capture_chord(ctx: &Context) -> Option<KeyChord> {
    ctx.input_mut(|input| {
        let index = input.events.iter().position(|event| {
            matches!(
                event,
                Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    ..
                } if !is_modifier_key(*key)
            )
        })?;
        match input.events.remove(index) {
            Event::Key { key, modifiers, .. } => KeyChord::from_event(key, modifiers),
            _ => None,
        }
    })
}

fn display_key(key: Key) -> &'static str {
    match key {
        Key::Escape => "Esc",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::Space => "Space",
        Key::Comma => ",",
        Key::Period => ".",
        Key::Slash => "/",
        Key::Backslash => "\\",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Backtick => "`",
        Key::Minus => "-",
        Key::Equals => "=",
        Key::Plus => "Plus",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::Colon => ":",
        other => other.name(),
    }
}

fn is_modifier_key(key: Key) -> bool {
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
            | Key::Fn
    )
}

fn is_function_key(key: Key) -> bool {
    let name = key.name();
    name.strip_prefix('F')
        .is_some_and(|rest| !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_are_valid_and_roundtrip() {
        let bindings = KeyBindings::default();
        for action in ShortcutAction::ALL {
            let chord = parse_binding(bindings.binding(action))
                .unwrap_or_else(|| panic!("invalid default for {action:?}"));
            assert_eq!(chord.format(), bindings.binding(action));
            assert_eq!(parse_binding(&chord.format()), Some(chord));
        }
    }

    #[test]
    fn parses_common_shortcuts() {
        let copy = parse_binding("Ctrl+Shift+C").unwrap();
        assert!(copy.ctrl && copy.shift && !copy.alt);
        assert_eq!(copy.key, Key::C);
        assert_eq!(copy.format(), "Ctrl+Shift+C");

        let settings = parse_binding("Ctrl+,").unwrap();
        assert!(settings.ctrl);
        assert_eq!(settings.key, Key::Comma);

        let escape = parse_binding("Esc").unwrap();
        assert!(!escape.ctrl && !escape.alt && !escape.shift);
        assert_eq!(escape.key, Key::Escape);
        assert_eq!(escape.format(), "Esc");

        assert_eq!(parse_binding("F5").unwrap().key, Key::F5);
        assert!(parse_binding("").is_none());
        assert!(parse_binding("Ctrl+").is_none());
        assert!(parse_binding("Ctrl+NotAKey").is_none());
    }

    #[test]
    fn detects_conflicts_and_normalizes_invalid_bindings() {
        let mut bindings = KeyBindings::default();
        bindings.set(ShortcutAction::Search, "Ctrl+Shift+C".to_owned());
        assert_eq!(
            bindings.conflict(ShortcutAction::CopyRepoLink, "ctrl+shift+c"),
            Some(ShortcutAction::Search)
        );
        assert_eq!(
            bindings.conflict(ShortcutAction::CopyRepoLink, "Ctrl+Alt+C"),
            None
        );
        bindings.set(ShortcutAction::Search, "not a key".to_owned());
        bindings.normalize();
        assert_eq!(
            bindings.binding(ShortcutAction::Search),
            ShortcutAction::Search.default_binding()
        );
    }

    #[test]
    fn bindings_roundtrip_through_json() {
        let mut bindings = KeyBindings::default();
        bindings.set(ShortcutAction::CopyRepoLink, "Alt+Shift+L".to_owned());
        let json = serde_json::to_string(&bindings).unwrap();
        let decoded: KeyBindings = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.binding(ShortcutAction::CopyRepoLink), "Alt+Shift+L");
        let partial: KeyBindings = serde_json::from_str(r#"{"copy-repo-link":"F9"}"#).unwrap();
        assert_eq!(partial.binding(ShortcutAction::CopyRepoLink), "F9");
        assert_eq!(partial.binding(ShortcutAction::Dashboard), "Ctrl+1");
    }
}
