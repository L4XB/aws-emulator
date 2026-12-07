// SPDX-License-Identifier: CC0-1.0

//! The AWS IoT members of AWS's own managed-policy catalog, read and attached end to end
//! over the awsQuery wire.
//!
//! RULE: a managed policy AWS publishes in its own namespace
//! (`arn:<partition>:iam::aws:policy/<path><name>`) exists in every account, so the catalog
//! carries the whole published set of a service — the access family AWS files at the account
//! root beside the grants it files under the service-role path — and every member of it
//! RESOLVES: `GetPolicy` reports the identity its ARN spells, the enumeration of AWS's own
//! scope discovers it, and an attach of it to a role, a user or a group is served and read
//! back. An ARN in that namespace naming a policy the catalog does NOT carry is the
//! missing entity (404 `NoSuchEntity`), which is the only answer the attach of an
//! unpublished name gets.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: which
//! policy of the service's published set is used (its full-access grant, its data-plane
//! grant, the two halves of its configuration pair, and two grants filed under another
//! path), the path that policy is published at, the identity kind the attach addresses, and
//! — for the refusals — the way an ARN fails to name a published policy.
//!
//! The awsQuery harness (`router`, `call`, `element`, `elements`, `error_code`,
//! `document_element`) is the one `tests/all/user_lifecycle.rs` owns and every suite in this
//! crate shares; the catalog page walk is the one `tests/all/published_policy_families.rs`
//! owns, and the published-id form the one `tests/all/aws_reference_catalog_metadata.rs`
//! states.

use smithy_server_runtime::MultiServiceRouter;

use crate::aws_reference_catalog_metadata::assert_published_policy_id;
use crate::published_policy_families::walk_policies;
use crate::user_lifecycle::{call, document_element, element, elements, error_code, router};

/// A trust policy every fixture role needs to exist at all — the one a client provisioning
/// the role of an AWS IoT workload writes. It is a resource-based policy, so it puts no
/// service in the role's reach.
const TRUST_POLICY: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"Service":"iotdeviceadvisor.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The version every IAM policy document the catalog carries is written at.
const POLICY_LANGUAGE_VERSION: &str = "2012-10-17";

/// The IAM action prefix of the service these grants are about, as a policy document
/// spells it.
const IOT_PREFIX: &str = "iot";

/// One published policy of the service's set: the path AWS files it at, its friendly name,
/// and the IAM action prefix the actions of its document belong to — `None` where the
/// catalog holds no TEXT for the policy (a published policy whose document this project has
/// not read is carried without one, and a reader of it reports none).
struct Published {
    path: &'static str,
    policy_name: &'static str,
    document_namespace: Option<&'static str>,
}

/// The policies this suite spans.
///
/// SOURCE: the AWS Managed Policy Reference ("AWS managed policies for AWS IoT", AWS IoT
/// Developer Guide), which publishes the four access policies at the account root and the
/// role grants named here under the service-role path. The rows span both paths of the one
/// service's published set, the half of the family a grant belongs to (full access, data
/// plane, configuration write and configuration read-only), whether the catalog holds the
/// policy's text, and which service's actions that text grants — a role grant is published
/// for the calls the SERVICE makes on a customer's behalf, so its document is about the
/// service those calls address.
const PUBLISHED: &[Published] = &[
    Published {
        path: "/",
        policy_name: "AWSIoTFullAccess",
        document_namespace: Some(IOT_PREFIX),
    },
    Published {
        path: "/",
        policy_name: "AWSIoTDataAccess",
        document_namespace: Some(IOT_PREFIX),
    },
    Published {
        path: "/",
        policy_name: "AWSIoTConfigAccess",
        document_namespace: None,
    },
    Published {
        path: "/",
        policy_name: "AWSIoTConfigReadOnlyAccess",
        document_namespace: None,
    },
    Published {
        path: "/service-role/",
        policy_name: "AWSIoTThingsRegistration",
        document_namespace: Some(IOT_PREFIX),
    },
    // The grant AWS publishes for the role AWS IoT writes a customer's logs as, so its
    // actions are the log writes rather than calls on AWS IoT itself.
    Published {
        path: "/service-role/",
        policy_name: "AWSIoTLogging",
        document_namespace: Some("logs"),
    },
];

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// Whether `id` is a policy version id of the modelled `policyVersionIdType`
/// (`^v[1-9][0-9]*(\.[A-Za-z0-9-]*)?$`), read here in the form a managed policy's default
/// version carries: `v` and a decimal number with no leading zero.
fn is_version_id(id: &str) -> bool {
    id.strip_prefix('v').is_some_and(|digits| {
        !digits.is_empty() && !digits.starts_with('0') && digits.chars().all(|c| c.is_ascii_digit())
    })
}

