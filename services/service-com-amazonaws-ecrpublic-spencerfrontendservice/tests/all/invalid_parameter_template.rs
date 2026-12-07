// SPDX-License-Identifier: CC0-1.0

//! The `$.message` ECR Public states for a request the framework refused before any
//! handler ran, driven end to end over the wire.
//!
//! The rule under test: a request that falls outside a constraint the model declares is
//! refused with 400 `InvalidParameterException` — the one client-input error this model
//! declares — whose message is ECR Public's own template over the MEMBER and the RULE
//! alone: `Invalid parameter at '<member path>' failed to satisfy constraint:
//! '<requirement>'`, one clause per refused member (joined with `; ` when a request
//! refuses several), with the rejected value never interpolated and no "N validation
//! error(s) detected" preamble.
//!
//! Both halves of a clause are a deterministic function of the request and the model — the
//! member's dotted path, and the constraint the value fell outside of — so every row's
//! expectation is BUILT from the constraint the model declares (`smithy_query(query=
//! "shape", shape="RegistryDisplayName" | "RepositoryName" | "MaxResults" |
//! "ImageIdentifierList" | "ImageTag")`) rather than copied from a recording. The rows
//! span the class the template generalises over: each kind of constraint a member can
//! fail (a length floor and ceiling, a pattern, a numeric range, an absent required
//! member, a collection's entry count), at the top level and nested inside a list
//! element, over several operations.
//!
//! The `@pattern` half of that template carries a rule of its own, pinned over every
//! pattern-constrained value class this model declares
//! ([`the_expression_a_pattern_clause_states_is_the_model_s_without_its_anchors_or_a_slash_escape`]):
//! the expression a clause quotes is the member's modelled expression as the SERVICE writes
//! it — without the `^` / `$` the model anchors with, and with a `/` written bare, since a
//! slash is not a regular-expression metacharacter and `\/` matches the same character —
//! while every other escape stays, because dropping one would change what the expression
//! matches. Which values are ADMITTED is untouched by how the expression is stated, which
//! the last test here drives from both sides.

use serde_json::{json, Value};

use crate::repository_image_lifecycle::{call, service};

/// The clause ECR Public states for one refused member.
fn clause(path: &str, requirement: &str) -> String {
    format!("Invalid parameter at '{path}' failed to satisfy constraint: '{requirement}'")
}

/// The `$.message` of a request refused with `InvalidParameterException`, asserting the
/// status and the wire code first.
async fn refusal_message(operation: &str, body: Value, case: &str) -> String {
    let router = service();
    let (status, parsed) = call(&router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {parsed}"
    );
    let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
    assert!(
        wire_type.contains("InvalidParameterException"),
        "case {case:?}: expected InvalidParameterException, got {wire_type:?} in {parsed}"
    );
    parsed["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string $.message, got {parsed}"))
        .to_string()
}

