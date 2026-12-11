// SPDX-License-Identifier: CC0-1.0

//! `PutTypePolicy`, `GetTypePolicy` and `DeleteTypePolicy` end to end over the awsQuery wire:
//! the type policy that shares a private resource type with the other accounts of this
//! organization.
//!
//! The rule every case here holds the service to: **a type policy is ONE document held
//! against a private `RESOURCE` registration of this account and Region — `PutTypePolicy`
//! stores it and REPLACES whatever was there ("each type has no more than one type policy"),
//! `GetTypePolicy` reports it in a normalized form beside the organization it shares the type
//! inside, the account that owns both and the instant of the write, and `DeleteTypePolicy`
//! removes it and succeeds whether or not one was there, leaving the registration itself
//! registered. A document is stored only when it meets every requirement `PutTypePolicy`
//! documents — the one policy version, 1 to 25 statements, an `Effect` of `Allow` or `Deny`,
//! exactly `cloudformation:DescribeType`, the type's own unversioned ARN as the resource, a
//! wildcard or account principal (a wildcard only under a condition that keeps the grant
//! inside this organization), no `NotAction`/`NotResource`/`NotPrincipal` and an alphanumeric
//! `Sid` — and is otherwise refused with the modelled `ValidationException` (400) having
//! written nothing. A category that holds no type policy (`MODULE`, `HOOK`) is the modelled
//! `CFNRegistryException` (400) for all three calls, anything that is not a live private
//! registration of this Region is the modelled `TypeNotFoundException` (404) for all three,
//! and a registration carrying no policy is the modelled `TypePolicyNotFoundException` (404)
//! for the read.**
//!
//! The table spans what the rule generalises over: how a statement names the accounts it
//! shares with (one account id, an account root ARN, several of each, the wildcard under an
//! organization id, an organizational unit's path and an account's full path), how the
//! document is written (one statement as an object, as a list, three statements, the most a
//! policy may carry, a one-value list, indented text), both effects, a `Sid` and no `Sid`;
//! and, on the refusal side, each requirement the API documents, every category and every
//! kind of record that is no live private registration of this Region.
//!
//! `RegisterType` is driven end to end by `extension_registrations.rs`; the registrations
//! below are seeded straight into the store, the same device `extension_registry.rs` and
//! `type_deregistration.rs` use. AWS Organizations is mounted beside CloudFormation on the one
//! engine, exactly as the assembled emulator mounts it, and the organization is created
//! through that service's own `CreateOrganization`: the organization a policy shares a type
//! inside is that service's own record rather than a copy kept here.
//!
//! Every call goes through the real request path (form-encoded body in, XML envelope out), so
//! what is asserted is what a client sees.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::registry::{
    provisioning_type, public_type_arn, registry_type, type_arn, visibility, StoredExtension,
    StoredTypeVersion,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::extension_registry::{OTHER_REGION, PUBLISHER_ID};
use crate::harness::{call, member, refusal, router_with_engine, store, xml_text, REGION};

/// The account every request of this suite is signed for, which is the account that owns the
/// registrations and the policies held against them.
const ACCOUNT_ID: &str = "000000000000";

/// The private RESOURCE registration every accepted case shares.
const SHARED_RESOURCE: &str = "MyOrg::Storage::Bucket";

/// A second private RESOURCE registration, so a write against one record is visible as a
/// write against THAT record alone.
const OTHER_RESOURCE: &str = "MyOrg::Compute::Fleet";

/// A private MODULE registration. `TypeName`'s pattern admits the trailing `::MODULE` segment
/// a module's name carries.
const MODULE_TYPE: &str = "MyOrg::Storage::Thing::MODULE";

/// A private HOOK registration.
const HOOK_TYPE: &str = "MyOrg::Sample::Hook";

/// A private registration every version of which is deprecated: a type that has been
/// deregistered, which is no type a policy can be held against ("the resource type … must not
/// be deprecated").
const DEPRECATED_RESOURCE: &str = "Already::Sample::Resource";

