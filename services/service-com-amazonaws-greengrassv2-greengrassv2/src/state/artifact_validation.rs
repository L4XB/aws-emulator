// SPDX-License-Identifier: CC0-1.0

//! Whether the artifacts a recipe declares can be READ when the version is published, and
//! the digest the service computes over the bytes each one holds.
//!
//! A component's artifacts are declared by its recipe, each naming its location
//! (`Manifests[].Artifacts[].Uri`, the IoT Greengrass component recipe reference — see
//! [`super::component_artifacts`] for the reading of that member). IoT Greengrass validates
//! the recipe as part of `CreateComponentVersion`, and part of that validation is FETCHING
//! each artifact the recipe names from the account's object store, which decides two things
//! this module answers:
//!
//! * an artifact whose object the store will not serve — it holds nothing at that address,
//!   or it answers that the read is not permitted — is an artifact that cannot be accessed,
//!   so the version is not published at all ([`ArtifactError::Unreadable`]);
//! * the artifact's `Digest` is computed from the bytes that were fetched, with
//!   [`ARTIFACT_DIGEST_ALGORITHM`] as its `Algorithm`, and REPLACES whatever digest the
//!   submitted recipe claimed: the digest is the integrity control a core device verifies a
//!   download against, so it is a fact about the object rather than a value a caller states
//!   ([`recipe_with_digests`]). Each published version keeps the digest of the bytes seen
//!   when it was created, because the document carrying it is stored once and never
//!   recomputed.
//!
//! The object itself is read the way every emulated service reads one
//! ([`::service_common::s3_object_read::read_object`] over the in-process transport, whose
//! answer is classified there and not here), and the location is read by this tree's one
//! reading of an `s3://` URI ([`::service_common::s3_uri::object_address`]). An artifact
//! named by any OTHER scheme names no object of this account's store — a container image,
//! say — so nothing is asked about it and nothing is computed for it.
//!
//! Nothing here reads or writes this service's own store, and it awaits: call it with no
//! state guard held.

use ::smithy_server_runtime::OperationContext;
use ::std::collections::BTreeMap;

use super::*;

/// The most bytes of ONE artifact object this service buffers in order to hash it.
///
/// CHOSEN: neither the API nor the recipe reference states a size for a component artifact.
/// It bounds the memory one create can be made to hold — the object is hashed and dropped
/// before the next one is read, so this is the peak rather than the sum — and an object
/// larger than it is one this emulator cannot compute a digest over, which is reported as an
/// artifact it could not read rather than as a digest it guessed.
pub const MAX_ARTIFACT_BYTES: usize = 8 * 1024 * 1024;

/// The most artifact objects one create reads.
///
/// CHOSEN, well above the artifact count of any real component: one create's work is the
/// PRODUCT of how many artifacts a recipe declares and how large each one is
/// ([`MAX_ARTIFACT_BYTES`]), so only a bound on both bounds it. A recipe declaring more is
/// refused as the breach of this emulator's own bound that it is, the way every other recipe
/// bound is ([`super::MAX_RECIPE_BYTES`]).
pub const MAX_VALIDATED_ARTIFACTS: usize = 64;

/// Why a recipe's artifacts stop a version from being published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactError {
    /// The object store would not serve these artifact locations, in the order the recipe
    /// declares them.
    Unreadable(Vec<String>),
    /// The recipe declares more artifact objects than this emulator reads
    /// ([`MAX_VALIDATED_ARTIFACTS`]).
    OutOfBounds(String),
    /// The validated recipe could not be written back as a document: work this process could
    /// not do, rather than anything the request asked for.
    Unrenderable,
}

/// The fixed text IoT Greengrass words a recipe-validation failure in, around the mapping of
/// the artifact locations that failed to what failed about each one.
///
/// A recipe whose artifact cannot be fetched is refused with
/// `Invalid Input: Encountered validation error(s) when validating the provided recipe:
/// {<uri> = Specified artifact resource cannot be accessed}` — the URI taken from the recipe
/// in the request, and one entry per artifact that could not be read.
const VALIDATION_ERRORS_PREFIX: &str =
    "Invalid Input: Encountered validation error(s) when validating the provided recipe: {";
