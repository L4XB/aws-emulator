// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `CreateHubContentReference`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! crate-shared harness from [`crate::inference_deployment_lifecycle`].
//!
//! A reference to a model the AWS-MANAGED PUBLIC HUB publishes needs nothing seeded: that
//! catalogue is Amazon's, so the entry a model id addresses is published by the service
//! itself. The hubs of the `aws` ARN namespace that AWS does NOT publish are seeded
//! straight into the shared engine's store with the seeder [`crate::hub_contents_listing`]
//! already owns, so a source that resolves to nothing and a source stored under another
//! `HubContentType` stay observable. The private hub is created over the wire by
//! `CreateHub`, the reference by `CreateHubContentReference`, and every reference is read
//! back over the wire through `ListHubContents` and `ListTags`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: which
//! stored version a reference resolves to for every shape of `MinVersion` and every
//! candidate count, the name an unnamed reference takes, the refusals for a source and a
//! hub that resolve to nothing (and their order), the collision refusal, and the tags the
//! record carries.

use std::time::SystemTime;

use serde_json::{json, Value};

use service_com_amazonaws_sagemaker_sagemaker::state::{self, ComAmazonawsSagemakerSagemakerState};

use crate::hub_contents_listing::{seed, DEMO_HUB_CONTENTS};
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};

/// The region the harness signs for, and so the region every minted ARN names.
const REGION: &str = "us-east-1";

/// The hub Amazon Web Services publishes its model catalogue in. SageMaker names that hub
/// in the model itself — `CreateHubContentPresignedUrls$HubName`'s doc says "For public
/// content, use SageMakerPublicHub".
const PUBLIC_HUB: &str = state::PUBLIC_HUB_NAME;

/// A hub of the same `aws` ARN namespace that Amazon Web Services does NOT publish, seeded
/// with content so a source naming it resolves only to what the store actually holds.
const OTHER_HUB: &str = "OtherPublicHub";

/// A hub of that namespace that neither AWS publishes nor the store holds anything for.
const UNPUBLISHED_HUB: &str = "UnpublishedHub";

/// The version the published catalogue entry of a public model carries when the request
/// states no `MinVersion` floor: the first released revision
/// ([`state::HUB_CONTENT_FIRST_VERSION`]). A request that states a HIGHER floor is
/// published at that floor instead.
const PUBLISHED_VERSION: &str = state::HUB_CONTENT_FIRST_VERSION;

/// The private hub every case adds its references to.
const PRIVATE_HUB: &str = "my-private-hub";

/// The `HubContentType` a reference is stored as.
const REFERENCE_TYPE: &str = "ModelReference";

/// One row of the table in [`search_reports_the_stored_min_version_and_tags`]: the case
/// name, the `MinVersion` the request carried, and the tags it carried as (key, value)
/// pairs.
type MinVersionAndTagsCase<'a> = (&'a str, Option<&'a str>, &'a [(&'a str, &'a str)]);

/// A `SageMakerPublicHubContentArn` naming `model` in the public hub, in the one form the
/// modelled pattern admits (`…:sagemaker:<region>:aws:hub-content/<hub>/Model/<name>`).
fn public_arn(hub: &str, model: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:aws:hub-content/{hub}/Model/{model}")
}

/// The ARN a reference of `name` at `version` in `hub` is minted with — the ARN of one
/// VERSION of the content, which is what every reader of a stored version reports.
fn reference_arn(hub: &str, name: &str, version: &str) -> String {
    format!(
        "arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{hub}/{REFERENCE_TYPE}/{name}/{version}"
    )
}

/// The ARN of the reference CONTENT itself, carrying no version segment — what
/// `CreateHubContentReference` answers.
fn reference_content_arn(hub: &str, name: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{hub}/{REFERENCE_TYPE}/{name}")
}

fn hub_arn(hub: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub/{hub}")
}

/// An emulator holding a private hub created over the wire, and nothing else: a reference
/// to a model the public hub publishes needs no seeded source.
async fn emulator_with_private_hub() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateHub",
            &json!({ "HubName": PRIVATE_HUB, "HubDescription": "a private hub" }),
        )
        .await;
    emulator
}

/// An emulator holding the seeded hubs — the published catalogue's own entries beside
/// them, and a hub of the same namespace AWS does not publish — and a private hub created
/// over the wire.
async fn emulator_with_hubs() -> Emulator {
    let emulator = emulator_with_private_hub().await;
    seed(&emulator, PUBLIC_HUB, DEMO_HUB_CONTENTS);
    seed(&emulator, OTHER_HUB, DEMO_HUB_CONTENTS);
    emulator
}

/// A `CreateHubContentReference` body: the two required members, plus whatever `extra`
/// carries.
fn reference_request(hub: &str, source_arn: &str, extra: Value) -> Value {
    let mut body = json!({
        "HubName": hub,
        "SageMakerPublicHubContentArn": source_arn,
    });
    for (member, value) in extra.as_object().expect("an object of extra members") {
        body[member.clone()] = value.clone();
    }
    body
}

