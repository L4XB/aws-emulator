// SPDX-License-Identifier: CC0-1.0

//! The IAM AUTHORIZATION of every Payments operation, and the ORDER the three refusals of a
//! call come in, end to end.
//!
//! RULE: every request to this service is signed with IAM credentials, and AWS decides such a
//! call at the IAM layer BEFORE the service reads the request — so the caller's own
//! identity-based policies decide it ahead of the input's constraints and ahead of the
//! pagination token. The actions are the ones each operation's documentation names:
//! `payments:<OperationName>`, plus `payments:GetPaymentStatus` for the four operations that
//! document "permission for both", judged against the account's payments resources (or, for
//! the one operation whose permission "can be scoped to the instrument's ARN", against the
//! instrument the request names). The decision is IAM's own: an explicit `Deny` about the
//! request wins over every `Allow`, an `Allow` about it permits, and a principal with neither
//! falls to the default deny. A refusal is the modelled `AccessDeniedException` at HTTP 403
//! with `reason` `NOT_AUTHORIZED`, carrying IAM's own sentence.
//!
//! Behind that gate come the other two refusals, in order: the request's own members, as the
//! modelled `ValidationException` whose message counts the failed members and whose `fieldList`
//! names each one, and then the operation itself, where a pagination token this service never
//! issued is refused with `INVALID_PAGINATION_TOKEN`.
//!
//! The principals are made with IAM's and STS's OWN operations over the same engine, so the
//! documents this service reads are the ones those services wrote.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_payments_awspayments as payments;

use crate::payments_harness::{error_code, list, text};

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The access-key id standing for the account's own published credential: neither STS nor IAM
/// holds a record for it, so it resolves to the account's ambient identity, which holds no IAM
/// policies — the position AWS account root credentials are in. Every fixture is made with it.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The `RoleSessionName` every `AssumeRole` here asks for — the last segment of the
/// assumed-role ARN a refusal names as the principal.
const SESSION: &str = "probe";

/// The modelled refusals this suite tells apart.
const ACCESS_DENIED: &str = "AccessDeniedException";
const VALIDATION: &str = "ValidationException";

/// A balance type outside `BalanceType`'s declared set, and a pagination token this service
/// never issued: a request the service refuses the moment it is allowed to read it.
const UNDECLARED_BALANCE_TYPE: &str = "INVOICES_OVERDUE";
const FOREIGN_TOKEN: &str = "Zm9yZWlnbi10b2tlbg";

/// A principal a call is signed as: the access key id it presents, and the ARN a refusal must
/// blame it by — what `sts:GetCallerIdentity` reports for that key.
struct Principal {
    access_key_id: String,
    arn: String,
}

/// What one call answered: the status, the modelled shape, and the members a client branches
/// on.
#[derive(Debug)]
struct Reply {
    status: u16,
    code: String,
    message: String,
    reason: String,
    payload: Value,
}

/// Payments beside the IAM and STS services its callers are made with, all on ONE shared
/// engine — the same dispatch path the assembled router uses.
struct Aws {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Aws {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Nothing here signs: the `Authorization` header carries only the credential scope,
        // which is where a service reads the caller's access key id from.
        router.set_request_authentication(false);
        router.register_service(payments::EmulatedService::new(Arc::clone(&engine)));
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
        Self { engine, router }
    }

    /// The ids of the payment instruments this account holds, read off the store.
    fn instrument_ids(&self) -> Vec<String> {
        let state = self
            .engine
            .state::<payments::ComAmazonawsPaymentsAwspaymentsState>();
        let held = state.lock();
        held.payment_instruments
            .instruments()
            .iter()
            .map(|instrument| instrument.id.clone())
            .collect()
    }

    /// `operation` with `body`, signed with `access_key_id` in the credential scope.
    async fn call_as(&self, access_key_id: &str, operation: &str, body: &Value) -> Reply {
        let host = format!("payments.{REGION}.amazonaws.com");
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("AWSPayments.{operation}"))
            .header("authorization", credential_scope(access_key_id, "payments"))
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or_else(|error| {
                panic!(
                    "response body is not JSON ({error}): {}",
                    String::from_utf8_lossy(response.body())
                )
            })
        };
        Reply {
            status,
            code: error_code(&payload),
            message: text(&payload, "message"),
            reason: text(&payload, "reason"),
            payload,
        }
    }

    /// One awsQuery call to IAM or STS, made with the account's own credential, that must be
    /// served.
    async fn query(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        params: &[(&str, String)],
    ) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing_name}.amazonaws.com/"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", credential_scope(ACCOUNT_KEY, signing_name))
            .body(bytes::Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "setup {action}: the call must succeed, got {status} with {text}"
        );
        text
    }
}

