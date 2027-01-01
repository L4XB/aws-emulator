// SPDX-License-Identifier: CC0-1.0

//! The refusal an `Identifier` given in its JSON form carries when it names no identifier of
//! the resource type.
//!
//! The rule under test: "primary identifiers can be specified as a string or JSON"
//! (`smithy_query(query="doc",shape="GetResource",member="Identifier")`), and a JSON object
//! must name exactly the identifier the type's registry schema declares and nothing beside
//! it. One that names a property which identifies no resource of the type, names fewer or
//! more properties than the identifier is made of, or carries an extra key is refused with
//! `ValidationException` whose message is one fixed template:
//!
//! ```text
//! When specifying the identifier as JSON, you must specify exactly one identifier from
//! [[<pointers>]], and no additional properties can be specified
//! ```
//!
//! The pointer list is the per-type fill-in, taken from the type's registry schema; every
//! other word of it is fixed, the closing clause included — it is what states what is
//! disallowed. The list enumerates the forms the type accepts in one order: each set of its
//! `additionalIdentifiers` FIRST, then its `primaryIdentifier`, each set rendered as the
//! pointers that identifier is made of.
//!
//! The rows differ along what the rule generalises over: which type's identifier is named
//! (one made of a single property, one made of several, one with a secondary identifier
//! beside it), which operation the reference was handed to, and HOW the object fails to name
//! that identifier.

use serde_json::json;

use service_common::cfn_provisioning::{declares_handler, handler};

use super::emulator::{code, message, text, Emulator};
use super::unsupported_actions::assert_unsupported;

/// The action word `UpdateResource` performs, as a refusal of it names it.
const UPDATE_ACTION: &str = "UPDATE";
/// A type whose primary identifier is one property of its schema.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// A type whose primary identifier is a COMBINATION of two of them.
const LOG_STREAM: &str = "AWS::Logs::LogStream";

/// A type whose schema declares a SECONDARY identifier beside its primary one: a key pair is
/// addressed by the name the request supplied and by the id Amazon EC2 assigned.
const KEY_PAIR: &str = "AWS::EC2::KeyPair";

/// A second such type, whose secondary identifier is the NAME and whose primary one is the id
/// AWS AppConfig minted.
const APPLICATION: &str = "AWS::AppConfig::Application";

/// The error code such a refusal carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The template the refusal states, around the pointers of the identifier the type declares.
fn json_identifier_message(pointers: &str) -> String {
    json_identifier_groups(&[pointers])
}

/// The same template around SEVERAL identifier groups, each the pointers one identifier of the
/// type is made of — which is what a type declaring a secondary identifier beside its primary
/// one is refused with.
fn json_identifier_groups(groups: &[&str]) -> String {
    let listed: Vec<String> = groups.iter().map(|group| format!("[{group}]")).collect();
    format!(
        "When specifying the identifier as JSON, you must specify exactly one identifier \
         from [{}], and no additional properties can be specified",
        listed.join(", ")
    )
}

