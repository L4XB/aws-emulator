// SPDX-License-Identifier: CC0-1.0

//! What a tenant ADMITS a send through it, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, deserialization, the handler and serialization are all
//! exercised, and every grant a case makes is made through the API that grants it
//! (`CreateTenantResourceAssociation`, `DeleteTenantResourceAssociation`,
//! `UpdateReputationEntityCustomerManagedStatus`).
//!
//! The rules these cases pin:
//!
//! * A tenant is the container a resource is GRANTED to:
//!   `CreateTenantResourceAssociation` binds "email identities, configuration sets, or email
//!   templates" to a tenant, so a send that names a tenant and references a resource that
//!   tenant holds no association to is refused `AccessDeniedException` (HTTP 400) in the
//!   sentence naming the unassociated resource's ARN — and the same send is served once the
//!   association exists and refused again once it is removed.
//! * `Tenant$SendingStatus` is "the status of sending capability for the tenant", so while
//!   that status is `DISABLED` a send through the tenant is refused `MessageRejected`
//!   (HTTP 400) in the sentence naming the tenant's own ARN, and is served again once the
//!   tenant is reinstated.
//! * Both gates belong to the TENANT the send names: the identical request naming no tenant
//!   at all is served throughout, and a refused send mints no `MessageId`, appends nothing to
//!   the account's outbound log and charges nothing against its quota.
//! * Both send paths read the member the same way, so `SendBulkEmail` is gated exactly as
//!   `SendEmail` is — on the bulk path the refusal is a failure of the REQUEST, so no
//!   per-entry result comes back at all.
//!
//! The tables span what the rules generalise over: WHICH referenced resource is unassociated
//! (the sending identity, the configuration set the send names, the stored template its
//! content names), each send operation, and each sending status a tenant can be left in.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    ComAmazonawsSesv2SimpleemailserviceV2State, SENDING_STATUS_DISABLED,
    SENDING_STATUS_REINSTATED,
};
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for, which is the Region the ARNs a refusal names
/// are scoped to.
const HOME: &str = "us-east-1";

/// The verified sender, and the domain identity that authorises it: the identity every send
/// below references.
const SENDER: &str = "sender@senders.example.com";
const SENDER_DOMAIN: &str = "senders.example.com";

/// The recipient every send addresses.
const RECIPIENT: &str = "reader@recipient.example";

/// The tenant every case sends through.
const TENANT: &str = "marketing-eu";

/// The configuration set a case may send through, and the stored template its content names.
const CONFIGURATION_SET: &str = "campaign-set";
const TEMPLATE: &str = "receipt";

/// `ReputationEntityType`'s value for a resource of the account, which is what a tenant's own
/// reputation entity is.
const RESOURCE_ENTITY: &str = "RESOURCE";

/// One answered request: the status, the error shape when there was one, and the parsed body.
struct Reply {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    /// The modelled error code the response names, or an empty string on success.
    fn error_code(&self) -> String {
        let raw = self
            .error_type
            .as_deref()
            .or_else(|| self.body.get("__type").and_then(Value::as_str))
            .unwrap_or_default();
        let name = raw.split('#').next_back().unwrap_or(raw);
        name.split(':').next().unwrap_or(name).to_string()
    }

