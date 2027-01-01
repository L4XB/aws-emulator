// SPDX-License-Identifier: CC0-1.0

//! The PUBLIC SUFFIX LIST, read once for the whole emulator.
//!
//! # The rule
//!
//! A public suffix is a name registrations are made directly under: `com`, `co.uk`, `com.au`.
//! It decides what several services of this tree have to decide about a domain name a caller
//! sent — whether the name IS such a suffix (so nothing is registered as it), where the
//! registrable boundary of the name sits, and which registered domain covers it. That
//! vocabulary is nobody's to invent: it is the Public Suffix List, carried by the maintained
//! [`public_suffix`] crate, which holds the list as a static TABLE it searches — so the list
//! costs this tree a few hundred kilobytes of data rather than the megabytes of generated
//! matching CODE a list compiled into functions costs every binary that links it.
//!
//! The list answers which TAIL of a name registrations are made under. Whether it CARRIES that
//! tail — rather than answering it through its rule that an unknown single label is a suffix
//! of its own — is the other half of the question, and for a single label that is exactly
//! whether the label is a top-level domain IANA delegates, which the maintained [`tld`] crate
//! carries as IANA publishes it. A tail of two labels or more is never that rule's, so the
//! list carries it by construction.
//!
//! # Why the list is read HERE
//!
//! This module is the one place that asks: each entry point below is `#[inline(never)]`, so a
//! service reaches the list through an ordinary call into one home rather than by carrying a
//! copy of the search into its own library.
//!
//! Nothing about the list itself lives here. The answers are the crates' own, handed back as
//! plain values rather than as their types, so a caller needs neither the dependency nor a
//! reading of its API.

/// What the list answers about ONE name: the public suffix OF that name.
///
/// The suffix is a TAIL of the name it was asked about, so it is reported as the length of
/// that tail rather than as text a caller would have to own — the last `len` bytes of the name
/// ARE the suffix, in the case the caller wrote it in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublicSuffix {
    /// How many BYTES of the end of the name the suffix takes.
    len: usize,
    /// Whether the list actually CARRIES this suffix, rather than answering it through its
    /// implicit "any unknown single label is a suffix" rule.
    known: bool,
}

impl PublicSuffix {
    /// How many bytes of the end of the name the suffix takes. A suffix as long as the whole
    /// name IS the whole name, which is how a caller asks whether a name is itself a suffix.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the suffix is one the list carries, rather than its implicit rule for an
    /// unknown single label — the difference between a suffix some registry delegates names
    /// under and a label nothing is registered beneath.
    #[must_use]
    pub fn is_known(&self) -> bool {
        self.known
    }