/// A SigV4 `Authorization` header carrying nothing but the credential scope: the access key id
/// a service reads the caller from.
fn credential_scope(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// Percent-encode one `application/x-www-form-urlencoded` component, leaving only RFC 3986's
/// unreserved characters literal — so a policy document's braces and quotes survive the round
/// trip.
fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The text of the first `<name>…</name>` element of an awsQuery response.
fn xml_element(body: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body.find(&open)? + open.len();
    let end = body[start..].find(&close)? + start;
    Some(body[start..end].to_string())
}

/// Create an IAM role carrying `policies` as its inline policies, assume it through STS, and
/// answer the session's access key id with the session ARN.
async fn assumed_role(aws: &Aws, role_name: &str, policies: &[String]) -> Principal {
    let account = engine::emulator_account_id();
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": format!("arn:aws:iam::{account}:root")},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    aws.query(
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    for (index, policy) in policies.iter().enumerate() {
        aws.query(
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", role_name.to_string()),
                ("PolicyName", format!("inline-{index}")),
                ("PolicyDocument", policy.clone()),
            ],
        )
        .await;
    }
    let assumed = aws
        .query(
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", format!("arn:aws:iam::{account}:role/{role_name}")),
                ("RoleSessionName", SESSION.to_string()),
            ],
        )
        .await;
    Principal {
        access_key_id: xml_element(&assumed, "AccessKeyId")
            .unwrap_or_else(|| panic!("AssumeRole answers an AccessKeyId, got {assumed}")),
        arn: xml_element(&assumed, "Arn")
            .unwrap_or_else(|| panic!("AssumeRole answers the session's Arn, got {assumed}")),
    }
}

/// One identity-based policy document carrying one statement.
fn statement(effect: &str, actions: &[&str], resource: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": effect, "Action": actions, "Resource": resource}],
    })
    .to_string()
}

/// The resource IAM judges an action of this service against when the request addresses no
/// resource of its own — spelled here independently of the crate under test.
fn account_resources() -> String {
    format!(
        "arn:aws:payments:*:{}:*:*",
        engine::emulator_account_id()
    )
}

/// The ARN of one payment instrument, as this service's own ARNs spell it.
fn instrument_arn(id: &str) -> String {
    format!(
        "arn:aws:payments::{}:payment-instrument:{id}",
        engine::emulator_account_id()
    )
}

/// IAM's refusal sentence: who was refused, which action, on which resource, and which of
/// IAM's rules refused it.
fn not_authorized(principal: &str, action: &str, resource: &str, reason: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} {reason}"
    )
}

/// The reason clause for a request no readable document allows — IAM's default deny.
fn no_policy_allows(action: &str) -> String {
    format!("because no identity-based policy allows the {action} action")
}

/// The reason clause for a request an explicit `Deny` refuses.
const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

/// A well-formed `GetAccountBalance` request.
fn balance_request() -> Value {
    json!({ "balanceType": "INVOICES_DUE" })
}

/// What a call must be answered with.
#[derive(Debug)]
enum Verdict {
    /// Served: whatever the operation answers, it is not an authorization refusal.
    Served,
    /// Refused, naming this action and closing with this reason clause.
    Denied { action: String, reason: String },
}

/// Assert `reply` is the verdict `expected` for `case`, made against `principal`.
fn assert_verdict(case: &str, principal: &str, resource: &str, reply: &Reply, expected: &Verdict) {
    match expected {
        Verdict::Served => {
            assert_ne!(
                reply.code, ACCESS_DENIED,
                "case {case:?}: expected the call to be served, got {} {} with {}",
                reply.status, reply.code, reply.payload
            );
        }
        Verdict::Denied { action, reason } => {
            assert_eq!(
                (reply.status, reply.code.as_str()),
                (403, ACCESS_DENIED),
                "case {case:?}: expected the modelled 403 refusal, got {} {} with {}",
                reply.status,
                reply.code,
                reply.payload
            );
            assert_eq!(
                reply.message,
                not_authorized(principal, action, resource, reason),
                "case {case:?}: expected IAM's wording, got {:?}",
                reply.message
            );
            assert_eq!(
                reply.reason, "NOT_AUTHORIZED",
                "case {case:?}: expected the modelled reason, got {}",
                reply.payload
            );
        }
    }
}