/// The `ModelReference` rows `ListHubContents` reports for `hub`.
async fn listed_references(emulator: &Emulator, hub: &str) -> Vec<Value> {
    let body = emulator
        .ok(
            "ListHubContents",
            &json!({ "HubName": hub, "HubContentType": REFERENCE_TYPE }),
        )
        .await;
    body.get("HubContentSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The one listed reference named `name`, or a panic naming the case.
async fn listed_reference(emulator: &Emulator, hub: &str, name: &str, case: &str) -> Value {
    let rows = listed_references(emulator, hub).await;
    rows.iter()
        .find(|row| str_field(row, "HubContentName") == name)
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: no listed reference named {name}, got {rows:?}"))
}

/// The tags `ListTags` reports for `arn`, as (key, value) pairs.
async fn listed_tags(emulator: &Emulator, arn: &str) -> Vec<(String, String)> {
    let body = emulator.ok("ListTags", &json!({ "ResourceArn": arn })).await;
    body.get("Tags")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a Tags list in {body}"))
        .iter()
        .map(|tag| (str_field(tag, "Key"), str_field(tag, "Value")))
        .collect()
}

/// RULE: a reference resolves to the GREATEST stored version of the public content its
/// `SageMakerPublicHubContentArn` names that is at or above `MinVersion`, records it in
/// the named hub as a `ModelReference` carrying that version's metadata, and answers the
/// hub's ARN beside the reference's own.
#[tokio::test]
async fn a_reference_resolves_the_latest_source_version_at_or_above_min_version() {
    // Rows differ along what the rule generalises over: how many versions of the source
    // are stored (three, two, one — see `DEMO_HUB_CONTENTS`), and where `MinVersion` cuts
    // (absent, below every version, equal to the latest, and a floor whose dotted
    // components order differently from its text: `1.9.0` is BELOW `1.10.0`).
    let cases: [(&str, Option<&str>, &str); 7] = [
        ("alpha-model", None, "1.10.0"),
        ("alpha-model", Some("1.0.0"), "1.10.0"),
        ("alpha-model", Some("1.9.0"), "1.10.0"),
        ("alpha-model", Some("1.10.0"), "1.10.0"),
        ("beta-model", None, "2.0.10"),
        ("beta-model", Some("2.0.10"), "2.0.10"),
        ("gamma-model", None, "1.0.0"),
    ];

    for (index, (model, min_version, expected_version)) in cases.iter().enumerate() {
        let emulator = emulator_with_hubs().await;
        let name = format!("ref-{index}");
        let case = format!("{model}/min={min_version:?}");
        let source = public_arn(PUBLIC_HUB, model);
        let mut extra = json!({ "HubContentName": name.clone() });
        if let Some(min) = min_version {
            extra["MinVersion"] = json!(min);
        }

        let created = emulator
            .ok(
                "CreateHubContentReference",
                &reference_request(PRIVATE_HUB, &source, extra),
            )
            .await;
        assert_eq!(
            str_field(&created, "HubArn"),
            hub_arn(PRIVATE_HUB),
            "case {case}: HubArn must name the hub the reference was added to, got {created:?}"
        );
        assert_eq!(
            str_field(&created, "HubContentArn"),
            reference_content_arn(PRIVATE_HUB, &name),
            "case {case}: HubContentArn must name the reference content, got {created:?}"
        );

        // Read back over the wire: the record the create wrote is what the listing reports.
        let row = listed_reference(&emulator, PRIVATE_HUB, &name, &case).await;
        assert_eq!(
            str_field(&row, "HubContentVersion"),
            *expected_version,
            "case {case}: listed HubContentVersion, got {row:?}"
        );
        assert_eq!(
            str_field(&row, "HubContentArn"),
            reference_arn(PRIVATE_HUB, &name, expected_version),
            "case {case}: listed HubContentArn, got {row:?}"
        );
        assert_eq!(
            str_field(&row, "SageMakerPublicHubContentArn"),
            format!("{source}/{expected_version}"),
            "case {case}: the reference must report the content it points at, at the \
             version it resolved to, got {row:?}"
        );
        assert_eq!(
            str_field(&row, "HubContentStatus"),
            "Available",
            "case {case}: a reference imports nothing, so it is available at once, \
             got {row:?}"
        );
        // The metadata is the RESOLVED content's, which the seeder derives from its name.
        assert_eq!(
            str_field(&row, "HubContentDisplayName"),
            format!("{model} display"),
            "case {case}: the display name must be the source's, got {row:?}"
        );
        assert_eq!(
            str_field(&row, "HubContentDescription"),
            format!("{model} description"),
            "case {case}: the description must be the source's, got {row:?}"
        );
    }
}

/// RULE: a reference the request does not name carries the name of the content it
/// references.
#[tokio::test]
async fn an_unnamed_reference_takes_the_name_of_the_content_it_references() {
    // Rows: every seeded public model, so the rule holds for a source with one version
    // and for sources with several.
    for model in ["alpha-model", "beta-model", "gamma-model"] {
        // One emulator per row, so the same reference name is free in every one.
        let emulator = emulator_with_hubs().await;
        let created = emulator
            .ok(
                "CreateHubContentReference",
                &reference_request(PRIVATE_HUB, &public_arn(PUBLIC_HUB, model), json!({})),
            )
            .await;

        let row = listed_reference(&emulator, PRIVATE_HUB, model, model).await;
        assert_eq!(
            str_field(&created, "HubContentArn"),
            reference_content_arn(PRIVATE_HUB, model),
            "case {model}: the created ARN names the reference content, got {created:?}"
        );
        assert_eq!(
            str_field(&row, "HubContentArn"),
            reference_arn(PRIVATE_HUB, model, &str_field(&row, "HubContentVersion")),
            "case {model}: the listed ARN names the listed version, got {row:?}"
        );
        assert_eq!(
            str_field(&row, "HubContentName"),
            model,
            "case {model}: an unnamed reference takes the source's name, got {row:?}"
        );
    }
}

/// RULE: a request whose source resolves to no stored hub content version is refused with
/// HTTP 400 `ValidationException` and the service's fixed source-ARN sentence, before the
/// hub is resolved at all; a request whose source resolves but whose hub does not is
/// refused with the hub's own sentence. Either way nothing is recorded.
#[tokio::test]
async fn unresolvable_hub_or_source_is_refused_and_records_nothing() {
    let emulator = emulator_with_hubs().await;

    // Rows differ along WHICH identifier resolves to nothing: the hub (by name and by
    // ARN, both forms of the modelled `HubNameOrArn`), the source's hub (one of the `aws`
    // namespace that AWS does not publish and the store holds nothing for), the source's
    // name, a source stored under another `HubContentType` (the seeded notebook is a
    // `Notebook`, and only a `Model` can be referenced), a `MinVersion` above every stored
    // version of a source hub the service does not publish, and both at once — which is
    // refused for the SOURCE, because that is what the service resolves first. (A floor
    // over the hub AWS DOES publish resolves at that floor instead, which
    // `a_public_reference_resolves_at_the_min_version_it_asks_for` asserts.)
    let source_missing = "Requested source ARN does not exist.".to_string();
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "hub-never-created",
            reference_request(
                "no-such-hub",
                &public_arn(PUBLIC_HUB, "alpha-model"),
                json!({}),
            ),
            "Hub with name no-such-hub does not exist.".to_string(),
        ),
        (
            "hub-never-created-named-by-arn",
            reference_request(
                &hub_arn("no-such-hub"),
                &public_arn(PUBLIC_HUB, "alpha-model"),
                json!({}),
            ),
            "Hub with name no-such-hub does not exist.".to_string(),
        ),
        (
            "neither-hub-nor-source",
            reference_request(
                "no-such-hub",
                &public_arn(OTHER_HUB, "absent-model"),
                json!({}),
            ),
            source_missing.clone(),
        ),
        (
            "source-model-unknown",
            reference_request(
                PRIVATE_HUB,
                &public_arn(OTHER_HUB, "absent-model"),
                json!({}),
            ),
            source_missing.clone(),
        ),
        (
            "source-hub-unknown",
            reference_request(
                PRIVATE_HUB,
                &public_arn(UNPUBLISHED_HUB, "alpha-model"),
                json!({}),
            ),
            source_missing.clone(),
        ),
        (
            "source-is-not-a-model",
            reference_request(
                PRIVATE_HUB,
                &public_arn(OTHER_HUB, "demo-notebook"),
                json!({}),
            ),
            source_missing.clone(),
        ),
        (
            "min-version-above-every-stored-version",
            reference_request(
                PRIVATE_HUB,
                &public_arn(OTHER_HUB, "alpha-model"),
                json!({ "MinVersion": "9.0.0" }),
            ),
            source_missing.clone(),
        ),
    ];

    for (case, body, expected) in cases {
        let (status, refused) = emulator.call("CreateHubContentReference", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            expected,
            "case {case}: refusal message, got {refused:?}"
        );
        assert!(
            listed_references(&emulator, PRIVATE_HUB).await.is_empty(),
            "case {case}: a refused call must record nothing, got {:?}",
            listed_references(&emulator, PRIVATE_HUB).await
        );
    }
}

