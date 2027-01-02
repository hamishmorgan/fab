//! The credential of the owner in the UI: the key of the UI, which HTTP Basic authentication
//! sends, with the user name `owner`. Only a request with it gets the forms, and only a post with
//! it changes the store.
//!
//! The key is in the file `ui-key` in the home of the fab, which only its user reads, and which
//! the sandbox of an agent hides. So a process on the host that reaches the port of the UI, such
//! as an agent in its sandbox, reads the pages, but cannot post. The UI makes the file when it
//! does not exist, and the key stays the same when the UI starts again.
//!
//! Basic authentication is the building block, not a cookie, because a browser sends its
//! credential only to the origin that asked for it, with its port. A browser sends a cookie of
//! `localhost` also to each other port of `localhost`, where another program can listen.
//!
//! The crates `base64` and `subtle` could replace the encoder of the header and the comparison in
//! constant time (`forms::same`). The UI does not add them, because it needs only one encode of a
//! short text and one comparison, each a few lines that the tests check.

use super::{Response, Ui, forms};
use anyhow::{Context, Result};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// The name of the file of the key in the home of the fab.
pub const FILE: &str = "ui-key";

/// The key of the UI in the home of the fab `home`. Makes it if the file does not exist.
pub fn key(home: &Path) -> Result<String> {
    let path = home.join(FILE);
    if let Ok(key) = std::fs::read_to_string(&path) {
        return Ok(key.trim().to_string());
    }
    let key = forms::secret()?;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(format!("{key}\n").as_bytes()))
        .with_context(|| format!("cannot write the key of the UI to {}", path.display()))?;
    Ok(key)
}

impl Ui {
    /// The header `Authorization` of a request, `auth`, has the key of the owner. A UI with no key
    /// has no owner.
    pub(super) fn is_owner(&self, auth: Option<&str>) -> bool {
        let expected = basic(&self.key);
        !self.key.is_empty() && auth.is_some_and(|auth| forms::same(auth.trim(), &expected))
    }

    /// The answer to a request that needs the owner and does not have the key.
    pub(super) fn unauthorized(&self) -> Response {
        if self.key.is_empty() {
            return self.error(401, "Refused", "This UI is read-only: it changes nothing.");
        }
        let mut response = self.error(
            401,
            "Log in",
            &format!(
                "Only the owner changes the store. Give the user name owner, and the key in the \
                 file {FILE} in the home of the fab."
            ),
        );
        response.headers.push((
            "WWW-Authenticate",
            "Basic realm=\"fab\", charset=\"UTF-8\"".into(),
        ));
        response
    }

    /// The answer to `/login`: the owner goes to the overview, and another client gets a request
    /// for the key.
    pub(super) fn login(&self, auth: Option<&str>) -> Response {
        if self.is_owner(auth) {
            return super::redirect("/");
        }
        self.unauthorized()
    }
}

/// The value of the header `Authorization` that gives the user name `owner` and `key`.
pub fn basic(key: &str) -> String {
    format!("Basic {}", base64(&format!("owner:{key}")))
}

/// `text` in the base64 of RFC 4648, with padding.
fn base64(text: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in text.as_bytes().chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let bits = u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(bits >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_as_rfc_4648_says() {
        for (text, code) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(text), code, "{text}");
        }
    }

    #[test]
    fn the_key_is_made_once_and_only_its_user_reads_it() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let first = key(home.path()).unwrap();
        assert_eq!(first.len(), 32);
        assert_eq!(key(home.path()).unwrap(), first);
        let mode = std::fs::metadata(home.path().join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
