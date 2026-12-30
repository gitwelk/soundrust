use anyhow::{Result, anyhow};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ImportedSession {
    pub token: String,
    pub source: String,
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn create() -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("soundrust-cookie-{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn clean_oauth_token(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if let Some(rest) = s
        .strip_prefix("Authorization:")
        .or_else(|| s.strip_prefix("authorization:"))
    {
        s = rest.trim();
    }
    if let Some(rest) = s
        .strip_prefix("OAuth ")
        .or_else(|| s.strip_prefix("oauth "))
    {
        s = rest.trim();
    }
    if let Some(idx) = s.find("oauth_token=") {
        s = &s[idx + "oauth_token=".len()..];
    }
    if let Some((before_semi, _)) = s.split_once(';') {
        s = before_semi.trim();
    }
    s = s.trim_matches(|c| {
        c == '"' || c == '\'' || c == ' ' || c == '\t' || c == '\r' || c == '\n'
    });
    if s.len() < 12 || s.chars().any(char::is_whitespace) {
        return None;
    }
    Some(s.to_string())
}

fn check_python3_available() -> bool {
    let mut cmd = Command::new("python3");
    cmd.arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

pub fn import_from_browsers() -> Result<ImportedSession> {
    if !check_python3_available() {
        return Err(anyhow!(
            "Browser import requires python3 on PATH. Install Python 3 or copy oauth_token from DevTools and click 'Paste & connect'."
        ));
    }

    let mut checked = Vec::new();
    let mut sc_seen_without_token = false;
    let mut firefox_profiles = firefox_profile_dirs();

    firefox_profiles.sort_by(|a, b| {
        let ma = profile_mtime(&a.1);
        let mb = profile_mtime(&b.1);
        mb.cmp(&ma)
    });

    for (label, profile_dir) in firefox_profiles {
        checked.push(label.clone());
        let db_path = profile_dir.join("cookies.sqlite");
        if db_path.is_file() {
            match read_firefox_oauth_token(&db_path) {
                Ok(FirefoxLookup::Found(raw)) => {
                    if let Some(token) = clean_oauth_token(&raw) {
                        return Ok(ImportedSession {
                            token,
                            source: label,
                        });
                    }
                }
                Ok(FirefoxLookup::OtherSoundCloudCookies) => {
                    sc_seen_without_token = true;
                }
                Ok(FirefoxLookup::Empty) | Err(_) => {}
            }
        }
        if let Ok(Some(raw)) = read_firefox_sessionstore_token(&profile_dir)
            && let Some(token) = clean_oauth_token(&raw)
        {
            return Ok(ImportedSession {
                token,
                source: format!("{label} session"),
            });
        }
    }

    for (label, app_key, db_path) in chromium_cookie_dbs() {
        checked.push(label.clone());
        if let Ok(Some(raw)) = read_chromium_oauth_token(&db_path, &app_key)
            && let Some(token) = clean_oauth_token(&raw)
        {
            return Ok(ImportedSession {
                token,
                source: label,
            });
        }
    }

    if checked.is_empty() {
        Err(anyhow!(
            "No browser profiles found. Sign in on soundcloud.com, copy oauth_token from DevTools, and click 'Paste & connect'."
        ))
    } else if sc_seen_without_token {
        Err(anyhow!(
            "Found soundcloud.com cookies in {} profile(s), but no oauth_token. Copy oauth_token from DevTools (Storage → Cookies → soundcloud.com) and click 'Paste & connect'.",
            checked.len()
        ))
    } else {
        Err(anyhow!(
            "No soundcloud.com oauth_token found in {} ({} profile(s)). If you just logged in, wait 2 seconds or copy oauth_token from DevTools and click 'Paste & connect'.",
            unique_labels(&checked),
            checked.len()
        ))
    }
}

fn unique_labels(labels: &[String]) -> String {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for l in labels {
        if seen.insert(l.as_str()) {
            out.push(l.as_str());
        }
    }
    out.join(", ")
}

fn profile_mtime(dir: &Path) -> SystemTime {
    let candidates = [
        dir.join("cookies.sqlite-wal"),
        dir.join("cookies.sqlite"),
        dir.join("sessionstore-backups/recovery.jsonlz4"),
    ];
    candidates
        .iter()
        .filter_map(|p| fs::metadata(p).ok()?.modified().ok())
        .max()
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn copy_sqlite_bundle(src: &Path, dst_dir: &Path, stem: &str) -> Result<PathBuf> {
    let dst = dst_dir.join(stem);
    fs::copy(src, &dst)?;
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", src.display()));
        if sidecar.exists() {
            let _ = fs::copy(&sidecar, dst_dir.join(format!("{stem}{suffix}")));
        }
    }
    Ok(dst)
}

fn collect_profiles_in_root(label: &str, root: &Path, out: &mut Vec<(String, PathBuf)>, seen: &mut HashSet<PathBuf>) {
    if !root.is_dir() {
        return;
    }

    let mut push_if_valid = |path: PathBuf| {
        if path.join("cookies.sqlite").is_file()
            || path.join("sessionstore-backups/recovery.jsonlz4").is_file()
        {
            let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen.insert(key) {
                out.push((label.to_string(), path));
            }
        }
    };

    let ini_path = root.join("profiles.ini");
    if let Ok(ini) = fs::read_to_string(&ini_path) {
        let mut cur_path: Option<String> = None;
        let mut cur_rel = true;
        let flush = |p: &mut Option<String>, rel: bool, push: &mut dyn FnMut(PathBuf)| {
            if let Some(raw) = p.take() {
                let candidate = if rel {
                    root.join(raw)
                } else {
                    PathBuf::from(raw)
                };
                push(candidate);
            }
        };
        for line in ini.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                flush(&mut cur_path, cur_rel, &mut push_if_valid);
                cur_rel = true;
            } else if let Some(val) = trimmed.strip_prefix("Path=") {
                cur_path = Some(val.trim().to_string());
            } else if let Some(val) = trimmed.strip_prefix("IsRelative=") {
                cur_rel = val.trim() != "0";
            }
        }
        flush(&mut cur_path, cur_rel, &mut push_if_valid);
    }

    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            push_if_valid(entry.path());
        }
    }
}