/// Every action the statements of `document` name, in the spelling the document carries.
fn granted_actions(case: &str, document: &str) -> Vec<String> {
    let parsed: serde_json::Value = serde_json::from_str(document).unwrap_or_else(|error| {
        panic!("case {case:?}: the served document must be JSON, got {error}: {document}")
    });
    assert_eq!(
        parsed.get("Version").and_then(serde_json::Value::as_str),
        Some(POLICY_LANGUAGE_VERSION),
        "case {case:?}: expected a document written at {POLICY_LANGUAGE_VERSION}, got {document}"
    );
    let statements = parsed
        .get("Statement")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the document must carry a Statement list, got {document}")
        });
    assert!(
        !statements.is_empty(),
        "case {case:?}: a published grant states at least one statement, got {document}"
    );
    let mut actions: Vec<String> = Vec::new();
    for statement in statements {
        match statement.get("Action") {
            Some(serde_json::Value::String(one)) => actions.push(one.clone()),
            Some(serde_json::Value::Array(many)) => actions.extend(
                many.iter()
                    .filter_map(|action| action.as_str().map(ToString::to_string)),
            ),
            _ => {}
        }
    }
    actions
}

/// One fixture role, created so an attach has something to attach to; answers nothing,
/// panicking if the setup call is refused.
async fn create_role(router: &MultiServiceRouter, role_name: &str) {
    let (status, body) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup {role_name:?}: CreateRole must succeed, got {status}: {body}"
    );
}

/// RULE: every policy of the service's published set resolves through the readers of the
/// catalog — the single-policy read reports the identity its ARN spells and the policy's own
/// publication data, and the enumeration of AWS's own scope under that path discovers it.
#[tokio::test]
async fn every_published_iot_policy_is_readable_and_discoverable() {
    let router = router();

    for published in PUBLISHED {
        let arn = published_arn(published.path, published.policy_name);
        let case = arn.clone();

        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy on a policy AWS publishes must succeed, got {status}: \
             {body}"
        );
        assert_eq!(
            element(&body, "Arn"),
            arn,
            "case {case:?}: the reported Arn must be the ARN asked for, got {:?}",
            element(&body, "Arn")
        );
        assert_eq!(
            element(&body, "PolicyName"),
            published.policy_name,
            "case {case:?}: the reported PolicyName must be the name the ARN spells, got {:?}",
            element(&body, "PolicyName")
        );
        assert_eq!(
            element(&body, "Path"),
            published.path,
            "case {case:?}: the reported Path must be the published one, got {:?}",
            element(&body, "Path")
        );
        assert_eq!(
            element(&body, "IsAttachable"),
            "true",
            "case {case:?}: AWS publishes this policy as attachable, got {:?}",
            element(&body, "IsAttachable")
        );
        let policy_id = element(&body, "PolicyId");
        assert_published_policy_id(&case, &policy_id);
        let default_version = element(&body, "DefaultVersionId");
        assert!(
            is_version_id(&default_version),
            "case {case:?}: expected a DefaultVersionId of the modelled form, got \
             {default_version:?}"
        );
        let created = element(&body, "CreateDate");
        let updated = element(&body, "UpdateDate");
        assert!(
            !created.is_empty() && created <= updated,
            "case {case:?}: a policy is revised no earlier than it is published, got {created:?} \
             and {updated:?}"
        );

        // Discoverable, not merely addressable: the enumeration of AWS's own scope under the
        // path AWS files the policy at reports it.
        let listed = walk_policies(
            &router,
            &case,
            &[("Scope", "AWS"), ("PathPrefix", published.path)],
            "Arn",
        )
        .await;
        assert!(
            listed.contains(&arn),
            "case {case:?}: ListPolicies(Scope=AWS, PathPrefix={:?}) must report a policy AWS \
             publishes under it, got {listed:?}",
            published.path
        );

        // A read changes nothing a later caller sees: the second read is the first.
        let (repeat_status, repeat) =
            call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            (
                repeat_status,
                element(&repeat, "PolicyId"),
                element(&repeat, "DefaultVersionId")
            ),
            (200, policy_id, default_version),
            "case {case:?}: a read must report the same policy the read before it did"
        );
    }
}

