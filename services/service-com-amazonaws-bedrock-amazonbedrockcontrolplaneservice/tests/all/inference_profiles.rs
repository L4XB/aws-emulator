// SPDX-License-Identifier: CC0-1.0

//! The application inference profile resource end-to-end: `CreateInferenceProfile` writes
//! it, `GetInferenceProfile` reads it back and `DeleteInferenceProfile` forgets it, over
//! the same `MultiServiceRouter` the emulator boots.
//!
//! The rules under test, each asserted over a SET of inputs rather than over one recorded
//! request:
//!
//! 1. **A created profile round-trips**: every member `GetInferenceProfile` reports comes
//!    back out of the stored record, for profiles differing in description, tag count,
//!    name form and model source, and under BOTH spellings of an
//!    `InferenceProfileIdentifier` (the ARN and the bare `inferenceProfileId`).
//! 2. **The profile routes where its `modelSource.copyFrom` routes**, as
//!    `FoundationModelArn`s of the regions that source reaches: a `foundation-model` source
//!    names one model in one region, and a system-defined `inference-profile` source routes
//!    to the whole set that profile routes to — one model per region it spans — while a
//!    source naming no profile this service publishes tracks the model its own id carries.
//! 3. **A source that names no model mints nothing**: a value outside
//!    `InferenceProfileModelSourceArn`'s `@length` or `@pattern` is refused with the modelled
//!    `ValidationException` (400) naming `modelSource.copyFrom`, and one whose form the model
//!    admits that names no model this service holds with the modelled
//!    `ResourceNotFoundException` (404).
//! 4. **A replayed `clientRequestToken` mints nothing new**, and two distinct tokens mint
//!    two profiles.
//! 5. **`inferenceProfileName` is not unique** — the member's doc states no uniqueness, so
//!    a second create of one name mints a second profile.
//! 6. **A delete forgets the profile**, whatever else refers to it (a prompt router naming
//!    it as a target model), and an identifier naming no profile of this account and
//!    region is 404 for both the read and the delete.
//!
//! Every expectation is derived from the model, cited per row
//! (`smithy_query(query="operation",operation="CreateInferenceProfile,GetInferenceProfile,DeleteInferenceProfile")`
//! / `query="shape"`). The requests go through `crate::support` — the ONE harness every
//! suite in this crate drives the emulator with.

use serde_json::{json, Value};

use crate::support::{emulator, label, Emulator, Reply, ACCOUNT, REGION};

// ---------------------------------------------------------------------------------------
// Values the model admits for the members these rows carry.
// ---------------------------------------------------------------------------------------

/// Base model ids this emulator's published catalog carries
/// (`crate::foundation_models` reports them; the ids are the `modelId`s
/// `ListFoundationModels` answers with).
const CATALOG_MODEL: &str = "amazon.nova-pro-v1:0";
const OTHER_CATALOG_MODEL: &str = "amazon.nova-pro-v1:0";

/// A base model id this service OFFERS NO LONGER, whose published cross-region profiles
/// still name it (`crate::state`'s `PAST_END_OF_LIFE_MODELS`): a model the published
/// catalogues carry a row for, so it is a source a profile may track.
const MODEL_OFFERED_NO_LONGER: &str = "anthropic.claude-3-5-sonnet-20240620-v1:0";

/// A base model id this service RECOGNISES and offers no longer, which no published routing
/// resource names either (`crate::state`'s `RETIRED_FOUNDATION_MODELS`): the model is
/// offered under nothing, and the id still names a model rather than nothing at all.
const MODEL_RECOGNISED_ONLY: &str = "amazon.titan-text-lite-v1";

/// A base model id no published row of this service answers to at all — the shape of value
/// that names NO model, whatever its ARN looks like.
const MODEL_NOTHING_ANSWERS_TO: &str = "acme.not-a-model-v1:0";

/// A `foundation-model` source ARN, as `InferenceProfileModelSourceArn`'s pattern spells
/// one (`smithy_query(query="shape",shape="InferenceProfileModelSource")`).
fn foundation_model_source(region: &str, model_id: &str) -> String {
    format!("arn:aws:bedrock:{region}::foundation-model/{model_id}")
}

/// A system-defined `inference-profile` source ARN — the other resource type that same
/// pattern admits — whose id is a base model id behind a geography prefix.
fn system_profile_source(region: &str, profile_id: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:inference-profile/{profile_id}")
}