/// RULE: every reader of a stored reference reports what the create stored — `Search`
/// reports the reference's `ReferenceMinVersion` and `Tags` beside the members the listing
/// reports.
#[tokio::test]
async fn search_reports_the_stored_min_version_and_tags() {
    // Rows differ along which of the two optional members the request carried: both, the
    // floor alone, and neither.
    let cases: [MinVersionAndTagsCase; 3] = [
        ("min-and-tags", Some("1.0.0"), &[("team", "ml")]),
        ("min-only", Some("1.9.0"), &[]),
        ("neither", None, &[]),
    ];

    for (case, min_version, pairs) in cases {
        let emulator = emulator_with_hubs().await;
        let mut extra = json!({ "HubContentName": "searched-ref" });
        if let Some(min) = min_version {
            extra["MinVersion"] = json!(min);
        }
        if !pairs.is_empty() {
            extra["Tags"] = Value::Array(
                pairs
                    .iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            );
        }
        let created = emulator
            .ok(
                "CreateHubContentReference",
                &reference_request(PRIVATE_HUB, &public_arn(PUBLIC_HUB, "alpha-model"), extra),
            )
            .await;
        // `Search` reports the stored VERSION of the reference, so its record is found by
        // the versioned ARN the listing reports beside the ARN the create answered.
        let arn = str_field(
            &listed_reference(&emulator, PRIVATE_HUB, "searched-ref", case).await,
            "HubContentArn",
        );
        assert_eq!(
            str_field(&created, "HubContentArn"),
            reference_content_arn(PRIVATE_HUB, "searched-ref"),
            "case {case}: the created ARN names the reference content, got {created:?}"
        );

        let answered = emulator
            .ok("Search", &json!({ "Resource": "HubContent" }))
            .await;
        let record = answered
            .get("Results")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: expected a Results list, got {answered}"))
            .iter()
            .filter_map(|result| result.get("HubContent"))
            .find(|content| str_field(content, "HubContentArn") == arn)
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: Search must report {arn}, got {answered}"));

        assert_eq!(
            record
                .get("ReferenceMinVersion")
                .and_then(Value::as_str)
                .map(str::to_string),
            min_version.map(str::to_string),
            "case {case}: ReferenceMinVersion, got {record:?}"
        );
        let reported: Vec<(String, String)> = record
            .get("Tags")
            .and_then(Value::as_array)
            .map(|tags| {
                tags.iter()
                    .map(|tag| (str_field(tag, "Key"), str_field(tag, "Value")))
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case}: Search must report the stored tags, got {record:?}"
        );
    }
}

