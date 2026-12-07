// SPDX-License-Identifier: CC0-1.0

//! `DeleteGateway` against a gateway in EVERY status a gateway can report.
//!
//! RULE: a gateway serves a call on its own lifecycle only from a status it has SETTLED in.
//! `GatewayStatus` is `CREATING | UPDATING | UPDATE_UNSUCCESSFUL | DELETING | READY | FAILED`
//! (`smithy_query(query="shape",shape="GatewayStatus")`, re-exported as
//! `GATEWAY_STATUS_VALUES`): `READY`, `FAILED` and `UPDATE_UNSUCCESSFUL` are where a gateway
//! comes to rest, while `CREATING` and `UPDATING` are transitions the clock still owes it and
//! `DELETING` is the removal an accepted deletion owes.
//!
//! So a `DeleteGateway` that arrives while a transition is still owed is REFUSED `400`
//! `ValidationException` — with the `x-amzn-errortype` header restJson1 carries the error code
//! in — naming this operation and the status it found, and the gateway is left alone to finish
//! and is still readable afterwards; once it settles the identical call is accepted (`202`,
//! `DELETING`) and the clock removes the record. A gateway at rest serves the delete straight
//! away, whether it settled ready or into a failure it cannot leave, and a repeat of a
//! deletion already accepted reports that same gateway without re-arming the removal
//! (`DeleteGateway` is `@idempotent`).
//!
//! The rows differ along the status the gateway is in when the delete arrives — the whole of
//! `GatewayStatus`, which is what the rule generalises over — and
//! [`the_rows_span_every_status_a_gateway_can_report`] pins that the two tables between them
//! cover every value the enum declares.
//!
//! The other thing that conflicts with the deletion is a dependent the caller has to remove
//! first — a target still attached, pinned in `tests/all/gateway_dependent_children.rs`.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::GATEWAY_STATUS_VALUES;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::state;

use crate::gateway_transient_window::{
    authorization, create_gateway, gateway_body, gateway_record, get_gateway, hold_transient,
    router, send, settle_now, text, update_body,
};

/// This service's store, as the engine hands it out.
type Store = state::ComAmazonawsBedrockagentcorecontrolAmazonbedrockagentcorecontrolState;

/// How long a poll loop looks for a clock-owed change before giving up, and how long it pauses
/// between two looks. Generous: the loop finishes as soon as the change is due, and the
/// deadline only catches one that never comes.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(5);

/// The whole sentence a read of a gateway that is not there answers with.
const GATEWAY_NOT_FOUND: &str = "Failed to retrieve gateway because it doesn't exist. Retry the \
                                 request with a different resource identifier.";

/// The `GatewayStatus` values a gateway is still owed a transition OUT of, each with the way
/// the refusal's sentence spells it: a gateway reporting one of these is mid-flight, so the
/// delete waits.
const STATUSES_THAT_REFUSE: [(&str, &str); 2] = [("CREATING", "Creating"), ("UPDATING", "Updating")];

/// The `GatewayStatus` values a gateway has come to REST in: the delete is served from each of
/// them.
const STATUSES_THAT_SERVE: [&str; 3] = ["READY", "FAILED", "UPDATE_UNSUCCESSFUL"];

/// The status an accepted deletion itself leaves behind, which the `@idempotent` repeat is
/// answered from.
const STATUS_WHILE_DELETING: &str = "DELETING";

/// One answer, with the header restJson1 puts the error code in.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