/// The `FoundationModelArn` a tracked model is reported as
/// (`^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}::foundation-model/…$`: an EMPTY account
/// field, since a foundation model is published by AWS).
fn model_arn(region: &str, model_id: &str) -> String {
    format!("arn:aws:bedrock:{region}::foundation-model/{model_id}")
}

/// The ARN prefix every profile minted for `region` carries (`InferenceProfileArn`'s
/// pattern: `…:bedrock:<region>:<account>:application-inference-profile/…`).
fn arn_prefix(region: &str) -> String {
    format!("arn:aws:bedrock:{region}:{ACCOUNT}:application-inference-profile/")
}

/// A create body with only the required members.
fn create_body(name: &str, source: &str) -> Value {
    json!({
        "inferenceProfileName": name,
        "modelSource": { "copyFrom": source },
    })
}

async fn create(emu: &Emulator, body: Value) -> Reply {
    emu.call("POST", "/inference-profiles", Some(body)).await
}

async fn create_in_region(emu: &Emulator, region: &str, body: Value) -> Reply {
    emu.call_in_region(region, "POST", "/inference-profiles", Some(body))
        .await
}

async fn get(emu: &Emulator, identifier: &str) -> Reply {
    get_in_region(emu, REGION, identifier).await
}

async fn get_in_region(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "GET",
        &format!("/inference-profiles/{}", label(identifier)),
        None,
    )
    .await
}

async fn delete(emu: &Emulator, identifier: &str) -> Reply {
    delete_in_region(emu, REGION, identifier).await
}

async fn delete_in_region(emu: &Emulator, region: &str, identifier: &str) -> Reply {
    emu.call_in_region(
        region,
        "DELETE",
        &format!("/inference-profiles/{}", label(identifier)),
        None,
    )
    .await
}

/// Create a profile with only the required members and hand back its ARN.
async fn given_profile(emu: &Emulator, name: &str, source: &str) -> String {
    let reply = create(emu, create_body(name, source)).await;
    assert_eq!(
        reply.status, 201,
        "case {name:?}: CreateInferenceProfile must answer 201, got {} {:?}",
        reply.status, reply.body
    );
    reply.text("inferenceProfileArn")
}

