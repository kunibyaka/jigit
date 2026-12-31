//! Local configuration and secret storage.
//!
//! Account metadata lives in a human-readable JSON file under the platform
//! config directory. Tokens are kept in the OS keyring when available, with a
//! `0600` file fallback for headless or misconfigured environments.

use crate::i18n::Language;
use crate::model::{Account, Workspace};
use crate::shortcuts::KeyBindings;
use crate::theme::{Accent, Density, ThemeMode};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

const SERVICE: &str = "jigit";

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("failed to resolve config directory")]
    NoConfigDir,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("keyring error: {0}")]
    Keyring(#[from] keyring::Error),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub accounts: Vec<Account>,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub keybindings: KeyBindings,
    #[serde(default)]
    pub vim_mode: bool,
    #[serde(default)]
    pub demo_enabled: bool,
    #[serde(default)]
    pub ui: UiPrefs,
    /// Background refresh interval in seconds (minimum 30).
    #[serde(default = "default_auto_refresh_secs")]
    pub auto_refresh_secs: u64,
    /// Maximum number of HTTP response pages kept in memory (0 disables the cache).
    #[serde(default = "default_cache_entries")]
    pub cache_max_entries: usize,
    /// Maximum size of cached HTTP response bodies in MiB (0 disables the cache).
    #[serde(default = "default_cache_mb")]
    pub cache_max_mb: usize,
    /// Maximum number of decoded avatar/Markdown images kept in memory.
    #[serde(default = "default_image_cache_entries")]
    pub image_cache_entries: usize,
    /// Maximum texture memory for cached images in MiB.
    #[serde(default = "default_image_cache_mb")]
    pub image_cache_mb: usize,
    /// Send a desktop notification when new unread notifications arrive.
    #[serde(default)]
    pub desktop_notifications: bool,
    /// Optional HTTP(S) proxy URL applied to all forge requests.
    #[serde(default)]
    pub proxy: String,
    /// Interface language.
    #[serde(default)]
    pub language: Language,
    /// Mouse wheel scrolling speed in points per notch (30–200).
    #[serde(default = "default_scroll_speed")]
    pub scroll_speed: f32,
    /// Accelerate scrolling during fast repeated wheel notches / touchpad flicks.
    #[serde(default = "default_scroll_acceleration")]
    pub scroll_acceleration: bool,
    /// Interface zoom factor (1.0 = 100%).
    #[serde(default = "default_ui_zoom")]
    pub ui_zoom: f32,
    /// Follow the operating system's light/dark theme preference.
    #[serde(default)]
    pub follow_system_theme: bool,
    /// Accent color override applied on top of the active theme.
    #[serde(default)]
    pub accent: Accent,
    /// Relative font size multiplier for interface text (0.8–1.3).
    #[serde(default = "default_font_scale")]
    pub font_scale: f32,
    /// Control spacing density.
    #[serde(default)]
    pub density: Density,
    /// Maximum number of release asset downloads running at the same time.
    #[serde(default = "default_parallel_downloads")]
    pub max_parallel_downloads: usize,
    /// Per-download speed cap in KiB/s (0 = unlimited).
    #[serde(default)]
    pub download_speed_limit_kb: usize,
    /// Hide the main window into the system tray when closed.
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            theme: ThemeMode::default(),
            keybindings: KeyBindings::default(),
            vim_mode: false,
            demo_enabled: false,
            ui: UiPrefs::default(),
            auto_refresh_secs: default_auto_refresh_secs(),
            cache_max_entries: default_cache_entries(),
            cache_max_mb: default_cache_mb(),
            image_cache_entries: default_image_cache_entries(),
            image_cache_mb: default_image_cache_mb(),
            desktop_notifications: false,
            proxy: String::new(),
            language: Language::English,
            scroll_speed: default_scroll_speed(),
            scroll_acceleration: default_scroll_acceleration(),
            ui_zoom: default_ui_zoom(),
            follow_system_theme: false,
            accent: Accent::default(),
            font_scale: default_font_scale(),
            density: Density::default(),
            max_parallel_downloads: default_parallel_downloads(),
            download_speed_limit_kb: 0,
            close_to_tray: default_close_to_tray(),
        }
    }
}

fn default_auto_refresh_secs() -> u64 {
    300
}

fn default_cache_entries() -> usize {
    256
}

fn default_cache_mb() -> usize {
    6
}

fn default_image_cache_entries() -> usize {
    32
}

fn default_image_cache_mb() -> usize {
    16
}

