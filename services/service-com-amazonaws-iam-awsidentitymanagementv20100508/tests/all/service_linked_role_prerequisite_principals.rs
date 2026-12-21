// SPDX-License-Identifier: CC0-1.0

//! The service principals a client ESTABLISHES a service-linked role for before the owning
//! service's first control-plane call, end to end over the awsQuery wire.
//!
//! The rule under test: **IAM mints a service-linked role for every AWS service principal
//! that publishes one, under the name that service publishes, so `CreateServiceLinkedRole`
//! naming such a principal answers 200 with the stored role and a later read of that name
//! answers the same record; a repeat of the same name is refused with the operation's
//! `InvalidInputException` (HTTP 400, awsQuery code `InvalidInput`) and AWS's taken-name
//! sentence.** `AWSServiceName` is "the service principal for the Amazon Web Services
//! service to which this role is attached … To find the exact service principal for your
//! service-linked role, see Amazon Web Services services that work with IAM … Look for the
//! services that have Yes in the Service-Linked Role column"
//! (`smithy_query(query="doc", shape="CreateServiceLinkedRoleRequest",
//! member="AWSServiceName")`), and the operation models no `EntityAlreadyExistsException`
//! (`smithy_query(query="operation", operation="CreateServiceLinkedRole")`), which is why
//! the repeat is an `InvalidInput`.
//!
//! That pair — 200, or the taken-name `InvalidInput` once the role is established — is what
//! a documented bootstrap tolerates: the client establishes the role, ignores the duplicate
//! refusal of a later run, and proceeds to the service's own API. A principal the catalog
//! does not carry is refused instead, so a missing row stops that bootstrap at its first
//! call.
//!
//! The rows are the principals whose published role this repository's own services name as
//! that prerequisite, and they span what the rule generalises over: a label whose published
//! name carries the service's own capitalisation, a FEATURE principal ahead of the service's
//! label, hyphenated labels whose published name is the feature's name, the ASCII case the
//! request spells the principal in, and whether a `Description` comes
//! with the create.
//!
//! `tests/all/service_linked_role_registry.rs` is the suite for which values are served at
//! all, `tests/all/service_linked_role_published_names.rs` for the naming rule over the
//! whole catalog, and `tests/all/service_linked_role_catalogued_service_principals.rs` for
//! the rows of the services catalogued before these.
//!
//! The awsQuery harness (router, call, element) is the one `tests/all/user_lifecycle.rs`
//! owns, so every suite in this crate builds and reads a request the same way.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::PUBLISHED_SERVICE_LINKED_ROLE_NAMES;

use crate::user_lifecycle::{account_id, call, element, elements, error_code, router};

/// The path IAM reserves for service-linked roles.
const SERVICE_LINKED_ROLE_PATH: &str = "/aws-service-role/";

/// One row: a service principal as the request spells it, the role name AWS publishes for
/// that service, the name the create therefore files the role under, and what else the
/// create carries.
///
/// Both names are written out rather than one recomputed from the other, so a row pins the
/// catalog's entry AND the naming the create applies to it.
struct Case {
    case: &'static str,
    service_principal: &'static str,
    published_role_name: &'static str,
    expected_role_name: &'static str,
    custom_suffix: Option<&'static str>,
    description: Option<&'static str>,
}

