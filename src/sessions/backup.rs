// SPDX-License-Identifier: GPL-3.0-only

//! The passwords in a Termora backup: one `age` file, closed with a passphrase
//! the user chooses. The format is public (<https://age-encryption.org/v1>), so
//! `jq -r .passwords backup.json | age -d` opens it without Termora.

use secstr::{SecUtf8, SecVec};

/// Shorter ones are too easy to find by trying.
pub const PASSPHRASE_MIN: usize = 8;

/// Cost of trying one passphrase, 2^18: 256 MiB, what `age` itself uses.
#[cfg(all(feature = "password_manager", not(test)))]
const WORK: u8 = 18;
#[cfg(all(feature = "password_manager", test))]
const WORK: u8 = 10;

/// Slow on purpose: not for the interface's thread.
#[cfg(feature = "password_manager")]
pub fn seal(plain: &SecVec<u8>, passphrase: &SecUtf8) -> Option<String> {
    let mut recipient = age::scrypt::Recipient::new(passphrase.unsecure().to_string().into());
    recipient.set_work_factor(WORK);
    age::encrypt_and_armor(&recipient, plain.unsecure())
        .inspect_err(|error| log::error!("backup: {error}"))
        .ok()
}

/// `None` with the wrong passphrase, or if anything was changed.
#[cfg(feature = "password_manager")]
pub fn unseal(sealed: &str, passphrase: &SecUtf8) -> Option<SecVec<u8>> {
    let mut identity = age::scrypt::Identity::new(passphrase.unsecure().to_string().into());
    // A file made to exhaust the memory is refused.
    identity.set_max_work_factor(20);
    age::decrypt(&identity, sealed.as_bytes())
        .map(SecVec::from)
        .ok()
}

#[cfg(not(feature = "password_manager"))]
pub fn seal(_plain: &SecVec<u8>, _passphrase: &SecUtf8) -> Option<String> {
    None
}

#[cfg(not(feature = "password_manager"))]
pub fn unseal(_sealed: &str, _passphrase: &SecUtf8) -> Option<SecVec<u8>> {
    None
}
