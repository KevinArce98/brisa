use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::i18n::Language;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/KevinArce98/brisa/releases/latest";
const ALL: &str = "https://api.github.com/repos/KevinArce98/brisa/releases?per_page=30";
pub const RELEASES_PAGE: &str = "https://github.com/KevinArce98/brisa/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/KevinArce98/brisa/releases/download/";
const PAGE_PREFIX: &str = "https://github.com/KevinArce98/brisa/";
#[cfg(target_os = "macos")]
const BUNDLE_IDENTIFIER: &str = "kevinarce98.brisa.terminal";
const UPDATE_PUBLIC_KEY: &str = include_str!("../resources/update-signing.pub");
const SIGNATURE_LIMIT: &str = "65536";
const CHECK_INTERVAL: u64 = 24 * 60 * 60;
const RETRY_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// A command that never opens a console window: Brisa is a GUI program on
/// Windows, so every console tool it starts would otherwise flash one.
fn console_free(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub signature_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub asset: Option<Asset>,
    pub prerelease: bool,
    pub installable: bool,
}

pub fn valid_version(version: &str) -> bool {
    let (core, prerelease) = match version.split_once('-') {
        Some((core, prerelease)) => (core, Some(prerelease)),
        None => (version, None),
    };
    !core.is_empty()
        && version.len() <= 32
        && core.chars().all(|c| c.is_ascii_digit() || c == '.')
        && core.split('.').all(|part| !part.is_empty())
        && prerelease.is_none_or(|text| !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
}

pub fn is_prerelease(version: &str) -> bool {
    version.contains('-')
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    pub path: PathBuf,
    pub destination: PathBuf,
}

pub fn about_credits(language: Language) -> String {
    let tr = |english: &'static str| language.tr(english).to_string();
    [
        tr("Lightweight terminal for macOS, Windows and Linux. Free."),
        String::new(),
        tr("Made with"),
        "wgpu, winit, glyphon".to_string(),
        tr("PTY code adapted from alacritty_terminal"),
        "zsh-autosuggestions, zsh-syntax-highlighting".to_string(),
        tr("DM Mono (font)"),
        String::new(),
        tr("Full licenses in resources/licenses"),
    ]
    .join("\n")
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn asset_name(version: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("Brisa-{version}.dmg")
    } else if cfg!(windows) {
        format!("Brisa-{version}-windows-{}.zip", std::env::consts::ARCH)
    } else {
        format!("Brisa-{version}-linux-{}.tar.gz", std::env::consts::ARCH)
    }
}

pub fn parse_release(json: &Value) -> Option<Release> {
    let tag = json.get("tag_name")?.as_str()?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if !valid_version(version) || json.get("draft").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let page = json.get("html_url").and_then(Value::as_str).filter(|url| url.starts_with(PAGE_PREFIX)).unwrap_or(RELEASES_PAGE).to_string();
    let wanted = asset_name(version);
    let assets = json.get("assets").and_then(Value::as_array);
    let download_url = |name: &str| {
        assets?
            .iter()
            .find(|asset| asset.get("name").and_then(Value::as_str) == Some(name))?
            .get("browser_download_url")?
            .as_str()
            .filter(|url| url.starts_with(DOWNLOAD_PREFIX))
            .map(str::to_string)
    };
    let signature_url = download_url(&format!("{wanted}.minisig"));
    let asset = assets
        .and_then(|assets| assets.iter().find(|asset| asset.get("name").and_then(Value::as_str) == Some(wanted.as_str())))
        .and_then(|asset| {
            let url = asset.get("browser_download_url")?.as_str()?;
            if !url.starts_with(DOWNLOAD_PREFIX) {
                return None;
            }
            let digest = asset.get("digest")?.as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
            if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            if signature_url.is_none() && !cfg!(target_os = "macos") {
                return None;
            }
            Some(Asset {
                name: wanted.clone(),
                url: url.to_string(),
                sha256: digest,
                size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
                signature_url: signature_url.clone(),
            })
        });
    let prerelease = json.get("prerelease").and_then(Value::as_bool).unwrap_or(false) || is_prerelease(version);
    Some(Release { version: version.to_string(), page, asset, prerelease, installable: false })
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let split = |version: &str| -> (Vec<u64>, Option<String>) {
        let (core, prerelease) = match version.split_once('-') {
            Some((core, prerelease)) => (core.to_string(), Some(prerelease.to_string())),
            None => (version.to_string(), None),
        };
        let numbers =
            core.split('.').map(|part| part.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect();
        (numbers, prerelease)
    };
    let ((a, a_pre), (b, b_pre)) = (split(candidate), split(current));
    for index in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(index).copied().unwrap_or(0), b.get(index).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    match (a_pre, b_pre) {
        (None, Some(_)) => true,
        (Some(_), None) | (None, None) => false,
        (Some(x), Some(y)) => {
            let parts = |text: &str| -> Vec<(u64, String)> {
                text.split('.').map(|part| (part.parse().unwrap_or(u64::MAX), part.to_string())).collect()
            };
            parts(&x) > parts(&y)
        }
    }
}

fn curl() -> &'static str {
    if cfg!(windows) { "curl.exe" } else { "curl" }
}

fn user_agent() -> String {
    format!("User-Agent: Brisa/{}", current_version())
}

pub fn newest(releases: &Value) -> Option<Release> {
    releases
        .as_array()?
        .iter()
        .filter_map(parse_release)
        .reduce(|best, candidate| if is_newer(&candidate.version, &best.version) { candidate } else { best })
}

pub fn fetch_latest(beta: bool) -> Result<Release, String> {
    let output = console_free(curl())
        .args(["-fsSL", "--proto", "=https", "--max-time", "20", "-H", "Accept: application/vnd.github+json"])
        .args(["-H", &user_agent(), if beta { ALL } else { LATEST }])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("curl: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let json: Value = serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let mut release = if beta { newest(&json) } else { parse_release(&json) }.ok_or_else(|| "unexpected release format".to_string())?;
    release.installable = release.asset.is_some() && can_install_in_place();
    Ok(release)
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn download(asset: &Asset, destination: &Path, progress: impl Fn(f32)) -> Result<(), String> {
    let mut child = console_free(curl())
        .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-time", "900", "-H", &user_agent()])
        .arg("-o")
        .arg(destination)
        .arg(&asset.url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("curl: {error}"))?;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if asset.size > 0 {
            let written = std::fs::metadata(destination).map(|metadata| metadata.len()).unwrap_or(0);
            progress((written as f32 / asset.size as f32).min(1.0));
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if !status.success() {
        return Err("download failed".to_string());
    }
    let digest = sha256_file(destination).map_err(|error| error.to_string())?;
    if digest != asset.sha256 {
        return Err("the download does not match the published SHA-256".to_string());
    }
    if let Some(signature_url) = &asset.signature_url {
        let signature = download_signature(signature_url)?;
        verify_signature(destination, &signature, &asset.name, UPDATE_PUBLIC_KEY)?;
    } else if !cfg!(target_os = "macos") {
        return Err("the release has no signature".to_string());
    }
    progress(1.0);
    Ok(())
}

fn download_signature(url: &str) -> Result<String, String> {
    if !url.starts_with(DOWNLOAD_PREFIX) {
        return Err("the signature is not on the release page".to_string());
    }
    let output = console_free(curl())
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "60",
            "--max-filesize",
            SIGNATURE_LIMIT,
            "-H",
            &user_agent(),
        ])
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| format!("curl: {error}"))?;
    if !output.status.success() {
        return Err("cannot download the signature".to_string());
    }
    String::from_utf8(output.stdout).map_err(|_| "the signature is not text".to_string())
}

pub fn verify_signature(archive: &Path, signature: &str, file_name: &str, public_key: &str) -> Result<(), String> {
    use std::io::Read;
    let invalid = |_| "the download does not match Brisa's signature".to_string();
    let key = minisign_verify::PublicKey::decode(public_key.trim()).map_err(|_| "Brisa's update key is invalid".to_string())?;
    let signature = minisign_verify::Signature::decode(signature).map_err(invalid)?;
    let mut verifier = key.verify_stream(&signature).map_err(invalid)?;
    let mut file = std::fs::File::open(archive).map_err(|error| error.to_string())?;
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let read = file.read(&mut chunk).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        verifier.update(&chunk[..read]);
    }
    verifier.finalize().map_err(invalid)?;
    let expected = format!("file:{file_name}");
    if !signature.trusted_comment().split_whitespace().any(|field| field == expected) {
        return Err("the signature is for another file".to_string());
    }
    Ok(())
}