/// A private registration ANOTHER Region's registry holds: the registry is regional, so this
/// one is not addressable from [`REGION`].
const OTHER_REGION_RESOURCE: &str = "Other::Region::Resource";

/// A public third-party extension this account activated, which is no private registration of
/// its own ("you can share only private resource types").
const ACTIVATED_RESOURCE: &str = "MyAlias::Sample::Resource";

/// A name this account's registry holds nothing under.
const UNKNOWN_RESOURCE: &str = "Nothing::Sample::Resource";

/// The accounts a statement shares the type with, as the two forms the API admits: an account
/// id, and the ARN of an account's root.
const MEMBER_ACCOUNT: &str = "111122223333";
const SECOND_MEMBER_ACCOUNT: &str = "444455556666";
const MEMBER_ACCOUNT_ROOT: &str = "arn:aws:iam::111122223333:root";

/// The one action a type policy grants, and the one policy version it may declare — spelled
/// out here rather than read from the crate, because the values a client writes ARE the
/// requirement (source: `smithy_query(query="doc", shape="PutTypePolicy")`).
const SHARED_ACTION: &str = "cloudformation:DescribeType";
const POLICY_VERSION: &str = "2012-10-17";

/// The wire error codes the three operations answer with (`awsQueryError` of each modelled
/// shape).
const REGISTRY_REFUSAL_CODE: &str = "CFNRegistryException";
const NOT_FOUND_CODE: &str = "TypeNotFoundException";
const POLICY_NOT_FOUND_CODE: &str = "TypePolicyNotFoundException";
const VALIDATION_CODE: &str = "ValidationException";

/// An instant to register the seeded versions at, so nothing a case asserts comes from the
/// clock.
fn registered_at() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// One private registration of this account and Region, with one version in active use.
fn registration(region: &str, type_kind: &str, type_name: &str) -> StoredExtension {
    let mut extension = StoredExtension::new(region, type_kind, type_name);
    let arn = extension.arn.clone();
    extension.default_version_id = Some("00000001".to_string());
    let mut version = StoredTypeVersion::new(&arn, "00000001", registered_at());
    version.provisioning_type = Some(provisioning_type::FULLY_MUTABLE.to_string());
    extension.versions = vec![version];
    extension
}

/// A registration every version of which is deprecated, through the same writer a
/// deregistration of the whole extension goes through.
fn deprecated_registration() -> StoredExtension {
    let mut extension = registration(REGION, registry_type::RESOURCE, DEPRECATED_RESOURCE);
    extension.deprecate_every_version();
    extension
}

/// A public THIRD-PARTY extension activated in this account under a type name alias, which is
/// no private registration at all.
fn activated_public_extension() -> StoredExtension {
    let mut extension = registration(REGION, registry_type::RESOURCE, ACTIVATED_RESOURCE);
    extension.visibility = visibility::PUBLIC.to_string();
    extension.default_version_id = None;
    extension.publisher_id = Some(PUBLISHER_ID.to_string());
    extension.original_type_name = Some("Publisher::Sample::Resource".to_string());
    extension.original_type_arn = Some(public_type_arn(
        REGION,
        registry_type::RESOURCE,
        "Publisher::Sample::Resource",
    ));
    extension.is_activated = Some(true);
    extension
}

/// Every record the seeded registry holds.
fn seeded_records() -> Vec<StoredExtension> {
    vec![
        registration(REGION, registry_type::RESOURCE, SHARED_RESOURCE),
        registration(REGION, registry_type::RESOURCE, OTHER_RESOURCE),
        registration(REGION, registry_type::MODULE, MODULE_TYPE),
        registration(REGION, registry_type::HOOK, HOOK_TYPE),
        registration(OTHER_REGION, registry_type::RESOURCE, OTHER_REGION_RESOURCE),
        deprecated_registration(),
        activated_public_extension(),
    ]
}

