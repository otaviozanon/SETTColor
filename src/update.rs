// Update check and self-update against the GitHub releases page.
//
// `curl.exe` (ships with Windows 10 1803+) does the HTTPS, so the app carries no network
// stack. The release asset is not signed: the swap only happens when the user clicks the
// update button.

use crate::config::Language;
use crate::logging;
use crate::ui::i18n;
use crate::win::tray;
use eframe::egui;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

const API: &str = "https://api.github.com/repos/otaviozanon/SETTColor/releases/latest";
const ASSET: &str = "SETTColor.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Guard against an HTML error page or a truncated download being swapped in.
const MIN_EXE: u64 = 300 * 1024;
const MAX_EXE: u64 = 30 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
struct Update {
    version: String,
    url: String,
    size: u64,
}

#[derive(Clone)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Installing,
    Failed(String),
}

enum State {
    Idle,
    Checking,
    UpToDate,
    Available(Update),
    Installing,
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
static INSTALLED: AtomicBool = AtomicBool::new(false);

pub fn status() -> Status {
    match &*lock() {
        State::Idle => Status::Idle,
        State::Checking => Status::Checking,
        State::UpToDate => Status::UpToDate,
        State::Available(update) => Status::Available(update.version.clone()),
        State::Installing => Status::Installing,
        State::Failed(error) => Status::Failed(error.clone()),
    }
}

/// True once: the exe on disk was replaced and the app must restart to run it.
pub fn take_installed() -> bool {
    INSTALLED.swap(false, Ordering::AcqRel)
}

/// Checks the releases page in the background. The startup check only notifies when there is
/// an update; the manual button also reports "up to date" and failures in the settings window.
pub fn check_async(manual: bool, language: Language, repaint: Option<egui::Context>) {
    {
        let mut state = lock();
        if matches!(*state, State::Checking | State::Installing) {
            return;
        }
        *state = State::Checking;
    }
    let _ = std::thread::Builder::new()
        .name("settcolor-update".into())
        .spawn(move || {
            let result = fetch();
            let strings = i18n::resolve(i18n::resolve_language(language));
            let next = match result {
                Ok(Some(update)) => {
                    tray::notify(
                        "SETTColor",
                        &format!(
                            "{} {}. {}",
                            strings.update_available, update.version, strings.update_notify_hint
                        ),
                    );
                    State::Available(update)
                }
                Ok(None) => State::UpToDate,
                Err(error) => {
                    logging::log(&format!("update check: {error}"));
                    if manual {
                        tray::notify(
                            "SETTColor",
                            &format!("{}: {error}", strings.update_check_failed),
                        );
                    }
                    State::Failed(error)
                }
            };
            *lock() = next;
            if let Some(ctx) = repaint {
                ctx.request_repaint();
            }
        });
}

/// Downloads the available release next to the running exe and swaps it in place.
/// The caller restarts the app once [`take_installed`] reports success.
pub fn install_async(language: Language, repaint: Option<egui::Context>) {
    let update = match &*lock() {
        State::Available(update) => update.clone(),
        State::Checking | State::Installing => return,
        _ => {
            check_async(true, language, repaint);
            return;
        }
    };
    *lock() = State::Installing;
    let _ = std::thread::Builder::new()
        .name("settcolor-install".into())
        .spawn(move || {
            let next = match install(&update) {
                Ok(()) => {
                    INSTALLED.store(true, Ordering::Release);
                    State::UpToDate
                }
                Err(error) => {
                    logging::log(&format!("update install: {error}"));
                    State::Failed(error)
                }
            };
            *lock() = next;
            if let Some(ctx) = repaint {
                ctx.request_repaint();
            }
        });
}

fn fetch() -> Result<Option<Update>, String> {
    let json = curl(&[
        "-fsSL",
        "--max-time",
        "10",
        "-H",
        "Accept: application/vnd.github+json",
        API,
    ])?;
    parse_release(&json, env!("CARGO_PKG_VERSION"))
}

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(serde::Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

/// The newest release's executable, when its tag is newer than `current`.
fn parse_release(json: &str, current: &str) -> Result<Option<Update>, String> {
    let release: Release =
        serde_json::from_str(json).map_err(|e| format!("bad release json: {e}"))?;
    let version = release.tag_name.trim_start_matches(['v', 'V']).to_string();
    if !newer(&version, current) {
        return Ok(None);
    }
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == ASSET)
        .ok_or("release has no SETTColor.exe asset")?;
    if !(MIN_EXE..=MAX_EXE).contains(&asset.size) || asset.browser_download_url.is_empty() {
        return Err(format!("release asset {ASSET} has an implausible size"));
    }
    Ok(Some(Update {
        version,
        url: asset.browser_download_url.clone(),
        size: asset.size,
    }))
}

/// Strict three-number version: `1.10.0` > `1.9.9`; anything else never wins.
fn version_of(text: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = text.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn newer(candidate: &str, current: &str) -> bool {
    matches!(
        (version_of(candidate), version_of(current)),
        (Some(candidate), Some(current)) if candidate > current
    )
}

fn install(update: &Update) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("exe has no directory")?;
    let staged = dir.join("SETTColor.new.exe");
    let old = dir.join("SETTColor.old.exe");
    let _ = std::fs::remove_file(&staged);
    if old.exists() {
        std::fs::remove_file(&old).map_err(|e| format!("cannot remove the old exe: {e}"))?;
    }
    let result = download(&update.url, &staged)
        .and_then(|()| {
            if is_exe(&staged, update.size) {
                Ok(())
            } else {
                Err("downloaded file is not the release executable".to_string())
            }
        })
        .and_then(|()| {
            std::fs::rename(&exe, &old).map_err(|e| format!("cannot move the running exe: {e}"))
        })
        .and_then(|()| {
            std::fs::rename(&staged, &exe).map_err(|e| {
                let _ = std::fs::rename(&old, &exe);
                format!("cannot put the new exe in place: {e}")
            })
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result
}

/// Removes the files a previous self-update left behind.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        for name in ["SETTColor.old.exe", "SETTColor.new.exe"] {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
}

fn download(url: &str, path: &Path) -> Result<(), String> {
    let target = path.to_string_lossy().into_owned();
    curl(&["-fsSL", "--max-time", "120", "-o", &target, url]).map(|_| ())
}

fn curl(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("curl.exe")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("curl unavailable: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "curl exited with {}",
            out.status.code().unwrap_or(-1)
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn is_exe(path: &Path, expected: u64) -> bool {
    use std::io::Read;
    let mut head = [0u8; 2];
    (MIN_EXE..=MAX_EXE).contains(&expected)
        && std::fs::metadata(path).is_ok_and(|m| m.len() == expected)
        && std::fs::File::open(path).is_ok_and(|mut f| f.read_exact(&mut head).is_ok())
        && &head == b"MZ"
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"{"tag_name":"v1.0.4","assets":[{"name":"SETTColor.exe","size":2186752,"browser_download_url":"https://example.invalid/SETTColor.exe"}]}"#;

    #[test]
    fn version_order_is_numeric_and_strict() {
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0.0", "1.99.99"));
        assert!(newer("1.2.1", "1.2.0"));
        assert!(!newer("1.2.0", "1.2.0"));
        assert!(!newer("1.2", "1.2.0"));
        assert!(!newer("1.2.0-beta", "1.2.0"));
        assert!(!newer("garbage", "1.0.0"));
    }

    #[test]
    fn the_release_exe_is_offered_only_when_newer_and_plausible() {
        let update = parse_release(RELEASE, "1.0.3").unwrap().expect("newer release");
        assert_eq!(
            update,
            Update {
                version: "1.0.4".into(),
                url: "https://example.invalid/SETTColor.exe".into(),
                size: 2186752,
            }
        );
        assert!(parse_release(RELEASE, "1.0.4").unwrap().is_none());
        assert!(parse_release(&RELEASE.replace("SETTColor.exe", "other.exe"), "1.0.3").is_err());
        assert!(parse_release(&RELEASE.replace("2186752", "10"), "1.0.3").is_err());
        assert!(parse_release("[]", "1.0.3").is_err());
    }
}
