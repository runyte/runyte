// SPDX-License-Identifier: MPL-2.0

//! Best-effort private markers for clean configured-keymap flow verification.
//! Storage is explicitly injected; ordinary constructors never select user paths.

use std::{io, path::PathBuf};

const HEADER: &str = "runyte-verified-keymaps 1";
const CAPACITY: usize = 64;
const MAX_BYTES: usize = 8 * 1024;

#[derive(Clone, Debug)]
pub struct Store {
    directory: PathBuf,
}

impl Store {
    pub fn in_directory(directory: PathBuf) -> Self {
        Self { directory }
    }

    pub(crate) fn for_user() -> Option<Self> {
        crate::external_open::cache_root().map(|root| Self::in_directory(root.join("keymaps")))
    }

    pub(crate) fn key(config: &crate::config::Config) -> Option<String> {
        configured_key(config, env!("RUNYTE_BUILD_ID"), env!("RUNYTE_BUILD_TARGET"))
    }

    fn read(&self) -> io::Result<Vec<String>> {
        let directory = crate::private_storage::Directory::open_existing(&self.directory, true)?;
        let bytes = directory.read("verified".as_ref(), MAX_BYTES)?;
        parse(&bytes).ok_or_else(|| io::Error::other("invalid keymap verification markers"))
    }

    pub(crate) fn contains(&self, key: &str) -> bool {
        self.read()
            .is_ok_and(|keys| keys.iter().any(|entry| entry == key))
    }

    pub(crate) fn record(&self, key: &str) {
        if !valid_key(key) {
            return;
        }
        let mut keys = self.read().unwrap_or_default();
        keys.retain(|entry| entry != key);
        keys.insert(0, key.to_owned());
        keys.truncate(CAPACITY);
        let bytes = format!("{HEADER}\n{}\n", keys.join("\n"));
        if let Ok(directory) = crate::private_storage::Directory::open(&self.directory, true) {
            let _ = directory.atomic_write("verified".as_ref(), bytes.as_bytes());
        }
    }
}

fn configured_key(config: &crate::config::Config, build: &str, target: &str) -> Option<String> {
    if build.is_empty() {
        return None;
    }
    let mut identity = config.to_yaml().ok()?;
    // The configuration only names a preset of the person's own.
    if let Some(preset) = &config.preset_file {
        identity.push_str("\0preset\0");
        identity.push_str(&preset.source);
    }
    Some(key_for(&identity, build, target))
}

fn key_for(yaml: &str, build: &str, target: &str) -> String {
    // The number changes with the rules of the check: a build without a commit
    // in its identity may share that with an older one.
    crate::hash::sha256_hex(format!("runyte-keymap-flow-v4\0{target}\0{build}\0{yaml}").as_bytes())
}

fn valid_key(key: &str) -> bool {
    key.len() == 64
        && key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn parse(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut lines = std::str::from_utf8(bytes).ok()?.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let keys: Vec<_> = lines.map(str::to_owned).collect();
    (keys.len() <= CAPACITY && keys.iter().all(|key| valid_key(key))).then_some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_store_round_trip_and_read_only_miss() {
        let root = crate::test_support::OwnedTempDir::new().unwrap();
        let store = Store::in_directory(root.path().join("keymaps"));
        let first = key_for("first", "build", "target");
        assert!(!store.contains(&first));
        assert!(!store.directory.exists());
        store.record(&first);
        assert!(store.contains(&first));
        let path = store.directory.join("verified");
        let modified = path.metadata().unwrap().modified().unwrap();
        assert!(store.contains(&first));
        assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
        for index in 0..64 {
            store.record(&key_for(&index.to_string(), "build", "target"));
        }
        assert!(!store.contains(&first));
        assert_eq!(store.read().unwrap().len(), CAPACITY);
        let last = key_for("63", "build", "target");
        store.record(&last);
        assert_eq!(store.read().unwrap().len(), CAPACITY);
        assert_eq!(store.read().unwrap()[0], last);
    }

    #[test]
    fn a_marker_of_older_rules_does_not_count() {
        // Version 2 could record a configuration whose modes were rejected, and
        // version 3 one whose mistakes had removed keys of the Vim preset.
        for version in [1, 2, 3] {
            let old = crate::hash::sha256_hex(
                format!("runyte-keymap-flow-v{version}\0target\0build\0config").as_bytes(),
            );
            assert_ne!(key_for("config", "build", "target"), old);
        }
    }

    #[test]
    fn invalid_files_miss_and_recording_repairs_contents() {
        let root = crate::test_support::OwnedTempDir::new().unwrap();
        let store = Store::in_directory(root.path().join("keymaps"));
        let key = key_for("config", "build", "target");
        store.record(&key);
        let directory =
            crate::private_storage::Directory::open_existing(&store.directory, true).unwrap();
        for bytes in [
            b"wrong header\n".to_vec(),
            format!("{HEADER}\nINVALID\n").into_bytes(),
            vec![b'x'; MAX_BYTES + 1],
        ] {
            directory.atomic_write("verified".as_ref(), &bytes).unwrap();
            assert!(!store.contains(&key));
            store.record(&key);
            assert!(store.contains(&key));
        }
        assert!(parse(format!("{HEADER}\n{}", format!("{key}\n").repeat(65)).as_bytes()).is_none());
        assert!(parse(&[255]).is_none());
    }

    #[test]
    fn unavailable_store_is_optional() {
        let root = crate::test_support::OwnedTempDir::new().unwrap();
        let file = root.path().join("file");
        std::fs::write(&file, b"occupied").unwrap();
        let store = Store::in_directory(file.join("keymaps"));
        let key = key_for("config", "build", "target");
        assert!(!store.contains(&key));
        store.record(&key);
        assert!(!store.contains(&key));
        assert_eq!(std::fs::read(file).unwrap(), b"occupied");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_and_hardlink_records_are_misses() {
        use std::os::unix::fs::symlink;
        let root = crate::test_support::OwnedTempDir::new().unwrap();
        let store = Store::in_directory(root.path().join("keymaps"));
        let key = key_for("config", "build", "target");
        store.record(&key);
        let path = store.directory.join("verified");
        let other = root.path().join("other");
        std::fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        assert!(!store.contains(&key));
        std::fs::remove_file(&path).unwrap();
        std::fs::hard_link(&other, &path).unwrap();
        assert!(!store.contains(&key));
    }

    #[test]
    fn identity_preserves_nested_mapping_order_and_target() {
        assert!(configured_key(&crate::config::Config::default(), "", "target").is_none());
        let first = serde_yaml::from_str::<crate::config::Config>(
            "key-tables:\n  text-normal:\n    bind:\n      'Ctrl-x': move-left\n      'C-x': move-right\n",
        )
        .unwrap();
        let second = serde_yaml::from_str::<crate::config::Config>(
            "key-tables:\n  text-normal:\n    bind:\n      'C-x': move-right\n      'Ctrl-x': move-left\n",
        )
        .unwrap();
        assert_ne!(Store::key(&first), Store::key(&second));
        assert_ne!(
            key_for("config", "a", "linux"),
            key_for("config", "b", "linux")
        );
        assert_ne!(
            key_for("config", "a", "linux"),
            key_for("config", "a", "windows")
        );
    }
}