/// A router carrying CloudFormation and AWS Organizations on ONE engine, with the registry
/// seeded and the account already MANAGING an organization — the state every case below runs
/// in — plus the id of that organization.
///
/// The organization is created through Organizations' own `CreateOrganization`, over that
/// service's own awsJson wire, rather than written into its store: the organization
/// CloudFormation reports for a type policy is that service's own record, so it is established
/// by the one request a client sends to establish it.
async fn sharing_registry() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>, String) {
    let (mut router, engine) = router_with_engine();
    router.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    store(&engine).lock().extensions = seeded_records();
    let organization_id = create_organization(&router).await;
    (router, engine, organization_id)
}

/// Put this account in an organization it manages, and answer that organization's id.
async fn create_organization(router: &MultiServiceRouter) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://organizations.{REGION}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "AWSOrganizationsV20161128.CreateOrganization",
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/organizations/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from_static(b"{}"))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(response.into_body().as_ref()).to_string();
    assert_eq!(
        status, 200,
        "the account must manage an organization first, CreateOrganization answered {status} \
         {body}"
    );
    let answered: Value = serde_json::from_str(&body).expect("a JSON answer");
    answered["Organization"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the organization's id, got {body}"))
        .to_string()
}

/// The ARN the registry holds for a private registration of this Region, which is the ARN a
/// type policy's resource element must name.
fn shared_type_arn(type_name: &str) -> String {
    type_arn(REGION, registry_type::RESOURCE, type_name)
}

async fn put_policy(
    router: &MultiServiceRouter,
    type_kind: &str,
    type_name: &str,
    document: &str,
) -> (u16, String) {
    call(
        router,
        "PutTypePolicy",
        &[
            member("Type", type_kind),
            member("TypeName", type_name),
            member("PolicyDocument", document),
        ],
    )
    .await
}

async fn get_policy(
    router: &MultiServiceRouter,
    type_kind: &str,
    type_name: &str,
) -> (u16, String) {
    call(
        router,
        "GetTypePolicy",
        &[member("Type", type_kind), member("TypeName", type_name)],
    )
    .await
}

async fn delete_policy(
    router: &MultiServiceRouter,
    type_kind: &str,
    type_name: &str,
) -> (u16, String) {
    call(
        router,
        "DeleteTypePolicy",
        &[member("Type", type_kind), member("TypeName", type_name)],
    )
    .await
}

/// One statement sharing the type with `principal`, under `effect`, carrying `condition` where
/// the case states one.
fn statement(
    sid: Option<&str>,
    effect: &str,
    principal: Value,
    condition: Option<Value>,
    type_name: &str,
) -> Value {
    let mut written = serde_json::Map::new();
    if let Some(sid) = sid {
        written.insert("Sid".to_string(), json!(sid));
    }
    written.insert("Effect".to_string(), json!(effect));
    written.insert("Principal".to_string(), principal);
    written.insert("Action".to_string(), json!(SHARED_ACTION));
    written.insert("Resource".to_string(), json!(shared_type_arn(type_name)));
    if let Some(condition) = condition {
        written.insert("Condition".to_string(), condition);
    }
    Value::Object(written)
}

/// A document carrying `statements`, written as the list form.
fn policy(statements: Vec<Value>) -> String {
    json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
}

/// One `Condition` block: `operator` comparing `key` against `value`, built member by member
/// so the clause and the key a case names reach the document as written.
fn condition(operator: &str, key: &str, value: &str) -> Value {
    let mut compared = serde_json::Map::new();
    compared.insert(key.to_string(), json!(value));
    let mut clause = serde_json::Map::new();
    clause.insert(operator.to_string(), Value::Object(compared));
    Value::Object(clause)
}

/// One row of the accepted-document table.
struct PolicyCase {
    case: &'static str,
    document: String,
}

