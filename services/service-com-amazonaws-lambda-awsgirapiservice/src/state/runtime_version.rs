// SPDX-License-Identifier: CC0-1.0

//! The managed runtime VERSION a function runs on: the ARN it is addressed by, the digest
//! that ARN carries, the BUILD an execution environment reports initialising on, and the
//! runtime an ARN names back.
//!
//! Default identities are derived from the runtime family. A manual selection on
//! an individual function version supplies its own ARN for reads and initialization
//! records. The interpreter is local and does not fetch a binary for that ARN.
//!
//! Because the default version is derived, it can also be RESOLVED the other way
//! ([`runtime_named_by_version_arn`]): the runtime an offered `RuntimeVersionArn` is a build
//! of is what decides whether a function may be pinned to it at all, which is the one
//! compatibility judgement `PutRuntimeManagementConfig` makes.
//!
//! Resolution also decides whether an offered reference names a runtime version THIS SERVICE
//! SERVES at all ([`runtime_version_is_served`]): the versions it serves are the builds of the
//! managed runtimes, published account-less in one Region, and a reference of the
//! account-scoped form names a version of a CUSTOMER-MANAGED runtime
//! (`FunctionRuntimeConfig$RuntimeArn`'s `…:<account>:runtime/<name>` resource), which this
//! service holds no registry of and therefore resolves to nothing.

use sha2::Digest as _;

/// The partition every ARN this emulator mints carries, which is the partition a runtime
/// version it publishes belongs to — and so the only partition any resource of this account
/// belongs to.
///
/// `pub(crate)` because it is the ONE statement of that fact: the durable-execution handle is
/// read against it too (`super::durable_execution_arn`), and a second spelling of the
/// partition this endpoint serves is how one reading comes to admit a partition the other
/// refuses.
pub(crate) const SERVED_PARTITION: &str = "aws";

/// The ARN of the managed runtime version a function is pinned to:
/// `arn:aws:lambda:<region>::runtime:<digest>`, the first form the model's
/// `RuntimeVersionArn` pattern admits.
///
/// The resource position of that form holds the SHA-256 DIGEST of the runtime build the
/// version is, which AWS reports in full: 64 lowercase hexadecimal digits, the width a
/// client that pins or compares a runtime version (runtime-management configuration, drift
/// detection) reads it at. So it is the whole digest rather than a prefix of one, and it is
/// DERIVED from the runtime identifier.
#[must_use]
pub fn runtime_version_arn(region: &str, runtime: &str) -> String {
    format!(
        "arn:{SERVED_PARTITION}:{}:{region}::{RUNTIME_VERSION_RESOURCE_TYPE}{DIGEST_SEPARATOR}{}",
        super::ARN_NAMESPACE,
        runtime_version_digest(runtime)
    )
}

/// The 64 lowercase hexadecimal digits of the runtime build `runtime` names: the SHA-256
/// of the identifier, rendered whole.
///
/// The digest comes from the maintained `sha2` crate and its hexadecimal from `hex`, so
/// neither is written out here; it is the one place the width of a runtime-version digest
/// is decided.
#[must_use]
pub fn runtime_version_digest(runtime: &str) -> String {
    ::hex::encode(sha2::Sha256::digest(runtime.as_bytes()))
}

/// The ARN resource TYPE both forms the model's `RuntimeVersionArn` pattern admits carry:
/// `…::runtime:<digest>` for a managed runtime's published version, and
/// `…:<account>:runtime/<name>/version/<version>` for a version of a customer-managed
/// runtime.
const RUNTIME_VERSION_RESOURCE_TYPE: &str = "runtime";

/// What separates that resource type from the DIGEST in the form Lambda publishes a managed
/// runtime's version under.
const DIGEST_SEPARATOR: &str = ":";

/// What separates it from the runtime NAME in the account-scoped form, which names the
/// runtime it is a version OF in the path itself.
const PATH_SEPARATOR: &str = "/";

/// What separates that path's runtime name from the version under it.
const RUNTIME_PATH_VERSION_INFIX: &str = "/version/";

