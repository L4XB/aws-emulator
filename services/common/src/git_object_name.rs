// SPDX-License-Identifier: CC0-1.0

//! Git's OBJECT NAME function, for every service that reports the id of a file's contents in
//! a repository.
//!
//! A git object's name is `SHA-1("<kind> <len>\0" + payload)` written as 40 hexadecimal
//! characters, where the only kind this states is `blob` — a file's bytes. It is a CONTENT
//! ADDRESS: the same contents always have the same name, contents that differ anywhere do
//! not, and it authenticates nothing and guards nothing. The digest is the `sha1` crate's,
//! and the hexadecimal is `hex`'s; what lives here is only the framing git puts around the
//! payload, which is the part a service would otherwise restate.
//!
//! The service crate that hosts git itself keeps its own object layer, covering all four
//! object kinds and the transport that serves them; a service that merely REPORTS the id of
//! a file it holds needs just this.

use sha1::{Digest, Sha1};

/// Git's object name for a file whose contents are `contents`: the `blob` object's name, as
/// `git hash-object` reports it.
pub fn blob_object_name(contents: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(format!("blob {}\0", contents.len()).as_bytes());
    hasher.update(contents);
    ::hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the name is git's own object name for the contents, so contents that differ
    /// anywhere have different names and equal contents have equal ones.
    ///
    /// The expected names are git's, as `git hash-object` reports them for these payloads —
    /// the independent oracle this function is checked against rather than against itself.
    #[test]
    fn a_blob_is_named_as_git_names_it() {
        for (case, contents, expected) in [
            (
                "empty contents",
                &b""[..],
                "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391",
            ),
            (
                "one line of text",
                &b"hello\n"[..],
                "ce013625030ba8dba906f756967f9e9ca394464a",
            ),
        ] {
            let actual = blob_object_name(contents);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected git's object name {expected}, got {actual}"
            );
        }
        assert_ne!(
            blob_object_name(b"hello\n"),
            blob_object_name(b"hellp\n"),
            "case \"one byte changed\": expected two different object names"
        );
    }
}
