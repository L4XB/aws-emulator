// SPDX-License-Identifier: CC0-1.0

//! `UpdateHybridAD`: the configuration changes a HYBRID directory takes — the recovery of its
//! administrator account, authorised by a SECRETS MANAGER secret, and new self-managed
//! instance settings.
//!
//! RULE: the operation "must provide at least one update to
//! `HybridAdministratorAccountUpdate` or `SelfManagedInstancesSettings`", and that is a rule
//! about the REQUEST — so a call carrying neither is refused for the request itself, before
//! anything it names is resolved, while a call carrying either of them is answered by the
//! resources it names, in the order those resources belong to their owners: the `DirectoryId`
//! is Directory Service's own record and is resolved first, and the administrator account's
//! secret is Secrets Manager's, resolved after it — a reference the owner of secrets holds no
//! value under is the `SecretArn` value that is not valid
//! (`InvalidParameterException`), a secret it HOLDS whose current value it withholds is the
//! access Directory Service did not get and a value retrieved without the two documented
//! credential entries is the client fault that documented rule states (both
//! `ClientException`). A refused
//! update records nothing; a served one records an activity `DescribeHybridADUpdate` reports.
//!
//! Why this suite lives beside the router rather than in the Directory Service crate: the
//! secret is Secrets Manager's resource, so the ORDER above — a secret-only update answered by
//! the directory lookup, and a well-formed reference to a secret the account really holds
//! getting past it — is only observable with that service mounted beside Directory Service on
//! ONE engine, the way the router mounts them. Every secret a case names is one
//! `secretsmanager:CreateSecret` really minted, and every answer below is read off the wire.
//! The owning crate also still roots its integration tests at a hand-declared `tests/all.rs`,
//! which a fix may not edit, while the router's `tests/all/` picks a new suite up with nothing
//! to declare; the rules that need Directory Service alone are that crate's own unit suite in
//! `src/ops/update_hybrid_ad.rs`.
//!
//! The rows differ along what each rule generalises over: which of the two update members a
//! request carries (neither, each alone, both), the `DirectoryId` it names (three ids of the
//! modelled form the account holds no directory for), and what the named secret is (a value
//! carrying both documented entries, one keyed as a database secret keys them, and a
//! reference the account holds no secret for at all).
//!
//! The SENTENCE each secret refusal states is deliberately not asserted here: the wording of
//! that class is the subject of its own report, and these rows are about which class each
//! cause belongs to and about what the store is left holding.
//!
//! Model sources: `smithy_query(query="operation",operation="UpdateHybridAD,DescribeHybridADUpdate")`
//! for the inputs, outputs and error classes, and
//! `smithy_query(query="shape",shape="HybridAdministratorAccountUpdate,HybridCustomerInstancesSettings,HybridUpdateActivities")`
//! for the members a served update is read back through.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_directoryservice_directoryservice_20150416::state as ds_state;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix each service names an operation under: its service shape's name.
const DS_TARGET_PREFIX: &str = "DirectoryService_20150416";
const SECRETS_TARGET_PREFIX: &str = "secretsmanager";

/// The two keys the credentials secret has to carry, from
/// `HybridAdministratorAccountUpdate$SecretArn`'s own documentation.
const USER_NAME_KEY: &str = "customerAdAdminDomainUsername";
const PASSWORD_KEY: &str = "customerAdAdminDomainPassword";

/// A secret document carrying both documented entries, so an update gets past the secret.
fn good_document() -> String {
    json!({ USER_NAME_KEY: "carlos_salazar", PASSWORD_KEY: "ExamplePassword123!" }).to_string()
}

/// A `SecretArn` of the form the modelled pattern admits that no `CreateSecret` below mints,
/// so what refuses a row naming it is the owner of secrets and never the pattern.
const ABSENT_SECRET_ARN: &str =
    "arn:aws:secretsmanager:us-west-2:000000000000:secret:no-such-hybrid-secret-AbCdEf";