/// The runtime identifier the runtime version `arn` is a build OF, or `None` for an ARN this
/// account holds no runtime version under.
///
/// Both forms the model's `RuntimeVersionArn` pattern admits are read: the path form names
/// the runtime in the path, and the digest form is resolved by the digest every managed
/// runtime's version ARN carries ([`runtime_version_digest`]), over the runtimes the model's
/// own `Runtime` enum declares. A runtime version this emulator mints for no runtime at all
/// names none, which is all that can be said about it.
///
/// The value is UNTRUSTED request text, so its fields come from the crate's ONE shared ARN
/// parse (`service_common::arn`) and the resource is only ever split and compared: nothing
/// here indexes, slices or does arithmetic on it.
#[must_use]
pub fn runtime_named_by_version_arn(arn: &str) -> Option<String> {
    let resource = runtime_version_resource(arn)?;
    if let Some(path) = resource.strip_prefix(PATH_SEPARATOR) {
        let (name, _version) = path.split_once(RUNTIME_PATH_VERSION_INFIX)?;
        return (!name.is_empty()).then(|| name.to_string());
    }
    let digest = resource.strip_prefix(DIGEST_SEPARATOR)?;
    crate::ops::RUNTIME_VALUES
        .iter()
        .find(|runtime| runtime_version_digest(runtime) == digest)
        .map(|runtime| (*runtime).to_string())
}

/// What `arn` writes AFTER the runtime-version resource type — the separator and everything
/// under it — or `None` when `arn` is no runtime-version ARN of this service at all.
fn runtime_version_resource(arn: &str) -> Option<&str> {
    ::service_common::arn::parse_of(arn, super::ARN_NAMESPACE)?
        .resource
        .strip_prefix(RUNTIME_VERSION_RESOURCE_TYPE)
}

/// How many hexadecimal digits the digest a published runtime version's ARN carries is
/// written in: the whole SHA-256 of the build ([`runtime_version_digest`]), which is the
/// width this service mints one at and the width AWS publishes one at.
const DIGEST_HEX_DIGITS: usize = 64;

/// Whether `arn` names a runtime version this service SERVES in `region` — the one question
/// that decides whether a caller may pin a function to it.
///
/// A runtime version is a build Lambda itself publishes, addressed by the ARN Lambda mints
/// for it: the partition's `lambda` namespace, the Region the build is published in, NO
/// account — the version belongs to the service rather than to a caller's account — and the
/// build's digest as its resource ([`runtime_version_arn`]). So a reference is served when it
/// is that ARN in the Region the version addressed by the call lives in, and nothing else is:
///
/// * the account-scoped `runtime/<name>/version/<version>` form the member's pattern also
///   admits names a version of a CUSTOMER-MANAGED runtime (`FunctionRuntimeConfig$RuntimeArn`
///   is the ARN of one), which is a resource of an account; this service holds no registry of
///   those, so no such reference resolves to a version it could run;
/// * a reference naming another Region names a version published there, which is not one this
///   Region serves;
/// * a resource that is no runtime-version digest names no build.
///
/// The width of the digest is the one this service mints ([`DIGEST_HEX_DIGITS`] lowercase
/// hexadecimal digits); WHICH builds exist is not something an emulator can enumerate, so a
/// well-formed published reference of this Region is served.
#[must_use]
pub fn runtime_version_is_served(arn: &str, region: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse_of(arn, super::ARN_NAMESPACE) else {
        return false;
    };
    if parsed.partition != SERVED_PARTITION || parsed.region != region || !parsed.account.is_empty()
    {
        return false;
    }
    parsed
        .resource
        .strip_prefix(RUNTIME_VERSION_RESOURCE_TYPE)
        .and_then(|resource| resource.strip_prefix(DIGEST_SEPARATOR))
        .is_some_and(is_version_digest)
}