/// Default wheel notch scroll distance in points. Touchpad Point events are
/// multiplied by `scroll_speed / DEFAULT_SCROLL_SPEED`, so 64 means 1×.
pub const DEFAULT_SCROLL_SPEED: f32 = 64.0;

fn default_scroll_speed() -> f32 {
    DEFAULT_SCROLL_SPEED
}

fn default_scroll_acceleration() -> bool {
    true
}

fn default_font_scale() -> f32 {
    1.0
}

fn default_ui_zoom() -> f32 {
    1.0
}

fn default_parallel_downloads() -> usize {
    2
}

fn default_close_to_tray() -> bool {
    false
}

/// A repository explicitly followed in the top-level Issues / Pull requests views.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackedRepo {
    pub account_id: String,
    pub full_name: String,
}

/// A repository remembered with its local clone path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoLocalLink {
    pub account_id: String,
    pub full_name: String,
    pub path: String,
}

/// A notification hidden locally until a timestamp (seconds since epoch).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnoozedNotification {
    pub key: String,
    pub until: i64,
}

/// Unfinished issue/pull request composer form persisted between launches.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ComposeDraft {
    pub mode: String,
    pub account_id: String,
    pub repo: String,
    pub title: String,
    pub body: String,
    pub head: String,
    pub base: String,
    pub draft: bool,
    pub push_local: bool,
    pub local_path: String,
    pub remote: String,
}

/// Non-secret interface preferences persisted between launches.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UiPrefs {
    #[serde(default = "default_view")]
    pub view: String,
    #[serde(default)]
    pub repo_filter: Option<String>,
    #[serde(default = "default_repo_sort")]
    pub repo_sort: String,
    #[serde(default = "default_notification_filter")]
    pub notification_filter: String,
    #[serde(default)]
    pub notification_forge: Option<String>,
    #[serde(default)]
    pub search: String,
    #[serde(default)]
    pub active_account: Option<String>,
    #[serde(default)]
    pub tracked_repos: Vec<TrackedRepo>,
    #[serde(default = "default_notification_grouped")]
    pub notification_grouped: bool,
    #[serde(default)]
    pub saved_searches: Vec<String>,
    /// Last local repository path used by the Local working copy panel.
    #[serde(default)]
    pub local_git_path: String,
    /// Repository full names whose notifications are muted locally.
    #[serde(default)]
    pub muted_notification_repos: Vec<String>,
    /// `account_id:notification_id` keys of muted notification threads.
    #[serde(default)]
    pub muted_notification_threads: Vec<String>,
    /// Locally snoozed notification threads with their expiry.
    #[serde(default)]
    pub snoozed_notifications: Vec<SnoozedNotification>,
    /// Recent global search queries (newest first).
    #[serde(default)]
    pub search_history: Vec<String>,
    /// Local clone paths linked to individual repositories.
    #[serde(default)]
    pub local_repo_links: Vec<RepoLocalLink>,
    /// `account_id:notification_id` keys marked unread locally.
    #[serde(default)]
    pub locally_unread_notifications: Vec<String>,
    /// Render commit/PR diffs in two columns instead of unified format.
    #[serde(default)]
    pub side_by_side_diff: bool,
    /// Width of the left sidebar in points; below ~140 it shows icons only.
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    /// Persisted unfinished comment drafts keyed by item key.
    #[serde(default)]
    pub comment_drafts: HashMap<String, String>,
    /// Optional custom sidebar background color as RGB bytes.
    #[serde(default)]
    pub sidebar_color: Option<[u8; 3]>,
    /// Persisted unfinished issue/pull request composer draft.
    #[serde(default)]
    pub compose_draft: Option<ComposeDraft>,
    /// Check GitHub Releases for a newer Jigit on startup.
    #[serde(default = "default_check_updates")]
    pub check_updates: bool,
    /// Unix timestamp of the last update check.
    #[serde(default)]
    pub last_update_check: i64,
}

fn default_sidebar_width() -> f32 {
    64.0
}

fn default_check_updates() -> bool {
    true
}

impl Default for UiPrefs {
    fn default() -> Self {
        Self {
            view: default_view(),
            repo_filter: None,
            repo_sort: default_repo_sort(),
            notification_filter: default_notification_filter(),
            notification_forge: None,
            search: String::new(),
            active_account: None,
            tracked_repos: Vec::new(),
            notification_grouped: default_notification_grouped(),
            saved_searches: Vec::new(),
            local_git_path: String::new(),
            muted_notification_repos: Vec::new(),
            muted_notification_threads: Vec::new(),
            snoozed_notifications: Vec::new(),
            search_history: Vec::new(),
            local_repo_links: Vec::new(),
            locally_unread_notifications: Vec::new(),
            side_by_side_diff: false,
            sidebar_width: default_sidebar_width(),
            comment_drafts: HashMap::new(),
            sidebar_color: None,
            compose_draft: None,
            check_updates: default_check_updates(),
            last_update_check: 0,
        }
    }
}

