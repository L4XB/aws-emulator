// SPDX-License-Identifier: CC0-1.0

//! How this service REFUSES a request it will not serve: the one envelope every input
//! refusal of it travels in, and the vocabulary each kind of failure is named in.
//!
//! The rules asserted here:
//!
//! * a constraint an ELEMENT of a list breaks is reported at that element — the member
//!   joined to the element's own position in the list the request sent — with the expression
//!   this service publishes for the element shape;
//! * a value that breaks SEVERAL constraints of its member earns one `errors[]` entry per
//!   broken constraint, in the order the model declares them;
//! * a filter that selects on a resource's NAME is held to the rule that name is held to,
//!   and the refusal states that rule's bound;
//! * a pagination token is read as the encoded token it is: its alphabet before its length,
//!   named for that character class, and a token this service cannot read back is the
//!   semantic problem `CORRUPTED` rather than a field constraint;
//! * a union-typed member set MORE THAN ONCE — and one set with no member at all where the
//!   request states its key as well — is the semantic problem `REQUIRES_EXACTLY_ONE_MEMBER`,
//!   naming the union's own path and the members the request set;
//! * a `resourceArn` outside the ARN grammar the model declares is refused by the
//!   resource-tagging layer in front of this service, before anything is looked up.

use serde_json::{json, Value};

use crate::harness::{
    call, create_entry, create_profile, emulator, error_code, error_message, id_of, uri_label,
    ACCOUNT, REGION, SECRETS_EXTENSION,
};

/// The summary every `ValidationException` of this service carries: "A short summary that is
/// the same for every ValidationException. Read reason and errors for the details."
const VALIDATION_SUMMARY: &str = "Invalid request";

/// The `reason` a request whose fields did not validate carries.
const FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// The expression this service publishes for `CapabilityPath`, which a refusal about one
/// quotes (`smithy_query(query="shape",shape="CapabilityPath")` declares the same language).
const CAPABILITY_PATH_EXPRESSION: &str =
    r"regexp(^[a-z](?:[a-zA-Z0-9]{2,31})(?:\.(?:[a-z](?:[a-zA-Z0-9]{2,31})|0|[1-9][0-9]?))*$)";

/// The expression a refusal about a profile `Name` quotes
/// (`smithy_query(query="shape",shape="Name")`).
const NAME_EXPRESSION: &str = r"regexp(^[a-z][a-z0-9]+([_-][a-z0-9]+)*$)";

