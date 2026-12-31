//! In-app update checks and self-update for the Linux AppImage.
//!
//! The worker performs all network and file I/O. Only the small GitHub
//! Releases JSON is parsed here, along with pure version/checksum helpers.

use reqwest::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// GitHub Releases endpoint for the latest published Jigit release.
pub const DEFAULT_RELEASE_API: &str =
    "https://api.github.com/repos/kunibyaka/jigit/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub available: bool,
    pub release_url: String,
    pub notes: String,
    pub asset: Option<UpdateAsset>,
    pub checksum_url: Option<String>,
    pub checksum_name: Option<String>,
    pub appimage_path: Option<String>,
    pub can_self_update: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledUpdate {
    pub version: String,
    pub path: String,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// True when automatic update checks are disabled for this process/tests.
pub fn auto_check_disabled() -> bool {
    std::env::var_os("JIGIT_DISABLE_UPDATE_CHECK").is_some_and(|value| !value.is_empty())
}

/// Find the currently running AppImage, if Jigit is running from one.
pub fn appimage_path() -> Option<PathBuf> {
    let env_value = std::env::var_os("APPIMAGE");
    let current = std::env::current_exe().ok();
    detect_appimage_path(
        env_value.as_deref().and_then(|value| value.to_str()),
        current.as_deref(),
    )
}

pub fn detect_appimage_path(
    appimage_env: Option<&str>,
    current_exe: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(path) = appimage_env.map(str::trim).filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let current = current_exe?;
    let name = current.file_name()?.to_string_lossy();
    if name.to_ascii_lowercase().ends_with(".appimage") {
        Some(current.to_path_buf())
    } else {
        None
    }
}

/// Parse a leading numeric `vX.Y.Z` version into comparable components.
pub fn parse_version(text: &str) -> Vec<u64> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let prefix: String = text
        .chars()
        .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
        .collect();
    let mut parts: Vec<u64> = prefix
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0))
        .collect();
    while parts.len() < 3 {
        parts.push(0);
    }
    parts
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    parse_version(latest) > parse_version(current)
}

/// True when the periodic startup check interval (6 hours) has elapsed.
pub fn check_due(last_check_unix: i64, now_unix: i64) -> bool {
    last_check_unix <= 0 || now_unix.saturating_sub(last_check_unix) >= 6 * 60 * 60
}

/// Parse an asset checksum from `sha256sum` output, matching `asset_name`.
pub fn expected_sha256(checksums: &str, asset_name: &str) -> Option<String> {
    let mut first_hash: Option<String> = None;
    for line in checksums.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            continue;
        }
        let hash = hash.to_ascii_lowercase();
        let rest: Vec<&str> = parts.collect();
        let name = rest
            .join(" ")
            .trim_start_matches('*')
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_owned();
        if name == asset_name || line.ends_with(asset_name) {
            return Some(hash);
        }
        if name.is_empty() && first_hash.is_none() {
            first_hash = Some(hash);
        }
    }
    first_hash
}

/// Pick the release asset matching the current OS/architecture.
pub fn select_platform_asset(assets: &[UpdateAsset], os: &str, arch: &str) -> Option<UpdateAsset> {
    let arch_names: Vec<&str> = match arch {
        "x86_64" | "amd64" => vec!["x86_64", "amd64"],
        "aarch64" | "arm64" => vec!["aarch64", "arm64"],
        other => vec![other],
    };
    let mut matching: Vec<UpdateAsset> = assets
        .iter()
        .filter(|asset| {
            let name = asset.name.to_ascii_lowercase();
            match os {
                "linux" => name.ends_with(".appimage"),
                "windows" => name.ends_with(".zip") && name.contains("windows"),
                "macos" => {
                    name.ends_with(".dmg")
                        && arch_names
                            .iter()
                            .any(|arch_name| name.contains(&format!("-{arch_name}.dmg")))
                }
                _ => false,
            }
        })
        .cloned()
        .collect();
    matching.sort_by_key(|asset| {
        let name = asset.name.to_ascii_lowercase();
        if arch_names.iter().any(|arch_name| name.contains(arch_name)) {
            0
        } else {
            1
        }
    });
    matching.into_iter().next()
}

