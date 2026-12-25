use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use subtle::ConstantTimeEq;

pub const PBKDF2_ITERS: u32 = 200_000;
pub const DEFAULT_IDLE_TIMEOUT_MINUTES: u32 = 5;
pub const MAX_IDLE_TIMEOUT_MINUTES: u32 = 240;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    #[serde(default = "default_idle_minutes")]
    pub default_idle_timeout_minutes: u32,
}

fn default_idle_minutes() -> u32 {
    DEFAULT_IDLE_TIMEOUT_MINUTES
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_idle_timeout_minutes: DEFAULT_IDLE_TIMEOUT_MINUTES,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockEntry {
    pub salt: String,
    pub hash: String,
    #[serde(default = "default_iterations")]
    pub iterations: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_timeout_minutes: Option<u32>,
}

fn default_iterations() -> u32 {
    PBKDF2_ITERS
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn bin_dir() -> PathBuf {
    home_dir().join(".local").join("bin")
}

pub fn apps_dir() -> PathBuf {
    home_dir().join(".local").join("share").join("applications")
}

pub fn icons_dir() -> PathBuf {
    home_dir().join(".local").join("share").join("icons")
}

pub fn native_webapps_dir() -> PathBuf {
    home_dir().join(".local").join("share").join("webapps")
}

pub fn config_dir() -> PathBuf {
    home_dir().join(".config").join("webapp-manager")
}

pub fn locks_file() -> PathBuf {
    config_dir().join("locks.json")
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.json")
}

pub fn launcher_bin() -> PathBuf {
    bin_dir().join("webapp-launch")
}

pub fn load_config_from(path: &Path) -> AppConfig {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<AppConfig>(&text).unwrap_or_default(),
        Err(_) => AppConfig::default(),
    }
}

pub fn save_config_to(path: &Path, cfg: &AppConfig) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, format!("{json}\n"))
}

pub fn load_config() -> AppConfig {
    load_config_from(&config_file())
}

pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    save_config_to(&config_file(), cfg)
}

pub fn get_default_idle_timeout() -> u32 {
    load_config()
        .default_idle_timeout_minutes
        .min(MAX_IDLE_TIMEOUT_MINUTES)
}

pub fn load_locks_from(path: &Path) -> BTreeMap<String, LockEntry> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
        Err(_) => BTreeMap::new(),
    }
}

pub fn save_locks_to(path: &Path, locks: &BTreeMap<String, LockEntry>) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(locks)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    fs::write(path, format!("{json}\n"))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

pub fn load_locks() -> BTreeMap<String, LockEntry> {
    load_locks_from(&locks_file())
}

pub fn save_locks(locks: &BTreeMap<String, LockEntry>) -> std::io::Result<()> {
    save_locks_to(&locks_file(), locks)
}

pub fn hash_password(password: &str, idle_timeout_minutes: Option<u32>) -> LockEntry {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let mut digest = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, PBKDF2_ITERS, &mut digest);
    LockEntry {
        salt: hex::encode(salt),
        hash: hex::encode(digest),
        iterations: PBKDF2_ITERS,
        idle_timeout_minutes,
    }
}

pub fn verify_password(password: &str, entry: &LockEntry) -> bool {
    let Ok(salt) = hex::decode(&entry.salt) else {
        return false;
    };
    let Ok(expected) = hex::decode(&entry.hash) else {
        return false;
    };
    if expected.is_empty() || entry.iterations == 0 {
        return false;
    }
    let mut derived = vec![0u8; expected.len()];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, entry.iterations, &mut derived);
    bool::from(derived.ct_eq(&expected))
}

pub fn effective_idle_timeout(entry: &LockEntry, default_minutes: u32) -> u32 {
    entry
        .idle_timeout_minutes
        .unwrap_or(default_minutes)
        .min(MAX_IDLE_TIMEOUT_MINUTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn password_hash_and_verify_roundtrip() {
        let entry = hash_password("s3cret-pass!", Some(10));
        assert_eq!(entry.iterations, PBKDF2_ITERS);
        assert_eq!(entry.idle_timeout_minutes, Some(10));
        assert!(verify_password("s3cret-pass!", &entry));
        assert!(!verify_password("wrong-pass", &entry));
    }

    #[test]
    fn config_roundtrip_and_default() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("webapp_mgr_cfg_{uniq}"));
        let path = dir.join("config.json");
        assert_eq!(load_config_from(&path).default_idle_timeout_minutes, 5);
        save_config_to(
            &path,
            &AppConfig {
                default_idle_timeout_minutes: 15,
            },
        )
        .unwrap();
        assert_eq!(load_config_from(&path).default_idle_timeout_minutes, 15);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn locks_file_permissions_and_compatibility() {
        let uniq = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("webapp_mgr_locks_{uniq}"));
        let path = dir.join("locks.json");
        let mut locks = BTreeMap::new();
        locks.insert("webapp-test".to_string(), hash_password("hunter2", Some(7)));
        save_locks_to(&path, &locks).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let loaded = load_locks_from(&path);
        let entry = loaded.get("webapp-test").unwrap();
        assert!(verify_password("hunter2", entry));
        assert_eq!(effective_idle_timeout(entry, 5), 7);
        let _ = fs::remove_dir_all(&dir);
    }
}