fn firefox_profile_dirs() -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();

    let mut roots: Vec<(&str, PathBuf)> = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        roots.push(("Firefox", cfg.join("mozilla/firefox")));
        roots.push(("LibreWolf", cfg.join("librewolf")));
        roots.push(("Zen Browser", cfg.join("zen")));
        roots.push(("Waterfox", cfg.join("waterfox")));
        roots.push(("Floorp", cfg.join("floorp")));
    }
    if let Some(home) = dirs::home_dir() {
        roots.push(("Firefox", home.join(".mozilla/firefox")));
        roots.push(("Firefox (Snap)", home.join("snap/firefox/common/.mozilla/firefox")));
        roots.push(("Firefox (Snap)", home.join("snap/firefox/common/.config/mozilla/firefox")));
        roots.push(("Firefox (Flatpak)", home.join(".var/app/org.mozilla.firefox/.mozilla/firefox")));
        roots.push(("Firefox (Flatpak)", home.join(".var/app/org.mozilla.firefox/config/mozilla/firefox")));
        roots.push(("LibreWolf", home.join(".librewolf")));
        roots.push(("LibreWolf (Flatpak)", home.join(".var/app/io.gitlab.librewolf-community/.librewolf")));
        roots.push(("Zen Browser", home.join(".zen")));
        roots.push(("Zen Browser (Flatpak)", home.join(".var/app/app.zen_browser.zen/.zen")));
        roots.push(("Zen Browser (Flatpak)", home.join(".var/app/app.zen_browser.zen/config/zen")));
        roots.push(("Waterfox", home.join(".waterfox")));
        roots.push(("Floorp", home.join(".floorp")));
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(app_support) = dirs::data_dir() {
            roots.push(("Firefox", app_support.join("Firefox")));
            roots.push(("Firefox", app_support.join("Firefox/Profiles")));
        }
    }

    #[cfg(windows)]
    {
        if let Some(roaming) = dirs::config_dir() {
            roots.push(("Firefox", roaming.join("Mozilla/Firefox")));
            roots.push(("Firefox", roaming.join("Mozilla/Firefox/Profiles")));
            roots.push(("Zen Browser", roaming.join("zen")));
            roots.push(("LibreWolf", roaming.join("librewolf")));
        }
    }

    for (label, root) in roots {
        collect_profiles_in_root(label, &root, &mut results, &mut seen);
    }

    results
}