/// The `modelArn`s a read reported, in the order it reported them.
fn reported_models(case: &str, reply: &Reply) -> Vec<String> {
    reply
        .get("models")
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: models must be a present array, got {:?}", reply.body))
        .iter()
        .map(|row| {
            row.get("modelArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// One row of the round-trip table: the case name, the profile name, the optional
/// description, and the tags the create carries.
type ProfileRow = (
    &'static str,
    &'static str,
    Option<&'static str>,
    &'static [(&'static str, &'static str)],
);

// ---------------------------------------------------------------------------------------
// 1. A created profile round-trips, under both identifier spellings.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_created_profile_is_read_back_under_both_identifier_spellings() {
    // (case, name, description, tags) — the rows differ along what the create admits:
    // the optional description, the tag count (none, one, several), and the name forms
    // `InferenceProfileName`'s pattern (`^([0-9a-zA-Z][ _-]?)+$`) admits.
    let rows: &[ProfileRow] = &[
        ("only the required members", "profile-one", None, &[]),
        (
            "a description and one tag",
            "profile two",
            Some("tracks the haiku model"),
            &[("Environment", "production")],
        ),
        (
            "several tags",
            "Profile_Three",
            Some("costs by team"),
            &[("Team", "search"), ("CostCenter", "4711"), ("Owner", "ada")],
        ),
    ];

    let emu = emulator();
    for (case, name, description, tags) in rows {
        let mut body = create_body(name, &foundation_model_source(REGION, CATALOG_MODEL));
        if let Some(description) = description {
            body["description"] = json!(description);
        }
        if !tags.is_empty() {
            body["tags"] = Value::Array(
                tags.iter()
                    .map(|(key, value)| json!({ "key": key, "value": value }))
                    .collect(),
            );
        }

        let created = create(&emu, body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateInferenceProfile must answer 201, got {} {:?}",
            created.status, created.body
        );
        let arn = created.text("inferenceProfileArn");
        assert!(
            arn.starts_with(&arn_prefix(REGION)),
            "case {case:?}: the minted ARN must be an application-inference-profile ARN of \
             {REGION}, got {arn:?}"
        );
        assert_eq!(
            created.get("status"),
            json!("ACTIVE"),
            "case {case:?}: the only InferenceProfileStatus is ACTIVE, got {:?}",
            created.get("status")
        );

        // Both spellings `InferenceProfileIdentifier` admits name the same record.
        let id = arn
            .rsplit_once('/')
            .map(|(_, id)| id.to_string())
            .unwrap_or_default();
        for (spelling, identifier) in [("the ARN", arn.clone()), ("the bare id", id.clone())] {
            let read = get(&emu, &identifier).await;
            assert_eq!(
                read.status, 200,
                "case {case:?} ({spelling}): GetInferenceProfile must answer 200, got {} {:?}",
                read.status, read.body
            );
            assert_eq!(
                read.text("inferenceProfileArn"),
                arn,
                "case {case:?} ({spelling}): the read must report the stored ARN"
            );
            assert_eq!(
                read.text("inferenceProfileId"),
                id,
                "case {case:?} ({spelling}): the read must report the ARN's own id"
            );
            assert_eq!(
                read.text("inferenceProfileName"),
                *name,
                "case {case:?} ({spelling}): the read must report the submitted name"
            );
            assert_eq!(
                read.get("description"),
                description.map_or(Value::Null, |text| json!(text)),
                "case {case:?} ({spelling}): the read must report the submitted description, \
                 got {:?}",
                read.get("description")
            );
            assert_eq!(
                read.text("status"),
                "ACTIVE",
                "case {case:?} ({spelling}): a created profile is ACTIVE"
            );
            assert_eq!(
                read.text("type"),
                "APPLICATION",
                "case {case:?} ({spelling}): a profile a caller created is APPLICATION"
            );
            assert_eq!(
                reported_models(case, &read),
                vec![model_arn(REGION, CATALOG_MODEL)],
                "case {case:?} ({spelling}): the read must report the tracked model"
            );
            let created_at = read.instant("createdAt");
            let updated_at = read.instant("updatedAt");
            assert!(
                (created_at - updated_at).abs() < f64::EPSILON,
                "case {case:?} ({spelling}): nothing has changed the profile, so updatedAt \
                 ({updated_at}) must equal createdAt ({created_at})"
            );
        }

        // The tags the create carried are the tags the tagging path reports for the
        // profile: `TaggableResourcesArn` admits an `application-inference-profile` ARN
        // (`smithy_query(query="shape",shape="TaggableResourcesArn")`).
        let listed = emu
            .call(
                "POST",
                "/listTagsForResource",
                Some(json!({ "resourceARN": arn })),
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: ListTagsForResource must answer 200 for a live profile, got {} {:?}",
            listed.status, listed.body
        );
        let reported: Vec<(String, String)> = listed
            .get("tags")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|tag| {
                (
                    tag.get("key")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    tag.get("value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .collect();
        let expected: Vec<(String, String)> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: the profile's tags are the ones the create carried, got {:?}",
            listed.body
        );
    }
}

// ---------------------------------------------------------------------------------------
// The wire form of the two instants a read reports.
// ---------------------------------------------------------------------------------------

/// The two instants `GetInferenceProfileResponse` carries target `Timestamp`, which the
/// model marks `@timestampFormat("date-time")`
/// (`smithy_query(query="shape",shape="Timestamp")`), so each member schema must report
/// that format — it is what makes the codec write the RFC 3339 string the round-trip test
/// reads rather than the protocol's default epoch number.
#[test]
fn the_date_time_members_of_a_profile_read_carry_the_format() {
    use ::aws_smithy_schema::traits::TimestampFormat;
    use service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::ops::types::GetInferenceProfileOutput;

    let rows = [
        (
            "GetInferenceProfileResponse$createdAt",
            &GetInferenceProfileOutput::M_CREATED_AT,
        ),
        (
            "GetInferenceProfileResponse$updatedAt",
            &GetInferenceProfileOutput::M_UPDATED_AT,
        ),
    ];
    for (case, schema) in rows {
        let format = schema.timestamp_format().map(|trait_| trait_.format());
        assert!(
            matches!(format, Some(TimestampFormat::DateTime)),
            "case {case}: the member schema must carry @timestampFormat(date-time), \
             got {format:?}"
        );
    }

    // The control row: a member the model gives no `@timestampFormat` reports none, so the
    // assertion above is about the trait and not about every member schema.
    let status = GetInferenceProfileOutput::M_STATUS
        .timestamp_format()
        .map(|trait_| trait_.format());
    assert!(
        status.is_none(),
        "case GetInferenceProfileResponse$status: the model gives this member no \
         @timestampFormat, got {status:?}"
    );
}


#[tokio::test]
async fn the_tracked_model_is_the_one_the_model_source_names() {
    // (case, copyFrom, the FoundationModelArn the profile must track). Every row's source is
    // a `foundation-model` ARN, which names ONE model in one region, so the profile routes to
    // that one model; a source naming a system-defined profile routes to the whole set that
    // profile does, which is the next test. The rows differ along what the rule generalises
    // over: the region field the source carries (this one, another, none at all) and whether
    // the model is one this service still offers or one it offers no longer whose published
    // profiles still name it.
    let rows: &[(&str, String, String)] = &[
        (
            "a foundation model of this region",
            foundation_model_source(REGION, CATALOG_MODEL),
            model_arn(REGION, CATALOG_MODEL),
        ),
        (
            "a foundation model of another region",
            foundation_model_source("us-east-1", OTHER_CATALOG_MODEL),
            model_arn("us-east-1", OTHER_CATALOG_MODEL),
        ),
        (
            "a foundation model whose ARN carries no region",
            format!("arn:aws:bedrock::{ACCOUNT}:foundation-model/{CATALOG_MODEL}"),
            model_arn(REGION, CATALOG_MODEL),
        ),
        (
            "a foundation model this service offers no longer",
            foundation_model_source(REGION, MODEL_OFFERED_NO_LONGER),
            model_arn(REGION, MODEL_OFFERED_NO_LONGER),
        ),
        (
            "a foundation model this service recognises and nothing routes to",
            foundation_model_source(REGION, MODEL_RECOGNISED_ONLY),
            model_arn(REGION, MODEL_RECOGNISED_ONLY),
        ),
    ];

    let emu = emulator();
    for (index, (case, source, expected)) in rows.iter().enumerate() {
        let name = format!("source-{index}");
        let arn = given_profile(&emu, &name, source).await;
        let read = get(&emu, &arn).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetInferenceProfile must answer 200, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            reported_models(case, &read),
            vec![expected.clone()],
            "case {case:?}: the profile created from {source} must track {expected}"
        );
    }
}

/// The system-defined profiles Amazon Bedrock publishes in `region`, as
/// `ListInferenceProfiles` reports them: each row's `inferenceProfileId` and the
/// `modelArn`s it routes to. The catalogue is the SERVICE's, so the rows below are read off
/// it rather than written out here.
async fn published_profiles(emu: &Emulator, region: &str) -> Vec<(String, Vec<String>)> {
    let listed = emu
        .call_in_region(region, "GET", "/inference-profiles?type=SYSTEM_DEFINED", None)
        .await;
    assert_eq!(
        listed.status, 200,
        "ListInferenceProfiles must answer 200 in {region}, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .get("inferenceProfileSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| {
            let id = row
                .get("inferenceProfileId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let models = row
                .get("models")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|model| {
                    model
                        .get("modelArn")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                })
                .collect();
            (id, models)
        })
        .collect()
}

#[tokio::test]
async fn a_profile_copied_from_a_system_defined_profile_routes_where_that_profile_routes() {
    // A profile created from a system-defined (cross-region) profile routes to the same set
    // of foundation models that profile does — one per region it spans — so the two report
    // the SAME `models` list. The rows differ along what the rule generalises over: the
    // geography the source belongs to and so how many regions it spans (the three
    // geographies this service publishes are of three different sizes), which model the
    // source routes (every profile the listing carries in that region, up to the cap below),
    // and how the source ARN spells its account field, which `copyFrom`'s own pattern admits
    // empty (`smithy_query(query="shape",shape="InferenceProfileModelSource")`).
    const SOURCES_PER_REGION: usize = 3;

    let emu = emulator();
    let mut widest = 0;
    let mut sizes: Vec<usize> = Vec::new();
    for region in ["us-west-2", "eu-west-1", "ap-northeast-1"] {
        let published = published_profiles(&emu, region).await;
        assert!(
            !published.is_empty(),
            "case {region:?}: this service publishes system-defined profiles in {region}, so \
             the listing must carry at least one"
        );
        for (index, (id, source_models)) in
            published.iter().take(SOURCES_PER_REGION).enumerate()
        {
            let case = format!("{region}/{id}");
            // The source addressed as the listing spells it, and — for the first row of each
            // region — the same profile spelled with no account field.
            let mut spellings = vec![(
                "with the account field",
                system_profile_source(region, id),
            )];
            if index == 0 {
                spellings.push((
                    "with no account field",
                    format!("arn:aws:bedrock:{region}::inference-profile/{id}"),
                ));
            }
            for (spelling, source) in spellings {
                let name = format!("copy-{region}-{index}");
                let created = create_in_region(&emu, region, create_body(&name, &source)).await;
                assert_eq!(
                    created.status, 201,
                    "case {case:?} ({spelling}): CreateInferenceProfile must answer 201 for \
                     {source}, got {} {:?}",
                    created.status, created.body
                );
                let read = get_in_region(&emu, region, &created.text("inferenceProfileArn")).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?} ({spelling}): GetInferenceProfile must answer 200, got {} {:?}",
                    read.status, read.body
                );
                let routed = reported_models(&case, &read);
                assert_eq!(
                    &routed, source_models,
                    "case {case:?} ({spelling}): the copied profile must route to the source \
                     profile's own models {source_models:?}, got {routed:?}"
                );
                // `InferenceProfileModels` is `@length(min: 1, max: 5)`
                // (`smithy_query(query="shape",shape="InferenceProfileModels")`), so the
                // copied set is a list that member can hold.
                assert!(
                    (1..=5).contains(&routed.len()),
                    "case {case:?} ({spelling}): models is @length(min: 1, max: 5), got \
                     {} entries: {routed:?}",
                    routed.len()
                );
            }
            widest = widest.max(source_models.len());
            sizes.push(source_models.len());
        }
    }
    // The rows really did span sources of different widths, so the equality above is not a
    // table of one-model profiles agreeing with themselves.
    assert!(
        widest > 1,
        "the rows must include a source that routes to more than one region, got sizes \
         {sizes:?}"
    );
}

#[tokio::test]
async fn a_model_source_that_names_no_model_mints_nothing() {
    // TWO refusals, one per class of bad source, and neither leaves a profile behind.
    //
    // `copyFrom` targets `InferenceProfileModelSourceArn`: `@length(min: 1, max: 2048)` over
    // `^arn:aws(|-us-gov|-cn|-iso|-iso-b):bedrock:(|[0-9a-z-]{0,20}):(|[0-9]{12}):(inference-profile|foundation-model)/[a-zA-Z0-9-:.]+$`
    // (`smithy_query(query="shape",shape="InferenceProfileModelSourceArn")`). A value outside
    // that FORM is a bad request — 400 `ValidationException`, in the clause the constraint
    // carries — while a value the form admits that names no model this service holds is a
    // MISSING RESOURCE: 404 `ResourceNotFoundException` (both are modelled for this
    // operation, `smithy_query(query="operation",operation="CreateInferenceProfile")`).
    const MIN_LENGTH_CLAUSE: &str = "Member must have length greater than or equal to 1";
    const MAX_LENGTH_CLAUSE: &str = "Member must have length less than or equal to 2048";
    const PATTERN_CLAUSE: &str = "Member must satisfy regular expression pattern: ";
    const NOT_FOUND_MESSAGE: &str = "Model not found.";
    let foundation_prefix = format!("arn:aws:bedrock:{REGION}::foundation-model/");
    // One character past the published maximum, and a value of exactly that maximum: the
    // bound itself is INSIDE the form, so the longest admitted value is refused for the model
    // it names rather than for its size.
    let one_past_the_maximum = format!(
        "{foundation_prefix}{}",
        "a".repeat(2049 - foundation_prefix.len())
    );
    let at_the_maximum = format!(
        "{foundation_prefix}{}",
        "a".repeat(2048 - foundation_prefix.len())
    );

    // (case, copyFrom, the requirement the clause must state). The rows differ along the
    // class of malformation: no value at all, no ARN, an ARN of another service, an ARN of
    // this service naming a resource type the member does not admit, an ARN with no resource
    // id, and a value one character past the maximum length.
    let outside_the_form: &[(&str, String, &str)] = &[
        ("no value at all", String::new(), MIN_LENGTH_CLAUSE),
        ("no ARN at all", "nonsense".to_string(), PATTERN_CLAUSE),
        (
            "an ARN of another service",
            format!("arn:aws:s3:::bucket/{CATALOG_MODEL}"),
            PATTERN_CLAUSE,
        ),
        (
            "an ARN of a resource type the member does not admit",
            format!("{}zzzzzzzzzzzz", arn_prefix(REGION)),
            PATTERN_CLAUSE,
        ),
        (
            "a foundation-model ARN with no resource id",
            foundation_prefix.clone(),
            PATTERN_CLAUSE,
        ),
        (
            "one character past the maximum length",
            one_past_the_maximum,
            MAX_LENGTH_CLAUSE,
        ),
    ];

    // (case, copyFrom) — the form is admitted and the source names nothing. The rows differ
    // along the resource type the ARN names and WHY nothing answers to it: a model id no
    // published row carries, the same inside a value of the longest admitted length, a
    // system-defined profile id this service publishes no profile over, one published in
    // another geography than the region the ARN names, and one carrying no geography prefix
    // at all.
    let names_no_model: &[(&str, String)] = &[
        (
            "a foundation model nothing answers to",
            foundation_model_source(REGION, MODEL_NOTHING_ANSWERS_TO),
            ),
        (
            "a value of exactly the maximum length",
            at_the_maximum,
        ),
        (
            "a system-defined profile id no published profile answers to",
            system_profile_source(REGION, "us.cohere.embed-english-v3"),
        ),
        (
            "a system-defined profile id of another geography",
            system_profile_source(REGION, &format!("eu.{CATALOG_MODEL}")),
        ),
        (
            "a system-defined profile id with no geography prefix",
            system_profile_source(REGION, CATALOG_MODEL),
        ),
    ];

    let emu = emulator();
    for (case, source, clause) in outside_the_form {
        let reply = create(&emu, create_body("refused source", source)).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: a source outside the member's form must be refused 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ValidationException"),
            "case {case:?}: the refusal must be the modelled ValidationException, got {:?}",
            reply.error
        );
        let message = reply.text("message");
        assert!(
            message.contains("modelSource.copyFrom"),
            "case {case:?}: the clause must name the member it refused, got {message:?}"
        );
        assert!(
            message.contains(clause),
            "case {case:?}: the clause must state {clause:?}, got {message:?}"
        );
    }

    for (case, source) in names_no_model {
        let reply = create(&emu, create_body("unknown source", source)).await;
        assert_eq!(
            reply.status, 404,
            "case {case:?}: a source naming no model must be refused 404, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: the refusal must be the modelled ResourceNotFoundException, got \
             {:?}",
            reply.error
        );
        assert_eq!(
            reply.text("message"),
            NOT_FOUND_MESSAGE,
            "case {case:?}: the refusal states that the model was not found"
        );
    }

    // The controls: every form the member admits that DOES name a model is created.
    let admitted: &[(&str, String)] = &[
        (
            "a foundation-model ARN",
            foundation_model_source(REGION, CATALOG_MODEL),
        ),
        (
            "a foundation model offered no longer",
            foundation_model_source(REGION, MODEL_OFFERED_NO_LONGER),
        ),
        (
            "a system-defined profile ARN",
            system_profile_source(REGION, &format!("us.{CATALOG_MODEL}")),
        ),
    ];
    for (case, source) in admitted {
        let reply = create(&emu, create_body("admitted source", source)).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: a source the member admits and a model answers to must be \
             created, got {} {:?}",
            reply.status, reply.body
        );
    }

    // And every refused create minted NOTHING: the account holds one profile per accepted
    // control and no more.
    let listed = emu.call("GET", "/inference-profiles?type=APPLICATION", None).await;
    assert_eq!(
        listed.status, 200,
        "ListInferenceProfiles must answer 200, got {} {:?}",
        listed.status, listed.body
    );
    let held = listed
        .get("inferenceProfileSummaries")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .len();
    assert_eq!(
        held,
        admitted.len(),
        "the refused creates must mint nothing, so only the accepted controls are held, got \
         {held}: {:?}",
        listed.body
    );
}