/// The prerequisite principals, with the name each service publishes for its role.
///
/// Source: the "Using service-linked roles for <service>" page of each service's own user
/// guide — the same documentation `src/state.rs`'s `PUBLISHED_SERVICE_LINKED_ROLE_NAMES`
/// cites — each corroborated by a crate in this checkout:
///
/// * `rtbfabric` — AWS RTB Fabric (service-com-amazonaws-rtbfabric-rtbfabric), whose
///   gateways a client establishes `AWSServiceRoleForRTBFabric` for before creating one.
/// * `config-conforms` — AWS Config's conformance packs:
///   service-com-amazonaws-configservice-starlingdoveservice `src/ops/put_conformance_pack.rs`
///   ("this API uses the AWSServiceRoleForConfigConforms service-linked role in your
///   account").
/// * `config-multiaccountsetup` — the same service's organization-wide rules:
///   `src/ops/put_organization_config_rule.rs` ("creates a service-linked role
///   AWSServiceRoleForConfigMultiAccountSetup").
/// * `replication.dynamodb` — Amazon DynamoDB global tables:
///   service-com-amazonaws-dynamodb-dynamodb-20120810 `src/state/auto_scaling.rs`, the role
///   that carries a replica's replication.
const CASES: &[Case] = &[
    Case {
        case: "IPAM keeps the uppercase initialism in its published role name",
        service_principal: "ipam.amazonaws.com",
        published_role_name: "AWSServiceRoleForIPAM",
        expected_role_name: "AWSServiceRoleForIPAM",
        custom_suffix: None,
        description: None,
    },
    Case {
        case: "a label whose published name carries the service's own capitalisation",
        service_principal: "rtbfabric.amazonaws.com",
        published_role_name: "AWSServiceRoleForRTBFabric",
        expected_role_name: "AWSServiceRoleForRTBFabric",
        custom_suffix: None,
        description: None,
    },
    Case {
        case: "the same principal spelled in upper case, with a description",
        service_principal: "RTBFABRIC.AMAZONAWS.COM",
        published_role_name: "AWSServiceRoleForRTBFabric",
        expected_role_name: "AWSServiceRoleForRTBFabric",
        custom_suffix: None,
        description: Some("Allows RTB Fabric to manage the gateways of this account"),
    },
    Case {
        case: "a hyphenated feature label whose published name is the feature's name",
        service_principal: "config-conforms.amazonaws.com",
        published_role_name: "AWSServiceRoleForConfigConforms",
        expected_role_name: "AWSServiceRoleForConfigConforms",
        custom_suffix: None,
        description: None,
    },
    Case {
        case: "a hyphenated feature label re-capitalised by the published name",
        service_principal: "config-multiaccountsetup.amazonaws.com",
        published_role_name: "AWSServiceRoleForConfigMultiAccountSetup",
        expected_role_name: "AWSServiceRoleForConfigMultiAccountSetup",
        custom_suffix: None,
        description: None,
    },
    Case {
        case: "a feature principal ahead of the service's own label",
        service_principal: "replication.dynamodb.amazonaws.com",
        published_role_name: "AWSServiceRoleForDynamoDBReplication",
        expected_role_name: "AWSServiceRoleForDynamoDBReplication",
        custom_suffix: None,
        description: Some("Allows DynamoDB to replicate a global table"),
    },
];

/// Values that name no service the catalog carries, each a NEAR MISS of a row above — a
/// hyphen the principal does not have, a truncated feature label, and a feature label
/// behind the service's rather than ahead of it — paired with the name a mechanical
/// transformation of the value would produce.
///
/// They keep the served rows from being read as "anything resembling a catalogued principal
/// is accepted": the catalog's key is the principal AWS publishes, exactly.
const NEAR_MISSES: &[(&str, &str, &str)] = &[
    (
        "a hyphen the published principal does not carry",
        "rtb-fabric.amazonaws.com",
        "AWSServiceRoleForRtb-fabric",
    ),
    (
        "a truncated feature label",
        "config-conform.amazonaws.com",
        "AWSServiceRoleForConfig-conform",
    ),
    (
        "the feature label behind the service's own",
        "dynamodb.replication.amazonaws.com",
        "AWSServiceRoleForDynamodb",
    ),
];

/// The sentence AWS refuses a create whose service role name is already taken with: fixed
/// text apart from the role name, which comes from the account's own state. Written out here
/// rather than taken from the service under test, so the suite asserts AWS's text.
fn taken_service_role_name(role_name: &str) -> String {
    format!(
        "Service role name {role_name} has been taken in this account, please try a \
         different suffix."
    )
}

/// The form parameters one row's create is driven with.
fn create_params(case: &Case) -> Vec<(&'static str, &'static str)> {
    let mut params = vec![("AWSServiceName", case.service_principal)];
    if let Some(suffix) = case.custom_suffix {
        params.push(("CustomSuffix", suffix));
    }
    if let Some(description) = case.description {
        params.push(("Description", description));
    }
    params
}