/// RULE: a call is decided by the calling principal's identity-based documents, by IAM's own
/// rules, against every action the operation's documentation requires.
#[tokio::test]
async fn the_callers_policies_decide_every_required_action() {
    let aws = Aws::new();
    let resource = account_resources();
    let balance = "payments:GetAccountBalance";
    let status = "payments:GetPaymentStatus";
    // (case, the role's inline policies, the verdict the call must get)
    let rows: Vec<(&str, Vec<String>, Verdict)> = vec![
        (
            "no policy at all",
            vec![],
            Verdict::Denied {
                action: balance.to_string(),
                reason: no_policy_allows(balance),
            },
        ),
        (
            "only the operation's own action",
            vec![statement("Allow", &[balance], "*")],
            Verdict::Denied {
                action: status.to_string(),
                reason: no_policy_allows(status),
            },
        ),
        (
            "both documented actions",
            vec![statement("Allow", &[balance, status], "*")],
            Verdict::Served,
        ),
        (
            "every action of this service",
            vec![statement("Allow", &["payments:*"], "*")],
            Verdict::Served,
        ),
        (
            "a grant scoped to this account's payments resources",
            vec![statement("Allow", &["payments:*"], &resource)],
            Verdict::Served,
        ),
        (
            "a grant scoped to one instrument",
            vec![statement(
                "Allow",
                &["payments:*"],
                &instrument_arn("cc-0001"),
            )],
            Verdict::Denied {
                action: balance.to_string(),
                reason: no_policy_allows(balance),
            },
        ),
        (
            "another service's actions",
            vec![statement("Allow", &["s3:*"], "*")],
            Verdict::Denied {
                action: balance.to_string(),
                reason: no_policy_allows(balance),
            },
        ),
        (
            "an explicit deny of the second action beside a broad allow",
            vec![
                statement("Allow", &["payments:*"], "*"),
                statement("Deny", &[status], "*"),
            ],
            Verdict::Denied {
                action: status.to_string(),
                reason: EXPLICIT_DENY.to_string(),
            },
        ),
        (
            "an explicit deny of every action of this service",
            vec![
                statement("Allow", &["payments:*"], "*"),
                statement("Deny", &["payments:*"], "*"),
            ],
            Verdict::Denied {
                action: balance.to_string(),
                reason: EXPLICIT_DENY.to_string(),
            },
        ),
    ];
    for (index, (case, policies, expected)) in rows.iter().enumerate() {
        let principal = assumed_role(&aws, &format!("balance-reader-{index}"), policies).await;
        let reply = aws
            .call_as(
                &principal.access_key_id,
                "GetAccountBalance",
                &balance_request(),
            )
            .await;
        assert_verdict(case, &principal.arn, &resource, &reply, expected);
    }

    // The account's own published credential holds no IAM policies — the position AWS account
    // root credentials are in — and keeps being served.
    let served = aws
        .call_as(ACCOUNT_KEY, "GetAccountBalance", &balance_request())
        .await;
    assert_eq!(
        served.status, 200,
        "case \"the account's own credential\": expected the call to be served, got {} with {}",
        served.status, served.payload
    );
}

/// RULE: every operation of this service is authorized, against the actions its own
/// documentation names — not only the two the recordings exercised.
#[tokio::test]
async fn every_operation_requires_the_actions_its_documentation_names() {
    let aws = Aws::new();
    let resource = account_resources();
    let held = aws.instrument_ids();
    let instrument = held
        .first()
        .expect("the account this emulator starts with holds payment instruments");
    // (the operation, a request of it, the action a caller with no policy is refused by)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "GetAccountBalance",
            balance_request(),
            "payments:GetAccountBalance",
        ),
        (
            "ListFinancialRecords",
            json!({ "types": ["INVOICE"] }),
            "payments:ListFinancialRecords",
        ),
        (
            "GetFinancialRecord",
            json!({ "identifier": "IN-0000-0000-0000" }),
            "payments:GetFinancialRecord",
        ),
        (
            "BatchGetFinancialRecord",
            json!({ "keys": [{ "identifier": "IN-0000-0000-0000" }] }),
            "payments:BatchGetFinancialRecord",
        ),
        (
            "GetPaymentInstrument",
            json!({ "identifier": instrument }),
            "payments:GetPaymentInstrument",
        ),
        (
            "ListPaymentInstruments",
            json!({}),
            "payments:ListPaymentInstruments",
        ),
    ];
    let without = assumed_role(&aws, "no-payments-policy", &[]).await;
    let with = assumed_role(
        &aws,
        "every-payments-action",
        &[statement("Allow", &["payments:*"], "*")],
    )
    .await;
    for (operation, body, action) in &rows {
        // An operation whose permission is scoped to a resource is judged against the ARN the
        // request names, which is what its documentation says can be scoped.
        let judged = if *operation == "GetPaymentInstrument" {
            instrument_arn(instrument)
        } else {
            resource.clone()
        };
        let denied = aws.call_as(&without.access_key_id, operation, body).await;
        assert_verdict(
            operation,
            &without.arn,
            &judged,
            &denied,
            &Verdict::Denied {
                action: (*action).to_string(),
                reason: no_policy_allows(action),
            },
        );
        let served = aws.call_as(&with.access_key_id, operation, body).await;
        assert_verdict(operation, &with.arn, &judged, &served, &Verdict::Served);
    }
}

