//! Updates: is a newer Pinchline released, and putting it in place of the
//! running copy.
//!
//! The release list comes from GitHub through `gh` (curl when gh fails).
//! An update downloads this platform's zip and `SHA256SUMS` from the
//! release, checks the zip against the sum and, when gh can, against the
//! release workflow's attestation, unpacks it next to the running copy and
//! swaps the two. Nothing is replaced before every check has passed, and a
//! failed swap puts the old copy back.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::Runner;

/// A failed step, in words for the user.
pub type Fail = String;

/// Where releases are published.
pub const REPO: &str = "0xmmhh/pinchline";

/// How often a running app looks for a new release.
pub const CHECK_EVERY: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// A version as tags carry it: `0.3.0`, `v0.2.0-beta.1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    /// The part after `-`, split at dots (`["beta", "1"]`); empty for a release.
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('v');
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (s, Vec::new()),
        };
        let mut nums = core.split('.').map(|n| n.parse::<u64>().ok());
        let v = Self {
            major: nums.next()??,
            minor: nums.next()??,
            patch: nums.next()??,
            pre,
        };
        nums.next().is_none().then_some(v)
    }

    pub fn is_pre(&self) -> bool {
        !self.pre.is_empty()
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if self.is_pre() {
            write!(f, "-{}", self.pre.join("."))?;
        }
        Ok(())
    }
}

impl Ord for Version {
    /// Semantic-versioning order: a pre-release comes before its release,
    /// numeric parts compare as numbers and before words.
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.is_pre(), other.is_pre()) {
                (false, false) => Ordering::Equal,
                (false, true) => Ordering::Greater,
                (true, false) => Ordering::Less,
                (true, true) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// One published release.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub tag: String,
    pub version: Version,
    /// The release notes (markdown).
    pub notes: String,
    /// The release's page on github.com.
    pub page: String,
    /// File name → download URL.
    pub assets: Vec<(String, String)>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&str> {
        self.assets
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, u)| u.as_str())
    }
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
}

/// The releases in GitHub's `GET /repos/{repo}/releases` answer. Drafts and
/// tags that are not versions are left out.
pub fn parse_releases(json: &str) -> Result<Vec<Release>, Fail> {
    let list: Vec<ApiRelease> =
        serde_json::from_str(json).map_err(|e| format!("could not read the release list: {e}"))?;
    Ok(list
        .into_iter()
        .filter(|r| !r.draft)
        .filter_map(|r| {
            Some(Release {
                version: Version::parse(&r.tag_name)?,
                tag: r.tag_name,
                notes: r.body.unwrap_or_default(),
                page: r.html_url,
                assets: r
                    .assets
                    .into_iter()
                    .map(|a| (a.name, a.browser_download_url))
                    .collect(),
            })
        })
        .collect())
}

/// The newest release above `current`, pre-releases only when asked for.
pub fn newer(releases: &[Release], current: &Version, include_pre: bool) -> Option<Release> {
    releases
        .iter()
        .filter(|r| include_pre || !r.version.is_pre())
        .filter(|r| r.version > *current)
        .max_by(|a, b| a.version.cmp(&b.version))
        .cloned()
}

/// Whether a check is due: never checked, the clock went back, or the last
/// check is older than [`CHECK_EVERY`]. Times are seconds since 1970.
pub fn due(last_check: Option<u64>, now: u64) -> bool {
    match last_check {
        None => true,
        Some(t) if t > now => true,
        Some(t) => now - t >= CHECK_EVERY.as_secs(),
    }
}

/// `PINCHLINE_UPDATE_API` is set: releases come from somewhere else.
fn custom_list() -> bool {
    std::env::var("PINCHLINE_UPDATE_API").is_ok_and(|v| !v.is_empty())
}