#[tokio::test]
async fn a_json_identifier_naming_no_identifier_of_the_type_is_refused_with_the_template() {
    let emulator = Emulator::with_cloudwatch_logs();
    let group = "addressed-group";
    emulator
        .provision(LOG_GROUP, &json!({ "LogGroupName": group }))
        .await;
    emulator
        .provision(
            LOG_STREAM,
            &json!({ "LogGroupName": group, "LogStreamName": "host-1" }),
        )
        .await;

    // The pointers each type's `primaryIdentifier` declares, which is the one part of the
    // template taken from the type.
    let group_pointers = "/properties/LogGroupName";
    let stream_pointers = "/properties/LogGroupName, /properties/LogStreamName";

    // (case, type, the reference, the pointers the refusal lists)
    let rows: Vec<(&str, &str, String, &str)> = vec![
        (
            "a property that identifies no resource of the type",
            LOG_GROUP,
            json!({ "RetentionInDays": 7 }).to_string(),
            group_pointers,
        ),
        (
            "the identifier and one property beside it",
            LOG_GROUP,
            json!({ "LogGroupName": group, "RetentionInDays": 7 }).to_string(),
            group_pointers,
        ),
        (
            "an object naming nothing at all",
            LOG_GROUP,
            json!({}).to_string(),
            group_pointers,
        ),
        (
            "one part of a combined identifier missing",
            LOG_STREAM,
            json!({ "LogGroupName": group }).to_string(),
            stream_pointers,
        ),
        (
            "both parts and an extra key",
            LOG_STREAM,
            json!({ "LogGroupName": group, "LogStreamName": "host-1", "Extra": "x" })
                .to_string(),
            stream_pointers,
        ),
    ];

    for (case, type_name, reference, pointers) in &rows {
        // Every operation that takes an `Identifier` reads it the same way, so the refusal is
        // the same whichever of them the reference was handed to — among the operations the
        // TYPE supports: an action whose handler the type's provider does not declare is
        // refused on that handler block before any identifier is read, which is the answer
        // such a row's update leg gets instead.
        let answers = [
            ("GetResource", emulator.get(type_name, reference).await),
            (
                "UpdateResource",
                emulator
                    .update(
                        type_name,
                        reference,
                        &json!([{ "op": "add", "path": "/RetentionInDays", "value": 7 }]),
                        None,
                    )
                    .await,
            ),
            (
                "DeleteResource",
                emulator.delete(type_name, reference).await,
            ),
        ];
        for (operation, (status, body)) in answers {
            if operation == "UpdateResource" && !declares_handler(type_name, handler::UPDATE) {
                let case = format!("{case} on {operation}");
                assert_unsupported(status, &body, type_name, UPDATE_ACTION, &case);
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} with body \
                 {body:?}"
            );
            assert!(
                code(&body).contains(VALIDATION_EXCEPTION),
                "case {case:?} on {operation}: expected {VALIDATION_EXCEPTION}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                json_identifier_message(pointers),
                "case {case:?} on {operation}: expected the whole template, got {:?}",
                message(&body)
            );
        }
    }

    // The control: an object that DOES name the type's identifier resolves the resource, so
    // each refusal above is about the object and not about the JSON form itself.
    for (case, type_name, reference, expected) in [
        (
            "the one property a single identifier is made of",
            LOG_GROUP,
            json!({ "LogGroupName": group }).to_string(),
            group.to_string(),
        ),
        (
            "the pointer spelling of that same property",
            LOG_GROUP,
            json!({ "/properties/LogGroupName": group }).to_string(),
            group.to_string(),
        ),
        (
            "both properties a combined identifier is made of",
            LOG_STREAM,
            json!({ "LogGroupName": group, "LogStreamName": "host-1" }).to_string(),
            format!("{group}|host-1"),
        ),
    ] {
        let (status, body) = emulator.get(type_name, &reference).await;
        assert_eq!(
            status, 200,
            "case {case:?}: an object naming the identifier must resolve, got {status} with \
             body {body:?}"
        );
        assert_eq!(
            body["ResourceDescription"]["Identifier"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the resource the object named, got {body:?}"
        );
    }
}

/// One case of the suite below: a reference naming no identifier of its type, and what the
/// refusal must list.
struct Row<'a> {
    /// What the case is about.
    case: &'a str,
    /// The emulator the type's owning service is mounted on.
    emulator: &'a Emulator,
    /// The type the reference was handed to.
    type_name: &'a str,
    /// The `Identifier` the request carries.
    reference: String,
    /// The pointer groups the refusal must list, in the order it lists them.
    groups: &'a [&'a str],
    /// The operations the type's provider publishes a handler for — an action a type declares
    /// no handler for is refused as unsupported before any reference is read, which
    /// `unsupported_actions` is the suite for.
    operations: &'a [&'a str],
}

