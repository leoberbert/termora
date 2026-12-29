// SPDX-License-Identifier: GPL-3.0-only

//! Session secrets in the system keyring (Secret Service on Linux).
//!
//! The database only records that a secret exists; the secret itself is
//! stored under this application's id and the session id. Errors never
//! contain secret material.

use crate::fl;
use secstr::SecUtf8;

/// Why the keyring did not answer. The details go to the log, which never
/// gets secret material.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// No service, or it broke while answering.
    Unavailable,
    /// The service answered that access is not allowed.
    Refused,
    /// The user dismissed the keyring's own prompt.
    Cancelled,
    /// The service has no default collection to keep secrets in.
    NoCollection,
    NotFound,
    /// Storing would replace another entry.
    Exists,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            Self::Unavailable => fl!("keyring-unavailable"),
            Self::Refused => fl!("keyring-refused"),
            Self::Cancelled => fl!("keyring-cancelled"),
            Self::NoCollection => fl!("keyring-no-collection"),
            Self::NotFound => fl!("keyring-not-found"),
            Self::Exists => fl!("keyring-exists"),
        })
    }
}

#[cfg(feature = "password_manager")]
mod imp {
    use super::{Error, SecUtf8};
    use crate::identity::{APP_ID, APP_NAME};
    use secret_service::{Collection, EncryptionType, SecretService};
    use std::collections::HashMap;

    const KIND: &str = "ssh-session";

    impl From<secret_service::Error> for Error {
        fn from(error: secret_service::Error) -> Self {
            use secret_service::Error as E;
            log::warn!("keyring: {error}");
            match error {
                E::Prompt => Self::Cancelled,
                E::Locked => Self::Refused,
                // D-Bus errors only tell their name in the message.
                error if refused(&error.to_string()) => Self::Refused,
                _ => Self::Unavailable,
            }
        }
    }

    pub(super) fn refused(message: &str) -> bool {
        ["AccessDenied", "NotAuthorized", "IsLocked"]
            .iter()
            .any(|name| message.contains(name))
    }

    fn attributes(session: &str) -> HashMap<&str, &str> {
        HashMap::from([
            ("application", APP_ID),
            ("kind", KIND),
            ("session", session),
        ])
    }

    pub async fn connect<'a>() -> Result<SecretService<'a>, Error> {
        Ok(SecretService::connect(EncryptionType::Dh).await?)
    }

    /// The default collection; the service may ask the user to unlock it.
    pub async fn unlocked<'a>(ss: &'a SecretService<'_>) -> Result<Collection<'a>, Error> {
        let collection = match ss.get_default_collection().await {
            Err(secret_service::Error::NoResult) => return Err(Error::NoCollection),
            other => other?,
        };
        collection.unlock().await?;
        Ok(collection)
    }

    pub async fn store(session: String, label: String, secret: SecUtf8) -> Result<(), Error> {
        let ss = connect().await?;
        create(&unlocked(&ss).await?, &session, &label, &secret).await
    }

    async fn create(
        collection: &Collection<'_>,
        session: &str,
        label: &str,
        secret: &SecUtf8,
    ) -> Result<(), Error> {
        collection
            .create_item(
                &format!("{APP_NAME} SSH - {label}"),
                attributes(session),
                secret.unsecure().as_bytes(),
                true,
                "text/plain",
            )
            .await?;
        Ok(())
    }

    /// Stores many at once, asking to unlock only once. How many of them, in
    /// order, are there; the first failure ends it.
    pub async fn store_all(items: &[(String, String, SecUtf8)]) -> (usize, Option<Error>) {
        let mut stored = 0;
        let result = async {
            let ss = connect().await?;
            let collection = unlocked(&ss).await?;
            for (session, label, secret) in items {
                create(&collection, session, label, secret).await?;
                stored += 1;
            }
            Ok(())
        }
        .await;
        (stored, result.err())
    }

