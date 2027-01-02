// SPDX-License-Identifier: CC0-1.0

//! The `FieldKeys` a web ACL's data protections have to name, end to end over the wire.
//!
//! `FieldToProtect$FieldKeys` is "required for `SINGLE_HEADER`, `SINGLE_COOKIE`, and
//! `SINGLE_QUERY_ARGUMENT`: provide a non-empty array naming the specific headers, cookies,
//! or query arguments to protect. There is no option to protect all keys of these field
//! types, so enumerate each key you intend to protect… Must be omitted for `QUERY_STRING`
//! and `BODY`: the entire component is protected and these field types take no keys.
//! Supplying `FieldKeys` for them is rejected."
//! (`smithy_query(query="doc",shape="FieldToProtect",member="FieldKeys")`). The rule
//! asserted here is: the two members are read TOGETHER — a protection of one of those three
//! field types that names no key protects nothing, and one of the two whole-component types
//! that names a key asks for a protection WAF has no concept of, so either way the save is
//! refused — on the create and on the update alike, with the whole `FieldToProtect` quoted
//! as the refusal's `Parameter` and no field — while a protection whose keys are the ones
//! its own type takes is saved and reads back as configured. A key-by-key type that names
//! no key is answered with the REQUIREMENT as its message, naming the member and that field
//! type, rather than with the sentence WAF composes from the response's own members.
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{create_web_acl, visibility, Waf};

/// The namespace these saves are made in.
const SCOPE: &str = "REGIONAL";

/// The `Reason` WAF carries for a parameter it read and would not accept, as the recorded
/// refusals word it ('in' rather than 'is', which is WAF's own wording).
const PARAMETER_NOT_VALID: &str = "Your request in not valid.";

/// One data protection a save can carry: the field type, the keys as the request writes
/// them, and the `Parameter` and message WAF must answer when the pair is not one it takes.
struct Protection {
    case: &'static str,
    field_type: &'static str,
    /// `FieldToProtect$FieldKeys` as the request carries it: `None` leaves the member out.
    field_keys: Option<Vec<&'static str>>,
    /// The rendered `FieldToProtect` of a refused row, or `None` for a row WAF accepts.
    refused_as: Option<&'static str>,
    /// The message of a refused row: the REQUIREMENT itself where the field type is
    /// protected key by key and the request named no key, and the sentence WAF composes
    /// from the response's own members where a whole-component type named one.
    refused_with: Option<&'static str>,
}

/// One row per way a protection can name — or fail to name — the component it protects.
///
/// The rows differ along what the rule generalises over: which of the three single-key
/// field types is named, which of the two whole-component ones, whether the keys are left
/// out, sent empty or sent with one or several names, and how many names they carry
/// (`smithy_query(query="shape",shape="FieldToProtectType")` declares the five).
fn protections() -> Vec<Protection> {
    vec![
        Protection {
            case: "a header protection with an empty key list",
            field_type: "SINGLE_HEADER",
            field_keys: Some(vec![]),
            refused_as: Some("FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])"),
            refused_with: Some("FieldKeys cannot be null or empty for SINGLE_HEADER type"),
        },
        Protection {
            case: "a header protection naming no keys at all",
            field_type: "SINGLE_HEADER",
            field_keys: None,
            refused_as: Some("FieldToProtect(fieldType=SINGLE_HEADER, fieldKeys=[])"),
            refused_with: Some("FieldKeys cannot be null or empty for SINGLE_HEADER type"),
        },
        Protection {
            case: "a cookie protection with an empty key list",
            field_type: "SINGLE_COOKIE",
            field_keys: Some(vec![]),
            refused_as: Some("FieldToProtect(fieldType=SINGLE_COOKIE, fieldKeys=[])"),
            refused_with: Some("FieldKeys cannot be null or empty for SINGLE_COOKIE type"),
        },
        Protection {
            case: "a query-argument protection with an empty key list",
            field_type: "SINGLE_QUERY_ARGUMENT",
            field_keys: Some(vec![]),
            refused_as: Some("FieldToProtect(fieldType=SINGLE_QUERY_ARGUMENT, fieldKeys=[])"),
            refused_with: Some(
                "FieldKeys cannot be null or empty for SINGLE_QUERY_ARGUMENT type",
            ),
        },
        Protection {
            case: "a header protection naming one key",
            field_type: "SINGLE_HEADER",
            field_keys: Some(vec!["authorization"]),
            refused_as: None,
            refused_with: None,
        },
        Protection {
            case: "a cookie protection naming two keys",
            field_type: "SINGLE_COOKIE",
            field_keys: Some(vec!["session", "tracker"]),
            refused_as: None,
            refused_with: None,
        },
        Protection {
            case: "the whole query string, which takes no keys",
            field_type: "QUERY_STRING",
            field_keys: None,
            refused_as: None,
            refused_with: None,
        },
        Protection {
            case: "the whole body, which takes no keys",
            field_type: "BODY",
            field_keys: None,
            refused_as: None,
            refused_with: None,
        },
        Protection {
            case: "the whole body with an empty key list, which names no key either",
            field_type: "BODY",
            field_keys: Some(vec![]),
            refused_as: None,
            refused_with: None,
        },
        Protection {
            case: "the whole body, named with a key",
            field_type: "BODY",
            field_keys: Some(vec!["password"]),
            refused_as: Some("FieldToProtect(fieldType=BODY, fieldKeys=[password])"),
            refused_with: Some(
                "Error reason: Your request in not valid., field: null, parameter: \
                 FieldToProtect(fieldType=BODY, fieldKeys=[password])",
            ),
        },
        Protection {
            case: "the whole query string, named with two keys",
            field_type: "QUERY_STRING",
            field_keys: Some(vec!["token", "session"]),
            refused_as: Some(
                "FieldToProtect(fieldType=QUERY_STRING, fieldKeys=[token, session])",
            ),
            refused_with: Some(
                "Error reason: Your request in not valid., field: null, parameter: \
                 FieldToProtect(fieldType=QUERY_STRING, fieldKeys=[token, session])",
            ),
        },
    ]
}