/// RULE: the reference's tags are the request's `Tags`, reachable through `ListTags` over
/// the ARN the create answered; and a reference the hub already holds at that version is
/// refused with `ResourceInUse` rather than overwritten.
#[tokio::test]
async fn tags_are_stored_and_a_second_identical_call_is_refused() {
    // Rows differ along the size and shape of the tag list: absent, one tag, several.
    let cases: [(&str, &[(&str, &str)]); 3] = [
        ("no-tags", &[]),
        ("one-tag", &[("team", "ml")]),
        ("many-tags", &[("team", "ml"), ("env", "test"), ("owner", "a")]),
    ];

    for (case, pairs) in cases {
        let emulator = emulator_with_hubs().await;
        let mut extra = json!({ "HubContentName": "tagged-ref" });
        if !pairs.is_empty() {
            extra["Tags"] = Value::Array(
                pairs
                    .iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            );
        }
        let body = reference_request(
            PRIVATE_HUB,
            &public_arn(PUBLIC_HUB, "alpha-model"),
            extra,
        );

        let created = emulator.ok("CreateHubContentReference", &body).await;
        let mut expected: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        expected.sort();
        // Tags belong to the hub CONTENT, so the tag set is reached by the ARN the create
        // answered — the content's own, carrying no version.
        let content_arn = str_field(&created, "HubContentArn");
        let mut reported = listed_tags(&emulator, &content_arn).await;
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {case}: ListTags must report the tags the reference was created with, \
             over {content_arn}"
        );
        // The ARN of one VERSION of that content is not a tag target: refused as a
        // malformed hub-content ARN rather than answered.
        let versioned = str_field(
            &listed_reference(&emulator, PRIVATE_HUB, "tagged-ref", case).await,
            "HubContentArn",
        );
        let (status, refused) = emulator
            .call("ListTags", &json!({ "ResourceArn": versioned.clone() }))
            .await;
        assert_eq!(
            status, 400,
            "case {case}: an ARN naming one version must be refused, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Invalid SageMaker Hub Content ARN provided",
            "case {case}: refusal message, got {refused:?}"
        );

        // The same call again collides with the record it wrote.
        let (status, refused) = emulator.call("CreateHubContentReference", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: a second identical call must be refused, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceInUse",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Hub content with version 1.10.0 already exists.",
            "case {case}: refusal message, got {refused:?}"
        );
        // And the hub still holds exactly the one reference.
        let rows = listed_references(&emulator, PRIVATE_HUB).await;
        assert_eq!(
            rows.len(),
            1,
            "case {case}: the refused call must add no record, got {rows:?}"
        );
    }
}