fn chromium_cookie_dbs() -> Vec<(String, String, PathBuf)> {
    let mut results = Vec::new();
    let Some(cfg) = dirs::config_dir() else {
        return results;
    };
    let home = dirs::home_dir();

    let mut roots: Vec<(&str, &str, PathBuf)> = vec![
        ("Google Chrome", "chrome", cfg.join("google-chrome")),
        ("Chromium", "chromium", cfg.join("chromium")),
        ("Brave", "brave", cfg.join("BraveSoftware/Brave-Browser")),
        ("Vivaldi", "vivaldi", cfg.join("vivaldi")),
        ("Microsoft Edge", "microsoft-edge", cfg.join("microsoft-edge")),
        ("Opera", "opera", cfg.join("opera")),
    ];

    if let Some(h) = &home {
        roots.push((
            "Chrome (Flatpak)",
            "chrome",
            h.join(".var/app/com.google.Chrome/config/google-chrome"),
        ));
        roots.push((
            "Chromium (Flatpak)",
            "chromium",
            h.join(".var/app/org.chromium.Chromium/config/chromium"),
        ));
        roots.push((
            "Brave (Flatpak)",
            "brave",
            h.join(".var/app/com.brave.Browser/config/BraveSoftware/Brave-Browser"),
        ));
    }

    for (label, app_key, root) in roots {
        if !root.is_dir() {
            continue;
        }
        let mut profiles = vec![root.clone()];
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name == "Default" || name.starts_with("Profile ") {
                    profiles.push(entry.path());
                }
            }
        }
        for profile in profiles {
            for rel in ["Cookies", "Network/Cookies"] {
                let path = profile.join(rel);
                if path.is_file() {
                    results.push((label.to_string(), app_key.to_string(), path));
                }
            }
        }
    }

    results
}

enum FirefoxLookup {
    Found(String),
    OtherSoundCloudCookies,
    Empty,
}