fn without_verbatim_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
        (None, Some(plain)) => PathBuf::from(plain),
        (None, None) => path.to_path_buf(),
    }
}

fn holds_only_brisa(directory: &Path) -> bool {
    const SHIPPED: [&str; 5] = ["brisa", "brisa.exe", "resources", "conpty.dll", "OpenConsole.exe"];
    let shipped = |name: &std::ffi::OsStr| SHIPPED.iter().any(|known| name.eq_ignore_ascii_case(known));
    std::fs::read_dir(directory).is_ok_and(|mut entries| entries.all(|entry| entry.is_ok_and(|entry| shipped(&entry.file_name()))))
}

pub fn install_location() -> Option<PathBuf> {
    let executable = without_verbatim_prefix(&std::env::current_exe().ok()?.canonicalize().ok()?);
    if cfg!(target_os = "macos") {
        let app = executable.parent()?.parent()?.parent()?.to_path_buf();
        return (app.extension().and_then(|extension| extension.to_str()) == Some("app")).then_some(app);
    }
    let directory = executable.parent()?.to_path_buf();
    (directory.join("resources").join("zsh").is_dir() && holds_only_brisa(&directory)).then_some(directory)
}

fn writable(directory: &Path) -> bool {
    let probe = directory.join(format!(".brisa-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn run(program: &str, arguments: &[&std::ffi::OsStr]) -> Option<std::process::Output> {
    console_free(program).args(arguments).stdin(Stdio::null()).output().ok()
}

#[cfg(target_os = "macos")]
fn team_identifier(app: &Path) -> Option<String> {
    let output = run("/usr/bin/codesign", &["-dv".as_ref(), "--verbose=2".as_ref(), app.as_os_str()])?;
    String::from_utf8_lossy(&output.stderr)
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|team| !team.is_empty() && *team != "not set")
        .map(str::to_string)
}

pub fn can_install_in_place() -> bool {
    let Some(location) = install_location() else { return false };
    let Some(parent) = location.parent() else { return false };
    #[cfg(target_os = "macos")]
    if team_identifier(&location).is_none() {
        return false;
    }
    writable(parent)
}

fn staging_path(destination: &Path) -> Option<PathBuf> {
    let name = if cfg!(target_os = "macos") { ".Brisa-update.app" } else { ".Brisa-update" };
    Some(destination.parent()?.join(name))
}

pub fn clean_stale_staging() {
    let Some(location) = install_location() else { return };
    if let Some(staging) = staging_path(&location) {
        let _ = std::fs::remove_dir_all(staging);
    }
    #[cfg(windows)]
    for entry in location.parent().and_then(|parent| parent.read_dir().ok()).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(REPLACED_FOLDER) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(target_os = "macos")]
pub fn stage(release: &Release, archive: &Path, work: &Path) -> Result<Staged, String> {
    let destination = install_location().ok_or("Brisa is not running from an app bundle")?;
    let team = team_identifier(&destination).ok_or("this copy of Brisa is not signed with a Developer ID")?;
    let staging = staging_path(&destination).ok_or("no folder for the update")?;
    let mount = work.join("mount");
    std::fs::create_dir_all(&mount).map_err(|error| error.to_string())?;
    let attached = run(
        "/usr/bin/hdiutil",
        &[
            "attach".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-noverify".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            archive.as_os_str(),
        ],
    );
    if !attached.is_some_and(|output| output.status.success()) {
        return Err("cannot open the disk image".to_string());
    }
    let result = (|| {
        let candidate = mount.join("Brisa.app");
        let plist = candidate.join("Contents/Info.plist");
        let read = |key: &str| {
            run("/usr/libexec/PlistBuddy", &["-c".as_ref(), format!("Print :{key}").as_ref(), plist.as_os_str()])
                .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        };
        if read("CFBundleShortVersionString").as_deref() != Some(release.version.as_str())
            || read("CFBundleIdentifier").as_deref() != Some(BUNDLE_IDENTIFIER)
        {
            return Err("the disk image does not contain the expected version of Brisa".to_string());
        }
        let _ = std::fs::remove_dir_all(&staging);
        let copied = run("/usr/bin/ditto", &[candidate.as_os_str(), staging.as_os_str()]);
        if !copied.is_some_and(|output| output.status.success()) {
            return Err("cannot copy the new version next to the current one".to_string());
        }
        let requirement = format!("=anchor apple generic and certificate leaf[subject.OU] = \"{team}\"");
        let verified = run(
            "/usr/bin/codesign",
            &["--verify".as_ref(), "--deep".as_ref(), "--strict".as_ref(), "-R".as_ref(), requirement.as_ref(), staging.as_os_str()],
        );
        if !verified.is_some_and(|output| output.status.success()) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("the new version is not signed by the same developer".to_string());
        }
        Ok(Staged { path: staging.clone(), destination: destination.clone() })
    })();
    let _ = run("/usr/bin/hdiutil", &["detach".as_ref(), mount.as_os_str(), "-quiet".as_ref(), "-force".as_ref()]);
    result
}