/// The role names the account reports under the reserved path of `service_principal`.
async fn roles_linked_to(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    service_principal: &str,
) -> Vec<String> {
    let prefix = format!("{SERVICE_LINKED_ROLE_PATH}{service_principal}/");
    let (status, listed) = call(router, "ListRoles", &[("PathPrefix", prefix.as_str())]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must be served, got {status}: {listed}"
    );
    elements(&listed, "RoleName")
}

/// RULE: a principal that publishes a service-linked role is SERVED — 200 with the name AWS
/// publishes (plus `_<CustomSuffix>` when one is supplied), filed under the reserved path of
/// the principal as the request spelled it, with the ARN of that path and name and a trust
/// policy naming that principal — and the STORED record is what a later read of the name
/// answers with.
#[tokio::test]
async fn a_prerequisite_service_principal_is_served_and_reads_back() {
    for row in CASES {
        let case = row.case;
        // The row is the catalog's own row, matched the way IAM matches a principal: a row
        // this suite writes out that the service does not carry is the registry gap this
        // suite exists to catch.
        assert!(
            PUBLISHED_SERVICE_LINKED_ROLE_NAMES.iter().any(|(principal, name)| {
                principal.eq_ignore_ascii_case(row.service_principal)
                    && *name == row.published_role_name
            }),
            "case {case:?}: expected the registry to publish {:?} for {:?}",
            row.published_role_name,
            row.service_principal
        );

        // One account per row: the rows are independent services.
        let router = router();
        let (status, created) = call(&router, "CreateServiceLinkedRole", &create_params(row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create for {:?} to be served, got {status}: {created}",
            row.service_principal
        );
        assert_eq!(
            element(&created, "RoleName"),
            row.expected_role_name,
            "case {case:?}: expected the role name {:?}, got {:?}",
            row.expected_role_name,
            element(&created, "RoleName")
        );
        let expected_path = format!("{SERVICE_LINKED_ROLE_PATH}{}/", row.service_principal);
        assert_eq!(
            element(&created, "Path"),
            expected_path,
            "case {case:?}: expected the reserved path {expected_path:?}, got {:?}",
            element(&created, "Path")
        );
        let expected_arn = format!(
            "arn:aws:iam::{}:role{expected_path}{}",
            account_id(),
            row.expected_role_name
        );
        assert_eq!(
            element(&created, "Arn"),
            expected_arn,
            "case {case:?}: expected the ARN {expected_arn:?}, got {:?}",
            element(&created, "Arn")
        );

        // The trust policy is the role's link to its service: the one statement that lets
        // THAT principal assume it.
        let policy = crate::user_lifecycle::document_element(&created, "AssumeRolePolicyDocument");
        let document: serde_json::Value = serde_json::from_str(&policy)
            .unwrap_or_else(|error| panic!("case {case:?}: {error} in {policy:?}"));
        crate::service_linked_roles::assert_trusts_the_service(
            case,
            &document["Statement"][0],
            row.service_principal,
        );

        // A `Description` is reported when the request supplied one and by neither call when
        // it did not.
        match row.description {
            Some(description) => assert_eq!(
                element(&created, "Description"),
                description,
                "case {case:?}: expected the supplied Description, got {:?}",
                element(&created, "Description")
            ),
            None => assert!(
                elements(&created, "Description").is_empty(),
                "case {case:?}: expected no Description, got {:?}",
                elements(&created, "Description")
            ),
        }

        // The round trip the documented bootstrap makes: create the role, then confirm it by
        // the name AWS publishes.
        let (status, fetched) = call(&router, "GetRole", &[("RoleName", row.expected_role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetRole on {:?} to be served, got {status}: {fetched}",
            row.expected_role_name
        );
        for member in ["RoleName", "Path", "RoleId", "Arn", "CreateDate"] {
            assert_eq!(
                element(&fetched, member),
                element(&created, member),
                "case {case:?}: expected GetRole to return the stored {member}, got {:?}",
                element(&fetched, member)
            );
        }
        assert_eq!(
            elements(&fetched, "Description"),
            elements(&created, "Description"),
            "case {case:?}: expected GetRole to return the stored Description, got {:?}",
            elements(&fetched, "Description")
        );

        let listed = roles_linked_to(&router, case, row.service_principal).await;
        assert_eq!(
            listed,
            vec![row.expected_role_name.to_string()],
            "case {case:?}: expected exactly the created role under {expected_path:?}, \
             got {listed:?}"
        );
    }
}

/// RULE: a service role name is taken only once in an account, so the SECOND run of the same
/// bootstrap is refused with the operation's `InvalidInput` (HTTP 400) and AWS's taken-name
/// sentence naming the role from state, while the role already established is left exactly as
/// it was.
#[tokio::test]
async fn a_second_bootstrap_of_one_name_is_refused_with_aws_taken_name_sentence() {
    for row in CASES {
        let case = row.case;
        let router = router();

        let (status, created) = call(&router, "CreateServiceLinkedRole", &create_params(row)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the first create to be served, got {status}: {created}"
        );
        let established = element(&created, "RoleId");

        // Rows: the identical request, and one differing only in the ASCII case of the
        // principal — which resolves the same published name, and IAM entity names "are not
        // distinguished by case".
        for repeat in [
            row.service_principal.to_string(),
            row.service_principal.to_ascii_lowercase(),
            row.service_principal.to_ascii_uppercase(),
        ] {
            let mut params: Vec<(&str, &str)> = create_params(row);
            params[0] = ("AWSServiceName", repeat.as_str());

            let (status, body) = call(&router, "CreateServiceLinkedRole", &params).await;
            assert_eq!(
                status, 400,
                "case {case:?}/{repeat:?}: expected the repeat to be refused 400, \
                 got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInput",
                "case {case:?}/{repeat:?}: expected the error code InvalidInput, got {:?}",
                error_code(&body)
            );
            let expected = taken_service_role_name(row.expected_role_name);
            assert_eq!(
                element(&body, "Message"),
                expected,
                "case {case:?}/{repeat:?}: expected the message {expected:?}, got {:?}",
                element(&body, "Message")
            );
        }

        let (status, fetched) = call(&router, "GetRole", &[("RoleName", row.expected_role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the established role to still be served, \
             got {status}: {fetched}"
        );
        assert_eq!(
            element(&fetched, "RoleId"),
            established,
            "case {case:?}: expected the established role {established:?} unchanged, got {:?}",
            element(&fetched, "RoleId")
        );
        let listed = roles_linked_to(&router, case, row.service_principal).await;
        assert_eq!(
            listed,
            vec![row.expected_role_name.to_string()],
            "case {case:?}: expected exactly the established role under the reserved path, \
             got {listed:?}"
        );
    }
}

/// RULE, the other side of it: the key is the principal AWS publishes, so a NEAR MISS of a
/// served row names no service with a service-linked role — the create is refused and files
/// nothing, neither under a mechanical transformation of the value nor under the reserved
/// path of it.
#[tokio::test]
async fn a_near_miss_of_a_prerequisite_principal_is_still_refused() {
    for (case, aws_service_name, derived_name) in NEAR_MISSES {
        assert!(
            PUBLISHED_SERVICE_LINKED_ROLE_NAMES
                .iter()
                .all(|(principal, _)| !principal.eq_ignore_ascii_case(aws_service_name)),
            "case {case:?}: this row is only meaningful for a principal the catalog does \
             not carry, got {aws_service_name:?}"
        );

        let router = router();
        let (status, body) = call(
            &router,
            "CreateServiceLinkedRole",
            &[("AWSServiceName", *aws_service_name)],
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected the create for {aws_service_name:?} to be refused, \
             got {status}: {body}"
        );

        let (status, body) = call(&router, "GetRole", &[("RoleName", *derived_name)]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused create filed {derived_name:?} anyway, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity for {derived_name:?}, got {:?}",
            error_code(&body)
        );
        let listed = roles_linked_to(&router, case, aws_service_name).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected nothing under the reserved path of a principal no \
             service publishes a role for, got {listed:?}"
        );
    }
}