/// The `DataProtectionConfig` one row sends.
fn config(protection: &Protection) -> Value {
    let mut field = json!({ "FieldType": protection.field_type });
    if let Some(keys) = &protection.field_keys {
        field["FieldKeys"] = json!(keys);
    }
    json!({ "DataProtections": [{ "Field": field, "Action": "SUBSTITUTION" }] })
}

/// The error body's message member, whichever casing the shape models.
fn error_message(body: &Value) -> &str {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The members WAF words a refused `FieldToProtect` with: the whole rendering as
/// `Parameter`, no `Field` at all (the composed message renders it as `field: null`), the
/// read-but-not-accepted `Reason`, and the message the row states — the requirement itself
/// for a key-by-key type that named no key, and WAF's composed sentence otherwise.
fn assert_refused(body: &Value, parameter: &str, message: &str, case: &str) {
    assert!(
        body["__type"]
            .as_str()
            .unwrap_or_default()
            .ends_with("WAFInvalidParameterException"),
        "case {case:?}: expected WAFInvalidParameterException, got {body}"
    );
    assert_eq!(
        (
            body["Parameter"].as_str(),
            body["Field"].as_str(),
            body["Reason"].as_str()
        ),
        (Some(parameter), None, Some(PARAMETER_NOT_VALID)),
        "case {case:?}: expected the whole FieldToProtect as the Parameter and no Field, \
         got {body}"
    );
    assert_eq!(
        error_message(body),
        message,
        "case {case:?}: the message must read the way WAF words it, got {body}"
    );
}

/// RULE, on the CREATE path: a protection whose keys are not the ones its field type takes
/// is refused and no web ACL is created; every other protection is saved and reads back as
/// configured.
#[tokio::test]
async fn a_create_refuses_a_protection_whose_keys_its_field_type_does_not_take() {
    let waf = Waf::new();
    for (row, protection) in protections().into_iter().enumerate() {
        let case = protection.case;
        let name = format!("protected-create-{row}");
        let request = json!({
            "Name": &name,
            "Scope": SCOPE,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(&name),
            "Rules": [],
            "DataProtectionConfig": config(&protection),
        });
        let (status, body) = waf.call("CreateWebACL", request).await;
        match protection.refused_as {
            Some(parameter) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the save to be refused, got status {status} \
                     and body {body}"
                );
                assert_refused(
                    &body,
                    parameter,
                    protection.refused_with.unwrap_or_default(),
                    case,
                );
                // Nothing the refusal left behind: the name is still free.
                let listed = waf.ok("ListWebACLs", json!({ "Scope": SCOPE })).await;
                let names: Vec<&str> = listed["WebACLs"]
                    .as_array()
                    .map(|summaries| {
                        summaries
                            .iter()
                            .filter_map(|summary| summary["Name"].as_str())
                            .collect()
                    })
                    .unwrap_or_default();
                assert!(
                    !names.contains(&name.as_str()),
                    "case {case:?}: a refused create must leave no web ACL behind, got \
                     {names:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the save to be accepted, got status {status} \
                     and body {body}"
                );
                let id = body["Summary"]["Id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: expected Summary.Id, got {body}"))
                    .to_string();
                let read = waf
                    .ok(
                        "GetWebACL",
                        json!({ "Name": &name, "Scope": SCOPE, "Id": &id }),
                    )
                    .await;
                let stored = &read["WebACL"]["DataProtectionConfig"]["DataProtections"][0]
                    ["Field"]["FieldType"];
                assert_eq!(
                    stored.as_str(),
                    Some(protection.field_type),
                    "case {case:?}: expected the protection to read back as configured, got \
                     {read}"
                );
            }
        }
    }
}

/// RULE, on the UPDATE path: the same judgement, over a web ACL that exists — a refused
/// update leaves the stored configuration and the lock token exactly as they were.
#[tokio::test]
async fn an_update_refuses_a_protection_whose_keys_its_field_type_does_not_take() {
    let waf = Waf::new();
    let name = "protected-update";
    let (id, _arn, created_lock) = create_web_acl(&waf, SCOPE, name, json!([])).await;
    // The token rotates on every update that succeeds, so the rows carry the current one.
    let mut lock_token = created_lock;
    for protection in protections() {
        let case = protection.case;
        let request = json!({
            "Name": name,
            "Scope": SCOPE,
            "Id": &id,
            "LockToken": &lock_token,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "Rules": [],
            "DataProtectionConfig": config(&protection),
        });
        let (status, body) = waf.call("UpdateWebACL", request).await;
        match protection.refused_as {
            Some(parameter) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected the update to be refused, got status {status} \
                     and body {body}"
                );
                assert_refused(
                    &body,
                    parameter,
                    protection.refused_with.unwrap_or_default(),
                    case,
                );
                // The token the refused update presented is still the current one, because
                // nothing was written and nothing rotated.
                let read = waf
                    .ok("GetWebACL", json!({ "Name": name, "Scope": SCOPE, "Id": &id }))
                    .await;
                assert_eq!(
                    read["LockToken"].as_str(),
                    Some(lock_token.as_str()),
                    "case {case:?}: a refused update must leave the lock token as it was, \
                     got {read}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to be accepted, got status {status} \
                     and body {body}"
                );
                lock_token = body["NextLockToken"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a NextLockToken, got {body}")
                    })
                    .to_string();
            }
        }
    }
}