/// The sentence Directory Service refuses a secret the account HOLDS and whose current value
/// the owner of secrets withholds with: entirely fixed text, stating the access the service
/// did not get rather than the lifecycle state of a secret the caller may not read.
const WITHHELD_SENTENCE: &str = "Customer does not have IAM permission(s) to access required \
                                 Amazon Secrets Manager resources.";

/// Well-formed `DirectoryId` values the account holds no directory for: the form the modelled
/// `^d-[0-9a-f]{10}$` admits, so what answers a row naming one is the lookup and never the
/// pattern.
const ABSENT_DIRECTORY_IDS: [&str; 3] = ["d-0123456789", "d-ffffffffff", "d-0a1b2c3d4e"];

/// How long a polled read may take to report the condition a case waits for before it fails:
/// far longer than any span either service publishes, so a loaded or faster host decides
/// nothing.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// How often such a read asks again, which only bounds how often the store is asked.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Directory Service and Secrets Manager over ONE shared engine, as the production router
/// mounts them, with the engine handed back: a case that needs an assessment this emulator
/// cannot bring to `SUCCESS` through any operation seeds that record directly (see
/// [`successful_assessment`]).
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These rows exercise handler behaviour, not request signing.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_directoryservice_directoryservice_20150416::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// One `awsJson1_1` call of either service: its status and the parsed body.
async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
                 /aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Directory Service call that must be served.