/// RULE: a `SageMakerPublicHubContentArn` naming a model of the hub Amazon Web Services
/// publishes resolves without anything of this account having stored it — the service
/// publishes the catalogue entry — so the reference is created, listed as an `Available`
/// `ModelReference` carrying the public source it points at, and tagged.
#[tokio::test]
async fn a_model_of_the_public_hub_resolves_with_nothing_seeded() {
    // Rows differ along the shape of the model id the catalogue publishes: ids under
    // several published namespaces, one carrying more segments than the three a published
    // id is formed of, and one whose namespace arrived in another case. None of them is
    // stored by anything.
    let cases: [(&str, &str); 5] = [
        ("autogluon", "autogluon-classification-ensemble"),
        ("xgboost", "xgboost-classification-model"),
        ("huggingface", "huggingface-text2text-flan-t5-base"),
        ("meta", "meta-textgeneration-llama-3-8b-instruct"),
        ("namespace-upper-case", "Pytorch-ic-resnet18"),
    ];

    for (case, model) in cases {
        let emulator = emulator_with_private_hub().await;
        let source = public_arn(PUBLIC_HUB, model);
        let name = format!("ref-to-{case}");

        let created = emulator
            .ok(
                "CreateHubContentReference",
                &reference_request(
                    PRIVATE_HUB,
                    &source,
                    json!({
                        "HubContentName": name.clone(),
                        "Tags": [{ "Key": "team", "Value": "ml" }],
                    }),
                ),
            )
            .await;
        assert_eq!(
            str_field(&created, "HubArn"),
            hub_arn(PRIVATE_HUB),
            "case {case}: HubArn must name the hub the reference was added to, got {created:?}"
        );
        assert_eq!(
            str_field(&created, "HubContentArn"),
            reference_content_arn(PRIVATE_HUB, &name),
            "case {case}: HubContentArn must name the reference content, got {created:?}"
        );

        // Read back over the wire: the listing reports the six members a `ModelReference`
        // summary carries.
        let row = listed_reference(&emulator, PRIVATE_HUB, &name, case).await;
        for (member, expected) in [
            ("HubContentName", name.clone()),
            (
                "HubContentArn",
                reference_arn(PRIVATE_HUB, &name, PUBLISHED_VERSION),
            ),
            ("HubContentStatus", "Available".to_string()),
            ("HubContentType", REFERENCE_TYPE.to_string()),
            ("HubContentVersion", PUBLISHED_VERSION.to_string()),
            (
                "SageMakerPublicHubContentArn",
                format!("{source}/{PUBLISHED_VERSION}"),
            ),
        ] {
            assert_eq!(
                str_field(&row, member),
                expected,
                "case {case}: listed {member}, got {row:?}"
            );
        }
        assert_eq!(
            listed_tags(&emulator, &str_field(&created, "HubContentArn")).await,
            vec![("team".to_string(), "ml".to_string())],
            "case {case}: ListTags must report the reference's tags over the content's \
             own ARN"
        );

        // The catalogue entry the reference resolved to is STORED state of the public hub,
        // not a value only this response knew: the same hub-content store every reader
        // walks holds it, under the `aws` account namespace the ARN pattern mandates.
        let store = emulator
            .engine
            .state::<ComAmazonawsSagemakerSagemakerState>();
        let store = store.lock();
        let published = store
            .hub_content_versions(PUBLIC_HUB, "Model", model)
            .first()
            .map(|content| (*content).clone())
            .unwrap_or_else(|| panic!("case {case}: the public hub must hold {model}"));
        assert_eq!(
            (published.version.as_str(), published.status.as_str()),
            (PUBLISHED_VERSION, "Available"),
            "case {case}: the published entry, got {published:?}"
        );
        assert_eq!(
            published.arn,
            format!(
                "arn:aws:sagemaker:{REGION}:aws:hub-content/{PUBLIC_HUB}/Model/{model}/\
                 {PUBLISHED_VERSION}"
            ),
            "case {case}: the published entry's ARN, got {published:?}"
        );
    }
}

/// RULE: a `SageMakerPublicHubContentArn` whose model the public catalogue does not
/// publish resolves to no content, so the call is refused with HTTP 400
/// `ValidationException` and the service's fixed source-ARN sentence — resolved BEFORE the
/// target hub, so a request naming neither a published source nor an existing hub is
/// refused for the source — and nothing is recorded: no reference, no catalogue entry and
/// no hub.
#[tokio::test]
async fn a_source_the_public_catalogue_does_not_publish_is_refused() {
    let emulator = emulator_with_private_hub().await;
    let missing_hub = "never-created-hub";
    let missing_hub_by_arn = hub_arn(missing_hub);
    // Rows differ along WHY the catalogue publishes no such model — a single character and
    // the longest id the pattern's `[a-zA-Z0-9](-*[a-zA-Z0-9]){0,63}` admits, a namespace
    // with no task or model name, a name under no published namespace, one whose first
    // segment merely begins like a published namespace, and ids whose TASK segment is not
    // one the catalogue publishes models for (a task it does not serve, a segment outside
    // the published set, and one that merely begins like a published task) — and, in the
    // last two rows, along whether the hub the request names exists at all, named by both
    // forms of the modelled `HubNameOrArn`, which is what makes the order of the two
    // preconditions observable.
    let longest = "a".repeat(64);
    let unpublished = "definitely-nonexistent-probe-model";
    let cases: Vec<(&str, String, &str)> = vec![
        ("single-character", PRIVATE_HUB.to_string(), "a"),
        ("longest-the-pattern-admits", PRIVATE_HUB.to_string(), longest.as_str()),
        ("namespace-alone", PRIVATE_HUB.to_string(), "autogluon"),
        (
            "namespace-and-task-only",
            PRIVATE_HUB.to_string(),
            "autogluon-classification",
        ),
        ("unpublished-namespace", PRIVATE_HUB.to_string(), unpublished),
        (
            "namespace-merely-starts-the-same",
            PRIVATE_HUB.to_string(),
            "metaphor-textgeneration-xl",
        ),
        (
            "task-the-catalogue-does-not-serve",
            PRIVATE_HUB.to_string(),
            "pytorch-handwriting-recognizer",
        ),
        (
            "task-not-in-the-published-set",
            PRIVATE_HUB.to_string(),
            "huggingface-storytelling-flan-xl",
        ),
        (
            "task-merely-starts-the-same",
            PRIVATE_HUB.to_string(),
            "pytorch-icicle-detector",
        ),
        ("hub-never-created-too", missing_hub.to_string(), unpublished),
        (
            "hub-never-created-named-by-arn",
            missing_hub_by_arn.clone(),
            unpublished,
        ),
    ];

    for (case, hub, model) in cases {
        let source = public_arn(PUBLIC_HUB, model);
        let (status, refused) = emulator
            .call(
                "CreateHubContentReference",
                &reference_request(&hub, &source, json!({ "HubContentName": "wanted-ref" })),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Requested source ARN does not exist.",
            "case {case}: refusal message, got {refused:?}"
        );
        assert!(
            listed_references(&emulator, PRIVATE_HUB).await.is_empty(),
            "case {case}: a refused call must record no reference, got {:?}",
            listed_references(&emulator, PRIVATE_HUB).await
        );
        // Nor is the unpublished model materialised into the catalogue: the hub-content
        // store holds no entry for it under the published hub.
        let store = emulator
            .engine
            .state::<ComAmazonawsSagemakerSagemakerState>();
        let held = store
            .lock()
            .hub_content_versions(PUBLIC_HUB, "Model", model)
            .len();
        assert_eq!(
            held, 0,
            "case {case}: the catalogue must publish no entry for {model}, got {held}"
        );
    }

    // The hub the last two rows named was not created as a side effect of refusing them.
    let (status, refused) = emulator
        .call("DescribeHub", &json!({ "HubName": missing_hub }))
        .await;
    assert_eq!(
        status, 400,
        "case hub-never-created-too: DescribeHub must still refuse, got {status} {refused}"
    );
    assert_eq!(
        message(&refused),
        format!("Hub with name {missing_hub} does not exist."),
        "case hub-never-created-too: DescribeHub refusal, got {refused:?}"
    );

    // The refusal is about the CATALOGUE, not the hub: the same hub takes a reference to a
    // model the catalogue does publish.
    let created = emulator
        .ok(
            "CreateHubContentReference",
            &reference_request(
                PRIVATE_HUB,
                &public_arn(PUBLIC_HUB, "autogluon-classification-ensemble"),
                json!({ "HubContentName": "wanted-ref" }),
            ),
        )
        .await;
    assert_eq!(
        str_field(&created, "HubContentArn"),
        reference_content_arn(PRIVATE_HUB, "wanted-ref"),
        "case published-control: the reference must be created, got {created:?}"
    );
}