#[cfg(not(target_os = "macos"))]
pub fn stage(_release: &Release, archive: &Path, _work: &Path) -> Result<Staged, String> {
    let destination = install_location().ok_or("Brisa is not running from its install folder")?;
    let staging = staging_path(&destination).ok_or("no folder for the update")?;
    let extract = destination.parent().ok_or("no parent folder")?.join(".Brisa-update-extract");
    let _ = std::fs::remove_dir_all(&extract);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&extract).map_err(|error| error.to_string())?;
    let extracted = run("tar", &["-xf".as_ref(), archive.as_os_str(), "-C".as_ref(), extract.as_os_str()]);
    if !extracted.is_some_and(|output| output.status.success()) {
        let _ = std::fs::remove_dir_all(&extract);
        return Err("cannot extract the update".to_string());
    }
    let candidate = extract.join("Brisa");
    let executable = if cfg!(windows) { "brisa.exe" } else { "brisa" };
    if !candidate.join(executable).is_file() || !candidate.join("resources/zsh").is_dir() {
        let _ = std::fs::remove_dir_all(&extract);
        return Err("the archive does not contain Brisa".to_string());
    }
    std::fs::rename(&candidate, &staging).map_err(|error| error.to_string())?;
    let _ = std::fs::remove_dir_all(&extract);
    Ok(Staged { path: staging, destination })
}

