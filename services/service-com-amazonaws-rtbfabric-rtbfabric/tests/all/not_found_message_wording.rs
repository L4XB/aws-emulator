// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ONE answer this service gives for a resource it does not
//! hold, driven over the wire through the router the production emulator uses.
//!
//! The rule under test is about wording, not about one recorded request: every
//! not-found refusal of this service carries the modelled `ResourceNotFoundException`
//! with HTTP 404 and ONE fixed message — it names neither the kind of resource asked
//! for nor any id, ARN or other value the request carried.
//!
//! The table spans what the rule generalises over: every implemented operation of
//! this service that can answer not-found — the gateway surface (reads, updates and
//! deletes of either kind), the link surface between two gateways (read, create,
//! accept, reject, update, module flow, flow configuration, delete and the
//! per-gateway listing), the two external-link surfaces (the outbound links a
//! requester gateway opens and the inbound links a responder gateway takes, each
//! read, created and deleted), the routing-rule surface (read, create, update, delete
//! and the per-link listing), the certificate surface (associate, read, disassociate
//! and the per-gateway listing), the change ledger of a gateway and the module
//! catalog (a module, one of its versions and its version listing) — so a refusal is
//! pinned for every KIND of resource the store holds and for every kind of call that
//! resolves one (read, create, update, delete, list). Each is addressed with ids that
//! satisfy the modelled patterns so the existence check is what refuses, and with ids
//! of several forms — minted-looking, shortest the pattern admits, and one carrying
//! every character class — so a message built from the request would show up whatever
//! the request said.
//!
//! That span is not a claim this file makes about itself: it is held against the
//! handlers by [`the_table_covers_every_operation_that_can_answer_not_found`], which
//! reads the operation files of this crate and fails on a handler answering this
//! refusal that no row drives, as well as on a row naming an operation that does not
//! answer it. So an operation implemented later is either driven here or it fails that
//! guard. The one modelled operation with no handler at all is named in
//! `src/ops/SKIPPED_STUBS.md`; nothing else of this crate is absent except the three
//! tagging operations, which do not answer this refusal at all: there an ARN naming no
//! stored resource is answered with the unmodelled code
//! `crate::state::TAGGING_UNRESOLVED_CODE` carries, pinned where that surface is
//! driven (`tests/all/gateway_link_lifecycle.rs`).

use std::collections::HashSet;
use std::sync::Arc;

use bytes::Bytes;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use service_com_amazonaws_rtbfabric_rtbfabric::state::RESOURCE_NOT_FOUND_MESSAGE;
use service_com_amazonaws_rtbfabric_rtbfabric::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region the test signs for.
const REGION: &str = "us-west-2";

/// An ACM certificate ARN inside the modelled `AcmCertificateArn` pattern and its
/// published length bounds (75..256).
const CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-west-2:123456789012:certificate/0123abcd-4567-89ef-0123-456789abcdef";

/// One set of addresses nothing in this emulator holds, each satisfying its member's
/// modelled pattern so the request reaches the existence check rather than the
/// boundary validator.
struct Unknown {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// `GatewayId`: pattern `^rtb-gw-[a-z0-9-]{1,25}$`, length 8..32.
    gateway_id: &'static str,
    /// `LinkId`: pattern `^link-[a-z0-9-]{1,25}$`, length 6..30.
    link_id: &'static str,
    /// `RuleId`: pattern `^rule-[a-z0-9-]{1,25}$`, length 6..30.
    rule_id: &'static str,
    /// `ModuleId`: pattern `^module-[a-zA-Z0-9]{1,25}$`. A module is a catalog entry
    /// rather than a record a create mints, so these name no published module.
    module_id: &'static str,
    /// `SemanticVersion`: pattern `^(0|[1-9]\d{0,9})\.(0|[1-9]\d{0,9})\.(0|[1-9]\d{0,9})$`,
    /// length ..64.
    version: &'static str,
}

