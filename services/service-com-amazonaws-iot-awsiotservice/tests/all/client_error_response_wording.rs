// SPDX-License-Identifier: CC0-1.0

//! What a CLIENT reads off a refusal of this service: the clause a constraint broken by a
//! list's elements is stated at, which half of a clause states the value that was rejected,
//! the sentence a plane words its own refusal in, and the error SHAPE the answer names.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK
//! client would see rather than an internal function's return value.
//!
//! The rules under test, each over a TABLE whose rows differ along what the rule
//! generalises over (the operation, the member, the binding, the value, the size of a
//! collection, the end of a bound):
//!
//! * a constraint a list's ELEMENTS broke is ONE clause stated at the COLLECTION member,
//!   quoting the list the request submitted and listing the element shape's whole declared
//!   constraint set, however many of its elements broke it;
//! * a clause about a `@length` or a `@pattern` states the text that was rejected for the
//!   members this service states it for — a task id, the id or name a template catalog is
//!   addressed by, the certificate id a resource identifier names — and the requirement
//!   alone for every other member;
//! * a value outside an ENUMERATED set is quoted beside the set, except at the status a
//!   certificate REGISTRATION proposes, where the set is advertised alone; and the set is
//!   the whole type's, the transitional status included;
//! * a registration that names a status only the service sets is refused after the action it
//!   asked for — registering a certificate — and not after a status transition;
//! * a name outside the catalog of audit checks is refused in ONE fixed sentence that echoes
//!   nothing of the name, whichever operation of the audit family it arrived at, and a
//!   resource identifier that identifies nothing is refused with the identifier the request
//!   carried stated in it;
//! * a job TARGET that names no thing group is refused in the jobs plane's own sentence over
//!   the name the target ARN carried, with no account prefix anywhere in it;
//! * the aggregation reads refuse an index name outside the catalog by naming the catalog,
//!   where the index registry's own read names the name it could not recognise;
//! * the legacy bad-request shape is named in `x-amzn-errortype` qualified with the service's
//!   API doc namespace wherever a refusal of this service answers it.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for. No refusal here is regional, so no
/// assertion depends on it.
const REGION: &str = "eu-central-1";

/// `InvalidRequestException` as the classic surface of AWS IoT names it in
/// `x-amzn-errortype`: the shape name, a `:`, and the service's API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// A `deviceCertificateId` of the modelled form — `length 64..64` — for the rows about some
/// OTHER member of an audit-suppression request.
const WELL_FORMED_CERTIFICATE_ID: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

/// An audit check this service's catalog holds, for the rows that break another rule.
const AUDIT_CHECK: &str = "DEVICE_CERTIFICATE_SHARED_CHECK";

/// Material that is no X.509 certificate, for the rows a registration refuses on its
/// `status` — which is resolved before any material is read.
const UNREADABLE_PEM: &str = "-----BEGIN CERTIFICATE-----\nnot-a-certificate\n-----END CERTIFICATE-----";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service. The signature itself is never checked
/// here — the harness turns request authentication off, exactly as an unauthenticated
/// emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The `x-amzn-errortype` header, verbatim — including any namespace the shape name is
    /// qualified with.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_type,
            body,
        }
    }

    /// Ask for the percentiles of `percents` over the thing index.
    async fn percentiles(&self, percents: &Value) -> Reply {
        self.call(
            "POST",
            "/indices/percentiles",
            Some(&json!({
                "queryString": "thingName:*",
                "aggregationField": "registry.version",
                "percents": percents,
            })),
        )
        .await
    }

    /// Read one audit suppression by the pair that identifies it.
    async fn describe_suppression(&self, check_name: &str, identifier: &Value) -> Reply {
        self.call(
            "POST",
            "/audit/suppressions/describe",
            Some(&json!({ "checkName": check_name, "resourceIdentifier": identifier })),
        )
        .await
    }
}

/// The envelope a refusal of `clauses` carries, counted as AWS counts them.
fn envelope(clauses: &[String]) -> String {
    let opening = match clauses.len() {
        1 => "1 validation error detected: ".to_string(),
        n => format!("{n} validation errors detected: "),
    };
    format!("{opening}{}", clauses.join("; "))
}

