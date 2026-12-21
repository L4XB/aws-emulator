// SPDX-License-Identifier: CC0-1.0

//! What this service RECORDS of the calls it serves: the management events CloudTrail's
//! `LookupEvents` reports for ACM.
//!
//! RULE under test: every control-plane call of this service — served and REFUSED alike — is
//! recorded as one management event of `acm.amazonaws.com` in the account's event history,
//! carrying the operation's own name, the Region the call was signed for and the account it
//! was served for, `readOnly` from the operation's own semantics, the certificate the call
//! acted on among its resources, the members the request carried as `requestParameters` and —
//! for a mutating call that succeeded — what it answered as `responseElements`, with the
//! fault's code and the caller's own sentence on a refusal. The values the serving API
//! withholds (the private key an import carries, the passphrase an export encrypts with)
//! reach no record at all, and neither does the material a reporting call answers: CloudTrail
//! records a read with no `responseElements`, so the certificate body `GetCertificate` hands
//! back appears nowhere in event history.
//!
//! The rows span the classes the rule generalises over rather than one call: a write that
//! MINTS the certificate (whose ARN only the answer carries), a read of it, a write that
//! tags it, two refusals decided inside the handler for different reasons, and a listing that
//! addresses no single certificate as the control.
//!
//! The store read here is the SHARED log in the engine
//! (`service_common::management_events::ManagementEventLog`), which is the one store
//! CloudTrail's `LookupEvents` reports from — so a record found here is a record a lookup
//! serves; that the lookup itself answers them is
//! `core/router/tests/all/cloudtrail_acm_certificate_lookup.rs`, which needs both services.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{
    ManagementEvent, ManagementEventLog, HIDDEN_SENSITIVE_VALUE,
};

use crate::certificate_import::{generate, import, import_body, Blueprint};
use crate::certificate_lifecycle::{call, router_with_engine, ACCOUNT, REGION};

/// The `eventSource` every record of this service carries: the model's own
/// `awsService.cloudTrailEventSource` (`smithy_query(query="service_info")`).
const EVENT_SOURCE: &str = "acm.amazonaws.com";

/// The `eventCategory` a lookup over event history serves, and the type name an event's
/// `Resources` names an ACM certificate by.
const MANAGEMENT_CATEGORY: &str = "Management";
const CERTIFICATE_RESOURCE_TYPE: &str = "AWS::CertificateManager::Certificate";

/// Every record the account's log holds, as the documents a lookup reports them in.
fn records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let state = engine.state::<ManagementEventLog>();
    let log = state.lock();
    log.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// How many records the account's log holds, so a case can take the one its own call made.
fn recorded_count(engine: &Arc<engine::InMemoryEngine>) -> usize {
    records(engine).len()
}

/// The one record appended after `from`, which is the record of the call just made.
fn record_made_after(case: &str, engine: &Arc<engine::InMemoryEngine>, from: usize) -> Value {
    let held = records(engine);
    let made: Vec<&Value> = held.iter().skip(from).collect();
    assert_eq!(
        made.len(),
        1,
        "case {case:?}: one served call must leave exactly one record, got {made:?}"
    );
    made.into_iter().next().cloned().unwrap_or(Value::Null)
}