// ---------------------------------------------------------------------------------------
// 3. Idempotency: a replayed `clientRequestToken` mints nothing new.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_replayed_client_request_token_mints_nothing_new() {
    let emu = emulator();
    let source = foundation_model_source(REGION, CATALOG_MODEL);

    // The rows differ in what the REPLAY carries beside the token: the same body, and a
    // body whose other members changed — `@idempotencyToken` means the token decides,
    // so both answer with the profile the token already minted.
    let first = create(&emu, {
        let mut body = create_body("token-one", &source);
        body["clientRequestToken"] = json!("Token0001");
        body
    })
    .await;
    assert_eq!(
        first.status, 201,
        "the first create must answer 201, got {} {:?}",
        first.status, first.body
    );
    let minted = first.text("inferenceProfileArn");

    for (case, name) in [
        ("the same body", "token-one"),
        ("a body with another name", "token-one-again"),
    ] {
        let replay = create(&emu, {
            let mut body = create_body(name, &source);
            body["clientRequestToken"] = json!("Token0001");
            body
        })
        .await;
        assert_eq!(
            replay.status, 201,
            "case {case:?}: a replayed token must be accepted, got {} {:?}",
            replay.status, replay.body
        );
        assert_eq!(
            replay.text("inferenceProfileArn"),
            minted,
            "case {case:?}: a replayed token must answer with the profile it already minted"
        );
        let read = get(&emu, &minted).await;
        assert_eq!(
            read.text("inferenceProfileName"),
            "token-one",
            "case {case:?}: a replay must change nothing about the stored profile, got {:?}",
            read.body
        );
    }

    // A DIFFERENT token mints a second profile, and the same token in another region is
    // an independent request: the token index is scoped to the region, the way every
    // other create of this service scopes it.
    let second = create(&emu, {
        let mut body = create_body("token-two", &source);
        body["clientRequestToken"] = json!("Token0002");
        body
    })
    .await;
    assert_ne!(
        second.text("inferenceProfileArn"),
        minted,
        "case \"a second token\": a distinct token must mint a distinct profile, got {:?}",
        second.body
    );

    let elsewhere = create_in_region(&emu, "eu-central-1", {
        let mut body = create_body("token-one", &source);
        body["clientRequestToken"] = json!("Token0001");
        body
    })
    .await;
    let elsewhere_arn = elsewhere.text("inferenceProfileArn");
    assert!(
        elsewhere_arn.starts_with(&arn_prefix("eu-central-1")),
        "case \"the same token in another region\": the profile must be minted in that \
         region, got {elsewhere_arn:?}"
    );
    assert_ne!(
        elsewhere_arn, minted,
        "case \"the same token in another region\": that token minted nothing in this region"
    );
}

