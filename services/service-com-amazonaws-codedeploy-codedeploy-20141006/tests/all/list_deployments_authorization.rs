// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets a caller LIST this account's deployments, driven over the wire.
//!
//! RULE: `ListDeployments` answers the deployments of the deployment group the request scopes
//! it to, and of every group of the account when it scopes it to none — so the resource IAM
//! decides the call on is that group
//! (`arn:<partition>:codedeploy:<region>:<account>:deploymentgroup:<app>/<group>`) for a
//! scoped listing and the whole deployment-group resource type (`…:deploymentgroup:*`) for an
//! unscoped one. A principal whose identity-based policies do not allow
//! `codedeploy:ListDeployments` on the resource addressed is refused `AccessDeniedException`
//! with IAM's own sentence and is told nothing about the deployments: the refusal comes before
//! the group the request names is resolved at all, so an ungranted group reads as a refusal
//! rather than as whether that group exists.
//!
//! Nothing here plants a policy: the identity, its access key and the documents in force on it
//! are created through IAM's own front door, beside CodeDeploy on one engine.

use serde_json::json;

use crate::codedeploy_lifecycle::{
    error_code, s3_revision, seeded_group, xml_field, Emulator, DEFAULT_REGION,
};

/// The IAM action this operation performs: this service's `arnNamespace`
/// (`smithy_query(query="service_info")`: `codedeploy`) and the operation's own name.
const LIST_ACTION: &str = "codedeploy:ListDeployments";

/// One IAM identity of the account carrying `document` as its one inline policy, created
/// through IAM's own front door: the access key id a request presents to speak for it.
async fn given_identity(emulator: &Emulator, case: &str, user: &str, document: &str) -> String {
    let (status, created) = emulator.iam_query("CreateUser", &[("UserName", user)]).await;
    assert_eq!(
        status, 200,
        "setup {case:?}: CreateUser {user} must succeed, got {status} with {created}"
    );
    let (status, written) = emulator
        .iam_query(
            "PutUserPolicy",
            &[
                ("UserName", user),
                ("PolicyName", "list-deployments"),
                ("PolicyDocument", document),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "setup {case:?}: PutUserPolicy for {user} must succeed, got {status} with {written}"
    );
    let (status, key) = emulator
        .iam_query("CreateAccessKey", &[("UserName", user)])
        .await;
    assert_eq!(
        status, 200,
        "setup {case:?}: CreateAccessKey for {user} must succeed, got {status} with {key}"
    );
    xml_field(&key, "AccessKeyId")
        .unwrap_or_else(|| panic!("setup {case:?}: CreateAccessKey answered no AccessKeyId: {key}"))
}

/// A policy document stating an `Allow` of `action` on `resource`.
fn allow(action: &str, resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": action, "Resource": resource}],
    })
    .to_string()
}

/// The ARN of one deployment group of this account.
fn group_arn(application: &str, group: &str) -> String {
    format!(
        "arn:aws:codedeploy:{DEFAULT_REGION}:{}:deploymentgroup:{application}/{group}",
        engine::emulator_account_id()
    )
}

/// The ARN of EVERY deployment group of this account, which is the resource an UNSCOPED
/// listing addresses.
fn any_group_arn() -> String {
    format!(
        "arn:aws:codedeploy:{DEFAULT_REGION}:{}:deploymentgroup:*",
        engine::emulator_account_id()
    )
}

/// Assert that `message` is IAM's refusal of this action on `resource` for `principal`.
///
/// The authorization id is minted per refused request, so it is read OUT of the message and
/// the sentence rebuilt around it: the fixed text, the principal, the action and the resource
/// are compared, and only the id itself is taken from the answer.
fn assert_iam_refusal(case: &str, message: &str, principal: &str, resource: &str) {
    let authorization_id = message
        .rsplit("authorization id: ")
        .next()
        .unwrap_or_default()
        .to_string();
    assert!(
        !authorization_id.is_empty(),
        "case {case:?}: expected the refusal to hand out an authorization id, got {message:?}"
    );
    let expected = format!(
        "User: {principal} is not authorized to perform: {LIST_ACTION} on resource: {resource} \
         because no identity-based policy allows the {LIST_ACTION} action. Go to \
         https://{DEFAULT_REGION}.console.aws.amazon.com/iam/home?region={DEFAULT_REGION}\
         #/authorization-details/{authorization_id} for complete details, or call the \
         GetRequestAuthorizationDetails API with the following authorization id: \
         {authorization_id}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected IAM's wording, got {message:?}"
    );
}

