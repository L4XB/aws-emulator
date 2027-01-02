// SPDX-License-Identifier: CC0-1.0

//! When a pull through cache rule was last updated, end to end over the wire.
//!
//! Every case goes through the router, so it exercises routing, deserialization, the
//! handler, the persisted state and serialization — the same path a client takes.
//!
//! RULE: `updatedAt` is "The date and time, in JavaScript date format, when the pull through
//! cache rule was last updated" (smithy_query shape=PullThroughCacheRule, member updatedAt), so
//! a read of a rule reports the instant that rule's record was last WRITTEN: the create's own
//! instant for a rule nothing has changed since, and the instant of the last
//! `UpdatePullThroughCacheRule` for one that has been changed. An update moves it and leaves
//! `createdAt` where it was, which is what lets a client tell a rule has been modified since it
//! was created. `CreatePullThroughCacheRule`'s own output shape models no `updatedAt`, so the
//! member is reported by the reads of the rule rather than by the create.

use serde_json::{json, Value};

use crate::wire::{at, emulator_with_engine, ok, seed_credential_secret};

/// A Secrets Manager secret ARN in the namespace `CredentialArn`'s modelled pattern states
/// (smithy_query operation=CreatePullThroughCacheRule, member credentialArn:
/// `^arn:aws(-\w+)*:secretsmanager:[a-zA-Z0-9-:]+:secret:ecr\-pullthroughcache\/[a-zA-Z0-9\/_+=.@-]+$`).
const SECRET: &str =
    "arn:aws:secretsmanager:eu-west-1:000000000000:secret:ecr-pullthroughcache/upstream-AbCdEf";

/// A second secret, so an update that rebinds a rule's credential has somewhere to move it.
const OTHER_SECRET: &str =
    "arn:aws:secretsmanager:eu-west-1:000000000000:secret:ecr-pullthroughcache/other-ZyXwVu";

/// An IAM role ARN for `customRoleArn`, which the model constrains only by length.
const ROLE: &str = "arn:aws:iam::000000000000:role/ecr-pull-through-cache";

/// One row of the create table: a rule to register, and nothing else — every row's rule is
/// one nothing has updated.
struct Case<'a> {
    name: &'a str,
    prefix: &'a str,
    upstream_registry: Option<&'a str>,
    upstream_registry_url: &'a str,
    credential_arn: Option<&'a str>,
    custom_role_arn: Option<&'a str>,
}

/// The rows span the ways a rule can be created — the upstream registry named or resolved
/// from the URL syntax the `upstreamRegistryUrl` member documents, an upstream that caches
/// anonymously or one that authenticates its callers, each credential member present or
/// absent, and a prefix written with the trailing slash the prefix doc allows — because the
/// rule under test is about every rule nothing has updated, not about one shape of rule.
fn cases() -> Vec<Case<'static>> {
    vec![
        Case {
            name: "ecr-public, every optional member omitted",
            prefix: "ecr-public-cache",
            upstream_registry: None,
            upstream_registry_url: "public.ecr.aws",
            credential_arn: None,
            custom_role_arn: None,
        },
        Case {
            name: "quay named, with the trailing slash the prefix doc allows",
            prefix: "quay-cache/",
            upstream_registry: Some("quay"),
            upstream_registry_url: "quay.io",
            credential_arn: None,
            custom_role_arn: None,
        },
        Case {
            name: "docker-hub reached through a credential secret",
            prefix: "docker-hub-cache",
            upstream_registry: Some("docker-hub"),
            upstream_registry_url: "registry-1.docker.io",
            credential_arn: Some(SECRET),
            custom_role_arn: None,
        },
        Case {
            name: "github-container-registry resolved from ghcr.io, both credentials carried",
            prefix: "ghcr-cache",
            upstream_registry: None,
            upstream_registry_url: "ghcr.io",
            credential_arn: Some(OTHER_SECRET),
            custom_role_arn: Some(ROLE),
        },
        Case {
            name: "an Amazon ECR upstream reached through a role",
            prefix: "ecr-cache",
            upstream_registry: None,
            upstream_registry_url: "000000000000.dkr.ecr.us-east-2.amazonaws.com",
            credential_arn: None,
            custom_role_arn: Some(ROLE),
        },
    ]
}

/// The `CreatePullThroughCacheRule` request one row describes.
fn create_request(case: &Case<'_>) -> Value {
    let mut request = json!({
        "ecrRepositoryPrefix": case.prefix,
        "upstreamRegistryUrl": case.upstream_registry_url,
    });
    let members = [
        ("upstreamRegistry", case.upstream_registry),
        ("credentialArn", case.credential_arn),
        ("customRoleArn", case.custom_role_arn),
    ];
    for (member, value) in members {
        if let Some(value) = value {
            request[member] = json!(value);
        }
    }
    request
}

/// The one rule the registry holds for `prefix`, as `DescribePullThroughCacheRules` reports
/// it.
async fn described(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    prefix: &str,
) -> Value {
    let body = ok(
        router,
        case,
        "DescribePullThroughCacheRules",
        &json!({"ecrRepositoryPrefixes": [prefix]}),
    )
    .await;
    at(&body, "/pullThroughCacheRules/0")
}

/// The epoch-seconds value `pointer` carries, or a panic naming the case: both timestamps of
/// a rule travel as numbers on this wire.
fn instant(case: &str, label: &str, rule: &Value, pointer: &str) -> f64 {
    at(rule, pointer).as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: {label} must carry {pointer} as a number, got {rule:?}")
    })
}

