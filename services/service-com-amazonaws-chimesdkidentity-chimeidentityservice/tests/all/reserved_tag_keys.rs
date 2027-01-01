// SPDX-License-Identifier: CC0-1.0

//! The reserved tag-key namespace on EVERY route of this service that carries a caller's tag
//! keys — the two generic tagging writes it serves for every Chime resource when a request
//! names no family endpoint host, and each create that carries `Tags` — end to end over HTTP.
//!
//! The RULE under test, one level above the recorded case (one key, one call):
//!
//! > The `aws:` tag-key namespace belongs to the tags the platform itself sets, so any call
//! > asking for a key in it to be written or removed — `TagResource`, `UntagResource` and
//! > every create carrying `Tags` alike — is refused `400 BadRequestException` with the
//! > message "Tag keys cannot contain system tags starting with aws:" — as a WHOLE, before
//! > anything is written, so an ordinary key sent in the same list is not applied either and a
//! > refused create mints no resource. The namespace is where a key BEGINS and is matched
//! > without regard to case, so a key that merely carries the prefix further along is an
//! > ordinary key and is stored.
//!
//! The table spans what the rule generalises over: the CASING of the prefix, the prefix alone,
//! where in the key it sits, where in the `Tags` list the reserved entry sits beside ordinary
//! ones, which resource of this service is addressed, and which ROUTE carries the keys.
//!
//! The harness is the lifecycle suite's ([`crate::app_instance_lifecycle`]), so every assertion
//! here is about the emulator's HTTP behaviour rather than an internal helper.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_common::chime_tags::SYSTEM_TAG_MUTATION_REFUSED;

use crate::app_instance_lifecycle::{uri_encode, Emulator};

/// The wire error-shape name restJson1 resolves from `x-amzn-errortype`, and the `ErrorCode`
/// value that shape carries in its body `Code` member. Source:
/// `smithy_query(query="shape",shape="ErrorCode")`.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";
const ERROR_CODE_BAD_REQUEST: &str = "BadRequest";

/// `POST /tags?operation=tag-resource` with `pairs`, answered with the status, the wire error
/// shape and the body.
async fn tag(
    emulator: &Emulator,
    arn: &str,
    pairs: &[(&str, &str)],
) -> (u16, String, Value) {
    let (status, headers, body) = emulator
        .call_with_headers(
            "POST",
            "/tags?operation=tag-resource",
            Some(json!({ "ResourceARN": arn, "Tags": tag_list(pairs) })),
        )
        .await;
    (status, error_shape_of(&headers), body)
}

/// `POST /tags?operation=untag-resource` with `keys`, answered with the status, the wire error
/// shape and the body.
async fn untag(emulator: &Emulator, arn: &str, keys: &[&str]) -> (u16, String, Value) {
    let (status, headers, body) = emulator
        .call_with_headers(
            "POST",
            "/tags?operation=untag-resource",
            Some(json!({ "ResourceARN": arn, "TagKeys": keys })),
        )
        .await;
    (status, error_shape_of(&headers), body)
}

/// The wire error shape a restJson1 client resolves a failure to.
fn error_shape_of(headers: &http::HeaderMap) -> String {
    headers
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// The ONE refusal every route of this service that carries a reserved key answers with: the
/// modelled 400, its wire shape, the model's `ErrorCode` and the family's sentence.
fn assert_system_tag_refusal(case: &str, status: u16, error_shape: &str, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the modelled 400, got {status} with {body}"
    );
    assert_eq!(
        error_shape, BAD_REQUEST_EXCEPTION,
        "case {case:?}: expected the modelled error shape, got {error_shape:?} with {body}"
    );
    assert_eq!(
        body.pointer("/Code").and_then(Value::as_str),
        Some(ERROR_CODE_BAD_REQUEST),
        "case {case:?}: expected the modelled ErrorCode, got {body}"
    );
    assert_eq!(
        body.pointer("/Message").and_then(Value::as_str),
        Some(SYSTEM_TAG_MUTATION_REFUSED),
        "case {case:?}: expected the system-tag sentence, got {body}"
    );
}