async fn ds(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(router, "ds", DS_TARGET_PREFIX, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// One Secrets Manager call that must be served.
async fn secrets(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let (status, parsed) = call(
        router,
        "secretsmanager",
        SECRETS_TARGET_PREFIX,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
    );
    parsed
}

/// A required string member of a response body.
fn text(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// `CreateSecret` with `document` as its string value, answering the ARN Secrets Manager
/// minted — the ARN form the modelled `SecretArn` admits.
async fn create_secret(
    router: &MultiServiceRouter,
    name: &str,
    document: &str,
    case: &str,
) -> String {
    let created = secrets(
        router,
        "CreateSecret",
        json!({
            "Name": name,
            "SecretString": document,
            // Secrets Manager requires a token naming the version a write stores, of the
            // length the modelled `ClientRequestTokenType` admits (32–64 characters).
            "ClientRequestToken": format!("{:0>36}", "current"),
        }),
        case,
    )
    .await;
    text(&created, "ARN", case)
}

/// `UpdateHybridAD` with `body`: its status, the wire error code (empty for a served call) and
/// the `Message` the refusal stated with the request-id suffix every Directory Service refusal
/// carries stripped off, so a case asserts on the sentence rather than on a per-call id.
async fn update_hybrid_ad(router: &MultiServiceRouter, body: Value) -> (u16, String, String, Value) {
    let (status, parsed) = call(router, "ds", DS_TARGET_PREFIX, "UpdateHybridAD", body).await;
    let code = parsed["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string();
    let message = parsed["Message"]
        .as_str()
        .unwrap_or_default()
        .split(" : RequestId: ")
        .next()
        .unwrap_or_default()
        .to_string();
    (status, code, message, parsed)
}

/// The update body asking for the self-managed instance settings the operation documents as
/// positionally paired: each managed node with the DNS server at the same position.
fn self_managed_settings(dns_ips: [&str; 2], instance_ids: [&str; 2]) -> Value {
    json!({ "CustomerDnsIps": dns_ips, "InstanceIds": instance_ids })
}

/// Seed a SUCCESSFUL assessment of one self-managed environment in the Directory Service store
/// and answer its id.
///
/// Seeded rather than started through `StartADAssessment`, because an assessment "checks
/// compatibility and connectivity of the self-managed AD environment" and this emulator reaches
/// no such environment, so no operation of it brings a run to `SUCCESS` — the status
/// `CreateHybridAD` requires of the assessment a hybrid directory is created from. The record is
/// the one that operation persists, written through the service's own store and its own id
/// minting, and every assertion below is read back over the wire.
fn successful_assessment(engine: &engine::InMemoryEngine, dns_name: &str) -> String {
    let state = ds_state::service_state(engine).expect("the Directory Service store");
    let mut store = state.lock();
    let assessment_id = store.mint_assessment_id();
    let seq = store.next_seq();
    let now = SystemTime::now();
    store.assessments.insert(
        assessment_id.clone(),
        ds_state::AssessmentRecord {
            assessment_id: assessment_id.clone(),
            directory_id: None,
            dns_name: Some(dns_name.to_string()),
            customer_dns_ips: vec!["10.0.0.10".to_string(), "10.0.1.10".to_string()],
            vpc_id: Some("vpc-0a1b2c3d".to_string()),
            subnet_ids: vec!["subnet-0a1b2c3d".to_string(), "subnet-1a2b3c4d".to_string()],
            security_group_ids: Vec::new(),
            self_managed_instance_ids: vec!["i-0a1b2c3d".to_string(), "i-1a2b3c4d".to_string()],
            report_type: "CUSTOMER".to_string(),
            status: ds_state::ASSESSMENT_STATUS_SUCCESS.to_string(),
            status_reason: None,
            start_time: now,
            last_update: now,
            status_due_at: None,
            seq,
        },
    );
    assessment_id
}

/// A hybrid directory, created over the wire from an assessment of that environment and a
/// secret carrying both documented entries.
async fn hybrid_directory(
    router: &MultiServiceRouter,
    engine: &engine::InMemoryEngine,
    dns_name: &str,
    case: &str,
) -> String {
    let assessment_id = successful_assessment(engine, dns_name);
    let secret_arn = create_secret(router, "hybrid/create-service-account", &good_document(), case)
        .await;
    let created = ds(
        router,
        "CreateHybridAD",
        json!({ "SecretArn": secret_arn, "AssessmentId": assessment_id }),
        case,
    )
    .await;
    text(&created, "DirectoryId", case)
}

/// The update activities `DescribeHybridADUpdate` reports for `directory_id`, as the two lists
/// the modelled `HybridUpdateActivities` groups them under.
async fn reported_activities(
    router: &MultiServiceRouter,
    directory_id: &str,
    case: &str,
) -> (Vec<Value>, Vec<Value>) {
    let described = ds(
        router,
        "DescribeHybridADUpdate",
        json!({ "DirectoryId": directory_id }),
        case,
    )
    .await;
    let activities = &described["UpdateActivities"];
    (
        activities["SelfManagedInstances"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        activities["HybridAdministratorAccount"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
    )
}

/// RULE: "you must provide at least one update" is a rule about the REQUEST, so a call naming
/// neither update member is refused for that, while a call naming either of them — or both —
/// is answered by the directory it names, whose absence every one of them reports the same
/// way. The secret of the administrator-account update is a real one the account holds, so a
/// secret-only update is answered by the directory lookup rather than by anything about the
/// secret.
#[tokio::test]
async fn a_request_naming_no_update_is_refused_before_the_directory_is_resolved() {
    let case = "the order a request's updates are resolved in";
    let (router, _engine) = emulator();
    let secret_arn = create_secret(
        &router,
        "hybrid/update-service-account",
        &good_document(),
        case,
    )
    .await;

    // Every shape a request can take over the two optional update members.
    let shapes: [(&str, Value); 4] = [
        ("neither update", json!({})),
        (
            "the administrator account alone",
            json!({ "HybridAdministratorAccountUpdate": { "SecretArn": secret_arn } }),
        ),
        (
            "the self-managed instances alone",
            json!({
                "SelfManagedInstancesSettings":
                    self_managed_settings(
                        ["10.24.34.100", "10.24.34.200"],
                        ["i-10243410", "i-10243420"],
                    )
            }),
        ),
        (
            "both updates",
            json!({
                "HybridAdministratorAccountUpdate": { "SecretArn": secret_arn },
                "SelfManagedInstancesSettings":
                    self_managed_settings(
                        ["192.168.10.5", "192.168.11.5"],
                        ["mi-0123456789abcdef0", "i-0f1e2d3c4b5a69788"],
                    )
            }),
        ),
    ];
    for directory_id in ABSENT_DIRECTORY_IDS {
        // What each shape was answered with, so the row can compare them to each other too.
        let mut answered: Vec<(&str, (String, String))> = Vec::new();
        for (shape, update) in &shapes {
            let mut body = update.clone();
            body["DirectoryId"] = json!(directory_id);
            let (status, code, message, parsed) = update_hybrid_ad(&router, body).await;
            let expected = if *shape == "neither update" {
                (
                    "InvalidParameterException",
                    "You must provide at least one update to HybridAdministratorAccountUpdate \
                     or SelfManagedInstancesSettings."
                        .to_string(),
                )
            } else {
                (
                    "DirectoryDoesNotExistException",
                    format!("Directory: '{directory_id}' does not exist."),
                )
            };
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, expected.0, expected.1.as_str()),
                "case {shape:?} on {directory_id:?}: expected {expected:?}, got {status} with \
                 {parsed}"
            );
            answered.push((shape, (code, message)));
        }
        // The answer the lookup gives, which every shape that asks for a change gets and the
        // one that asks for none does not.
        let lookup = (
            "DirectoryDoesNotExistException".to_string(),
            format!("Directory: '{directory_id}' does not exist."),
        );
        for (shape, answer) in &answered {
            assert_eq!(
                *answer == lookup,
                *shape != "neither update",
                "case {shape:?} on {directory_id:?}: expected the directory lookup to answer it \
                 only when it asks for a change, got {answer:?} against {lookup:?}"
            );
        }
    }
}

/// One row of the secret table: what the named secret is — a current value of that document,
/// or no secret the account holds at all — whether its deletion is then scheduled, so the
/// owner of secrets withholds the current value, and the modelled class the update is answered
/// with, empty for a served one.
struct SecretCase {
    case: &'static str,
    document: Option<String>,
    scheduled_for_deletion: bool,
    class: &'static str,
}

/// RULE: the administrator-account recovery is authorised by the credentials the named
/// secret's current value holds, so it is resolved against the service that OWNS secrets after
/// the directory is resolved, and what that owner ESTABLISHED decides the class: a value
/// carrying both documented entries lets the update through, a value that does not is the
/// client fault the documented rule states, a reference the owner holds no value under is the
/// `SecretArn` value that is not valid, and a secret it HOLDS whose current value it withholds
/// is the access this service did not get. No refusal records an activity.
#[tokio::test]
async fn the_administrator_account_recovery_resolves_its_secret_against_the_owner_of_secrets() {
    // The rows differ in whether the account holds the secret at all, in whether its deletion
    // is scheduled, and in which of the documented entries its current value carries.
    let rows = [
        SecretCase {
            case: "both documented entries",
            document: Some(good_document()),
            scheduled_for_deletion: false,
            class: "",
        },
        SecretCase {
            case: "both entries beside unrelated ones",
            document: Some(
                json!({ "engine": "ad", USER_NAME_KEY: "u", PASSWORD_KEY: "p" }).to_string(),
            ),
            scheduled_for_deletion: false,
            class: "",
        },
        SecretCase {
            case: "the entries named as a database secret names them",
            document: Some(json!({ "username": "u", "password": "p" }).to_string()),
            scheduled_for_deletion: false,
            class: "ClientException",
        },
        SecretCase {
            case: "a secret the account does not hold",
            document: None,
            scheduled_for_deletion: false,
            class: "InvalidParameterException",
        },
        SecretCase {
            case: "a held secret whose deletion is scheduled",
            document: Some(good_document()),
            scheduled_for_deletion: true,
            class: "ClientException",
        },
    ];
    for SecretCase {
        case,
        document,
        scheduled_for_deletion,
        class,
    } in rows
    {
        let (router, engine) = emulator();
        let directory_id = hybrid_directory(&router, &engine, "corp.example.com", case).await;
        let secret_arn = match document.as_deref() {
            Some(document) => {
                create_secret(&router, "hybrid/recovered-service-account", document, case).await
            }
            None => ABSENT_SECRET_ARN.to_string(),
        };
        if scheduled_for_deletion {
            // "The maximum value is 30 days" and the minimum is 7
            // (`DeleteSecretRequest$RecoveryWindowInDays`), so the secret stays held and
            // marked for deletion for the whole run.
            secrets(
                &router,
                "DeleteSecret",
                json!({ "SecretId": secret_arn, "RecoveryWindowInDays": 30 }),
                case,
            )
            .await;
        }

        let (status, code, message, parsed) = update_hybrid_ad(
            &router,
            json!({
                "DirectoryId": directory_id,
                "HybridAdministratorAccountUpdate": { "SecretArn": secret_arn }
            }),
        )
        .await;
        if class.is_empty() {
            assert_eq!(
                (status, code.as_str()),
                (200, ""),
                "case {case:?}: expected the recovery to be served, got {parsed}"
            );
        } else {
            assert_eq!(
                (status, code.as_str()),
                (400, class),
                "case {case:?}: expected the refusal class {class}, got {status} {code} with \
                 {parsed}"
            );
        }
        if scheduled_for_deletion {
            // The withheld value is stated as the access this service did not get, in fixed
            // text: the reference the request carried is named nowhere, so the refusal
            // discloses nothing of a secret the caller may not read.
            assert_eq!(
                message, WITHHELD_SENTENCE,
                "case {case:?}: expected the withheld-secret sentence, got {message:?}"
            );
        }

        // What the store was left holding, read back through the operation that reports the
        // directory's update activities: the served recovery is recorded as one activity of the
        // administrator account, and a refused one leaves none.
        let (instance_activities, account_activities) =
            reported_activities(&router, &directory_id, case).await;
        assert_eq!(
            (instance_activities.len(), account_activities.len()),
            (0, usize::from(class.is_empty())),
            "case {case:?}: expected a recorded activity only for a served recovery, got \
             {account_activities:?} and {instance_activities:?}"
        );
        if class.is_empty() {
            let assessment_id = text(&parsed, "AssessmentId", case);
            assert_eq!(
                account_activities[0]["AssessmentId"],
                json!(assessment_id),
                "case {case:?}: expected the activity to name the assessment the update \
                 performed, got {account_activities:?}"
            );
            // The clock settles what the update started, the condition a client monitoring it
            // polls for.
            let settled = poll_until(
                case,
                "the recorded recovery to settle",
                || async {
                    let (_, account) = reported_activities(&router, &directory_id, case).await;
                    account
                        .first()
                        .map(|entry| entry["Status"].as_str().unwrap_or_default().to_string())
                        .unwrap_or_default()
                },
                |status: &String| status == "Updated",
            )
            .await;
            assert_eq!(
                settled, "Updated",
                "case {case:?}: expected the settled update status, got {settled:?}"
            );
        }
    }
}

/// Poll `probe` until the value it answers satisfies `settled`, and answer that value — or fail
/// naming the case, what was waited for and the last value observed.
///
/// The CONDITION is what every wait here is bounded by rather than a span of time, so no row
/// depends on how fast the host runs.
async fn poll_until<T, P, F>(case: &str, awaited: &str, probe: P, settled: impl Fn(&T) -> bool) -> T
where
    T: std::fmt::Debug,
    P: Fn() -> F,
    F: std::future::Future<Output = T>,
{
    let started = Instant::now();
    loop {
        let observed = probe().await;
        if settled(&observed) {
            return observed;
        }
        assert!(
            started.elapsed() < POLL_DEADLINE,
            "case {case:?}: expected {awaited} within {POLL_DEADLINE:?}, last observed \
             {observed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