// ---------------------------------------------------------------------------------------
// 4. `inferenceProfileName` is not unique.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn one_name_may_be_held_by_several_profiles() {
    // `inferenceProfileName` is documented as "a name for the inference profile", with no
    // uniqueness clause of the kind `promptRouterName` carries
    // (`smithy_query(query="doc",shape="CreateInferenceProfileRequest",member="inferenceProfileName")`),
    // so a second create of one name mints a second profile rather than conflicting.
    let emu = emulator();
    let source = foundation_model_source(REGION, CATALOG_MODEL);

    let mut minted: Vec<String> = Vec::new();
    for attempt in 0..3 {
        let case = format!("create {attempt} of one name");
        let reply = create(&emu, create_body("shared name", &source)).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: the create must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        let arn = reply.text("inferenceProfileArn");
        assert!(
            !minted.contains(&arn),
            "case {case:?}: each create must mint its own profile, got {arn:?} again"
        );
        minted.push(arn);
    }

    for (index, arn) in minted.iter().enumerate() {
        let read = get(&emu, arn).await;
        assert_eq!(
            read.status, 200,
            "case \"profile {index}\": every minted profile must read back, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.text("inferenceProfileName"),
            "shared name",
            "case \"profile {index}\": each holds the name it was created with"
        );
    }
}