/// RULE: the permission for the one operation whose documentation scopes it to a resource is
/// judged against the instrument the REQUEST names, so a grant on one instrument does not
/// reach another.
#[tokio::test]
async fn an_instrument_permission_is_judged_against_the_instrument_the_request_names() {
    let aws = Aws::new();
    let held = aws.instrument_ids();
    let (granted, other) = (
        held.first().expect("the account holds an instrument"),
        held.get(1)
            .expect("the account holds more than one instrument"),
    );
    let principal = assumed_role(
        &aws,
        "one-instrument-reader",
        &[statement(
            "Allow",
            &["payments:GetPaymentInstrument"],
            &instrument_arn(granted),
        )],
    )
    .await;
    let served = aws
        .call_as(
            &principal.access_key_id,
            "GetPaymentInstrument",
            &json!({ "identifier": granted }),
        )
        .await;
    assert_eq!(
        served.status, 200,
        "case \"the granted instrument\": expected the call to be served, got {} with {}",
        served.status, served.payload
    );
    let refused = aws
        .call_as(
            &principal.access_key_id,
            "GetPaymentInstrument",
            &json!({ "identifier": other }),
        )
        .await;
    assert_verdict(
        "another instrument",
        &principal.arn,
        &instrument_arn(other),
        &refused,
        &Verdict::Denied {
            action: "payments:GetPaymentInstrument".to_string(),
            reason: no_policy_allows("payments:GetPaymentInstrument"),
        },
    );
}