fn read_firefox_oauth_token(db_path: &Path) -> Result<FirefoxLookup> {
    let tmp = TempDirGuard::create()?;
    let copied = copy_sqlite_bundle(db_path, tmp.path(), "cookies.sqlite")?;
    let script = r#"
import sqlite3, sys
conn = sqlite3.connect(sys.argv[1])
cur = conn.cursor()
cur.execute(
    "SELECT value FROM moz_cookies "
    "WHERE host LIKE '%soundcloud.com%' AND LOWER(name) = 'oauth_token' "
    "ORDER BY (expiry > strftime('%s', 'now')) DESC, lastAccessed DESC LIMIT 1"
)
row = cur.fetchone()
if row and row[0]:
    print("TOKEN:" + row[0])
else:
    cur.execute("SELECT COUNT(*) FROM moz_cookies WHERE host LIKE '%soundcloud.com%'")
    cnt = cur.fetchone()[0]
    if cnt and cnt > 0:
        print("OTHER_SC")
conn.close()
"#;
    let out = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(&copied)
        .output()?;
    if !out.status.success() {
        return Ok(FirefoxLookup::Empty);
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if let Some(tok) = text.strip_prefix("TOKEN:") {
        Ok(FirefoxLookup::Found(tok.to_string()))
    } else if text == "OTHER_SC" {
        Ok(FirefoxLookup::OtherSoundCloudCookies)
    } else {
        Ok(FirefoxLookup::Empty)
    }
}

fn read_firefox_sessionstore_token(profile_dir: &Path) -> Result<Option<String>> {
    let candidates = [
        profile_dir.join("sessionstore-backups/recovery.jsonlz4"),
        profile_dir.join("sessionstore.jsonlz4"),
    ];
    let Some(src) = candidates.into_iter().find(|p| p.is_file()) else {
        return Ok(None);
    };
    let tmp = TempDirGuard::create()?;
    let copied = tmp.path().join("session.jsonlz4");
    fs::copy(&src, &copied)?;

    let script = r#"
import json, struct, sys

def decompress_mozlz4(data):
    if len(data) < 12 or data[:8] != b"mozLz40\x00":
        return None
    src = data[12:]
    out = bytearray()
    i = 0
    n = len(src)
    while i < n:
        token = src[i]
        i += 1
        lit_len = token >> 4
        if lit_len == 15:
            while i < n:
                b = src[i]
                i += 1
                lit_len += b
                if b != 255:
                    break
        out.extend(src[i:i + lit_len])
        i += lit_len
        if i >= n:
            break
        if i + 2 > n:
            break
        offset = src[i] | (src[i + 1] << 8)
        i += 2
        if offset == 0 or offset > len(out):
            break
        match_len = token & 0x0F
        if match_len == 15:
            while i < n:
                b = src[i]
                i += 1
                match_len += b
                if b != 255:
                    break
        match_len += 4
        for _ in range(match_len):
            out.append(out[-offset])
    return bytes(out)

with open(sys.argv[1], "rb") as f:
    raw = decompress_mozlz4(f.read())
if not raw:
    sys.exit(0)
doc = json.loads(raw.decode("utf-8", errors="replace"))
for c in doc.get("cookies", []):
    host = (c.get("host") or "").lower()
    name = (c.get("name") or "").lower()
    if "soundcloud.com" in host and name == "oauth_token" and c.get("value"):
        print(c["value"])
        break
"#;
    let out = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(&copied)
        .output()?;
    if !out.status.success() {
        return Ok(None);
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((!val.is_empty()).then_some(val))
}

fn read_chromium_oauth_token(db_path: &Path, app_key: &str) -> Result<Option<String>> {
    let tmp = TempDirGuard::create()?;
    let copied = copy_sqlite_bundle(db_path, tmp.path(), "Cookies")?;
    let script = r#"
import hashlib, sqlite3, subprocess, sys

def get_secret(app):
    candidates = [
        ("application", app),
        ("xdg:schema", "chrome_libsecret_os_crypt_password_v2"),
        ("xdg:schema", "chrome_libsecret_os_crypt_password"),
    ]
    for k, v in candidates:
        try:
            r = subprocess.run(["secret-tool", "lookup", k, v], capture_output=True, text=True, timeout=3)
            if r.returncode == 0 and r.stdout.strip():
                return r.stdout.strip()
        except Exception:
            pass
    return None

def decrypt_val(enc, host_key, app):
    if not enc or len(enc) < 4:
        return None
    prefix = enc[:3]
    ciphertext = enc[3:]
    if prefix == b"v10":
        passwords = [b"peanuts"]
    elif prefix == b"v11":
        sec = get_secret(app)
        passwords = [sec.encode("utf-8")] if sec else []
        passwords.append(b"peanuts")
    else:
        return None

    host_hash = hashlib.sha256((host_key or "").encode("utf-8")).digest()
    for pwd in passwords:
        key = hashlib.pbkdf2_hmac("sha1", pwd, b"saltysalt", 1, dklen=16)
        iv = b" " * 16
        try:
            r = subprocess.run(
                ["openssl", "enc", "-d", "-aes-128-cbc", "-K", key.hex(), "-iv", iv.hex()],
                input=ciphertext,
                capture_output=True,
                timeout=3,
            )
            if r.returncode != 0 or not r.stdout:
                continue
            plain = r.stdout
            if plain.startswith(host_hash):
                plain = plain[32:]
            elif len(plain) > 32:
                try:
                    plain.decode("ascii")
                except UnicodeDecodeError:
                    plain = plain[32:]
            text = plain.decode("utf-8", errors="ignore").strip()
            if len(text) >= 12 and all(33 <= ord(c) <= 126 for c in text):
                return text
        except Exception:
            continue
    return None

conn = sqlite3.connect(sys.argv[1])
cur = conn.cursor()
cur.execute(
    "SELECT host_key, value, encrypted_value FROM cookies "
    "WHERE host_key LIKE '%soundcloud.com%' AND LOWER(name) = 'oauth_token' "
    "ORDER BY last_access_utc DESC LIMIT 5"
)
rows = cur.fetchall()
conn.close()

app = sys.argv[2]
for host_key, val, enc in rows:
    if val and val.strip():
        print(val.strip())
        break
    dec = decrypt_val(enc, host_key, app)
    if dec:
        print(dec)
        break
"#;
    let out = Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(&copied)
        .arg(app_key)
        .output()?;
    if !out.status.success() {
        return Ok(None);
    }
    let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((!val.is_empty()).then_some(val))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_oauth_token_strips_wrappers() {
        assert_eq!(
            clean_oauth_token("  \"2-123456-789012345-abcdef\"  ").as_deref(),
            Some("2-123456-789012345-abcdef")
        );
        assert_eq!(
            clean_oauth_token("oauth_token=2-123456-789012345-abcdef; Path=/").as_deref(),
            Some("2-123456-789012345-abcdef")
        );
        assert_eq!(
            clean_oauth_token("OAuth 2-123456-789012345-abcdef").as_deref(),
            Some("2-123456-789012345-abcdef")
        );
        assert_eq!(clean_oauth_token("short"), None);
    }

    #[test]
    fn read_firefox_cookie_from_sqlite() {
        let tmp = TempDirGuard::create().unwrap();
        let db = tmp.path().join("cookies.sqlite");
        let status = Command::new("python3")
            .arg("-c")
            .arg(
                "import sqlite3, sys; c = sqlite3.connect(sys.argv[1]); \
                 c.execute('CREATE TABLE moz_cookies (host TEXT, name TEXT, value TEXT, expiry INTEGER, lastAccessed INTEGER)'); \
                 c.execute('INSERT INTO moz_cookies VALUES (\".soundcloud.com\", \"oauth_token\", \"2-99999-11111-testtok\", 9999999999, 10)'); \
                 c.commit(); c.close()",
            )
            .arg(&db)
            .status()
            .unwrap();
        assert!(status.success());

        match read_firefox_oauth_token(&db).unwrap() {
            FirefoxLookup::Found(tok) => assert_eq!(tok, "2-99999-11111-testtok"),
            _ => panic!("expected token"),
        }
    }

    #[test]
    fn collect_profiles_parses_profiles_ini() {
        let tmp = TempDirGuard::create().unwrap();
        let prof = tmp.path().join("abc123.default-release");
        fs::create_dir_all(&prof).unwrap();
        fs::write(prof.join("cookies.sqlite"), b"").unwrap();
        fs::write(
            tmp.path().join("profiles.ini"),
            "[Profile0]\nIsRelative=1\nPath=abc123.default-release\n",
        )
        .unwrap();

        let mut out = Vec::new();
        let mut seen = HashSet::new();
        collect_profiles_in_root("Firefox", tmp.path(), &mut out, &mut seen);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].0, "Firefox");
    }
}