/// Addresses no create ever minted and no catalog holds, in several forms: ids of the
/// shape a mint hands out, the shortest the patterns admit, and ones carrying every
/// character class they allow. Every member's pattern is the one
/// `smithy_query(query="shape", shape="GatewayId,LinkId,RuleId,ModuleId,SemanticVersion")`
/// states.
const UNKNOWN_IDS: &[Unknown] = &[
    Unknown {
        case: "ids of the minted shape",
        gateway_id: "rtb-gw-0123456789abcdef01",
        link_id: "link-0123456789abcdef01",
        rule_id: "rule-0123456789abcdef01",
        module_id: "module-0123456789abcdef01",
        version: "1.0.0",
    },
    Unknown {
        case: "the shortest ids the patterns admit",
        gateway_id: "rtb-gw-a",
        link_id: "link-a",
        rule_id: "rule-a",
        module_id: "module-a",
        version: "0.0.0",
    },
    Unknown {
        case: "every character class the patterns admit",
        gateway_id: "rtb-gw-a9-z",
        link_id: "link-a9-z",
        rule_id: "rule-a9-z",
        module_id: "module-aZ9",
        version: "9999999999.9999999999.9999999999",
    },
];

fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or_default().to_string()
}

/// The one emulated service, behind the same `MultiServiceRouter` the production
/// router assembles.
struct Fabric {
    router: MultiServiceRouter,
}

impl Fabric {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one restJson1 request and return `(status, wire error code, body)`.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, String, Value) {
        let bytes = match body {
            Some(body) => Bytes::from(serde_json::to_vec(&body).expect("serialize the body")),
            None => Bytes::new(),
        };
        let request = ::http::Request::builder()
            .method(method)
            .uri(format!("https://rtbfabric.{REGION}.amazonaws.com{path}"))
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/rtbfabric/aws4_request, \
                     SignedHeaders=host, Signature=00"
                ),
            )
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, code, body)
    }
}

/// `LinkLogSettings` with its one required member, as
/// `smithy_query(query="shape", shape="LinkLogSettings")` declares it.
fn log_settings() -> Value {
    json!({ "applicationLogs": { "sampling": { "errorLog": 100.0, "filterLog": 0.0 } } })
}

/// A `ModuleConfigurationList` entry with the one member `ModuleConfiguration`
/// requires, as `smithy_query(query="shape", shape="ModuleConfiguration")` declares
/// it: `name` (pattern `^[A-Za-z0-9 -]+$`) required, `version` optional (pattern
/// `^[a-z0-9-]{1,25}$`).
fn modules() -> Value {
    json!([{ "name": "Bid Enrichment", "version": "v1-0" }])
}

