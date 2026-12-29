// SPDX-License-Identifier: GPL-3.0-only

//! Passwords that come with imported sessions: those other programs saved, and
//! those of a Termora backup.
//!
//! They are only opened once the user confirmed the import, live in memory
//! until the keyring has them, and are never written anywhere else.

use super::interchange::{self, ImportedSession, InBackup};
use crate::connections::credentials;
use secstr::SecUtf8;
use std::sync::Arc;

/// A password found with an imported session, still closed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Found {
    /// SecureCRT's "Password V2", which Zashterminal uses too: hexadecimal,
    /// without the `02:` prefix. Often it opens without a passphrase, so it is
    /// handled as the password itself.
    Encrypted(SecUtf8),
    /// Old Zashterminal files.
    Plain(SecUtf8),
    /// Zashterminal keeps it in the keyring, if there is one.
    ZashKeyring,
    /// SecureCRT's older and newer formats: there is one, but it stays there.
    Unsupported,
    /// A Termora backup with passwords; this session may have none in it.
    Backup(InBackup),
}

impl Found {
    /// Reads SecureCRT's `02:<hex>`, the only version supported.
    pub fn password_v2(value: &str) -> Option<Self> {
        match value.trim().strip_prefix("02:") {
            Some(hex) => (!hex.is_empty()).then(|| Self::Encrypted(hex.into())),
            None => (!value.trim().is_empty()).then_some(Self::Unsupported),
        }
    }

    /// Needs a passphrase the file does not have.
    pub fn is_locked(&self) -> bool {
        match self {
            Self::Encrypted(hex) => decrypt(hex, "").is_none(),
            Self::Backup(_) => true,
            _ => false,
        }
    }
}

/// What came out of the passwords of the chosen sessions.
#[derive(Default)]
pub struct Opened {
    /// One for each session.
    pub secrets: Vec<Option<SecUtf8>>,
    /// Names of the sessions whose password could not be read.
    pub unread: Vec<String>,
    /// Entries of the Passwords menu, from a backup.
    pub named: Vec<(String, SecUtf8)>,
    /// There were locked ones and the passphrase opened none.
    pub wrong_passphrase: bool,
}

/// `backup` holds the closed passwords of a Termora backup.
pub async fn open(
    sessions: &[ImportedSession],
    backup: Option<&Arc<str>>,
    passphrase: &SecUtf8,
) -> Opened {
    let mut opened = Opened::default();
    let (mut locked, mut unlocked) = (0, 0);
    let mut in_keyring = Vec::new();
    let mut in_backup = interchange::Opened::default();
    if let Some(closed) = backup.cloned() {
        let (done, result) = tokio::sync::oneshot::channel();
        let passphrase = passphrase.clone();
        std::thread::spawn(move || {
            let _ = done.send(interchange::open_passwords(&closed, &passphrase));
        });
        let Some(found) = result.await.ok().flatten() else {
            opened.wrong_passphrase = true;
            return opened;
        };
        in_backup = found;
        opened.named = std::mem::take(&mut in_backup.named);
    }
    for (index, session) in sessions.iter().enumerate() {
        let secret = match &session.secret {
            None => None,
            Some(Found::Plain(secret)) => Some(secret.clone()),
            Some(Found::Backup(entry)) => entry.password(&in_backup).unwrap_or_else(|()| {
                opened.unread.push(session.draft.name.clone());
                None
            }),
            Some(Found::ZashKeyring) => {
                in_keyring.push(index);
                None
            }
            Some(Found::Unsupported) => {
                opened.unread.push(session.draft.name.clone());
                None
            }
            Some(Found::Encrypted(hex)) => {
                let secret = decrypt(hex, "").or_else(|| {
                    locked += 1;
                    let secret = decrypt(hex, passphrase.unsecure());
                    unlocked += usize::from(secret.is_some());
                    secret
                });
                if secret.is_none() {
                    opened.unread.push(session.draft.name.clone());
                }
                secret
            }
        };
        // An empty password is no password.
        opened
            .secrets
            .push(secret.filter(|secret| !secret.unsecure().is_empty()));
    }
    opened.wrong_passphrase = locked > 0 && unlocked == 0;
    if !in_keyring.is_empty() && !opened.wrong_passphrase {
        let names = in_keyring
            .iter()
            .map(|&index| sessions[index].draft.name.clone())
            .collect();
        match credentials::load_zash(names).await {
            Ok(found) => {
                for (index, secret) in in_keyring.into_iter().zip(found) {
                    opened.secrets[index] = secret;
                }
            }
            Err(_) => opened.unread.extend(
                in_keyring
                    .into_iter()
                    .map(|index| sessions[index].draft.name.clone()),
            ),
        }
    }
    opened
}

