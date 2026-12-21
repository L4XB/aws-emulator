// SPDX-License-Identifier: CC0-1.0

//! Whether a Greengrass V2 component version is published at all, and what digest its
//! artifact carries — both decided by the Amazon S3 objects its recipe names, across the two
//! services that own the two halves of it.
//!
//! `greengrassv2:CreateComponentVersion` validates the recipe it is handed as part of the
//! call, and part of that validation is FETCHING each artifact the recipe declares
//! (`Manifests[].Artifacts[].Uri`, the IoT Greengrass component recipe reference) from the
//! account's object store. The bytes of such an artifact are a record of Amazon S3, not of
//! Greengrass, so this rule is only observable on an emulator where both services are
//! mounted, which is what `core/router` ships.
//!
//! The two rules these rows pin:
//!
//! * an artifact the object store will not serve — it holds nothing at that address, or its
//!   bucket policy refuses the read — is an artifact that cannot be accessed, so the call is
//!   refused `400 ValidationException` with the sentence AWS words a recipe-validation
//!   failure in and NOTHING is published; once the object can be read, the identical recipe
//!   is accepted and the version settles `DEPLOYABLE`;
//! * the stored artifact's `Digest` is the base64 SHA-256 of the object's bytes under
//!   `Algorithm` `SHA-256`, whatever digest the submitted recipe claimed — and each
//!   published version keeps the digest of the bytes that stood when IT was created.
//!
//! The rows differ along what the rules generalise over: how the read comes up short (an
//! absent object, an absent bucket, a policy-denied read, a location naming no object), what
//! the recipe claimed about the digest (a bogus one, none at all), and which bytes the
//! object held when each version was published.

use aws_smithy_types::base64;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::greengrassv2_component_artifact_download::{
    create_bucket, emulator, greengrass, label, publish, put_object, s3, version_arn, Answer,
    ACCOUNT, REGION,
};

/// The key every artifact of this suite is held under: a key carrying a prefix, which is the
/// common shape of a component artifact's address.
const KEY: &str = "components/artifact.zip";

/// The bytes an artifact object holds when a version is published over it, and the bytes the
/// same object is REWRITTEN with before the next version is published.
const FIRST_BYTES: &str = "the first artifact's bytes";
const SECOND_BYTES: &str = "the second artifact's bytes, which are longer than the first";

/// A digest a recipe claims that is not the digest of any of those bytes.
const CLAIMED_DIGEST: &str = "XlIKm2+gkt+ZbH+CViwh27zx2YhFldaadE3/Az2VL7Y=";

/// How long a version is given to settle `DEPLOYABLE`, and how often that is looked for.
/// Generous: the condition is what is waited for, not the span.
const SETTLE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);
const SETTLE_POLL: std::time::Duration = std::time::Duration::from_millis(20);

/// An inline recipe declaring ONE artifact at `uri`, claiming `claimed` as that artifact's
/// digest when it claims one at all.
fn recipe(component: &str, version: &str, uri: &str, claimed: Option<&str>) -> String {
    let mut document = format!(
        "RecipeFormatVersion: '2020-01-25'\n\
         ComponentName: {component}\n\
         ComponentVersion: {version}\n\
         Manifests:\n\
         \x20 - Platform:\n\
         \x20     os: linux\n\
         \x20   Artifacts:\n\
         \x20     - Uri: \"{uri}\"\n"
    );
    if let Some(claimed) = claimed {
        document.push_str(&format!(
            "        Digest: \"{claimed}\"\n        Algorithm: \"SHA-256\"\n"
        ));
    }
    document
}

/// The sentence AWS refuses a recipe with whose artifact cannot be fetched, written here as
/// the literal AWS answers rather than read from the implementation.
fn inaccessible_sentence(uri: &str) -> String {
    format!(
        "Invalid Input: Encountered validation error(s) when validating the provided recipe: \
         {{{uri} = Specified artifact resource cannot be accessed}}"
    )
}

/// The digest an artifact of `bytes` must report: the base64 of their SHA-256.
fn expected_digest(bytes: &str) -> String {
    use sha2::Digest;
    base64::encode(sha2::Sha256::digest(bytes.as_bytes()))
}

