// SPDX-License-Identifier: CC0-1.0

//! The vocabulary S3 Control refuses a request VALUE in, driven end to end over
//! HTTP.
//!
//! The rule under test: the operations of this service declare no error shape at
//! all (`smithy_query(query="digest")`: `errors` is empty on each route below),
//! so a value the model does not admit is answered in this service's own
//! recorded S3-style `<Code>`/`<Message>` vocabulary — never in the request
//! boundary's `ValidationException`, whose code belongs to another protocol and
//! whose sentence names the member in another API's casing and echoes the value
//! the caller sent back to it. Three answers make up that vocabulary:
//!
//! * a tag set past its member's modelled maximum is `TooManyTags`, naming the
//!   limit;
//! * a `bucket` a listing is SCOPED by is resolved rather than shape-checked, so
//!   a name no bucket can carry answers the family's `NoSuchBucket` (404) with
//!   the name the request carried in `<BucketName>`;
//! * every other value reads the `InvalidRequest` sentence the addressed surface
//!   words such a request with — "Invalid Request" on the S3 Access Grants
//!   routes, "Request invalid" on the rest.
//!
//! One suite beside the table pins the same reading of a member whose rule the
//! model does not state at all: an `IAMRoleArn` is held to IAM's own rules for
//! the role it names, and a value that names no role IAM could hold is refused
//! `InvalidIamRole` with the role it named beside the message.
//!
//! The rows differ along what the rule generalises over: the operation and its
//! HTTP method, the surface the route belongs to, where the value travels (the
//! request document, a query parameter), which constraint it breaks (a pattern,
//! a length maximum, a length minimum, a collection maximum) and by how much.
//! Every row also pins what the answer must NOT be: the boundary's code, the
//! boundary's sentence, the member path and the value the request carried.
//!
//! The harness is the lifecycle suite's: the same router, request builder and
//! XML readers a client's request meets.

use crate::access_point_lifecycle::{xml_escape, Emulator, Reply, ACCOUNT, XMLNS};
use crate::storage_lens_configuration::tags_xml;

/// The wire `<Code>` and status this service refuses a request it will not carry
/// out with.
const INVALID_REQUEST: (u16, &str) = (400, "InvalidRequest");

/// The sentence most of this service words that refusal in, and the one the S3
/// Access Grants routes word it in. Both are written out here rather than
/// imported from the implementation, so this suite states the wording a client
/// reads independently of the code that builds it.
const REQUEST_INVALID: &str = "Request invalid";
const ACCESS_GRANTS_INVALID: &str = "Invalid Request";

/// The answer a tag set past the limit earns, and the modelled `TagList` maximum
/// it names (`smithy_query(query="shape", shape="TagList")`: len 0..50).
const TOO_MANY_TAGS: (u16, &str) = (400, "TooManyTags");
const MAX_TAGS: usize = 50;

/// The answer a bucket that is not there earns, and the member it names the
/// bucket in.
const NO_SUCH_BUCKET: (u16, &str) = (404, "NoSuchBucket");
const NO_SUCH_BUCKET_MESSAGE: &str = "The specified bucket does not exist";
const BUCKET_NAME_ELEMENT: &str = "BucketName";

/// `BucketName`'s modelled length bounds, which the scope rows drive one past at
/// each end (`smithy_query(query="operation", operation="ListAccessPoints")`:
/// `Bucket` targets `BucketName`, len 3..255).
const BUCKET_NAME_LEN: ::std::ops::RangeInclusive<usize> = 3..=255;

/// The code the request boundary answers a constraint violation with, and the
/// fixed words its sentence carries. Named so every row can state that this
/// service answers NEITHER.
const BOUNDARY_CODE: &str = "ValidationException";
const BOUNDARY_SENTENCE: &str = "validation error";

/// `n` tags whose keys are distinct, so a set of `n` really holds `n`.
fn tags(n: usize) -> Vec<(String, String)> {
    (0..n)
        .map(|index| (format!("key-{index:03}"), format!("value-{index:03}")))
        .collect()
}

/// A `CreateAccessPoint` document naming `bucket`, with `extra` spliced in after
/// it — the member whose value the row is about.
fn create_access_point_body(bucket: &str, extra: &str) -> String {
    format!(
        "<CreateAccessPointRequest xmlns=\"{XMLNS}\"><Bucket>{bucket}</Bucket>{extra}\
         </CreateAccessPointRequest>"
    )
}