fn default_notification_grouped() -> bool {
    true
}

fn default_view() -> String {
    "dashboard".to_owned()
}

fn default_notification_filter() -> String {
    "all".to_owned()
}

fn default_repo_sort() -> String {
    "updated".to_owned()
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_path();
        let mut config: Self = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        config.keybindings.normalize();
        config
    }

    pub fn save(&self) -> Result<(), StorageError> {
        let path = config_path();
        write_json(&path, self)
    }
}

fn config_dir() -> Result<PathBuf, StorageError> {
    // Portable installs and tests can redirect all state to an explicit folder.
    if let Some(dir) = std::env::var_os("JIGIT_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    dirs::config_dir()
        .map(|dir| dir.join("jigit"))
        .ok_or(StorageError::NoConfigDir)
}

fn config_path() -> PathBuf {
    config_dir()
        .map(|dir| dir.join("accounts.json"))
        .unwrap_or_else(|_| PathBuf::from("accounts.json"))
}

fn workspace_cache_path(account_id: &str) -> Result<PathBuf, StorageError> {
    let key: String = account_id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    Ok(config_dir()?.join("cache").join(format!("{key}.json")))
}

/// Load the last successful workspace snapshot for an account, if any.
pub fn load_workspace_cache(account_id: &str) -> Option<Workspace> {
    let path = workspace_cache_path(account_id).ok()?;
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Persist the latest workspace snapshot so the next launch can render
/// repositories and notifications immediately while the network refresh runs.
pub fn save_workspace_cache(account_id: &str, workspace: &Workspace) -> Result<(), StorageError> {
    let json = serde_json::to_string(workspace)?;
    save_workspace_cache_json(account_id, &json)
}

/// Persist an already-serialized workspace snapshot. The worker serializes on
/// its own thread and only moves the JSON string to the blocking file write,
/// avoiding a full `Workspace` clone just to save the cache.
pub fn save_workspace_cache_json(account_id: &str, json: &str) -> Result<(), StorageError> {
    let path = workspace_cache_path(account_id)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, json)?;
    restrict_permissions(&path);
    Ok(())
}

/// Delete the cached workspace snapshot (for example after removing an account).
pub fn remove_workspace_cache(account_id: &str) -> Result<(), StorageError> {
    let path = workspace_cache_path(account_id)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(StorageError::Io(err)),
    }
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_string_pretty(value)?;
    fs::write(path, data)?;
    restrict_permissions(path);
    Ok(())
}

/// Serialized metadata for a queued or paused release download.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PersistedDownload {
    pub account_id: String,
    #[serde(default)]
    pub repo_full_name: String,
    #[serde(default)]
    pub release_tag: String,
    pub url: String,
    pub filename: String,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub partial_path: Option<String>,
    #[serde(default)]
    pub downloaded: u64,
    #[serde(default)]
    pub total: Option<u64>,
    #[serde(default)]
    pub paused: bool,
}

fn downloads_path() -> Result<PathBuf, StorageError> {
    Ok(config_dir()?.join("downloads.json"))
}

