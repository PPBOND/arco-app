//! Paired hosts. Each host keeps its own record and its own credential.
//!
//! Records hold nothing secret and live in `hosts.json` in the app's private data directory. The
//! credential of each host goes to a [`SecretStore`], which the app backs with the Android
//! Keystore or the iOS Keychain: the session of a direct pairing, or this phone's key and route
//! for a computer behind a relay (see [`crate::relay`]). Nothing crosses from one host to another.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::{pairing::HostOrigin, tr};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRecord {
    /// Local identifier, also the key of the credential in the secret store.
    pub id: String,
    /// The host's own HTTPS origin, or the origin of the relay that reaches it.
    pub origin: HostOrigin,
    /// Set for a computer reached through an Arco relay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<RelayHost>,
    /// The host name the core reported, or the origin host before the first connection.
    pub label: String,
    pub device_name: String,
    /// The device ID the host assigned, needed to revoke this pairing. Empty while a relay
    /// pairing waits for the computer's answer.
    pub device_id: String,
    pub paired_at: i64,
    #[serde(default)]
    pub last_connected_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayHost {
    /// The computer's public key. It pins every connection and is not secret.
    pub host_key: String,
}

impl HostRecord {
    /// A relay pairing whose answer never arrived. The next connection the computer accepts
    /// completes it; one it refuses means it was not approved.
    pub fn is_pending(&self) -> bool {
        self.relay.is_some() && self.device_id.is_empty()
    }

    /// Both records name the same computer: the same direct origin, or the same key on the same
    /// relay. Moving to another relay needs a fresh pairing.
    pub fn same_host(&self, other: &HostRecord) -> bool {
        self.origin == other.origin
            && match (&self.relay, &other.relay) {
                (None, None) => true,
                (Some(mine), Some(theirs)) => mine.host_key == theirs.host_key,
                _ => false,
            }
    }
}

/// Where session credentials are kept. Implementations must not log or copy the secret.
pub trait SecretStore: Send + Sync {
    fn load(&self, key: &str) -> io::Result<Option<String>>;
    fn save(&self, key: &str, secret: &str) -> io::Result<()>;
    fn delete(&self, key: &str) -> io::Result<()>;
}

/// Keeps secrets for the lifetime of the process only. Used by tests.
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn load(&self, key: &str) -> io::Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }

    fn save(&self, key: &str, secret: &str) -> io::Result<()> {
        self.0.lock().unwrap().insert(key.into(), secret.into());
        Ok(())
    }

    fn delete(&self, key: &str) -> io::Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Default)]
struct HostFile {
    version: u32,
    hosts: Vec<HostRecord>,
}

const HOST_FILE_VERSION: u32 = 1;

/// The list of paired hosts on disk.
pub struct HostBook {
    path: PathBuf,
    hosts: Vec<HostRecord>,
}