/// What one case asserts about the record of the call it makes.
struct AuditCase {
    /// What the case is, named in every assertion.
    case: &'static str,
    /// The operation called and the body it is called with.
    operation: &'static str,
    body: Value,
    /// The status the CALLER is answered with.
    status: u16,
    /// The fault shape the record must carry as `errorCode`, and the sentence the caller was
    /// answered with as `errorMessage`; `None` for a call that was served.
    error: Option<(&'static str, String)>,
    /// The event's `readOnly`: what the operation's own semantics make of the call.
    read_only: bool,
    /// The certificate ARN the record must name among its resources, if any.
    resource: Option<String>,
    /// The members the record must carry as `requestParameters`, each checked by itself so a
    /// case states only what it is about.
    parameters: Vec<(&'static str, Value)>,
    /// Whether the record carries what the call answered, and the members it must carry
    /// there. A read records none at all, which is what `false` asserts.
    answered: Vec<(&'static str, Value)>,
}

/// RULE: every call this service serves is one record of `acm.amazonaws.com` in event
/// history, reporting the call, its parameters, the certificate it acted on and its outcome,
/// with the values the serving API withholds in none of them.
#[tokio::test]
async fn every_served_call_is_recorded_as_an_acm_management_event() {
    let (router, engine) = router_with_engine();

    // The material the import carries: a real certificate and its real private key. The key's
    // PEM is what no record may hold, and the passphrase below is the other.
    let generated = generate(&Blueprint {
        common_name: Some("audited.import.example.com"),
        ..Blueprint::default()
    });
    let certificate_bytes = generated.certificate.len();
    let passphrase = b"Sim2RealPass123".to_vec();

    // A certificate the account holds, imported through the very call the first row below
    // asserts the record of — so the rows that read and tag it address a real resource, and
    // the one that reads a deleted certificate addresses one the account held and gave up.
    let before_import = recorded_count(&engine);
    let arn = import(&router, "the audited import", &import_body(&generated)).await;
    let import_record = record_made_after("an import that mints a certificate", &engine, before_import);

    let deleted = import(
        &router,
        "a certificate to delete",
        &import_body(&generate(&Blueprint {
            common_name: Some("audited.deleted.example.com"),
            ..Blueprint::default()
        })),
    )
    .await;
    let (status, response) = call(&router, "DeleteCertificate", &json!({ "CertificateArn": &deleted })).await;
    assert_eq!(
        status, 200,
        "case fixture: DeleteCertificate must answer 200, got {status} {response}"
    );

    let rows = vec![
        AuditCase {
            case: "a read of the certificate just imported",
            operation: "GetCertificate",
            body: json!({ "CertificateArn": &arn }),
            status: 200,
            error: None,
            read_only: true,
            resource: Some(arn.clone()),
            parameters: vec![("certificateArn", json!(&arn))],
            // A read records no answer at all, so the certificate body this call hands its
            // caller is in no record.
            answered: Vec::new(),
        },
        AuditCase {
            case: "a tagging write on that certificate",
            operation: "AddTagsToCertificate",
            body: json!({
                "CertificateArn": &arn,
                "Tags": [{ "Key": "audited", "Value": "yes" }],
            }),
            status: 200,
            error: None,
            read_only: false,
            resource: Some(arn.clone()),
            parameters: vec![
                ("certificateArn", json!(&arn)),
                ("tags", json!([{ "key": "audited", "value": "yes" }])),
            ],
            answered: Vec::new(),
        },
        AuditCase {
            case: "an export refused for an imported certificate",
            operation: "ExportCertificate",
            body: json!({
                "CertificateArn": &arn,
                "Passphrase": aws_smithy_types::base64::encode(&passphrase),
            }),
            status: 400,
            error: Some((
                "ValidationException",
                format!("Certificate ARN: {arn} is not an export enabled certificate"),
            )),
            read_only: false,
            resource: Some(arn.clone()),
            parameters: vec![
                ("certificateArn", json!(&arn)),
                // The passphrase the caller sent is withheld, not stored.
                ("passphrase", json!(HIDDEN_SENSITIVE_VALUE)),
            ],
            answered: Vec::new(),
        },
        AuditCase {
            case: "a read of a certificate the account no longer holds",
            operation: "GetCertificate",
            body: json!({ "CertificateArn": &deleted }),
            status: 400,
            error: Some((
                "ResourceNotFoundException",
                format!("Could not find certificate {deleted}."),
            )),
            read_only: true,
            resource: Some(deleted.clone()),
            parameters: vec![("certificateArn", json!(&deleted))],
            answered: Vec::new(),
        },
        AuditCase {
            case: "a listing that addresses no single certificate",
            operation: "ListCertificates",
            body: json!({ "MaxItems": 10 }),
            status: 200,
            error: None,
            read_only: true,
            resource: None,
            parameters: vec![("maxItems", json!(10))],
            answered: Vec::new(),
        },
    ];

    // The import's own record, asserted through the same reading as every row: it is the one
    // call whose certificate only the ANSWER names, so it is the row that cannot be made by
    // the loop below.
    assert_record(
        &AuditCase {
            case: "an import that mints a certificate",
            operation: "ImportCertificate",
            body: Value::Null,
            status: 200,
            error: None,
            read_only: false,
            resource: Some(arn.clone()),
            parameters: vec![
                // A record reports a blob's SIZE and never its bytes, and the private key is
                // withheld on top of that.
                ("certificate", json!(certificate_bytes)),
                ("privateKey", json!(HIDDEN_SENSITIVE_VALUE)),
            ],
            answered: vec![("certificateArn", json!(&arn))],
        },
        &import_record,
    );

    for row in &rows {
        let before = recorded_count(&engine);
        let (status, response) = call(&router, row.operation, &row.body).await;
        assert_eq!(
            status, row.status,
            "case {:?}: expected HTTP {}, got {status} {response}",
            row.case, row.status
        );
        let record = record_made_after(row.case, &engine, before);
        assert_record(row, &record);
    }

    // Nothing a record holds is the key or the passphrase the calls above carried — asserted
    // over the whole log as text, so a value reaching a member no row names fails here too.
    let held = serde_json::to_string(&records(&engine)).expect("the records serialize");
    for (what, secret) in [
        ("the imported private key", generated.private_key.as_str()),
        (
            "the export passphrase",
            std::str::from_utf8(&passphrase).expect("the passphrase is text"),
        ),
    ] {
        assert!(
            !held.contains(secret),
            "case {what:?}: no record may carry it, and event history holds {held}"
        );
    }
}

/// Assert everything one case states about the record its call made.
fn assert_record(row: &AuditCase, record: &Value) {
    let case = row.case;
    for (member, expected) in [
        ("eventSource", json!(EVENT_SOURCE)),
        ("eventName", json!(row.operation)),
        ("eventCategory", json!(MANAGEMENT_CATEGORY)),
        ("awsRegion", json!(REGION)),
        ("recipientAccountId", json!(ACCOUNT)),
        ("readOnly", json!(row.read_only)),
        ("managementEvent", json!(true)),
        ("eventType", json!("AwsApiCall")),
    ] {
        assert_eq!(
            record.get(member),
            Some(&expected),
            "case {case:?}: expected {member} {expected}, got {:?} in {record}",
            record.get(member)
        );
    }
    for (member, expected) in &row.parameters {
        assert_eq!(
            record["requestParameters"].get(*member),
            Some(expected),
            "case {case:?}: expected requestParameters.{member} {expected}, got {:?}",
            record["requestParameters"]
        );
    }
    match &row.error {
        None => {
            assert_eq!(
                record.get("errorCode"),
                None,
                "case {case:?}: a served call records no errorCode, got {record}"
            );
        }
        Some((code, message)) => {
            assert_eq!(
                record.get("errorCode"),
                Some(&json!(code)),
                "case {case:?}: expected errorCode {code}, got {record}"
            );
            assert_eq!(
                record.get("errorMessage"),
                Some(&json!(message)),
                "case {case:?}: expected errorMessage {message:?}, got {:?}",
                record.get("errorMessage")
            );
        }
    }
    if row.answered.is_empty() {
        assert_eq!(
            record.get("responseElements"),
            Some(&Value::Null),
            "case {case:?}: this call's record carries no responseElements, got {:?}",
            record.get("responseElements")
        );
    }
    for (member, expected) in &row.answered {
        assert_eq!(
            record["responseElements"].get(*member),
            Some(expected),
            "case {case:?}: expected responseElements.{member} {expected}, got {:?}",
            record["responseElements"]
        );
    }
    let expected_resources = row.resource.as_ref().map(|arn| {
        json!([{ "accountId": ACCOUNT, "type": CERTIFICATE_RESOURCE_TYPE, "ARN": arn }])
    });
    assert_eq!(
        record.get("resources"),
        expected_resources.as_ref(),
        "case {case:?}: expected resources {expected_resources:?}, got {:?}",
        record.get("resources")
    );
}

/// RULE: a call this service REFUSES before any handler ran reached no operation, so event
/// history holds no record of it — the parameters a record reports are the ones a call was
/// dispatched with, and such a call was dispatched with none.
#[tokio::test]
async fn a_request_refused_before_any_handler_ran_is_not_event_history() {
    let (router, engine) = router_with_engine();

    // A member outside its modelled constraint: `CertificateArn` is `@length 20..2048` with a
    // `@pattern` an ACM ARN satisfies, so this is refused at the request boundary.
    let (status, response) = call(
        &router,
        "GetCertificate",
        &json!({ "CertificateArn": "short" }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a member outside its modelled constraint\": expected HTTP 400, got {status} \
         {response}"
    );
    let held = records(&engine);
    assert!(
        held.is_empty(),
        "case \"a member outside its modelled constraint\": event history must hold no record \
         of a call that reached no handler, got {held:?}"
    );

    // And a call this emulator serves normally after it still is one, so the rule above is
    // about the refused request and not about this service having stopped recording.
    let imported = import(
        &router,
        "a certificate imported after a refused request",
        &import_body(&generate(&Blueprint {
            common_name: Some("audited.after.example.com"),
            ..Blueprint::default()
        })),
    )
    .await;
    let held = records(&engine);
    assert_eq!(
        held.len(),
        1,
        "case \"a served call after a refused request\": expected one record, got {held:?}"
    );
    assert_eq!(
        held[0]["responseElements"].get("certificateArn"),
        Some(&json!(imported)),
        "case \"a served call after a refused request\": the record must name the certificate \
         the import minted, got {:?}",
        held[0]
    );
}

/// RULE: the ACME and Certificate-inventory surfaces are recorded exactly as the certificate
/// surface is — the recording is a property of SERVING a call, so a surface served behind a
/// refusal-wording layer of this service's own is no exception.
#[tokio::test]
async fn the_other_surfaces_of_this_service_are_recorded_too() {
    let (router, engine) = router_with_engine();

    // One call of each surface, each served (not refused) so the row is about the record of a
    // served call: an ACME endpoint created, then listed.
    let before = recorded_count(&engine);
    let (status, created) = call(
        &router,
        "CreateAcmeEndpoint",
        &json!({
            "AuthorizationBehavior": "PRE_APPROVED",
            "CertificateAuthority": { "PublicCertificateAuthority": {} },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"an ACME endpoint created\": expected HTTP 200, got {status} {created}"
    );
    let record = record_made_after("an ACME endpoint created", &engine, before);
    for (member, expected) in [
        ("eventSource", json!(EVENT_SOURCE)),
        ("eventName", json!("CreateAcmeEndpoint")),
        ("readOnly", json!(false)),
    ] {
        assert_eq!(
            record.get(member),
            Some(&expected),
            "case \"an ACME endpoint created\": expected {member} {expected}, got {record}"
        );
    }

    let before = recorded_count(&engine);
    let (status, listed) = call(&router, "ListAcmeEndpoints", &json!({})).await;
    assert_eq!(
        status, 200,
        "case \"the ACME endpoints listed\": expected HTTP 200, got {status} {listed}"
    );
    let record = record_made_after("the ACME endpoints listed", &engine, before);
    assert_eq!(
        record.get("readOnly"),
        Some(&json!(true)),
        "case \"the ACME endpoints listed\": a read must be recorded as one, got {record}"
    );
    assert_eq!(
        record.get("responseElements"),
        Some(&Value::Null),
        "case \"the ACME endpoints listed\": a read records no answer, got {record}"
    );

    // And the organization-scoped inventory surface, whose reads this account may not make:
    // a refusal its handler decided is still a record, carrying the fault the caller saw.
    let before = recorded_count(&engine);
    let (status, refused) = call(&router, "GetInventoryConfiguration", &json!({})).await;
    let record = record_made_after("an inventory read", &engine, before);
    assert_eq!(
        record.get("eventName"),
        Some(&json!("GetInventoryConfiguration")),
        "case \"an inventory read\": expected the operation's own name, got {record}"
    );
    assert_eq!(
        record.get("errorCode").is_some(),
        status != 200,
        "case \"an inventory read\": a record carries an errorCode exactly when the caller was \
         refused ({status} {refused}), got {record}"
    );
}

/// RULE: a blob a request carries is recorded by its SIZE, whatever the request's own size —
/// so no record is sized by what a caller sent, and no payload is stored in event history.
#[tokio::test]
async fn a_recorded_blob_reports_its_size_and_not_its_bytes() {
    let (router, engine) = router_with_engine();

    // Two imports whose certificate bodies differ in length, so the recorded value is shown to
    // follow the request rather than being one fixed number.
    for (case, common_name) in [
        ("a short subject name", "a.example.com"),
        (
            "a long subject name",
            "a-much-longer-subject-name-for-the-audited-import.example.com",
        ),
    ] {
        let generated = generate(&Blueprint {
            common_name: Some(common_name),
            ..Blueprint::default()
        });
        let before = recorded_count(&engine);
        import(&router, case, &import_body(&generated)).await;
        let record = record_made_after(case, &engine, before);
        assert_eq!(
            record["requestParameters"].get("certificate"),
            Some(&json!(generated.certificate.len())),
            "case {case:?}: a blob is recorded by its byte count, got {record}"
        );
    }

    // A blob the model marks `@sensitive` carries the redaction literal rather than a size:
    // the value is never read, so not even its length is reported.
    let generated = generate(&Blueprint::default());
    let before = recorded_count(&engine);
    import(&router, "a withheld blob", &import_body(&generated)).await;
    let record = record_made_after("a withheld blob", &engine, before);
    assert_eq!(
        record["requestParameters"].get("privateKey"),
        Some(&json!(HIDDEN_SENSITIVE_VALUE)),
        "case \"a withheld blob\": expected the redaction literal, got {record}"
    );
}