/// The component ARN `ListComponentVersions` takes.
fn component_arn(name: &str) -> String {
    format!("arn:aws:greengrass:{REGION}:{ACCOUNT}:components:{name}")
}

/// `s3:PutBucketPolicy` — the document that refuses every principal the read of the objects
/// of `bucket`.
async fn deny_object_reads(router: &MultiServiceRouter, bucket: &str) {
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Deny",
            "Principal": "*",
            "Action": "s3:GetObject",
            "Resource": format!("arn:aws:s3:::{bucket}/*"),
        }],
    })
    .to_string();
    let attached = s3(router, "PUT", &format!("/{bucket}?policy"), &document).await;
    assert!(
        (200..300).contains(&attached.status),
        "setup: the denial on {bucket:?} must be attached, got {} {:?}",
        attached.status,
        attached.body_text()
    );
}

/// `s3:DeleteBucketPolicy` — what leaves `bucket` carrying no policy at all.
async fn allow_object_reads(router: &MultiServiceRouter, bucket: &str) {
    let removed = s3(router, "DELETE", &format!("/{bucket}?policy"), "").await;
    assert!(
        (200..300).contains(&removed.status),
        "setup: the denial on {bucket:?} must be removed, got {} {:?}",
        removed.status,
        removed.body_text()
    );
}