#[cfg(unix)]
pub fn install_on_exit(staged: &Staged, relaunch: bool) {
    let script = r#"pid=$1; new=$2; destination=$3; relaunch=$4; launcher=$5
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
old="${destination%/*}/.Brisa-old-$$"
if mv "$destination" "$old"; then
  if mv "$new" "$destination"; then rm -rf "$old"; else mv "$old" "$destination"; fi
fi
if [ "$relaunch" = 1 ]; then
  if [ "$launcher" = open ]; then open "$destination"; else nohup "$destination/brisa" >/dev/null 2>&1 & fi
fi
exit 0"#;
    let launcher = if cfg!(target_os = "macos") { "open" } else { "exec" };
    let _ = Command::new("/bin/sh")
        .args(["-c", script, "brisa-update", &std::process::id().to_string()])
        .arg(&staged.path)
        .arg(&staged.destination)
        .args([if relaunch { "1" } else { "0" }, launcher])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(any(windows, test))]
const REPLACED_FOLDER: &str = ".Brisa-old-";

#[cfg(any(windows, test))]
fn windows_install_script(staged: &Staged, relaunch: bool, pid: u32) -> String {
    let quote = |path: &Path| without_verbatim_prefix(path).to_string_lossy().replace('\'', "''");
    let destination = quote(&staged.destination);
    let parent = destination.rsplit_once('\\').map_or("", |(parent, _)| parent);
    format!(
        "$ErrorActionPreference = 'Stop'; Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         Get-Process -Name OpenConsole -ErrorAction SilentlyContinue | \
         Where-Object {{ $_.Path -and $_.Path.StartsWith('{destination}\\', [StringComparison]::OrdinalIgnoreCase) }} | \
         Wait-Process -Timeout 10 -ErrorAction SilentlyContinue; \
         $old = '{parent}\\{REPLACED_FOLDER}{pid}'; $movedAside = $false; \
         for ($attempt = 0; -not $movedAside -and $attempt -lt 20; $attempt++) {{ \
         try {{ Move-Item -LiteralPath '{destination}' -Destination $old; $movedAside = $true }} \
         catch {{ Start-Sleep -Milliseconds 500 }} }}; \
         if ($movedAside) {{ try {{ Move-Item -LiteralPath '{new}' -Destination '{destination}'; \
         Remove-Item -LiteralPath $old -Recurse -Force -ErrorAction SilentlyContinue }} \
         catch {{ Move-Item -LiteralPath $old -Destination '{destination}' -ErrorAction SilentlyContinue }} }}; \
         if ({relaunch}) {{ Start-Process -FilePath '{destination}\\brisa.exe' }}",
        new = quote(&staged.path),
        relaunch = if relaunch { "$true" } else { "$false" },
    )
}