/// AES-256-CBC keyed with the passphrase's SHA-256. The content is a length,
/// the password, its SHA-256 and random padding, so a wrong passphrase is
/// always noticed.
#[cfg(feature = "password_manager")]
fn decrypt(hex: &SecUtf8, passphrase: &str) -> Option<SecUtf8> {
    use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::NoPadding};
    use sha2::{Digest, Sha256};

    let (pairs, []) = hex.unsecure().as_bytes().as_chunks::<2>() else {
        return None;
    };
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut data = pairs
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect::<Option<Vec<u8>>>()?;
    let key = Sha256::digest(passphrase.as_bytes());
    let secret = cbc::Decryptor::<aes::Aes256>::new(&key, &[0; 16].into())
        .decrypt_padded::<NoPadding>(&mut data)
        .ok()
        .and_then(|plain| {
            let (length, rest) = plain.split_first_chunk::<4>()?;
            let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
            let password = rest.get(..length)?;
            let digest = rest.get(length..length.checked_add(32)?)?;
            if Sha256::digest(password)[..] != *digest {
                return None;
            }
            std::str::from_utf8(password).ok().map(SecUtf8::from)
        });
    data.fill(0);
    std::hint::black_box(&data);
    secret
}

#[cfg(not(feature = "password_manager"))]
fn decrypt(_hex: &SecUtf8, _passphrase: &str) -> Option<SecUtf8> {
    None
}

#[cfg(all(test, feature = "password_manager"))]
mod tests {
    use super::*;

    // Written by Zashterminal, without and with a passphrase ("mestra").
    const OPEN: &str = "02:958ae4fb4a30de115789ff4960b5a7809ab7cd946a305f7f45bcdead95d5b5e17c5e7d0ca4abae1f7e19fdf7c6843ddb";
    const LOCKED: &str = "02:ed64167d4418896f70f5e7474402b94609e2989f45e86957d22e733d33b73f7edec2fd1d380749c60e3e79ffe02f7bd73648c9d2ef6ec58ebfc907427eaee15f";

    fn session(name: &str, secret: Option<Found>) -> ImportedSession {
        let mut session = ImportedSession {
            secret,
            ..ImportedSession::default()
        };
        session.draft.name = name.into();
        session
    }

    fn run(sessions: &[ImportedSession], passphrase: &str) -> Opened {
        cosmic::iced::futures::executor::block_on(open(sessions, None, &passphrase.into()))
    }

    #[test]
    fn passwords_written_by_zashterminal_are_read() {
        let sessions = [
            session("open", Found::password_v2(OPEN)),
            session("none", None),
            session("locked", Found::password_v2(LOCKED)),
        ];
        assert!(!sessions[0].secret.as_ref().unwrap().is_locked());
        assert!(sessions[2].secret.as_ref().unwrap().is_locked());
        let opened = run(&sessions, "mestra");
        let texts: Vec<_> = opened
            .secrets
            .iter()
            .map(|s| s.as_ref().map(|s| s.unsecure().to_string()))
            .collect();
        assert_eq!(
            texts,
            [Some("sênha 1".into()), None, Some("SenhaMestra2".into())]
        );
        assert!(opened.unread.is_empty() && !opened.wrong_passphrase);
        assert!(run(&sessions, "outra").wrong_passphrase);
    }

    #[test]
    fn a_damaged_password_is_reported_and_never_guessed() {
        let mut damaged = OPEN.to_string();
        damaged.replace_range(40..41, "0");
        for value in [damaged.as_str(), "02:abc", "02:zz", "02:00", "02:é"] {
            let sessions = [
                session("bad", Found::password_v2(value)),
                session("locked", Found::password_v2(LOCKED)),
            ];
            let opened = run(&sessions, "mestra");
            assert_eq!(opened.unread, ["bad"], "{value}");
            assert!(opened.secrets[0].is_none() && opened.secrets[1].is_some());
        }
        assert!(Found::password_v2("02:").is_none());
        assert!(Found::password_v2(" ").is_none());
    }

    #[test]
    fn a_password_in_another_format_is_reported() {
        let sessions = [session("new", Found::password_v2("03:00ff"))];
        assert!(!sessions[0].secret.as_ref().unwrap().is_locked());
        let opened = run(&sessions, "");
        assert_eq!(opened.unread, ["new"]);
        assert!(opened.secrets[0].is_none() && !opened.wrong_passphrase);
    }
}