/// A `CreateStorageLensGroup` document for a group named `name`, carrying
/// `tags`.
fn create_storage_lens_group_body(name: &str, tag_set: Option<&[(String, String)]>) -> String {
    format!(
        "<CreateStorageLensGroupRequest xmlns=\"{XMLNS}\"><StorageLensGroup>\
         <Name>{name}</Name><Filter><MatchAnyPrefix><Prefix>logs/</Prefix></MatchAnyPrefix>\
         </Filter></StorageLensGroup>{}</CreateStorageLensGroupRequest>",
        tags_xml(tag_set)
    )
}

/// A `CreateAccessGrantsLocation` document registering `scope` with `role`.
fn create_location_body(scope: &str, role: &str) -> String {
    format!(
        "<CreateAccessGrantsLocationRequest xmlns=\"{XMLNS}\"><LocationScope>{}\
         </LocationScope><IAMRoleArn>{}</IAMRoleArn></CreateAccessGrantsLocationRequest>",
        xml_escape(scope),
        xml_escape(role)
    )
}

/// An IAM role ARN exactly `length` characters long, in the form `IAMRoleArn`'s
/// modelled pattern fixes (`^arn:[^:]+:iam::\d{12}:role/`).
fn role_of_length(length: usize) -> String {
    let prefix = "arn:aws:iam::123456789012:role/";
    match length.checked_sub(prefix.len()) {
        Some(padding) => format!("{prefix}{}", "r".repeat(padding)),
        None => prefix[..length].to_string(),
    }
}

/// A bucket name exactly `length` characters long, so a row can name a bucket at
/// a length without the name carrying any other meaning.
fn bucket_of_length(length: usize) -> String {
    let stem = "scope-";
    match length.checked_sub(stem.len()) {
        Some(padding) => format!("{stem}{}", "b".repeat(padding)),
        None => stem[..length].to_string(),
    }
}