/// Every document this API stores, each differing in what the rule generalises over.
fn accepted_documents(organization_id: &str) -> Vec<PolicyCase> {
    let organization_root_path = format!("{organization_id}/r-ab12/");
    let organizational_unit_path = format!("{organization_id}/r-ab12/ou-ab12-11111111/*");
    vec![
        PolicyCase {
            case: "one account by its id, in a statement list",
            document: policy(vec![statement(
                Some("Share"),
                "Allow",
                json!({"AWS": MEMBER_ACCOUNT}),
                None,
                SHARED_RESOURCE,
            )]),
        },
        PolicyCase {
            case: "one account by its root ARN, the statement written as an object",
            document: json!({
                "Version": POLICY_VERSION,
                "Statement": statement(
                    None,
                    "Allow",
                    json!({"AWS": MEMBER_ACCOUNT_ROOT}),
                    None,
                    SHARED_RESOURCE,
                ),
            })
            .to_string(),
        },
        PolicyCase {
            case: "several accounts, in both forms",
            document: policy(vec![statement(
                Some("Share2"),
                "Allow",
                json!({"AWS": [MEMBER_ACCOUNT, SECOND_MEMBER_ACCOUNT, MEMBER_ACCOUNT_ROOT]}),
                None,
                SHARED_RESOURCE,
            )]),
        },
        PolicyCase {
            case: "the whole organization, by its id under a wildcard principal",
            document: policy(vec![statement(
                Some("ShareOrg"),
                "Allow",
                json!("*"),
                Some(json!({"StringEquals": {"aws:PrincipalOrgID": organization_id}})),
                SHARED_RESOURCE,
            )]),
        },
        PolicyCase {
            case: "an organizational unit and its children, by path",
            document: policy(vec![statement(
                None,
                "Allow",
                json!("*"),
                Some(json!({
                    "ForAnyValue:StringLike": {
                        "aws:PrincipalOrgPaths": [organizational_unit_path]
                    }
                })),
                SHARED_RESOURCE,
            )]),
        },
        PolicyCase {
            case: "an account's full path",
            document: policy(vec![statement(
                None,
                "Allow",
                json!("*"),
                Some(json!({
                    "ForAnyValue:StringEquals": {
                        "aws:PrincipalOrgPaths": organization_root_path
                    }
                })),
                SHARED_RESOURCE,
            )]),
        },
        PolicyCase {
            case: "a Deny beside two Allows",
            document: policy(vec![
                statement(
                    Some("Allowed"),
                    "Allow",
                    json!({"AWS": MEMBER_ACCOUNT}),
                    None,
                    SHARED_RESOURCE,
                ),
                statement(
                    Some("AlsoAllowed"),
                    "Allow",
                    json!({"AWS": SECOND_MEMBER_ACCOUNT}),
                    None,
                    SHARED_RESOURCE,
                ),
                statement(
                    Some("Denied"),
                    "Deny",
                    json!({"AWS": SECOND_MEMBER_ACCOUNT}),
                    None,
                    SHARED_RESOURCE,
                ),
            ]),
        },
        PolicyCase {
            case: "the action and the resource written as one-value lists",
            document: json!({
                "Version": POLICY_VERSION,
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"AWS": [MEMBER_ACCOUNT]},
                    "Action": [SHARED_ACTION],
                    "Resource": [shared_type_arn(SHARED_RESOURCE)],
                }],
            })
            .to_string(),
        },
        PolicyCase {
            case: "a document written with indentation and newlines",
            document: serde_json::to_string_pretty(&json!({
                "Version": POLICY_VERSION,
                "Statement": [statement(
                    Some("Indented"),
                    "Allow",
                    json!({"AWS": MEMBER_ACCOUNT}),
                    None,
                    SHARED_RESOURCE,
                )],
            }))
            .expect("a rendered document"),
        },
        PolicyCase {
            case: "the most statements a type policy may carry",
            document: policy(
                (0..25)
                    .map(|at| {
                        statement(
                            Some(&format!("Share{at}")),
                            "Allow",
                            json!({"AWS": MEMBER_ACCOUNT}),
                            None,
                            SHARED_RESOURCE,
                        )
                    })
                    .collect(),
            ),
        },
    ]
}

/// What one `GetTypePolicy` read reports.
struct ReportedPolicy {
    document: String,
    organization_id: Option<String>,
    owner_account_id: Option<String>,
    updated_at: Option<String>,
}