/// RULE: the authorization decision comes BEFORE the request's own members are validated and
/// before a pagination token is read — so an unauthorized caller sending a request the service
/// would refuse on its input is answered on its permissions, and only an authorized one meets
/// those later refusals, in their own order.
#[tokio::test]
async fn the_decision_comes_before_validation_and_before_the_pagination_token() {
    let aws = Aws::new();
    let resource = account_resources();
    let balance = "payments:GetAccountBalance";
    let unauthorized = assumed_role(&aws, "unauthorized-reader", &[]).await;
    let authorized = assumed_role(
        &aws,
        "authorized-reader",
        &[statement(
            "Allow",
            &[balance, "payments:GetPaymentStatus"],
            "*",
        )],
    )
    .await;
    // (case, the request — each one the service itself would refuse once it may read it)
    let refusable: Vec<(&str, Value)> = vec![
        (
            "a balance type outside the declared set",
            json!({ "balanceType": UNDECLARED_BALANCE_TYPE }),
        ),
        (
            "a pagination token this service never issued",
            json!({ "balanceType": "INVOICES_DUE", "nextToken": FOREIGN_TOKEN }),
        ),
        (
            "an absent required member",
            json!({}),
        ),
    ];
    for (case, body) in &refusable {
        let reply = aws
            .call_as(&unauthorized.access_key_id, "GetAccountBalance", body)
            .await;
        assert_verdict(
            case,
            &unauthorized.arn,
            &resource,
            &reply,
            &Verdict::Denied {
                action: balance.to_string(),
                reason: no_policy_allows(balance),
            },
        );
    }

    // The same requests, from a caller IAM allows: each is now answered on itself.
    let undeclared = aws
        .call_as(
            &authorized.access_key_id,
            "GetAccountBalance",
            &json!({ "balanceType": UNDECLARED_BALANCE_TYPE }),
        )
        .await;
    assert_failed_members(
        "a balance type outside the declared set",
        &undeclared,
        &["balanceType"],
    );
    let stated = field_message(&undeclared, "balanceType");
    assert_eq!(
        stated,
        "Member must satisfy enum value set: [INVOICES_PAST_DUE, OUTSTANDING_CREDIT_MEMOS, \
         INVOICES_DUE]",
        "case \"a balance type outside the declared set\": expected the enum requirement over \
         the declared set, got {stated:?}"
    );
    assert!(
        !undeclared.message.contains(UNDECLARED_BALANCE_TYPE)
            && !stated.contains(UNDECLARED_BALANCE_TYPE),
        "case \"a balance type outside the declared set\": the refusal must quote no submitted \
         value, got {}",
        undeclared.payload
    );

    // The same rule over another operation's enum member, whose own declared set the
    // requirement lists.
    let undeclared_type = aws
        .call_as(
            &authorized_records(&aws).await,
            "ListFinancialRecords",
            &json!({ "types": ["RECEIPT"] }),
        )
        .await;
    assert_failed_members(
        "a record type outside the declared set",
        &undeclared_type,
        // The path a nested member is named by, as the model states it: "for a member nested
        // inside another member, the name is a path from the request root, with the segments
        // separated by periods".
        &["types.1.member"],
    );
    let listed = field_message(&undeclared_type, "types.1.member");
    assert!(
        listed.starts_with("Member must satisfy enum value set: [")
            && ["INVOICE", "CREDIT_MEMO"]
                .iter()
                .all(|declared| listed.contains(declared))
            && !listed.contains("RECEIPT"),
        "case \"a record type outside the declared set\": expected the declared set and no \
         submitted value, got {listed:?}"
    );

    let absent = aws
        .call_as(&authorized.access_key_id, "GetAccountBalance", &json!({}))
        .await;
    assert_failed_members("an absent required member", &absent, &["balanceType"]);
    assert_eq!(
        field_message(&absent, "balanceType"),
        "Member must not be null",
        "case \"an absent required member\": expected the requirement the model states, got {}",
        absent.payload
    );

    let foreign = aws
        .call_as(
            &authorized.access_key_id,
            "GetAccountBalance",
            &json!({ "balanceType": "INVOICES_DUE", "nextToken": FOREIGN_TOKEN }),
        )
        .await;
    assert_eq!(
        (foreign.status, foreign.code.as_str()),
        (400, VALIDATION),
        "case \"a pagination token this service never issued\": expected the modelled 400 \
         refusal, got {} {} with {}",
        foreign.status,
        foreign.code,
        foreign.payload
    );
    assert_eq!(
        foreign.message, "Invalid or expired pagination token",
        "case \"a pagination token this service never issued\": expected the service's own \
         sentence, got {:?}",
        foreign.message
    );
    assert_eq!(
        foreign.reason, "INVALID_PAGINATION_TOKEN",
        "case \"a pagination token this service never issued\": expected the modelled reason, \
         got {}",
        foreign.payload
    );
    assert!(
        !foreign.message.contains(FOREIGN_TOKEN),
        "case \"a pagination token this service never issued\": the token must not be quoted \
         back, got {:?}",
        foreign.message
    );
}

/// RULE: a request whose members failed validation is the modelled `ValidationException` —
/// `FIELD_VALIDATION_FAILED`, the count of failed members as the message, and one `fieldList`
/// entry per member.
fn assert_failed_members(case: &str, reply: &Reply, members: &[&str]) {
    assert_eq!(
        (reply.status, reply.code.as_str()),
        (400, VALIDATION),
        "case {case:?}: expected the modelled 400 refusal, got {} {} with {}",
        reply.status,
        reply.code,
        reply.payload
    );
    assert_eq!(
        reply.message,
        format!("{} validation error(s) detected", members.len()),
        "case {case:?}: expected the count of failed members alone, got {:?}",
        reply.message
    );
    assert_eq!(
        reply.reason, "FIELD_VALIDATION_FAILED",
        "case {case:?}: expected the modelled reason, got {}",
        reply.payload
    );
    let named: Vec<String> = list(&reply.payload, "fieldList")
        .iter()
        .map(|field| text(field, "name"))
        .collect();
    assert_eq!(
        named,
        members.iter().map(|m| (*m).to_string()).collect::<Vec<_>>(),
        "case {case:?}: expected fieldList to name every failed member, got {}",
        reply.payload
    );
}

/// The `fieldList` message stated for one member.
fn field_message(reply: &Reply, member: &str) -> String {
    list(&reply.payload, "fieldList")
        .iter()
        .find(|field| text(field, "name") == member)
        .map(|field| text(field, "message"))
        .unwrap_or_else(|| panic!("fieldList names {member}, got {}", reply.payload))
}

/// A principal allowed to list this account's financial records, for a case about what a
/// request of that listing is refused on once IAM has allowed it.
async fn authorized_records(aws: &Aws) -> String {
    assumed_role(
        aws,
        "authorized-records-reader",
        &[statement(
            "Allow",
            &[
                "payments:ListFinancialRecords",
                "payments:GetPaymentStatus",
            ],
            "*",
        )],
    )
    .await
    .access_key_id
}