/// The tags `ListTagsForResource` reports for `arn`.
async fn tags_of(emulator: &Emulator, arn: &str) -> BTreeMap<String, String> {
    let (status, body) = emulator
        .call("GET", &format!("/tags?arn={}", uri_encode(arn)), None)
        .await;
    assert_eq!(
        status, 200,
        "ListTagsForResource({arn}) must serve, got {status} with {body}"
    );
    body["Tags"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry["Key"].as_str()?.to_string(),
                        entry["Value"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `Tags` lists a tagging call is refused for: a reserved key alone, and beside ordinary
/// ones on either side of it, over the spellings of the prefix.
fn refused_lists() -> Vec<(String, Vec<(&'static str, &'static str)>)> {
    let reserved: &[&str] = &["aws:costcenter", "AWS:costcenter", "aWs:costcenter", "aws:"];
    let mut rows = Vec::new();
    for key in reserved {
        rows.push((format!("{key:?} alone"), vec![(*key, "x")]));
        rows.push((
            format!("{key:?} after an ordinary key"),
            vec![("team", "identity"), (*key, "x")],
        ));
        rows.push((
            format!("{key:?} before an ordinary key"),
            vec![(*key, "x"), ("team", "identity")],
        ));
    }
    rows
}

/// RULE: a tagging call naming a key in the reserved namespace is refused as a whole and
/// changes nothing, on every resource this service resolves.
#[tokio::test]
async fn a_tagging_call_naming_a_reserved_key_writes_nothing() {
    let emulator = Emulator::new();
    let app_instance = emulator.app_instance("reserved-keys", "token-reserved").await;
    let user = emulator
        .user(&app_instance, "reserved-keys-user", "token-reserved-user")
        .await;

    for (resource_kind, arn) in [
        ("an AppInstance", &app_instance),
        ("an AppInstanceUser", &user),
    ] {
        let before = tags_of(&emulator, arn).await;
        for (row, pairs) in refused_lists() {
            let case = format!("{resource_kind} / {row}");
            let (status, error_shape, body) = tag(&emulator, arn, &pairs).await;
            assert_system_tag_refusal(&case, status, &error_shape, &body);
            let after = tags_of(&emulator, arn).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused tagging call must leave the tags as they were, got \
                 {after:?}"
            );
        }
    }
}

/// The `Tags` member as the wire carries it.
fn tag_list(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// One create of this service that carries `Tags`
/// (`smithy_query(query="digest")`: `CreateAppInstance`, `CreateAppInstanceUser`,
/// `CreateAppInstanceBot`), as the route it is made on, the body it takes beside the member,
/// the ARN member its answer carries, and the listing that would report the resource if it had
/// been minted.
struct Create {
    kind: &'static str,
    stem: &'static str,
    path: &'static str,
    arn_member: &'static str,
    listing: fn(&str) -> String,
    listing_member: &'static str,
    body: fn(&str, &str, &str) -> Value,
}

/// Every create of this service that carries `Tags`, each with the members the model makes
/// **required** for it and nothing else (`smithy_query(query="operation",
/// operation="CreateAppInstance,CreateAppInstanceUser,CreateAppInstanceBot")`).
fn tagged_creates() -> Vec<Create> {
    vec![
        Create {
            kind: "CreateAppInstance",
            stem: "reserved-instance",
            path: "/app-instances",
            arn_member: "AppInstanceArn",
            listing: |_parent| "/app-instances".to_string(),
            listing_member: "AppInstances",
            body: |_parent, label, token| {
                json!({ "Name": label, "ClientRequestToken": token })
            },
        },
        Create {
            kind: "CreateAppInstanceUser",
            stem: "reserved-user",
            path: "/app-instance-users",
            arn_member: "AppInstanceUserArn",
            listing: |parent| {
                format!("/app-instance-users?app-instance-arn={}", uri_encode(parent))
            },
            listing_member: "AppInstanceUsers",
            body: |parent, label, token| {
                json!({
                    "AppInstanceArn": parent,
                    "AppInstanceUserId": label,
                    "Name": label,
                    "ClientRequestToken": token,
                })
            },
        },
        Create {
            kind: "CreateAppInstanceBot",
            stem: "reserved-bot",
            path: "/app-instance-bots",
            arn_member: "AppInstanceBotArn",
            listing: |parent| {
                format!("/app-instance-bots?app-instance-arn={}", uri_encode(parent))
            },
            listing_member: "AppInstanceBots",
            body: |parent, label, token| {
                json!({
                    "AppInstanceArn": parent,
                    "Name": label,
                    "ClientRequestToken": token,
                    "Configuration": {
                        "Lex": {
                            "LexBotAliasArn":
                                "arn:aws:lex:us-west-2:123456789012:bot-alias/BOTIDAAAAA/ALIASAAAAA",
                            "LocaleId": "en_US",
                            "RespondsTo": "STANDARD_MESSAGES",
                        }
                    },
                })
            },
        },
    ]
}

/// How many resources of a create's kind the service reports under `parent`.
async fn listed_count(emulator: &Emulator, route: &Create, parent: &str) -> usize {
    let path = (route.listing)(parent);
    let (status, body) = emulator.call("GET", &path, None).await;
    assert_eq!(
        status, 200,
        "the listing for {} must serve, got {status} with {body}",
        route.kind
    );
    body[route.listing_member]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// RULE: a CREATE carrying a key in the reserved namespace is refused exactly as the tagging
/// call is — the same 400, shape, code and sentence — and mints nothing, for every create of
/// this service that carries `Tags`; a create carrying only ordinary keys is admitted and its
/// tags are read back through the shared tagging route.
#[tokio::test]
async fn a_create_carrying_a_reserved_key_mints_nothing() {
    let emulator = Emulator::new();
    let parent = emulator
        .app_instance("create-reserved", "token-create-reserved")
        .await;

    for route in tagged_creates() {
        let before = listed_count(&emulator, &route, &parent).await;
        for (index, (row, pairs)) in refused_lists().iter().enumerate() {
            let case = format!("{} / {row}", route.kind);
            let label = format!("{}-{index}", route.stem);
            let token = format!("tok-{}-{index}", route.stem);
            let mut body = (route.body)(&parent, &label, &token);
            body["Tags"] = tag_list(pairs);
            let (status, headers, answer) = emulator
                .call_with_headers("POST", route.path, Some(body))
                .await;
            assert_system_tag_refusal(&case, status, &error_shape_of(&headers), &answer);
            let after = listed_count(&emulator, &route, &parent).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused create must mint nothing, got {after} resources where \
                 there were {before}"
            );
        }

        // The other half, on the create route: the refusal is about the reserved NAMESPACE and
        // not about carrying `Tags`, so a list of ordinary keys — including one that merely
        // carries the prefix further along — is admitted and stored.
        let admitted: &[(&str, &str)] = &[("team", "identity"), ("team:aws:owner", "platform")];
        let label = format!("{}-admitted", route.stem);
        let token = format!("tok-{}-admitted", route.stem);
        let mut body = (route.body)(&parent, &label, &token);
        body["Tags"] = tag_list(admitted);
        let (status, answer) = emulator.call("POST", route.path, Some(body)).await;
        assert_eq!(
            status, 201,
            "case {:?}: a create carrying only ordinary keys must be admitted, got {status} with \
             {answer}",
            route.kind
        );
        let arn = answer[route.arn_member]
            .as_str()
            .unwrap_or_else(|| panic!("{} returned no ARN: {answer}", route.kind))
            .to_string();
        let stored = tags_of(&emulator, &arn).await;
        let expected: BTreeMap<String, String> = admitted
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            stored, expected,
            "case {:?}: expected the create's ordinary tags to be stored, got {stored:?}",
            route.kind
        );
    }
}

/// RULE (the removal half): a call asking for a key in the reserved namespace to be REMOVED is
/// refused the same way and removes nothing, while an ordinary key is removed.
#[tokio::test]
async fn an_untagging_call_naming_a_reserved_key_removes_nothing() {
    let emulator = Emulator::new();
    let app_instance = emulator
        .app_instance("reserved-untag", "token-reserved-untag")
        .await;
    let user = emulator
        .user(
            &app_instance,
            "reserved-untag-user",
            "token-reserved-untag-user",
        )
        .await;

    for (resource_kind, arn) in [
        ("an AppInstance", &app_instance),
        ("an AppInstanceUser", &user),
    ] {
        let (status, _shape, body) = tag(&emulator, arn, &[("team", "identity")]).await;
        assert_eq!(
            status, 204,
            "{resource_kind}: the ordinary tag this case removes must be stored first, got \
             {status} with {body}"
        );
        let before = tags_of(&emulator, arn).await;
        for (row, pairs) in refused_lists() {
            let keys: Vec<&str> = pairs.iter().map(|(key, _value)| *key).collect();
            let case = format!("{resource_kind} / {row}");
            let (status, error_shape, body) = untag(&emulator, arn, &keys).await;
            assert_system_tag_refusal(&case, status, &error_shape, &body);
            let after = tags_of(&emulator, arn).await;
            assert_eq!(
                after, before,
                "case {case:?}: a refused untagging call must leave the tags as they were, got \
                 {after:?}"
            );
        }

        let (status, _shape, body) = untag(&emulator, arn, &["team"]).await;
        assert_eq!(
            status, 204,
            "{resource_kind}: an ordinary key must still be removable, got {status} with {body}"
        );
        let after = tags_of(&emulator, arn).await;
        assert!(
            !after.contains_key("team"),
            "{resource_kind}: expected the ordinary key to be removed, got {after:?}"
        );
    }
}

/// RULE (the other half): the namespace is where a key BEGINS, so a key that merely carries the
/// prefix further along — or opens with the letters and no colon — is an ordinary key and is
/// stored.
#[tokio::test]
async fn a_key_carrying_the_prefix_further_along_is_stored() {
    let emulator = Emulator::new();
    let app_instance = emulator.app_instance("ordinary-keys", "token-ordinary").await;

    let admitted: &[(&str, &str)] = &[
        ("team:aws:owner", "platform"),
        ("_aws:owner", "platform"),
        ("awsome", "yes"),
        ("aws", "no-colon"),
    ];
    for (key, value) in admitted {
        let case = format!("the ordinary key {key:?}");
        let (status, _shape, body) = tag(&emulator, &app_instance, &[(key, value)]).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the modelled 204, got {status} with {body}"
        );
    }
    let stored = tags_of(&emulator, &app_instance).await;
    for (key, value) in admitted {
        assert_eq!(
            stored.get(*key).map(String::as_str),
            Some(*value),
            "case {key:?}: expected the stored tag to be reported, got {stored:?}"
        );
    }
}