impl HostBook {
    /// Opens `hosts.json` in `dir`, creating nothing until the first change.
    pub fn open(dir: &Path) -> io::Result<Self> {
        let path = dir.join("hosts.json");
        let hosts = match fs::read(&path) {
            Ok(bytes) => {
                let file: HostFile = serde_json::from_slice(&bytes)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
                file.hosts
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(Self { path, hosts })
    }

    pub fn hosts(&self) -> &[HostRecord] {
        &self.hosts
    }

    pub fn get(&self, id: &str) -> Option<&HostRecord> {
        self.hosts.iter().find(|host| host.id == id)
    }

    /// The record of the same computer as `record`, if this phone already paired with it.
    pub fn find_same(&self, record: &HostRecord) -> Option<&HostRecord> {
        self.hosts.iter().find(|host| host.same_host(record))
    }

    /// Records a new pairing and stores its credential. One pairing per computer: remove the
    /// old one first, so the host never keeps a device this phone forgot.
    pub fn add(
        &mut self,
        record: HostRecord,
        session: &str,
        secrets: &dyn SecretStore,
    ) -> io::Result<()> {
        if self.find_same(&record).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                tr!(
                    "这台电脑已经配对过了。请先移除，再重新配对。",
                    "This host is already paired. Remove it before pairing again."
                ),
            ));
        }
        secrets.save(&record.id, session)?;
        self.hosts.push(record);
        if let Err(error) = self.write() {
            let record = self.hosts.pop().expect("the record was just added");
            let _ = secrets.delete(&record.id);
            return Err(error);
        }
        Ok(())
    }

    /// Updates the label or last connection time of a host.
    pub fn update(&mut self, id: &str, change: impl FnOnce(&mut HostRecord)) -> io::Result<()> {
        let Some(host) = self.hosts.iter_mut().find(|host| host.id == id) else {
            return Ok(());
        };
        change(host);
        self.write()
    }

    /// Forgets a host and its credential. The credential goes first; if either step fails the
    /// host stays listed, so removing it again retries the rest.
    pub fn remove(&mut self, id: &str, secrets: &dyn SecretStore) -> io::Result<()> {
        secrets.delete(id)?;
        let Some(position) = self.hosts.iter().position(|host| host.id == id) else {
            return Ok(());
        };
        let record = self.hosts.remove(position);
        if let Err(error) = self.write() {
            self.hosts.insert(position, record);
            return Err(error);
        }
        Ok(())
    }

    fn write(&self) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let file = HostFile {
            version: HOST_FILE_VERSION,
            hosts: self.hosts.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
        let staging = self.path.with_extension("json.tmp");
        fs::write(&staging, bytes)?;
        fs::rename(&staging, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, origin: &str) -> HostRecord {
        HostRecord {
            id: id.into(),
            origin: HostOrigin::parse(origin).unwrap(),
            relay: None,
            label: "host".into(),
            device_name: "Phone".into(),
            device_id: "d".repeat(32),
            paired_at: 1,
            last_connected_at: None,
        }
    }

    #[test]
    fn hosts_and_credentials_are_kept_apart() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = MemorySecrets::default();
        let mut book = HostBook::open(dir.path()).unwrap();
        book.add(
            record("one", "https://one.example.test"),
            "secret-one",
            &secrets,
        )
        .unwrap();
        book.add(
            record("two", "https://two.example.test"),
            "secret-two",
            &secrets,
        )
        .unwrap();
        let error = book
            .add(
                record("three", "https://one.example.test/"),
                "secret-three",
                &secrets,
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(secrets.load("three").unwrap(), None);

        let stored = fs::read_to_string(dir.path().join("hosts.json")).unwrap();
        assert!(!stored.contains("secret-"));

        book.update("two", |host| host.last_connected_at = Some(5))
            .unwrap();
        book.remove("one", &secrets).unwrap();
        assert_eq!(secrets.load("one").unwrap(), None);
        assert_eq!(secrets.load("two").unwrap().as_deref(), Some("secret-two"));

        let reopened = HostBook::open(dir.path()).unwrap();
        assert_eq!(reopened.hosts().len(), 1);
        assert_eq!(reopened.get("two").unwrap().last_connected_at, Some(5));
    }

    #[test]
    fn computers_behind_one_relay_are_told_apart_by_their_key() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = MemorySecrets::default();
        let mut book = HostBook::open(dir.path()).unwrap();
        let relay = |id: &str, key: &str| HostRecord {
            relay: Some(RelayHost {
                host_key: key.into(),
            }),
            device_id: String::new(),
            ..record(id, "https://relay.example.test:50000")
        };
        book.add(relay("a", "key-a"), "secret-a", &secrets).unwrap();
        book.add(relay("b", "key-b"), "secret-b", &secrets).unwrap();
        assert!(book.get("a").unwrap().is_pending());
        // The same computer again, and a direct pairing at the relay's address, are refused
        // and accepted respectively.
        let again = book.add(relay("c", "key-a"), "secret-c", &secrets).unwrap_err();
        assert_eq!(again.kind(), io::ErrorKind::AlreadyExists);
        book.add(record("d", "https://relay.example.test:50000"), "secret-d", &secrets)
            .unwrap();

        let stored = fs::read_to_string(dir.path().join("hosts.json")).unwrap();
        assert!(stored.contains("\"hostKey\": \"key-a\""), "{stored}");
        let reopened = HostBook::open(dir.path()).unwrap();
        assert_eq!(reopened.get("b").unwrap().relay.as_ref().unwrap().host_key, "key-b");
        assert_eq!(reopened.get("d").unwrap().relay, None);
    }

    /// A secret store that refuses to delete one key, like a Keystore entry that cannot be removed.
    struct StuckSecrets {
        inner: MemorySecrets,
        stuck: &'static str,
    }

    impl SecretStore for StuckSecrets {
        fn load(&self, key: &str) -> io::Result<Option<String>> {
            self.inner.load(key)
        }

        fn save(&self, key: &str, secret: &str) -> io::Result<()> {
            self.inner.save(key, secret)
        }

        fn delete(&self, key: &str) -> io::Result<()> {
            if key == self.stuck {
                return Err(io::Error::other("refused"));
            }
            self.inner.delete(key)
        }
    }

    #[test]
    fn a_failed_removal_keeps_the_host_listed_and_other_credentials_intact() {
        let dir = tempfile::tempdir().unwrap();
        let secrets = StuckSecrets {
            inner: MemorySecrets::default(),
            stuck: "one",
        };
        let mut book = HostBook::open(dir.path()).unwrap();
        book.add(record("one", "https://one.example.test"), "secret-one", &secrets)
            .unwrap();
        book.add(record("two", "https://two.example.test"), "secret-two", &secrets)
            .unwrap();
        assert!(book.remove("one", &secrets).is_err());
        // Still listed, in memory and on disk, so removing it again retries.
        assert!(book.get("one").is_some());
        assert!(HostBook::open(dir.path()).unwrap().get("one").is_some());
        assert_eq!(secrets.load("two").unwrap().as_deref(), Some("secret-two"));

        // A record that cannot be written back stays listed too.
        let mut locked = HostBook::open(dir.path()).unwrap();
        fs::create_dir_all(dir.path().join("hosts.json.tmp")).unwrap();
        assert!(locked.remove("two", &secrets).is_err());
        assert!(locked.get("two").is_some());
        assert_eq!(secrets.load("one").unwrap().as_deref(), Some("secret-one"));
    }
}
