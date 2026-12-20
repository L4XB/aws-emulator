// SPDX-License-Identifier: CC0-1.0

//! Which Certificate Manager certificate a Classic listener may present, and what that
//! service then reports about it.
//!
//! RULE 1: a Classic load balancer can present only a certificate the account holds in the
//! listener's own Region, in a status that has key material behind it, and over a key
//! algorithm this load balancer family serves (RSA of 1024 or 2048 bits). An
//! `SSLCertificateId` naming any other certificate is refused HTTP 400 `CertificateNotFound`
//! with "Server Certificate not found for the key: " and the value the request carried, the
//! listener is not added, and the certificate is left with no user.
//!
//! RULE 2: a certificate is presented by the endpoint that terminates the connection, and
//! that endpoint is the LOAD BALANCER — so once a listener presents a certificate,
//! Certificate Manager reports that load balancer's ARN among the resources using it
//! (`CertificateDetail$InUseBy`) and refuses, with the modelled `ResourceInUseException`,
//! any call that would take the certificate away from it. Replacing the listener's
//! certificate moves the load balancer from the old certificate's users to the new one's,
//! and removing the listener leaves the certificate with no user at all — each reference
//! given up staying accounted for until the teardown it waits on falls due.
//!
//! Both facts are the OTHER service's: whether a certificate exists, where, in which status
//! and over which key is Certificate Manager's to report, and which resources use one is
//! what this service records for it. So the suite mounts that service beside this one on
//! ONE engine — the arrangement `tests/all/wire.rs` already assembles for the Amazon EC2
//! facts a health check reads — and every assertion is made through the two services' own
//! wires: Elastic Load Balancing's awsQuery and Certificate Manager's `awsJson1_1`.
//!
//! The rows differ along what rule 1 generalises over: the certificate's key algorithm
//! (across both families and both of the RSA sizes this family does not serve), the Region
//! its ARN names, and whether the account holds a certificate under the ARN at all.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, error_message, kid, kid_text, members, param, parse, Wire};

/// The Region every request below is signed for; the certificate ARNs and the load balancer
/// ARN belong to it.
const REGION: &str = "us-west-2";

/// The key algorithm a Classic load balancer serves, as `KeyAlgorithm` spells it.
const SERVED_KEY_ALGORITHM: &str = "RSA_2048";

/// How long a case gives a transition the clock owes to fall due, and how often it looks.
/// Generous, because every wait below looks for its CONDITION: machine load decides when a
/// case finishes and never whether it passes.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// This service and Certificate Manager on ONE shared engine, which is what makes the
/// hand-off real: the certificate ARN that service answered is handed to this one, and the
/// association this one records is what the certificate's own report then names.
fn emulator_with_acm() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router
        .set_request_authentication(false)
        .register_service(
            service_com_amazonaws_elasticloadbalancing_elasticloadbalancing_v7::EmulatedService::new(
                Arc::clone(&engine),
            ),
        )
        .register_service(service_com_amazonaws_acm_certificatemanager::EmulatedService::new(
            engine,
        ));
    router
}

/// One `awsJson1_1` call to Certificate Manager, answered with its status and parsed body.
async fn acm(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDACMTEST/20260101/{REGION}\
                 /acm/aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = match payload.is_empty() {
        true => Value::Null,
        false => serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null),
    };
    (status, parsed)
}

