//! Paired hosts. Each host keeps its own record and its own session credential.
//!
//! Records hold nothing secret and live in `hosts.json` in the app's private data directory. The
//! session credential of each host goes to a [`SecretStore`], which the app backs with the Android
//! Keystore or the iOS Keychain. Nothing here crosses from one host to another.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::pairing::HostOrigin;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostRecord {
    /// Local identifier, also the key of the credential in the secret store.
    pub id: String,
    pub origin: HostOrigin,
    /// The host name the core reported, or the origin host before the first connection.
    pub label: String,
    pub device_name: String,
    /// The device ID the host assigned, needed to revoke this pairing.
    pub device_id: String,
    pub paired_at: i64,
    #[serde(default)]
    pub last_connected_at: Option<i64>,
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

    pub fn find_origin(&self, origin: &HostOrigin) -> Option<&HostRecord> {
        self.hosts.iter().find(|host| &host.origin == origin)
    }

    /// Records a new pairing and stores its credential. One pairing per origin: remove the old
    /// one first, so the host never keeps a device this phone forgot.
    pub fn add(
        &mut self,
        record: HostRecord,
        session: &str,
        secrets: &dyn SecretStore,
    ) -> io::Result<()> {
        if self.find_origin(&record.origin).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "This host is already paired. Remove it before pairing again.",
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

    /// Forgets a host and its credential.
    pub fn remove(&mut self, id: &str, secrets: &dyn SecretStore) -> io::Result<()> {
        secrets.delete(id)?;
        self.hosts.retain(|host| host.id != id);
        self.write()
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
}