/// RULE: a hub holds only the content a write of this service actually recorded, so a hub
/// whose reference attempts were all refused holds nothing and `DeleteHub` releases it with
/// HTTP 200 and an empty body.
#[tokio::test]
async fn a_hub_whose_references_were_refused_is_deletable() {
    // Rows differ along WHY the catalogue publishes no such source — an unpublished
    // namespace, an unpublished task, and a published namespace and task with no model name
    // — and along whether the request names the reference itself.
    let cases: [(&str, &str, Value); 3] = [
        (
            "unpublished-namespace",
            "definitely-nonexistent-probe-model",
            json!({ "HubContentName": "wanted-ref" }),
        ),
        (
            "unpublished-task",
            "pytorch-handwriting-recognizer",
            json!({}),
        ),
        (
            "no-model-name",
            "huggingface-text2text",
            json!({ "HubContentName": "wanted-ref", "MinVersion": "1.0.0" }),
        ),
    ];

    let emulator = emulator_with_private_hub().await;
    for (case, model, extra) in cases {
        let (status, refused) = emulator
            .call(
                "CreateHubContentReference",
                &reference_request(PRIVATE_HUB, &public_arn(PUBLIC_HUB, model), extra),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case}: error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Requested source ARN does not exist.",
            "case {case}: refusal message, got {refused:?}"
        );
    }

    // Nothing the refused calls named is keyed under the hub, by the hub's own listing…
    let listed = listed_references(&emulator, PRIVATE_HUB).await;
    assert!(
        listed.is_empty(),
        "the refused calls must leave the hub empty, got {listed:?}"
    );
    // …so the hub is not in use and the delete answers 200 with an empty body.
    let released = emulator
        .ok("DeleteHub", &json!({ "HubName": PRIVATE_HUB }))
        .await;
    assert!(
        released.is_null() || released.as_object().is_some_and(|body| body.is_empty()),
        "DeleteHub answers an empty body, got {released:?}"
    );
    let (status, described) = emulator
        .call("DescribeHub", &json!({ "HubName": PRIVATE_HUB }))
        .await;
    assert_eq!(
        status, 400,
        "the released hub must be gone, got {status} {described}"
    );
    assert_eq!(
        message(&described),
        format!("Hub with name {PRIVATE_HUB} does not exist."),
        "the released hub's describe refusal, got {described:?}"
    );
}

/// RULE: a reference to a model the public hub publishes resolves at the revision the
/// request ADDRESSES — the first released one when it states no `MinVersion`, and the floor
/// itself when it states a higher one — so the reference is created, read back and listed
/// at that revision whatever floor the request states.
#[tokio::test]
async fn a_public_reference_resolves_at_the_min_version_it_asks_for() {
    // Rows differ along where the floor cuts: absent, below, exactly at, just above, a
    // whole major above, and a floor whose dotted components order differently from its
    // text (`1.10.0` is ABOVE `1.9.0`).
    let cases: [(&str, Option<&str>, &str); 6] = [
        ("no-floor", None, PUBLISHED_VERSION),
        ("floor-below", Some("0.0.1"), PUBLISHED_VERSION),
        ("floor-at", Some(PUBLISHED_VERSION), PUBLISHED_VERSION),
        ("floor-just-above", Some("1.0.1"), "1.0.1"),
        ("floor-a-major-above", Some("2.0.0"), "2.0.0"),
        ("floor-ordered-by-components", Some("1.10.0"), "1.10.0"),
    ];

    for (case, floor, expected_version) in cases {
        let emulator = emulator_with_private_hub().await;
        let source = public_arn(PUBLIC_HUB, "autogluon-classification-ensemble");
        let mut extra = json!({ "HubContentName": "floored-ref" });
        if let Some(min) = floor {
            extra["MinVersion"] = json!(min);
        }
        let (status, body) = emulator
            .call(
                "CreateHubContentReference",
                &reference_request(PRIVATE_HUB, &source, extra),
            )
            .await;

        assert_eq!(
            status, 200,
            "case {case}: a reference to a published model must be created, got {status} {body}"
        );
        assert_eq!(
            str_field(&body, "HubContentArn"),
            reference_content_arn(PRIVATE_HUB, "floored-ref"),
            "case {case}: the ARN of the reference content, got {body:?}"
        );
        let row = listed_reference(&emulator, PRIVATE_HUB, "floored-ref", case).await;
        assert_eq!(
            str_field(&row, "HubContentVersion"),
            expected_version,
            "case {case}: the resolved version, got {row:?}"
        );
        assert_eq!(
            str_field(&row, "SageMakerPublicHubContentArn"),
            format!("{source}/{expected_version}"),
            "case {case}: the source the reference points at, got {row:?}"
        );
    }
}