#[tokio::test]
async fn a_rule_nothing_has_updated_reports_its_creation_instant() {
    let (router, engine) = emulator_with_engine();
    for secret in [SECRET, OTHER_SECRET] {
        seed_credential_secret(&engine, secret, false);
    }

    for case in cases() {
        let created = ok(
            &router,
            case.name,
            "CreatePullThroughCacheRule",
            &create_request(&case),
        )
        .await;
        // The create's own output shape models no `updatedAt`, so it reports none.
        assert_eq!(
            at(&created, "/updatedAt"),
            Value::Null,
            "case {:?}: the create of a rule reports no updatedAt, got {:?}",
            case.name,
            at(&created, "/updatedAt")
        );

        // The read-back of the same record: the rule was created, which is an instant it
        // reports, and nothing has changed it since, so the instant it was last written is
        // still the creation's.
        let rule = described(&router, case.name, case.prefix).await;
        let created_at = instant(case.name, "the described rule", &rule, "/createdAt");
        assert!(
            created_at > 0.0,
            "case {:?}: the described rule reports when it was created, got {rule:?}",
            case.name
        );
        assert_eq!(
            instant(case.name, "the described rule", &rule, "/updatedAt"),
            created_at,
            "case {:?}: a rule nothing has updated was last written when it was created, got \
             {rule:?}",
            case.name
        );
    }

    // And the same of every rule the registry holds, read in one call that names no prefix.
    let all = ok(
        &router,
        "every rule",
        "DescribePullThroughCacheRules",
        &json!({}),
    )
    .await;
    let rules = at(&all, "/pullThroughCacheRules");
    let rules = rules.as_array().expect("a list of rules");
    assert_eq!(
        rules.len(),
        cases().len(),
        "every created rule is reported, got {rules:?}"
    );
    for rule in rules {
        assert_eq!(
            at(rule, "/updatedAt"),
            at(rule, "/createdAt"),
            "the unqualified read reports the creation instant for a rule nothing has \
             updated, got {rule:?}"
        );
    }
}

#[tokio::test]
async fn an_update_moves_updated_at() {
    // Credentials are updatable only on a rule created authenticated, so every row's rule
    // is created with one; the rows differ in which credential members the update carries,
    // including an update that carries none at all.
    let updates: Vec<(&str, &str, Value)> = vec![
        (
            "the credentialArn rebound to another secret",
            "rebind-cache",
            json!({"credentialArn": OTHER_SECRET}),
        ),
        (
            "a customRoleArn added beside the secret",
            "role-cache",
            json!({"customRoleArn": ROLE}),
        ),
        (
            "both credential members at once",
            "both-cache",
            json!({"credentialArn": OTHER_SECRET, "customRoleArn": ROLE}),
        ),
        (
            "an update carrying no credential member at all",
            "touch-cache",
            json!({}),
        ),
    ];

    let (router, engine) = emulator_with_engine();
    for secret in [SECRET, OTHER_SECRET] {
        seed_credential_secret(&engine, secret, false);
    }
    // One rule nobody updates, so the write is visibly scoped to the rule the update named.
    ok(
        &router,
        "the untouched rule",
        "CreatePullThroughCacheRule",
        &json!({
            "ecrRepositoryPrefix": "untouched-cache",
            "upstreamRegistryUrl": "public.ecr.aws",
        }),
    )
    .await;

    for (case, prefix, patch) in &updates {
        let created = ok(
            &router,
            case,
            "CreatePullThroughCacheRule",
            &json!({
                "ecrRepositoryPrefix": prefix,
                "upstreamRegistry": "docker-hub",
                "upstreamRegistryUrl": "registry-1.docker.io",
                "credentialArn": SECRET,
            }),
        )
        .await;
        let created_at = instant(case, "the create", &created, "/createdAt");
        // Before the update the record was last written by the create itself: what this row
        // asserts is that the update is what MOVES the member.
        let before = described(&router, case, prefix).await;
        assert_eq!(
            instant(case, "the rule before the update", &before, "/updatedAt"),
            created_at,
            "case {case:?}: before the update the rule was last written when it was created, \
             got {before:?}"
        );

        let mut request = json!({"ecrRepositoryPrefix": prefix});
        for (member, value) in patch.as_object().into_iter().flatten() {
            request[member] = value.clone();
        }
        let updated = ok(&router, case, "UpdatePullThroughCacheRule", &request).await;
        let updated_at = instant(case, "the update", &updated, "/updatedAt");
        // The clock's resolution is the host's, so the update's instant is at or after the
        // creation's rather than strictly after it.
        assert!(
            updated_at >= created_at,
            "case {case:?}: the update happened at or after the creation, got \
             {updated_at} against {created_at}"
        );

        // What the update stored is what the next read of the same record reports.
        let rule = described(&router, case, prefix).await;
        assert_eq!(
            at(&rule, "/updatedAt"),
            at(&updated, "/updatedAt"),
            "case {case:?}: the described updatedAt is the one the update reported, got {:?}",
            at(&rule, "/updatedAt")
        );
        // The update moves that one instant and nothing else about the rule: the upstream
        // registry it was created for is still the one reported.
        assert_eq!(
            at(&rule, "/upstreamRegistry"),
            json!("docker-hub"),
            "case {case:?}: the rule still reports the upstream registry it caches from, got \
             {rule:?}"
        );
        assert_eq!(
            instant(case, "the described rule", &rule, "/createdAt"),
            created_at,
            "case {case:?}: an update leaves createdAt where it was, got {rule:?}"
        );

        // And only that rule: the one nobody updated was last written by its own create.
        let untouched = described(&router, case, "untouched-cache").await;
        assert_eq!(
            at(&untouched, "/updatedAt"),
            at(&untouched, "/createdAt"),
            "case {case:?}: the update moved another rule's updatedAt, got {untouched:?}"
        );
    }
}