/// RULE: a constraint broken by a list's ELEMENTS is ONE validation error stated at the
/// COLLECTION member — quoting the list the request submitted and listing the element
/// shape's whole declared constraint set — however many of the list's elements broke it and
/// whichever end of the bound they broke.
///
/// SOURCE of the set and its order: `smithy_query(query="shape",shape="PercentList,Percent")`
/// — a list whose `Percent` element is a double with `@range min 0, max 100`, stated maximum
/// first.
#[tokio::test]
async fn an_element_constraint_is_one_clause_at_the_collection_member() {
    let set = "Member must satisfy constraint: [Member must have value less than or equal to \
               100, Member must have value greater than or equal to 0]";
    // The rows differ along what the rule generalises over: which end of the element's bound
    // the list breaks, how many elements break it, and how many well-formed elements sit
    // beside them.
    let rows = [
        ("one element past the maximum", json!([100.5]), "[100.5]"),
        ("one element below the minimum", json!([-0.5]), "[-0.5]"),
        (
            "two elements past the maximum",
            json!([100.5, 101.5]),
            "[100.5, 101.5]",
        ),
        (
            "one offending element beside two admitted ones",
            json!([1.5, 200.5, 99.5]),
            "[1.5, 200.5, 99.5]",
        ),
        (
            "one element past each end of the bound",
            json!([-1.5, 100.5]),
            "[-1.5, 100.5]",
        ),
    ];

    for (case, percents, quoted) in rows {
        let emulator = Emulator::new();
        let reply = emulator.percentiles(&percents).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        let expected = envelope(&[format!(
            "Value '{quoted}' at 'percents' failed to satisfy constraint: {set}"
        )]);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// The other side of that decision: a `percents` list every element of which satisfies the
/// element shape draws no constraint envelope at all, so the clauses above are about the
/// values the rows sent and not about the operation.
#[tokio::test]
async fn a_percents_list_within_the_element_bound_is_not_refused_that_way() {
    for percents in [json!([0.0]), json!([100.0]), json!([1.0, 50.5, 99.0])] {
        let emulator = Emulator::new();
        let reply = emulator.percentiles(&percents).await;
        assert!(
            !reply.message().contains(" validation error"),
            "case {percents:?}: expected no constraint clause, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

/// RULE: a clause about a `@length` or a `@pattern` states the text that was rejected, at
/// either end of whatever bound the member's own type declares and in whatever binding the
/// model gives it.
#[tokio::test]
async fn a_clause_states_the_rejected_text_for_the_members_this_service_states_it_for() {
    // The rows span the two classes (a length bound at either end, an expression), three
    // bindings (a URI label, a query parameter, a body member reached inside a structure),
    // and four operations.
    let long_template_id = "a".repeat(65);
    let long_managed_name = "b".repeat(65);
    let long_task_id = "c".repeat(129);
    let short_certificate_id = "0123456789abcdef";
    let unexpressible_template_id = "template~id";

    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "a job template id past its length maximum",
            "DELETE",
            format!("/job-templates/{long_template_id}"),
            None,
            format!(
                "Value '{long_template_id}' at 'jobTemplateId' failed to satisfy constraint: \
                 Member must have length less than or equal to 64"
            ),
        ),
        (
            "a job template id outside its expression",
            "DELETE",
            format!("/job-templates/{unexpressible_template_id}"),
            None,
            format!(
                "Value '{unexpressible_template_id}' at 'jobTemplateId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_-]+"
            ),
        ),
        (
            "a managed job template name past its length maximum",
            "GET",
            format!("/managed-job-templates?templateName={long_managed_name}"),
            None,
            format!(
                "Value '{long_managed_name}' at 'templateName' failed to satisfy constraint: \
                 Member must have length less than or equal to 64"
            ),
        ),
        (
            "a mitigation-action task id past its length maximum",
            "GET",
            format!("/audit/mitigationactions/tasks/{long_task_id}"),
            None,
            format!(
                "Value '{long_task_id}' at 'taskId' failed to satisfy constraint: Member must \
                 have length less than or equal to 128"
            ),
        ),
        (
            "a device certificate id short of its length minimum",
            "POST",
            "/audit/suppressions/describe".to_string(),
            Some(json!({
                "checkName": AUDIT_CHECK,
                "resourceIdentifier": { "deviceCertificateId": short_certificate_id },
            })),
            format!(
                "Value '{short_certificate_id}' at 'resourceIdentifier.deviceCertificateId' \
                 failed to satisfy constraint: Member must have length greater than or equal \
                 to 64"
            ),
        ),
    ];

    for (case, method, path, body, clause) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        let expected = envelope(&[clause]);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// The other half of the same split: the few members this service does NOT state the rejected
/// text for keep the clause that names the requirement alone, so the rows above are the rule
/// and these are the exception.
#[tokio::test]
async fn a_member_stated_without_its_value_keeps_the_valueless_clause() {
    // `TransferCertificate$targetAwsAccount` (@httpQuery, `length 12..12, pattern ^[0-9]+$`)
    // and `SetDefaultPolicyVersion$policyVersionId` (@httpLabel, `pattern ^[0-9]+$`)
    // (`smithy_query(query="operation",operation="TransferCertificate")`,
    // `smithy_query(query="operation",operation="SetDefaultPolicyVersion")`): one past a
    // length bound and one outside an expression, in two bindings.
    let well_formed_certificate_id = "0".repeat(64);
    let long_account_id = "1".repeat(13);
    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "a transfer target account past its length maximum",
            "PATCH",
            format!(
                "/transfer-certificate/{well_formed_certificate_id}\
                 ?targetAwsAccount={long_account_id}"
            ),
            None,
            "Value at 'targetAwsAccount' failed to satisfy constraint: Member must have \
             length less than or equal to 12"
                .to_string(),
        ),
        (
            "a policy version id outside its expression",
            "PATCH",
            "/policies/probe-policy/version/v2".to_string(),
            None,
            "Value at 'policyVersionId' failed to satisfy constraint: Member must satisfy \
             regular expression pattern: [0-9]+"
                .to_string(),
        ),
    ];

    for (case, method, path, body, clause) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        let expected = envelope(&[clause]);
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// The `CertificateStatus` value set as a refusal advertises it: the whole type, in the order
/// the front door walks its table of the admissible values.
///
/// SOURCE: `com.amazonaws.iot#CertificateStatus` as this crate declares it
/// (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`) — the
/// snapshot's six values and the transitional status the service also admits.
const CERTIFICATE_STATUS_SET: &str = "TRANSITION_TO_TRUST_CHAIN, ACTIVE, REGISTER_INACTIVE, \
                                      INACTIVE, PENDING_TRANSFER, PENDING_ACTIVATION, REVOKED";

/// RULE: a value outside an enumerated set is refused with the TYPE's whole value set listed,
/// quoted beside the value that was rejected — except at the status a certificate
/// REGISTRATION proposes, whose clause advertises the set alone.
#[tokio::test]
async fn the_certificate_status_set_is_the_types_own_and_the_registration_clause_states_no_value()
{
    let clause = |value: Option<&str>, member: &str| {
        let stated = match value {
            Some(value) => format!("Value '{value}' at"),
            None => "Value at".to_string(),
        };
        envelope(&[format!(
            "{stated} '{member}' failed to satisfy constraint: Member must satisfy enum value \
             set: [{CERTIFICATE_STATUS_SET}]"
        )])
    };
    // The rows differ along the member the status was carried at, the operation that carried
    // it, the binding (a body member and a query parameter) and the rejected value.
    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "a registration without a CA proposing an unmodelled status",
            "POST",
            "/certificate/register-no-ca".to_string(),
            Some(json!({ "certificatePem": UNREADABLE_PEM, "status": "SUSPENDED" })),
            clause(None, "status"),
        ),
        (
            "a registration proposing an unmodelled status",
            "POST",
            "/certificate/register".to_string(),
            Some(json!({ "certificatePem": UNREADABLE_PEM, "status": "transition_to_trust_chain" })),
            clause(None, "status"),
        ),
        (
            "an update naming an unmodelled status",
            "PUT",
            format!("/certificates/{WELL_FORMED_CERTIFICATE_ID}?newStatus=SUSPENDED"),
            None,
            clause(Some("SUSPENDED"), "newStatus"),
        ),
    ];

    for (case, method, path, body, expected) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, body.as_ref()).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// The other side of the advertised set: every value the set names is ADMITTED, so a
/// registration carrying the transitional status is not refused for its status at all — the
/// value the snapshot does not declare included.
#[tokio::test]
async fn every_status_the_set_advertises_is_admitted() {
    for status in CERTIFICATE_STATUS_SET.split(", ") {
        let emulator = Emulator::new();
        let reply = emulator
            .call(
                "POST",
                "/certificate/register-no-ca",
                Some(&json!({ "certificatePem": UNREADABLE_PEM, "status": status })),
            )
            .await;
        assert!(
            !reply.message().contains("enum value set"),
            "case {status:?}: expected the status to be admitted, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

/// RULE: a registration that names a status only the service's own machinery sets is refused
/// `CertificateStateException` (HTTP 406) after the ACTION it asked for — registering a
/// certificate — with the status the request carried as the sentence's only variable part,
/// while a status UPDATE keeps the sentence that names the direction of the move it refused.
#[tokio::test]
async fn a_registration_refuses_an_internal_status_after_the_action_it_asked_for() {
    // Both statuses only IoT sets itself, through both registration paths: the status is
    // resolved before any material is read, so the rows need no certificate of their own.
    for status in ["PENDING_TRANSFER", "PENDING_ACTIVATION"] {
        for path in ["/certificate/register-no-ca", "/certificate/register"] {
            let emulator = Emulator::new();
            let reply = emulator
                .call(
                    "POST",
                    path,
                    Some(&json!({ "certificatePem": UNREADABLE_PEM, "status": status })),
                )
                .await;
            let case = format!("{status} at {path}");
            assert_eq!(
                reply.status, 406,
                "case {case:?}: expected status 406, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_type.as_deref(),
                Some("CertificateStateException"),
                "case {case:?}: expected CertificateStateException, got {:?}",
                reply.error_type
            );
            let expected = format!("Not allowed to register certificate with {status} status");
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }
}

/// RULE: a name outside the catalog of audit checks is refused in ONE fixed sentence that
/// echoes nothing of the name, whichever operation of the audit family carried it and
/// wherever in the request it sat.
#[tokio::test]
async fn an_unknown_audit_check_name_is_refused_in_one_fixed_sentence() {
    let expected = "Request contains an invalid Audit Check Name.";
    // The rows differ along the FORM the unrecognised name takes — a name of the catalog's
    // shape that is not in it, a catalog name of the wrong case, a plainly absent one — and
    // along where the request carries it: a body member, a list element, a map key.
    let names = [
        "DEVICE_CERTIFICATE_UNKNOWN_CHECK",
        "device_certificate_shared_check",
        "NOT_AN_AUDIT_CHECK",
    ];
    for name in names {
        let rows: Vec<(&str, &str, &str, Option<Value>)> = vec![
            (
                "DescribeAuditSuppression",
                "POST",
                "/audit/suppressions/describe",
                Some(json!({
                    "checkName": name,
                    "resourceIdentifier": { "deviceCertificateId": WELL_FORMED_CERTIFICATE_ID },
                })),
            ),
            (
                "DeleteAuditSuppression",
                "POST",
                "/audit/suppressions/delete",
                Some(json!({
                    "checkName": name,
                    "resourceIdentifier": { "deviceCertificateId": WELL_FORMED_CERTIFICATE_ID },
                })),
            ),
            (
                "ListAuditSuppressions",
                "POST",
                "/audit/suppressions/list",
                Some(json!({ "checkName": name })),
            ),
            (
                "StartOnDemandAuditTask",
                "POST",
                "/audit/tasks",
                Some(json!({ "targetCheckNames": [name] })),
            ),
            (
                "UpdateAccountAuditConfiguration",
                "PATCH",
                "/audit/configuration",
                Some(json!({
                    "roleArn": "arn:aws:iam::000000000000:role/service-role/audit",
                    "auditCheckConfigurations": { name: { "enabled": true } },
                })),
            ),
        ];
        for (operation, method, path, body) in rows {
            let emulator = Emulator::new();
            if operation == "StartOnDemandAuditTask" {
                // An on-demand audit reads the account's audit configuration before it reads
                // the checks it was asked to run, so the account has to have one for this row
                // to reach the check name at all.
                let configured = emulator
                    .call(
                        "PATCH",
                        "/audit/configuration",
                        Some(&json!({
                            "roleArn": "arn:aws:iam::000000000000:role/service-role/audit",
                            "auditCheckConfigurations": { AUDIT_CHECK: { "enabled": true } },
                        })),
                    )
                    .await;
                assert_eq!(
                    configured.status, 200,
                    "setup: expected the audit configuration to be accepted, got {} {:?}",
                    configured.status, configured.body
                );
            }
            let reply = emulator.call(method, path, body.as_ref()).await;
            let case = format!("{operation} with {name:?}");
            assert_eq!(
                reply.status, 400,
                "case {case:?}: expected status 400, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
            assert!(
                !reply.message().contains(name),
                "case {case:?}: expected the sentence to echo no name, got {:?}",
                reply.message()
            );
        }
    }
}

/// RULE: a `resourceIdentifier` that identifies no resource is refused with the member, the
/// identifier the request carried as the wire carried it, and the rule it broke.
#[tokio::test]
async fn an_identifier_naming_no_resource_is_refused_with_the_identifier_stated() {
    // The rows differ along the FORM an identifier naming nothing takes: an empty object,
    // one whose only members are empty nested identifiers, and one whose members are all
    // absent — each stated in the refusal as the wire carried it.
    let rows = [
        ("an empty identifier", json!({}), "{}"),
        (
            "an identifier whose nested identifiers name nothing",
            json!({ "policyVersionIdentifier": {}, "issuerCertificateIdentifier": {} }),
            "{\"policyVersionIdentifier\":{},\"issuerCertificateIdentifier\":{}}",
        ),
        (
            "an identifier whose only nested identifier names nothing",
            json!({ "policyVersionIdentifier": {} }),
            "{\"policyVersionIdentifier\":{}}",
        ),
    ];
    for (case, identifier, stated) in rows {
        let emulator = Emulator::new();
        let reply = emulator.describe_suppression(AUDIT_CHECK, &identifier).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        let expected =
            format!("Invalid value for resourceIdentifier=[{stated}] need exactly one identifier.");
        assert_eq!(
            reply.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}

/// RULE: a job TARGET that names no thing group this account holds is refused HTTP 404 in the
/// jobs plane's own sentence — the family noun, the name the target ARN carried, and ` cannot
/// be found.` — with nothing of the serving account in it, whichever operation pointed the
/// work at that group.
#[tokio::test]
async fn a_job_target_naming_no_thing_group_is_refused_in_the_jobs_plane_sentence() {
    let emulator = Emulator::new();
    // One registered thing, so a job can be created against a target that DOES resolve and
    // the association below has a job to add targets to.
    assert_eq!(
        emulator.call("POST", "/things/gateway-0", Some(&json!({}))).await.status,
        200,
        "setup: expected CreateThing to answer 200"
    );
    let thing_target = format!("arn:aws:iot:{REGION}:000000000000:thing/gateway-0");
    assert_eq!(
        emulator
            .call(
                "PUT",
                "/jobs/rolling-job",
                Some(&json!({
                    "targets": [thing_target],
                    "document": "{\"operation\":\"reboot\"}",
                    "targetSelection": "CONTINUOUS",
                })),
            )
            .await
            .status,
        200,
        "setup: expected CreateJob to answer 200"
    );

    // The rows differ along the operation that points work at the group and along the NAME
    // the target ARN carries.
    for group_name in ["fleet-north", "no-such-group", "Group:1"] {
        let group_target = format!("arn:aws:iot:{REGION}:000000000000:thinggroup/{group_name}");
        let rows: Vec<(&str, &str, String, Value)> = vec![
            (
                "AssociateTargetsWithJob",
                "POST",
                "/jobs/rolling-job/targets".to_string(),
                json!({ "targets": [group_target.clone()] }),
            ),
            (
                "CreateJob",
                "PUT",
                format!("/jobs/job-for-{}", group_name.replace(':', "-")),
                json!({
                    "targets": [group_target.clone()],
                    "document": "{\"operation\":\"reboot\"}",
                }),
            ),
        ];
        for (operation, method, path, body) in rows {
            let case = format!("{operation} targeting {group_name:?}");
            let reply = emulator.call(method, &path, Some(&body)).await;
            assert_eq!(
                reply.status, 404,
                "case {case:?}: expected status 404, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {:?}",
                reply.error_type
            );
            let expected = format!("Thing Group {group_name} cannot be found.");
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }
}

/// RULE: the fleet-index AGGREGATION reads refuse an `indexName` outside the catalog of
/// indexes by naming the member and the catalog a caller has to choose from, while the index
/// registry's own read states the name it could not recognise.
///
/// SOURCE of the catalog: `crate::state::FLEET_INDEX_NAMES`, the indexes this service serves,
/// in the order it publishes them.
#[tokio::test]
async fn the_aggregation_reads_refuse_an_unrecognised_index_by_naming_the_catalog() {
    let expected = "Invalid indexName. Expected one of: [AWS_Things, AWS_ThingGroups]";
    // The rows differ along the aggregation that was asked for and along the FORM the
    // unrecognised name takes: a name of another index, a catalog name of the wrong case, and
    // a suffixed catalog name.
    for index_name in ["AWS_Nothing", "aws_things", "AWS_Things_v2"] {
        let rows: Vec<(&str, &str, Value)> = vec![
            (
                "GetPercentiles",
                "/indices/percentiles",
                json!({
                    "indexName": index_name,
                    "queryString": "thingName:*",
                    "aggregationField": "registry.version",
                }),
            ),
            (
                "GetCardinality",
                "/indices/cardinality",
                json!({
                    "indexName": index_name,
                    "queryString": "thingName:*",
                    "aggregationField": "registry.version",
                }),
            ),
            (
                "GetStatistics",
                "/indices/statistics",
                json!({
                    "indexName": index_name,
                    "queryString": "thingName:*",
                    "aggregationField": "registry.version",
                }),
            ),
            (
                "GetBucketsAggregation",
                "/indices/buckets",
                json!({
                    "indexName": index_name,
                    "queryString": "thingName:*",
                    "aggregationField": "registry.version",
                    "bucketsAggregationType": { "termsAggregation": { "maxBuckets": 5 } },
                }),
            ),
        ];
        for (operation, path, body) in rows {
            let emulator = Emulator::new();
            let case = format!("{operation} on {index_name:?}");
            let reply = emulator.call("POST", path, Some(&body)).await;
            assert_eq!(
                reply.status, 400,
                "case {case:?}: expected status 400, got {} {:?}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }

        // The index registry's own read keeps the sentence that names the name it could not
        // recognise, so the split above is between the two halves of this family and not a
        // service-wide rewording.
        let emulator = Emulator::new();
        let described = emulator
            .call("GET", &format!("/indices/{index_name}"), None)
            .await;
        let case = format!("DescribeIndex on {index_name:?}");
        assert_eq!(
            described.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            described.status, described.body
        );
        assert_eq!(
            described.message(),
            format!("Unrecognized indexName {index_name}"),
            "case {case:?}: expected the registry's own sentence, got {:?}",
            described.message()
        );
    }
}

/// RULE: the error SHAPE a refusal names in `x-amzn-errortype` is the service's, not the
/// operation's: the legacy bad-request shape is named qualified with the service's published
/// API doc namespace wherever a refusal of this service answers it, so one client resolves it
/// the same way whichever plane it called.
#[tokio::test]
async fn the_legacy_bad_request_shape_is_named_the_same_way_on_every_plane() {
    let over_long_task_id = "c".repeat(129);
    let unexpressible_task_id = "mitigation.task.1";
    // The rows differ along the plane that answered — the Device Defender mitigation-action
    // task plane and the classic surface's job-template catalog — along the constraint the
    // member broke and along the operation of each plane.
    let rows: Vec<(&str, &str, String)> = vec![
        (
            "a task id past its bound",
            "GET",
            format!("/audit/mitigationactions/tasks/{over_long_task_id}"),
        ),
        (
            "a task id outside its expression",
            "GET",
            format!("/audit/mitigationactions/tasks/{unexpressible_task_id}"),
        ),
        (
            "a cancellation whose task id is past its bound",
            "PUT",
            format!("/audit/mitigationactions/tasks/{over_long_task_id}/cancel"),
        ),
        (
            "a job template id past its bound",
            "DELETE",
            format!("/job-templates/{}", "a".repeat(65)),
        ),
    ];

    for (case, method, path) in rows {
        let emulator = Emulator::new();
        let reply = emulator.call(method, &path, None).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected status 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type.as_deref(),
            Some(QUALIFIED_INVALID_REQUEST),
            "case {case:?}: expected {QUALIFIED_INVALID_REQUEST:?}, got {:?}",
            reply.error_type
        );
        assert!(
            reply.message().starts_with("1 validation error detected: "),
            "case {case:?}: expected the refusal to carry its message, got {:?}",
            reply.body
        );
    }
}