/// RULE: tags belong to the hub CONTENT, so a hub-content ARN that names one VERSION of a
/// content, or that stops short of naming a content at all, is refused with HTTP 400
/// `ValidationException` and the service's malformed-ARN sentence, whichever tag operation
/// sent it.
#[tokio::test]
async fn a_hub_content_arn_the_tag_operations_cannot_use_is_refused() {
    let emulator = emulator_with_private_hub().await;
    let model = "autogluon-classification-ensemble";
    let source = public_arn(PUBLIC_HUB, model);
    emulator
        .ok(
            "CreateHubContentReference",
            &reference_request(
                PRIVATE_HUB,
                &source,
                json!({
                    "HubContentName": "tag-probe",
                    "Tags": [{ "Key": "team", "Value": "ml" }],
                }),
            ),
        )
        .await;
    let versioned = str_field(
        &listed_reference(&emulator, PRIVATE_HUB, "tag-probe", "tag-probe").await,
        "HubContentArn",
    );

    // Rows differ along HOW the ARN fails to name one content: it names one version of it
    // (the ARN the listing reports), it stops at the hub, it stops at the content type, or
    // it carries a further segment past the version.
    let cases: [(&str, String); 4] = [
        ("one-version", versioned.clone()),
        (
            "hub-only",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{PRIVATE_HUB}"),
        ),
        (
            "type-only",
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:hub-content/{PRIVATE_HUB}/{REFERENCE_TYPE}"),
        ),
        ("past-the-version", format!("{versioned}/extra")),
    ];

    for (case, arn) in cases {
        for (operation, body) in [
            ("ListTags", json!({ "ResourceArn": arn.clone() })),
            (
                "AddTags",
                json!({
                    "ResourceArn": arn.clone(),
                    "Tags": [{ "Key": "team", "Value": "ml" }],
                }),
            ),
            (
                "DeleteTags",
                json!({ "ResourceArn": arn.clone(), "TagKeys": ["team"] }),
            ),
        ] {
            let (status, refused) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}/{operation}: expected HTTP 400 for {arn}, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case}/{operation}: error code, got {refused:?}"
            );
            assert_eq!(
                message(&refused),
                "Invalid SageMaker Hub Content ARN provided",
                "case {case}/{operation}: refusal message, got {refused:?}"
            );
        }
    }

    // The content's own ARN still reports the tags, untouched by the refusals.
    assert_eq!(
        listed_tags(&emulator, &reference_content_arn(PRIVATE_HUB, "tag-probe")).await,
        vec![("team".to_string(), "ml".to_string())],
        "the content's own ARN must still report the reference's tags"
    );
}

/// RULE: the published catalogue is bounded like any other hub's contents, so a reference
/// that would publish an entry past that ceiling is refused with the modelled
/// `ResourceLimitExceeded` — while a reference to a model the catalogue already holds is
/// still created, because it publishes nothing.
#[tokio::test]
async fn the_published_catalogue_is_bounded() {
    let emulator = emulator_with_private_hub().await;
    // The catalogue is filled to its ceiling straight into the shared store, so the bound is
    // reached without the test making one call per entry.
    {
        let store = emulator
            .engine
            .state::<ComAmazonawsSagemakerSagemakerState>();
        let mut store = store.lock();
        for index in 0..state::HUB_CONTENT_QUOTA {
            let (key, content) = state::public_hub_publication(
                REGION,
                PUBLIC_HUB,
                &format!("huggingface-text2text-flan-t5-{index}"),
                None,
                SystemTime::UNIX_EPOCH,
            )
            .expect("the published hub publishes a model id of its own namespaces");
            store.hub_contents.insert(key, content);
        }
    }

    // A model the catalogue already holds publishes nothing, so the reference is created.
    let created = emulator
        .ok(
            "CreateHubContentReference",
            &reference_request(
                PRIVATE_HUB,
                &public_arn(PUBLIC_HUB, "huggingface-text2text-flan-t5-0"),
                json!({ "HubContentName": "held-ref" }),
            ),
        )
        .await;
    assert_eq!(
        str_field(&created, "HubContentArn"),
        reference_content_arn(PRIVATE_HUB, "held-ref"),
        "case already-published: the reference must be created, got {created:?}"
    );

    // A model it does not hold would publish one entry past the ceiling.
    let (status, refused) = emulator
        .call(
            "CreateHubContentReference",
            &reference_request(
                PRIVATE_HUB,
                &public_arn(PUBLIC_HUB, "xgboost-classification-beyond-the-ceiling"),
                json!({ "HubContentName": "beyond-ref" }),
            ),
        )
        .await;
    assert_eq!(
        status, 400,
        "case past-the-ceiling: expected HTTP 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceLimitExceeded",
        "case past-the-ceiling: error code, got {refused:?}"
    );
    assert_eq!(
        message(&refused),
        format!(
            "The service limit for hub contents in hub {PUBLIC_HUB} is {}, with current \
             utilization of {} and a request delta of 1.",
            state::HUB_CONTENT_QUOTA,
            state::HUB_CONTENT_QUOTA,
        ),
        "case past-the-ceiling: refusal message, got {refused:?}"
    );
    // The refused call recorded nothing: the hub holds only the reference that succeeded.
    let rows = listed_references(&emulator, PRIVATE_HUB).await;
    assert_eq!(
        rows.len(),
        1,
        "case past-the-ceiling: the refused call must record nothing, got {rows:?}"
    );
}