/// One row: a request carrying one value the model does not admit, and the
/// answer this service gives it.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: String,
    answer: (u16, &'static str),
    message: String,
    /// The value the request carried that the refusal was made over, which no
    /// answer of this service echoes — `None` for a row whose value is empty,
    /// which no sentence could echo.
    submitted: Option<String>,
    /// The member the refusal names the request's resource in, when its class
    /// carries one.
    named: Option<(&'static str, String)>,
}

/// Assert `reply` is the answer `row` states, and is in no part the boundary's.
fn assert_answered(row: &Row, reply: &Reply) {
    assert_eq!(
        (
            reply.status,
            reply.code().as_str(),
            reply.text("Message").as_deref().unwrap_or_default()
        ),
        (row.answer.0, row.answer.1, row.message.as_str()),
        "case {:?}: expected this service's own refusal, got {} with body {}",
        row.case,
        reply.status,
        reply.body
    );
    assert_eq!(
        row.named
            .as_ref()
            .and_then(|(element, _)| reply.text(element)),
        row.named.as_ref().map(|(_, value)| value.clone()),
        "case {:?}: expected the refusal to name the resource the request named, got body {}",
        row.case,
        reply.body
    );
    let message = reply.text("Message").unwrap_or_default();
    assert!(
        reply.code() != BOUNDARY_CODE && !message.contains(BOUNDARY_SENTENCE),
        "case {:?}: expected none of the boundary's vocabulary, got body {}",
        row.case,
        reply.body
    );
    if let Some(submitted) = row.submitted.as_deref() {
        assert!(
            !message.contains(submitted),
            "case {:?}: the sentence echoed the value the request carried, got body {}",
            row.case,
            reply.body
        );
    }
}

/// Every row of the table: one request per class of value this service will not
/// take.
fn rows() -> Vec<Row> {
    let overlong_bucket = bucket_of_length(*BUCKET_NAME_LEN.end() + 1);
    let short_bucket = bucket_of_length(*BUCKET_NAME_LEN.start() - 1);
    let overlong_role = role_of_length(2049);
    let bad_account = "abcdefghijkl".to_string();
    let bad_group_name = "not a group name!".to_string();
    let bad_application = "arn:aws:iam::123456789012:role/not-an-application".to_string();
    vec![
        Row {
            case: "a create naming the bucket's account in no account id's form",
            method: "PUT",
            uri: "/v20180820/accesspoint/reports-ap".to_string(),
            body: create_access_point_body(
                "reports",
                &format!("<BucketAccountId>{bad_account}</BucketAccountId>"),
            ),
            answer: INVALID_REQUEST,
            message: REQUEST_INVALID.to_string(),
            submitted: Some(bad_account),
            named: None,
        },
        Row {
            case: "a create naming a group in no group name's form",
            method: "POST",
            uri: "/v20180820/storagelensgroup".to_string(),
            body: create_storage_lens_group_body(&bad_group_name, None),
            answer: INVALID_REQUEST,
            message: REQUEST_INVALID.to_string(),
            submitted: Some(bad_group_name),
            named: None,
        },
        Row {
            case: "a create naming a group with no name at all",
            method: "POST",
            uri: "/v20180820/storagelensgroup".to_string(),
            body: create_storage_lens_group_body("", None),
            answer: INVALID_REQUEST,
            message: REQUEST_INVALID.to_string(),
            // The value is empty, so there is nothing a sentence could echo; the
            // row pins the answer to a length MINIMUM all the same.
            submitted: None,
            named: None,
        },
        Row {
            case: "a registration whose role ARN is one byte past the modelled maximum",
            method: "POST",
            uri: "/v20180820/accessgrantsinstance/location".to_string(),
            body: create_location_body("s3://reports", &overlong_role),
            answer: INVALID_REQUEST,
            message: ACCESS_GRANTS_INVALID.to_string(),
            submitted: Some(overlong_role),
            named: None,
        },
        Row {
            case: "a listing narrowed by an application ARN in no application's form",
            method: "GET",
            uri: format!("/v20180820/accessgrantsinstance/grants?application_arn={bad_application}"),
            body: String::new(),
            answer: INVALID_REQUEST,
            message: ACCESS_GRANTS_INVALID.to_string(),
            submitted: Some(bad_application),
            named: None,
        },
        Row {
            case: "a group create carrying one tag past the modelled maximum",
            method: "POST",
            uri: "/v20180820/storagelensgroup".to_string(),
            body: create_storage_lens_group_body("over-tagged", Some(&tags(MAX_TAGS + 1))),
            answer: TOO_MANY_TAGS,
            message: format!(
                "The number of tags exceeds the limit of {MAX_TAGS} tags. Remove some tags and \
                 try again."
            ),
            submitted: Some(format!("{} items", MAX_TAGS + 1)),
            named: None,
        },
        Row {
            case: "an access point create carrying far more tags than the modelled maximum",
            method: "PUT",
            uri: "/v20180820/accesspoint/over-tagged-ap".to_string(),
            body: create_access_point_body("reports", &tags_xml(Some(&tags(MAX_TAGS * 2)))),
            answer: TOO_MANY_TAGS,
            message: format!(
                "The number of tags exceeds the limit of {MAX_TAGS} tags. Remove some tags and \
                 try again."
            ),
            submitted: Some(format!("{} items", MAX_TAGS * 2)),
            named: None,
        },
        Row {
            case: "a listing scoped by a bucket name one past the modelled maximum",
            method: "GET",
            uri: format!("/v20180820/accesspoint?bucket={overlong_bucket}"),
            body: String::new(),
            answer: NO_SUCH_BUCKET,
            message: NO_SUCH_BUCKET_MESSAGE.to_string(),
            submitted: Some(overlong_bucket.clone()),
            named: Some((BUCKET_NAME_ELEMENT, overlong_bucket)),
        },
        Row {
            case: "a listing scoped by a bucket name one under the modelled minimum",
            method: "GET",
            uri: format!("/v20180820/accesspoint?bucket={short_bucket}"),
            body: String::new(),
            answer: NO_SUCH_BUCKET,
            message: NO_SUCH_BUCKET_MESSAGE.to_string(),
            submitted: Some(short_bucket.clone()),
            named: Some((BUCKET_NAME_ELEMENT, short_bucket)),
        },
        Row {
            case: "the directory listing scoped by a bucket name past the modelled maximum",
            method: "GET",
            uri: format!(
                "/v20180820/accesspointfordirectory?directoryBucket={}",
                bucket_of_length(*BUCKET_NAME_LEN.end() + 9)
            ),
            body: String::new(),
            answer: NO_SUCH_BUCKET,
            message: NO_SUCH_BUCKET_MESSAGE.to_string(),
            submitted: Some(bucket_of_length(*BUCKET_NAME_LEN.end() + 9)),
            named: Some((
                BUCKET_NAME_ELEMENT,
                bucket_of_length(*BUCKET_NAME_LEN.end() + 9),
            )),
        },
    ]
}

#[tokio::test]
async fn every_value_this_service_will_not_take_is_refused_in_its_own_vocabulary() {
    let emulator = Emulator::start();
    // The bucket the access point rows name, so no row is answered because the
    // bucket is missing: the value is refused ahead of anything being resolved.
    emulator.provision_bucket("the bucket the creates name", "reports");

    for row in rows() {
        let answered = emulator
            .call(row.method, &row.uri, ACCOUNT, &row.body)
            .await;
        assert_answered(&row, &answered);
    }
}

#[tokio::test]
async fn a_refused_value_leaves_the_resource_it_named_uncreated() {
    let emulator = Emulator::start();
    emulator.provision_bucket("the bucket the creates name", "reports");

    // One refused create per resource, read back through the operation that
    // reports it: a value this service will not take is refused before anything
    // is recorded, so the name the refused create used is still free.
    let refused_group = emulator
        .call(
            "POST",
            "/v20180820/storagelensgroup",
            ACCOUNT,
            &create_storage_lens_group_body("over-tagged", Some(&tags(MAX_TAGS + 1))),
        )
        .await;
    assert_eq!(
        (refused_group.status, refused_group.code().as_str()),
        TOO_MANY_TAGS,
        "expected the tag-limit refusal, got {} with body {}",
        refused_group.status,
        refused_group.body
    );
    let read_group = emulator
        .call("GET", "/v20180820/storagelensgroup/over-tagged", ACCOUNT, "")
        .await;
    assert_eq!(
        read_group.status, 404,
        "expected the refused create to have recorded no group, got {} with body {}",
        read_group.status, read_group.body
    );

    let refused_point = emulator
        .call(
            "PUT",
            "/v20180820/accesspoint/over-tagged-ap",
            ACCOUNT,
            &create_access_point_body("reports", &tags_xml(Some(&tags(MAX_TAGS + 1)))),
        )
        .await;
    assert_eq!(
        (refused_point.status, refused_point.code().as_str()),
        TOO_MANY_TAGS,
        "expected the tag-limit refusal, got {} with body {}",
        refused_point.status,
        refused_point.body
    );
    let read_point = emulator
        .call("GET", "/v20180820/accesspoint/over-tagged-ap", ACCOUNT, "")
        .await;
    assert_eq!(
        read_point.status, 404,
        "expected the refused create to have recorded no access point, got {} with body {}",
        read_point.status, read_point.body
    );

    // A tag set AT the maximum is taken, so the rows above are the bound being
    // enforced rather than tags being refused at all.
    let created = emulator
        .call(
            "PUT",
            "/v20180820/accesspoint/tagged-ap",
            ACCOUNT,
            &create_access_point_body("reports", &tags_xml(Some(&tags(MAX_TAGS)))),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected a tag set at the modelled maximum to be accepted, got {} with body {}",
        created.status, created.body
    );
}

#[tokio::test]
async fn a_role_arn_that_names_no_iam_role_is_refused_naming_the_role_it_named() {
    let emulator = Emulator::start();
    let created = emulator
        .call(
            "POST",
            "/v20180820/accessgrantsinstance",
            ACCOUNT,
            &format!("<CreateAccessGrantsInstanceRequest xmlns=\"{XMLNS}\"/>"),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected the account's Access Grants instance to be created, got {} with body {}",
        created.status, created.body
    );

    // `IAMRoleArn`'s modelled pattern fixes the head of the ARN and says nothing
    // about the resource it names, so the resource is held to IAM's own rules
    // for a role. The rows differ along what those rules bound: the role name's
    // length at IAM's maximum and past it, its character class, a role under a
    // path, and an ARN carrying no role name at all.
    let longest_name = role_of_length("arn:aws:iam::123456789012:role/".len() + 64);
    for (case, role, names_a_role) in [
        (
            "a role name at IAM's longest",
            longest_name.clone(),
            true,
        ),
        (
            "a role under a path",
            "arn:aws:iam::123456789012:role/service-role/reports-reader".to_string(),
            true,
        ),
        (
            "a role name one character past IAM's longest",
            role_of_length("arn:aws:iam::123456789012:role/".len() + 65),
            false,
        ),
        (
            "a role name as long as the member admits",
            role_of_length(2048),
            false,
        ),
        (
            "a role name outside IAM's character class",
            "arn:aws:iam::123456789012:role/reader&writer".to_string(),
            false,
        ),
        (
            "no role name at all",
            "arn:aws:iam::123456789012:role/".to_string(),
            false,
        ),
    ] {
        let answered = emulator
            .call(
                "POST",
                "/v20180820/accessgrantsinstance/location",
                ACCOUNT,
                &create_location_body(&format!("s3://bucket-{}", case.len()), &role),
            )
            .await;
        if names_a_role {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: expected the registration to be accepted, got {} with body {}",
                answered.status, answered.body
            );
            assert_eq!(
                answered.text("IAMRoleArn").as_deref(),
                Some(role.as_str()),
                "case {case:?}: expected the registration to report that role, got body {}",
                answered.body
            );
            continue;
        }
        assert_eq!(
            (
                answered.status,
                answered.code().as_str(),
                answered.text("Message").as_deref().unwrap_or_default(),
                answered.text("IamRoleArn").as_deref().unwrap_or_default(),
            ),
            (
                400,
                "InvalidIamRole",
                "The specified IAM Role is invalid",
                role.as_str()
            ),
            "case {case:?}: expected the invalid-role refusal naming that role, got {} with \
             body {}",
            answered.status,
            answered.body
        );
    }

    // The same reading of the same member on the UPDATE, over the registration
    // the first row made: a value that names no role replaces nothing.
    let registered = emulator
        .call(
            "POST",
            "/v20180820/accessgrantsinstance/location",
            ACCOUNT,
            &create_location_body("s3://registered-bucket", &longest_name),
        )
        .await;
    let id = registered
        .text("AccessGrantsLocationId")
        .expect("the registration reports its id");
    let refused = emulator
        .call(
            "PUT",
            &format!("/v20180820/accessgrantsinstance/location/{id}"),
            ACCOUNT,
            &format!(
                "<UpdateAccessGrantsLocationRequest xmlns=\"{XMLNS}\"><IAMRoleArn>\
                 arn:aws:iam::123456789012:role/</IAMRoleArn>\
                 </UpdateAccessGrantsLocationRequest>"
            ),
        )
        .await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (400, "InvalidIamRole"),
        "expected an update to a value naming no role to be refused, got {} with body {}",
        refused.status,
        refused.body
    );
    let read = emulator
        .call(
            "GET",
            &format!("/v20180820/accessgrantsinstance/location/{id}"),
            ACCOUNT,
            "",
        )
        .await;
    assert_eq!(
        read.text("IAMRoleArn").as_deref(),
        Some(longest_name.as_str()),
        "expected the refused update to leave the registered role alone, got body {}",
        read.body
    );
}