/// The release list, newest first. `PINCHLINE_UPDATE_API` replaces GitHub's
/// address (tests, forks); otherwise `gh api`, then curl without gh.
pub fn fetch_releases(runner: &dyn Runner) -> Result<Vec<Release>, Fail> {
    let path = format!("repos/{REPO}/releases?per_page=20");
    let json = match std::env::var("PINCHLINE_UPDATE_API")
        .ok()
        .filter(|v| !v.is_empty())
    {
        Some(url) => runner
            .run("curl", &["-fsSL", &url], None, None)
            .map_err(|e| e.to_string())?,
        None => match runner.run("gh", &["api", &path], None, None) {
            Ok(json) => json,
            Err(gh_err) => runner
                .run(
                    "curl",
                    &[
                        "-fsSL",
                        "-H",
                        "Accept: application/vnd.github+json",
                        &format!("https://api.github.com/{path}"),
                    ],
                    None,
                    None,
                )
                .map_err(|_| gh_err.to_string())?,
        },
    };
    parse_releases(&json)
}

/// The release file for this computer, as the release workflow names it.
pub fn asset_name() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("Pinchline-arm64.zip"),
        ("macos", "x86_64") => Some("Pinchline-x86_64.zip"),
        ("windows", "x86_64") => Some("Pinchline-windows-x86_64.zip"),
        _ => None,
    }
}

/// What an update replaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// `…/Pinchline.app` (macOS).
    App(PathBuf),
    /// `…\pinchline.exe` (Windows).
    Exe(PathBuf),
}

impl Install {
    /// The folder the copy sits in; new files are unpacked here first, so
    /// the swap is a rename on one disk.
    pub fn folder(&self) -> &Path {
        match self {
            Install::App(p) | Install::Exe(p) => p.parent().unwrap_or(Path::new(".")),
        }
    }

    pub fn path(&self) -> &Path {
        match self {
            Install::App(p) | Install::Exe(p) => p,
        }
    }
}

/// Where the running program can be replaced, from its own path, or why it
/// cannot (shown to the user, who then gets a download link instead).
pub fn install_of(exe: &Path) -> Result<Install, String> {
    let parts: Vec<String> = exe
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.iter().any(|p| p == "target") {
        return Err("This copy runs from a build folder, so it does not update itself.".into());
    }
    let install = if cfg!(target_os = "macos") {
        let app = exe
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .ok_or("This copy does not run from an app bundle, so it does not update itself.")?;
        let s = app.to_string_lossy();
        if s.contains("/AppTranslocation/") || s.starts_with("/Volumes/") {
            return Err(
                "macOS runs this copy from a temporary place. Move Pinchline.app to Applications first."
                    .into(),
            );
        }
        Install::App(app.to_path_buf())
    } else if cfg!(windows) {
        Install::Exe(exe.to_path_buf())
    } else {
        return Err("Updates from inside the app work on macOS and Windows only.".into());
    };
    if !writable(install.folder()) {
        return Err(format!(
            "Pinchline cannot write to {}, so it does not update itself.",
            install.folder().display()
        ));
    }
    Ok(install)
}

/// Whether a file can be created in `dir`.
fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".pinchline-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// `SHA256SUMS` lines (`<hex>  <name>`) → the sum for `name`.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let hash = it.next()?;
        let file = it.next()?.trim_start_matches('*');
        (file == name).then(|| hash.to_ascii_lowercase())
    })
}

/// The SHA-256 of a file, in lower-case hex.
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// What the checks of a download found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub zip: PathBuf,
    /// `Some(true)`: the attestation matched; `None`: gh could not check
    /// (not installed, too old, not signed in), so only the sum was checked.
    pub attested: Option<bool>,
}

/// The working folder of an update, next to the installed copy.
pub fn work_dir(install: &Install) -> PathBuf {
    install
        .folder()
        .join(format!(".pinchline-update-{}", std::process::id()))
}

