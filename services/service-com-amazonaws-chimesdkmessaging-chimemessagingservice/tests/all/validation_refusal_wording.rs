// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW this service WORDS a request the boundary refused: which value a
//! constraint clause quotes, which member it is stated at, in what order it lists an
//! enumerated type's values, and what a pagination token nothing can be read out of is
//! refused with.
//!
//! RULES under test, each a property of the MODEL rather than of one request:
//!
//! * a clause that states a value states the value the REQUEST carried, whole — a long value
//!   is never elided into a prefix plus a byte-count marker, and a collection is never
//!   summarised as a count of its elements;
//! * a constraint broken by one ELEMENT of a list is stated AT THE LIST, quoting the whole
//!   collection that member held and nesting every constraint the element shape declares, so
//!   one offending element and two are ONE validation error about one member the model
//!   declares;
//! * one request breaking several constraints is counted and stated clause by clause;
//! * an enumerated type's value set is listed in the order the layer in front of this service
//!   walks its own table of the admissible values, which is neither the model's declaration
//!   order nor a sorted one;
//! * a value the boundary WITHHELD (a `@sensitive` member's) keeps a clause naming the member
//!   and the requirement alone;
//! * a `NextToken` nothing can be decoded out of at all is refused as a failed decode, and
//!   not as a decoded payload carrying no schema version, one whose version names an envelope
//!   this service never issues, or one it did not seal.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and each
//! table spans what its rule generalises over: the operation, the binding the member takes
//! (body member, nested structure member, query parameter), the element type of the
//! collection, and the way the value falls outside its declaration.

use serde_json::{json, Value};

// ONE bearer-aware harness and ONE percent-encoder per test binary: the suites in this
// crate's single test target share `channel_membership.rs`'s `Emulator` and
// `channel_messaging.rs`'s `@httpLabel` encoder rather than copying either.
use crate::channel_membership::{Emulator, APP_INSTANCE, CREATOR};
use crate::channel_messaging::encode;

/// The error shape, and the `__type`, a boundary constraint refusal names.
const BOUNDARY_REFUSAL: &str = "ValidationException";

/// The expression the API publishes for `com.amazonaws.chimesdkmessaging#ChimeArn`, the shape
/// every ARN member of this model targets: the model's own text without the `^`/`$` pair that
/// turns Smithy's find into a whole-value match.
///
/// Source: `smithy_query(query="shape", shape="ChimeArn",
/// model_path="services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/\
/// smithy-model/com-amazonaws-chimesdkmessaging-chimemessagingservice.json")`.
const PUBLISHED_CHIME_ARN_PATTERN: &str =
    r"arn:[a-z0-9-\.]{1,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[a-z0-9-\.]{0,63}:[^/].{0,1023}";

/// `MemberArns`' declared maximum — the largest number of ARNs one membership write names
/// (`smithy_query(query="shape", shape="MemberArns")`: `length 1..100`).
const MEMBER_ARNS_MAX: usize = 100;

/// `SearchFieldValue`'s declared maximum (`smithy_query(query="shape",
/// shape="SearchFieldValues")`: the element carries `length 1..512`).
const SEARCH_FIELD_VALUE_MAX: usize = 512;

/// `TagKey`'s declared maximum (`smithy_query(query="shape", shape="TagKeyList")`: the element
/// carries `length 1..128`).
const TAG_KEY_MAX: usize = 128;

/// `NextToken`'s declared maximum (`smithy_query(query="shape", shape="NextToken")`:
/// `length 0..2048`, and `@sensitive`).
const NEXT_TOKEN_MAX: usize = 2048;