/// See [`VALIDATION_ERRORS_PREFIX`].
const VALIDATION_ERRORS_SUFFIX: &str = "}";
/// What IoT Greengrass states about an artifact whose object it could not fetch. See
/// [`VALIDATION_ERRORS_PREFIX`].
const ARTIFACT_INACCESSIBLE: &str = "Specified artifact resource cannot be accessed";
/// What separates two entries of that mapping, and what separates an entry's location from
/// what failed about it. See [`VALIDATION_ERRORS_PREFIX`].
const VALIDATION_ERROR_SEPARATOR: &str = ", ";
/// See [`VALIDATION_ERRORS_PREFIX`].
const VALIDATION_ERROR_ASSIGNMENT: &str = " = ";

/// The sentence IoT Greengrass refuses a recipe with whose artifacts at `uris` could not be
/// fetched: one entry per location, in the order the recipe declares them.
#[must_use]
pub fn unreadable_artifacts_message(uris: &[String]) -> String {
    let entries: Vec<String> = uris
        .iter()
        .map(|uri| format!("{uri}{VALIDATION_ERROR_ASSIGNMENT}{ARTIFACT_INACCESSIBLE}"))
        .collect();
    format!(
        "{VALIDATION_ERRORS_PREFIX}{}{VALIDATION_ERRORS_SUFFIX}",
        entries.join(VALIDATION_ERROR_SEPARATOR)
    )
}

/// The base64-encoded SHA-256 of `bytes`, which is what an artifact's `Digest` reports for
/// the object it names ([`ARTIFACT_DIGEST_ALGORITHM`]).
#[must_use]
pub fn artifact_digest(bytes: &[u8]) -> String {
    ::aws_smithy_types::base64::encode(<::sha2::Sha256 as ::sha2::Digest>::digest(bytes))
}

/// The recipe document to STORE for `recipe`: its own document with each artifact's `Digest`
/// computed from the object that artifact names, or the reason the version cannot be
/// published at all.
///
/// Every artifact the recipe declares is resolved before anything is stored, so a version is
/// never published with an artifact nothing backs.
pub async fn stored_recipe_with_artifact_digests(
    ctx: &OperationContext<'_>,
    region: &str,
    recipe: &ParsedRecipe,
) -> Result<Vec<u8>, ArtifactError> {
    let digests = validated_artifact_digests(ctx, region, &recipe.stored_recipe).await?;
    if digests.is_empty() {
        return Ok(recipe.stored_recipe.clone());
    }
    recipe_with_digests(&recipe.stored_recipe, recipe.format, &digests)
        .ok_or(ArtifactError::Unrenderable)
}

/// The digest of the object each artifact of `recipe` names, by the location that names it,
/// or the reason the recipe's artifacts refuse publication.
///
/// What the store ANSWERED decides the outcome, one artifact at a time:
///
/// * it served the object — the digest is computed from those bytes;
/// * it answered that it holds nothing there, that the read is not permitted, or anything
///   else about an object it would not serve — the artifact cannot be accessed. A location
///   written with the object-store scheme that names no object at all is this answer too:
///   no read of it could ever serve one;
/// * NOTHING answered (no object store is mounted here, or the call could not be
///   dispatched) — nothing is established about the object, so the artifact is neither
///   refused nor given a digest this process did not compute.
async fn validated_artifact_digests(
    ctx: &OperationContext<'_>,
    region: &str,
    recipe: &[u8],
) -> Result<BTreeMap<String, String>, ArtifactError> {
    use ::service_common::s3_object_read::ObjectRead;

    let declared: Vec<String> = declared_artifact_uris(recipe)
        .into_iter()
        .filter(|uri| names_stored_object(uri))
        .collect();
    if declared.len() > MAX_VALIDATED_ARTIFACTS {
        return Err(ArtifactError::OutOfBounds(format!(
            "a recipe must not declare more than {MAX_VALIDATED_ARTIFACTS} artifact objects"
        )));
    }
    let mut digests: BTreeMap<String, String> = BTreeMap::new();
    let mut unreadable: Vec<String> = Vec::new();
    for uri in declared {
        if digests.contains_key(&uri) || unreadable.contains(&uri) {
            continue;
        }
        let Some((bucket, key)) = ::service_common::s3_uri::object_address(&uri) else {
            unreadable.push(uri);
            continue;
        };
        let read = ::service_common::s3_object_read::read_object(
            ctx.callback(),
            region,
            &bucket,
            &key,
            None,
            MAX_ARTIFACT_BYTES,
        )
        .await;
        match read {
            ObjectRead::Served(bytes) => {
                digests.insert(uri, artifact_digest(&bytes));
            }
            ObjectRead::Absent | ObjectRead::Denied | ObjectRead::Unreadable => {
                unreadable.push(uri);
            }
            // Evidence of nothing: no object store answered, so this says nothing about the
            // artifact and nothing is refused for it.
            ObjectRead::Unanswered => {}
        }
    }
    if !unreadable.is_empty() {
        return Err(ArtifactError::Unreadable(unreadable));
    }
    Ok(digests)
}