#[tokio::test]
async fn a_refused_member_is_stated_as_the_member_and_the_rule_it_failed() {
    // The expression a `RepositoryName` pattern failure states: the modelled naming
    // grammar (`smithy_query(query="shape", shape="RepositoryName")`) with its anchors
    // dropped and its slash written bare, which is how this service states an expression
    // (pinned over every pattern-constrained class below).
    let repository_pattern =
        r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*";

    // (case, operation, request, the ONE clause the message must be)
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            // `RegistryDisplayName` is `@length(0..100)`.
            "a display name one character past the ceiling",
            "PutRegistryCatalogData",
            json!({"displayName": "x".repeat(101)}),
            clause(
                "displayName",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            "a display name far past the ceiling",
            "PutRegistryCatalogData",
            json!({"displayName": "d".repeat(4096)}),
            clause(
                "displayName",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            "a display name past the ceiling in multi-byte characters",
            "PutRegistryCatalogData",
            json!({"displayName": "名".repeat(101)}),
            clause(
                "displayName",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            // `RepositoryName` is `@length(2..205)`.
            "a repository name below the length floor",
            "CreateRepository",
            json!({"repositoryName": "a"}),
            clause(
                "repositoryName",
                "Member must have length greater than or equal to 2",
            ),
        ),
        (
            "a repository name past the length ceiling",
            "CreateRepository",
            json!({"repositoryName": "z".repeat(206)}),
            clause(
                "repositoryName",
                "Member must have length less than or equal to 205",
            ),
        ),
        (
            "a repository name outside the modelled pattern",
            "CreateRepository",
            json!({"repositoryName": "Not_A/Valid Name"}),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            "a repository name outside the pattern on a read",
            "DescribeImages",
            json!({"repositoryName": "UPPER"}),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            "a repository name outside the pattern inside a reader's name list",
            "DescribeRepositories",
            json!({"repositoryNames": ["UPPER_AND!"]}),
            clause(
                "repositoryName",
                &format!("must satisfy regular expression '{repository_pattern}'"),
            ),
        ),
        (
            // `MaxResults` is `@range(1..1000)`.
            "a page size below the range floor",
            "DescribeRepositories",
            json!({"maxResults": 0}),
            clause(
                "maxResults",
                "Member must have value greater than or equal to 1",
            ),
        ),
        (
            "a page size past the range ceiling",
            "DescribeRepositories",
            json!({"maxResults": 1001}),
            clause(
                "maxResults",
                "Member must have value less than or equal to 1000",
            ),
        ),
        (
            // `ImageIdentifierList` is `@length(1..100)`.
            "more image identifiers than the list admits",
            "BatchDeleteImage",
            json!({
                "repositoryName": "probe",
                "imageIds": (0..101).map(|i| json!({"imageTag": format!("v{i}")})).collect::<Vec<Value>>(),
            }),
            clause(
                "imageIds",
                "Member must have length less than or equal to 100",
            ),
        ),
        (
            "an empty image identifier list",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": []}),
            clause(
                "imageIds",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            // `ImageIdentifier$imageTag` is `@length(1..300)`: a nested member, whose
            // path names the list, the 1-based element and the member.
            "an empty image tag inside a list element",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": [{"imageTag": ""}]}),
            clause(
                "imageIds.1.member.imageTag",
                "Member must have length greater than or equal to 1",
            ),
        ),
        (
            "an over-long image tag in the second list element",
            "BatchDeleteImage",
            json!({
                "repositoryName": "probe",
                "imageIds": [{"imageTag": "ok"}, {"imageTag": "t".repeat(301)}],
            }),
            clause(
                "imageIds.2.member.imageTag",
                "Member must have length less than or equal to 300",
            ),
        ),
        (
            // `RepositoryCatalogDataInput$description` is `@length(0..1024)`.
            "an over-long catalog description",
            "PutRepositoryCatalogData",
            json!({
                "repositoryName": "probe",
                "catalogData": {"description": "c".repeat(1025)},
            }),
            clause(
                "catalogData.description",
                "Member must have length less than or equal to 1024",
            ),
        ),
    ];

    for (case, operation, body, expected) in rows {
        let actual = refusal_message(operation, body, case).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_refusal_names_the_member_and_never_the_value_it_rejected() {
    // Rows whose rejected value is a string a message could echo: each one is long or
    // distinctive enough that its presence in the message is unmistakable.
    let rows: Vec<(&str, &str, Value, String, &str)> = vec![
        (
            "a display name past the ceiling",
            "PutRegistryCatalogData",
            json!({"displayName": "secret-display-name-".repeat(10)}),
            "secret-display-name-".repeat(10),
            "displayName",
        ),
        (
            "a repository name outside the pattern",
            "CreateRepository",
            json!({"repositoryName": "Secret/Repository Name"}),
            "Secret/Repository Name".to_string(),
            "repositoryName",
        ),
        (
            "an over-long image tag",
            "BatchDeleteImage",
            json!({"repositoryName": "probe", "imageIds": [{"imageTag": "tag-secret".repeat(40)}]}),
            "tag-secret".repeat(40),
            "imageIds.1.member.imageTag",
        ),
        (
            "an over-long catalog description",
            "PutRepositoryCatalogData",
            json!({
                "repositoryName": "probe",
                "catalogData": {"description": "description-secret".repeat(100)},
            }),
            "description-secret".repeat(100),
            "catalogData.description",
        ),
    ];

    for (case, operation, body, rejected, path) in rows {
        let actual = refusal_message(operation, body, case).await;
        assert!(
            !actual.contains(&rejected),
            "case {case:?}: the message must not echo the rejected value, got {actual:?}"
        );
        assert!(
            actual.starts_with(&format!("Invalid parameter at '{path}' ")),
            "case {case:?}: the message must open with the member at fault, got {actual:?}"
        );
        // The framework's own envelope is what this template replaces: neither its
        // preamble nor its `Value '<v>' at` clause may survive.
        assert!(
            !actual.contains("validation error"),
            "case {case:?}: the message must carry no validation-error preamble, got {actual:?}"
        );
        assert!(
            !actual.contains("Value "),
            "case {case:?}: the message must not state the value at all, got {actual:?}"
        );
        // The message is bounded by the member path and the rule, never by the request.
        assert!(
            actual.len() < 200,
            "case {case:?}: the message must not grow with the request, got {} characters \
             in {actual:?}",
            actual.len()
        );
    }
}

#[tokio::test]
async fn an_absent_required_member_is_stated_as_a_member_that_must_not_be_null() {
    // (case, operation, request, the member the refusal must name)
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        ("no repositoryName at all", "CreateRepository", json!({}), "repositoryName"),
        (
            "no imageIds beside a repositoryName",
            "BatchDeleteImage",
            json!({"repositoryName": "probe"}),
            "imageIds",
        ),
        (
            "no layerDigests beside the upload it names",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "probe",
                "uploadId": "0123abcd-4567-89ef-0123-456789abcdef",
            }),
            "layerDigests",
        ),
        (
            "no catalogData on a repository catalog write",
            "PutRepositoryCatalogData",
            json!({"repositoryName": "probe"}),
            "catalogData",
        ),
    ];

    for (case, operation, body, member) in rows {
        let actual = refusal_message(operation, body, case).await;
        let expected = clause(member, "Member must not be null");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[tokio::test]
async fn a_request_refusing_two_members_states_one_clause_for_each() {
    // A name that is both below the length floor and outside the pattern, plus a page
    // size outside the range: three refused members on one request, each stated once.
    let case = "a name failing two constraints beside a bad page size";
    let actual = refusal_message(
        "DescribeImages",
        json!({"repositoryName": "", "maxResults": 0, "imageIds": [{"imageTag": ""}]}),
        case,
    )
    .await;

    // The template is per MEMBER, so the message is the clauses joined — whatever order
    // the validating walk reports them in.
    let mut stated: Vec<&str> = actual.split("; ").collect();
    stated.sort_unstable();
    let mut expected = [
        clause(
            "repositoryName",
            "Member must have length greater than or equal to 2",
        ),
        clause(
            "repositoryName",
            &format!(
                "must satisfy regular expression \
                 '{}'",
                r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*"
            ),
        ),
        clause(
            "maxResults",
            "Member must have value greater than or equal to 1",
        ),
        clause(
            "imageIds.1.member.imageTag",
            "Member must have length greater than or equal to 1",
        ),
    ];
    expected.sort_unstable();
    let expected_refs: Vec<&str> = expected.iter().map(String::as_str).collect();
    assert_eq!(
        stated, expected_refs,
        "case {case:?}: expected one clause per refused member, got {actual:?}"
    );
}

/// The `@pattern` each value class this model constrains declares, as the MODEL spells it.
/// Source: `smithy_query(query="shape", shape="RepositoryName,UploadId,LayerDigest,\
/// RegistryAliasName,PublisherReportId,RegistryId")` — the six constrained classes this
/// model carries, and the only ones a `@pattern` clause can be stated for.
const REPOSITORY_NAME_PATTERN: &str =
    r"^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$";
const UPLOAD_ID_PATTERN: &str =
    "^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$";
const LAYER_DIGEST_PATTERN: &str = "^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$";
const REGISTRY_ALIAS_PATTERN: &str = r"^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$";
const PUBLISHER_REPORT_ID_PATTERN: &str = "^[a-z0-9]+$";
const REGISTRY_ID_PATTERN: &str = "^[0-9]{12}$";

/// Each of those classes paired with the expression a refusal states for it: the model's
/// own expression with the `^` / `$` dropped and `\/` written as the bare `/` it matches,
/// every other escape kept (`\.` stays in the naming grammar, and the registry alias keeps
/// its non-capturing group).
const PATTERN_CLASSES: [(&str, &str); 6] = [
    (
        REPOSITORY_NAME_PATTERN,
        r"[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*",
    ),
    (
        UPLOAD_ID_PATTERN,
        "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}",
    ),
    (LAYER_DIGEST_PATTERN, "[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+"),
    (
        REGISTRY_ALIAS_PATTERN,
        r"[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*",
    ),
    (PUBLISHER_REPORT_ID_PATTERN, "[a-z0-9]+"),
    (REGISTRY_ID_PATTERN, "[0-9]{12}"),
];

/// The expression a clause states for the class the model spells `modelled`.
fn stated_expression(modelled: &str) -> &'static str {
    PATTERN_CLASSES
        .iter()
        .find(|(source, _)| *source == modelled)
        .map(|(_, stated)| *stated)
        .unwrap_or_else(|| panic!("{modelled:?} is one of the classes the model constrains"))
}

/// The requirement a `@pattern` clause states for that class.
fn pattern_requirement(modelled: &str) -> String {
    format!(
        "must satisfy regular expression '{}'",
        stated_expression(modelled)
    )
}

#[tokio::test]
async fn the_expression_a_pattern_clause_states_is_the_model_s_without_its_anchors_or_a_slash_escape(
) {
    // (case, operation, request, the member the clause names, the class it fails)
    // One row per pattern-constrained class, and for the one class several members target,
    // one row per KIND of member carrying it: a writer's, a reader's, and an entry of a
    // reader's list. Every other member of each request is well formed, so each message is
    // the one clause.
    let rows: Vec<(&str, &str, Value, &str, &str)> = vec![
        (
            "a repository name on a writer",
            "CreateRepository",
            json!({"repositoryName": "Invalid_Name!!probe"}),
            "repositoryName",
            REPOSITORY_NAME_PATTERN,
        ),
        (
            "a repository name on a reader",
            "DescribeImages",
            json!({"repositoryName": "UPPER/name"}),
            "repositoryName",
            REPOSITORY_NAME_PATTERN,
        ),
        (
            "an entry of a reader's name list",
            "DescribeRepositories",
            json!({"repositoryNames": ["Bad!Name"]}),
            "repositoryName",
            REPOSITORY_NAME_PATTERN,
        ),
        (
            "an upload id",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "team/app",
                "uploadId": "not-an-upload-id",
                "layerDigests": ["sha256:0123456789abcdef"],
            }),
            "uploadId",
            UPLOAD_ID_PATTERN,
        ),
        (
            "a layer digest inside the list that carries it",
            "CompleteLayerUpload",
            json!({
                "repositoryName": "team/app",
                "uploadId": "0123abcd-4567-89ef-0123-456789abcdef",
                "layerDigests": ["not-a-digest"],
            }),
            "layerDigests.1.member",
            LAYER_DIGEST_PATTERN,
        ),
        (
            "a registry alias",
            "DescribeEntitledImages",
            json!({"registryAlias": "Bad_Alias", "repositoryName": "team/app"}),
            "registryAlias",
            REGISTRY_ALIAS_PATTERN,
        ),
        (
            "a publisher report id",
            "GetDownloadUrlForPublisherReport",
            json!({"reportId": "NOT-A-REPORT"}),
            "reportId",
            PUBLISHER_REPORT_ID_PATTERN,
        ),
        (
            "a registry id",
            "DescribeRepositories",
            json!({"registryId": "not-an-account"}),
            "registryId",
            REGISTRY_ID_PATTERN,
        ),
    ];

    for (case, operation, body, member, modelled) in rows {
        let actual = refusal_message(operation, body, case).await;
        let expected = clause(member, &pattern_requirement(modelled));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The model's own spelling of the expression — its anchors, and the backslash it
        // writes before the slash — is what must NOT reach the wire.
        assert!(
            !actual.contains(modelled),
            "case {case:?}: the clause must not quote the model's own spelling \
             {modelled:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(r"\/"),
            "case {case:?}: a slash in the stated expression carries no backslash, got \
             {actual:?}"
        );
    }
}