#[tokio::test]
async fn the_group_list_names_the_secondary_identifiers_before_the_primary_one() {
    let ec2 = Emulator::with_ec2();
    let appconfig = Emulator::with_appconfig();
    let key_pair = ec2
        .provision(KEY_PAIR, &json!({ "KeyName": "grouped-key" }))
        .await;
    let key_pair_id = text(&ec2.properties(KEY_PAIR, &key_pair).await, "KeyPairId");
    let application = appconfig
        .provision(APPLICATION, &json!({ "Name": "grouped-application" }))
        .await;

    // The pointer groups each type declares, written as the refusal lists them: the sets of
    // its `additionalIdentifiers` first, then its `primaryIdentifier`. Catalog source: the
    // `primaryIdentifier` and `additionalIdentifiers` of each type's resource provider schema,
    // as CloudFormation publishes it (`DescribeType`) — a key pair is addressed by the id
    // Amazon EC2 assigned beside the name the request supplied, and an application by the name
    // AWS AppConfig holds it under beside the id it minted.
    let key_pair_groups = ["/properties/KeyPairId", "/properties/KeyName"];
    let application_groups = ["/properties/Name", "/properties/ApplicationId"];

    // (case, the emulator the type's owning service is mounted on, the type, the reference,
    // the groups the refusal lists, the operations the type's provider publishes a handler
    // for — an action a type declares no handler for is refused as unsupported before any
    // reference is read, which `unsupported_actions` is the suite for)
    let rows: Vec<Row<'_>> = vec![
        Row {
            case: "both identifiers of a key pair",
            emulator: &ec2,
            type_name: KEY_PAIR,
            reference: json!({ "KeyName": key_pair, "KeyPairId": key_pair_id }).to_string(),
            groups: &key_pair_groups,
            operations: &["GetResource", "DeleteResource"],
        },
        Row {
            case: "the same two with the members in the other order",
            emulator: &ec2,
            type_name: KEY_PAIR,
            reference: json!({ "KeyPairId": key_pair_id, "KeyName": key_pair }).to_string(),
            groups: &key_pair_groups,
            operations: &["GetResource", "DeleteResource"],
        },
        Row {
            case: "a property of a key pair that identifies no resource of the type",
            emulator: &ec2,
            type_name: KEY_PAIR,
            reference: json!({ "KeyFingerprint": "ab:cd" }).to_string(),
            groups: &key_pair_groups,
            operations: &["GetResource", "DeleteResource"],
        },
        Row {
            case: "both identifiers of an application",
            emulator: &appconfig,
            type_name: APPLICATION,
            reference: json!({ "Name": "grouped-application", "ApplicationId": application })
                .to_string(),
            groups: &application_groups,
            operations: &["GetResource", "UpdateResource", "DeleteResource"],
        },
        Row {
            case: "a property of an application that identifies no resource of the type",
            emulator: &appconfig,
            type_name: APPLICATION,
            reference: json!({ "Description": "not an identifier" }).to_string(),
            groups: &application_groups,
            operations: &["GetResource", "UpdateResource", "DeleteResource"],
        },
    ];

    for row in &rows {
        let Row {
            case,
            emulator,
            type_name,
            reference,
            groups,
            operations,
        } = row;
        // Every operation that takes an `Identifier` reads it the same way.
        for operation in *operations {
            let (status, body) = match *operation {
                "GetResource" => emulator.get(type_name, reference).await,
                "UpdateResource" => {
                    emulator
                        .update(
                            type_name,
                            reference,
                            &json!([{ "op": "add", "path": "/Tags", "value": [] }]),
                            None,
                        )
                        .await
                }
                other => {
                    assert_eq!(other, "DeleteResource", "case {case:?}: unknown operation");
                    emulator.delete(type_name, reference).await
                }
            };
            assert_eq!(
                status, 400,
                "case {case:?} on {operation}: expected HTTP 400, got {status} with body \
                 {body:?}"
            );
            assert!(
                code(&body).contains(VALIDATION_EXCEPTION),
                "case {case:?} on {operation}: expected {VALIDATION_EXCEPTION}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                json_identifier_groups(groups),
                "case {case:?} on {operation}: expected the groups as the secondary \
                 identifiers then the primary one, got {:?}",
                message(&body)
            );
        }
    }

    // The control: each identifier on its OWN names the resource, so the refusals above are
    // about naming two of them at once rather than about either form.
    for (case, emulator, type_name, reference, expected) in [
        (
            "a key pair by its primary identifier",
            &ec2,
            KEY_PAIR,
            json!({ "KeyName": key_pair }).to_string(),
            key_pair.clone(),
        ),
        (
            "a key pair by its secondary identifier",
            &ec2,
            KEY_PAIR,
            json!({ "KeyPairId": key_pair_id }).to_string(),
            key_pair.clone(),
        ),
        (
            "an application by its secondary identifier",
            &appconfig,
            APPLICATION,
            json!({ "Name": "grouped-application" }).to_string(),
            application.clone(),
        ),
    ] {
        let (status, body) = emulator.get(type_name, &reference).await;
        assert_eq!(
            status, 200,
            "case {case:?}: one identifier must resolve, got {status} with body {body:?}"
        );
        assert_eq!(
            body["ResourceDescription"]["Identifier"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the resource the object named, got {body:?}"
        );
    }
}