/// Whether `uri` names an object of this account's OBJECT STORE, which is the only kind of
/// artifact location there is an object to fetch and hash for. Any other scheme — a
/// container image reference, an artifact of a store this emulator holds nothing in — names
/// no such object.
fn names_stored_object(uri: &str) -> bool {
    uri.trim()
        .split_once(':')
        .is_some_and(|(scheme, _)| scheme == ::service_common::s3_uri::S3_SCHEME)
}

/// `recipe`, re-rendered in `format` with the `Digest` and `Algorithm` of every artifact
/// whose location `digests` holds a digest for.
///
/// The computed digest REPLACES any the document carried, wherever the document carried it:
/// a caller's claimed digest is not what a core device verifies the artifact it downloaded
/// against. Member order is the recipe reference's — `Digest` then `Algorithm` immediately
/// after the `Uri` they belong to — and every other member of the artifact, and of the
/// document, stands exactly as it was.
fn recipe_with_digests(
    recipe: &[u8],
    format: RecipeFormat,
    digests: &BTreeMap<String, String>,
) -> Option<Vec<u8>> {
    use ::yaml_rust2::Yaml;

    let text = ::std::str::from_utf8(recipe).ok()?;
    let mut document = load_document(text).ok()?;
    let Yaml::Hash(map) = &mut document else {
        return Some(recipe.to_vec());
    };
    if let Some(Yaml::Array(manifests)) =
        map.get_mut(&Yaml::String(RECIPE_MANIFESTS_KEY.to_string()))
    {
        for manifest in manifests.iter_mut() {
            let Yaml::Hash(manifest) = manifest else {
                continue;
            };
            let Some(Yaml::Array(artifacts)) =
                manifest.get_mut(&Yaml::String(RECIPE_ARTIFACTS_KEY.to_string()))
            else {
                continue;
            };
            for artifact in artifacts.iter_mut() {
                let Yaml::Hash(entry) = artifact else {
                    continue;
                };
                let Some(digest) = mapping_get(entry, RECIPE_ARTIFACT_URI_KEY)
                    .and_then(scalar_string)
                    .and_then(|uri| digests.get(&uri))
                else {
                    continue;
                };
                *artifact = entry_with_digest(entry, digest);
            }
        }
    }
    render_document(&document, format)
}

