// SPDX-License-Identifier: CC0-1.0

//! Whether the IAM policies in force on the CALLER let it act on the cluster a request
//! names, end to end over the wire.
//!
//! THE RULE under test: a cluster is a RESOURCE an identity-based policy statement can be
//! written about — `arn:aws:elasticmapreduce:<region>:<account>:cluster/<id>` — so Amazon EMR
//! decides a request that names a cluster against THAT cluster, under the tags the cluster
//! holds, before it changes anything: a call an explicit `Deny` in force on the calling
//! principal covers is refused with HTTP 400 `AccessDeniedException` carrying IAM's own
//! sentence for that refusal, and the cluster is left exactly as it was. A request that names
//! no cluster addresses no cluster resource, so a statement written about one is not about
//! that request at all.
//!
//! The rows span what the rule generalises over: WHICH resource the deny names (the cluster's
//! own ARN, every cluster of the account and Region, another cluster's ARN), whether it
//! carries a CONDITION over the addressed cluster's tags (one the cluster satisfies, one whose
//! value it does not carry, one whose key it does not carry), which ACTION it names (the one
//! asked for, a wildcard that covers it, another of this service's), and a caller carrying no
//! deny at all. A second test pins the three things the table cannot: the asymmetry between
//! naming the cluster and naming only the instance group, the deny lifted by deleting the
//! policy, and the tag-conditioned deny lifted by removing the tag it is conditioned on.
//!
//! Both tests drive ONE cluster each, restoring the group's count between cases with the
//! account's own credential — which no identity-based policy bounds, so every one of those
//! restorations is also the cluster-scoped resize that credential is served.
//!
//! Amazon EMR, IAM and the token service are mounted on ONE engine, as the router mounts
//! them: the role and its policy are IAM's records, the session is the token service's, and
//! the decision about each Amazon EMR call is Amazon EMR's. Every cluster, every policy and
//! every read of a group goes over the wire.
//!
//! That fixture — the three services on one engine, the roles a launch names, the cluster they
//! launch, and the assumed-role session a document is put on — is `pub(crate)`, because the
//! suite that drives the same rule over the Studio surface and the role hand-over
//! (`crate::studio_least_privilege_authorization`) decides its callers the same way: the
//! fixtures of this crate's tests are one binary, so one reading of each serves both rather
//! than a copy each.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_flow_lifecycle::at;
use crate::step_input_read_authorization::{form_encoded, iam_ok};

/// The Region every request here is signed for, and the one every cluster ARN below names.
pub(crate) const REGION: &str = "us-east-1";

/// The access-key id standing for the account's own published credential: neither the token
/// service nor IAM holds a record for it, so it resolves to the account's ambient identity,
/// which holds no IAM policies. Every fixture is made with it.
const ACCOUNT_KEY: &str = "AKIDEMRCLUSTERAUTHZ";

/// The `RoleSessionName` every `AssumeRole` here asks for — the last segment of the
/// assumed-role ARN a refusal names as the principal.
const SESSION: &str = "resizer";

/// The tag every cluster of this suite carries, which a tag-conditioned statement is written
/// against.
const GUARD_KEY: &str = "guard";
const GUARD_VALUE: &str = "locked";

/// The release every cluster of this suite runs, and the counts its two groups launch with.
const RELEASE_LABEL: &str = "emr-6.15.0";
const TASK_COUNT: i64 = 1;

/// The target every resize below asks the TASK group for, which is not the count it launched
/// with — so an applied resize and a refused one cannot be confused.
const RESIZE_TARGET: i64 = 0;

/// The roles every launch names, written in IAM so the launch's own resolution of them finds
/// what a client created.
const INSTANCE_PROFILE: &str = "emr-cluster-authz-ec2";
const SERVICE_ROLE: &str = "emr-cluster-authz-service";

/// The error code and status this service refuses an unauthorized request with.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The action every row is written about, and one other action of this service a row denies
/// instead.
const RESIZE_ACTION: &str = "elasticmapreduce:ModifyInstanceGroups";
const TERMINATE_ACTION: &str = "elasticmapreduce:TerminateJobFlows";

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal must
/// blame it by — what `sts:GetCallerIdentity` reports for that key.
pub(crate) struct Principal {
    pub(crate) access_key_id: String,
    pub(crate) arn: String,
}