/// Every implemented call of this service that can answer not-found, for one set of
/// addresses nothing minted and no catalog holds: the operation's name, its method,
/// its path and its body.
fn calls(ids: &Unknown) -> Vec<(String, &'static str, String, Option<Value>)> {
    let Unknown {
        gateway_id,
        link_id,
        rule_id,
        module_id,
        version,
        ..
    } = *ids;
    let certificate = format!(
        "/responder-gateway/{gateway_id}/certificate?acmCertificateArn={}",
        utf8_percent_encode(CERTIFICATE_ARN, NON_ALPHANUMERIC)
    );
    vec![
        (
            "GetRequesterGateway".to_string(),
            "GET",
            format!("/requester-gateway/{gateway_id}"),
            None,
        ),
        (
            "DeleteRequesterGateway".to_string(),
            "DELETE",
            format!("/requester-gateway/{gateway_id}"),
            None,
        ),
        (
            "GetResponderGateway".to_string(),
            "GET",
            format!("/responder-gateway/{gateway_id}"),
            None,
        ),
        (
            "DeleteResponderGateway".to_string(),
            "DELETE",
            format!("/responder-gateway/{gateway_id}"),
            None,
        ),
        (
            "GetLink".to_string(),
            "GET",
            format!("/gateway/{gateway_id}/link/{link_id}"),
            None,
        ),
        (
            "DeleteLink".to_string(),
            "DELETE",
            format!("/gateway/{gateway_id}/link/{link_id}"),
            None,
        ),
        (
            "RejectLink".to_string(),
            "POST",
            format!("/gateway/{gateway_id}/link/{link_id}/reject"),
            None,
        ),
        (
            "AcceptLink".to_string(),
            "POST",
            format!("/gateway/{gateway_id}/link/{link_id}/accept"),
            Some(json!({ "logSettings": log_settings() })),
        ),
        (
            "CreateLink".to_string(),
            "POST",
            format!("/gateway/{gateway_id}/create-link"),
            Some(json!({ "peerGatewayId": gateway_id, "logSettings": log_settings() })),
        ),
        (
            "GetLinkRoutingRule".to_string(),
            "GET",
            format!("/responder-gateway/{gateway_id}/link/{link_id}/routing-rule/{rule_id}"),
            None,
        ),
        (
            "CreateLinkRoutingRule".to_string(),
            "POST",
            format!("/responder-gateway/{gateway_id}/link/{link_id}/routing-rule"),
            Some(json!({
                "clientToken": "token-rule",
                "priority": 1,
                "conditions": { "pathPrefix": "/bid" },
            })),
        ),
        (
            "AssociateCertificate".to_string(),
            "POST",
            format!("/responder-gateway/{gateway_id}/certificate"),
            Some(json!({ "acmCertificateArn": CERTIFICATE_ARN, "clientToken": "token-certificate" })),
        ),
        (
            "GetCertificateAssociation".to_string(),
            "GET",
            certificate.clone(),
            None,
        ),
        ("DisassociateCertificate".to_string(), "DELETE", certificate, None),
        (
            "DeleteLinkRoutingRule".to_string(),
            "DELETE",
            format!("/responder-gateway/{gateway_id}/link/{link_id}/routing-rule/{rule_id}"),
            None,
        ),
        (
            "ListLinks".to_string(),
            "GET",
            format!("/gateway/{gateway_id}/links/"),
            None,
        ),
        (
            "UpdateLink".to_string(),
            "PATCH",
            format!("/gateway/{gateway_id}/link/{link_id}"),
            Some(json!({ "logSettings": log_settings(), "timeoutInMillis": 250 })),
        ),
        (
            "UpdateLinkModuleFlow".to_string(),
            "POST",
            format!("/gateway/{gateway_id}/link/{link_id}/module-flow"),
            Some(json!({ "clientToken": "token-module-flow", "modules": modules() })),
        ),
        (
            "UpdateRequesterGateway".to_string(),
            "POST",
            format!("/requester-gateway/{gateway_id}/update"),
            Some(json!({ "clientToken": "token-requester-update", "description": "a updated gateway" })),
        ),
        (
            "UpdateResponderGateway".to_string(),
            "POST",
            format!("/responder-gateway/{gateway_id}/update"),
            Some(json!({
                "clientToken": "token-responder-update",
                "port": 443,
                "protocol": "HTTPS",
            })),
        ),
        // The two external-link surfaces: an outbound link is opened from a
        // requester gateway, an inbound link arrives at a responder gateway, and
        // either pair naming nothing the store holds is this same refusal.
        (
            "CreateOutboundExternalLink".to_string(),
            "POST",
            format!("/requester-gateway/{gateway_id}/outbound-external-link"),
            Some(json!({
                "clientToken": "token-outbound-external-link",
                "publicEndpoint": "https://bidder.example.com/rtb",
                "logSettings": log_settings(),
            })),
        ),
        (
            "GetOutboundExternalLink".to_string(),
            "GET",
            format!("/requester-gateway/{gateway_id}/outbound-external-link/{link_id}"),
            None,
        ),
        (
            "DeleteOutboundExternalLink".to_string(),
            "DELETE",
            format!("/requester-gateway/{gateway_id}/outbound-external-link/{link_id}"),
            None,
        ),
        (
            "CreateInboundExternalLink".to_string(),
            "POST",
            format!("/responder-gateway/{gateway_id}/inbound-external-link"),
            Some(json!({
                "clientToken": "token-inbound-external-link",
                "logSettings": log_settings(),
            })),
        ),
        (
            "GetInboundExternalLink".to_string(),
            "GET",
            format!("/responder-gateway/{gateway_id}/inbound-external-link/{link_id}"),
            None,
        ),
        (
            "DeleteInboundExternalLink".to_string(),
            "DELETE",
            format!("/responder-gateway/{gateway_id}/inbound-external-link/{link_id}"),
            None,
        ),
        // The flow configuration of a link, and the rest of the routing-rule and
        // certificate surfaces: an update and the listings, each addressed to a
        // resource the store does not hold.
        (
            "PutLinkFlows".to_string(),
            "PUT",
            format!("/gateway/{gateway_id}/link/{link_id}/flows"),
            // `flows` is required and `FlowList` holds at most one entry; the empty
            // list the member documents as removing every flow states a request the
            // schema layer accepts, so the existence check is what refuses.
            Some(json!({ "lockToken": "lock-token-0", "flows": [] })),
        ),
        (
            "UpdateLinkRoutingRule".to_string(),
            "PUT",
            format!("/responder-gateway/{gateway_id}/link/{link_id}/routing-rule/{rule_id}"),
            Some(json!({
                "clientToken": "token-rule-update",
                "priority": 1,
                "conditions": { "pathPrefix": "/bid" },
            })),
        ),
        (
            "ListLinkRoutingRules".to_string(),
            "GET",
            format!("/responder-gateway/{gateway_id}/link/{link_id}/routing-rules"),
            None,
        ),
        (
            "ListCertificateAssociations".to_string(),
            "GET",
            format!("/responder-gateway/{gateway_id}/certificates"),
            None,
        ),
        // The ledger of changes accepted on one gateway: a gateway the store never
        // held has no ledger to report, rather than an empty one.
        (
            "ListUpdates".to_string(),
            "GET",
            format!("/gateway/{gateway_id}/updates"),
            None,
        ),
        // The module catalog, which is read rather than stored: a module id nothing
        // published, one of its versions and that module's version listing are this
        // same refusal.
        (
            "GetAvailableModule".to_string(),
            "GET",
            format!("/available-modules/{module_id}"),
            None,
        ),
        (
            "GetAvailableModuleVersion".to_string(),
            "GET",
            format!("/available-modules/{module_id}/versions/{version}"),
            None,
        ),
        (
            "ListAvailableModuleVersions".to_string(),
            "GET",
            format!("/available-modules/{module_id}/versions"),
            None,
        ),
    ]
}