    /// The message the error carried.
    fn message(&self) -> String {
        self.body
            .get("message")
            .or_else(|| self.body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// A string at `pointer`, or `""` when the body carries nothing there.
    fn text(&self, pointer: &str) -> String {
        self.body
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulated service behind its router, plus the shared engine, so a case can settle the
/// verification transition the clock owes an identity and read the outbound log back.
struct Ses {
    engine: Arc<engine::InMemoryEngine>,
    router: MultiServiceRouter,
}

impl Ses {
    fn new() -> Self {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These cases exercise handler behaviour, not SigV4.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // These cases are about what a TENANT admits, not about the sandbox's destination
        // gate, so the account is given production access and every send is weighed on its
        // sending identity alone (`send_sandbox_destination_gate.rs`).
        crate::send_sandbox_destination_gate::given_production_access(&engine);
        Self { engine, router }
    }

    /// One call, signed for [`HOME`]: the credential scope is what the handler reads the
    /// Region of the call from.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{HOME}.amazonaws.com{path}"))
            .header("host", format!("email.{HOME}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATOR0000000/20260101/{HOME}/ses/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(payload)
            .expect("build request");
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

    async fn send(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/outbound-emails", Some(body))
            .await
    }

    async fn send_bulk(&self, body: Value) -> Reply {
        self.call("POST", "/v2/email/outbound-bulk-emails", Some(body))
            .await
    }

    async fn create_tenant(&self, name: &str) -> Reply {
        self.call("POST", "/v2/email/tenants", Some(json!({"TenantName": name})))
            .await
    }

    async fn associate(&self, tenant_name: &str, resource_arn: &str) -> Reply {
        self.call(
            "POST",
            "/v2/email/tenants/resources",
            Some(json!({"TenantName": tenant_name, "ResourceArn": resource_arn})),
        )
        .await
    }

    async fn disassociate(&self, tenant_name: &str, resource_arn: &str) -> Reply {
        self.call(
            "POST",
            "/v2/email/tenants/resources/delete",
            Some(json!({"TenantName": tenant_name, "ResourceArn": resource_arn})),
        )
        .await
    }

    /// `UpdateReputationEntityCustomerManagedStatus` over the tenant's own entity, which is
    /// what switches a tenant's sending capability off and on again.
    async fn set_tenant_sending_status(&self, tenant_arn: &str, status: &str) -> Reply {
        // `ReputationEntityReference` is a non-greedy `@httpLabel`, so an ARN reaches the
        // service percent-encoded, the way an SDK escapes a label.
        self.call(
            "PUT",
            &format!(
                "/v2/email/reputation/entities/{RESOURCE_ENTITY}/{}/customer-managed-status",
                crate::contact_lists::query_escaped(tenant_arn)
            ),
            Some(json!({"SendingStatus": status})),
        )
        .await
    }

    /// `GetAccount`, which reports what the quota window has been charged.
    async fn charged(&self) -> f64 {
        let account = self.call("GET", "/v2/email/account", None).await;
        account
            .body
            .pointer("/SendQuota/SentLast24Hours")
            .and_then(Value::as_f64)
            .unwrap_or_default()
    }

    /// How many messages the account's outbound log holds.
    fn logged_messages(&self) -> usize {
        self.engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>()
            .lock()
            .sent_messages
            .len()
    }

    /// Bring every identity's verification transition into the past, so a case that sends
    /// from an identity the account holds does not race the span the clock owes it.
    fn settle_identities(&self) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let past = SystemTime::now()
            .checked_sub(Duration::from_secs(1))
            .expect("an instant before now");
        for record in store.identities.values_mut() {
            record.verification_due_at = past;
        }
        store.settle(SystemTime::now());
    }
}

/// A service holding the verified sending domain, the configuration set, the stored template
/// and the tenant, with nothing associated to the tenant yet. Answers the tenant's ARN, which
/// is what its own refusal names.
async fn seeded() -> (Ses, String) {
    let ses = Ses::new();
    for (what, path, body) in [
        (
            "the sending domain",
            "/v2/email/identities",
            json!({"EmailIdentity": SENDER_DOMAIN}),
        ),
        (
            "the configuration set",
            "/v2/email/configuration-sets",
            json!({"ConfigurationSetName": CONFIGURATION_SET}),
        ),
        (
            "the stored template",
            "/v2/email/templates",
            json!({
                "TemplateName": TEMPLATE,
                "TemplateContent": {"Subject": "Your receipt, {{name}}", "Text": "Thanks."},
            }),
        ),
    ] {
        let created = ses.call("POST", path, Some(body)).await;
        assert_eq!(
            created.status, 200,
            "{what} must be created first, got {} {:?}",
            created.status, created.body
        );
    }
    ses.settle_identities();
    let tenant = ses.create_tenant(TENANT).await;
    assert_eq!(
        tenant.status, 200,
        "the tenant must be created first, got {} {:?}",
        tenant.status, tenant.body
    );
    let tenant_arn = tenant.text("/TenantArn");
    assert!(
        !tenant_arn.is_empty(),
        "the created tenant must report its ARN, got {:?}",
        tenant.body
    );
    (ses, tenant_arn)
}

/// The ARN each kind of resource a send references is addressed by, minted the way this
/// service mints one: `arn:aws:ses:<region>:<account>:<type>/<name>`.
fn resource_arn(resource_type: &str, name: &str) -> String {
    format!(
        "arn:aws:ses:{HOME}:{}:{resource_type}/{name}",
        ::engine::emulator_account_id()
    )
}

/// The sentence a send through a tenant the resources it references are not associated with
/// is refused with: fixed text around the ARNs of the unassociated resources.
fn not_associated(resource_arns: &[&str]) -> String {
    format!(
        "Tenant not associated with resources [{}].",
        resource_arns.join(", ")
    )
}

/// The sentence a send through a tenant whose sending is switched off is refused with: fixed
/// text around the tenant's own ARN.
fn sending_disabled(tenant_arn: &str) -> String {
    format!(
        "Sending disabled for {tenant_arn}. For more information, please check the resource \
         configuration and status."
    )
}

/// Which resource a row leaves unassociated — and therefore which ARN the refusal names.
#[derive(Debug, Clone, Copy)]
enum Unassociated {
    /// The identity the send is sent from.
    Identity,
    /// The configuration set the send names.
    ConfigurationSet,
    /// The stored template the send's content names.
    Template,
}

impl Unassociated {
    /// The ARN of the resource this row leaves unassociated.
    fn arn(self) -> String {
        match self {
            Unassociated::Identity => resource_arn("identity", SENDER_DOMAIN),
            Unassociated::ConfigurationSet => {
                resource_arn("configuration-set", CONFIGURATION_SET)
            }
            Unassociated::Template => resource_arn("template", TEMPLATE),
        }
    }

    /// The ARNs this row associates up front: every resource the send references EXCEPT the
    /// one under test, so the refusal is about that one alone.
    fn associated_first(self) -> Vec<String> {
        [
            resource_arn("identity", SENDER_DOMAIN),
            resource_arn("configuration-set", CONFIGURATION_SET),
            resource_arn("template", TEMPLATE),
        ]
        .into_iter()
        .filter(|arn| *arn != self.arn())
        .collect()
    }
}

/// `SendEmail`'s body: templated content through the configuration set, through `tenant` when
/// one is named.
fn send_body(tenant: Option<&str>) -> Value {
    let mut body = json!({
        "FromEmailAddress": SENDER,
        "Destination": {"ToAddresses": [RECIPIENT]},
        "ConfigurationSetName": CONFIGURATION_SET,
        "Content": {"Template": {
            "TemplateName": TEMPLATE,
            "TemplateData": "{\"name\":\"Ada\"}",
        }},
    });
    if let Some(tenant) = tenant {
        body["TenantName"] = json!(tenant);
    }
    body
}

/// `SendBulkEmail`'s body: the same resources, one entry, through `tenant` when one is named.
fn bulk_body(tenant: Option<&str>) -> Value {
    let mut body = json!({
        "FromEmailAddress": SENDER,
        "ConfigurationSetName": CONFIGURATION_SET,
        "DefaultContent": {"Template": {
            "TemplateName": TEMPLATE,
            "TemplateData": "{\"name\":\"Ada\"}",
        }},
        "BulkEmailEntries": [{"Destination": {"ToAddresses": [RECIPIENT]}}],
    });
    if let Some(tenant) = tenant {
        body["TenantName"] = json!(tenant);
    }
    body
}

/// Each send operation under test, as `(name, the body builder, whether the answer reports an
/// accepted message)`.
#[derive(Debug, Clone, Copy)]
enum Operation {
    Single,
    Bulk,
}

impl Operation {
    /// The request this operation sends through `tenant`.
    fn body(self, tenant: Option<&str>) -> Value {
        match self {
            Operation::Single => send_body(tenant),
            Operation::Bulk => bulk_body(tenant),
        }
    }

    /// Call this operation with `body`.
    async fn call(self, ses: &Ses, body: Value) -> Reply {
        match self {
            Operation::Single => ses.send(body).await,
            Operation::Bulk => ses.send_bulk(body).await,
        }
    }

    /// Whether `reply` reports one accepted message: a `MessageId` on the single path, and
    /// one `SUCCESS` entry carrying a `MessageId` on the bulk path.
    fn accepted(self, reply: &Reply) -> bool {
        match self {
            Operation::Single => !reply.text("/MessageId").is_empty(),
            Operation::Bulk => {
                reply.text("/BulkEmailEntryResults/0/Status") == "SUCCESS"
                    && !reply.text("/BulkEmailEntryResults/0/MessageId").is_empty()
            }
        }
    }
}

#[tokio::test]
async fn a_send_through_a_tenant_is_refused_until_the_resource_it_references_is_associated() {
    for operation in [Operation::Single, Operation::Bulk] {
        for unassociated in [
            Unassociated::Identity,
            Unassociated::ConfigurationSet,
            Unassociated::Template,
        ] {
            let case = format!("{operation:?} / {unassociated:?}");
            let (ses, _tenant_arn) = seeded().await;
            for arn in unassociated.associated_first() {
                let associated = ses.associate(TENANT, &arn).await;
                assert_eq!(
                    associated.status, 200,
                    "case {case:?}: expected {arn} to be associated, got {} {:?}",
                    associated.status, associated.body
                );
            }
            let withheld = unassociated.arn();

            // While the resource is not the tenant's, the send is refused for it — and the
            // identical request naming NO tenant is served, so the gate is the tenant's own.
            let refused = operation.call(&ses, operation.body(Some(TENANT))).await;
            assert_eq!(
                (refused.status, refused.error_code().as_str()),
                (400, "AccessDeniedException"),
                "case {case:?}: expected 400 AccessDeniedException, got {} {:?}",
                refused.status,
                refused.body
            );
            assert_eq!(
                refused.message(),
                not_associated(&[&withheld]),
                "case {case:?}: expected the refusal to name the unassociated resource, got {:?}",
                refused.message()
            );
            assert_eq!(
                ses.logged_messages(),
                0,
                "case {case:?}: a refused send appends no message to the log, got {}",
                ses.logged_messages()
            );
            let charged = ses.charged().await;
            assert_eq!(
                charged, 0.0,
                "case {case:?}: a refused send charges nothing, got {charged}"
            );

            let without_tenant = operation.call(&ses, operation.body(None)).await;
            assert!(
                operation.accepted(&without_tenant),
                "case {case:?}: the same request naming no tenant must be served, got {} {:?}",
                without_tenant.status,
                without_tenant.body
            );

            // Associated: the same send is served through the tenant.
            let associated = ses.associate(TENANT, &withheld).await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}: expected {withheld} to be associated, got {} {:?}",
                associated.status, associated.body
            );
            let served = operation.call(&ses, operation.body(Some(TENANT))).await;
            assert!(
                operation.accepted(&served),
                "case {case:?}: expected the send to be served once associated, got {} {:?}",
                served.status,
                served.body
            );

            // Removed again: refused again, in the identical sentence.
            let removed = ses.disassociate(TENANT, &withheld).await;
            assert_eq!(
                removed.status, 200,
                "case {case:?}: expected {withheld} to be disassociated, got {} {:?}",
                removed.status, removed.body
            );
            let refused_again = operation.call(&ses, operation.body(Some(TENANT))).await;
            assert_eq!(
                (
                    refused_again.status,
                    refused_again.error_code(),
                    refused_again.message()
                ),
                (
                    400,
                    "AccessDeniedException".to_string(),
                    not_associated(&[&withheld])
                ),
                "case {case:?}: expected the identical refusal once the association is \
                 removed, got {} {:?}",
                refused_again.status,
                refused_again.body
            );
        }
    }
}

#[tokio::test]
async fn a_send_naming_a_tenant_names_every_resource_the_tenant_does_not_hold() {
    // Nothing is associated at all, so every resource the send references is named, in the
    // order the send states them: the identity it is sent from, the set it is sent through,
    // then the template its content names.
    let (ses, _tenant_arn) = seeded().await;
    let refused = ses.send(send_body(Some(TENANT))).await;
    assert_eq!(
        (refused.status, refused.error_code().as_str()),
        (400, "AccessDeniedException"),
        "case \"nothing associated\": expected 400 AccessDeniedException, got {} {:?}",
        refused.status,
        refused.body
    );
    assert_eq!(
        refused.message(),
        not_associated(&[
            &resource_arn("identity", SENDER_DOMAIN),
            &resource_arn("configuration-set", CONFIGURATION_SET),
            &resource_arn("template", TEMPLATE),
        ]),
        "case \"nothing associated\": expected every unassociated resource to be named, got \
         {:?}",
        refused.message()
    );
}

#[tokio::test]
async fn a_send_through_a_tenant_whose_sending_is_disabled_is_rejected_until_it_is_reinstated()
{
    for operation in [Operation::Single, Operation::Bulk] {
        let case = format!("{operation:?}");
        let (ses, tenant_arn) = seeded().await;
        for resource_type_and_name in [
            ("identity", SENDER_DOMAIN),
            ("configuration-set", CONFIGURATION_SET),
            ("template", TEMPLATE),
        ] {
            let (resource_type, name) = resource_type_and_name;
            let associated = ses.associate(TENANT, &resource_arn(resource_type, name)).await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}: expected {name} to be associated, got {} {:?}",
                associated.status, associated.body
            );
        }

        // The tenant admits the send while its sending capability is on.
        let served = operation.call(&ses, operation.body(Some(TENANT))).await;
        assert!(
            operation.accepted(&served),
            "case {case:?}: expected the send to be served while the tenant may send, got {} \
             {:?}",
            served.status,
            served.body
        );

        // Switched off: the send is rejected in the sentence naming the tenant, and the
        // identical request naming no tenant is still served.
        let disabled = ses
            .set_tenant_sending_status(&tenant_arn, SENDING_STATUS_DISABLED)
            .await;
        assert_eq!(
            disabled.status, 200,
            "case {case:?}: expected the tenant's sending to be switched off, got {} {:?}",
            disabled.status, disabled.body
        );
        let logged_before = ses.logged_messages();
        let rejected = operation.call(&ses, operation.body(Some(TENANT))).await;
        assert_eq!(
            (rejected.status, rejected.error_code().as_str()),
            (400, "MessageRejected"),
            "case {case:?}: expected 400 MessageRejected, got {} {:?}",
            rejected.status,
            rejected.body
        );
        assert_eq!(
            rejected.message(),
            sending_disabled(&tenant_arn),
            "case {case:?}: expected the refusal to name the tenant whose sending is off, got \
             {:?}",
            rejected.message()
        );
        assert_eq!(
            ses.logged_messages(),
            logged_before,
            "case {case:?}: a rejected send appends no message to the log, got {}",
            ses.logged_messages()
        );
        let without_tenant = operation.call(&ses, operation.body(None)).await;
        assert!(
            operation.accepted(&without_tenant),
            "case {case:?}: the same request naming no tenant must still be served, got {} {:?}",
            without_tenant.status,
            without_tenant.body
        );

        // Reinstated: the tenant admits the send again.
        let reinstated = ses
            .set_tenant_sending_status(&tenant_arn, SENDING_STATUS_REINSTATED)
            .await;
        assert_eq!(
            reinstated.status, 200,
            "case {case:?}: expected the tenant to be reinstated, got {} {:?}",
            reinstated.status, reinstated.body
        );
        let served_again = operation.call(&ses, operation.body(Some(TENANT))).await;
        assert!(
            operation.accepted(&served_again),
            "case {case:?}: expected the reinstated tenant to admit the send, got {} {:?}",
            served_again.status,
            served_again.body
        );
    }
}