/// Amazon EMR beside the IAM and token services its callers are made with, all on ONE shared
/// engine.
pub(crate) struct Emulator {
    pub(crate) router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing here signs: the `Authorization` header carries only the credential scope,
        // which is where a service reads the caller's access key id and Region from.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_emr_elasticmapreduce::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One `awsJson1_1` Amazon EMR call signed with `access_key_id` in the credential scope.
    pub(crate) async fn emr_as(
        &self,
        access_key_id: &str,
        operation: &str,
        body: Value,
    ) -> (u16, Value) {
        let host = format!("elasticmapreduce.{REGION}.amazonaws.com");
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("ElasticMapReduce.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={access_key_id}/20261216/{REGION}/\
                     elasticmapreduce/aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, payload)
    }

    /// One Amazon EMR call made with the account's own credential that must be served.
    pub(crate) async fn emr_ok(&self, operation: &str, body: Value) -> Value {
        let (status, answered) = self.emr_as(ACCOUNT_KEY, operation, body).await;
        assert_eq!(
            status, 200,
            "setup {operation}: the call must succeed, got {status} with {answered}"
        );
        answered
    }

    /// One `AssumeRole` of the token service, answered as the XML document it serves.
    async fn assume_role(&self, role_arn: &str) -> String {
        let body = format!(
            "Action=AssumeRole&Version=2011-06-15&RoleArn={}&RoleSessionName={}",
            form_encoded(role_arn),
            form_encoded(SESSION),
        );
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "sts.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20261216/{REGION}/sts/\
                     aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "setup AssumeRole: the call must succeed, got {status} with {text}"
        );
        text
    }
}

/// The text of the first `<name>` element of an awsQuery answer, read with the maintained XML
/// reader this workspace already reads an awsQuery answer with.
fn xml_element(document: &str, name: &str) -> Option<String> {
    let mut reader = quick_xml::Reader::from_str(document);
    let mut inside = false;
    let mut text = String::new();
    loop {
        match reader
            .read_event()
            .unwrap_or_else(|error| panic!("the answer must be well-formed XML: {error}"))
        {
            quick_xml::events::Event::Start(start) => {
                inside = start.name().as_ref() == name.as_bytes();
                text.clear();
            }
            quick_xml::events::Event::Text(chunk) if inside => {
                text.push_str(&chunk.xml10_content().unwrap_or_default());
            }
            quick_xml::events::Event::End(end) => {
                if end.name().as_ref() == name.as_bytes() && !text.is_empty() {
                    return Some(text);
                }
                inside = false;
                text.clear();
            }
            quick_xml::events::Event::Eof => return None,
            _ => {}
        }
    }
}

/// The ARN a cluster of this account carries in [`REGION`], which is the value every read of
/// the cluster reports and the resource a policy scoping an action to it names.
pub(crate) fn cluster_arn(cluster_id: &str) -> String {
    format!(
        "arn:aws:elasticmapreduce:{REGION}:{}:cluster/{cluster_id}",
        engine::emulator_account_id()
    )
}

/// One identity-policy document: the grant of this service every row carries, plus the row's
/// own statement where it has one.
fn policy(denial: Option<Value>) -> String {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": "elasticmapreduce:*",
        "Resource": "*",
    })];
    statements.extend(denial);
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// A `Deny` of `action` on `resource`, under `condition` where a row carries one.
fn deny(action: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut statement = json!({ "Effect": "Deny", "Action": action, "Resource": resource });
    if let Some(condition) = condition {
        statement["Condition"] = condition;
    }
    statement
}

/// A clause comparing one `aws:ResourceTag/<key>` of the addressed cluster with `value`.
fn resource_tag_clause(key: &str, value: &str) -> Value {
    json!({ "StringEquals": { format!("aws:ResourceTag/{key}"): value } })
}