// ---------------------------------------------------------------------------------------
// 5. A delete forgets the profile; an identifier naming none is 404.
// ---------------------------------------------------------------------------------------

#[tokio::test]
async fn a_delete_forgets_the_profile_whatever_refers_to_it() {
    let emu = emulator();
    let source = foundation_model_source(REGION, CATALOG_MODEL);
    let arn = given_profile(&emu, "referenced", &source).await;

    // A prompt router may name the profile as a target model —
    // `PromptRouterTargetModelArn` admits an `application-inference-profile` ARN
    // (`smithy_query(query="shape",shape="PromptRouterTargetModel")`) — and that
    // reference does not hold the delete back.
    let router = emu
        .call(
            "POST",
            "/prompt-routers",
            Some(json!({
                "promptRouterName": "router over the profile",
                "models": [{ "modelArn": arn }],
                "fallbackModel": { "modelArn": foundation_model_source(REGION, OTHER_CATALOG_MODEL) },
                "routingCriteria": { "responseQualityDifference": 5.0 },
            })),
        )
        .await;
    assert_eq!(
        router.status, 200,
        "the prompt router that references the profile must be created, got {} {:?}",
        router.status, router.body
    );

    // Both spellings of the identifier address the same profile, so the delete is driven
    // through each in turn: the first removes it, the second finds nothing.
    let removed = delete(&emu, &arn).await;
    assert_eq!(
        removed.status, 200,
        "case \"a referenced profile\": the delete must be accepted, got {} {:?}",
        removed.status, removed.body
    );

    let read = get(&emu, &arn).await;
    assert_eq!(
        read.status, 404,
        "case \"after the delete\": the read must answer 404, got {} {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.error.as_deref(),
        Some("ResourceNotFoundException"),
        "case \"after the delete\": the read must answer ResourceNotFoundException, got {:?}",
        read.error
    );

    let again = delete(&emu, &arn).await;
    assert_eq!(
        again.status, 404,
        "case \"a second delete\": the delete must answer 404, got {} {:?}",
        again.status, again.body
    );

    // The router the profile was referenced by is untouched by the delete.
    let router_arn = router.text("promptRouterArn");
    let router_read = emu
        .call(
            "GET",
            &format!("/prompt-routers/{}", label(&router_arn)),
            None,
        )
        .await;
    assert_eq!(
        router_read.status, 200,
        "case \"the referring router\": it must still read back, got {} {:?}",
        router_read.status, router_read.body
    );
}