#[tokio::test]
async fn how_the_expression_is_stated_does_not_change_which_names_are_admitted() {
    let router = service();

    // The forms the modelled naming grammar admits, differing along the separator between
    // two runs and along how many namespacing slashes the name carries
    // (`smithy_query(query="shape", shape="RepositoryName")`).
    let admitted = [
        ("the shortest run", "ab"),
        ("a dot separator", "a.b"),
        ("an underscore separator", "a_b"),
        ("a double underscore separator", "a__b"),
        ("a run of hyphens", "a--b"),
        ("one namespacing slash", "team/app"),
        ("two namespacing slashes", "team/sub/app"),
        ("every separator form at once", "a1/b2.c3_d4__e5--f6"),
    ];
    for (case, name) in admitted {
        let created = call(&router, "CreateRepository", json!({"repositoryName": name})).await;
        assert_eq!(
            created.0, 200,
            "case {case:?}: expected the modelled pattern to admit {name:?}, got {} with {}",
            created.0, created.1
        );
        let (status, listed) = call(
            &router,
            "DescribeRepositories",
            json!({"repositoryNames": [name]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the created repository to be readable, got {status} \
             with {listed}"
        );
        let read_back: Vec<&str> = listed["repositories"]
            .as_array()
            .map(|repositories| {
                repositories
                    .iter()
                    .filter_map(|repository| repository["repositoryName"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            read_back,
            vec![name],
            "case {case:?}: expected {name:?} to read back, got {listed}"
        );
    }

    // The ways a name falls outside that grammar: a character no run admits, a separator
    // with no run beside it, and a separator form the grammar does not carry. Each one
    // keeps being refused with the pattern clause, which is what says the rendering changed
    // the MESSAGE and not the check.
    let outside = [
        ("an upper-case letter", "UPPER"),
        ("a character outside the runs", "invalid_name!!probe"),
        ("a leading separator", "-lead"),
        ("a trailing separator", "trail-"),
        ("two dots between runs", "a..b"),
        ("an empty namespace segment", "team//app"),
    ];
    for (case, name) in outside {
        let actual = refusal_message("CreateRepository", json!({"repositoryName": name}), case).await;
        let expected = clause(
            "repositoryName",
            &pattern_requirement(REPOSITORY_NAME_PATTERN),
        );
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {name:?} to stay refused as {expected:?}, got {actual:?}"
        );
    }
}