/// Download this platform's zip and `SHA256SUMS` into `work` and check them.
pub fn download(runner: &dyn Runner, release: &Release, work: &Path) -> Result<Checked, Fail> {
    let name = asset_name().ok_or_else(|| Fail::from("no release file for this computer"))?;
    let zip_url = release
        .asset(name)
        .ok_or_else(|| format!("the release has no {name}"))?;
    let sums_url = release
        .asset("SHA256SUMS")
        .ok_or_else(|| Fail::from("the release has no SHA256SUMS"))?;
    std::fs::create_dir_all(work).map_err(io_err)?;
    let zip = work.join(name);
    let sums = work.join("SHA256SUMS");
    let (zip_s, sums_s) = (zip.to_string_lossy(), sums.to_string_lossy());
    runner
        .run("curl", &["-fsSL", "-o", &zip_s, zip_url], None, None)
        .map_err(|e| e.to_string())?;
    runner
        .run("curl", &["-fsSL", "-o", &sums_s, sums_url], None, None)
        .map_err(|e| e.to_string())?;
    let want = sum_for(&std::fs::read_to_string(&sums).map_err(io_err)?, name)
        .ok_or_else(|| format!("SHA256SUMS does not list {name}"))?;
    let have = sha256_file(&zip).map_err(io_err)?;
    if have != want {
        return Err(format!(
            "the download does not match SHA256SUMS (got {}…, expected {}…)",
            &have[..12],
            &want[..want.len().min(12)]
        ));
    }
    // A release list of one's own (tests, forks) is not this repository's,
    // so its attestation cannot be checked against it.
    let attested = if custom_list() {
        None
    } else {
        attest(runner, &zip)?
    };
    Ok(Checked { zip, attested })
}

/// `gh attestation verify`: `Ok(Some(true))` when it matched, `Ok(None)`
/// when gh cannot check here, an error when it checked and failed.
fn attest(runner: &dyn Runner, zip: &Path) -> Result<Option<bool>, Fail> {
    let z = zip.to_string_lossy();
    match runner.run(
        "gh",
        &["attestation", "verify", &z, "--repo", REPO],
        None,
        None,
    ) {
        Ok(_) => Ok(Some(true)),
        Err(e) => {
            let msg = e.to_string();
            let cannot_check = [
                "unknown command",
                "not found",
                "No such file",
                "cannot find",
                "auth login",
                "not logged",
                "HTTP 401",
                "HTTP 403",
                "rate limit",
                "could not resolve",
                "timeout",
            ]
            .iter()
            .any(|s| msg.contains(s));
            if cannot_check {
                Ok(None)
            } else {
                Err(format!(
                    "the download is not attested by {REPO}'s release workflow: {msg}"
                ))
            }
        }
    }
}