/// One `GetTypePolicy` read of a policy a case expects to be there.
async fn reported_policy(
    case: &str,
    router: &MultiServiceRouter,
    type_name: &str,
) -> ReportedPolicy {
    let (status, body) = get_policy(router, registry_type::RESOURCE, type_name).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the policy read to succeed, got {status} {body}"
    );
    ReportedPolicy {
        document: xml_text(&body, "PolicyDocument")
            .unwrap_or_else(|| panic!("case {case:?}: no PolicyDocument in {body}")),
        organization_id: xml_text(&body, "OrganizationId"),
        owner_account_id: xml_text(&body, "OwnerAccountId"),
        updated_at: xml_text(&body, "UpdatedAt"),
    }
}

/// Every document the API stores is stored, reported with the organization it shares the type
/// inside and the account that owns it, saying exactly what was submitted — and the form it is
/// reported in is a fixed point, so a client that puts back what it read sees no drift.
#[tokio::test]
async fn a_put_policy_is_reported_as_submitted() {
    let (router, _engine, organization_id) = sharing_registry().await;
    for PolicyCase { case, document } in accepted_documents(&organization_id) {
        let (status, body) =
            put_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE, &document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the policy to be stored, got {status} {body}"
        );
        let reported = reported_policy(case, &router, SHARED_RESOURCE).await;
        let submitted: Value = serde_json::from_str(&document).expect("a JSON document");
        let read: Value = serde_json::from_str(&reported.document).unwrap_or_else(|_| {
            panic!(
                "case {case:?}: expected a JSON document, got {:?}",
                reported.document
            )
        });
        assert_eq!(
            read, submitted,
            "case {case:?}: expected the stored document to say what was submitted, got {:?}",
            reported.document
        );
        assert_eq!(
            reported.organization_id.as_deref(),
            Some(organization_id.as_str()),
            "case {case:?}: expected the organization the policy applies to, got {:?}",
            reported.organization_id
        );
        assert_eq!(
            reported.owner_account_id.as_deref(),
            Some(ACCOUNT_ID),
            "case {case:?}: expected the owning account, got {:?}",
            reported.owner_account_id
        );
        assert!(
            reported
                .updated_at
                .as_deref()
                .is_some_and(|at| !at.is_empty()),
            "case {case:?}: expected the instant of the write, got {:?}",
            reported.updated_at
        );
        // The normalized form is a fixed point: putting back what was read reports the very
        // same text.
        let (status, body) = put_policy(
            &router,
            registry_type::RESOURCE,
            SHARED_RESOURCE,
            &reported.document,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the reported document to be storable, got {status} {body}"
        );
        let again = reported_policy(case, &router, SHARED_RESOURCE).await;
        assert_eq!(
            again.document, reported.document,
            "case {case:?}: expected the normalized form to be a fixed point, got {:?}",
            again.document
        );
    }
}