/// Every `(field, value, constraint)` a `ValidationException` reports as a `fieldConstraint`,
/// in the order it reports them, with an absent member read as the empty string.
fn field_constraints(body: &Value) -> Vec<(String, String, String)> {
    let member = |entry: &Value, name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    body.get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| error.get("fieldConstraint"))
                .map(|entry| {
                    (
                        member(entry, "field"),
                        member(entry, "value"),
                        member(entry, "constraint"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Every `(problem, item, value)` a `ValidationException` reports as a `semanticError`, in
/// the order it reports them, with an absent member read as the empty string.
fn semantic_errors(body: &Value) -> Vec<(String, String, String)> {
    let member = |entry: &Value, name: &str| {
        entry
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    body.get("errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .filter_map(|error| error.get("semanticError"))
                .map(|entry| {
                    (
                        member(entry, "problem"),
                        member(entry, "item"),
                        member(entry, "value"),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Assert that `refused` is this service's modelled validation envelope: the 400, the class,
/// the constant summary and the reason the shape requires.
fn assert_validation_envelope(case: &str, status: u16, refused: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} {refused}"
    );
    assert_eq!(
        error_code(refused),
        "ValidationException",
        "case {case:?}: got {refused}"
    );
    assert_eq!(
        error_message(refused),
        VALIDATION_SUMMARY,
        "case {case:?}: the summary is the same for every instance, got {refused}"
    );
    assert_eq!(
        refused["reason"],
        json!(FIELD_VALIDATION_FAILED),
        "case {case:?}: the reason is @required on the shape, got {refused}"
    );
}

/// One request whose `approve` carries a path the capability-path production does not admit.
struct ApproveCase {
    case: &'static str,
    /// The elements the request sends, in order.
    approve: Vec<&'static str>,
    /// The `(field, value, constraint)` entries the refusal states, in order.
    expected: Vec<(String, String, String)>,
}

/// RULE: a constraint an element of a list breaks is reported at THAT ELEMENT — the member
/// joined to the element's own position in the list the request sent — and never at the
/// member holding it.
///
/// The rows span what the rule generalises over: which element breaks the production (the
/// first, a later one, several of them), which constraint it breaks (the element shape's
/// grammar, its length, both), and how long the list is.
#[tokio::test]
async fn a_broken_element_is_reported_at_its_own_position() {
    let router = emulator();
    let profile = create_profile(&router, "approve-paths").await;
    let profile_id = id_of(&profile);
    let grammar = CAPABILITY_PATH_EXPRESSION.to_string();
    let length = "len(3,128)".to_string();

    let rows = [
        ApproveCase {
            case: "the first element outside the production",
            approve: vec!["ParameterStoreRead"],
            expected: vec![(
                "approve.0".to_string(),
                "ParameterStoreRead".to_string(),
                grammar.clone(),
            )],
        },
        ApproveCase {
            case: "a later element outside it",
            approve: vec!["secretsmanager", "Secrets.Manager"],
            expected: vec![(
                "approve.1".to_string(),
                "Secrets.Manager".to_string(),
                grammar.clone(),
            )],
        },
        ApproveCase {
            case: "two elements outside it, each named at its own position",
            approve: vec!["Nope", "secretsmanager", "also_nope"],
            expected: vec![
                ("approve.0".to_string(), "Nope".to_string(), grammar.clone()),
                (
                    "approve.2".to_string(),
                    "also_nope".to_string(),
                    grammar.clone(),
                ),
            ],
        },
        ApproveCase {
            case: "an element shorter than the element shape admits",
            approve: vec!["ab"],
            expected: vec![
                ("approve.0".to_string(), "2".to_string(), length),
                ("approve.0".to_string(), "ab".to_string(), grammar.clone()),
            ],
        },
    ];

    for ApproveCase {
        case,
        approve,
        expected,
    } in rows
    {
        let (status, refused) = create_entry(
            &router,
            &profile_id,
            SECRETS_EXTENSION,
            json!({ "approve": approve }),
        )
        .await;
        assert_validation_envelope(case, status, &refused);
        assert_eq!(
            field_constraints(&refused),
            expected,
            "case {case:?}: got {refused}"
        );
    }

    // Nothing was bound for any of them: a refused create leaves no entry behind.
    let (status, listed) = call(
        &router,
        "GET",
        &format!("/profiles/{profile_id}/entries"),
        None,
    )
    .await;
    assert_eq!(status, 200, "list the profile's entries, got {listed}");
    assert_eq!(
        listed["items"].as_array().map(Vec::len),
        Some(0),
        "a refused create binds nothing, got {listed}"
    );
}

/// One `name` filter a listing is asked for, and what the listing answers.
struct FilterCase {
    case: &'static str,
    /// The filter value, sent as the query parameter.
    name: &'static str,
    /// The `(field, value, constraint)` entries the refusal states, or an empty list for a
    /// filter the listing serves.
    expected: Vec<(String, String, String)>,
}

/// RULE: a filter that selects on a resource's NAME is validated against the rule that name
/// itself is held to, and every constraint the value breaks is reported — the length first,
/// then the grammar — so a caller is never told a value is acceptable that no name can hold.
///
/// The rows span what the rule generalises over: a value too short for a name, one inside the
/// length but outside the grammar, one breaking both, one at each end of the published bound,
/// and one that is a name.
#[tokio::test]
async fn a_name_filter_is_held_to_the_profile_name_rule() {
    let router = emulator();
    create_profile(&router, "filtered-profile").await;
    let grammar = NAME_EXPRESSION.to_string();
    let length = "len(2,32)".to_string();

    let rows = [
        FilterCase {
            case: "a one-character filter, which breaks the length and the grammar",
            name: "q",
            expected: vec![
                ("name".to_string(), "1".to_string(), length.clone()),
                ("name".to_string(), "q".to_string(), grammar.clone()),
            ],
        },
        FilterCase {
            case: "a filter inside the length and outside the grammar",
            name: "Filtered",
            expected: vec![("name".to_string(), "Filtered".to_string(), grammar.clone())],
        },
        FilterCase {
            case: "a filter one character past the published maximum",
            name: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            expected: vec![("name".to_string(), "33".to_string(), length.clone())],
        },
        FilterCase {
            case: "a filter at the published maximum, which is a name",
            name: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            expected: Vec::new(),
        },
        FilterCase {
            case: "a filter at the published minimum, which is a name",
            name: "ab",
            expected: Vec::new(),
        },
        FilterCase {
            case: "a filter that is the name of a stored profile",
            name: "filtered-profile",
            expected: Vec::new(),
        },
    ];

    for FilterCase {
        case,
        name,
        expected,
    } in rows
    {
        let (status, answer) = call(
            &router,
            "GET",
            &format!("/profiles?name={}", uri_label(name)),
            None,
        )
        .await;
        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: a filter a name can hold is served, got {status} {answer}"
            );
            continue;
        }
        assert_validation_envelope(case, status, &answer);
        assert_eq!(
            field_constraints(&answer),
            expected,
            "case {case:?}: got {answer}"
        );
    }
}

/// One `nextToken` a listing is resumed with, and how it is refused.
struct TokenCase {
    case: &'static str,
    /// The listing's own URI, without the query.
    uri: String,
    /// The token the request carries.
    token: String,
    /// The first `fieldConstraint` constraint the refusal states, or `None` when it states
    /// none.
    constraint: Option<&'static str>,
    /// The `semanticError` problems it states, in order.
    problems: Vec<&'static str>,
}

/// RULE: a pagination token is read as the ENCODED token it is — a character its encoding
/// does not write, and a length that leaves a final group of one character, each make it no
/// rendering of bytes and are named for that character class — and a token that IS a
/// rendering but names no position this listing issued is the semantic problem `CORRUPTED`,
/// which is a different recovery path.
///
/// The rows span what the rule generalises over: which listing the token was sent to, and
/// whether the token is outside the alphabet, of a length that encodes nothing, or a
/// rendering this service simply did not issue — including one far longer than any it mints.
#[tokio::test]
async fn a_token_is_read_as_an_encoded_token() {
    let router = emulator();
    create_profile(&router, "token-reader").await;

    let rows = [
        TokenCase {
            case: "a character the alphabet does not write, on the profile listing",
            uri: "/profiles".to_string(),
            token: "not a token".to_string(),
            constraint: Some("base64Character"),
            problems: Vec::new(),
        },
        TokenCase {
            case: "the same, on the catalog listing",
            uri: "/extensions".to_string(),
            token: "not+a+token".to_string(),
            constraint: Some("base64Character"),
            problems: Vec::new(),
        },
        TokenCase {
            case: "a length that leaves a final group of one character",
            uri: "/profiles".to_string(),
            token: "t".repeat(1025),
            constraint: Some("base64Character"),
            problems: Vec::new(),
        },
        TokenCase {
            case: "a rendering far longer than any token this service mints",
            uri: "/profiles".to_string(),
            token: "t".repeat(2048),
            constraint: None,
            problems: vec!["CORRUPTED"],
        },
        TokenCase {
            case: "a rendering of the alphabet that names no position",
            uri: "/profiles".to_string(),
            token: "nextplease".to_string(),
            constraint: None,
            problems: vec!["CORRUPTED"],
        },
        TokenCase {
            case: "the same, on a version history",
            uri: format!("/extensions/{}/versions", uri_label(SECRETS_EXTENSION)),
            token: "nextplease".to_string(),
            constraint: None,
            problems: vec!["CORRUPTED"],
        },
    ];

    for TokenCase {
        case,
        uri,
        token,
        constraint,
        problems,
    } in rows
    {
        let (status, refused) = call(
            &router,
            "GET",
            &format!("{uri}?nextToken={}", uri_label(&token)),
            None,
        )
        .await;
        assert_validation_envelope(case, status, &refused);
        let stated: Vec<String> = field_constraints(&refused)
            .into_iter()
            .map(|(field, _, constraint)| {
                assert_eq!(field, "nextToken", "case {case:?}: got {refused}");
                constraint
            })
            .collect();
        assert_eq!(
            stated.first().map(String::as_str),
            constraint,
            "case {case:?}: the first constraint stated, got {refused}"
        );
        let named: Vec<String> = semantic_errors(&refused)
            .into_iter()
            .map(|(problem, item, _)| {
                assert_eq!(item, "nextToken", "case {case:?}: got {refused}");
                problem
            })
            .collect();
        assert_eq!(named, problems, "case {case:?}: got {refused}");
        assert!(
            !refused.to_string().contains(&token),
            "case {case:?}: a token is opaque and is never echoed, got {refused}"
        );
    }
}

/// One request that sets a union-typed input member other than exactly once.
struct UnionCase {
    case: &'static str,
    method: &'static str,
    /// The request's own path, built from the profile the suite created.
    path: String,
    body: Value,
    /// The `item` the refusal names, the dotted path of the union.
    item: String,
    /// The members the request set, which the refusal's `value` names — in the order this
    /// case writes them, which the assertion does not depend on (the request states them in
    /// whatever order its own encoder wrote its keys).
    members: Vec<&'static str>,
}

/// The member names a refusal's bracketed `value` lists, sorted, so a comparison does not
/// depend on the order the request's own encoder wrote the union's keys in.
fn listed_members(value: &str) -> Vec<String> {
    let listed = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or_default();
    let mut members: Vec<String> = listed
        .split(',')
        .map(|member| member.trim().to_string())
        .filter(|member| !member.is_empty())
        .collect();
    members.sort_unstable();
    members
}

/// RULE: a union carries one member, so a request that sets TWO of them states no value the
/// shape can carry and is refused with the modelled `ValidationException` whose `semanticError`
/// names the problem `REQUIRES_EXACTLY_ONE_MEMBER`, the dotted path of the offending union,
/// and the members the request did set, bracketed and comma-separated. So is a union carried
/// with NO member as the ENTRY of a map, whose key the request states as well and which
/// therefore cannot be read as a member the request left out.
///
/// The rows span what the rule generalises over: which union it is and where it sits (a
/// profile's nested defaults, an entry's interface map), which members were set, and which
/// operation carried it. A union carried with no member as the MEMBER of a record makes no
/// choice rather than an impossible one, and is served — `unstated_union_members` asserts
/// that.
#[tokio::test]
async fn a_union_set_other_than_once_is_a_semantic_problem() {
    let router = emulator();
    let profile = create_profile(&router, "union-arity").await;
    let profile_id = id_of(&profile);
    // What the create left the profile holding, which every refused update below must leave
    // exactly as it is.
    let (_, before) = call(&router, "GET", &format!("/profiles/{profile_id}"), None).await;
    let defaults_path = "extensionDefaults.interfaceDefaults.http.authentication".to_string();

    let rows = [
        UnionCase {
            case: "two authentication members on a profile update",
            method: "PATCH",
            path: format!("/profiles/{profile_id}"),
            body: json!({
                "extensionDefaults": {
                    "interfaceDefaults": {
                        "http": { "authentication": { "none": true, "runtimeCredentials": {} } }
                    }
                }
            }),
            item: defaults_path.clone(),
            members: vec!["none", "runtimeCredentials"],
        },
        UnionCase {
            case: "two of the other authentication members, on a create",
            method: "POST",
            path: "/profiles".to_string(),
            body: json!({
                "name": "union-create",
                "extensionDefaults": {
                    "interfaceDefaults": {
                        "http": {
                            "authentication": {
                                "runtimeCredentials": {},
                                "extensionKey": { "secretKey": { "literal": "s3cret" } }
                            }
                        }
                    }
                }
            }),
            item: defaults_path,
            members: vec!["extensionKey", "runtimeCredentials"],
        },
        UnionCase {
            case: "two authentication members inside an entry's interface options",
            method: "POST",
            path: format!("/profiles/{profile_id}/entries"),
            body: json!({
                "extensionIdentifier": SECRETS_EXTENSION,
                "approve": ["secretsmanager"],
                "interfaces": {
                    "httpApi": {
                        "http": {
                            "authentication": { "none": true, "runtimeCredentials": {} },
                        },
                    },
                },
            }),
            item: "interfaces.httpApi.http.authentication".to_string(),
            members: vec!["none", "runtimeCredentials"],
        },
        UnionCase {
            case: "an entry's interface options with no member set",
            method: "POST",
            path: format!("/profiles/{profile_id}/entries"),
            body: json!({
                "extensionIdentifier": SECRETS_EXTENSION,
                "approve": ["secretsmanager"],
                "interfaces": { "httpApi": {} }
            }),
            item: "interfaces.httpApi".to_string(),
            members: Vec::new(),
        },
    ];

    for UnionCase {
        case,
        method,
        path,
        body,
        item,
        members,
    } in rows
    {
        let (status, refused) = call(&router, method, &path, Some(&body)).await;
        assert_validation_envelope(case, status, &refused);
        let stated = semantic_errors(&refused);
        let [(problem, named, listed)] = &stated[..] else {
            panic!("case {case:?}: expected one semanticError, got {refused}");
        };
        assert_eq!(
            (problem.as_str(), named.as_str()),
            ("REQUIRES_EXACTLY_ONE_MEMBER", item.as_str()),
            "case {case:?}: got {refused}"
        );
        // The members the request set, bracketed and comma-separated — and no value at all
        // where it set none, since there is then nothing that caused the problem.
        let mut expected: Vec<String> =
            members.iter().map(|member| (*member).to_string()).collect();
        expected.sort_unstable();
        assert_eq!(
            listed_members(listed),
            expected,
            "case {case:?}: got {refused}"
        );
        assert_eq!(
            listed.is_empty(),
            members.is_empty(),
            "case {case:?}: a request that set no member has no value to name, got {refused}"
        );
        assert!(
            members.is_empty() || (listed.starts_with('[') && listed.ends_with(']')),
            "case {case:?}: the members are named as a bracketed list, got {refused}"
        );
    }

    // The profile is unchanged: a refused update writes nothing.
    let (status, read) = call(&router, "GET", &format!("/profiles/{profile_id}"), None).await;
    assert_eq!(status, 200, "read the profile back, got {read}");
    assert_eq!(
        read, before,
        "a refused update leaves the profile exactly as it was, got {read}"
    );

    // And a union that DOES carry exactly one member is served, so the rows above refuse the
    // arity and not the member.
    let (status, updated) = call(
        &router,
        "PATCH",
        &format!("/profiles/{profile_id}"),
        Some(&json!({
            "extensionDefaults": {
                "interfaceDefaults": { "http": { "authentication": { "none": true } } }
            }
        })),
    )
    .await;
    assert_eq!(status, 200, "one member is a value, got {status} {updated}");
    assert_eq!(
        updated["extensionDefaults"]["interfaceDefaults"]["http"]["authentication"],
        json!({ "none": true }),
        "the stored default is the member the request set, got {updated}"
    );
}

/// RULE: a union-typed member the request carries with EXACTLY ONE member, and a request that
/// carries no union at all, are served — the refusal above is about the arity and about
/// nothing else.
///
/// The rows span what the rule generalises over: each member of the authentication union, a
/// nested union inside one of them, the structures above the union carried empty, and a
/// request that reaches no union.
#[tokio::test]
async fn a_union_carrying_one_member_is_served() {
    let router = emulator();
    let profile = create_profile(&router, "union-served").await;
    let profile_id = id_of(&profile);

    // (case, the body the update carries)
    let rows: Vec<(&str, Value)> = vec![
        (
            "the none member",
            json!({ "extensionDefaults": { "interfaceDefaults": { "http": {
                "authentication": { "none": true }
            } } } }),
        ),
        (
            "the runtime-credentials member",
            json!({ "extensionDefaults": { "interfaceDefaults": { "http": {
                "authentication": { "runtimeCredentials": {} }
            } } } }),
        ),
        (
            "the extension-key member, carrying nothing of its own",
            json!({ "extensionDefaults": { "interfaceDefaults": { "http": {
                "authentication": { "extensionKey": {} }
            } } } }),
        ),
        (
            "the extension-key member, carrying one member of its own nested union",
            json!({ "extensionDefaults": { "interfaceDefaults": { "http": {
                "authentication": { "extensionKey": { "secretKey": {
                    "literal": "abcdefghijklmnop"
                } } }
            } } } }),
        ),
        (
            "the structure above the union, carried empty",
            json!({ "extensionDefaults": { "interfaceDefaults": { "http": {} } } }),
        ),
        (
            "the structure above that one, carried empty",
            json!({ "extensionDefaults": { "interfaceDefaults": {} } }),
        ),
        (
            "the defaults themselves, carried empty",
            json!({ "extensionDefaults": {} }),
        ),
        (
            "a request that reaches no union at all",
            json!({ "description": "a profile that sets no interface defaults" }),
        ),
    ];

    for (case, body) in rows {
        let (status, answer) = call(
            &router,
            "PATCH",
            &format!("/profiles/{profile_id}"),
            Some(&body),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {answer}"
        );
    }
}

/// One `resourceArn` the tagging surface is addressed with, and how it is answered.
struct TagArnCase {
    case: &'static str,
    method: &'static str,
    /// The query the request carries beside the ARN label.
    query: &'static str,
    body: Option<Value>,
}

/// RULE: a `resourceArn` that does not satisfy the ARN grammar the model declares is an
/// input defect — the resource-tagging layer in front of this service refuses it with its
/// fixed bad-request sentence, before any resource is looked up — and never the not-found a
/// well-formed ARN naming an absent resource earns.
///
/// The rows span what the rule generalises over: which of the three ARN-addressed operations
/// carried the value, and how the ARN leaves the grammar (its resource field, its account
/// field, its length).
#[tokio::test]
async fn an_arn_outside_the_modelled_grammar_is_refused_before_any_lookup() {
    let router = emulator();
    let profile = create_profile(&router, "arn-grammar").await;
    let profile_id = id_of(&profile);

    let operations = [
        TagArnCase {
            case: "a tag write",
            method: "POST",
            query: "",
            body: Some(json!({ "tags": { "env": "prod" } })),
        },
        TagArnCase {
            case: "a tag read",
            method: "GET",
            query: "",
            body: None,
        },
        TagArnCase {
            case: "a tag removal",
            method: "DELETE",
            query: "?tagKeys=env",
            body: None,
        },
    ];
    // (case, the ARN the request addresses)
    let arns: Vec<(&str, String)> = vec![
        (
            "a resource field the production does not admit",
            format!("arn:aws:cloudextensions:{REGION}:{ACCOUNT}:Profiles/{profile_id}"),
        ),
        (
            "no resource path at all",
            format!("arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles"),
        ),
        (
            "an account field that is neither an id nor the published token",
            format!("arn:aws:cloudextensions:{REGION}:not-an-account:profiles/{profile_id}"),
        ),
        (
            "a value past the published length",
            format!(
                "arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/{}",
                "a".repeat(1100)
            ),
        ),
    ];

    for TagArnCase {
        case: operation,
        method,
        query,
        body,
    } in &operations
    {
        for (case, arn) in &arns {
            let (status, refused) = call(
                &router,
                method,
                &format!("/tags/{}{query}", uri_label(arn)),
                body.as_ref(),
            )
            .await;
            let case = format!("{operation} addressed with {case}");
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "BadRequestException",
                "case {case:?}: the layer's own class, got {refused}"
            );
            assert_eq!(
                error_message(&refused),
                "Invalid input resource arn",
                "case {case:?}: got {refused}"
            );
            assert!(
                !refused.to_string().contains(arn.as_str()),
                "case {case:?}: the sentence is fixed text and echoes no value, got {refused}"
            );
        }
    }

    // A well-formed ARN naming a profile that is not there is still the layer's not-found,
    // so the rows above refuse the value and not the surface.
    let (status, missing) = call(
        &router,
        "GET",
        &format!(
            "/tags/{}",
            uri_label(&format!(
                "arn:aws:cloudextensions:{REGION}:{ACCOUNT}:profiles/aaaaaaaaaa"
            ))
        ),
        None,
    )
    .await;
    assert_eq!(
        (status, error_code(&missing)),
        (404, "NotFoundException".to_string()),
        "a well-formed ARN naming nothing is the layer's not-found, got {missing}"
    );
}