/// RULE: see the module docs — a grant scoped to ONE deployment group admits that group's
/// listing and no other, and an unscoped listing needs the grant over every group.
#[tokio::test]
async fn a_group_scoped_grant_lists_that_group_only() {
    let application = "scoped-listing";
    let group = format!("{application}-dg");
    let sibling = "sibling-dg";
    let user = "deployment-lister";

    // Rows differ along what the policy grants and what the request scopes the listing to:
    // the granted group, a sibling group of the same application, and no scope at all.
    /// What a row's request scopes its listing to.
    enum Scope {
        /// The deployment group the policy was written about.
        Granted,
        /// Another group of the same application.
        Sibling,
        /// No scope at all, which asks about every group of the account.
        Unscoped,
    }
    /// One row: the document in force on the caller, what its listing is scoped to, and
    /// whether the policies admit it.
    struct Row {
        case: &'static str,
        document: fn(&str, &str) -> String,
        scope: Scope,
        allowed: bool,
    }
    let rows: &[Row] = &[
        Row {
            case: "the granted group, listed by name",
            document: |application, group| allow(LIST_ACTION, &group_arn(application, group)),
            scope: Scope::Granted,
            allowed: true,
        },
        Row {
            case: "a sibling group the grant does not name",
            document: |application, group| allow(LIST_ACTION, &group_arn(application, group)),
            scope: Scope::Sibling,
            allowed: false,
        },
        Row {
            case: "no scope at all under a group-scoped grant",
            document: |application, group| allow(LIST_ACTION, &group_arn(application, group)),
            scope: Scope::Unscoped,
            allowed: false,
        },
        Row {
            case: "no scope at all under a grant over every group",
            document: |_, _| allow(LIST_ACTION, &any_group_arn()),
            scope: Scope::Unscoped,
            allowed: true,
        },
        Row {
            case: "no scope at all under a grant of another action",
            document: |application, group| {
                allow("codedeploy:GetDeployment", &group_arn(application, group))
            },
            scope: Scope::Unscoped,
            allowed: false,
        },
        Row {
            case: "the granted group under a grant reached through wildcards",
            document: |_, _| allow("codedeploy:*", "*"),
            scope: Scope::Granted,
            allowed: true,
        },
    ];

    for (
        index,
        Row {
            case,
            document,
            scope,
            allowed,
        },
    ) in rows.iter().enumerate()
    {
        let emulator = Emulator::with_iam();
        let created = seeded_group(&emulator, application, "Server").await;
        assert_eq!(
            created, group,
            "setup {case:?}: expected the group the resource ARN names, got {created}"
        );
        // A deployment of that group, so a listing the policies admit has something to
        // answer rather than an empty page either way.
        emulator
            .ok(
                "CreateDeployment",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": group,
                    "revision": s3_revision("my-bucket", "app.zip"),
                }),
            )
            .await;
        emulator
            .ok(
                "CreateDeploymentGroup",
                json!({
                    "applicationName": application,
                    "deploymentGroupName": sibling,
                    "serviceRoleArn": "arn:aws:iam::123456789012:role/CodeDeployRole",
                }),
            )
            .await;
        let access_key_id = given_identity(
            &emulator,
            case,
            &format!("{user}-{index}"),
            &document(application, &group),
        )
        .await;
        // The principal the refusal names is the identity this row's key speaks for.
        let principal = format!(
            "arn:aws:iam::{}:user/{user}-{index}",
            engine::emulator_account_id()
        );

        let (request, resource) = match scope {
            Scope::Granted => (
                json!({"applicationName": application, "deploymentGroupName": group}),
                group_arn(application, &group),
            ),
            Scope::Sibling => (
                json!({"applicationName": application, "deploymentGroupName": sibling}),
                group_arn(application, sibling),
            ),
            Scope::Unscoped => (json!({}), any_group_arn()),
        };
        let (status, body) = emulator
            .call_as(&access_key_id, "ListDeployments", request)
            .await;
        if *allowed {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the listing to be served, got {status} with {body:?}"
            );
            assert!(
                body["deployments"].is_array(),
                "case {case:?}: expected a listing, got {body:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "AccessDeniedException"),
            "case {case:?}: expected the call to be refused, got {status} with {body:?}"
        );
        assert_iam_refusal(
            case,
            // The AWS-common access error carries its sentence in `Message`, as the error
            // channel that answers it renders one.
            body["Message"].as_str().unwrap_or_default(),
            &principal,
            &resource,
        );
        // The refusal discloses nothing about the deployments of the account.
        assert!(
            body["deployments"].is_null(),
            "case {case:?}: expected no listing beside the refusal, got {body:?}"
        );
    }
}

/// RULE: the gate bounds the principal and not the operation — the account's own published
/// credential, which holds no identity-based policies, lists as it always did.
#[tokio::test]
async fn the_accounts_own_credential_lists_deployments() {
    let emulator = Emulator::with_iam();
    let application = "unbounded-listing";
    let group = seeded_group(&emulator, application, "Server").await;
    emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": s3_revision("my-bucket", "app.zip"),
            }),
        )
        .await;
    for (case, request) in [
        ("no scope at all", json!({})),
        (
            "scoped to the group",
            json!({"applicationName": application, "deploymentGroupName": group}),
        ),
    ] {
        let listed = emulator.ok("ListDeployments", request).await;
        assert_eq!(
            listed["deployments"].as_array().map(Vec::len),
            Some(1),
            "case {case:?}: expected the account's own credential to read the deployment, got \
             {listed:?}"
        );
    }
}