/// The lifecycle of one type policy: a put stores it, a second put REPLACES it, a read
/// reports whatever is there, a delete removes it and a second delete still succeeds — and
/// the registration itself stays registered throughout, since "deleting a type policy doesn't
/// deregister or change the type".
#[tokio::test]
async fn a_type_policy_is_replaced_and_deleted() {
    let (router, _engine, organization_id) = sharing_registry().await;
    // Nothing shared yet: the read says the type has no policy rather than that the type is
    // not there.
    let (status, body) = get_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE).await;
    let (code, message) = refusal(&body);
    assert_eq!(
        (status, code.as_str()),
        (404, POLICY_NOT_FOUND_CODE),
        "case \"never shared\": expected the policy-not-found refusal, got {status} {body}"
    );
    assert_eq!(
        message,
        format!(
            "The type '{SHARED_RESOURCE}' does not have a type policy. To create one, use \
             PutTypePolicy."
        ),
        "case \"never shared\": unexpected message"
    );

    let first = policy(vec![statement(
        Some("First"),
        "Allow",
        json!({"AWS": MEMBER_ACCOUNT}),
        None,
        SHARED_RESOURCE,
    )]);
    let second = policy(vec![statement(
        Some("Second"),
        "Deny",
        json!({"AWS": SECOND_MEMBER_ACCOUNT}),
        None,
        SHARED_RESOURCE,
    )]);
    for (case, document) in [("the first policy", &first), ("the replacement", &second)] {
        let (status, body) =
            put_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE, document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the policy to be stored, got {status} {body}"
        );
        let reported = reported_policy(case, &router, SHARED_RESOURCE).await;
        let read: Value = serde_json::from_str(&reported.document).expect("a JSON document");
        let submitted: Value = serde_json::from_str(document).expect("a JSON document");
        assert_eq!(
            read, submitted,
            "case {case:?}: expected the policy the last put left, got {:?}",
            reported.document
        );
        assert_eq!(
            reported.organization_id.as_deref(),
            Some(organization_id.as_str()),
            "case {case:?}: expected the organization the policy applies to, got {:?}",
            reported.organization_id
        );
    }
    // A policy is held against ONE record: the other registration still has none.
    let (status, body) = get_policy(&router, registry_type::RESOURCE, OTHER_RESOURCE).await;
    let (code, _) = refusal(&body);
    assert_eq!(
        (status, code.as_str()),
        (404, POLICY_NOT_FOUND_CODE),
        "case \"another registration\": expected it to carry no policy, got {status} {body}"
    );

    for case in ["the delete", "a repeated delete"] {
        let (status, body) = delete_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the delete to succeed, got {status} {body}"
        );
        let (status, body) = get_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE).await;
        let (code, _) = refusal(&body);
        assert_eq!(
            (status, code.as_str()),
            (404, POLICY_NOT_FOUND_CODE),
            "case {case:?}: expected no policy afterwards, got {status} {body}"
        );
    }
    // The type is still registered: a delete of its policy deregisters nothing.
    let (status, body) = call(
        &router,
        "DescribeType",
        &[
            member("Type", registry_type::RESOURCE),
            member("TypeName", SHARED_RESOURCE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the type after its policy is deleted\": expected it still registered, got \
         {status} {body}"
    );
    assert_eq!(
        (
            xml_text(&body, "TypeName").as_deref(),
            xml_text(&body, "DeprecatedStatus").as_deref()
        ),
        (Some(SHARED_RESOURCE), Some("LIVE")),
        "case \"the type after its policy is deleted\": expected it still registered and in \
         active use, got {body}"
    );
}

/// Reading a policy changes nothing a later caller sees: two reads report the same policy, and
/// the policy is still there after both.
#[tokio::test]
async fn reading_a_type_policy_changes_nothing() {
    let (router, engine, _organization_id) = sharing_registry().await;
    let document = policy(vec![statement(
        Some("Share"),
        "Allow",
        json!({"AWS": MEMBER_ACCOUNT}),
        None,
        SHARED_RESOURCE,
    )]);
    let (status, body) =
        put_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE, &document).await;
    assert_eq!(
        status, 200,
        "the policy must be stored first, got {status} {body}"
    );
    let before = format!("{:?}", store(&engine).lock().extensions);
    let first = reported_policy("the first read", &router, SHARED_RESOURCE).await;
    let second = reported_policy("the second read", &router, SHARED_RESOURCE).await;
    assert_eq!(
        (
            second.document.as_str(),
            second.owner_account_id.as_deref(),
            second.updated_at.as_deref(),
        ),
        (
            first.document.as_str(),
            first.owner_account_id.as_deref(),
            first.updated_at.as_deref(),
        ),
        "case \"two reads\": expected the same policy twice, got {:?}",
        second.document
    );
    let after = format!("{:?}", store(&engine).lock().extensions);
    assert_eq!(
        after, before,
        "case \"two reads\": expected the registry left as it was"
    );
}

/// One row of the refusal table: a document that breaks one requirement, and the sentence the
/// refusal carries.
struct RefusedDocument {
    case: &'static str,
    document: String,
    expected: &'static str,
}