pub async fn check_for_update(
    http: &Client,
    api_url: &str,
    current_version: &str,
    appimage_path: Option<PathBuf>,
) -> Result<UpdateInfo, String> {
    let response = http
        .get(api_url)
        .header(reqwest::header::USER_AGENT, crate::forge::USER_AGENT)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| format!("update check failed: {err}"))?;
    let status = response.status();
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err("No releases have been published yet.".into());
    }
    if !status.is_success() {
        return Err(format!("GitHub API returned HTTP {status}"));
    }
    let raw: Value = response
        .json()
        .await
        .map_err(|err| format!("could not parse release metadata: {err}"))?;
    let tag = raw
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if tag.is_empty() {
        return Err("latest release has no tag name".into());
    }
    let latest_version = tag.trim_start_matches(['v', 'V']).to_owned();
    let release_url = raw
        .get("html_url")
        .and_then(Value::as_str)
        .unwrap_or("https://github.com/kunibyaka/jigit/releases")
        .to_owned();
    let notes = raw
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let assets: Vec<UpdateAsset> = raw
        .get("assets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|asset| {
            let name = asset.get("name").and_then(Value::as_str)?.to_owned();
            let download_url = asset
                .get("browser_download_url")
                .and_then(Value::as_str)?
                .to_owned();
            let size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
            Some(UpdateAsset {
                name,
                download_url,
                size,
            })
        })
        .collect();
    let asset = select_platform_asset(&assets, std::env::consts::OS, std::env::consts::ARCH);
    let checksum_asset = assets.iter().find(|asset| {
        let name = asset.name.to_ascii_lowercase();
        name == "sha256sums" || name == "sha256sums.txt" || name.ends_with(".sha256")
    });
    let available = is_newer_version(&latest_version, current_version);
    let appimage_path = appimage_path.filter(|path| path.is_file());
    let can_self_update = available
        && std::env::consts::OS == "linux"
        && asset.is_some()
        && checksum_asset.is_some()
        && appimage_path.is_some();
    Ok(UpdateInfo {
        current_version: current_version.to_owned(),
        latest_version,
        available,
        release_url,
        notes,
        asset,
        checksum_url: checksum_asset.map(|asset| asset.download_url.clone()),
        checksum_name: checksum_asset.map(|asset| asset.name.clone()),
        appimage_path: appimage_path.map(|path| path.to_string_lossy().into_owned()),
        can_self_update,
    })
}

