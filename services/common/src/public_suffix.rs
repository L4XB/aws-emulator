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
//! [`psl`] crate.
//!
//! The list answers which TAIL of a name registrations are made under, and whether it CARRIES
//! that tail — the other half of the question — rather than answering it through its own rule
//! that a single label nothing is registered under is a suffix of its own. One crate carrying
//! the list answers both halves of it, which is why the answers come from one: a second list
//! asked the second half could disagree with the first about a name.
//!
//! # Why the list is read HERE
//!
//! This module is the one place that asks: each entry point below is `#[inline(never)]`, so a
//! service reaches the list through an ordinary call into one home rather than by carrying a
//! copy of the search into its own library.
//!
//! Nothing about the list itself lives here. The answers are the crate's own, handed back as
//! plain values rather than as its types, so a caller needs neither the dependency nor a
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
    let suffix = ::psl::suffix(folded.as_bytes())?;
    let len = suffix.as_bytes().len();
    if len == 0 {
        return None;
    }
    Some(PublicSuffix {
        // A suffix the list spells out is one of its entries, ICANN's section or the private
        // one; a suffix it answers through its rule for a label nothing is registered under
        // belongs to no section at all, and that is the difference.
        known: suffix.is_known(),
        len,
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
    let domain = ::psl::domain(folded.as_bytes())?;
    let start = folded.len().checked_sub(domain.as_bytes().len())?;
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

    /// RULE: the list carries the suffix it answers exactly when it SPELLS THAT SUFFIX OUT,
    /// in the section registries delegate under or in the one providers hand names out
    /// under, as against answering it through its rule that a label nothing is registered
    /// under is a suffix of its own — whatever the suffix is made of, one label or several.
    ///
    /// The rows span the kinds of entry the list spells out — a generic top-level domain of
    /// the original set and one of the recent ones, a country-code domain, an
    /// internationalized domain in the A-label form the list carries it in, a multi-label
    /// suffix, a suffix of the private section — and the labels no registry delegates. The
    /// delegated labels are the root zone IANA publishes (`https://www.iana.org/domains/root/db`);
    /// the labels reserved from delegation are RFC 2606's.
    ///
    /// Each suffix is asked about twice, alone and under a registered name, because a
    /// service asks the list both ways, and the registered domain of a name under it is
    /// asked for as well: that answer is the suffix with exactly one label in front of it,
    /// whether or not the list carries the suffix.
    #[test]
    fn the_list_carries_the_suffix_it_spells_out() {
        /// One row: what it stands for, the suffix, and whether the list carries it.
        type Row = (&'static str, &'static str, bool);

        let rows: &[Row] = &[
            ("a generic top-level domain of the original set", "net", true),
            ("a recent generic top-level domain", "app", true),
            ("a country-code top-level domain", "jp", true),
            (
                "an internationalized top-level domain, in its A-label form",
                "xn--fiqs8s",
                true,
            ),
            ("a multi-label suffix under a country-code domain", "co.jp", true),
            ("another multi-label suffix", "ac.uk", true),
            ("a suffix of the private section", "cloudfront.net", true),
            ("a label reserved for documentation", "example", false),
            ("a label reserved as never resolvable", "invalid", false),
            ("a label reserved for testing", "test", false),
            ("a label no registry delegates at all", "not-a-delegated-label", false),
        ];
        for (case, suffix, carried) in rows {
            let expected = Some((suffix.len(), *carried));

            let alone = suffix_of(suffix).map(|answer| (answer.len(), answer.is_known()));
            assert_eq!(
                alone, expected,
                "case {case:?}: expected {expected:?} for {suffix:?} asked alone, got {alone:?}"
            );

            let registered = format!("registered.{suffix}");
            let under = suffix_of(&registered).map(|answer| (answer.len(), answer.is_known()));
            assert_eq!(
                under, expected,
                "case {case:?}: expected {expected:?} for {registered:?}, got {under:?}"
            );

            let deeper = format!("host.{registered}");
            let domain = registered_domain_of(&deeper);
            assert_eq!(
                domain.as_deref(),
                Some(registered.as_str()),
                "case {case:?}: expected {registered:?} for {deeper:?}, got {domain:?}"
            );
        }
    }
}