/// Each requirement `PutTypePolicy` documents refuses the document that breaks it, with the
/// modelled `ValidationException` and a sentence naming that requirement — and a refused put
/// writes nothing.
#[tokio::test]
async fn a_document_breaking_a_requirement_is_refused_and_stores_nothing() {
    let (router, _engine, organization_id) = sharing_registry().await;
    let shared = shared_type_arn(SHARED_RESOURCE);
    let accepted = policy(vec![statement(
        Some("Share"),
        "Allow",
        json!({"AWS": MEMBER_ACCOUNT}),
        None,
        SHARED_RESOURCE,
    )]);
    let conditioned = |operator: &str, key: &str, value: &str| {
        policy(vec![statement(
            None,
            "Allow",
            json!("*"),
            Some(condition(operator, key, value)),
            SHARED_RESOURCE,
        )])
    };
    let cases = vec![
        RefusedDocument {
            case: "a text that is not JSON",
            document: "not a policy".to_string(),
            expected: "not JSON",
        },
        RefusedDocument {
            case: "the legacy policy version",
            document: accepted.replace(POLICY_VERSION, "2008-10-17"),
            expected: "Version must be 2012-10-17",
        },
        RefusedDocument {
            case: "an effect the language does not define",
            document: accepted.replace("Allow", "Permit"),
            expected: "Effect must be Allow or Deny",
        },
        RefusedDocument {
            case: "one statement past the most a policy may carry",
            document: policy(
                (0..26)
                    .map(|at| {
                        statement(
                            Some(&format!("Share{at}")),
                            "Allow",
                            json!({"AWS": MEMBER_ACCOUNT}),
                            None,
                            SHARED_RESOURCE,
                        )
                    })
                    .collect(),
            ),
            expected: "1 to 25 statements",
        },
        RefusedDocument {
            case: "an action beside the one a type policy grants",
            document: accepted.replace(SHARED_ACTION, "cloudformation:DeregisterType"),
            expected: "Action must be exactly cloudformation:DescribeType",
        },
        RefusedDocument {
            case: "a version id appended to the resource",
            document: accepted.replace(&shared, &format!("{shared}/00000001")),
            expected: "Resource must be the unversioned ARN of the type",
        },
        RefusedDocument {
            case: "a trailing wildcard on the resource",
            document: accepted.replace(&shared, &format!("{shared}/*")),
            expected: "Resource must be the unversioned ARN of the type",
        },
        RefusedDocument {
            case: "another type's ARN as the resource",
            document: accepted.replace(&shared, &shared_type_arn(OTHER_RESOURCE)),
            expected: "Resource must be the unversioned ARN of the type",
        },
        RefusedDocument {
            case: "a principal that names no account",
            document: accepted.replace(MEMBER_ACCOUNT, "11112222333"),
            expected: "Principal must be",
        },
        RefusedDocument {
            case: "a principal type the API does not support",
            document: accepted.replace(r#""AWS""#, r#""Service""#),
            expected: "Principal must be",
        },
        RefusedDocument {
            case: "a wildcard principal with no condition",
            document: policy(vec![statement(
                None,
                "Allow",
                json!("*"),
                None,
                SHARED_RESOURCE,
            )]),
            expected: "must include a Condition",
        },
        RefusedDocument {
            case: "a comparison the API does not support",
            document: conditioned("StringLike", "aws:PrincipalOrgID", &organization_id),
            expected: "Condition supports only",
        },
        RefusedDocument {
            case: "a condition key the API does not support",
            document: conditioned("StringEquals", "aws:PrincipalAccount", MEMBER_ACCOUNT),
            expected: "Condition supports only",
        },
        RefusedDocument {
            case: "an organization id outside the caller's own",
            document: conditioned("StringEquals", "aws:PrincipalOrgID", "o-zzzzz99999"),
            expected: "must stay in organization",
        },
        RefusedDocument {
            case: "an organization path outside the caller's own",
            document: conditioned(
                "ForAnyValue:StringLike",
                "aws:PrincipalOrgPaths",
                "o-zzzzz99999/r-ab12/*",
            ),
            expected: "must stay in organization",
        },
        RefusedDocument {
            case: "an element the API does not support",
            document: accepted.replace(r#""Action""#, r#""NotAction""#),
            expected: "NotAction isn't supported",
        },
        RefusedDocument {
            case: "a Sid that is not alphanumeric",
            document: accepted.replace(r#""Share""#, r#""Share-1""#),
            expected: "Sid values must be alphanumeric",
        },
    ];
    for RefusedDocument {
        case,
        document,
        expected,
    } in cases
    {
        let (status, body) =
            put_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE, &document).await;
        let (code, message) = refusal(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION_CODE),
            "case {case:?}: expected the modelled validation refusal, got {status} {body}"
        );
        assert!(
            message.contains(expected),
            "case {case:?}: expected a refusal carrying {expected:?}, got {message:?}"
        );
        // A refusal writes nothing: the type still has no policy at all.
        let (status, body) = get_policy(&router, registry_type::RESOURCE, SHARED_RESOURCE).await;
        let (code, _) = refusal(&body);
        assert_eq!(
            (status, code.as_str()),
            (404, POLICY_NOT_FOUND_CODE),
            "case {case:?}: expected the refused document to be stored nowhere, got {status} \
             {body}"
        );
    }
}

/// A category that holds no type policy is refused by all three operations with the registry's
/// own modelled `CFNRegistryException`, naming the category refused — and anything that is not
/// a live private registration of this Region is the modelled `TypeNotFoundException`, naming
/// the type the request identified.
#[tokio::test]
async fn the_three_operations_refuse_what_holds_no_type_policy() {
    let (router, _engine, _organization_id) = sharing_registry().await;
    let document = policy(vec![statement(
        Some("Share"),
        "Allow",
        json!({"AWS": MEMBER_ACCOUNT}),
        None,
        SHARED_RESOURCE,
    )]);
    for (case, type_kind, type_name) in [
        ("a module", registry_type::MODULE, MODULE_TYPE),
        ("a Hook", registry_type::HOOK, HOOK_TYPE),
    ] {
        for operation in ["PutTypePolicy", "GetTypePolicy", "DeleteTypePolicy"] {
            let (status, body) = match operation {
                "PutTypePolicy" => put_policy(&router, type_kind, type_name, &document).await,
                "GetTypePolicy" => get_policy(&router, type_kind, type_name).await,
                _ => delete_policy(&router, type_kind, type_name).await,
            };
            let (code, message) = refusal(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, REGISTRY_REFUSAL_CODE),
                "case {case:?} through {operation}: expected the registry's own refusal, got \
                 {status} {body}"
            );
            assert_eq!(
                message,
                format!("TypePolicy is not supported for {type_kind} types"),
                "case {case:?} through {operation}: unexpected message"
            );
        }
    }
    for (case, type_name) in [
        ("a name the registry holds nothing under", UNKNOWN_RESOURCE),
        ("a registration another Region holds", OTHER_REGION_RESOURCE),
        ("a public extension this account activated", ACTIVATED_RESOURCE),
        ("a registration already deregistered", DEPRECATED_RESOURCE),
    ] {
        for operation in ["PutTypePolicy", "GetTypePolicy", "DeleteTypePolicy"] {
            let (status, body) = match operation {
                "PutTypePolicy" => {
                    put_policy(&router, registry_type::RESOURCE, type_name, &document).await
                }
                "GetTypePolicy" => get_policy(&router, registry_type::RESOURCE, type_name).await,
                _ => delete_policy(&router, registry_type::RESOURCE, type_name).await,
            };
            let (code, message) = refusal(&body);
            assert_eq!(
                (status, code.as_str()),
                (404, NOT_FOUND_CODE),
                "case {case:?} through {operation}: expected the not-found refusal, got {status} \
                 {body}"
            );
            assert_eq!(
                message,
                format!("The type '{type_name}' cannot be found."),
                "case {case:?} through {operation}: unexpected message"
            );
        }
    }
}