/// RULE, on the version the catalog serves: the default version a read names is the version
/// `GetPolicyVersion` serves, and where the catalog holds the policy's text that version
/// carries a document granting actions of the service the family is about.
#[tokio::test]
async fn the_default_version_of_a_published_iot_policy_serves_its_document() {
    let router = router();

    for published in PUBLISHED {
        let arn = published_arn(published.path, published.policy_name);
        let case = arn.clone();
        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
        );
        let default_version = element(&body, "DefaultVersionId");

        let (status, version) = call(
            &router,
            "GetPolicyVersion",
            &[
                ("PolicyArn", arn.as_str()),
                ("VersionId", default_version.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the default version \
             {default_version:?}, got {status}: {version}"
        );
        assert_eq!(
            element(&version, "IsDefaultVersion"),
            "true",
            "case {case:?}: the version GetPolicy named is the default one, got {:?}",
            element(&version, "IsDefaultVersion")
        );
        // The version listing agrees with the read: one version, the one just served.
        let (status, versions) =
            call(&router, "ListPolicyVersions", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListPolicyVersions must serve a policy GetPolicy reported, got \
             {status}: {versions}"
        );
        assert_eq!(
            elements(&versions, "VersionId"),
            vec![default_version.clone()],
            "case {case:?}: the listing must report the version GetPolicy named: {versions}"
        );

        let Some(namespace) = published.document_namespace else {
            // A published policy whose text this project has not read carries none, and the
            // reader reports none rather than a document invented for it.
            assert!(
                elements(&version, "Document").is_empty(),
                "case {case:?}: expected no document for an entry whose text is unheld, got \
                 {version}"
            );
            continue;
        };
        let actions = granted_actions(&case, &document_element(&version, "Document"));
        assert!(
            actions
                .iter()
                .any(|action| action.starts_with(&format!("{namespace}:"))),
            "case {case:?}: the grants of this policy are about {namespace}, but the document \
             names none of its actions, got {actions:?}"
        );
    }
}

/// RULE, on the pairing the root-path family is published as: its full-access half grants the
/// whole service and the narrower grants published beside it do not, so the members are
/// different documents rather than one grant under several names.
#[tokio::test]
async fn the_full_access_half_grants_the_service_and_the_data_plane_half_does_not() {
    let router = router();
    let service_wildcard = format!("{IOT_PREFIX}:*");

    // The two root-path members whose text the catalog holds, with whether that text grants
    // the whole service: the administrative half does, the data-plane half names the
    // connect, publish, subscribe and shadow actions a device makes and no more.
    for (policy_name, grants_the_service) in [("AWSIoTFullAccess", true), ("AWSIoTDataAccess", false)]
    {
        let arn = published_arn("/", policy_name);
        let case = arn.clone();
        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
        );
        let default_version = element(&body, "DefaultVersionId");
        let (status, version) = call(
            &router,
            "GetPolicyVersion",
            &[
                ("PolicyArn", arn.as_str()),
                ("VersionId", default_version.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the default version, got {status}: \
             {version}"
        );
        let actions = granted_actions(&case, &document_element(&version, "Document"));
        assert_eq!(
            actions.contains(&service_wildcard),
            grants_the_service,
            "case {case:?}: expected the grant of {service_wildcard:?} to be \
             {grants_the_service}, got the actions {actions:?}"
        );
    }
}

/// RULE, on the writes: a policy AWS publishes attaches to an identity by its published ARN
/// and is reported back as that identity's attachment — for a role, a user and a group
/// alike — so a client that provisions an IoT workload's identity the documented way can go
/// on to use it.
#[tokio::test]
async fn every_published_iot_policy_attaches_to_every_identity_kind_and_reads_back() {
    let router = router();

    // The three members taking a `PolicyArn` on an identity, each with the operation that
    // reads that identity's attachments back and the parameter the identity is named by.
    let kinds: &[(&str, &str, &str, &str)] = &[
        ("role", "CreateRole", "AttachRolePolicy", "RoleName"),
        ("user", "CreateUser", "AttachUserPolicy", "UserName"),
        ("group", "CreateGroup", "AttachGroupPolicy", "GroupName"),
    ];

    for (kind, create, attach, name_member) in kinds {
        let identity = format!("iot-family-{kind}");
        if *create == "CreateRole" {
            create_role(&router, &identity).await;
        } else {
            let (status, body) = call(&router, create, &[(name_member, identity.as_str())]).await;
            assert_eq!(
                status, 200,
                "setup {identity:?}: {create} must succeed, got {status}: {body}"
            );
        }

        let mut expected: Vec<String> = Vec::new();
        for published in PUBLISHED {
            let arn = published_arn(published.path, published.policy_name);
            let case = format!("{kind} carrying {arn}");
            let (status, body) = call(
                &router,
                attach,
                &[
                    (name_member, identity.as_str()),
                    ("PolicyArn", arn.as_str()),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: attaching a policy AWS publishes must succeed, got {status}: \
                 {body}"
            );
            expected.push(arn);
        }

        let list = format!("ListAttached{}Policies", {
            let mut capitalised = kind.to_string();
            capitalised[..1].make_ascii_uppercase();
            capitalised
        });
        let (status, listed) = call(&router, &list, &[(name_member, identity.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {identity:?}: {list} must succeed, got {status}: {listed}"
        );
        let mut reported = elements(&listed, "PolicyArn");
        reported.sort();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {identity:?}: the identity must carry exactly the policies that were \
             attached, got {reported:?}"
        );
        let mut names = elements(&listed, "PolicyName");
        names.sort();
        let mut expected_names: Vec<String> = PUBLISHED
            .iter()
            .map(|published| published.policy_name.to_string())
            .collect();
        expected_names.sort();
        assert_eq!(
            names, expected_names,
            "case {identity:?}: the listing names each attachment by its friendly name, got \
             {names:?}"
        );
    }
}

/// One way an `arn:aws:iam::aws:policy/…` ARN can fail to name a policy AWS publishes.
struct Unpublished {
    case: &'static str,
    arn: &'static str,
}

/// The ARNs that name no published policy of this service's set: a name of the published
/// FORM that AWS publishes no policy under, and a carried name spelled under another path —
/// a published ARN's path is part of the identifier, so the root-path members are not also
/// published under the service-role path and the service-role ones are not published at the
/// root.
const UNPUBLISHED: &[Unpublished] = &[
    Unpublished {
        case: "a name of the published form that names nothing",
        arn: "arn:aws:iam::aws:policy/AWSIoTNoSuchFullAccess",
    },
    Unpublished {
        case: "a root-path member spelled under the service-role path",
        arn: "arn:aws:iam::aws:policy/service-role/AWSIoTFullAccess",
    },
    Unpublished {
        case: "a service-role member spelled at the account root",
        arn: "arn:aws:iam::aws:policy/AWSIoTThingsRegistration",
    },
];

/// RULE, the other side of membership: an ARN in AWS's namespace naming no policy the
/// catalog publishes is refused as the missing entity, in the one sentence this service
/// words an unattachable policy with, and nothing is attached.
#[tokio::test]
async fn an_arn_naming_no_published_iot_policy_is_the_missing_entity() {
    let router = router();
    let role = "iot-family-unpublished";
    create_role(&router, role).await;

    for unpublished in UNPUBLISHED {
        let case = unpublished.case;
        let arn = unpublished.arn;
        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role), ("PolicyArn", arn)],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: AttachRolePolicy({arn:?}) must be refused, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected the missing-entity code, got {:?}: {body}",
            error_code(&body)
        );
        // The sentence itself, written out rather than read back from the formatter the
        // handler calls, so a change to that wording fails here.
        assert_eq!(
            element(&body, "Message"),
            format!("Policy {arn} does not exist or is not attachable."),
            "case {case:?}: expected the sentence an unattachable policy is refused with, got \
             {:?}",
            element(&body, "Message")
        );
    }

    let (status, listed) = call(&router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
    assert_eq!(
        status, 200,
        "ListAttachedRolePolicies must succeed, got {status}: {listed}"
    );
    assert!(
        elements(&listed, "PolicyArn").is_empty(),
        "a refused attach writes nothing, so the role must carry no attachment, got {listed}"
    );
}