/// The instance profile and the service role every launch of this suite names, written in IAM
/// the way a client writes them.
pub(crate) async fn given_launch_roles(aws: &Emulator) {
    let ec2_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ec2.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam_ok(
        &aws.router,
        "launch roles",
        "CreateRole",
        &[
            ("RoleName", INSTANCE_PROFILE.to_string()),
            ("AssumeRolePolicyDocument", ec2_trust),
        ],
    )
    .await;
    iam_ok(
        &aws.router,
        "launch roles",
        "CreateInstanceProfile",
        &[("InstanceProfileName", INSTANCE_PROFILE.to_string())],
    )
    .await;
    iam_ok(
        &aws.router,
        "launch roles",
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", INSTANCE_PROFILE.to_string()),
            ("RoleName", INSTANCE_PROFILE.to_string()),
        ],
    )
    .await;
    let service_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "elasticmapreduce.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam_ok(
        &aws.router,
        "launch roles",
        "CreateRole",
        &[
            ("RoleName", SERVICE_ROLE.to_string()),
            ("AssumeRolePolicyDocument", service_trust),
        ],
    )
    .await;
}

/// A cluster carrying the guard tag and a TASK group of [`TASK_COUNT`] nodes, answering its id
/// and the id of that group.
pub(crate) async fn given_cluster(aws: &Emulator, name: &str) -> (String, String) {
    given_cluster_with_security_configuration(aws, name, None).await
}

/// The security-configuration document that enables RUNTIME ROLES for a cluster's steps: its
/// `AuthorizationConfiguration` carries an `IAMConfiguration` whose
/// `EnableApplicationScopedIAMRole` is true (Amazon EMR Management Guide, "Runtime roles for
/// Amazon EMR steps").
///
/// `pub(crate)` so a suite whose step submission NAMES a runtime role launches its cluster with
/// the configuration that lets the cluster assume one, through one document rather than its own
/// copy.
pub(crate) fn runtime_roles_document() -> String {
    json!({
        "AuthorizationConfiguration": {
            "IAMConfiguration": { "EnableApplicationScopedIAMRole": true },
        },
    })
    .to_string()
}

/// [`given_cluster`], launched with the security configuration `security_configuration` names —
/// which the caller has already stored — so a call the cluster serves only under a configured
/// feature has the configuration that enables it.
pub(crate) async fn given_cluster_with_security_configuration(
    aws: &Emulator,
    name: &str,
    security_configuration: Option<&str>,
) -> (String, String) {
    let mut request = json!({
        "Name": name,
        "ReleaseLabel": RELEASE_LABEL,
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Tags": [{ "Key": GUARD_KEY, "Value": GUARD_VALUE }],
        "Instances": {
            "KeepJobFlowAliveWhenNoSteps": true,
            "InstanceGroups": [
                {
                    "Name": "primary",
                    "InstanceRole": "MASTER",
                    "InstanceType": "m5.xlarge",
                    "InstanceCount": 1,
                },
                {
                    "Name": "workers",
                    "InstanceRole": "TASK",
                    "InstanceType": "c5.xlarge",
                    "InstanceCount": TASK_COUNT,
                },
            ],
        },
    });
    if let Some(named) = security_configuration {
        request["SecurityConfiguration"] = json!(named);
    }
    let launched = aws.emr_ok("RunJobFlow", request).await;
    let cluster_id = launched["JobFlowId"]
        .as_str()
        .unwrap_or_else(|| panic!("RunJobFlow answers a JobFlowId, got {launched}"))
        .to_string();
    let groups = aws
        .emr_ok("ListInstanceGroups", json!({ "ClusterId": &cluster_id }))
        .await;
    let task = groups["InstanceGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|group| group["InstanceGroupType"].as_str() == Some("TASK"))
        .unwrap_or_else(|| panic!("the launched cluster carries a TASK group, got {groups}"));
    let group_id = task["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a reported group carries an Id, got {task}"))
        .to_string();
    (cluster_id, group_id)
}