/// `DELETE /gateways/{gatewayIdentifier}/`, keeping the response headers the refusal is also
/// judged on.
async fn delete_gateway(router: &MultiServiceRouter, id: &str) -> Answer {
    let request = http::Request::builder()
        .method("DELETE")
        .uri(format!("/gateways/{id}/"))
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .body(Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Answer {
        status: response.status().as_u16(),
        error_type,
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

/// The error code `restJson1` puts in the body's `__type`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

/// How this service words the refusal of an operation on a gateway whose status cannot serve
/// it: the asking operation and the status it found, spelled as prose.
fn status_conflict(operation: &str, status_in_prose: &str) -> String {
    format!(
        "{operation} operation can't be performed on gateway when it is in {status_in_prose} \
         state. Retry the request when the gateway is in a valid state."
    )
}

/// Put the gateway in a status at REST that no request of this service drives it into
/// (`FAILED`, `UPDATE_UNSUCCESSFUL`), by writing the two status fields the service itself
/// stores and leaving the due instant behind, so the status under test is the settled one.
fn force_terminal_status(engine: &Arc<engine::InMemoryEngine>, id: &str, status: &str) {
    let store = engine.state::<Store>();
    let mut store = store.lock();
    let gateway = store
        .gateways
        .get_mut(id)
        .unwrap_or_else(|| panic!("the store holds the gateway {id:?} this test created"));
    gateway.transient_status = status.to_string();
    gateway.settled_status = status.to_string();
    gateway.settles_at = SystemTime::now() - Duration::from_millis(1);
}

/// Read the gateway until it reports `wanted`: the transitions are the clock's, so the wait
/// looks for that CONDITION and not for a span to pass.
async fn await_status(router: &MultiServiceRouter, id: &str, wanted: &str, case: &str) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let (status, body) = get_gateway(router, id).await;
        if text(&body, "status") == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the gateway must report {wanted} on the clock, last read {status} \
             ({body})"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// Read the gateway until it is gone, and answer that last read.
async fn await_gone(router: &MultiServiceRouter, id: &str, case: &str) -> (u16, Value) {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let answer = get_gateway(router, id).await;
        if answer.0 == 404 {
            return answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the removal the delete owes must come due, last read {} ({})",
            answer.0,
            answer.1
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// How the gateway under test is brought into the status its row is about.
#[derive(Debug, Clone, Copy)]
enum Setup {
    /// The transient status the create itself leaves behind, held where the service's own due
    /// instant puts it.
    HeldCreate,
    /// An update accepted on a settled gateway, its transient status held.
    HeldUpdate,
    /// Settled on the clock, by polling for the status the create owes.
    Settled,
    /// A status at rest no operation drives, written into the stored record.
    Terminal,
    /// A deletion already accepted: the row is the `@idempotent` repeat.
    Deleted,
}

/// Create the gateway this row is about, bring it into `status` the way `setup` says, and hand
/// back its `gatewayId`.
async fn gateway_in(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    status: &str,
    setup: Setup,
    case: &str,
) -> String {
    let (code, created) = create_gateway(router, &gateway_body(name, "AWS_IAM", None)).await;
    assert_eq!(
        code, 202,
        "case {case:?}: the gateway under test must be created, got {code} ({created})"
    );
    let id = text(&created, "gatewayId");

    match setup {
        Setup::HeldCreate => hold_transient(engine, &id),
        Setup::Settled => await_status(router, &id, "READY", case).await,
        Setup::HeldUpdate => {
            await_status(router, &id, "READY", case).await;
            let (code, updated) =
                send(router, "PUT", &format!("/gateways/{id}/"), Some(&update_body(name))).await;
            assert_eq!(
                code, 202,
                "case {case:?}: the update that leaves it UPDATING must be accepted, got {code} \
                 ({updated})"
            );
            hold_transient(engine, &id);
        }
        Setup::Terminal => force_terminal_status(engine, &id, status),
        Setup::Deleted => {
            await_status(router, &id, "READY", case).await;
            let accepted = delete_gateway(router, &id).await;
            assert_eq!(
                accepted.status, 202,
                "case {case:?}: the first delete must be accepted, got {} ({})",
                accepted.status, accepted.body
            );
        }
    }

    let (code, read) = get_gateway(router, &id).await;
    assert_eq!(
        (code, text(&read, "status").as_str()),
        (200, status),
        "case {case:?}: the row needs the gateway reporting {status}, got {code} {} ({read})",
        text(&read, "status")
    );
    id
}

/// RULE: while the clock still owes the gateway a transition, the delete of it is refused with
/// the modelled `ValidationException` and the gateway is left alone — and the identical call is
/// accepted once the gateway settles, which is how the client that was refused gets through.
#[tokio::test]
async fn a_delete_is_refused_while_the_clock_still_owes_the_gateway_a_transition() {
    // (the status the gateway reports when the delete arrives, that status as the refusal's
    // sentence spells it, how the row gets there).
    let rows: [(&str, &str, Setup); 2] = [
        (
            STATUSES_THAT_REFUSE[0].0,
            STATUSES_THAT_REFUSE[0].1,
            Setup::HeldCreate,
        ),
        (
            STATUSES_THAT_REFUSE[1].0,
            STATUSES_THAT_REFUSE[1].1,
            Setup::HeldUpdate,
        ),
    ];

    for (index, (status_wanted, status_prose, setup)) in rows.into_iter().enumerate() {
        let case = format!("a delete while the gateway is {status_wanted}");
        let case = case.as_str();
        let (router, engine) = router();
        let name = format!("heldgw{index}");
        let id = gateway_in(&router, &engine, &name, status_wanted, setup, case).await;

        let refused = delete_gateway(&router, &id).await;
        assert_eq!(
            (
                refused.status,
                error_code(&refused.body).as_str(),
                refused.error_type.as_str()
            ),
            (400, "ValidationException", "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {} {} (header {:?}, body \
             {})",
            refused.status,
            error_code(&refused.body),
            refused.error_type,
            refused.body
        );
        let expected = status_conflict("DeleteGateway", status_prose);
        assert_eq!(
            text(&refused.body, "message"),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            text(&refused.body, "message")
        );

        // The refused delete wrote nothing: the gateway is still there, in the status it was
        // in, with no removal owed on it.
        let (code, survived) = get_gateway(&router, &id).await;
        assert_eq!(
            (code, text(&survived, "status").as_str()),
            (200, status_wanted),
            "case {case:?}: the refused delete left the gateway alone, got {code} {} ({survived})",
            text(&survived, "status")
        );
        let armed = gateway_record(&engine, &id).removal_due_at;
        assert!(
            armed.is_none(),
            "case {case:?}: a refused delete owes no removal, got {armed:?}"
        );

        // The remedy the refusal names: once the transition the clock owed comes due, the
        // identical call is accepted and the gateway goes.
        settle_now(&engine, &id);
        await_status(&router, &id, "READY", case).await;
        let accepted = delete_gateway(&router, &id).await;
        assert_eq!(
            (
                accepted.status,
                text(&accepted.body, "gatewayId"),
                text(&accepted.body, "status")
            ),
            (202, id.clone(), STATUS_WHILE_DELETING.to_string()),
            "case {case:?}: the delete of the settled gateway is accepted, got {} ({})",
            accepted.status,
            accepted.body
        );
        let (code, gone) = await_gone(&router, &id, case).await;
        assert_eq!(
            (code, error_code(&gone).as_str(), text(&gone, "message")),
            (
                404,
                "ResourceNotFoundException",
                GATEWAY_NOT_FOUND.to_string()
            ),
            "case {case:?}: once the removal is due every read is the modelled 404, got {code} \
             ({gone})"
        );
    }
}

/// RULE: a gateway that has come to REST serves the delete — whichever status it rests in —
/// and so does one whose deletion is already under way, which the `@idempotent` repeat is
/// answered from without re-arming the removal.
#[tokio::test]
async fn a_delete_is_served_from_every_status_a_gateway_has_settled_in() {
    // (the status the gateway reports when the delete arrives, how the row gets there). The
    // two failure statuses are ones no request of this service drives a gateway into, so their
    // rows write the stored record; `DELETING` is the one an accepted deletion leaves behind.
    let rows: [(&str, Setup); 4] = [
        (STATUSES_THAT_SERVE[0], Setup::Settled),
        (STATUSES_THAT_SERVE[1], Setup::Terminal),
        (STATUSES_THAT_SERVE[2], Setup::Terminal),
        (STATUS_WHILE_DELETING, Setup::Deleted),
    ];

    for (index, (status_wanted, setup)) in rows.into_iter().enumerate() {
        let case = format!("a delete while the gateway is {status_wanted}");
        let case = case.as_str();
        let (router, engine) = router();
        let name = format!("restgw{index}");
        let id = gateway_in(&router, &engine, &name, status_wanted, setup, case).await;

        // The instant the clock owes the gateway's removal at, before this row's delete: an
        // accepted deletion must not be re-armed by a repeat of it.
        let removal_before = gateway_record(&engine, &id).removal_due_at;

        let answered = delete_gateway(&router, &id).await;
        assert_eq!(
            (
                answered.status,
                text(&answered.body, "gatewayId"),
                text(&answered.body, "status")
            ),
            (202, id.clone(), STATUS_WHILE_DELETING.to_string()),
            "case {case:?}: expected HTTP 202 reporting this gateway in DELETING, got {} ({})",
            answered.status,
            answered.body
        );
        let removal_after = gateway_record(&engine, &id).removal_due_at;
        assert!(
            removal_after.is_some(),
            "case {case:?}: an accepted deletion owes the gateway's removal, got none"
        );
        if let Some(before) = removal_before {
            assert_eq!(
                removal_after,
                Some(before),
                "case {case:?}: the repeat of a deletion already under way must not re-arm the \
                 removal armed at {before:?}, got {removal_after:?}"
            );
        }

        let (code, deleting) = get_gateway(&router, &id).await;
        assert_eq!(
            (code, text(&deleting, "status").as_str()),
            (200, STATUS_WHILE_DELETING),
            "case {case:?}: the accepted deletion is readable in DELETING, got {code} {} \
             ({deleting})",
            text(&deleting, "status")
        );

        let (code, gone) = await_gone(&router, &id, case).await;
        assert_eq!(
            (code, error_code(&gone).as_str(), text(&gone, "message")),
            (
                404,
                "ResourceNotFoundException",
                GATEWAY_NOT_FOUND.to_string()
            ),
            "case {case:?}: once the removal is due every read is the modelled 404, got {code} \
             ({gone})"
        );
    }
}

/// The two tables above cover the WHOLE of `GatewayStatus`: the statuses that refuse the
/// delete, the ones that serve it and the one an accepted deletion leaves behind are exactly
/// the values the enum declares, so no status of a gateway is left unasked.
#[test]
fn the_rows_span_every_status_a_gateway_can_report() {
    let covered: BTreeSet<&str> = STATUSES_THAT_REFUSE
        .iter()
        .map(|(status, _)| *status)
        .chain(STATUSES_THAT_SERVE)
        .chain([STATUS_WHILE_DELETING])
        .collect();
    let declared: BTreeSet<&str> = GATEWAY_STATUS_VALUES.iter().copied().collect();
    assert_eq!(
        covered, declared,
        "case \"every GatewayStatus is asked for\": the rows cover {covered:?}, the model \
         declares {declared:?}"
    );
}