/// The name the table's rows are read against: the operation one handler file serves,
/// as its `impl Operation` declares it.
fn operation_served_by(source: &str, file: &str) -> String {
    let marker = "const NAME: &'static str = \"";
    let at = source.find(marker).unwrap_or_else(|| {
        panic!("case {file:?}: expected the handler to declare the operation it serves")
    });
    let rest = &source[at + marker.len()..];
    let end = rest.find('"').unwrap_or_else(|| {
        panic!("case {file:?}: expected the declared operation name to be a closed string")
    });
    rest[..end].to_string()
}

/// Every operation of this crate that can answer not-found, read off the handlers
/// themselves rather than from a second list beside the table that would go stale as
/// soon as one is added: a handler that constructs this service's modelled
/// `ResourceNotFoundException` can answer not-found, and the operation it answers for
/// is the one its `impl Operation` names.
///
/// This enumeration happens in the test binary only, over this crate's own sources at
/// the directory the compiler recorded for it: no served request reaches it, nothing
/// here is derived from caller input, and nothing is written.
fn operations_that_can_answer_not_found() -> Vec<String> {
    // The construction site as every handler of this crate writes it. The variant's
    // DECLARATION in an operation's error enum names no enum, so it is not a match,
    // and neither is a surface that refuses with another code.
    const CONSTRUCTED: &str = "ErrorModeled::ResourceNotFoundException(";

    let handlers = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops");
    let mut answering: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&handlers).expect("read this crate's operation directory") {
        let path = entry.expect("read one entry of this crate's operation directory").path();
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("rs") {
            continue;
        }
        let file = path
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            .unwrap_or_default()
            .to_string();
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("case {file:?}: read the handler: {error}"));
        if !source.contains(CONSTRUCTED) {
            continue;
        }
        answering.push(operation_served_by(&source, &file));
    }
    answering.sort();
    answering
}

/// The operations the table drives, one row each.
fn table() -> HashSet<String> {
    calls(&UNKNOWN_IDS[0])
        .into_iter()
        .map(|(operation, _, _, _)| operation)
        .collect()
}