/// Load the persisted download queue, returning an empty list when missing or corrupt.
pub fn load_download_queue() -> Vec<PersistedDownload> {
    let Ok(path) = downloads_path() else {
        return Vec::new();
    };
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Persist the serialized download queue on the worker thread.
pub fn save_download_queue_json(json: &str) -> Result<(), StorageError> {
    let path = downloads_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, json)?;
    restrict_permissions(&path);
    Ok(())
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(metadata) = fs::metadata(path) {
        let mut perms = metadata.permissions();
        perms.set_mode(0o600);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

/// Token storage backed by the OS keyring, falling back to a private file.
#[derive(Clone, Debug)]
pub struct TokenStore {
    fallback_path: PathBuf,
}

impl Default for TokenStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TokenStore {
    pub fn new() -> Self {
        Self {
            fallback_path: config_dir()
                .map(|dir| dir.join("tokens.local.json"))
                .unwrap_or_else(|_| PathBuf::from("tokens.local.json")),
        }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        if let Ok(entry) = keyring::Entry::new(SERVICE, key)
            && let Ok(token) = entry.get_password()
            && !token.is_empty()
        {
            return Some(token);
        }
        self.read_fallback().get(key).cloned()
    }

    pub fn set(&self, key: &str, token: &str) -> Result<(), StorageError> {
        match keyring::Entry::new(SERVICE, key) {
            Ok(entry) => match entry.set_password(token) {
                Ok(()) => Ok(()),
                Err(_) => self.write_fallback_entry(key, token),
            },
            Err(_) => self.write_fallback_entry(key, token),
        }
    }

    pub fn delete(&self, key: &str) -> Result<(), StorageError> {
        if let Ok(entry) = keyring::Entry::new(SERVICE, key) {
            let _ = entry.delete_credential();
        }
        let mut map = self.read_fallback();
        if map.remove(key).is_some() {
            write_json(&self.fallback_path, &map)?;
        }
        Ok(())
    }

    fn read_fallback(&self) -> HashMap<String, String> {
        fs::read_to_string(&self.fallback_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write_fallback_entry(&self, key: &str, token: &str) -> Result<(), StorageError> {
        let mut map = self.read_fallback();
        map.insert(key.to_owned(), token.to_owned());
        write_json(&self.fallback_path, &map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip() {
        let user = crate::model::RemoteUser {
            username: "alice".into(),
            display_name: Some("Alice".into()),
            avatar_url: None,
            token_scopes: Vec::new(),
        };
        let account = Account::from_remote(
            crate::model::ForgeKind::CODEBERG.into(),
            "codeberg.org".into(),
            user,
        );
        let mut keybindings = KeyBindings::default();
        keybindings.set(
            crate::shortcuts::ShortcutAction::Search,
            "Ctrl+Shift+F".into(),
        );
        let config = AppConfig {
            accounts: vec![account.clone()],
            theme: ThemeMode::Dark,
            keybindings,
            vim_mode: true,
            demo_enabled: true,
            ui: UiPrefs {
                view: "notifications".into(),
                repo_filter: Some("codeberg".into()),
                repo_sort: "stars".into(),
                notification_filter: "unread".into(),
                notification_forge: Some("github".into()),
                search: "release".into(),
                active_account: Some("codeberg:codeberg.org:alice".into()),
                tracked_repos: vec![TrackedRepo {
                    account_id: "codeberg:codeberg.org:alice".into(),
                    full_name: "alice/demo".into(),
                }],
                ..UiPrefs::default()
            },
            ..AppConfig::default()
        };
        let json = serde_json::to_string(&config).unwrap();
        let decoded: AppConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.accounts.len(), 1);
        assert_eq!(decoded.accounts[0].id, account.id);
        assert_eq!(decoded.theme, ThemeMode::Dark);
        assert!(decoded.vim_mode);
        assert_eq!(
            decoded
                .keybindings
                .binding(crate::shortcuts::ShortcutAction::Search),
            "Ctrl+Shift+F"
        );
        assert_eq!(decoded.ui.view, "notifications");
        assert_eq!(decoded.ui.repo_filter.as_deref(), Some("codeberg"));
        assert_eq!(decoded.ui.repo_sort, "stars");
        assert_eq!(decoded.ui.search, "release");
        assert_eq!(decoded.ui.tracked_repos.len(), 1);
        assert_eq!(
            decoded.ui.active_account.as_deref(),
            Some("codeberg:codeberg.org:alice")
        );
        assert!(!json.contains("access_token"));
        assert!(!json.contains("refresh_token"));
        assert!(!json.contains("secret"));
    }

    #[test]
    fn older_configs_without_ui_prefs_still_load() {
        let config: AppConfig =
            serde_json::from_str(r#"{"accounts":[],"theme":"Light","demo_enabled":true}"#).unwrap();
        assert_eq!(config.ui.view, "dashboard");
        assert_eq!(config.ui.notification_filter, "all");
        assert_eq!(config.ui.repo_sort, "updated");
        assert!(config.ui.notification_forge.is_none());
        assert!(config.ui.active_account.is_none());
        assert!(config.ui.tracked_repos.is_empty());
        assert_eq!(
            config
                .keybindings
                .binding(crate::shortcuts::ShortcutAction::CopyRepoLink),
            "Ctrl+Shift+C"
        );
    }
    #[test]
    fn older_configs_receive_default_network_settings() {
        let decoded: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(decoded.auto_refresh_secs, 300);
        assert_eq!(decoded.cache_max_entries, 256);
        assert_eq!(decoded.cache_max_mb, 6);
        assert_eq!(decoded.image_cache_entries, 32);
        assert_eq!(decoded.image_cache_mb, 16);
        assert!(!decoded.desktop_notifications);
        assert!(decoded.proxy.is_empty());
    }
}