/// Unpack `zip` into `dest` (`ditto` on macOS, the `tar` Windows ships).
pub fn unpack(runner: &dyn Runner, zip: &Path, dest: &Path) -> Result<(), Fail> {
    std::fs::create_dir_all(dest).map_err(io_err)?;
    let (z, d) = (zip.to_string_lossy(), dest.to_string_lossy());
    if cfg!(target_os = "macos") {
        runner
            .run("ditto", &["-x", "-k", &z, &d], None, None)
            .map_err(|e| e.to_string())?;
    } else {
        runner
            .run("tar", &["-xf", &z, "-C", &d], None, None)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Put the unpacked copy in `unpacked` in place of `install`. The old copy
/// is renamed out of the way first and renamed back if the new one cannot
/// be moved in. Returns what to start.
pub fn swap(install: &Install, unpacked: &Path) -> Result<PathBuf, Fail> {
    match install {
        Install::App(app) => {
            let new = unpacked.join("Pinchline.app");
            if !new.join("Contents/MacOS/pinchline").is_file() {
                return Err("the download holds no Pinchline.app".into());
            }
            let old = install
                .folder()
                .join(format!(".Pinchline.app.old-{}", std::process::id()));
            std::fs::rename(app, &old).map_err(io_err)?;
            if let Err(e) = std::fs::rename(&new, app) {
                let _ = std::fs::rename(&old, app);
                return Err(io_err(e));
            }
            let _ = std::fs::remove_dir_all(&old);
            Ok(app.clone())
        }
        Install::Exe(exe) => {
            let new = unpacked.join("pinchline.exe");
            if !new.is_file() {
                return Err("the download holds no pinchline.exe".into());
            }
            // A running .exe cannot be overwritten on Windows, but it can
            // be renamed; the .old file goes on the next start.
            let old = old_exe(exe);
            let _ = std::fs::remove_file(&old);
            std::fs::rename(exe, &old).map_err(io_err)?;
            if let Err(e) = std::fs::copy(&new, exe) {
                let _ = std::fs::rename(&old, exe);
                return Err(io_err(e));
            }
            Ok(exe.clone())
        }
    }
}

/// Dev hooks the restarted app keeps: where its files are and how it
/// looks, not the ones that replay keys or open a screen (they would run
/// again, and an update replayed that way updates once more).
fn carried_over(name: &str) -> bool {
    const REPLAYS: &[&str] = &[
        "PINCHLINE_KEYS",
        "PINCHLINE_SCRIPT",
        "PINCHLINE_OPEN",
        "PINCHLINE_START",
        "PINCHLINE_AUTOSTART",
        "PINCHLINE_DELAY_MS",
        "PINCHLINE_LATE_S",
        "PINCHLINE_UPDATE_FAKE",
    ];
    name.starts_with("PINCHLINE_") && !REPLAYS.iter().any(|r| name.starts_with(r))
}

fn old_exe(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// Remove what an earlier update left next to `install`: the renamed old
/// copy and unpacked folders of updates that stopped half way.
pub fn clean_leftovers(install: &Install) {
    if let Install::Exe(exe) = install {
        let _ = std::fs::remove_file(old_exe(exe));
    }
    let Ok(entries) = std::fs::read_dir(install.folder()) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(".pinchline-update-") || name.starts_with(".Pinchline.app.old-") {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Start `target` once this process (`pid`) has quit.
pub fn relaunch_after_exit(target: &Path, pid: u32) -> std::io::Result<()> {
    use std::process::Stdio;
    let mut cmd = if cfg!(windows) {
        let mut c = shell::platform::command("powershell");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; Start-Process -FilePath '{}'",
                target.display().to_string().replace('\'', "''")
            ),
        ]);
        c
    } else {
        // `open` starts the app afresh; the dev hooks (`PINCHLINE_HOME`, …)
        // go along, so a test copy keeps its own folder after the restart.
        let mut c = std::process::Command::new("/bin/sh");
        c.args([
            "-c",
            "pid=$1; shift; while kill -0 \"$pid\" 2>/dev/null; do sleep 0.2; done; open \"$@\"",
            "sh",
            &pid.to_string(),
        ]);
        for (k, v) in std::env::vars().filter(|(k, _)| carried_over(k)) {
            c.arg("--env").arg(format!("{k}={v}"));
        }
        c.arg(target);
        c
    };
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

fn io_err(e: std::io::Error) -> Fail {
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::GitError;

    fn cmd_err(message: String) -> GitError {
        GitError::Command {
            prog: "test".into(),
            message,
        }
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_parse_and_order_like_semver() {
        assert_eq!(v("v0.3.0").to_string(), "0.3.0");
        assert_eq!(v("0.2.0-beta.1").pre, vec!["beta", "1"]);
        assert!(Version::parse("0.3").is_none());
        assert!(Version::parse("0.3.0.1").is_none());
        assert!(Version::parse("latest").is_none());
        assert!(v("0.3.0") > v("0.2.9"));
        assert!(v("0.10.0") > v("0.9.0"));
        assert!(v("0.3.0") > v("0.3.0-beta.2"));
        assert!(v("0.3.0-beta.10") > v("0.3.0-beta.2"));
        assert!(v("0.3.0-beta") > v("0.3.0-alpha.5"));
        assert!(v("0.3.0-beta.1") > v("0.3.0-beta"));
        assert_eq!(v("1.0.0+build"), v("1.0.0"));
    }

    const LIST: &str = r#"[
      {"tag_name":"v0.4.0-beta.1","draft":false,"body":"beta","html_url":"https://x/0.4b","assets":[]},
      {"tag_name":"v0.5.0","draft":true,"body":"draft","html_url":"","assets":[]},
      {"tag_name":"v0.3.0","draft":false,"body":"Notes","html_url":"https://x/0.3",
       "assets":[{"name":"SHA256SUMS","browser_download_url":"https://x/s"},
                 {"name":"Pinchline-arm64.zip","browser_download_url":"https://x/a"}]},
      {"tag_name":"nightly","draft":false,"body":"","html_url":"","assets":[]}
    ]"#;

    #[test]
    fn drafts_and_non_versions_are_left_out() {
        let r = parse_releases(LIST).unwrap();
        let tags: Vec<_> = r.iter().map(|r| r.tag.as_str()).collect();
        assert_eq!(tags, ["v0.4.0-beta.1", "v0.3.0"]);
        assert_eq!(r[1].asset("Pinchline-arm64.zip"), Some("https://x/a"));
        assert_eq!(r[1].notes, "Notes");
    }

    #[test]
    fn newer_skips_pre_releases_unless_asked() {
        let r = parse_releases(LIST).unwrap();
        assert_eq!(newer(&r, &v("0.2.0"), false).unwrap().tag, "v0.3.0");
        assert!(newer(&r, &v("0.3.0"), false).is_none());
        assert_eq!(newer(&r, &v("0.3.0"), true).unwrap().tag, "v0.4.0-beta.1");
        // A pre-release user is offered the release that follows it.
        assert_eq!(newer(&r, &v("0.3.0-beta.1"), false).unwrap().tag, "v0.3.0");
    }

    #[test]
    fn a_restart_keeps_folders_but_not_replayed_keys() {
        assert!(carried_over("PINCHLINE_HOME"));
        assert!(carried_over("PINCHLINE_UPDATE_API"));
        assert!(!carried_over("PINCHLINE_KEYS_LATE"));
        assert!(!carried_over("PINCHLINE_SCRIPT"));
        assert!(!carried_over("PINCHLINE_OPEN"));
        assert!(!carried_over("HOME"));
    }

    #[test]
    fn a_check_is_due_once_a_day() {
        let day = CHECK_EVERY.as_secs();
        assert!(due(None, 1000));
        assert!(!due(Some(1000), 1000 + day - 1));
        assert!(due(Some(1000), 1000 + day));
        assert!(due(Some(5000), 1000), "clock went back");
    }

    #[test]
    fn sums_are_found_by_file_name() {
        let sums = "AbC123  Pinchline-arm64.zip\nfff *Pinchline-x86_64.zip\n";
        assert_eq!(
            sum_for(sums, "Pinchline-arm64.zip").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            sum_for(sums, "Pinchline-x86_64.zip").as_deref(),
            Some("fff")
        );
        assert_eq!(sum_for(sums, "other.zip"), None);
    }

    #[test]
    fn sha256_of_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn build_folders_do_not_update() {
        let e = install_of(Path::new("/w/pinchline/target/release/pinchline")).unwrap_err();
        assert!(e.contains("build folder"), "{e}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_app_bundle_is_what_updates_on_macos() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Pinchline.app/Contents/MacOS/pinchline");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        assert_eq!(
            install_of(&exe),
            Ok(Install::App(dir.path().join("Pinchline.app")))
        );
        let e = install_of(Path::new("/usr/local/bin/pinchline")).unwrap_err();
        assert!(e.contains("app bundle"), "{e}");
        let e = install_of(Path::new(
            "/Volumes/Pinchline/Pinchline.app/Contents/MacOS/pinchline",
        ))
        .unwrap_err();
        assert!(e.contains("temporary place"), "{e}");
    }

    fn fake_app(dir: &Path, marker: &str) -> PathBuf {
        let app = dir.join("Pinchline.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::write(app.join("Contents/MacOS/pinchline"), marker).unwrap();
        app
    }

    #[test]
    fn swapping_an_app_puts_the_new_one_in_place_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let app = fake_app(dir.path(), "old");
        let unpacked = dir.path().join(".pinchline-update-1/unpacked");
        fake_app(&unpacked, "new");
        let install = Install::App(app.clone());
        assert_eq!(swap(&install, &unpacked).unwrap(), app);
        let exe = app.join("Contents/MacOS/pinchline");
        assert_eq!(std::fs::read_to_string(exe).unwrap(), "new");
        clean_leftovers(&install);
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["Pinchline.app"]);
    }

    #[test]
    fn a_download_without_the_app_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let app = fake_app(dir.path(), "old");
        let empty = dir.path().join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(swap(&Install::App(app.clone()), &empty).is_err());
        let exe = app.join("Contents/MacOS/pinchline");
        assert_eq!(std::fs::read_to_string(exe).unwrap(), "old");
    }

    #[test]
    fn swapping_an_exe_keeps_the_old_one_until_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("pinchline.exe");
        std::fs::write(&exe, "old").unwrap();
        let unpacked = dir.path().join("u");
        std::fs::create_dir_all(&unpacked).unwrap();
        std::fs::write(unpacked.join("pinchline.exe"), "new").unwrap();
        let install = Install::Exe(exe.clone());
        swap(&install, &unpacked).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old_exe(&exe)).unwrap(), "old");
        clean_leftovers(&install);
        assert!(!old_exe(&exe).exists());
    }

    /// A runner that serves files: `curl -o FILE URL` copies `files[URL]`.
    struct Serve(Vec<(String, Vec<u8>)>, std::cell::RefCell<Vec<String>>);

    impl Runner for Serve {
        fn run(
            &self,
            prog: &str,
            args: &[&str],
            _cwd: Option<&Path>,
            _stdin: Option<&[u8]>,
        ) -> Result<String, GitError> {
            self.1
                .borrow_mut()
                .push(format!("{prog} {}", args.join(" ")));
            match prog {
                "curl" => {
                    let url = args.last().unwrap();
                    let body = self
                        .0
                        .iter()
                        .find(|(u, _)| u == url)
                        .map(|(_, b)| b.clone())
                        .ok_or_else(|| cmd_err(format!("404 {url}")))?;
                    match args.iter().position(|a| *a == "-o") {
                        Some(i) => {
                            std::fs::write(args[i + 1], body).unwrap();
                            Ok(String::new())
                        }
                        None => Ok(String::from_utf8(body).unwrap()),
                    }
                }
                "gh" => Err(cmd_err("unknown command \"attestation\" for \"gh\"".into())),
                _ => Err(cmd_err(format!("{prog} not expected"))),
            }
        }
    }

    fn release_with(zip: &[u8], sum: &str) -> (Release, Serve) {
        let name = asset_name().unwrap_or("Pinchline-arm64.zip");
        let r = Release {
            tag: "v9.0.0".into(),
            version: v("9.0.0"),
            notes: String::new(),
            page: String::new(),
            assets: vec![
                (name.into(), "https://dl/zip".into()),
                ("SHA256SUMS".into(), "https://dl/sums".into()),
            ],
        };
        let serve = Serve(
            vec![
                ("https://dl/zip".into(), zip.to_vec()),
                (
                    "https://dl/sums".into(),
                    format!("{sum}  {name}\n").into_bytes(),
                ),
            ],
            Default::default(),
        );
        (r, serve)
    }

    #[test]
    fn a_download_is_checked_against_its_sum() {
        if asset_name().is_none() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let (r, serve) = release_with(b"abc", good);
        let c = download(&serve, &r, dir.path()).unwrap();
        assert_eq!(c.attested, None, "gh without attestation: only the sum");
        let (r, serve) = release_with(b"abd", good);
        let e = download(&serve, &r, dir.path()).unwrap_err().to_string();
        assert!(e.contains("does not match"), "{e}");
    }
}