/// One artifact entry with the digest the service computed written into it, in the order the
/// recipe reference publishes an artifact's members. See [`recipe_with_digests`].
fn entry_with_digest(entry: &::yaml_rust2::yaml::Hash, digest: &str) -> ::yaml_rust2::Yaml {
    use ::yaml_rust2::Yaml;

    let mut rewritten = ::yaml_rust2::yaml::Hash::new();
    for (member, value) in entry {
        if matches!(
            member.as_str(),
            Some(RECIPE_ARTIFACT_DIGEST_KEY | RECIPE_ARTIFACT_ALGORITHM_KEY)
        ) {
            continue;
        }
        rewritten.insert(member.clone(), value.clone());
        if member.as_str() == Some(RECIPE_ARTIFACT_URI_KEY) {
            rewritten.insert(
                Yaml::String(RECIPE_ARTIFACT_DIGEST_KEY.to_string()),
                Yaml::String(digest.to_string()),
            );
            rewritten.insert(
                Yaml::String(RECIPE_ARTIFACT_ALGORITHM_KEY.to_string()),
                Yaml::String(ARTIFACT_DIGEST_ALGORITHM.to_string()),
            );
        }
    }
    Yaml::Hash(rewritten)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored recipe, as JSON, declaring one artifact entry per `artifacts` list in each
    /// manifest — each entry written exactly as the text says.
    fn recipe_json(manifests: &[&[&str]]) -> Vec<u8> {
        let rendered: Vec<String> = manifests
            .iter()
            .map(|artifacts| format!(r#"{{"Artifacts":[{}]}}"#, artifacts.join(",")))
            .collect();
        format!(
            r#"{{"RecipeFormatVersion":"2020-01-25","ComponentName":"com.example.A",
             "ComponentVersion":"1.0.0","Manifests":[{}]}}"#,
            rendered.join(",")
        )
        .replace('\n', "")
        .into_bytes()
    }

    /// The digests the rows below write, keyed by the location they belong to.
    fn digests(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        entries
            .iter()
            .map(|(uri, digest)| ((*uri).to_string(), (*digest).to_string()))
            .collect()
    }

    /// RULE: the stored artifact's `Digest` is the one computed from the object's bytes and
    /// its `Algorithm` is the algorithm that computed it, replacing whatever the submitted
    /// recipe claimed, while every other member stands as it was.
    ///
    /// The rows differ along what the rule generalises over: whether the submitted entry
    /// claimed a digest, claimed an algorithm, claimed both, carried other members beside
    /// them, which manifest declares the artifact, and whether its location is one a digest
    /// was computed for at all.
    #[test]
    fn a_computed_digest_replaces_whatever_the_recipe_claimed() {
        // (case, the submitted artifact entries per manifest, the digests computed, the
        //  artifact entries the stored recipe must carry)
        type Row<'a> = (&'a str, Vec<&'a [&'a str]>, &'a [(&'a str, &'a str)], &'a str);
        let rows: Vec<Row> = vec![
            (
                "an entry claiming nothing",
                vec![&[r#"{"Uri":"s3://b/one.zip"}"#]],
                &[("s3://b/one.zip", "AAAA")],
                r#"[{"Uri":"s3://b/one.zip","Digest":"AAAA","Algorithm":"SHA-256"}]"#,
            ),
            (
                "an entry claiming a digest of its own",
                vec![&[r#"{"Uri":"s3://b/one.zip","Digest":"claimed"}"#]],
                &[("s3://b/one.zip", "AAAA")],
                r#"[{"Uri":"s3://b/one.zip","Digest":"AAAA","Algorithm":"SHA-256"}]"#,
            ),
            (
                "an entry claiming a digest and another algorithm",
                vec![&[r#"{"Uri":"s3://b/one.zip","Algorithm":"MD5","Digest":"claimed"}"#]],
                &[("s3://b/one.zip", "AAAA")],
                r#"[{"Uri":"s3://b/one.zip","Digest":"AAAA","Algorithm":"SHA-256"}]"#,
            ),
            (
                "an entry carrying members beside the digest",
                vec![&[r#"{"Uri":"s3://b/one.zip","Unarchive":"ZIP","Digest":"claimed"}"#]],
                &[("s3://b/one.zip", "AAAA")],
                r#"[{"Uri":"s3://b/one.zip","Digest":"AAAA","Algorithm":"SHA-256","Unarchive":"ZIP"}]"#,
            ),
            (
                "two artifacts of one manifest, each with its own object's digest",
                vec![&[r#"{"Uri":"s3://b/one.zip"}"#, r#"{"Uri":"s3://b/two.zip"}"#]],
                &[("s3://b/one.zip", "AAAA"), ("s3://b/two.zip", "BBBB")],
                r#"[{"Uri":"s3://b/one.zip","Digest":"AAAA","Algorithm":"SHA-256"},{"Uri":"s3://b/two.zip","Digest":"BBBB","Algorithm":"SHA-256"}]"#,
            ),
            (
                "an entry whose location no digest was computed for",
                vec![&[r#"{"Uri":"docker://registry/image:1","Digest":"claimed"}"#]],
                &[("s3://b/one.zip", "AAAA")],
                r#"[{"Uri":"docker://registry/image:1","Digest":"claimed"}]"#,
            ),
            (
                "an entry naming no location at all",
                vec![&[r#"{"Digest":"claimed","Algorithm":"SHA-256"}"#]],
                &[("s3://b/one.zip", "AAAA")],
                r#"[{"Digest":"claimed","Algorithm":"SHA-256"}]"#,
            ),
        ];
        for (case, manifests, computed, expected) in rows {
            let recipe = recipe_json(&manifests);
            let rewritten = recipe_with_digests(&recipe, RecipeFormat::Json, &digests(computed))
                .expect("a stored recipe re-renders");
            let rewritten = String::from_utf8(rewritten).expect("the recipe is UTF-8");
            assert!(
                rewritten.contains(expected),
                "case {case:?}: expected the stored artifacts {expected}, got {rewritten}"
            );
        }
    }

    /// RULE: an artifact declared by a LATER manifest is digested like any other, and the
    /// document's other members survive the rewrite.
    #[test]
    fn every_manifests_artifacts_are_digested() {
        let recipe = recipe_json(&[
            &[r#"{"Uri":"s3://b/one.zip"}"#],
            &[r#"{"Uri":"s3://other/two.zip"}"#],
        ]);
        let rewritten = recipe_with_digests(
            &recipe,
            RecipeFormat::Json,
            &digests(&[("s3://b/one.zip", "AAAA"), ("s3://other/two.zip", "BBBB")]),
        )
        .expect("a stored recipe re-renders");
        let rewritten = String::from_utf8(rewritten).expect("the recipe is UTF-8");
        for expected in [
            r#"{"Uri":"s3://b/one.zip","Digest":"AAAA","Algorithm":"SHA-256"}"#,
            r#"{"Uri":"s3://other/two.zip","Digest":"BBBB","Algorithm":"SHA-256"}"#,
            r#""ComponentName":"com.example.A""#,
            r#""ComponentVersion":"1.0.0""#,
        ] {
            assert!(
                rewritten.contains(expected),
                "case \"a second manifest\": expected {expected} in the stored recipe, got \
                 {rewritten}"
            );
        }
    }

    /// RULE: the digest stored for an artifact is the base64 SHA-256 of the object's bytes,
    /// whatever those bytes are.
    ///
    /// The expected values are the published SHA-256 digests of these inputs, base64-encoded,
    /// and not read from the implementation.
    #[test]
    fn the_digest_is_the_base64_sha256_of_the_bytes() {
        // (case, the object's bytes, the digest an artifact of it reports)
        let rows: &[(&str, &[u8], &str)] = &[
            (
                "no bytes at all",
                b"",
                "47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=",
            ),
            (
                "one byte",
                b"a",
                "ypeBEsobvcr6wjGzmiPcTaeG7/gUfE5yuYB3ha/uSLs=",
            ),
            (
                "the text an artifact might hold",
                b"abc",
                "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=",
            ),
        ];
        for (case, bytes, expected) in rows {
            let actual = artifact_digest(bytes);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }

    /// RULE: a recipe whose artifacts could not be fetched is refused with the sentence AWS
    /// words that validation failure in, naming every location that failed.
    #[test]
    fn the_refusal_names_every_artifact_that_could_not_be_read() {
        // (case, the locations that failed, the sentence AWS states)
        let rows: &[(&str, &[&str], &str)] = &[
            (
                "one artifact",
                &["s3://bucket/components/one.zip"],
                "Invalid Input: Encountered validation error(s) when validating the provided \
                 recipe: {s3://bucket/components/one.zip = Specified artifact resource cannot \
                 be accessed}",
            ),
            (
                "two artifacts",
                &["s3://bucket/one.zip", "s3://other/two.zip"],
                "Invalid Input: Encountered validation error(s) when validating the provided \
                 recipe: {s3://bucket/one.zip = Specified artifact resource cannot be \
                 accessed, s3://other/two.zip = Specified artifact resource cannot be \
                 accessed}",
            ),
        ];
        for (case, uris, expected) in rows {
            let uris: Vec<String> = uris.iter().map(ToString::to_string).collect();
            let actual = unreadable_artifacts_message(&uris);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a location written with the object-store scheme is one an object is fetched
    /// for; one written with any other scheme is not.
    #[test]
    fn only_an_object_store_location_names_an_object_to_fetch() {
        // (case, the location, whether an object is fetched for it)
        let rows: &[(&str, &str, bool)] = &[
            ("an object of a bucket", "s3://bucket/one.zip", true),
            ("a bucket with nothing under it", "s3://bucket", true),
            ("a container image", "docker://registry/image:1", false),
            ("an artifact of the service's own store", "greengrass:a.zip", false),
            ("a location with no scheme at all", "bucket/one.zip", false),
            ("the empty location", "", false),
        ];
        for (case, uri, expected) in rows {
            let actual = names_stored_object(uri);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected}, got {actual}"
            );
        }
    }
}