    pub async fn load(session: String) -> Result<Option<SecUtf8>, Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        first(&collection, attributes(&session)).await
    }

    /// Reads many at once, asking to unlock only once.
    pub async fn load_all(sessions: &[String]) -> Result<Vec<Option<SecUtf8>>, Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        let mut found = Vec::with_capacity(sessions.len());
        for session in sessions {
            found.push(first(&collection, attributes(session)).await?);
        }
        Ok(found)
    }

    /// An entry of the Passwords menu, as `password_manager` keeps it.
    fn named(name: &str) -> HashMap<&str, &str> {
        HashMap::from([("application", APP_ID), ("identifier", name)])
    }

    /// How many entries the Passwords menu has, without asking to unlock.
    pub async fn count_named() -> Result<usize, Error> {
        let ss = connect().await?;
        let collection = match ss.get_default_collection().await {
            Err(secret_service::Error::NoResult) => return Ok(0),
            other => other?,
        };
        let items = collection
            .search_items(HashMap::from([("application", APP_ID)]))
            .await?;
        let mut count = 0;
        for item in items {
            count += usize::from(item.get_attributes().await?.contains_key("identifier"));
        }
        Ok(count)
    }

    /// Every entry of the Passwords menu.
    pub async fn load_named() -> Result<Vec<(String, SecUtf8)>, Error> {
        let ss = connect().await?;
        let collection = match unlocked(&ss).await {
            Err(Error::NoCollection) => return Ok(Vec::new()),
            other => other?,
        };
        let items = collection
            .search_items(HashMap::from([("application", APP_ID)]))
            .await?;
        let mut found = Vec::with_capacity(items.len());
        for item in items {
            if let Some(name) = item.get_attributes().await?.remove("identifier")
                && let Some(secret) = first(&collection, named(&name)).await?
            {
                found.push((name, secret));
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(found)
    }

    /// Adds entries to the Passwords menu. One that exists is never replaced;
    /// those with another password are returned. Can be repeated.
    pub async fn store_named(items: &[(String, SecUtf8)]) -> Result<Vec<String>, Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        let mut different = Vec::new();
        for (name, secret) in items {
            match first(&collection, named(name)).await? {
                Some(there) if there == *secret => {}
                Some(_) => different.push(name.clone()),
                None => {
                    collection
                        .create_item(
                            &format!("{APP_NAME} - {name}"),
                            named(name),
                            secret.unsecure().as_bytes(),
                            true,
                            "text/plain",
                        )
                        .await?;
                }
            }
        }
        Ok(different)
    }

    /// Passwords Zashterminal keeps under these session names.
    pub async fn load_zash(names: Vec<String>) -> Result<Vec<Option<SecUtf8>>, Error> {
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        let mut found = Vec::with_capacity(names.len());
        for name in &names {
            let attributes = HashMap::from([
                ("xdg:schema", "org.leoberbert.zashterminal.Password"),
                ("session_name", name.as_str()),
            ]);
            found.push(first(&collection, attributes).await?);
        }
        Ok(found)
    }

    async fn first(
        collection: &Collection<'_>,
        attributes: HashMap<&str, &str>,
    ) -> Result<Option<SecUtf8>, Error> {
        let items = collection.search_items(attributes).await?;
        let Some(item) = items.first() else {
            return Ok(None);
        };
        let mut bytes = item.get_secret().await?;
        let secret = SecUtf8::from(String::from_utf8_lossy(&bytes).into_owned());
        bytes.iter_mut().for_each(|b| *b = 0);
        std::hint::black_box(&bytes);
        Ok(Some(secret))
    }

    pub async fn delete(sessions: Vec<String>) -> Result<(), Error> {
        if sessions.is_empty() {
            return Ok(());
        }
        let ss = connect().await?;
        let collection = unlocked(&ss).await?;
        for session in &sessions {
            for item in collection.search_items(attributes(session)).await? {
                item.delete().await?;
            }
        }
        Ok(())
    }
}

#[cfg(not(feature = "password_manager"))]
mod imp {
    use super::{Error, SecUtf8};

    pub async fn store(_session: String, _label: String, _secret: SecUtf8) -> Result<(), Error> {
        Err(Error::Unavailable)
    }

    pub async fn store_all(_items: &[(String, String, SecUtf8)]) -> (usize, Option<Error>) {
        (0, Some(Error::Unavailable))
    }

    pub async fn load(_session: String) -> Result<Option<SecUtf8>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn load_all(_sessions: &[String]) -> Result<Vec<Option<SecUtf8>>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn count_named() -> Result<usize, Error> {
        Ok(0)
    }

    pub async fn load_named() -> Result<Vec<(String, SecUtf8)>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn store_named(_items: &[(String, SecUtf8)]) -> Result<Vec<String>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn load_zash(_names: Vec<String>) -> Result<Vec<Option<SecUtf8>>, Error> {
        Err(Error::Unavailable)
    }

    pub async fn delete(_sessions: Vec<String>) -> Result<(), Error> {
        Ok(())
    }
}

/// Whether secrets can be stored at all in this build.
pub const AVAILABLE: bool = cfg!(feature = "password_manager");

#[cfg(feature = "password_manager")]
pub use imp::{connect, unlocked};
pub use imp::{
    count_named, delete, load, load_all, load_named, load_zash, store, store_all, store_named,
};

#[cfg(all(test, feature = "password_manager"))]
mod tests {
    use super::Error;

    #[test]
    fn dismissed_locked_and_missing_services_are_told_apart() {
        use secret_service::Error as E;
        assert_eq!(Error::from(E::Prompt), Error::Cancelled);
        assert_eq!(Error::from(E::Locked), Error::Refused);
        assert_eq!(Error::from(E::Unavailable), Error::Unavailable);
        assert_eq!(Error::from(E::PromptDisconnected), Error::Unavailable);
        assert!(super::imp::refused(
            "org.freedesktop.DBus.Error.AccessDenied: rejected"
        ));
        assert!(!super::imp::refused(
            "org.freedesktop.DBus.Error.ServiceUnknown: not provided"
        ));
    }
}
