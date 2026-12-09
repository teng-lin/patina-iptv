//! Stable Secret Service backend with a bounded unlock prompt. Attribute names
//! match keyring's existing item, so this does not create a second credential.
use dbus_secret_service::{EncryptionType, SecretService};
use std::{collections::HashMap, path::Path};

use crate::host::library_key::{LOCKED, LOCKED_NEW, NO_KEYRING, NO_KEYRING_NEW};
pub(super) struct Entry {
    broker: SecretService,
    service: String,
    account: String,
    label: String,
}
fn error(error: dbus_secret_service::Error) -> keyring::Error {
    keyring::Error::PlatformFailure(Box::new(error))
}
pub(super) fn recovery_error(
    failure: &keyring::Error,
    root: &Path,
    database: &Path,
) -> Option<iptv_runtime::Error> {
    use dbus_secret_service::Error;
    let key = match failure {
        keyring::Error::NoStorageAccess(_) => LOCKED,
        keyring::Error::PlatformFailure(source) => match source.downcast_ref::<Error>()? {
            Error::Unavailable | Error::NoResult => NO_KEYRING,
            Error::Locked | Error::Prompt => LOCKED,
            Error::Dbus(error) => match error.name()? {
                "org.freedesktop.DBus.Error.ServiceUnknown"
                | "org.freedesktop.DBus.Error.NameHasNoOwner"
                | "org.freedesktop.DBus.Error.NoServer"
                | "org.freedesktop.DBus.Error.FileNotFound"
                | "org.freedesktop.DBus.Error.Spawn.ExecFailed"
                | "org.freedesktop.DBus.Error.Spawn.ServiceNotFound"
                | "org.freedesktop.DBus.Error.NotSupported" => NO_KEYRING,
                "org.freedesktop.Secret.Error.IsLocked" => LOCKED,
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    };
    let reason = if database == root.join("iptv.sqlite") && super::file_key::is_new_profile(root) {
        if key == LOCKED {
            LOCKED_NEW
        } else {
            NO_KEYRING_NEW
        }
    } else {
        key
    };
    Some(iptv_runtime::Error::key_unavailable(reason))
}

fn unlock_error(failure: dbus_secret_service::Error) -> keyring::Error {
    // The service reported a locked item or collection before we prompted.
    keyring::Error::NoStorageAccess(Box::new(failure))
}
impl Entry {
    pub(super) fn new(service: &str, account: &str, label: String) -> Result<Self, keyring::Error> {
        let broker = SecretService::connect_with_max_prompt_timeout(EncryptionType::Dh, 30)
            .map_err(error)?;
        Ok(Self {
            broker,
            service: service.to_owned(),
            account: account.to_owned(),
            label,
        })
    }
    fn attributes(&self) -> HashMap<&str, &str> {
        HashMap::from([
            ("service", self.service.as_str()),
            ("username", self.account.as_str()),
            ("target", "default"),
        ])
    }
    pub(super) fn get_secret(&self) -> Result<Vec<u8>, keyring::Error> {
        let found = self.broker.search_items(self.attributes()).map_err(error)?;
        let count = found.locked.len() + found.unlocked.len();
        if count == 0 {
            return Err(keyring::Error::NoEntry);
        }
        if count != 1 {
            return Err(keyring::Error::Ambiguous(Vec::new()));
        }
        let item = found
            .unlocked
            .first()
            .or_else(|| found.locked.first())
            .expect("one item");
        if item.is_locked().map_err(error)? {
            item.unlock().map_err(unlock_error)?;
        }
        item.get_secret().map_err(error)
    }
    pub(super) fn set_secret(&self, secret: &[u8]) -> Result<(), keyring::Error> {
        let collection = self.broker.get_default_collection().map_err(error)?;
        if collection.is_locked().map_err(error)? {
            collection.unlock().map_err(unlock_error)?;
        }
        let mut attributes = self.attributes();
        attributes.insert("application", "rust-keyring");
        collection
            .create_item(&self.label, attributes, secret, true, "text/plain")
            .map_err(error)?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn lock_collection(&self) -> Result<(), keyring::Error> {
        self.broker
            .get_default_collection()
            .map_err(error)?
            .lock()
            .map_err(error)
    }

    #[cfg(test)]
    pub(super) fn add_session_duplicate(&self, secret: &[u8]) -> Result<(), keyring::Error> {
        self.broker
            .get_collection_by_alias("session")
            .map_err(error)?
            .create_item(
                "Generated duplicate pairing",
                self.attributes(),
                secret,
                false,
                "text/plain",
            )
            .map_err(error)?;
        Ok(())
    }

    pub(super) fn delete_secret(&self) -> Result<(), keyring::Error> {
        let found = self.broker.search_items(self.attributes()).map_err(error)?;
        for item in found.unlocked.iter().chain(&found.locked) {
            if item.is_locked().map_err(error)? {
                item.unlock().map_err(error)?;
            }
            item.delete().map_err(error)?;
        }
        Ok(())
    }
}
