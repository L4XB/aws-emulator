// SPDX-License-Identifier: CC0-1.0

//! The CLUSTER EXTENSION CATALOGUE slice: which extensions SageMaker HyperPod offers for
//! installation on a cluster, and the versions each one is offered under.
//!
//! `ListClusterExtensionVersions` reports "the versions of an extension that you can install
//! on a SageMaker HyperPod cluster, from the highest version to the lowest", and its own doc
//! states what a name the service offers nothing under is answered with: "If SageMaker
//! HyperPod doesn't offer an extension with the name that you specify, the response contains
//! an empty list." So what this slice holds is a fact about the SERVICE rather than a
//! resource a caller creates: it is stated once here, keyed by extension name, and reads the
//! same way for every account, in every Region and on every call.
//!
//! An INSTALLED extension is a different thing entirely — one record per cluster, carrying
//! its own configuration and status — so installing an extension adds nothing to this
//! catalogue and removing one takes nothing out of it. What ties the two together is the
//! version: "Use a version from this list as the ExtensionVersion in CreateClusterExtension
//! or UpdateClusterExtension", which is why [`offered_versions`] is the one place an offered
//! version is stated at all.

/// The extension SageMaker HyperPod offers for its own observability stack.
///
/// The name the model gives wherever it names an extension at all
/// (`smithy_query(query="doc", shape="ListClusterExtensionVersionsRequest",
/// member="ExtensionName")`: "for example `sagemaker-observability`", the same name
/// `CreateClusterExtension`'s own member doc gives). It satisfies both the `ExtensionName`
/// pattern (`^[a-z]([a-z0-9]|-[a-z0-9])*$`) and the family prefix an installed extension's
/// `ExtensionArn` is built under (`extension/(sagemaker|eks|pcs)-[a-z0-9-]+/…`).
pub const OBSERVABILITY_EXTENSION: &str = "sagemaker-observability";

/// The versions the observability extension is offered under.
///
/// Each is in the MAJOR.MINOR.PATCH form `ExtensionVersion` models
/// (`^[0-9]+\.[0-9]+\.[0-9]+$`). Only the first is named by the model — `ExtensionVersion`'s
/// own member doc ("in MAJOR.MINOR.PATCH format, for example `1.0.0`") — and the two above it
/// are this emulator's own offered releases, so the catalogue holds MORE than one installable
/// version: a listing with one entry could not show which end of the range it reports first,
/// and a caller could not move an installed extension up a version through
/// `UpdateClusterExtension`. The order the entries are WRITTEN in carries no meaning:
/// [`offered_versions`] ranks them.
const OBSERVABILITY_VERSIONS: [&str; 3] = ["1.0.0", "1.1.0", "1.2.0"];

/// The catalogue: every extension this service offers, with the versions it is offered
/// under. A name this table does not carry is offered nothing, which is the empty list the
/// listing answers such a request with.
const CATALOGUE: [(&str, &[&str]); 1] = [(OBSERVABILITY_EXTENSION, &OBSERVABILITY_VERSIONS)];

/// How a version RANKS against another: its MAJOR, MINOR and PATCH components compared as
/// NUMBERS rather than as text, so `1.10.0` outranks `1.9.0` — which comparing the strings
/// gets backwards.
///
/// `ExtensionVersion` is modelled `^[0-9]+\.[0-9]+\.[0-9]+$`, so an offered version always
/// has three numeric components; anything else ranks lowest instead of panicking, because a
/// catalogue entry is never a reason to fail a read.
fn version_rank(version: &str) -> (u64, u64, u64) {
    let mut components = version
        .split('.')
        .map(|component| component.parse::<u64>().unwrap_or_default());
    (
        components.next().unwrap_or_default(),
        components.next().unwrap_or_default(),
        components.next().unwrap_or_default(),
    )
}

/// The versions this service offers `extension_name` under, HIGHEST FIRST — the order the
/// listing reports them in.
///
/// Empty where the service offers no extension of that name, which is a fact about the
/// catalogue rather than a failure: the listing answers it with an empty list.
#[must_use]
pub fn offered_versions(extension_name: &str) -> Vec<&'static str> {
    let mut offered: Vec<&'static str> = CATALOGUE
        .iter()
        .find(|(name, _)| *name == extension_name)
        .map(|(_, versions)| versions.to_vec())
        .unwrap_or_default();
    offered.sort_by_key(|version| ::std::cmp::Reverse(version_rank(version)));
    offered
}

/// How many versions one page carries when the request names no `MaxResults`: that member's
/// own doc ("If you don't specify a value, SageMaker HyperPod returns up to 100 versions.").
pub const DEFAULT_PAGE_SIZE: i32 = 100;

/// One page of `versions`, and the token that resumes after it — the service's one page walk
/// ([`super::name_page`]) over this listing's own documented default.
#[must_use]
pub fn version_page(
    versions: &[&str],
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Option<(Vec<String>, Option<String>)> {
    super::name_page(versions, max_results, next_token, DEFAULT_PAGE_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a version ranks by its MAJOR.MINOR.PATCH components as numbers, so the
    /// catalogue's highest-first order is the numeric one and not the textual one.
    #[test]
    fn versions_rank_numerically_component_by_component() {
        // (case, the higher version, the lower one) — rows differ along WHICH component
        // decides, and along whether comparing the two as text would agree.
        let cases = [
            ("patch decides", "1.0.2", "1.0.1"),
            ("minor decides", "1.2.0", "1.1.9"),
            ("major decides", "2.0.0", "1.9.9"),
            ("a double-digit minor beats a single-digit one", "1.10.0", "1.9.0"),
            ("a double-digit patch beats a single-digit one", "1.0.10", "1.0.9"),
            ("a double-digit major beats a single-digit one", "10.0.0", "9.9.9"),
        ];
        for (case, higher, lower) in cases {
            assert!(
                version_rank(higher) > version_rank(lower),
                "case {case:?}: expected {higher:?} to outrank {lower:?}, got {:?} against {:?}",
                version_rank(higher),
                version_rank(lower)
            );
        }
    }

    /// RULE: the catalogue offers versions for the extensions it carries, highest first, and
    /// nothing at all for a name it does not carry.
    #[test]
    fn offered_versions_are_ranked_highest_first() {
        let offered = offered_versions(OBSERVABILITY_EXTENSION);
        assert!(
            !offered.is_empty(),
            "case {OBSERVABILITY_EXTENSION:?}: expected offered versions, got {offered:?}"
        );
        for pair in offered.windows(2) {
            assert!(
                version_rank(pair[0]) > version_rank(pair[1]),
                "case {OBSERVABILITY_EXTENSION:?}: expected strictly descending versions, \
                 got {offered:?}"
            );
        }
        // Rows differ along the shape of a name the catalogue does not carry: an unknown
        // family, an unknown extension within an offered family, and a near-miss of an
        // offered name.
        for name in [
            "eks-pod-identity-agent",
            "sagemaker-nothing-like-this",
            "sagemaker-observabilit",
        ] {
            let offered = offered_versions(name);
            assert!(
                offered.is_empty(),
                "case {name:?}: expected no offered versions, got {offered:?}"
            );
        }
    }
}