/// Create the role `role_name` carrying `document` as its one inline policy, assume it, and
/// answer the session's access key id with the session ARN a refusal must name.
pub(crate) async fn assumed_role(
    aws: &Emulator,
    role_name: &str,
    document: String,
) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam_ok(
        &aws.router,
        role_name,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    iam_ok(
        &aws.router,
        role_name,
        "PutRolePolicy",
        &[
            ("RoleName", role_name.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", document),
        ],
    )
    .await;
    let assumed = aws
        .assume_role(&format!("arn:aws:iam::{account}:role/{role_name}"))
        .await;
    Principal {
        access_key_id: xml_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
        arn: xml_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
    }
}

/// The inline policy name every role of this suite carries its document under.
const POLICY_NAME: &str = "emr-cluster-access";

/// The count the group `group_id` of `cluster_id` REQUESTS, read back through
/// `ListInstanceGroups` with the account's own credential.
async fn requested_count(aws: &Emulator, cluster_id: &str, group_id: &str) -> i64 {
    let groups = aws
        .emr_ok("ListInstanceGroups", json!({ "ClusterId": cluster_id }))
        .await;
    let group = groups["InstanceGroups"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|group| group["Id"].as_str() == Some(group_id))
        .unwrap_or_else(|| panic!("no group {group_id} in {groups}"));
    group["RequestedInstanceCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("a reported group states its RequestedInstanceCount, got {group}"))
}

/// The resize this suite asks for: the TASK group down to [`RESIZE_TARGET`], naming the cluster
/// when `name_cluster` is set and naming the group alone otherwise.
fn resize(cluster_id: &str, group_id: &str, name_cluster: bool) -> Value {
    let mut body = json!({
        "InstanceGroups": [{ "InstanceGroupId": group_id, "InstanceCount": RESIZE_TARGET }],
    });
    if name_cluster {
        body["ClusterId"] = json!(cluster_id);
    }
    body
}

/// The resize this suite asks for, sent as `principal`: the TASK group down to
/// [`RESIZE_TARGET`], naming the cluster when `name_cluster` is set and naming the group alone
/// otherwise.
async fn attempt(
    aws: &Emulator,
    principal: &Principal,
    cluster_id: &str,
    group_id: &str,
    name_cluster: bool,
) -> (u16, Value) {
    aws.emr_as(
        &principal.access_key_id,
        "ModifyInstanceGroups",
        resize(cluster_id, group_id, name_cluster),
    )
    .await
}

/// Put the TASK group back to the count it launched with, with the account's own credential —
/// which no identity-based policy bounds, so this restoration is also the cluster-scoped resize
/// that credential is served. Asserted afterwards, so a case starts from a known count whatever
/// the case before it came to.
async fn restored(aws: &Emulator, case: &str, cluster_id: &str, group_id: &str) {
    aws.emr_ok(
        "ModifyInstanceGroups",
        json!({
            "ClusterId": cluster_id,
            "InstanceGroups": [{ "InstanceGroupId": group_id, "InstanceCount": TASK_COUNT }],
        }),
    )
    .await;
    let requested = requested_count(aws, cluster_id, group_id).await;
    assert_eq!(
        requested, TASK_COUNT,
        "case {case:?}: the account's own credential must be served the restoring resize, got \
         {requested}"
    );
}

/// The awsJson1_1 error code, without the namespace the envelope may prefix.
pub(crate) fn error_code(payload: &Value) -> String {
    at(payload, &["__type"])
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// The error message, whichever casing the envelope carries it under.
pub(crate) fn error_message(payload: &Value) -> String {
    at(payload, &["Message"])
        .as_str()
        .or_else(|| at(payload, &["message"]).as_str())
        .unwrap_or_default()
        .to_string()
}

/// Assert `answered` is this service's authorization refusal of `action` on `resource`, worded
/// as IAM words an explicit deny.
fn assert_refused(
    case: &str,
    status: u16,
    answered: &Value,
    principal: &str,
    action: &str,
    resource: &str,
) {
    assert_eq!(
        (status, error_code(answered)),
        (ACCESS_DENIED_STATUS, ACCESS_DENIED.to_string()),
        "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS} {ACCESS_DENIED}, got {status} with \
         {answered}"
    );
    let expected = format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} with \
         an explicit deny in an identity-based policy"
    );
    assert_eq!(
        error_message(answered),
        expected,
        "case {case:?}: expected IAM's own sentence for an explicit deny, got {answered}"
    );
}

/// One row: the statement in force on the session beside its grant of this service, and
/// whether the cluster-scoped resize is then refused.
struct Row {
    case: &'static str,
    /// Names the row's cluster and the role its session is of.
    name: &'static str,
    /// The row's `Deny` statement, built over the ARN of the cluster the row launched.
    denial: fn(&str) -> Option<Value>,
    /// Whether the resize naming the cluster must be refused.
    refused: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an explicit deny on the cluster's own ARN",
            name: "deny-this-cluster",
            denial: |arn| Some(deny(RESIZE_ACTION, arn, None)),
            refused: true,
        },
        Row {
            case: "an explicit deny over every cluster of the account and Region",
            name: "deny-every-cluster",
            denial: |_| Some(deny(RESIZE_ACTION, &cluster_arn("*"), None)),
            refused: true,
        },
        Row {
            case: "an explicit deny whose action wildcard covers the one asked for",
            name: "deny-action-wildcard",
            denial: |arn| Some(deny("elasticmapreduce:Modify*", arn, None)),
            refused: true,
        },
        Row {
            case: "a deny conditioned on the tag the cluster carries",
            name: "deny-on-the-tag",
            denial: |_| {
                Some(deny(
                    RESIZE_ACTION,
                    "*",
                    Some(resource_tag_clause(GUARD_KEY, GUARD_VALUE)),
                ))
            },
            refused: true,
        },
        Row {
            case: "a deny conditioned on a value of that tag the cluster does not carry",
            name: "deny-on-another-value",
            denial: |_| {
                Some(deny(
                    RESIZE_ACTION,
                    "*",
                    Some(resource_tag_clause(GUARD_KEY, "unlocked")),
                ))
            },
            refused: false,
        },
        Row {
            case: "a deny conditioned on a tag key the cluster does not carry",
            name: "deny-on-another-key",
            denial: |_| {
                Some(deny(
                    RESIZE_ACTION,
                    "*",
                    Some(resource_tag_clause("stage", GUARD_VALUE)),
                ))
            },
            refused: false,
        },
        Row {
            case: "a deny naming another cluster's ARN",
            name: "deny-another-cluster",
            denial: |_| Some(deny(RESIZE_ACTION, &cluster_arn("j-ELSEWHERE"), None)),
            refused: false,
        },
        Row {
            case: "a deny of another action of this service on the cluster",
            name: "deny-another-action",
            denial: |arn| Some(deny(TERMINATE_ACTION, arn, None)),
            refused: false,
        },
        Row {
            case: "a grant of this service with no deny at all",
            name: "no-deny",
            denial: |_| None,
            refused: false,
        },
    ]
}

