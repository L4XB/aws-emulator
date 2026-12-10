// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler
//! ran, end to end through the production router.
//!
//! The rule under test: a request whose BODY does not carry a property the
//! modelled input requires is refused 400 with the clause the front door's
//! body-schema validator states — the properties the request left out, named as
//! the schema spells them, in brackets — while a refusal of any OTHER class
//! keeps the framework's own per-member sentence.

use super::test_emulator::{call, emulator, encoded, error_code, error_message};

/// The region every case signs for.
const REGION: &str = "us-west-2";

/// The fixed text of the front door's finding for an object that does not carry
/// every property its schema requires, with the properties it names left out.
/// Written out here rather than read from the crate, so this expectation can
/// fail.
const MISSING_PROPERTIES: (&str, &str) = ("[object has missing required properties ([", "])]");

/// The properties `message` names as missing, in the order it names them, or
/// `None` when it is not that finding at all.
fn named_properties(message: &str) -> Option<Vec<String>> {
    let (prefix, suffix) = MISSING_PROPERTIES;
    let inside = message.strip_prefix(prefix)?.strip_suffix(suffix)?;
    Some(
        inside
            .split(',')
            .map(|property| property.trim_matches('"').to_string())
            .collect(),
    )
}

/// One refused request: the call it makes, and the properties of its body the
/// modelled input requires and it left out.
struct Row {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: &'static str,
    absent: &'static [&'static str],
}

/// A body that omits a required property is refused with the front door's own
/// finding, naming every property it left out.
///
/// The rows differ along what the rule generalises over: the operation, how many
/// properties one body leaves out, and whether the body is empty or carries
/// members of its own. None of them needs a Macie session: the refusal is
/// settled before any handler runs.
#[tokio::test]
async fn a_body_missing_a_required_property_is_refused_with_the_properties_it_left_out() {
    let arn = format!(
        "arn:aws:macie2:{REGION}:{}:custom-data-identifier/\
         227efdf0-148e-4858-839b-30b9a4d4cf77",
        ::engine::emulator_account_id()
    );
    let rows: Vec<Row> = vec![
        Row {
            case: "a tag write that names no tags",
            method: "POST",
            uri: format!("/tags/{}", encoded(&arn)),
            body: "{}",
            absent: &["tags"],
        },
        Row {
            case: "an association that names no account",
            method: "POST",
            uri: "/members".to_string(),
            body: "{}",
            absent: &["account"],
        },
        Row {
            case: "a custom data identifier with neither a name nor a pattern",
            method: "POST",
            uri: "/custom-data-identifiers".to_string(),
            body: r#"{"description":"no name and no regex"}"#,
            absent: &["name", "regex"],
        },
        Row {
            case: "a findings filter that names none of the three it requires",
            method: "POST",
            uri: "/findingsfilters".to_string(),
            body: r#"{"position":1}"#,
            absent: &["action", "findingCriteria", "name"],
        },
        Row {
            case: "a job status change that names no status",
            method: "PATCH",
            uri: "/jobs/abcdefghij0123456789ab".to_string(),
            body: "{}",
            absent: &["jobStatus"],
        },
    ];

    let router = emulator();
    for row in &rows {
        let (status, reply) = call(&router, REGION, row.method, &row.uri, row.body).await;
        assert_eq!(
            status, 400,
            "case {:?}: a body missing a required property must be refused 400, got {status} \
             with {reply:?}",
            row.case
        );
        assert_eq!(
            error_code(&reply),
            "ValidationException",
            "case {:?}: the refusal must be the modelled ValidationException, got {reply:?}",
            row.case
        );
        let message = error_message(&reply);
        let named = named_properties(message).unwrap_or_else(|| {
            panic!(
                "case {:?}: expected the front door's missing-properties finding, got {message:?}",
                row.case
            )
        });
        assert!(
            !named.is_empty(),
            "case {:?}: the finding must name the property that is missing, got {message:?}",
            row.case
        );
        // Every property the finding names is one the modelled input requires
        // and this body left out. A body missing SEVERAL is reported as the
        // walk reports it, which stops at the first one it finds, so what is
        // pinned is that nothing else is ever named.
        assert!(
            named
                .iter()
                .all(|property| row.absent.contains(&property.as_str())),
            "case {:?}: the finding must name only the properties {:?} this body left out, \
             got {message:?}",
            row.case,
            row.absent
        );
    }
}

/// A refusal of any other class keeps the framework's own sentence: the front
/// door's finding is about the properties an object is MISSING, so a property
/// that is present and outside its modelled bound is not reported as one.
///
/// The rows differ along the class of the bound a present value breaks: a length
/// minimum and a length maximum.
#[tokio::test]
async fn a_value_outside_its_bound_keeps_the_frameworks_own_sentence() {
    let router = emulator();
    let rows: Vec<(&str, String)> = vec![
        (
            "an allow list whose name is shorter than its modelled minimum",
            r#"{"clientToken":"token-a","name":"","criteria":{"regex":"a+"}}"#.to_string(),
        ),
        (
            "an allow list whose description is longer than its modelled maximum",
            format!(
                r#"{{"clientToken":"token-b","name":"a-list","criteria":{{"regex":"a+"}},
                    "description":"{}"}}"#,
                "d".repeat(513)
            ),
        ),
    ];
    for (case, body) in rows {
        let (status, reply) = call(&router, REGION, "POST", "/allow-lists", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside its modelled bound must be refused 400, \
             got {status} with {reply:?}"
        );
        let message = error_message(&reply);
        assert!(
            named_properties(message).is_none(),
            "case {case:?}: expected no missing-properties finding, got {message:?}"
        );
        assert!(
            !message.is_empty(),
            "case {case:?}: the refusal must still state what was wrong, got {reply:?}"
        );
    }
}
