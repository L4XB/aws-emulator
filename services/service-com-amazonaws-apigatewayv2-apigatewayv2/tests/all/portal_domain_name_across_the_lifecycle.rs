// SPDX-License-Identifier: CC0-1.0

//! What `endpointConfiguration.portalDefaultDomainName` carries on the READ and UPDATE views of
//! a portal at every STAGE of that portal's life — before anything is built for it, while a
//! preview and a publish are being built, once each has settled, after the publication has been
//! taken down, and on the tombstone a deleted portal keeps reading back as.
//!
//! The rule, one level above the recorded cases that filed the issue (a `GetPortal` and an
//! `UpdatePortal` whose member was asserted by SHAPE rather than by value):
//!
//! > A member a service GENERATES and types as a DOMAIN NAME carries a host NAME — dot-separated
//! > labels of letters, digits and hyphens, each at most the octets RFC 1035 allows, with no
//! > scheme, userinfo, path or port in it, and not an address literal
//! > (`crate::portal_lifecycle::assert_announced_default_domain`, the tree's one reading of that
//! > for this member). Here the member is
//! > `EndpointConfigurationResponse$PortalDefaultDomainName`, "the portal default domain name.
//! > This domain name is generated and managed by API Gateway", `@required` and typed
//! > `__stringMin3Max256`
//! > (`smithy_query(query="shape",shape="EndpointConfigurationResponse")`). It is minted ONCE
//! > from the portal's own identity and is therefore a fact of the RECORD: no view of the portal
//! > substitutes the authority the reading call reached this emulator at, and no work the service
//! > carries out on the portal afterwards — a preview, a publish, a take-down, a delete — moves
//! > it.
//!
//! What this suite spans, and what the siblings span: the STAGE of the portal's life a view is
//! taken at is the dimension asserted here, because a value "generated and managed" by the
//! service has to be invariant under every build the service performs on the resource afterwards.
//! That the generated name is one this service ANSWERS for is
//! `portal_read_and_update_publish_a_domain_name`'s and `portal_default_domain_is_claimed`'s
//! subject, the address with a port that the URL-typed members carry is
//! `portal_default_domain_is_dialable`'s, and the endpoints and Regions a create resolves the
//! name through are `portal_default_domain_name_is_generated`'s. The checks themselves are the
//! shared ones in `portal_lifecycle`, so this suite states no second reading of the member's
//! form.
//!
//! The rows span what the rule generalises over besides that stage: the endpoint the calls reach
//! this emulator at (a loopback literal with a port, one of AWS's own hosts, the loopback NAME
//! with a port), the Region the calls are signed for (one carrying a digit among its labels) and
//! the `EndpointConfigurationRequest` alternative the portal is created with (API Gateway's
//! default domain, and a domain the account brought with its certificate).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    PREVIEW_STATUS_PREVIEW_READY, PUBLISH_STATUS_DELETED, PUBLISH_STATUS_DISABLED,
    PUBLISH_STATUS_PUBLISHED,
};

use crate::api_lifecycle::{as_str, call_at_host, emulator};
use crate::portal_lifecycle::{
    assert_announced_default_domain, assert_generated_domain_name, brought_domain_in,
    default_domain_name, portal_content,
};

/// How long a reading loop may keep looking for the condition it waits for before the case
/// gives up. Generous on purpose: it is no budget any case tests — only the condition is
/// asserted on, so neither a fast nor a loaded host changes what a case observes.
const CONDITION_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// One row: where the calls are addressed, the Region they are signed for, and the domain
/// configuration the create names.
struct Row {
    case: &'static str,
    host: &'static str,
    region: &'static str,
    endpoint_configuration: fn(&str) -> Value,
}

/// API Gateway's own generated domain: the alternative that brings nothing.
fn default_domain(_region: &str) -> Value {
    json!({ "none": {} })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the recorded cases: a portal read and patched through the emulator's \
                   loopback endpoint",
            host: "127.0.0.1:41343",
            region: "us-west-2",
            endpoint_configuration: default_domain,
        },
        Row {
            case: "a client that resolves AWS's own hosts, in a Region carrying a digit, with \
                   a domain the account brought",
            host: "apigateway.ap-southeast-4.amazonaws.com",
            region: "ap-southeast-4",
            endpoint_configuration: brought_domain_in,
        },
        Row {
            case: "the loopback NAME with a port",
            host: "localhost:9297",
            region: "eu-west-1",
            endpoint_configuration: default_domain,
        },
    ]
}

/// Assert one view's body reports `expected` as the portal's generated default domain name, in
/// the form the shared check holds every reader of the member to: the value is the record's, so
/// every view reports that one name whatever stage the portal is at.
fn assert_view_reports(case: &str, view: &str, body: &Value, portal_id: &str, expected: &str) {
    let labelled = format!("{case}: {view}");
    let name = default_domain_name(&labelled, body);
    assert_announced_default_domain(&labelled, &name, portal_id);
    assert_eq!(
        name, expected,
        "case {case:?}: {view} must report the name generated for the portal, got {name:?} \
         beside {expected:?} in {body}"
    );
}

