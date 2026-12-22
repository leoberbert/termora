// SPDX-License-Identifier: GPL-3.0-only

//! Session secrets in the system keyring (Secret Service on Linux).
//!
//! The database only records that a secret exists; the secret itself is
//! stored under this application's id and the session id. Errors never
//! contain secret material.

use secstr::SecUtf8;

#[cfg(feature = "password_manager")]
mod imp {
    use super::SecUtf8;
    use crate::identity::{APP_ID, APP_NAME};
    use secret_service::{EncryptionType, SecretService};
    use std::collections::HashMap;

    const KIND: &str = "ssh-session";

    fn attributes(session: &str) -> HashMap<&str, &str> {
        HashMap::from([
            ("application", APP_ID),
            ("kind", KIND),
            ("session", session),
        ])
    }

    fn describe(error: secret_service::Error) -> String {
        format!("Secure storage error: {error}")
    }

    pub async fn store(session: String, label: String, secret: SecUtf8) -> Result<(), String> {
        let ss = SecretService::connect(EncryptionType::Dh)
            .await
            .map_err(describe)?;
        let collection = ss.get_default_collection().await.map_err(describe)?;
        collection.unlock().await.map_err(describe)?;
        collection
            .create_item(
                &format!("{APP_NAME} SSH - {label}"),
                attributes(&session),
                secret.unsecure().as_bytes(),
                true,
                "text/plain",
            )
            .await
            .map_err(describe)?;
        Ok(())
    }

    pub async fn load(session: String) -> Result<Option<SecUtf8>, String> {
        let ss = SecretService::connect(EncryptionType::Dh)
            .await
            .map_err(describe)?;
        let collection = ss.get_default_collection().await.map_err(describe)?;
        collection.unlock().await.map_err(describe)?;
        let items = collection
            .search_items(attributes(&session))
            .await
            .map_err(describe)?;
        let Some(item) = items.first() else {
            return Ok(None);
        };
        let bytes = item.get_secret().await.map_err(describe)?;
        let secret = SecUtf8::from(String::from_utf8_lossy(&bytes).into_owned());
        let mut bytes = bytes;
        bytes.iter_mut().for_each(|b| *b = 0);
        std::hint::black_box(&bytes);
        Ok(Some(secret))
    }

    pub async fn delete(sessions: Vec<String>) -> Result<(), String> {
        if sessions.is_empty() {
            return Ok(());
        }
        let ss = SecretService::connect(EncryptionType::Dh)
            .await
            .map_err(describe)?;
        let collection = ss.get_default_collection().await.map_err(describe)?;
        for session in &sessions {
            for item in collection
                .search_items(attributes(session))
                .await
                .map_err(describe)?
            {
                item.delete().await.map_err(describe)?;
            }
        }
        Ok(())
    }
}

#[cfg(not(feature = "password_manager"))]
mod imp {
    use super::SecUtf8;

    const UNAVAILABLE: &str = "This build has no secure storage support";

    pub async fn store(_session: String, _label: String, _secret: SecUtf8) -> Result<(), String> {
        Err(UNAVAILABLE.into())
    }

    pub async fn load(_session: String) -> Result<Option<SecUtf8>, String> {
        Err(UNAVAILABLE.into())
    }

    pub async fn delete(_sessions: Vec<String>) -> Result<(), String> {
        Ok(())
    }
}

/// Whether secrets can be stored at all in this build.
pub const AVAILABLE: bool = cfg!(feature = "password_manager");

pub use imp::{delete, load, store};