#[cfg(windows)]
fn windows_install_command(staged: &Staged, relaunch: bool, pid: u32) -> Command {
    let mut command = console_free("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &windows_install_script(staged, relaunch, pid)])
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(windows)]
pub fn install_on_exit(staged: &Staged, relaunch: bool) {
    let _ = windows_install_command(staged, relaunch, std::process::id()).spawn();
}

pub fn open_url(url: &str) {
    if url.is_empty() || url.starts_with('-') {
        return;
    }
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("open");
        command.arg(url);
        command
    } else if cfg!(windows) {
        let mut command = Command::new("explorer.exe");
        command.arg(url);
        command
    } else {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    let _ = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

#[derive(Default, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub last_check: u64,
    #[serde(default)]
    pub skipped: Option<String>,
    #[serde(default)]
    pub failed_check: u64,
}

fn memory_path() -> Option<PathBuf> {
    crate::session::data_directory().map(|directory| directory.join("updates.json"))
}

impl Memory {
    pub fn load() -> Self {
        memory_path()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn store(&self) {
        let Some(path) = memory_path() else { return };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string(self) {
            let _ = crate::session::write_private_atomically(&path, text.as_bytes());
        }
    }

    pub fn due(&self) -> bool {
        self.time_left().is_zero()
    }

    fn time_left(&self) -> Duration {
        let left = |since: u64, wait: u64| wait.saturating_sub(now().saturating_sub(since));
        Duration::from_secs(left(self.last_check, CHECK_INTERVAL).max(left(self.failed_check, RETRY_INTERVAL.as_secs())))
    }

    // At most an hour away: the timers of the event loop stop while the computer
    // sleeps, so waiting for the whole day at once would take much longer.
    pub fn look_again_in(&self) -> Duration {
        let left = self.time_left();
        if left.is_zero() { RETRY_INTERVAL } else { left.min(RETRY_INTERVAL) }
    }

    pub fn checked(&mut self) {
        self.last_check = now();
        self.failed_check = 0;
    }

    pub fn failed(&mut self) {
        self.failed_check = now();
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recent_failed_check_schedules_the_rest_of_its_retry_wait() {
        let mut memory = Memory::default();
        assert!(memory.due());
        memory.failed_check = now() - 600;
        let delay = memory.look_again_in();
        assert!(!memory.due());
        assert!(delay <= RETRY_INTERVAL - Duration::from_secs(599) && delay >= RETRY_INTERVAL - Duration::from_secs(605));
    }

    #[test]
    fn an_open_app_checks_again_a_day_after_the_last_check() {
        let mut memory = Memory::default();
        memory.checked();
        assert!(!memory.due());
        assert_eq!(memory.look_again_in(), RETRY_INTERVAL);
        memory.last_check = now() - CHECK_INTERVAL + 600;
        assert!(!memory.due());
        let delay = memory.look_again_in();
        assert!(delay <= Duration::from_secs(600) && delay >= Duration::from_secs(595));
        memory.last_check = now() - CHECK_INTERVAL;
        assert!(memory.due());
    }

    fn release_json(tag: &str, name: &str, url: &str, digest: &str) -> Value {
        serde_json::json!({
            "tag_name": tag,
            "html_url": "https://github.com/KevinArce98/brisa/releases/tag/v0.8.0",
            "assets": [
                {"name": name, "browser_download_url": url, "digest": digest, "size": 1234},
                {"name": format!("{name}.minisig"), "browser_download_url": format!("{url}.minisig"), "size": 300}
            ]
        })
    }

    const TEST_PUBLIC_KEY: &str =
        "untrusted comment: minisign public key 8877665544332211\nRWQRIjNEVWZ3iIKr2p3A8OlWXAuumkAlx2jfo4aet6DcTXJ02BXdybcP\n";
    const TEST_ARCHIVE: &[u8] = b"Brisa update test archive\n";
    const TEST_NAME: &str = "Brisa-9.9.9-linux-x86_64.tar.gz";
    const SIGNED_WITH_FILE_COMMENT: &str = "untrusted comment: signature from minisign secret key\nRUQRIjNEVWZ3iODfiKhUN1M56OCHgx7iHTv1y+Cxc3Ec4Ye3EaWeeHX8gUbSW37T15FPHq9NXzXI1YApmbYCYEr5m0aRVVqu+Qs=\ntrusted comment: file:Brisa-9.9.9-linux-x86_64.tar.gz\nBfhlTLT7E4FpK56SaH1eh38WkwwUI33bLeLSE61bNUyU7PoMaqypkFcXRtUKiZE5l9E8E6OZEbZD9A9WnIfTAg==\n";
    const SIGNED_WITH_DEFAULT_COMMENT: &str = "untrusted comment: signature from minisign secret key\nRUQRIjNEVWZ3iODfiKhUN1M56OCHgx7iHTv1y+Cxc3Ec4Ye3EaWeeHX8gUbSW37T15FPHq9NXzXI1YApmbYCYEr5m0aRVVqu+Qs=\ntrusted comment: timestamp:1765000000\tfile:Brisa-9.9.9-linux-x86_64.tar.gz\thashed\nc5kZNDvV1V60bjhnJLU9xk6CqnKDihszmO+gR1gbx4UQfgnYclbDm/ho8f7kss9cE0OGbVzzZms70rJHhQoTDQ==\n";

    fn test_archive(contents: &[u8]) -> (PathBuf, PathBuf) {
        static NEXT_ARCHIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let call = NEXT_ARCHIVE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!("brisa-signature-{}-{call}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let archive = directory.join(TEST_NAME);
        std::fs::write(&archive, contents).unwrap();
        (directory, archive)
    }

    #[test]
    fn signed_archives_are_accepted_only_with_the_right_key_contents_and_name() {
        let (directory, archive) = test_archive(TEST_ARCHIVE);
        assert_eq!(verify_signature(&archive, SIGNED_WITH_FILE_COMMENT, TEST_NAME, TEST_PUBLIC_KEY), Ok(()));
        assert_eq!(verify_signature(&archive, SIGNED_WITH_DEFAULT_COMMENT, TEST_NAME, TEST_PUBLIC_KEY), Ok(()));
        assert!(verify_signature(&archive, SIGNED_WITH_FILE_COMMENT, "Brisa-1.0.0-linux-x86_64.tar.gz", TEST_PUBLIC_KEY).is_err());
        let tampered_comment = SIGNED_WITH_FILE_COMMENT.replace("9.9.9", "9.9.8");
        assert!(verify_signature(&archive, &tampered_comment, "Brisa-9.9.8-linux-x86_64.tar.gz", TEST_PUBLIC_KEY).is_err());
        let other_key = "untrusted comment: minisign public key\nRWQRIjNEVWZ3iAAr2p3A8OlWXAuumkAlx2jfo4aet6DcTXJ02BXdybcP\n";
        assert!(verify_signature(&archive, SIGNED_WITH_FILE_COMMENT, TEST_NAME, other_key).is_err());
        assert!(verify_signature(&archive, "not a signature", TEST_NAME, TEST_PUBLIC_KEY).is_err());
        let _ = std::fs::remove_dir_all(&directory);
        let (directory, archive) = test_archive(b"Brisa update test archivE\n");
        assert!(verify_signature(&archive, SIGNED_WITH_FILE_COMMENT, TEST_NAME, TEST_PUBLIC_KEY).is_err());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn post_quantum_signatures_from_minisign_2_are_accepted() {
        let public_key = include_str!("../tests/update/slh-dsa.pub");
        let signature = include_str!("../tests/update/slh-dsa.minisig");
        let (directory, archive) = test_archive(TEST_ARCHIVE);
        assert_eq!(verify_signature(&archive, signature, TEST_NAME, public_key), Ok(()));
        assert!(verify_signature(&archive, signature, "Brisa-1.0.0-linux-x86_64.tar.gz", public_key).is_err());
        assert!(verify_signature(&archive, signature, TEST_NAME, TEST_PUBLIC_KEY).is_err());
        let _ = std::fs::remove_dir_all(&directory);
        let (directory, archive) = test_archive(b"Brisa update test archivE\n");
        assert!(verify_signature(&archive, signature, TEST_NAME, public_key).is_err());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_shipped_update_key_is_a_real_minisign_key_and_not_the_test_key() {
        assert!(minisign_verify::PublicKey::decode(UPDATE_PUBLIC_KEY.trim()).is_ok());
        assert_ne!(UPDATE_PUBLIC_KEY.trim(), TEST_PUBLIC_KEY.trim());
        assert_ne!(UPDATE_PUBLIC_KEY.trim(), include_str!("../tests/update/slh-dsa.pub").trim());
    }

    #[test]
    fn windows_and_linux_releases_need_a_signature_file() {
        let name = asset_name("0.8.0");
        let url = format!("{DOWNLOAD_PREFIX}v0.8.0/{name}");
        let digest = format!("sha256:{}", "a".repeat(64));
        let mut json = release_json("v0.8.0", &name, &url, &digest);
        let release = parse_release(&json).unwrap();
        assert_eq!(release.asset.as_ref().and_then(|asset| asset.signature_url.clone()), Some(format!("{url}.minisig")));
        json["assets"][1]["browser_download_url"] = "https://example.com/x.minisig".into();
        let elsewhere = parse_release(&json).unwrap();
        assert_eq!(elsewhere.asset.is_some(), cfg!(target_os = "macos"));
        json["assets"].as_array_mut().unwrap().truncate(1);
        let unsigned = parse_release(&json).unwrap();
        assert_eq!(unsigned.asset.is_some(), cfg!(target_os = "macos"));
        assert!(unsigned.asset.as_ref().is_none_or(|asset| asset.signature_url.is_none()));
    }

    #[test]
    fn a_folder_with_anything_else_in_it_is_never_replaced() {
        let folder = std::env::temp_dir().join(format!("brisa-shared-folder-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("resources").join("zsh")).unwrap();
        for shipped in ["brisa", "brisa.exe", "conpty.dll", "OpenConsole.exe"] {
            let _ = std::fs::remove_file(folder.join("brisa"));
            std::fs::write(folder.join(shipped), b"").unwrap();
            assert!(holds_only_brisa(&folder), "{shipped}");
        }
        for foreign in ["uv", "manifest.json"] {
            std::fs::write(folder.join(foreign), b"").unwrap();
            assert!(!holds_only_brisa(&folder), "{foreign}");
            std::fs::remove_file(folder.join(foreign)).unwrap();
        }
        assert!(holds_only_brisa(&folder));
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(!holds_only_brisa(&folder));
    }

    #[test]
    fn windows_paths_lose_the_prefix_other_programs_do_not_understand() {
        let plain = |text: &str| without_verbatim_prefix(Path::new(text)).to_string_lossy().into_owned();
        assert_eq!(plain(r"\\?\C:\Tools\Brisa"), r"C:\Tools\Brisa");
        assert_eq!(plain(r"\\?\UNC\server\share\Brisa"), r"\\server\share\Brisa");
        assert_eq!(plain(r"C:\Tools\Brisa"), r"C:\Tools\Brisa");
        assert_eq!(plain("/opt/Brisa"), "/opt/Brisa");
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_build_carries_its_own_c_runtime() {
        const { assert!(cfg!(target_feature = "crt-static")) };
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_update_replaces_the_folder_brisa_was_started_from() {
        let root = std::env::temp_dir().join(format!("brisa it's updating {}", std::process::id()));
        let (destination, path) = (root.join("Brisa"), root.join(".Brisa-update"));
        for (folder, contents) in [(&destination, "old"), (&path, "new")] {
            std::fs::create_dir_all(folder).unwrap();
            std::fs::write(folder.join("brisa.exe"), contents).unwrap();
        }
        let staged = Staged { path: path.canonicalize().unwrap(), destination: destination.canonicalize().unwrap() };
        let mut running = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", "Start-Sleep -Seconds 2"])
            .current_dir(&destination)
            .spawn()
            .unwrap();
        let mut install = windows_install_command(&staged, false, running.id());
        assert_eq!(install.get_current_dir(), Some(std::env::temp_dir().as_path()));
        assert!(install.status().unwrap().success());
        assert_eq!(std::fs::read_to_string(destination.join("brisa.exe")).unwrap(), "new");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        running.wait().unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_windows_update_waits_for_the_bundled_console_before_moving_the_folder() {
        let staged =
            Staged { path: PathBuf::from(r"\\?\C:\Users\o'neil\.Brisa-update"), destination: PathBuf::from(r"\\?\C:\Users\o'neil\Brisa") };
        let script = windows_install_script(&staged, true, 42);
        let brisa = script.find("Wait-Process -Id 42").unwrap();
        let console = script.find("Get-Process -Name OpenConsole").unwrap();
        let moved = script.find("Move-Item").unwrap();
        assert!(brisa < console && console < moved, "{script}");
        assert!(script.contains(r"StartsWith('C:\Users\o''neil\Brisa\', "), "{script}");
        assert!(script.contains(r"$old = 'C:\Users\o''neil\.Brisa-old-42'"), "{script}");
        assert!(!script.contains(r"\\?\"), "{script}");
        assert!(script.contains(r"Start-Process -FilePath 'C:\Users\o''neil\Brisa\brisa.exe'"), "{script}");
        assert!(windows_install_script(&staged, false, 42).contains("if ($false)"));
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("0.7.0", "0.6.0"));
        assert!(is_newer("1.0", "0.99.99"));
        assert!(!is_newer("0.6.0", "0.6.0"));
        assert!(!is_newer("0.6", "0.6.0"));
        assert!(is_newer("1.0.0", "1.0.0-beta.1"));
        assert!(!is_newer("1.0.0-beta.1", "1.0.0"));
        assert!(is_newer("1.0.0-beta.2", "1.0.0-beta.1"));
        assert!(is_newer("1.0.0-beta.10", "1.0.0-beta.9"));
        assert!(is_newer("1.0.0-rc.1", "1.0.0-beta.3"));
        assert!(is_newer("1.0.0-beta.1", "0.6.0"));
    }

    #[test]
    fn releases_need_the_platform_asset_and_a_digest() {
        let name = asset_name("0.8.0");
        let url = format!("{DOWNLOAD_PREFIX}v0.8.0/{name}");
        let digest = format!("sha256:{}", "a".repeat(64));
        let release = parse_release(&release_json("v0.8.0", &name, &url, &digest)).unwrap();
        assert_eq!(release.version, "0.8.0");
        assert_eq!(release.asset.as_ref().map(|asset| asset.size), Some(1234));

        let elsewhere = parse_release(&release_json("v0.8.0", &name, "https://example.com/x", &digest)).unwrap();
        assert!(elsewhere.asset.is_none());
        let no_digest = parse_release(&release_json("v0.8.0", &name, &url, "md5:abc")).unwrap();
        assert!(no_digest.asset.is_none());
        let beta_name = asset_name("1.0.0-beta.2");
        let beta =
            parse_release(&release_json("v1.0.0-beta.2", &beta_name, &format!("{DOWNLOAD_PREFIX}v1.0.0-beta.2/{beta_name}"), &digest))
                .unwrap();
        assert!(beta.prerelease);
        assert!(beta.asset.is_some());
        assert!(parse_release(&release_json("v1.0; rm -rf", &name, &url, &digest)).is_none());
        assert!(parse_release(&release_json("v1.0.0-", &name, &url, &digest)).is_none());
        assert!(parse_release(&release_json("v1..0", &name, &url, &digest)).is_none());
    }

    #[test]
    fn the_beta_channel_picks_the_newest_published_release() {
        let release = |tag: &str, prerelease: bool, draft: bool| serde_json::json!({"tag_name": tag, "prerelease": prerelease, "draft": draft, "html_url": RELEASES_PAGE, "assets": []});
        let list = serde_json::json!([
            release("v1.0.0-beta.2", true, false),
            release("v1.0.0-beta.10", true, false),
            release("v1.0.0-beta.11", true, true),
            release("v0.6.0", false, false),
        ]);
        assert_eq!(newest(&list).map(|release| release.version), Some("1.0.0-beta.10".to_string()));
        let list = serde_json::json!([release("v1.0.0", false, false), release("v1.0.0-rc.1", true, false)]);
        let picked = newest(&list).unwrap();
        assert_eq!(picked.version, "1.0.0");
        assert!(!picked.prerelease);
        assert!(valid_version("1.0.0-beta.1"));
        assert!(!valid_version("1.0.0-beta 1"));
    }

    #[test]
    fn asset_names_match_the_published_files() {
        let name = asset_name("1.2.3");
        if cfg!(target_os = "macos") {
            assert_eq!(name, "Brisa-1.2.3.dmg");
        } else {
            assert!(name.starts_with("Brisa-1.2.3-"));
        }
    }

    #[test]
    fn hashes_files() {
        let directory = std::env::temp_dir().join(format!("brisa-hash-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let file = directory.join("data");
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(sha256_file(&file).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[cfg(test)]
mod network {
    use super::*;

    #[test]
    #[ignore]
    fn downloads_and_verifies_the_published_release() {
        let release = fetch_latest(false).expect("latest release");
        let mut name = asset_name(&release.version);
        let mut asset = release.asset.clone();
        if asset.is_none() {
            name = format!("Brisa-{}.dmg", release.version);
            asset = Some(Asset {
                name: name.clone(),
                url: format!("{DOWNLOAD_PREFIX}v{}/{name}", release.version),
                sha256: std::env::var("BRISA_TEST_SHA256").expect("BRISA_TEST_SHA256"),
                size: 0,
                signature_url: None,
            });
        }
        let asset = asset.unwrap();
        let destination = std::env::temp_dir().join(&name);
        let progress = std::sync::atomic::AtomicU32::new(0);
        download(&asset, &destination, |fraction| progress.store((fraction * 100.0) as u32, std::sync::atomic::Ordering::Relaxed)).unwrap();
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), 100);
        println!("{}", destination.display());
    }
}