/// RULE: a request naming a cluster is decided against that cluster's ARN under the tags it
/// holds, and an explicit `Deny` covering it refuses the call and changes nothing.
///
/// Every row resizes the SAME cluster, which is what lets the refusal be told from "the deny
/// was ignored": the group's count is restored before each row, so the count read after it is
/// the one that row's call left.
#[tokio::test]
async fn a_cluster_scoped_resize_is_decided_against_the_cluster_the_request_names() {
    let aws = Emulator::new();
    given_launch_roles(&aws).await;
    let (cluster_id, group_id) = given_cluster(&aws, "decided-per-statement").await;
    let arn = cluster_arn(&cluster_id);
    for row in rows() {
        restored(&aws, row.case, &cluster_id, &group_id).await;
        let principal = assumed_role(&aws, row.name, policy((row.denial)(&arn))).await;
        let (status, answered) = attempt(&aws, &principal, &cluster_id, &group_id, true).await;
        if row.refused {
            assert_refused(
                row.case,
                status,
                &answered,
                &principal.arn,
                RESIZE_ACTION,
                &arn,
            );
        } else {
            assert_eq!(
                status, 200,
                "case {:?}: expected the resize to be served, got {status} with {answered}",
                row.case
            );
        }
        let expected = if row.refused {
            TASK_COUNT
        } else {
            RESIZE_TARGET
        };
        let requested = requested_count(&aws, &cluster_id, &group_id).await;
        assert_eq!(
            requested, expected,
            "case {:?}: the TASK group must request {expected} instances, got {requested}",
            row.case
        );
    }
}

