// SPDX-License-Identifier: CC0-1.0

//! Whether an email-address identity may be SENT FROM under the domain identity above it,
//! end to end over HTTP.
//!
//! The rule these cases pin: **`VerifiedForSendingStatus` is the authority to send from an
//! identity, which an address holds either from its own completed verification or from the
//! verified domain identity above it — a domain's verification proves every address in that
//! domain and in any of its subdomains, and Amazon SES asks for no further step before mail
//! is sent from one of them. The address's own `VerificationStatus` is the state of its own
//! verification process and is NOT moved by the domain's: an address under a verified domain
//! reads `PENDING` and sendable, while an address no verified domain identity covers is
//! sendable only once its own verification is through.**
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with this service
//! registered — so routing, label decoding, the handler and serialization are all
//! exercised, and each one reads the identity back through `GetEmailIdentity`, the
//! identity listing and a send, which is what "verified for sending" is for.
//!
//! Nothing here waits on the wall clock: the evidence an identity's verification waits on
//! (a domain's Easy DKIM records in its own DNS, a mailbox owner's confirmation) is stood
//! in for by moving the stored due instant, the way every suite of this crate that needs a
//! verified identity does.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sesv2_simpleemailservice_v2::state::{
    identity_key, ComAmazonawsSesv2SimpleemailserviceV2State, VERIFICATION_SETTLE,
};
use service_com_amazonaws_sesv2_simpleemailservice_v2::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region the cases that are not about Regions sign for.
const HOME: &str = "us-east-1";

/// One answered request: the status and the parsed body.
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    /// A boolean member of the response, false when it is not reported at all.
    fn flag(&self, member: &str) -> bool {
        self.body
            .get(member)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    /// A string member of the response, empty when it is not reported at all.
    fn text(&self, member: &str) -> String {
        self.body
            .get(member)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The listing row reported for `identity`, if the listing reported one.
    fn row(&self, identity: &str) -> Option<Value> {
        self.body
            .get("EmailIdentities")
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter()
                    .find(|row| {
                        row.get("IdentityName").and_then(Value::as_str) == Some(identity)
                    })
                    .cloned()
            })
    }
}