#[tokio::test]
async fn a_bucket_scope_within_the_modelled_bounds_still_resolves_the_bucket() {
    let emulator = Emulator::start();
    emulator.provision_bucket("a bucket an access point fronts", "reports");
    let created = emulator
        .call(
            "PUT",
            "/v20180820/accesspoint/reports-ap",
            ACCOUNT,
            &create_access_point_body("reports", ""),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "expected the access point to be created, got {} with body {}",
        created.status, created.body
    );

    // The scope rows above are the RESOLUTION answering for a name no bucket can
    // carry, not the scope being refused: a name the bounds admit still selects
    // that bucket's access points.
    for (case, bucket, length) in [
        ("the bucket an access point fronts", "reports".to_string(), 7usize),
        (
            "a held bucket named at the longest admitted length",
            bucket_of_length(*BUCKET_NAME_LEN.end()),
            *BUCKET_NAME_LEN.end(),
        ),
    ] {
        emulator.provision_bucket(case, &bucket);
        let listed = emulator
            .call(
                "GET",
                &format!("/v20180820/accesspoint?bucket={bucket}"),
                ACCOUNT,
                "",
            )
            .await;
        assert_eq!(
            listed.status, 200,
            "case {case:?} ({length} characters): expected the scoped listing to be served, got \
             {} with body {}",
            listed.status, listed.body
        );
        assert!(
            listed.text("Code").is_none(),
            "case {case:?} ({length} characters): expected no refusal beside the listing, got \
             body {}",
            listed.body
        );
    }
}