/// Download, verify and atomically replace the running AppImage.
pub async fn install_update(http: &Client, info: &UpdateInfo) -> Result<InstalledUpdate, String> {
    let asset = info
        .asset
        .as_ref()
        .ok_or_else(|| "release has no .AppImage asset".to_owned())?;
    let appimage_path = info
        .appimage_path
        .as_ref()
        .map(PathBuf::from)
        .ok_or_else(|| "Jigit is not running from an AppImage; update manually".to_owned())?;
    if !appimage_path.is_file() {
        return Err(format!(
            "current AppImage was not found: {}",
            appimage_path.display()
        ));
    }
    let checksum_url = info
        .checksum_url
        .as_ref()
        .ok_or_else(|| "release does not publish SHA256SUMS".to_owned())?;
    let checksum_text = http
        .get(checksum_url)
        .header(reqwest::header::USER_AGENT, crate::forge::USER_AGENT)
        .send()
        .await
        .map_err(|err| format!("could not download checksums: {err}"))?
        .error_for_status()
        .map_err(|err| format!("checksum download failed: {err}"))?
        .text()
        .await
        .map_err(|err| format!("could not read checksums: {err}"))?;
    let expected = expected_sha256(&checksum_text, &asset.name)
        .ok_or_else(|| format!("checksum for {} not found", asset.name))?;

    let parent = appimage_path
        .parent()
        .ok_or_else(|| "AppImage path has no parent directory".to_owned())?;
    let file_name = appimage_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Jigit.AppImage".into());
    let temp_path = parent.join(format!(".{file_name}.update-{}", std::process::id()));
    let result = async {
        let response = http
            .get(&asset.download_url)
            .header(reqwest::header::USER_AGENT, crate::forge::USER_AGENT)
            .send()
            .await
            .map_err(|err| format!("could not start update download: {err}"))?
            .error_for_status()
            .map_err(|err| format!("update download failed: {err}"))?;
        let mut file = tokio::fs::File::create(&temp_path)
            .await
            .map_err(|err| format!("could not create update file: {err}"))?;
        let mut hasher = Sha256::new();
        let mut response = response;
        loop {
            let chunk = response
                .chunk()
                .await
                .map_err(|err| format!("update download failed: {err}"))?;
            let Some(chunk) = chunk else {
                break;
            };
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|err| format!("could not write update file: {err}"))?;
        }
        file.flush()
            .await
            .map_err(|err| format!("could not flush update file: {err}"))?;
        drop(file);
        let actual = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        if actual != expected {
            return Err("downloaded update failed SHA-256 verification".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = tokio::fs::metadata(&temp_path)
                .await
                .map_err(|err| format!("could not inspect update file: {err}"))?
                .permissions();
            permissions.set_mode(0o755);
            tokio::fs::set_permissions(&temp_path, permissions)
                .await
                .map_err(|err| format!("could not make update executable: {err}"))?;
        }
        tokio::fs::rename(&temp_path, &appimage_path)
            .await
            .map_err(|err| format!("could not replace AppImage: {err}"))?;
        Ok(InstalledUpdate {
            version: info.latest_version.clone(),
            path: appimage_path.to_string_lossy().into_owned(),
        })
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temp_path).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_tags() {
        assert!(is_newer_version("v0.2.0", "0.1.0"));
        assert!(is_newer_version("0.10.0", "0.9.9"));
        assert!(!is_newer_version("v0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.1.0-beta", "0.1.0"));
        assert!(is_newer_version("v1", "0.9.9"));
    }

    #[test]
    fn parses_checksums_and_matches_asset() {
        let checksums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  Jigit-0.2.0-x86_64.AppImage\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  other.zip\n";
        assert_eq!(
            expected_sha256(checksums, "Jigit-0.2.0-x86_64.AppImage").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert_eq!(expected_sha256(checksums, "missing"), None);
    }

    #[test]
    fn selects_asset_for_each_platform() {
        let assets = vec![
            UpdateAsset {
                name: "Jigit-0.2.0-x86_64.AppImage".into(),
                download_url: "a".into(),
                size: 1,
            },
            UpdateAsset {
                name: "Jigit-0.2.0-x86_64-windows.zip".into(),
                download_url: "b".into(),
                size: 1,
            },
            UpdateAsset {
                name: "Jigit-0.2.0-aarch64.dmg".into(),
                download_url: "c".into(),
                size: 1,
            },
            UpdateAsset {
                name: "Jigit-0.2.0-x86_64.dmg".into(),
                download_url: "d".into(),
                size: 1,
            },
        ];
        assert_eq!(
            select_platform_asset(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "Jigit-0.2.0-x86_64.AppImage"
        );
        assert_eq!(
            select_platform_asset(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "Jigit-0.2.0-x86_64-windows.zip"
        );
        assert_eq!(
            select_platform_asset(&assets, "macos", "aarch64")
                .unwrap()
                .name,
            "Jigit-0.2.0-aarch64.dmg"
        );
        assert_eq!(
            select_platform_asset(&assets, "macos", "x86_64")
                .unwrap()
                .name,
            "Jigit-0.2.0-x86_64.dmg"
        );
    }

    #[test]
    fn detects_running_appimage_and_check_interval() {
        assert_eq!(
            detect_appimage_path(
                Some("/tmp/Jigit.AppImage"),
                Some(Path::new("/usr/bin/jigit"))
            ),
            Some(PathBuf::from("/tmp/Jigit.AppImage"))
        );
        assert_eq!(
            detect_appimage_path(None, Some(Path::new("/tmp/Jigit-x86_64.AppImage"))),
            Some(PathBuf::from("/tmp/Jigit-x86_64.AppImage"))
        );
        assert_eq!(
            detect_appimage_path(Some(""), Some(Path::new("/usr/bin/jigit"))),
            None
        );
        assert!(check_due(0, 100));
        assert!(!check_due(1000, 1000 + 3600));
        assert!(check_due(1000, 1000 + 6 * 3600));
    }
}
