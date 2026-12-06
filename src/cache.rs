//! Small on-disk cache for HTTP responses.
//!
//! The cache keeps a response for an hour. Failures are ignored: a cache that
//! cannot be read or written must never make a lookup fail.

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

const TTL_SECS: u64 = 60 * 60;
const MAX_BYTES: usize = 16 * 1024 * 1024;

pub struct Cache {
    enabled: bool,
    dir: Option<PathBuf>,
}

impl Cache {
    pub fn from_env(enabled: bool) -> Self {
        let dir = cache_home().map(|base| base.join("wiki").join("http"));
        Self { enabled, dir }
    }

    #[cfg(test)]
    fn at(dir: PathBuf) -> Self {
        Self {
            enabled: true,
            dir: Some(dir),
        }
    }

    pub fn get(&self, url: &str) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let path = self.path(url)?;
        let modified = fs::metadata(&path).ok()?.modified().ok()?;
        let age = SystemTime::now().duration_since(modified).ok()?;
        if age.as_secs() > TTL_SECS {
            let _ = fs::remove_file(&path);
            return None;
        }
        fs::read_to_string(path).ok()
    }

    /// A response that turned out to be unparseable must not be replayed until
    /// the TTL expires.
    pub fn remove(&self, url: &str) {
        if !self.enabled {
            return;
        }
        if let Some(path) = self.path(url) {
            let _ = fs::remove_file(path);
        }
    }

    pub fn put(&self, url: &str, body: &str) {
        if !self.enabled || body.len() > MAX_BYTES {
            return;
        }
        let Some(path) = self.path(url) else {
            return;
        };
        let Some(parent) = path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let temporary = path.with_extension("tmp");
        if fs::write(&temporary, body).is_err() {
            return;
        }
        let _ = fs::rename(&temporary, &path);
    }

    fn path(&self, url: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join(format!("{}.txt", fnv1a(url))))
    }
}

fn cache_home() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("XDG_CACHE_HOME")
        && !path.is_empty()
    {
        return Some(PathBuf::from(path));
    }
    #[cfg(windows)]
    if let Some(path) = std::env::var_os("LOCALAPPDATA")
        && !path.is_empty()
    {
        return Some(PathBuf::from(path));
    }
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .map(|home| home.join(".cache"))
}

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "wiki-cache-{}-{name}-{}",
            std::process::id(),
            UNIX_EPOCH
                .elapsed()
                .map(|value| value.subsec_nanos())
                .unwrap_or(0)
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn stores_and_reads_a_body() {
        let dir = temp_dir("roundtrip");
        let cache = Cache::at(dir.clone());
        cache.put("https://example.com/a", "hello");
        assert_eq!(cache.get("https://example.com/a").as_deref(), Some("hello"));
        assert_eq!(cache.get("https://example.com/b"), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn removal_drops_a_cached_body() {
        let dir = temp_dir("remove");
        let cache = Cache::at(dir.clone());
        cache.put("https://example.com/a", "hello");
        cache.remove("https://example.com/a");
        assert_eq!(cache.get("https://example.com/a"), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn disabled_cache_does_nothing() {
        let dir = temp_dir("disabled");
        let cache = Cache {
            enabled: false,
            dir: Some(dir.clone()),
        };
        cache.put("https://example.com/a", "hello");
        assert_eq!(cache.get("https://example.com/a"), None);
        assert!(!dir.exists());
    }

    #[test]
    fn different_urls_get_different_files() {
        let dir = temp_dir("keys");
        let cache = Cache::at(dir.clone());
        cache.put("https://example.com/a", "one");
        cache.put("https://example.com/b", "two");
        assert_eq!(cache.get("https://example.com/a").as_deref(), Some("one"));
        assert_eq!(cache.get("https://example.com/b").as_deref(), Some("two"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn hashes_are_stable() {
        assert_eq!(fnv1a(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a("a"), fnv1a("a"));
        assert_ne!(fnv1a("a"), fnv1a("b"));
    }
}