/// What `DescribeCertificate` reports for `certificate_arn`.
async fn described_certificate(
    router: &MultiServiceRouter,
    case: &str,
    certificate_arn: &str,
) -> Value {
    let (status, body) = acm(
        router,
        "DescribeCertificate",
        &json!({ "CertificateArn": certificate_arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeCertificate must answer 200, got {status} {body}"
    );
    body["Certificate"].clone()
}

/// The resources `DescribeCertificate` reports as using `certificate_arn`.
async fn in_use_by(router: &MultiServiceRouter, case: &str, certificate_arn: &str) -> Vec<String> {
    let certificate = described_certificate(router, case, certificate_arn).await;
    certificate["InUseBy"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no InUseBy in {certificate}"))
        .iter()
        .map(|arn| arn.as_str().unwrap_or_default().to_string())
        .collect()
}

/// Request one private certificate over a key pair of `key_algorithm`, wait until that
/// service reports it `ISSUED`, and answer the ARN it minted.
///
/// A request naming a private certificate authority needs no domain validation ("if you are
/// requesting a private certificate, domain validation is not required",
/// `RequestCertificate` doc), so it is the request that reaches `ISSUED` — the one status a
/// certificate has key material behind it in, and so the only one a listener could present.
/// The issuance is a transition the clock owes the request, so the wait is for the status
/// itself.
async fn issued_certificate(
    router: &MultiServiceRouter,
    case: &str,
    domain: &str,
    key_algorithm: &str,
) -> String {
    let certificate_authority = format!(
        "arn:aws:acm-pca:{REGION}:000000000000:certificate-authority\
         /12345678-1234-1234-1234-123456789012"
    );
    let (status, body) = acm(
        router,
        "RequestCertificate",
        &json!({
            "DomainName": domain,
            "KeyAlgorithm": key_algorithm,
            "CertificateAuthorityArn": certificate_authority,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: RequestCertificate must answer 200, got {status} {body}"
    );
    let arn = body["CertificateArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no CertificateArn in {body}"))
        .to_string();
    let deadline = Instant::now() + DEADLINE;
    loop {
        let reported = described_certificate(router, case, &arn).await;
        let reported_status = reported["Status"].as_str().unwrap_or_default().to_string();
        if reported_status == "ISSUED" {
            assert_eq!(
                reported["KeyAlgorithm"].as_str().unwrap_or_default(),
                key_algorithm.replacen('_', "-", 1),
                "case {case:?}: expected a certificate over {key_algorithm}, got {reported}"
            );
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected ISSUED for {arn}, got {reported_status:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// `arn` with its Region field rewritten to `region` — the same certificate's ARN as it
/// would read in another Region, which is a certificate that Region holds nothing under.
fn in_region(arn: &str, region: &str) -> String {
    arn.split(':')
        .enumerate()
        .map(|(index, field)| match index {
            3 => region,
            _ => field,
        })
        .collect::<Vec<&str>>()
        .join(":")
}

/// The ARN Elastic Load Balancing publishes for the Classic load balancer `name`, which is
/// the value a certificate's report names it by.
fn load_balancer_arn(name: &str) -> String {
    format!("arn:aws:elasticloadbalancing:{REGION}:000000000000:loadbalancer/{name}")
}

/// One Classic awsQuery action that must succeed.
async fn elb_ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> Wire {
    let answered = call(router, REGION, action, params).await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: {action} must answer 200, got {}",
        answered.body
    );
    answered
}

/// Every `LoadBalancerPort` `DescribeLoadBalancers` reports for `name`, beside the
/// `SSLCertificateId` of each listener that carries one.
async fn described_listeners(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (Vec<String>, Vec<String>) {
    let described = elb_ok(
        router,
        case,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", name)],
    )
    .await;
    let doc = parse(&described.body);
    let result = described.result(&doc);
    let description = *members(result, "LoadBalancerDescriptions")
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: no load balancer in {}", described.body));
    let listeners: Vec<&super::wire::Element> = members(description, "ListenerDescriptions")
        .into_iter()
        .filter_map(|wrapper| kid(wrapper, "Listener"))
        .collect();
    (
        listeners
            .iter()
            .filter_map(|listener| kid_text(listener, "LoadBalancerPort"))
            .collect(),
        listeners
            .iter()
            .filter_map(|listener| kid_text(listener, "SSLCertificateId"))
            .collect(),
    )
}

/// Create a load balancer named `name` carrying one plain HTTP listener, so the only
/// certificate under test is the one a case names afterwards.
async fn create_load_balancer(router: &MultiServiceRouter, case: &str, name: &str) {
    elb_ok(
        router,
        case,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", "8080"),
        ],
    )
    .await;
}

/// Wait until the resources using `certificate_arn` are exactly `expected`, or fail quoting
/// what they were. The wait is for the CONDITION: a reference given up is accounted for
/// until the teardown it waits on falls due, and nothing sleeps for that instant.
async fn wait_for_users(
    router: &MultiServiceRouter,
    case: &str,
    certificate_arn: &str,
    expected: &[String],
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let users = in_use_by(router, case, certificate_arn).await;
        if users == expected {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected:?} to be using {certificate_arn}, got {users:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Where the certificate a case names comes from.
#[derive(Clone, Copy, Debug)]
enum Named {
    /// The certificate as that service minted it.
    AsIssued,
    /// Its ARN rewritten to another Region.
    InAnotherRegion,
    /// Its ARN after the certificate itself has been deleted, so the account holds none
    /// under it.
    AfterItIsDeleted,
}

/// One row: a certificate, how the request names it, and whether a Classic listener may
/// present it.
struct Row {
    case: &'static str,
    key_algorithm: &'static str,
    named: Named,
    presentable: bool,
}

/// RULE 1: an `SSLCertificateId` naming a certificate a Classic load balancer cannot present
/// is refused, and one it can is accepted.
#[tokio::test]
async fn a_classic_listener_presents_only_a_certificate_this_family_can_serve() {
    // The rows span the key algorithms `KeyAlgorithm` publishes — the one this family
    // serves, a longer RSA key and an elliptic-curve key, which it does not — plus the two
    // ways an ARN names no certificate of this Region at all.
    let rows: &[Row] = &[
        Row {
            case: "an RSA-2048 certificate of this Region",
            key_algorithm: SERVED_KEY_ALGORITHM,
            named: Named::AsIssued,
            presentable: true,
        },
        Row {
            case: "an EC_prime256v1 certificate",
            key_algorithm: "EC_prime256v1",
            named: Named::AsIssued,
            presentable: false,
        },
        Row {
            case: "an RSA-4096 certificate",
            key_algorithm: "RSA_4096",
            named: Named::AsIssued,
            presentable: false,
        },
        Row {
            case: "the same certificate's ARN rewritten to another Region",
            key_algorithm: SERVED_KEY_ALGORITHM,
            named: Named::InAnotherRegion,
            presentable: false,
        },
        Row {
            case: "an ARN the account holds no certificate under",
            key_algorithm: SERVED_KEY_ALGORITHM,
            named: Named::AfterItIsDeleted,
            presentable: false,
        },
    ];

    for row in rows {
        // One emulator per row, so each row's assertions are about its own store.
        let router = emulator_with_acm();
        let case = row.case;
        let name = "classic-certificate-eligibility";
        let issued =
            issued_certificate(&router, case, "listener.example.com", row.key_algorithm).await;
        if matches!(row.named, Named::AfterItIsDeleted) {
            let (status, body) = acm(
                &router,
                "DeleteCertificate",
                &json!({ "CertificateArn": issued }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteCertificate must answer 200 while nothing uses the \
                 certificate, got {status} {body}"
            );
        }
        let named = match row.named {
            Named::InAnotherRegion => in_region(&issued, "eu-west-1"),
            Named::AsIssued | Named::AfterItIsDeleted => issued.clone(),
        };
        create_load_balancer(&router, case, name).await;

        let answered = call(
            &router,
            REGION,
            "CreateLoadBalancerListeners",
            &[
                param("LoadBalancerName", name),
                param("Listeners.member.1.Protocol", "HTTPS"),
                param("Listeners.member.1.LoadBalancerPort", "8443"),
                param("Listeners.member.1.InstancePort", "8080"),
                param("Listeners.member.1.SSLCertificateId", &named),
            ],
        )
        .await;

        let (ports, certificates) = described_listeners(&router, case, name).await;
        if row.presentable {
            assert_eq!(
                answered.status, 200,
                "case {case:?}: the listener must be accepted, got {}",
                answered.body
            );
            assert!(
                ports.contains(&"8443".to_string()) && certificates == vec![named.clone()],
                "case {case:?}: the listener must be stored with the certificate it names, got \
                 ports {ports:?} and certificates {certificates:?}"
            );
            // And the load balancer is then reported as the resource using it.
            assert_eq!(
                in_use_by(&router, case, &issued).await,
                vec![load_balancer_arn(name)],
                "case {case:?}: expected the load balancer ARN among the users, got {:?}",
                in_use_by(&router, case, &issued).await
            );
            continue;
        }

        assert_eq!(
            answered.status, 400,
            "case {case:?}: the listener must be refused, got {}",
            answered.body
        );
        assert_eq!(
            answered.error_code(),
            "CertificateNotFound",
            "case {case:?}: wrong error code, got {}",
            answered.body
        );
        assert_eq!(
            error_message(&answered),
            format!("Server Certificate not found for the key: {named}"),
            "case {case:?}: wrong refusal message, got {}",
            answered.body
        );
        assert!(
            !ports.contains(&"8443".to_string()) && certificates.is_empty(),
            "case {case:?}: a refused listener must not be added, got ports {ports:?} and \
             certificates {certificates:?}"
        );
        if matches!(row.named, Named::InAnotherRegion) {
            // The certificate of THIS Region is left with no user by a request that named
            // another Region's ARN.
            assert!(
                in_use_by(&router, case, &issued).await.is_empty(),
                "case {case:?}: the local certificate must have no user, got {:?}",
                in_use_by(&router, case, &issued).await
            );
        }
    }
}

/// RULE 2: the load balancer whose listener presents a certificate is the resource that
/// service reports using it — and a swap moves it, while removing the listener frees it.
#[tokio::test]
async fn acm_reports_the_classic_load_balancer_serving_the_certificate() {
    let router = emulator_with_acm();
    let case = "a classic HTTPS listener's certificate";
    let name = "classic-in-use-by";
    let first = issued_certificate(&router, case, "first.example.com", SERVED_KEY_ALGORITHM).await;
    let second =
        issued_certificate(&router, case, "second.example.com", SERVED_KEY_ALGORITHM).await;
    // A certificate over a key this family does not serve, so the swap to it is refused and
    // the listener keeps the one it is presenting.
    let unusable = issued_certificate(&router, case, "curve.example.com", "EC_prime256v1").await;

    assert!(
        in_use_by(&router, case, &first).await.is_empty(),
        "case {case:?}: a certificate no listener presents has no user, got {:?}",
        in_use_by(&router, case, &first).await
    );

    elb_ok(
        &router,
        case,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
            param("Listeners.member.1.Protocol", "HTTPS"),
            param("Listeners.member.1.LoadBalancerPort", "443"),
            param("Listeners.member.1.InstancePort", "8443"),
            param("Listeners.member.1.SSLCertificateId", &first),
        ],
    )
    .await;

    // The load balancer — not the listener — is the resource the certificate's report names.
    assert_eq!(
        in_use_by(&router, case, &first).await,
        vec![load_balancer_arn(name)],
        "case {case:?}: expected the load balancer ARN, got {:?}",
        in_use_by(&router, case, &first).await
    );

    // And while it is presenting the certificate, that service will not let it be taken
    // away.
    let (status, body) = acm(
        &router,
        "DeleteCertificate",
        &json!({ "CertificateArn": first }),
    )
    .await;
    let code = body["__type"].as_str().unwrap_or_default();
    assert!(
        status == 400 && code.ends_with("ResourceInUseException"),
        "case {case:?}: DeleteCertificate must be refused while a load balancer presents the \
         certificate, got {status} {body}"
    );

    // A swap to a certificate this family cannot serve changes nothing at all.
    let refused = call(
        &router,
        REGION,
        "SetLoadBalancerListenerSSLCertificate",
        &[
            param("LoadBalancerName", name),
            param("LoadBalancerPort", "443"),
            param("SSLCertificateId", &unusable),
        ],
    )
    .await;
    assert!(
        refused.status == 400 && refused.error_code() == "CertificateNotFound",
        "case {case:?}: a swap to a certificate this family cannot serve must be refused, got \
         {} {}",
        refused.status,
        refused.body
    );
    assert_eq!(
        described_listeners(&router, case, name).await.1,
        vec![first.clone()],
        "case {case:?}: the listener must keep the certificate it was presenting, got {:?}",
        described_listeners(&router, case, name).await.1
    );
    assert!(
        in_use_by(&router, case, &unusable).await.is_empty(),
        "case {case:?}: the refused certificate must have no user, got {:?}",
        in_use_by(&router, case, &unusable).await
    );

    // The swap this family can serve moves the load balancer from the old certificate's
    // users to the new one's: the new one at once, the old one when its release falls due.
    elb_ok(
        &router,
        case,
        "SetLoadBalancerListenerSSLCertificate",
        &[
            param("LoadBalancerName", name),
            param("LoadBalancerPort", "443"),
            param("SSLCertificateId", &second),
        ],
    )
    .await;
    assert_eq!(
        described_listeners(&router, case, name).await.1,
        vec![second.clone()],
        "case {case:?}: the listener must present the certificate it was given, got {:?}",
        described_listeners(&router, case, name).await.1
    );
    assert_eq!(
        in_use_by(&router, case, &second).await,
        vec![load_balancer_arn(name)],
        "case {case:?}: expected the load balancer among the new certificate's users, got {:?}",
        in_use_by(&router, case, &second).await
    );
    wait_for_users(&router, case, &first, &[]).await;
    let (status, body) = acm(
        &router,
        "DeleteCertificate",
        &json!({ "CertificateArn": first }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteCertificate must answer 200 once the load balancer gave the \
         certificate up, got {status} {body}"
    );

    // The listener gone, the load balancer presents nothing, so the last certificate is
    // free to be deleted too.
    elb_ok(
        &router,
        case,
        "DeleteLoadBalancerListeners",
        &[
            param("LoadBalancerName", name),
            param("LoadBalancerPorts.member.1", "443"),
        ],
    )
    .await;
    wait_for_users(&router, case, &second, &[]).await;
    let (status, body) = acm(
        &router,
        "DeleteCertificate",
        &json!({ "CertificateArn": second }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteCertificate must answer 200 once no listener presents the \
         certificate, got {status} {body}"
    );
}