/// The emulated service behind its router, plus the shared engine so a case can move a
/// stored due instant instead of waiting on the wall clock.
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
        // These cases are about the SENDING identity's verification, not about the
        // sandbox's destination gate: the account is given production access, so a send
        // is weighed on its sending identity alone (`send_sandbox_destination_gate.rs`).
        crate::send_sandbox_destination_gate::given_production_access(&engine);
        Self { engine, router }
    }

    /// One call, signed for `region`: the credential scope is what the handler reads the
    /// Region of the call from.
    async fn call(&self, region: &str, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = match &body {
            Some(value) => bytes::Bytes::from(serde_json::to_vec(value).expect("serialize body")),
            None => bytes::Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://email.{region}.amazonaws.com{path}"))
            .header("host", format!("email.{region}.amazonaws.com"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIAEMULATOR0000000/20260101/{region}/ses/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(payload)
            .expect("build request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    async fn create(&self, region: &str, identity: &str) -> Reply {
        self.call(
            region,
            "POST",
            "/v2/email/identities",
            Some(json!({"EmailIdentity": identity})),
        )
        .await
    }

    async fn get(&self, region: &str, identity: &str) -> Reply {
        self.call(
            region,
            "GET",
            &format!("/v2/email/identities/{identity}"),
            None,
        )
        .await
    }

    async fn list(&self, region: &str) -> Reply {
        self.call(region, "POST", "/v2/email/list-identities", Some(json!({})))
            .await
    }

    async fn send(&self, region: &str, sender: &str) -> Reply {
        self.call(
            region,
            "POST",
            "/v2/email/outbound-emails",
            Some(json!({
                "FromEmailAddress": sender,
                "Destination": {"ToAddresses": ["rcpt@example.net"]},
                "Content": {"Simple": {
                    "Subject": {"Data": "hi"},
                    "Body": {"Text": {"Data": "hello"}},
                }},
            })),
        )
        .await
    }

    /// Bring `identity`'s own verification through: the stored due instant is moved into
    /// the past, which stands in for the evidence the account publishes, and the read that
    /// materialises it is made here so the case starts from a verified identity.
    async fn verify(&self, region: &str, identity: &str) {
        self.move_due_instant(
            identity,
            SystemTime::now()
                .checked_sub(Duration::from_millis(1))
                .expect("an instant just before now"),
        );
        let read = self.get(region, identity).await;
        assert_eq!(
            read.text("VerificationStatus"),
            "SUCCESS",
            "case {identity:?}: expected the verification to have been materialised, got {:?}",
            read.body
        );
    }

    /// Hold `identity`'s OWN clock-owed verification off, so what a case then reads is
    /// decided by the domain above it and by nothing else.
    fn hold_own_verification_pending(&self, identity: &str) {
        self.move_due_instant(
            identity,
            SystemTime::now() + VERIFICATION_SETTLE + Duration::from_secs(3600),
        );
    }

    /// Move the instant the stored identity's verification transition falls due.
    fn move_due_instant(&self, identity: &str, due: SystemTime) {
        let state = self
            .engine
            .state::<ComAmazonawsSesv2SimpleemailserviceV2State>();
        let mut store = state.lock();
        let record = store
            .identities
            .get_mut(&identity_key(identity))
            .unwrap_or_else(|| panic!("case {identity:?}: the identity must exist in the store"));
        record.verification_due_at = due;
    }
}

/// One covering domain and an address under it.
struct Covered {
    case: &'static str,
    domain: &'static str,
    address: &'static str,
}

/// The rows span what the covering rule generalises over: where in the domain's tree the
/// address sits (the domain itself, one subdomain down, two down), the form of the local
/// part (plain, tagged, dotted), and the letter case the two names are spelled in — DNS
/// compares a domain without regard to case, so the address need not spell the domain the
/// way the domain identity was created.
const COVERED: &[Covered] = &[
    Covered {
        case: "the address is in the domain itself",
        domain: "covered.example.com",
        address: "sender@covered.example.com",
    },
    Covered {
        case: "the address is one subdomain down",
        domain: "covered.example.net",
        address: "sender@mail.covered.example.net",
    },
    Covered {
        case: "the address is two subdomains down",
        domain: "covered.example.org",
        address: "sender@a.b.covered.example.org",
    },
    Covered {
        case: "the local part carries a tag",
        domain: "tagged.example.com",
        address: "sender+weekly@tagged.example.com",
    },
    Covered {
        case: "the local part carries a dot",
        domain: "dotted.example.com",
        address: "first.last@dotted.example.com",
    },
    Covered {
        case: "the address spells the domain in another case",
        domain: "Mixed.Example.COM",
        address: "Sender@MIXED.example.com",
    },
];

#[tokio::test]
async fn an_address_under_a_verified_domain_is_sendable_from_the_moment_it_is_created() {
    for row in COVERED {
        let ses = Ses::new();
        let domain_created = ses.create(HOME, row.domain).await;
        assert_eq!(
            domain_created.status, 200,
            "case {:?}: expected the domain to be created, got {} {:?}",
            row.case, domain_created.status, domain_created.body
        );
        ses.verify(HOME, row.domain).await;

        // The create itself reports the identity sendable: there is no per-address step
        // left for the caller to take, so there is nothing for it to wait on either.
        let created = ses.create(HOME, row.address).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected the address to be created, got {} {:?}",
            row.case, created.status, created.body
        );
        assert!(
            created.flag("VerifiedForSendingStatus"),
            "case {:?}: expected the create of {:?} to report VerifiedForSendingStatus true, \
             got {:?}",
            row.case,
            row.address,
            created.body
        );
        // The address's own verification is held off, so the authority every read below
        // reports is the domain's and nothing else.
        ses.hold_own_verification_pending(row.address);

        // And so does every read of it afterwards, while the address's OWN verification is
        // still the `PENDING` it was started in: the domain's verification authorises the
        // send, it does not complete the address's own process.
        let read = ses.get(HOME, row.address).await;
        assert_eq!(
            (
                read.text("IdentityType"),
                read.text("VerificationStatus"),
                read.flag("VerifiedForSendingStatus"),
            ),
            (
                "EMAIL_ADDRESS".to_string(),
                "PENDING".to_string(),
                true,
            ),
            "case {:?}: expected {:?} to read back sendable while its own verification is \
             pending, got {:?}",
            row.case,
            row.address,
            read.body
        );
        let listed = ses.list(HOME).await;
        let listing_row = listed.row(row.address).unwrap_or(Value::Null);
        assert_eq!(
            (
                listing_row.get("SendingEnabled").and_then(Value::as_bool),
                listing_row
                    .get("VerificationStatus")
                    .and_then(Value::as_str),
            ),
            (Some(true), Some("PENDING")),
            "case {:?}: expected the listing to report {:?} sendable, got {listing_row:?}",
            row.case,
            row.address
        );

        // What a verified identity is FOR: a send from the address is accepted.
        let sent = ses.send(HOME, row.address).await;
        assert_eq!(
            sent.status, 200,
            "case {:?}: expected a send from {:?} to be accepted, got {} {:?}",
            row.case, row.address, sent.status, sent.body
        );
        assert!(
            !sent.text("MessageId").is_empty(),
            "case {:?}: expected the accepted send to report a MessageId, got {:?}",
            row.case,
            sent.body
        );
    }
}

/// One address the account holds beside a domain identity that does NOT prove it.
struct Uncovered {
    case: &'static str,
    /// The domain identity the account holds beside the address, when it holds one, and
    /// the Region it holds it in.
    domain: Option<&'static str>,
    domain_region: &'static str,
    /// Whether that domain's own verification is brought through.
    domain_verified: bool,
    address: &'static str,
    address_region: &'static str,
}

/// The rows span the ways a domain identity fails to prove an address: there is no domain
/// identity at all, the covering one is not verified yet, the domain identity sits BELOW
/// the address's domain (covering runs from the address up to the root, never down), the
/// domain identity merely contains the address's domain as a suffix of its own label, and
/// the verified domain identity belongs to another Region — an email identity is a regional
/// resource, so a domain of another Region publishes nothing for this one's mail.
const UNCOVERED: &[Uncovered] = &[
    Uncovered {
        case: "no domain identity at all",
        domain: None,
        domain_region: HOME,
        domain_verified: false,
        address: "sender@uncovered.example.com",
        address_region: HOME,
    },
    Uncovered {
        case: "the covering domain is not verified yet",
        domain: Some("pending.example.com"),
        domain_region: HOME,
        domain_verified: false,
        address: "sender@pending.example.com",
        address_region: HOME,
    },
    Uncovered {
        case: "the domain identity is a subdomain of the address's domain",
        domain: Some("mail.below.example.com"),
        domain_region: HOME,
        domain_verified: true,
        address: "sender@below.example.com",
        address_region: HOME,
    },
    Uncovered {
        case: "the domain identity merely contains the address's domain",
        domain: Some("notbeside.example.com"),
        domain_region: HOME,
        domain_verified: true,
        address: "sender@beside.example.com",
        address_region: HOME,
    },
    Uncovered {
        case: "the verified domain belongs to another Region",
        domain: Some("elsewhere.example.com"),
        domain_region: "eu-west-1",
        domain_verified: true,
        address: "sender@elsewhere.example.com",
        address_region: HOME,
    },
];

#[tokio::test]
async fn an_address_no_verified_domain_covers_waits_on_its_own_verification() {
    for row in UNCOVERED {
        let ses = Ses::new();
        if let Some(domain) = row.domain {
            let created = ses.create(row.domain_region, domain).await;
            assert_eq!(
                created.status, 200,
                "case {:?}: expected the domain to be created, got {} {:?}",
                row.case, created.status, created.body
            );
            if row.domain_verified {
                ses.verify(row.domain_region, domain).await;
            } else {
                ses.hold_own_verification_pending(domain);
            }
        }

        let created = ses.create(row.address_region, row.address).await;
        assert_eq!(
            created.status, 200,
            "case {:?}: expected the address to be created, got {} {:?}",
            row.case, created.status, created.body
        );
        assert!(
            !created.flag("VerifiedForSendingStatus"),
            "case {:?}: expected the create of {:?} to report VerifiedForSendingStatus false, \
             got {:?}",
            row.case,
            row.address,
            created.body
        );
        // The address's own verification is held off, so what the read reports is decided
        // by the domain identities the account holds and by nothing else.
        ses.hold_own_verification_pending(row.address);

        let read = ses.get(row.address_region, row.address).await;
        assert_eq!(
            (
                read.text("VerificationStatus"),
                read.flag("VerifiedForSendingStatus"),
            ),
            ("PENDING".to_string(), false),
            "case {:?}: expected {:?} to still be waiting on its own verification, got {:?}",
            row.case,
            row.address,
            read.body
        );
        let refused = ses.send(row.address_region, row.address).await;
        assert_eq!(
            refused.status, 400,
            "case {:?}: expected a send from {:?} to be refused, got {} {:?}",
            row.case, row.address, refused.status, refused.body
        );
    }
}

#[tokio::test]
async fn an_address_created_first_is_sendable_when_its_domain_is_verified() {
    // The order the account records the two identities in does not decide the rule: the
    // address is created while the domain above it is still waiting, and the domain's
    // verification authorises it as soon as it comes through. The address's own
    // verification is held off throughout, so the domain's is the only authority it can
    // hold.
    let ses = Ses::new();
    for identity in ["later.example.com", "sender@mail.later.example.com"] {
        let created = ses.create(HOME, identity).await;
        assert_eq!(
            created.status, 200,
            "case {identity:?}: expected the identity to be created, got {} {:?}",
            created.status, created.body
        );
        ses.hold_own_verification_pending(identity);
    }

    let before = ses.get(HOME, "sender@mail.later.example.com").await;
    assert!(
        !before.flag("VerifiedForSendingStatus"),
        "case before: expected the address to be unsendable while its domain is waiting, \
         got {:?}",
        before.body
    );

    ses.verify(HOME, "later.example.com").await;

    let after = ses.get(HOME, "sender@mail.later.example.com").await;
    assert_eq!(
        (
            after.text("VerificationStatus"),
            after.flag("VerifiedForSendingStatus"),
        ),
        ("PENDING".to_string(), true),
        "case after: expected the address to be sendable under its verified domain while its \
         own verification is pending, got {:?}",
        after.body
    );
    let sent = ses.send(HOME, "sender@mail.later.example.com").await;
    assert_eq!(
        sent.status, 200,
        "case after: expected a send from the address to be accepted, got {} {:?}",
        sent.status, sent.body
    );
}