/// RULE: the decision is taken against the cluster the REQUEST names, under the tags that
/// cluster holds, on the documents in force at the instant of the call — so the same
/// modification sent with the instance group id alone addresses no cluster and a statement
/// written about one is not about it, removing the tag a clause names lifts the deny
/// conditioned on it, and deleting the document lifts the deny outright.
///
/// One cluster and one modification throughout: only what the request names, what the cluster
/// carries and what the account holds change, so each case is about exactly the thing it
/// varies.
#[tokio::test]
async fn what_the_request_names_the_cluster_carries_and_the_account_holds_decide_the_call() {
    let aws = Emulator::new();
    given_launch_roles(&aws).await;
    let (cluster_id, group_id) = given_cluster(&aws, "lifted-denies").await;
    let arn = cluster_arn(&cluster_id);

    // A deny conditioned on the tag the cluster carries, which the cluster-scoped call is
    // refused by.
    let conditioned = assumed_role(
        &aws,
        "deny-while-tagged",
        policy(Some(deny(
            RESIZE_ACTION,
            "*",
            Some(resource_tag_clause(GUARD_KEY, GUARD_VALUE)),
        ))),
    )
    .await;
    let (status, answered) = attempt(&aws, &conditioned, &cluster_id, &group_id, true).await;
    assert_refused(
        "while the cluster carries the tag",
        status,
        &answered,
        &conditioned.arn,
        RESIZE_ACTION,
        &arn,
    );
    let requested = requested_count(&aws, &cluster_id, &group_id).await;
    assert_eq!(
        requested, TASK_COUNT,
        "case while the cluster carries the tag: the refused resize must change nothing, got \
         {requested}"
    );

    // The SAME modification naming only the group: it addresses no cluster, so the statement
    // written about one is not about it.
    let (status, answered) = attempt(&aws, &conditioned, &cluster_id, &group_id, false).await;
    assert_eq!(
        status, 200,
        "case the group-scoped form: expected the resize to be served, got {status} with \
         {answered}"
    );
    let requested = requested_count(&aws, &cluster_id, &group_id).await;
    assert_eq!(
        requested, RESIZE_TARGET,
        "case the group-scoped form: the served resize must apply, got {requested}"
    );

    // The tag the clause names, removed: the condition no longer holds for this cluster, so
    // the identical cluster-scoped call is served.
    restored(&aws, "once the tag is removed", &cluster_id, &group_id).await;
    aws.emr_ok(
        "RemoveTags",
        json!({ "ResourceId": &cluster_id, "TagKeys": [GUARD_KEY] }),
    )
    .await;
    let (status, answered) = attempt(&aws, &conditioned, &cluster_id, &group_id, true).await;
    assert_eq!(
        status, 200,
        "case once the tag is removed: expected the resize to be served, got {status} with \
         {answered}"
    );
    let requested = requested_count(&aws, &cluster_id, &group_id).await;
    assert_eq!(
        requested, RESIZE_TARGET,
        "case once the tag is removed: the served resize must apply, got {requested}"
    );

    // A second session, denied on the cluster's own ARN: the document it carries is deleted
    // between two identical calls, and only the first is refused.
    restored(&aws, "while the document is in force", &cluster_id, &group_id).await;
    let role = "deny-until-deleted";
    let scoped = assumed_role(&aws, role, policy(Some(deny(RESIZE_ACTION, &arn, None)))).await;
    let (status, answered) = attempt(&aws, &scoped, &cluster_id, &group_id, true).await;
    assert_refused(
        "while the document is in force",
        status,
        &answered,
        &scoped.arn,
        RESIZE_ACTION,
        &arn,
    );
    iam_ok(
        &aws.router,
        role,
        "DeleteRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
        ],
    )
    .await;
    let (status, answered) = attempt(&aws, &scoped, &cluster_id, &group_id, true).await;
    assert_eq!(
        status, 200,
        "case once the denying document is deleted: expected the resize to be served, got \
         {status} with {answered}"
    );
    let requested = requested_count(&aws, &cluster_id, &group_id).await;
    assert_eq!(
        requested, RESIZE_TARGET,
        "case once the denying document is deleted: the served resize must apply, got {requested}"
    );
}