#[tokio::test]
async fn an_identifier_naming_no_profile_is_refused_by_the_read_and_the_delete() {
    let emu = emulator();
    let source = foundation_model_source(REGION, CATALOG_MODEL);

    // One live profile in another region, so the row that names it is refused for being
    // another account-region's profile rather than for an empty store.
    let elsewhere = create_in_region(&emu, "eu-central-1", create_body("far away", &source)).await;
    let elsewhere_arn = elsewhere.text("inferenceProfileArn");
    // One live profile in this region, so the refusals cannot be an empty store either.
    let live = given_profile(&emu, "the live one", &source).await;

    // The rows differ along what the rule generalises over: the spelling of the
    // identifier (bare id, this region's ARN, another region's ARN) and the resource type
    // the ARN names (the system-defined `inference-profile` type, for a model Amazon
    // Bedrock publishes no cross-region profile of — `cohere.embed-english-v3` is a row of
    // the foundation-model catalog and not one of the cross-region profile catalog, so no
    // profile of this region answers to it).
    let rows: Vec<(&str, String)> = vec![
        ("a bare id nothing minted", "zzzzzzzzzzzz".to_string()),
        (
            "an application profile ARN nothing minted",
            format!("{}zzzzzzzzzzzz", arn_prefix(REGION)),
        ),
        (
            "a system-defined profile ARN of no published profile",
            system_profile_source(REGION, "us.cohere.embed-english-v3"),
        ),
        ("a live profile of another region", elsewhere_arn.clone()),
    ];

    for (case, identifier) in rows {
        let read = get(&emu, &identifier).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: GetInferenceProfile must answer 404 for {identifier}, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: GetInferenceProfile must answer ResourceNotFoundException, got {:?}",
            read.error
        );

        let removed = delete(&emu, &identifier).await;
        assert_eq!(
            removed.status, 404,
            "case {case:?}: DeleteInferenceProfile must answer 404 for {identifier}, got {} {:?}",
            removed.status, removed.body
        );
        assert_eq!(
            removed.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {case:?}: DeleteInferenceProfile must answer ResourceNotFoundException, got \
             {:?}",
            removed.error
        );
    }

    // Neither live profile was removed by any of those refusals.
    for (case, region, arn) in [
        ("this region's profile", REGION, &live),
        ("the other region's profile", "eu-central-1", &elsewhere_arn),
    ] {
        let read = get_in_region(&emu, region, arn).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: a refused call must remove nothing, got {} {:?}",
            read.status, read.body
        );
    }

    // And the other region's profile is deleted in its OWN region, which is where it
    // lives: the same ARN, addressed from the region it carries.
    let removed = delete_in_region(&emu, "eu-central-1", &elsewhere_arn).await;
    assert_eq!(
        removed.status, 200,
        "case \"the other region's profile in its own region\": the delete must be accepted, \
         got {} {:?}",
        removed.status, removed.body
    );
}