/// The `message` a boundary refusal carries: the framework's own `ValidationException` names
/// the member `message`, where a modelled error shape of this service names it `Message`.
fn refusal_message(reply: &crate::channel_membership::Reply) -> &str {
    reply
        .body
        .get("message")
        .or_else(|| reply.body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The framework envelope over ONE clause.
fn one_violation(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause stated at a member whose value the refusal QUOTES.
fn quoted_clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The clause stated at a member whose value the refusal WITHHOLDS.
fn withheld_clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement a `@length` MAXIMUM states.
fn max_length(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The requirement a `@length` MINIMUM states.
fn min_length(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The requirement a nested ELEMENT set states: every constraint the element shape declares,
/// in the order AWS's element clauses state them.
fn element_set(requirements: &[String]) -> String {
    format!(
        "Member must satisfy constraint: [{}]",
        requirements.join(", ")
    )
}

/// The presence requirement an element of a collection that is not `@sparse` carries.
fn presence() -> String {
    "Member must not be null".to_string()
}

/// The requirement a `@pattern` states, quoting the expression the API publishes.
fn pattern(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// A list rendered as a clause quotes one: its elements in position order, comma-separated,
/// in brackets.
fn rendered_list(elements: &[String]) -> String {
    format!("[{}]", elements.join(", "))
}

/// Assert `reply` is the boundary refusal carrying exactly `expected`.
fn assert_refusal(case: &str, reply: &crate::channel_membership::Reply, expected: &str) {
    assert_eq!(
        (reply.status, reply.error_code(), refusal_message(reply)),
        (400, BOUNDARY_REFUSAL, expected),
        "case {case:?}: expected HTTP 400 {BOUNDARY_REFUSAL} {expected:?}, got {} {:?}",
        reply.status,
        reply.body
    );
}

/// RULE: a clause about a COLLECTION quotes the collection the request carried — its elements
/// in position order, in brackets — whether the collection broke its OWN `@length` or one of
/// its elements broke the element shape's, and in the latter case the clause is stated at the
/// collection MEMBER with the element shape's whole declared set nested inside it.
///
/// The rows span what the rule generalises over: the operation, where the collection is bound
/// (an operation input's own member, a member of a structure the input nests), which
/// constraint was broken (the list's own maximum, an element's maximum), the element type
/// (an ARN, a search value, a tag key), and how many elements the collection held.
#[tokio::test]
async fn a_collection_clause_quotes_the_collection_the_request_sent() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("collections", "collections-token", "RESTRICTED", "PUBLIC")
        .await;
    let held = encode(&channel);

    // One ARN past the list's declared maximum, each a value the element shape admits, so the
    // only constraint the request breaks is the list's own.
    let member_arns: Vec<String> = (0..=MEMBER_ARNS_MAX)
        .map(|index| format!("{APP_INSTANCE}/user/batch{index}"))
        .collect();
    let batch = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{held}/memberships?operation=batch-create"),
            Some(&json!({ "MemberArns": member_arns, "Type": "DEFAULT" })),
        )
        .await;
    assert_refusal(
        "a batch membership add past the list's declared maximum",
        &batch,
        &one_violation(&quoted_clause(
            &rendered_list(&member_arns),
            "memberArns",
            &max_length(MEMBER_ARNS_MAX),
        )),
    );

    // One search value one character past the element's declared maximum, carried by the
    // SECOND field so the clause's path has a position to report.
    let long_value = "v".repeat(SEARCH_FIELD_VALUE_MAX + 1);
    let search = emulator
        .call(
            CREATOR,
            "POST",
            "/channels?operation=search",
            Some(&json!({ "Fields": [
                { "Key": "MEMBERS", "Operator": "EQUALS", "Values": [CREATOR] },
                { "Key": "MEMBERS", "Operator": "INCLUDES", "Values": [long_value] },
            ] })),
        )
        .await;
    assert_refusal(
        "a search field value past the element's declared maximum",
        &search,
        &one_violation(&quoted_clause(
            &rendered_list(std::slice::from_ref(&long_value)),
            "fields.2.member.values",
            &element_set(&[
                max_length(SEARCH_FIELD_VALUE_MAX),
                min_length(1),
                pattern(r"[\s\S]*"),
                presence(),
            ]),
        )),
    );

    // A tag key one character past the element's declared maximum, beside one the element
    // shape admits: the clause names the member and quotes BOTH keys, @sensitive or not.
    let long_key = format!("sim-key-{}", "k".repeat(TAG_KEY_MAX));
    let tag_keys = vec!["held".to_string(), long_key];
    let untag = emulator
        .call(
            CREATOR,
            "POST",
            "/tags?operation=untag-resource",
            Some(&json!({ "ResourceARN": channel, "TagKeys": tag_keys })),
        )
        .await;
    assert_refusal(
        "a tag key past the element's declared maximum",
        &untag,
        &one_violation(&quoted_clause(
            &rendered_list(&tag_keys),
            "tagKeys",
            &element_set(&[max_length(TAG_KEY_MAX), min_length(1)]),
        )),
    );
}

/// RULE: a clause quotes the value the request carried in FULL, however long it was — no
/// prefix, no byte-count marker — and a request that breaks more than one constraint is
/// stated as the count of the violations over one clause each.
///
/// The rows span the operation and the binding (a body member, a URI label), and the
/// two-violation case pins that a value breaking two constraints is reported against both
/// rather than against the first.
#[tokio::test]
async fn a_clause_quotes_the_whole_submitted_value_and_counts_every_violation() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("whole-values", "whole-values-token", "RESTRICTED", "PUBLIC")
        .await;
    let held = encode(&channel);

    // A ban on a value that breaks BOTH of the ARN shape's constraints at once: past its
    // declared maximum, and outside its expression.
    let over_long = format!("{APP_INSTANCE}/user/{}", "u".repeat(1600));
    let ban = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{held}/bans"),
            Some(&json!({ "MemberArn": over_long })),
        )
        .await;
    let message = refusal_message(&ban);
    for requirement in [max_length(1600), pattern(PUBLISHED_CHIME_ARN_PATTERN)] {
        let clause = quoted_clause(&over_long, "memberArn", &requirement);
        assert!(
            ban.status == 400 && message.contains(&clause),
            "case a ban ARN breaking two constraints: expected HTTP 400 over {clause:?}, got {} \
             {:?}",
            ban.status,
            ban.body
        );
    }
    assert!(
        message.starts_with("2 validation errors detected: ") && message.contains("; Value '"),
        "case a ban ARN breaking two constraints: expected both violations counted and joined, \
         got {message:?}"
    );

    // Nothing anywhere in a refusal of this service abbreviates the value it quotes.
    assert!(
        !message.contains(" bytes]"),
        "case a ban ARN breaking two constraints: a clause must quote the submitted value \
         whole, got {message:?}"
    );
}

/// RULE: an enumerated type's value set is listed in the order the layer in front of this
/// service walks its own table of the admissible values — a listing order that belongs to the
/// TYPE, so one type is listed alike wherever it is carried, and which is neither the order
/// the model declares its values in nor a sorted one.
///
/// The rows span the operation, the binding the enumerated member takes (two `@httpQuery`
/// parameters and a body member), and sets whose stated order does and does not coincide with
/// the model's declaration order.
#[tokio::test]
async fn an_enum_value_set_is_listed_in_the_order_the_service_lists_it() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("enum-order", "enum-order-token", "RESTRICTED", "PUBLIC")
        .await;
    let held = encode(&channel);

    // The catalogs below are the model's own declarations, read with
    // `smithy_query(query="shape", shape="<the enum shape>")`; the order each clause lists
    // them in is the shared one every service in this tree lists a value set in
    // (`service_common::validation_message::hashed_enum_order`).
    let rows: [EnumCase; 4] = [
        EnumCase {
            case: "ListChannelMessages: SortOrder",
            method: "GET",
            uri: format!("/channels/{held}/messages?sort-order=SIDEWAYS"),
            body: None,
            member: "sortOrder",
            submitted: "SIDEWAYS",
            declared: &["ASCENDING", "DESCENDING"],
        },
        EnumCase {
            case: "GetMessagingSessionEndpoint: NetworkType",
            method: "GET",
            uri: "/endpoints/messaging-session?network-type=IPV6_ONLY".to_string(),
            body: None,
            member: "networkType",
            submitted: "IPV6_ONLY",
            declared: &["IPV4_ONLY", "DUAL_STACK"],
        },
        EnumCase {
            case: "ListChannels: ChannelPrivacy",
            method: "GET",
            uri: format!(
                "/channels?app-instance-arn={}&privacy=SEMI_PUBLIC",
                encode(APP_INSTANCE)
            ),
            body: None,
            member: "privacy",
            submitted: "SEMI_PUBLIC",
            declared: &["PUBLIC", "PRIVATE"],
        },
        EnumCase {
            case: "CreateChannelMembership: ChannelMembershipType",
            method: "POST",
            uri: format!("/channels/{held}/memberships"),
            body: Some(json!({ "MemberArn": CREATOR, "Type": "SHROUDED" })),
            member: "type",
            submitted: "SHROUDED",
            declared: &["DEFAULT", "HIDDEN"],
        },
    ];

    for row in rows {
        let reply = emulator
            .call(CREATOR, row.method, &row.uri, row.body.as_ref())
            .await;
        let stated: Vec<String> =
            ::service_common::validation_message::hashed_enum_order(row.declared)
                .into_iter()
                .map(str::to_string)
                .collect();
        let expected = one_violation(&quoted_clause(
            row.submitted,
            row.member,
            &format!("Member must satisfy enum value set: [{}]", stated.join(", ")),
        ));
        assert_refusal(row.case, &reply, &expected);
        // The stated order is the service's own and not the model's reading order: every
        // value the model declares is listed, exactly once.
        let mut sorted_stated = stated.clone();
        sorted_stated.sort();
        let mut sorted_declared: Vec<String> =
            row.declared.iter().map(|value| (*value).to_string()).collect();
        sorted_declared.sort();
        assert_eq!(
            sorted_stated, sorted_declared,
            "case {:?}: the stated set must hold exactly the values the model declares, got \
             {stated:?}",
            row.case
        );
    }
}

/// One row of the enum table: a request carrying a value outside an enumerated member's
/// declared set, and the set that member's clause lists.
struct EnumCase {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    member: &'static str,
    submitted: &'static str,
    declared: &'static [&'static str],
}