/// Whether `digest` is the digest of a runtime build: the SHA-256 this service writes a
/// version's ARN with, in lowercase hexadecimal.
fn is_version_digest(digest: &str) -> bool {
    digest.len() == DIGEST_HEX_DIGITS
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

/// The refusal a `RuntimeVersionArn` that names no runtime version this service serves gets
/// ([`runtime_version_is_served`]).
///
/// Fixed text whose one variable part is the rejected reference, echoed exactly as the request
/// spelled it, followed by what the caller has to do about it.
#[must_use]
pub fn invalid_runtime_version_arn_message(runtime_version_arn: &str) -> String {
    format!(
        "Invalid runtime version ARN ({runtime_version_arn}). Check the runtime version ARN \
         and retry the request."
    )
}

/// What a runtime version's build NUMBER is written after, as AWS publishes one: a version of
/// the `python3.12` runtime is `python:3.12.v<build>`.
const BUILD_PREFIX: &str = "v";

/// How many builds a version number is one of. The published numbers are a short count of
/// builds of one runtime line, so a build derived into this range is one of the shape a client
/// parses; which one it is follows from the version's own digest below.
const BUILD_NUMBERS: u32 = 99;

/// How many hexadecimal digits of the digest the build number is derived from.
const BUILD_DIGITS: usize = 4;

/// The runtime BUILD the version of `runtime` is, in the form AWS names a runtime version by —
/// `<family>:<line>.v<build>`, so `python3.12` is a `python:3.12.v<build>` build and
/// `nodejs22.x` a `nodejs:22.v<build>` one.
///
/// It is the reading an execution environment's own initialization record states
/// ([`super::execution`]'s `INIT_START Runtime Version:`), beside the ARN of the same version:
/// the identifier names the runtime, while the build names which build of it the environment
/// stands on, which is what a client auditing a runtime-version rollout reads. The build is
/// derived from the same digest the version's ARN carries, so the two statements name ONE
/// version of ONE runtime.
///
/// `None` for an identifier that states no version line at all (`provided`, `nodejs`): there
/// is no `<family>:<line>` to name a build of, so the identifier itself is all there is to
/// report.
#[must_use]
pub fn runtime_build(runtime: &str) -> Option<String> {
    let (family, line) = family_and_line(runtime)?;
    Some(format!(
        "{family}:{line}.{BUILD_PREFIX}{}",
        build_number(runtime)
    ))
}

/// The FAMILY `runtime` names and the version LINE of it the identifier states: the leading
/// letters are the family (`python`, `nodejs`, `provided`), and what follows is the line, with
/// the separator the identifier writes before it and the wildcard a line of a single-component
/// version carries (`nodejs22.x` is the 22 line) left off.
fn family_and_line(runtime: &str) -> Option<(&str, &str)> {
    let at = runtime.find(|character: char| !character.is_ascii_alphabetic())?;
    let (family, stated) = runtime.split_at(at);
    let line = stated
        .trim_start_matches('.')
        .trim_end_matches(LINE_WILDCARD_SUFFIX);
    (!family.is_empty() && !line.is_empty()).then_some((family, line))
}

/// What an identifier whose version line is a single component writes after it (`nodejs22.x`,
/// `go1.x`), and which the line itself does not carry.
const LINE_WILDCARD_SUFFIX: &str = ".x";

/// WHICH build of its line a runtime version is, derived from the digest its ARN carries so
/// the build and the ARN are two statements of one version: stable for one runtime, different
/// between two, and taken from neither the clock nor a request.
fn build_number(runtime: &str) -> u32 {
    let digest = runtime_version_digest(runtime);
    let leading = digest
        .get(..BUILD_DIGITS)
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .unwrap_or_default();
    leading % BUILD_NUMBERS + 1
}

/// The refusal a `RuntimeVersionArn` that is a build of ANOTHER runtime than the function's
/// own gets: the version could not run the function, so the pin names no configuration the
/// function can be in.
///
/// The sentence names both halves of the comparison — the ARN the request offered and the
/// runtime the function is configured with — so a caller reads which pin was refused and
/// against what.
#[must_use]
pub fn incompatible_runtime_version_message(runtime_version_arn: &str, runtime: &str) -> String {
    format!(
        "Runtime version ARN ({runtime_version_arn}) is not compatible with your function's \
         runtime ({runtime})."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region the rows below are read in.
    const REGION: &str = "us-east-1";

    /// A reference this service SERVES is the ARN it publishes a version of a managed runtime
    /// under, in the Region the call addresses; every other shape the member's pattern admits
    /// names a version it does not serve.
    ///
    /// The rows differ along what the rule generalises over: the form (published and
    /// account-scoped), the Region, the partition, the account field, the resource type and
    /// the width and alphabet of the digest. The published rows are the ARN this module mints
    /// for each runtime the model declares, so no row is keyed to one runtime.
    #[test]
    fn only_a_version_this_region_publishes_is_served() {
        for runtime in crate::ops::RUNTIME_VALUES {
            let arn = runtime_version_arn(REGION, runtime);
            assert!(
                runtime_version_is_served(&arn, REGION),
                "case {runtime:?}: expected the published ARN {arn:?} to be served"
            );
            // The same version, as another Region publishes it: not a version of this one.
            let elsewhere = runtime_version_arn("eu-west-2", runtime);
            assert!(
                !runtime_version_is_served(&elsewhere, REGION),
                "case {runtime:?}: expected {elsewhere:?} not to be served in {REGION}"
            );
            // The account-scoped form names a version of a customer-managed runtime, which
            // this service holds no registry of.
            let path =
                format!("arn:aws:lambda:{REGION}:000000000000:runtime/{runtime}/version/1");
            assert!(
                !runtime_version_is_served(&path, REGION),
                "case {runtime:?}: expected the account-scoped {path:?} not to be served"
            );
        }

        let digest = runtime_version_digest("python3.12");
        // (the case, the reference, whether this Region serves it)
        let cases: Vec<(&str, String, bool)> = vec![
            (
                "the published form",
                format!("arn:aws:lambda:{REGION}::runtime:{digest}"),
                true,
            ),
            (
                "a digest no runtime of this emulator is",
                format!("arn:aws:lambda:{REGION}::runtime:{}", "0".repeat(DIGEST_HEX_DIGITS)),
                true,
            ),
            (
                "another partition's version",
                format!("arn:aws-us-gov:lambda:{REGION}::runtime:{digest}"),
                false,
            ),
            (
                "an account-scoped reference",
                format!("arn:aws:lambda:{REGION}:000000000000:runtime:{digest}"),
                false,
            ),
            (
                "a digest one digit short",
                format!("arn:aws:lambda:{REGION}::runtime:{}", &digest[..digest.len() - 1]),
                false,
            ),
            (
                "a digest one digit long",
                format!("arn:aws:lambda:{REGION}::runtime:{digest}0"),
                false,
            ),
            (
                "a digest in upper case",
                format!("arn:aws:lambda:{REGION}::runtime:{}", digest.to_uppercase()),
                false,
            ),
            (
                "a resource that is no digest",
                format!("arn:aws:lambda:{REGION}::runtime:latest"),
                false,
            ),
            (
                "another resource type of this service",
                format!("arn:aws:lambda:{REGION}::function:probe"),
                false,
            ),
            (
                "another vendor's resource",
                format!("arn:aws:greengrass:{REGION}::runtime:{digest}"),
                false,
            ),
            ("no ARN at all", digest.clone(), false),
            ("nothing at all", String::new(), false),
        ];
        for (case, reference, expected) in cases {
            let actual = runtime_version_is_served(&reference, REGION);
            assert_eq!(
                actual, expected,
                "case {case:?} ({reference:?}): expected served {expected}, got {actual}"
            );
        }
    }

    /// The digest a published version's ARN carries is written at the width this module
    /// admits, so what is minted is what is served.
    #[test]
    fn a_minted_digest_is_as_wide_as_an_admitted_one() {
        for runtime in crate::ops::RUNTIME_VALUES {
            let digest = runtime_version_digest(runtime);
            assert!(
                is_version_digest(&digest),
                "case {runtime:?}: expected the minted digest {digest:?} to be an admitted one"
            );
        }
    }

    /// A runtime version ARN this emulator mints for a runtime resolves BACK to that runtime,
    /// in both forms the model's `RuntimeVersionArn` pattern admits, and an ARN that is no
    /// runtime's version resolves to none.
    ///
    /// Source of the identifiers: the model's own `Runtime` enum
    /// (`smithy_query(query="shape", shape="Runtime")`, whose values are
    /// `crate::ops::RUNTIME_VALUES`).
    #[test]
    fn a_runtime_version_arn_names_the_runtime_it_is_a_build_of() {
        for runtime in crate::ops::RUNTIME_VALUES {
            let arn = runtime_version_arn("us-east-1", runtime);
            let actual = runtime_named_by_version_arn(&arn);
            assert_eq!(
                actual.as_deref(),
                Some(*runtime),
                "case {runtime:?}: expected the digest form {arn:?} to name {runtime:?}, got \
                 {actual:?}"
            );
            let path = format!(
                "arn:aws:lambda:us-east-1:000000000000:runtime/{runtime}/version/a1b2c3d4e5"
            );
            let actual = runtime_named_by_version_arn(&path);
            assert_eq!(
                actual.as_deref(),
                Some(*runtime),
                "case {runtime:?}: expected the path form {path:?} to name {runtime:?}, got \
                 {actual:?}"
            );
        }
        // An ARN of neither form, and one whose digest is no runtime's, name no runtime at
        // all: nothing can be said about which runtime they are a build of.
        let unknown: &[&str] = &[
            "arn:aws:lambda:us-east-1::runtime:8eeff65f6809a3ce81507fe733fe09b835899b99481ba22fd\
             75b5a7338290ec1",
            "arn:aws:lambda:us-east-1:000000000000:function:not-a-runtime-version",
            "",
        ];
        for arn in unknown {
            let actual = runtime_named_by_version_arn(arn);
            assert_eq!(
                actual, None,
                "case {arn:?}: expected no runtime, got {actual:?}"
            );
        }
    }

    /// The BUILD a runtime version is reported as names the family and the version line the
    /// runtime identifier states, and a build of that line.
    #[test]
    fn a_runtime_build_names_the_family_and_the_line_the_identifier_states() {
        // (the identifier, the `<family>:<line>` the build opens with)
        let cases: &[(&str, Option<&str>)] = &[
            ("python3.12", Some("python:3.12.")),
            ("python3.9", Some("python:3.9.")),
            ("python2.7", Some("python:2.7.")),
            ("nodejs22.x", Some("nodejs:22.")),
            ("nodejs18.x", Some("nodejs:18.")),
            ("nodejs4.3-edge", Some("nodejs:4.3-edge.")),
            ("java21", Some("java:21.")),
            ("java11.al2023", Some("java:11.al2023.")),
            ("ruby3.4", Some("ruby:3.4.")),
            ("dotnet8", Some("dotnet:8.")),
            ("dotnetcore3.1", Some("dotnetcore:3.1.")),
            ("go1.x", Some("go:1.")),
            ("provided.al2023", Some("provided:al2023.")),
            // An identifier that states no version line states no build of one.
            ("provided", None),
            ("nodejs", None),
            ("", None),
        ];
        for (runtime, expected) in cases {
            let actual = runtime_build(runtime);
            match expected {
                Some(opening) => {
                    let built = actual.clone().unwrap_or_default();
                    assert!(
                        built.starts_with(opening),
                        "case {runtime:?}: expected a build opening {opening:?}, got {actual:?}"
                    );
                    let build = built.trim_start_matches(opening);
                    assert!(
                        build.starts_with(BUILD_PREFIX)
                            && build[BUILD_PREFIX.len()..]
                                .parse::<u32>()
                                .is_ok_and(|number| (1..=BUILD_NUMBERS).contains(&number)),
                        "case {runtime:?}: expected a build number after {opening:?}, got \
                         {actual:?}"
                    );
                }
                None => assert_eq!(
                    actual, None,
                    "case {runtime:?}: expected no build, got {actual:?}"
                ),
            }
        }
    }

    /// Every runtime the model declares has ONE build, stable across readings, and the build
    /// of one runtime is the build of no other — the same invariant its version ARN holds.
    #[test]
    fn every_runtime_has_one_stable_build_of_its_own() {
        let mut seen = std::collections::BTreeMap::new();
        for runtime in crate::ops::RUNTIME_VALUES {
            let Some(built) = runtime_build(runtime) else {
                continue;
            };
            let again = runtime_build(runtime);
            assert_eq!(
                again.as_deref(),
                Some(built.as_str()),
                "case {runtime:?}: expected two readings to report one build, got {again:?}"
            );
            if let Some(other) = seen.insert(built.clone(), *runtime) {
                panic!("case {runtime:?}: {other:?} already reports the build {built:?}");
            }
        }
    }
}