/// `greengrassv2:ListComponentVersions` for a component, as the versions it reports.
async fn published_versions(router: &MultiServiceRouter, name: &str) -> Vec<String> {
    let listed = greengrass(
        router,
        "GET",
        &format!(
            "/greengrass/v2/components/{}/versions",
            label(&component_arn(name))
        ),
        None,
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "ListComponentVersions({name:?}) must answer 200, got {} {:?}",
        listed.status,
        listed.body_text()
    );
    listed
        .json()
        .pointer("/componentVersions")
        .and_then(Value::as_array)
        .map(|versions| {
            versions
                .iter()
                .filter_map(|version| version.get("componentVersion"))
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// The stored recipe of one published version, as the JSON document `GetComponent` answers.
async fn stored_recipe(router: &MultiServiceRouter, name: &str, version: &str) -> Value {
    let arn = version_arn(name, version);
    let read = greengrass(
        router,
        "GET",
        &format!(
            "/greengrass/v2/components/{}?recipeOutputFormat=JSON",
            label(&arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "GetComponent({name:?}, {version:?}) must answer 200, got {} {:?}",
        read.status,
        read.body_text()
    );
    let document = base64::decode(read.text("/recipe")).unwrap_or_default();
    serde_json::from_slice(&document).unwrap_or(Value::Null)
}

/// Look for the published version to report `DEPLOYABLE`, until it does or the deadline
/// passes. The state is what is waited for; how long the wait takes is not asserted on.
async fn settled_state(router: &MultiServiceRouter, name: &str, version: &str) -> String {
    let arn = version_arn(name, version);
    let deadline = std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = greengrass(
            router,
            "GET",
            &format!("/greengrass/v2/components/{}/metadata", label(&arn)),
            None,
        )
        .await;
        let reported = described.text("/status/componentState");
        if reported == "DEPLOYABLE" || std::time::Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// `greengrassv2:CreateComponentVersion`, asserted accepted, and the version it published
/// asserted to settle `DEPLOYABLE`.
async fn published(router: &MultiServiceRouter, case: &str, document: &str, name: &str, version: &str) {
    let answered = publish(router, document).await;
    assert_eq!(
        answered.status,
        201,
        "case {case:?}: a readable artifact must be published (201), got {} {:?}",
        answered.status,
        answered.body_text()
    );
    let state = settled_state(router, name, version).await;
    assert_eq!(
        state, "DEPLOYABLE",
        "case {case:?}: the published version must settle DEPLOYABLE, got {state:?}"
    );
}

/// What a refused create must answer: the modelled 400, its error code and AWS's sentence.
fn assert_refused(case: &str, answered: &Answer, uri: &str) {
    assert_eq!(
        answered.status,
        400,
        "case {case:?}: an artifact that cannot be read must be refused 400, got {} {:?}",
        answered.status,
        answered.body_text()
    );
    assert_eq!(
        answered.error_code, "ValidationException",
        "case {case:?}: expected ValidationException, got {:?}",
        answered.error_code
    );
    assert_eq!(
        answered.text("/message"),
        inaccessible_sentence(uri),
        "case {case:?}: expected the sentence AWS states, got {:?}",
        answered.body_text()
    );
}

/// How a row's artifact fails to be readable.
#[derive(Clone, Copy, Debug)]
enum Unreadable {
    /// The bucket is there and holds nothing under the key.
    AbsentObject,
    /// Nothing holds the bucket the location names.
    AbsentBucket,
    /// The object is there and the bucket's own policy refuses the read.
    DeniedRead,
    /// The location names a bucket with nothing under it, so it names no object anywhere.
    NoObjectNamed,
}

/// RULE: a recipe naming an artifact the object store will not serve publishes no version at
/// all, and is refused with the sentence AWS words a recipe-validation failure in.
#[tokio::test]
async fn an_artifact_the_object_store_will_not_serve_publishes_no_version() {
    // (case, how the read comes up short, the component the row publishes)
    let rows: &[(&str, Unreadable, &str)] = &[
        (
            "the bucket holds nothing under the key",
            Unreadable::AbsentObject,
            "com.example.AbsentObject",
        ),
        (
            "nothing holds the bucket at all",
            Unreadable::AbsentBucket,
            "com.example.AbsentBucket",
        ),
        (
            "the bucket's own policy denies the read",
            Unreadable::DeniedRead,
            "com.example.DeniedRead",
        ),
        (
            "a location naming a bucket with nothing under it",
            Unreadable::NoObjectNamed,
            "com.example.NoObjectNamed",
        ),
    ];

    for (case, unreadable, component) in rows {
        let router = emulator();
        let bucket = format!("greengrass-artifacts-{}", component.replace('.', "-").to_lowercase());
        let uri = match unreadable {
            Unreadable::NoObjectNamed => format!("s3://{bucket}"),
            _ => format!("s3://{bucket}/{KEY}"),
        };
        match unreadable {
            Unreadable::AbsentBucket => {}
            Unreadable::AbsentObject | Unreadable::NoObjectNamed => {
                create_bucket(&router, &bucket).await;
            }
            Unreadable::DeniedRead => {
                create_bucket(&router, &bucket).await;
                put_object(&router, &bucket, KEY, FIRST_BYTES).await;
                deny_object_reads(&router, &bucket).await;
                // The denial is in force: the object store itself refuses the read the
                // create is about to make.
                let read = s3(&router, "GET", &format!("/{bucket}/{KEY}"), "").await;
                assert_eq!(
                    read.status,
                    403,
                    "case {case:?}: the denial must be in force, got {} {:?}",
                    read.status,
                    read.body_text()
                );
            }
        }

        let document = recipe(component, "2.0.0", &uri, None);
        let answered = publish(&router, &document).await;
        assert_refused(case, &answered, &uri);

        let versions = published_versions(&router, component).await;
        assert!(
            versions.is_empty(),
            "case {case:?}: the refusal must publish no version, got {versions:?}"
        );
    }
}

/// RULE: once the artifact can be read, the IDENTICAL recipe that was refused is accepted
/// and the version settles `DEPLOYABLE`.
#[tokio::test]
async fn the_same_recipe_is_accepted_once_its_artifact_can_be_read() {
    // (case, the component, how the artifact starts out unreadable, what makes it readable)
    let rows: &[(&str, &str, Unreadable)] = &[
        (
            "the object is put after the refusal",
            "com.example.PutLater",
            Unreadable::AbsentObject,
        ),
        (
            "the denying bucket policy is deleted after the refusal",
            "com.example.AllowedLater",
            Unreadable::DeniedRead,
        ),
    ];

    for (case, component, unreadable) in rows {
        let router = emulator();
        let bucket = format!("greengrass-artifacts-{}", component.replace('.', "-").to_lowercase());
        let uri = format!("s3://{bucket}/{KEY}");
        create_bucket(&router, &bucket).await;
        if matches!(unreadable, Unreadable::DeniedRead) {
            put_object(&router, &bucket, KEY, FIRST_BYTES).await;
            deny_object_reads(&router, &bucket).await;
        }

        let document = recipe(component, "3.1.0", &uri, None);
        let answered = publish(&router, &document).await;
        assert_refused(case, &answered, &uri);

        match unreadable {
            Unreadable::DeniedRead => allow_object_reads(&router, &bucket).await,
            _ => put_object(&router, &bucket, KEY, FIRST_BYTES).await,
        }

        published(&router, case, &document, component, "3.1.0").await;
        let versions = published_versions(&router, component).await;
        assert_eq!(
            versions,
            vec!["3.1.0".to_string()],
            "case {case:?}: the accepted recipe must publish its one version, got {versions:?}"
        );
        let digest = stored_recipe(&router, component, "3.1.0")
            .await
            .pointer("/Manifests/0/Artifacts/0/Digest")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            digest,
            expected_digest(FIRST_BYTES),
            "case {case:?}: the accepted version must carry the fetched object's digest, got \
             {digest:?}"
        );
    }
}

/// RULE: the stored artifact's `Digest` is the base64 SHA-256 of the object's bytes under
/// `Algorithm` `SHA-256`, replacing whatever the recipe claimed — and a version published
/// over REWRITTEN bytes carries the new bytes' digest while the earlier version's stays at
/// the bytes it was published over.
#[tokio::test]
async fn the_stored_digest_is_the_sha256_of_the_objects_bytes() {
    let router = emulator();
    let bucket = "greengrass-artifacts-digests";
    let uri = format!("s3://{bucket}/{KEY}");
    let component = "com.example.Digests";
    create_bucket(&router, bucket).await;
    put_object(&router, bucket, KEY, FIRST_BYTES).await;

    // The first version claims a digest that is not the digest of anything, and is published
    // over the first bytes.
    published(
        &router,
        "a recipe claiming a bogus digest",
        &recipe(component, "1.0.0", &uri, Some(CLAIMED_DIGEST)),
        component,
        "1.0.0",
    )
    .await;

    // The object is REWRITTEN, and the next version claims no digest at all.
    put_object(&router, bucket, KEY, SECOND_BYTES).await;
    published(
        &router,
        "a recipe claiming no digest, over rewritten bytes",
        &recipe(component, "1.0.1", &uri, None),
        component,
        "1.0.1",
    )
    .await;

    // (case, the version, the bytes it was published over)
    let rows: &[(&str, &str, &str)] = &[
        (
            "the version published over the first bytes, which claimed a bogus digest",
            "1.0.0",
            FIRST_BYTES,
        ),
        (
            "the version published over the rewritten bytes, which claimed none",
            "1.0.1",
            SECOND_BYTES,
        ),
    ];
    for (case, version, bytes) in rows {
        let artifact = stored_recipe(&router, component, version).await;
        let artifact = artifact
            .pointer("/Manifests/0/Artifacts/0")
            .cloned()
            .unwrap_or(Value::Null);
        let digest = artifact
            .get("Digest")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            digest,
            expected_digest(bytes),
            "case {case:?}: expected the digest of the object's bytes, got {artifact:?}"
        );
        assert_ne!(
            digest, CLAIMED_DIGEST,
            "case {case:?}: the claimed digest must not survive into the stored recipe, got \
             {artifact:?}"
        );
        let algorithm = artifact
            .get("Algorithm")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            algorithm, "SHA-256",
            "case {case:?}: expected the algorithm the digest was computed with, got \
             {artifact:?}"
        );
        // The location the recipe declared is untouched by the digest the service wrote.
        assert_eq!(
            artifact.get("Uri").and_then(Value::as_str).unwrap_or_default(),
            uri,
            "case {case:?}: the artifact must still name its object, got {artifact:?}"
        );
    }
}