/// RULE: a value the boundary WITHHELD — a member the model marks `@sensitive` — keeps a
/// clause naming the member and the requirement and nothing else, while the collection a
/// grouped clause quotes is still the one the request carried.
#[tokio::test]
async fn a_sensitive_members_clause_states_no_value() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("withheld", "withheld-token", "RESTRICTED", "PUBLIC")
        .await;
    let held = encode(&channel);

    let over_long = "T".repeat(NEXT_TOKEN_MAX + 1);
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{held}/bans?next-token={}", encode(&over_long)),
            None,
        )
        .await;
    assert_refusal(
        "a NextToken past its declared maximum",
        &reply,
        &one_violation(&withheld_clause("nextToken", &max_length(NEXT_TOKEN_MAX))),
    );
    assert!(
        !refusal_message(&reply).contains(&over_long[..32]),
        "case a NextToken past its declared maximum: the withheld value must not be quoted, got \
         {:?}",
        refusal_message(&reply)
    );
}

/// RULE: a `NextToken` this service cannot read a cursor out of is refused with the step it
/// failed at, named as a function of the token presented: a value nothing decodes out of at
/// all, a decoded value carrying no encryption schema version, one whose version names an
/// envelope this service never issues, and a payload this store did not seal are four
/// different refusals.
///
/// The rows span those steps and the shapes a token arrives in — text whose length leaves it
/// outside the token encoding, a value too short to hold the version, a value whose version is
/// another one, and an issued token altered on the way back.
#[tokio::test]
async fn an_unreadable_pagination_token_names_the_step_it_failed_at() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("tokens", "tokens-token", "RESTRICTED", "PUBLIC")
        .await;
    let held = encode(&channel);
    // Two bans, so a page of one hands out a token this store really issued.
    for member in ["bob", "carol"] {
        let arn = format!("{APP_INSTANCE}/user/{member}");
        emulator.publish_identity(&arn);
        let created = emulator
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{held}/bans"),
                Some(&json!({ "MemberArn": arn })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {member:?}: CreateChannelBan must answer 201, got {} {:?}",
            created.status, created.body
        );
    }
    let first = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{held}/bans?max-results=1"),
            None,
        )
        .await;
    let issued = first.body["NextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a partial listing must hand out a NextToken, got {first:?}"))
        .to_string();
    let altered = format!("{}AAAAAAAA", &issued[..issued.len() - 8]);

    // (case, the token the request carries, the reason the refusal owes it)
    let rows: [(&str, &str, &str); 4] = [
        (
            "text that is not the token encoding at all",
            "unissued-00000000000000000000000000000000",
            "decoding error; possible tampering detected",
        ),
        (
            // base64 of the single byte 0x00: too short to hold the version.
            "a token too short to carry a schema version",
            "AA==",
            "invalid payload (no encryption schema version)",
        ),
        (
            // base64 of the three bytes `zzz`, whose leading two read as 0x7a7a.
            "a token wrapped under a version this service never issues",
            "enp6",
            "invalid payload wrapping schema 31354",
        ),
        (
            "a token this service issued, with its tail altered",
            altered.as_str(),
            "decryption error",
        ),
    ];
    for (case, token, reason) in rows {
        let reply = emulator
            .call(
                CREATOR,
                "GET",
                &format!("/channels/{held}/bans?next-token={}", encode(token)),
                None,
            )
            .await;
        let expected =
            format!("Pagination token exception in operation 'ListChannelBans': {reason}");
        assert_refusal(case, &reply, &expected);
        assert!(
            !refusal_message(&reply).contains(token),
            "case {case:?}: the token itself is never echoed, got {:?}",
            refusal_message(&reply)
        );
    }
}