    /// Whether the suffix is empty, which the list never answers — stated because a type with
    /// a `len` is read as one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// The public suffix OF `name`, or `None` when the list answers none at all.
///
/// Names are case-insensitive (RFC 4343), so the list is asked about the name in one case and
/// the answer is reported as a LENGTH measured off the end of the name as the caller wrote it.
#[must_use]
// Never inlined: the whole point of this module is that the list's search is compiled into
// one place rather than into every crate that asks (see the module header).
#[inline(never)]
pub fn suffix_of(name: &str) -> Option<PublicSuffix> {
    // ASCII lower-casing keeps every byte's position, so a length measured on the folded name
    // is the same length on the name the caller wrote.
    let folded = name.to_ascii_lowercase();
    let suffix = ::public_suffix::DEFAULT_PROVIDER.public_suffix(&folded);
    if suffix.is_empty() {
        return None;
    }
    Some(PublicSuffix {
        len: suffix.len(),
        // A tail of several labels is one the list spells out; a single label is one the
        // list carries exactly when it is a delegated top-level domain, as against the
        // list's rule that any other single label is a suffix nothing is registered under.
        known: suffix.contains('.') || ::tld::exist(suffix),
    })
}

/// The REGISTERED DOMAIN covering `name` — its public suffix with the one label registered in
/// front of it — or `None` for a name that has none (one that is itself a suffix, or one under
/// a suffix the list answers nothing for).
///
/// Reported in the case the caller wrote the name in, for the reason [`suffix_of`] reports a
/// length.
#[must_use]
// Never inlined, for the reason [`suffix_of`] is not.
#[inline(never)]
pub fn registered_domain_of(name: &str) -> Option<String> {
    let folded = name.to_ascii_lowercase();
    let domain = ::public_suffix::EffectiveTLDProvider::effective_tld_plus_one(
        &::public_suffix::DEFAULT_PROVIDER,
        &folded,
    )
    .ok()?;
    let start = folded.len().checked_sub(domain.len())?;
    name.get(start..).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the list answers, for a name, the tail of it that registrations are made under,
    /// and says whether it CARRIES that tail. The rows span a multi-label suffix, a
    /// single-label one, a name under each, a name that IS a suffix, the labels RFC 2606
    /// reserves, which no registry delegates, a suffix of the list's private section, an
    /// internationalized top-level label, and a name written in upper case — which names the
    /// same suffix, since names are case-insensitive (RFC 4343).
    #[test]
    fn the_list_answers_the_suffix_of_a_name() {
        /// One row: what it stands for, the name asked about, and the suffix length and
        /// whether the list carries it, or `None` for a name it answers nothing for.
        type Row = (&'static str, &'static str, Option<(usize, bool)>);

        let rows: &[Row] = &[
            (
                "a name under a single-label suffix",
                "example.com",
                Some((3, true)),
            ),
            (
                "a name under a multi-label suffix",
                "example.co.uk",
                Some((5, true)),
            ),
            ("a suffix itself", "co.uk", Some((5, true))),
            ("a top-level domain asked alone", "com", Some((3, true))),
            ("another one, under which names are registered", "uk", Some((2, true))),
            ("a deeper name", "a.b.example.com", Some((3, true))),
            ("a reserved label", "localhost", Some((9, false))),
            ("an unassigned label", "example.zzz", Some((3, false))),
            // The list's PRIVATE section carries suffixes nobody's registry delegates but
            // under which a provider hands out names all the same.
            (
                "a name under a private-section suffix",
                "mysite.github.io",
                Some((9, true)),
            ),
            ("a private-section suffix itself", "github.io", Some((9, true))),
            // An internationalized top-level domain, in the A-label form the list and IANA
            // both carry it in.
            (
                "a name under an internationalized label",
                "example.xn--p1ai",
                Some((8, true)),
            ),
            // Names are case-insensitive, so the same name in upper case names the same
            // suffix — reported as a length off the end of the name as it was written.
            ("a name in upper case", "EXAMPLE.CO.UK", Some((5, true))),
            ("a single label", "a", Some((1, false))),
        ];
        for (case, name, expected) in rows {
            let answered = suffix_of(name).map(|suffix| (suffix.len(), suffix.is_known()));
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the registered domain of a name is its suffix with one label in front; a name
    /// that is itself a suffix has none.
    #[test]
    fn the_registered_domain_is_the_suffix_with_one_label() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a deeper name", "a.b.example.com", Some("example.com")),
            ("a registered name", "example.co.uk", Some("example.co.uk")),
            ("a suffix itself", "co.uk", None),
            (
                "a name under a private-section suffix",
                "pages.mysite.github.io",
                Some("mysite.github.io"),
            ),
            (
                "a name under an unassigned label",
                "a.example.zzz",
                Some("example.zzz"),
            ),
            ("a single label", "localhost", None),
            // Reported in the case the name was written in, since the answer is a tail of
            // that name.
            (
                "a name in upper case",
                "A.B.EXAMPLE.CO.UK",
                Some("EXAMPLE.CO.UK"),
            ),
        ];
        for (case, name, expected) in rows {
            let answered = registered_domain_of(name);
            assert_eq!(
                answered.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} for {name:?}, got {answered:?}"
            );
        }
    }
}