/// Create one portal of `row` and answer `(its id, the created body)`.
async fn portal_of_row(emulator: &MultiServiceRouter, row: &Row) -> (String, Value) {
    let case = row.case;
    let (status, created) = call_at_host(
        emulator,
        row.host,
        row.region,
        "POST",
        "/v2/portals",
        Some(json!({
            "authorization": { "none": {} },
            "endpointConfiguration": (row.endpoint_configuration)(row.region),
            "portalContent": portal_content("Lifecycle Domain Portal")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreatePortal, got {status} {created}"
    );
    (as_str(&created, "portalId"), created)
}

/// `GetPortal` through this row's endpoint, which must answer 200 for a portal that reads back.
async fn get_portal(emulator: &MultiServiceRouter, row: &Row, portal_id: &str) -> Value {
    let (status, body) = call_at_host(
        emulator,
        row.host,
        row.region,
        "GET",
        &format!("/v2/portals/{portal_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200 from GetPortal, got {status} {body}",
        row.case
    );
    body
}

/// `UpdatePortal` with `patch`, which must answer 200 and report the portal as it now stands.
async fn update_portal(
    emulator: &MultiServiceRouter,
    row: &Row,
    portal_id: &str,
    patch: Value,
) -> Value {
    let (status, body) = call_at_host(
        emulator,
        row.host,
        row.region,
        "PATCH",
        &format!("/v2/portals/{portal_id}"),
        Some(patch),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: expected 200 from UpdatePortal, got {status} {body}",
        row.case
    );
    body
}

/// Start one server-managed build on the portal and assert it was accepted with the status its
/// model declares.
async fn start_build(
    emulator: &MultiServiceRouter,
    row: &Row,
    method: &str,
    uri: &str,
    body: Option<Value>,
    accepted: u16,
) {
    let (status, answered) = call_at_host(emulator, row.host, row.region, method, uri, body).await;
    assert_eq!(
        status, accepted,
        "case {:?}: expected {accepted} from {method} {uri}, got {status} {answered}",
        row.case
    );
}

/// The `publishStatus` a portal body reports.
fn publish_status(case: &str, body: &Value) -> String {
    let status = as_str(body, "publishStatus");
    assert!(
        !status.is_empty(),
        "case {case:?}: expected a publishStatus, got {body}"
    );
    status
}

/// The `preview.previewStatus` a portal body reports, or the empty string while nothing has
/// been previewed.
fn preview_status(body: &Value) -> String {
    body.get("preview")
        .map(|preview| as_str(preview, "previewStatus"))
        .unwrap_or_default()
}

/// Read the portal until `settled` holds of the reading, asserting on EVERY reading that the
/// read view reports `expected` — so a stage the clock passes through (a build still in flight)
/// is held to the rule as well as the one it settles in.
///
/// The wait is for the CONDITION, never for a fixed time; between readings the task sleeps
/// briefly, so a wait costs little while the transition the clock owes comes due.
async fn read_until(
    emulator: &MultiServiceRouter,
    row: &Row,
    portal_id: &str,
    expected: &str,
    what: &str,
    settled: impl Fn(&Value) -> bool,
) -> Value {
    let case = row.case;
    let deadline = std::time::Instant::now() + CONDITION_DEADLINE;
    loop {
        let body = get_portal(emulator, row, portal_id).await;
        assert_view_reports(
            case,
            &format!("GetPortal while {what}"),
            &body,
            portal_id,
            expected,
        );
        if settled(&body) {
            return body;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the portal never reported {what}, last read {body}"
        );
        look_again().await;
    }
}

/// How long a reading loop waits before looking again: short enough that the loop observes the
/// stages the clock passes through, long enough that waiting for a condition is not a tight
/// request loop. No case asserts on it — the condition is what every case asserts on.
async fn look_again() {
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
}

/// RULE: the generated default domain name a portal publishes is a DOMAIN NAME and a fact of the
/// record — the read and update views report that one name at every stage of the portal's life,
/// including while the service is building a preview or a publication and on the tombstone a
/// deleted portal reads back as.
#[tokio::test]
async fn every_stage_of_a_portal_publishes_the_generated_domain_name() {
    for row in rows() {
        let case = row.case;
        let emulator = emulator();
        let (portal_id, created) = portal_of_row(&emulator, &row).await;
        let published = default_domain_name(&format!("{case}: CreatePortal"), &created);
        // The whole value, Region included: this row knows which Region the portal was created
        // in, so the name is asserted as the one generated from the portal's own identity.
        assert_generated_domain_name(case, &published, &portal_id, row.region);
        assert_announced_default_domain(case, &published, &portal_id);
        assert_ne!(
            published, row.host,
            "case {case:?}: the endpoint this emulator is reached at is not the portal's own \
             generated name, got {published:?}"
        );

        // Stage 1: nothing has been built for the portal yet.
        let read = get_portal(&emulator, &row, &portal_id).await;
        assert_view_reports(
            case,
            "GetPortal on a fresh portal",
            &read,
            &portal_id,
            &published,
        );
        let patched = update_portal(
            &emulator,
            &row,
            &portal_id,
            json!({ "portalContent": portal_content("Lifecycle Domain Portal, renamed") }),
        )
        .await;
        assert_view_reports(
            case,
            "UpdatePortal on a fresh portal",
            &patched,
            &portal_id,
            &published,
        );

        // Stage 2: a preview the service is building, then the preview it built. A preview
        // leaves the publication alone, so the update view is reachable throughout.
        start_build(
            &emulator,
            &row,
            "POST",
            &format!("/v2/portals/{portal_id}/preview"),
            Some(json!({})),
            202,
        )
        .await;
        let previewing = update_portal(
            &emulator,
            &row,
            &portal_id,
            json!({ "portalContent": portal_content("Previewed Lifecycle Portal") }),
        )
        .await;
        assert_view_reports(
            case,
            "UpdatePortal while a preview is being built",
            &previewing,
            &portal_id,
            &published,
        );
        read_until(
            &emulator,
            &row,
            &portal_id,
            &published,
            "a preview that is ready",
            |body| preview_status(body) == PREVIEW_STATUS_PREVIEW_READY,
        )
        .await;

        // Stage 3: a publication the service is building, then the publication it built. The
        // update view is refused 409 while the publication moves — which is `portal_update`'s
        // subject — so it is taken once the publish has settled.
        start_build(
            &emulator,
            &row,
            "POST",
            &format!("/v2/portals/{portal_id}/publish"),
            Some(json!({ "description": "the lifecycle publish" })),
            202,
        )
        .await;
        let settled = read_until(
            &emulator,
            &row,
            &portal_id,
            &published,
            "a settled publication",
            |body| publish_status(case, body) == PUBLISH_STATUS_PUBLISHED,
        )
        .await;
        assert_view_reports(
            case,
            "GetPortal on a published portal",
            &settled,
            &portal_id,
            &published,
        );
        let patched = update_portal(
            &emulator,
            &row,
            &portal_id,
            json!({ "endpointConfiguration": brought_domain_in(row.region) }),
        )
        .await;
        assert_view_reports(
            case,
            "UpdatePortal on a published portal",
            &patched,
            &portal_id,
            &published,
        );

        // Stage 4: the publication taken down, which changes what the portal SERVES and not
        // the name generated for it.
        start_build(
            &emulator,
            &row,
            "DELETE",
            &format!("/v2/portals/{portal_id}/publish"),
            None,
            204,
        )
        .await;
        read_until(
            &emulator,
            &row,
            &portal_id,
            &published,
            "a publication taken down",
            |body| publish_status(case, body) == PUBLISH_STATUS_DISABLED,
        )
        .await;
        let patched = update_portal(
            &emulator,
            &row,
            &portal_id,
            json!({ "endpointConfiguration": { "none": {} } }),
        )
        .await;
        assert_view_reports(
            case,
            "UpdatePortal on a portal publishing nothing",
            &patched,
            &portal_id,
            &published,
        );

        // Stage 5: the tombstone a deleted portal reads back as, until the removal the service
        // owes comes due — the body a client confirms the deletion by, so it carries the same
        // generated name.
        start_build(
            &emulator,
            &row,
            "DELETE",
            &format!("/v2/portals/{portal_id}"),
            None,
            204,
        )
        .await;
        let deadline = std::time::Instant::now() + CONDITION_DEADLINE;
        loop {
            let (status, body) = call_at_host(
                &emulator,
                row.host,
                row.region,
                "GET",
                &format!("/v2/portals/{portal_id}"),
                None,
            )
            .await;
            if status == 404 {
                break;
            }
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 or 404 from GetPortal after the delete, got \
                 {status} {body}"
            );
            assert_eq!(
                publish_status(case, &body),
                PUBLISH_STATUS_DELETED,
                "case {case:?}: expected the deleted portal to read back as \
                 {PUBLISH_STATUS_DELETED}, got {body}"
            );
            assert_view_reports(
                case,
                "GetPortal on the deleted portal",
                &body,
                &portal_id,
                &published,
            );
            assert!(
                std::time::Instant::now() < deadline,
                "case {case:?}: the deleted portal never stopped reading back, last read {body}"
            );
            look_again().await;
        }
    }
}
