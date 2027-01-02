// SPDX-License-Identifier: CC0-1.0

//! Which ALIAS NAMES `CreateAlias` admits, driven end-to-end over the wire (`awsJson1_1`,
//! `POST /` with `X-Amz-Target: TrentService.<Operation>`) through the shared
//! [`super::harness`].
//!
//! The rule under test: **an alias name a caller may create is one written with the
//! characters the member's own sentence admits — "it can contain only alphanumeric
//! characters, forward slashes (/), underscores (_), and dashes (-)"
//! (`smithy_query(query="doc",shape="CreateAliasRequest",member="AliasName")`), which is
//! NARROWER than `AliasNameType`'s modelled `@pattern(^[a-zA-Z0-9:/_-]+$)` — and is outside
//! the namespace AWS reserves for the keys it manages, "the alias name cannot begin with
//! alias/aws/" (same member), a PREFIX compared without regard to case, because a namespace
//! is one namespace however its letters are cased.** A name outside either rule creates
//! NOTHING: the alias store is left as it was, so the listing that follows reports only the
//! aliases that were admitted.
//!
//! The two rules are answered by different error classes, because they are different kinds
//! of refusal: a name carrying a character an alias name does not carry is a malformed
//! request (HTTP 400 `ValidationException`, naming the value the request sent), while the
//! reserved namespace is a well-formed name that is not the caller's to take (HTTP 400
//! `NotAuthorizedException`, whose sentence is fixed text).
//!
//! The rows span what the rules generalise over: the CASE each letter of the reserved
//! prefix is written in, the characters a name carries (every character class the member
//! admits, and each character the modelled pattern admits that the member does not), and
//! where in the name such a character sits.

use serde_json::json;

use super::harness::{
    alias_arn, call, create_key, error_code, error_message, ok, router, text, REGION,
};

/// How KMS words the refusal of a customer alias in the reserved namespace: entirely FIXED
/// text, naming neither the alias nor the key.
const RESERVED_NAMESPACE_MESSAGE: &str =
    "The alias name for a customer managed CMK cannot begin with alias/aws/.";

/// The rest of the sentence KMS words the refusal of a name carrying a character an alias
/// name does not carry with, after the name itself.
const INVALID_CHARACTERS_SENTENCE: &str = " contains invalid characters for an alias";

/// The aliases this endpoint reports for `key_id`, by name, in the order the listing gives.
async fn listed_names(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    key_id: &str,
) -> Vec<String> {
    let answer = ok(router, "ListAliases", &json!({"KeyId": key_id})).await;
    answer["Aliases"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: ListAliases reports a page, got {answer}"))
        .iter()
        .map(|entry| text(case, entry, "AliasName"))
        .collect()
}

/// The reserved namespace is a PREFIX compared without regard to case: every spelling of
/// `alias/aws/` names it, and a name that merely begins with those letters without the
/// second separator is a name of the caller's own.
#[tokio::test]
async fn the_reserved_namespace_is_refused_however_its_letters_are_cased() {
    let router = router();
    let metadata = create_key(&router, &json!({"Description": "reserved namespace"})).await;
    let key_id = text("setup", &metadata, "KeyId");

    // (case, the alias name, whether the caller may create it). The refused rows differ in
    // the CASE of each letter of the reserved prefix — lower, upper, mixed, and the
    // separator's neighbours — and the admitted rows are names that merely start with the
    // same letters.
    let rows: Vec<(&str, String, bool)> = vec![
        ("the prefix as the member writes it", "alias/aws/probe".to_string(), false),
        ("the service name upper case", "alias/AWS/probe".to_string(), false),
        ("the service name in mixed case", "alias/Aws/probe".to_string(), false),
        ("the service name with a capital in the middle", "alias/aWs/probe".to_string(), false),
        ("a deeper name under the namespace", "alias/aws/team/probe".to_string(), false),
        ("the namespace with nothing after it", "alias/aws/".to_string(), false),
        // A name that only BEGINS with the same letters is the caller's own: the reserved
        // prefix ends with a separator.
        ("a name beginning with the letters of the prefix", "alias/awsome".to_string(), true),
        ("a name whose second segment is not the prefix", "alias/aws-probe".to_string(), true),
        ("a name with aws deeper in it", "alias/probe/aws/key".to_string(), true),
    ];

    let mut created: Vec<String> = Vec::new();
    for (case, alias_name, admitted) in rows {
        let (status, payload) = call(
            &router,
            REGION,
            "CreateAlias",
            &json!({"AliasName": &alias_name, "TargetKeyId": &key_id}),
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: {alias_name} is the caller's own name to take, got {status} \
                 with {payload}"
            );
            created.push(alias_name);
            continue;
        }
        assert_eq!(
            (status, error_code(&payload).as_str(), error_message(&payload).as_str()),
            (400, "NotAuthorizedException", RESERVED_NAMESPACE_MESSAGE),
            "case {case:?}: expected the reserved-namespace refusal, got {status} with \
             {payload}"
        );
    }

    // Nothing the reserved rows asked for was written: the key carries exactly the names
    // that were admitted.
    assert_eq!(
        listed_names(&router, "after the reserved names", &key_id).await,
        created,
        "case after the reserved names: the key must carry only the admitted aliases"
    );
}