#[test]
fn the_table_names_each_operation_once() {
    // A row added twice would hide an operation the table forgot behind a
    // misleading count, so the table's names are distinct.
    let mut seen: HashSet<String> = HashSet::new();
    for (operation, _, _, _) in calls(&UNKNOWN_IDS[0]) {
        assert!(
            seen.insert(operation.clone()),
            "case {operation:?}: expected each operation once in the table, got it twice"
        );
    }
}

#[test]
fn the_table_covers_every_operation_that_can_answer_not_found() {
    // The guard the table's claim rests on: distinct rows say nothing about a row
    // that was never written, so the set the table drives is held against the set the
    // handlers can answer with. A handler implemented later that answers this refusal
    // and is driven by no row fails here.
    let driven = table();
    let answering = operations_that_can_answer_not_found();
    assert!(
        !answering.is_empty(),
        "expected the handlers of this crate to be readable and to answer this refusal, got none"
    );

    let undriven: Vec<&str> = answering
        .iter()
        .map(String::as_str)
        .filter(|operation| !driven.contains(*operation))
        .collect();
    assert!(
        undriven.is_empty(),
        "case \"the table spans every handler that answers not-found\": expected no such operation \
         absent from the table, got {undriven:?}"
    );

    let answering: HashSet<&str> = answering.iter().map(String::as_str).collect();
    let mut unanswered: Vec<&str> = driven
        .iter()
        .map(String::as_str)
        .filter(|operation| !answering.contains(*operation))
        .collect();
    unanswered.sort_unstable();
    assert!(
        unanswered.is_empty(),
        "case \"every row names a handler that answers not-found\": expected no row naming another \
         operation, got {unanswered:?}"
    );
}

#[tokio::test]
async fn every_not_found_refusal_of_this_service_states_the_same_fixed_message() {
    for ids in UNKNOWN_IDS {
        // A fresh store per row, so nothing an earlier call created can resolve one
        // of these ids.
        let fabric = Fabric::new();

        for (operation, method, path, body) in calls(ids) {
            let case = format!("{}: {operation}", ids.case);
            let (status, code, answered) = fabric.send(method, &path, body).await;

            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404, got {status} {answered:?}"
            );
            assert_eq!(
                code, "ResourceNotFoundException",
                "case {case:?}: expected ResourceNotFoundException, got {code:?}"
            );
            let message = text(&answered, "message");
            assert_eq!(
                message, RESOURCE_NOT_FOUND_MESSAGE,
                "case {case:?}: expected {RESOURCE_NOT_FOUND_MESSAGE:?}, got {message:?}"
            );
            // Nothing the request carried is in the refusal: not an id, not a
            // version, not an ARN.
            for value in [
                ids.gateway_id,
                ids.link_id,
                ids.rule_id,
                ids.module_id,
                ids.version,
                CERTIFICATE_ARN,
            ] {
                assert!(
                    !message.contains(value),
                    "case {case:?}: expected the refusal to name nothing from the request, got {message:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_resource_that_exists_is_not_answered_with_the_not_found_message() {
    // The counterpart of the rule: the fixed message is the answer to a resource the
    // store does not hold, so a stored one is still served.
    let fabric = Fabric::new();
    let (status, _, created) = fabric
        .send(
            "POST",
            "/requester-gateway",
            Some(json!({
                "vpcId": "vpc-0123456789abcdef0",
                "subnetIds": ["subnet-0123456789abcdef0"],
                "securityGroupIds": ["sg-0123456789abcdef0"],
                "clientToken": "token-requester",
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected CreateRequesterGateway to answer 200, got {status} {created:?}"
    );
    let gateway_id = text(&created, "gatewayId");

    let (status, _, read) = fabric
        .send("GET", &format!("/requester-gateway/{gateway_id}"), None)
        .await;
    assert_eq!(
        status, 200,
        "expected the stored gateway to be readable, got {status} {read:?}"
    );
    assert_eq!(
        text(&read, "gatewayId"),
        gateway_id,
        "expected the stored gateway's id {gateway_id:?}, got {:?}",
        read["gatewayId"]
    );
}