/// RULE: `DeleteHubContentReference` releases the `ModelReference` the request names —
/// every version of it, since the request names none — so the hub no longer lists or
/// describes it and the hub itself becomes deletable; a hub, a content or a content type
/// that is no reference of that name is refused with `ResourceNotFound`, and nothing is
/// released.
#[tokio::test]
async fn deleting_a_reference_releases_it_and_frees_the_hub() {
    // Rows differ along what the delete names: the reference itself, a name no content of
    // the hub carries, a `HubContentType` that is not a reference (the modelled enum's
    // other members), and a hub that was never created.
    let cases: [(&str, &str, &str, &str, Option<&str>); 6] = [
        ("the-reference", PRIVATE_HUB, REFERENCE_TYPE, "deleted-ref", None),
        (
            "unknown-name",
            PRIVATE_HUB,
            REFERENCE_TYPE,
            "no-such-ref",
            Some("Hub content with name no-such-ref does not exist."),
        ),
        (
            "not-a-reference-type",
            PRIVATE_HUB,
            "Model",
            "deleted-ref",
            Some("Hub content with name deleted-ref does not exist."),
        ),
        (
            "notebook-type",
            PRIVATE_HUB,
            "Notebook",
            "deleted-ref",
            Some("Hub content with name deleted-ref does not exist."),
        ),
        (
            "hub-never-created",
            "no-such-hub",
            REFERENCE_TYPE,
            "deleted-ref",
            Some("Hub with name no-such-hub does not exist."),
        ),
        ("the-reference-again", PRIVATE_HUB, REFERENCE_TYPE, "deleted-ref", None),
    ];

    for (case, hub, content_type, content_name, refusal) in cases {
        let emulator = emulator_with_private_hub().await;
        emulator
            .ok(
                "CreateHubContentReference",
                &reference_request(
                    PRIVATE_HUB,
                    &public_arn(PUBLIC_HUB, "autogluon-classification-ensemble"),
                    json!({ "HubContentName": "deleted-ref" }),
                ),
            )
            .await;

        let body = json!({
            "HubName": hub,
            "HubContentType": content_type,
            "HubContentName": content_name,
        });
        let (status, answered) = emulator.call("DeleteHubContentReference", &body).await;

        match refusal {
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case}: expected HTTP 400, got {status} {answered}"
                );
                assert_eq!(
                    error_code(&answered),
                    "ResourceNotFound",
                    "case {case}: error code, got {answered:?}"
                );
                assert_eq!(
                    message(&answered),
                    expected,
                    "case {case}: refusal message, got {answered:?}"
                );
                // A refused delete releases nothing: the reference is still listed.
                assert_eq!(
                    listed_references(&emulator, PRIVATE_HUB).await.len(),
                    1,
                    "case {case}: a refused delete must release nothing"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case}: expected HTTP 200, got {status} {answered}"
                );
                assert!(
                    listed_references(&emulator, PRIVATE_HUB).await.is_empty(),
                    "case {case}: the listing must no longer report the released reference"
                );
                // The describe refuses it, and the hub that held it is now deletable.
                let (described_status, described) = emulator
                    .call(
                        "DescribeHubContent",
                        &json!({
                            "HubName": PRIVATE_HUB,
                            "HubContentType": REFERENCE_TYPE,
                            "HubContentName": "deleted-ref",
                        }),
                    )
                    .await;
                assert_eq!(
                    described_status, 400,
                    "case {case}: a released reference must not describe, got {described}"
                );
                assert_eq!(
                    error_code(&described),
                    "ResourceNotFound",
                    "case {case}: describe error code, got {described:?}"
                );
                let (hub_status, hub_body) = emulator
                    .call("DeleteHub", &json!({ "HubName": PRIVATE_HUB }))
                    .await;
                assert_eq!(
                    hub_status, 200,
                    "case {case}: the hub holds no content now, got {hub_status} {hub_body}"
                );
                // Deleting it a second time is refused: the record is gone, not emptied.
                let (again, refused) = emulator.call("DeleteHubContentReference", &body).await;
                assert_eq!(
                    again, 400,
                    "case {case}: a second delete must be refused, got {again} {refused}"
                );
            }
        }
    }
}