/// A name carrying a character an alias name does not carry is refused as the malformed
/// request it is, by a sentence that names the value the request sent — and a name written
/// with every character class the member admits is created and resolves to its key.
#[tokio::test]
async fn a_name_is_written_with_the_characters_the_member_admits() {
    let router = router();
    let metadata = create_key(&router, &json!({"Description": "alias characters"})).await;
    let key_id = text("setup", &metadata, "KeyId");
    let key_arn = text("setup", &metadata, "Arn");

    // (case, the alias name, whether the caller may create it). The admitted rows span the
    // character classes the member names and the shapes a name takes; the refused rows are
    // the characters `AliasNameType`'s modelled pattern admits that the member's sentence
    // does not (`:`), at the start, in the middle and at the end of the name.
    let rows: Vec<(&str, String, bool)> = vec![
        ("letters of both cases", "alias/MixedCase".to_string(), true),
        ("digits", "alias/0123456789".to_string(), true),
        ("every class the member names", "alias/Aa0_-/x".to_string(), true),
        ("one character after the prefix", "alias/a".to_string(), true),
        (
            "the longest name the modelled length allows",
            format!("alias/{}", "n".repeat(250)),
            true,
        ),
        ("a colon after the name", "alias/probe:".to_string(), false),
        ("a colon inside the name", "alias/pro:be".to_string(), false),
        ("a colon right after the prefix", "alias/:probe".to_string(), false),
        ("a name of colons alone", "alias/:::".to_string(), false),
        ("a colon in a deeper segment", "alias/team/pro:be".to_string(), false),
    ];

    let mut created: Vec<String> = Vec::new();
    for (case, alias_name, admitted) in rows {
        let (status, payload) = call(
            &router,
            REGION,
            "CreateAlias",
            &json!({"AliasName": &alias_name, "TargetKeyId": &key_id}),
        )
        .await;
        if admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: {alias_name} is written with the characters an alias name \
                 carries, got {status} with {payload}"
            );
            // The name really is the key's now: it resolves to the key it was given.
            let described = ok(&router, "DescribeKey", &json!({"KeyId": &alias_name})).await;
            assert_eq!(
                text(case, &described["KeyMetadata"], "Arn"),
                key_arn,
                "case {case:?}: the created alias must resolve to its target key"
            );
            created.push(alias_name);
            continue;
        }
        let expected = format!("{alias_name}{INVALID_CHARACTERS_SENTENCE}");
        assert_eq!(
            (
                status,
                error_code(&payload).as_str(),
                error_message(&payload).as_str()
            ),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected the refusal to name the value the request sent, got \
             {status} with {payload}"
        );
    }

    // A refused name was never created, so it resolves to nothing and the listing carries
    // only the admitted names.
    let listed = listed_names(&router, "after the refused names", &key_id).await;
    assert_eq!(
        listed, created,
        "case after the refused names: the key must carry only the admitted aliases"
    );
    let (status, payload) = call(
        &router,
        REGION,
        "DescribeKey",
        &json!({"KeyId": "alias/pro:be"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a refused name as an identifier: a name nothing created resolves to nothing, \
         got {status} with {payload}"
    );

    // The aliases that were created are the account's own, reported under the alias ARN of
    // this endpoint.
    for alias_name in &created {
        let answer = ok(&router, "ListAliases", &json!({"KeyId": &key_id})).await;
        let entry = answer["Aliases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|entry| entry["AliasName"] == json!(alias_name))
            .unwrap_or_else(|| panic!("case {alias_name}: the listing reports it, got {answer}"));
        assert_eq!(
            text(alias_name, &entry, "AliasArn"),
            alias_arn(REGION, alias_name),
            "case {alias_name}: expected the alias ARN of this endpoint, got {entry}"
        );
    }
}
