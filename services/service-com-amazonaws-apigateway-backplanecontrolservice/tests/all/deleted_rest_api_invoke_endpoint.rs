// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the `execute-api` INVOKE ENDPOINT of a REST API answers once
//! the API behind it has been deleted — the address a teardown-then-verify flow keeps polling
//! until it stops serving.
//!
//! The rule under test, one level above the recorded case (a check that deletes one stage,
//! then the whole API, and polls the surviving stage's invoke URL):
//!
//! > An api's invoke endpoint is an address the CLIENT holds, so it outlives the api's own
//! > records: once `DeleteRestApi` has removed the API, every request made at that endpoint —
//! > whichever path, verb and spelling of the address it carries — is answered by the endpoint
//! > ITSELF, with the gateway refusal API Gateway gives for an api or a stage it does not
//! > serve: `403` carrying the fixed body `{"message":"Forbidden"}` terminated by one LF, and
//! > the `ForbiddenException` class, the refusal a stage the api does not hold already earns.
//! > It is never the emulator's own "no service claimed this" answer, and never the `404`
//! > route-miss of an api that is live: a client cannot tell "this is not yours to call" from
//! > "this path is not on a live api" otherwise.
//!
//! An api id this plane never served is NOT its endpoint: the `execute-api` endpoint space is
//! shared — an API Gateway V2 api is reached at the same host shape — so each service answers
//! the ids of its own apis, which the second test pins.
//!
//! The rows span what the rule generalises over: the ADDRESSING the endpoint is written in
//! (the api's own `execute-api` host, and both spellings of this emulator's rewriting of that
//! host behind the reserved data-plane marker), the PATH under it (a resource path a stage
//! served a moment earlier, the stage root, a deeper path, the endpoint root, a path naming a
//! stage the api never had, and the path of the SIBLING stage deleted before the api was), and
//! the VERB (`GET`, `POST`, `DELETE` and the `OPTIONS` a browser sends).
//!
//! Every case drives the real wire path — the control plane through this crate's one wire-test
//! harness ([`Gateway`]) and the data plane on the published invoke address — so what is
//! asserted is what a client of that URL sees.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, invoke_on_host, json_template, mock_method, mock_resource, Invoked,
};
use crate::rest_api_lifecycle::{create_api, string_member, Gateway};
use crate::stage_serves_the_deployed_snapshot::gateway_body;
use crate::stage_variable_value_refusal::create_stage;

/// The region the api's own invoke host is addressed in; any region is served.
const REGION: &str = "us-east-1";

/// The emulator's own endpoint, as a client on this machine reaches it: a loopback address,
/// which names no service to the front door.
const OWN_ENDPOINT: &str = "127.0.0.1:9297";

/// The reserved path prefix that names this data plane ahead of the endpoint it addresses.
const DATA_PLANE_PREFIX: &str = "/_aws/execute-api";

/// The refusal the endpoint owes every request made at it once the api is gone: the status and
/// the body VERBATIM, separator included and terminated by its one LF, which is the
/// gateway response's own default template (`{"message":$context.error.messageString}`) rendered
/// for this class.
///
/// The bytes are NOT written out a second time here: they come from the one helper this crate
/// renders a default gateway-response template with
/// ([`crate::stage_serves_the_deployed_snapshot::gateway_body`], whose rendering
/// `crate::gateway_response_wire_rendering` pins against the wire), so this suite cannot drift
/// from what the endpoint sends. Entirely fixed text — the one member `message` and the literal
/// value, with nothing of the request or the state in it.
fn forbidden_answer() -> (u16, String) {
    (
        FORBIDDEN_STATUS,
        gateway_body(
            FORBIDDEN_MEMBER,
            &Value::String(FORBIDDEN_MESSAGE.to_owned()).to_string(),
        ),
    )
}

/// The status that refusal carries, and the member and the sentence its document holds.
const FORBIDDEN_STATUS: u16 = 403;
const FORBIDDEN_MEMBER: &str = "message";
const FORBIDDEN_MESSAGE: &str = "Forbidden";

/// The exception class that refusal names in the header a client classifies an answer by.
const FORBIDDEN_EXCEPTION: &str = "ForbiddenException";

/// The media type every gateway response this endpoint renders states.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The two stages the one deployment below is published to: the sibling that is deleted on its
/// own, and the one that survives it and is still serving when the api is deleted.
const SIBLING_STAGE: &str = "sibling";
const SERVING_STAGE: &str = "live";

/// The bodies the api's two `MOCK` methods answer while it is live: what proves a stage was
/// SERVING the address a row later finds refused, and what no refusal may carry.
const ROOT_BODY: &str = r#"{"at":"root"}"#;
const STATUS_BODY: &str = r#"{"at":"status"}"#;

/// The resource the recorded check wires its `GET` method under.
const RESOURCE: &str = "status";

/// How a client ADDRESSES an api's invoke endpoint. The three spellings this plane reads, so
/// the rule is asserted at every address a client can hold rather than at one of them.
#[derive(Debug, Clone, Copy)]
enum Addressing {
    /// The host `RestApi$disableExecuteApiEndpoint` documents:
    /// `{api-id}.execute-api.{region}.amazonaws.com`.
    OwnHost,
    /// The emulator's own endpoint, with the api id behind the reserved marker.
    MarkedApiId,
    /// The emulator's own endpoint, with the endpoint HOST itself behind that marker.
    MarkedHost,
}

impl Addressing {
    /// The `Host` a client sends and the path it carries, for the api `api` and the invoke
    /// path `invoke_path`.
    fn request(self, api: &str, invoke_path: &str) -> (String, String) {
        let endpoint = format!("{api}.execute-api.{REGION}.amazonaws.com");
        match self {
            Self::OwnHost => (endpoint, invoke_path.to_string()),
            Self::MarkedApiId => (
                OWN_ENDPOINT.to_string(),
                format!("{DATA_PLANE_PREFIX}/{api}{invoke_path}"),
            ),
            Self::MarkedHost => (
                OWN_ENDPOINT.to_string(),
                format!("/_aws/{endpoint}{invoke_path}"),
            ),
        }
    }

    /// Every addressing, for a table that asserts each row at all of them.
    const ALL: [Self; 3] = [Self::OwnHost, Self::MarkedApiId, Self::MarkedHost];
}

/// One request to `api`'s invoke endpoint, written the way `addressing` writes that address.
async fn fetch(
    gateway: &Gateway,
    addressing: Addressing,
    api: &str,
    verb: &str,
    invoke_path: &str,
) -> Invoked {
    let (host, path) = addressing.request(api, invoke_path);
    invoke_on_host(gateway, &host, verb, &path, &[]).await
}

/// Assert `answered` is the endpoint's own `Forbidden` gateway response, whole: the status, the
/// body verbatim, the exception class and the media type.
fn forbidden(case: &str, answered: &Invoked) {
    let expected = forbidden_answer();
    assert_eq!(
        (answered.status, answered.body.clone()),
        expected,
        "case {case:?}: expected the endpoint's own {expected:?}, got {} with {:?}",
        answered.status,
        answered.body
    );
    assert_eq!(
        answered.header("x-amzn-errortype"),
        Some(FORBIDDEN_EXCEPTION),
        "case {case:?}: expected the refusal to name {FORBIDDEN_EXCEPTION}, got {:?}",
        answered.header("x-amzn-errortype")
    );
    assert_eq!(
        answered.header("content-type"),
        Some(JSON_CONTENT_TYPE),
        "case {case:?}: expected the gateway response's media type, got {:?}",
        answered.header("content-type")
    );
    assert!(
        !answered.body.contains("UnknownService"),
        "case {case:?}: an endpoint this service published must never be answered by the \
         front door's own refusal, got {:?}",
        answered.body
    );
}

/// One api with a `MOCK` `GET` on its root and another on `/status`, deployed to
/// [`SERVING_STAGE`] and then published to the sibling stage [`SIBLING_STAGE`] over that SAME
/// deployment — the shape the recorded check builds.
async fn api_serving_two_sibling_stages(gateway: &Gateway, name: &str) -> String {
    let (api, root) = create_api(gateway, name).await;
    mock_method(gateway, &api, &root, "GET", "200", json_template(ROOT_BODY)).await;
    mock_resource(
        gateway,
        &api,
        &root,
        RESOURCE,
        "GET",
        "200",
        json_template(STATUS_BODY),
    )
    .await;
    let deployment = deploy(gateway, &api, SERVING_STAGE).await;
    let created = create_stage(gateway, &api, SIBLING_STAGE, &deployment, json!({})).await;
    assert_eq!(
        created.status, 201,
        "case CreateStage({SIBLING_STAGE}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    assert_eq!(
        string_member(&created.body, "deploymentId", "CreateStage"),
        deployment,
        "case CreateStage({SIBLING_STAGE}): expected the sibling to serve the one deployment, \
         got {:?}",
        created.body
    );
    api
}

/// One row of the table below: the invoke path and the verb a client calls the gone endpoint
/// with.
struct Row {
    case: &'static str,
    verb: &'static str,
    /// The invoke path under the endpoint, built from the stage names.
    path: String,
}

/// The paths and verbs the endpoint is called at once the api is gone: every one of them is
/// owed the same refusal, because nothing of an api is read for any of them.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the resource path the surviving stage served",
            verb: "GET",
            path: format!("/{SERVING_STAGE}/{RESOURCE}"),
        },
        Row {
            case: "that same path under a verb no method ever declared",
            verb: "POST",
            path: format!("/{SERVING_STAGE}/{RESOURCE}"),
        },
        Row {
            case: "the surviving stage's root",
            verb: "GET",
            path: format!("/{SERVING_STAGE}"),
        },
        Row {
            case: "a deeper path under the surviving stage",
            verb: "DELETE",
            path: format!("/{SERVING_STAGE}/{RESOURCE}/deeper/still"),
        },
        Row {
            case: "the preflight a browser sends at the surviving stage",
            verb: "OPTIONS",
            path: format!("/{SERVING_STAGE}/{RESOURCE}"),
        },
        Row {
            case: "the path of the sibling stage deleted before the api was",
            verb: "GET",
            path: format!("/{SIBLING_STAGE}/{RESOURCE}"),
        },
        Row {
            case: "a path naming a stage the api never had",
            verb: "GET",
            path: format!("/never-deployed/{RESOURCE}"),
        },
        Row {
            case: "the endpoint root, which names no stage at all",
            verb: "GET",
            path: "/".to_string(),
        },
    ]
}

#[tokio::test]
async fn every_address_of_a_deleted_rest_apis_endpoint_is_the_forbidden_gateway_response() {
    let gateway = Gateway::new();
    let api = api_serving_two_sibling_stages(&gateway, "deleted-api-endpoint").await;

    // 1. Both sibling stages SERVE, at every spelling of the endpoint's address: what makes
    //    each refusal below a consequence of the deletes rather than an absence.
    for addressing in Addressing::ALL {
        for stage in [SERVING_STAGE, SIBLING_STAGE] {
            for (what, path, body) in [
                ("the resource", format!("/{stage}/{RESOURCE}"), STATUS_BODY),
                ("the stage root", format!("/{stage}"), ROOT_BODY),
            ] {
                let case = format!("{addressing:?}: {stage} serves {what}");
                let served = fetch(&gateway, addressing, &api, "GET", &path).await;
                assert_eq!(
                    (served.status, served.body.as_str()),
                    (200, body),
                    "case {case:?}: expected the stage to serve its integration, got {} with \
                     {:?}",
                    served.status,
                    served.body
                );
            }
        }
    }

    // 2. One stage deleted, the api still there: its address stops serving and answers the
    //    endpoint's own refusal — the stage-level case, which is the SAME refusal the whole
    //    endpoint owes once the api follows it.
    let dropped = gateway
        .call(
            "DELETE",
            &format!("/restapis/{api}/stages/{SIBLING_STAGE}"),
            None,
        )
        .await;
    assert_eq!(
        dropped.status, 202,
        "case DeleteStage({SIBLING_STAGE}): expected 202, got {} with {:?}",
        dropped.status, dropped.body
    );
    for addressing in Addressing::ALL {
        let case = format!("{addressing:?}: the deleted stage of a live api");
        let gone = fetch(
            &gateway,
            addressing,
            &api,
            "GET",
            &format!("/{SIBLING_STAGE}/{RESOURCE}"),
        )
        .await;
        forbidden(&case, &gone);
        // And the sibling stage of that one deployment is untouched by its delete.
        let still = fetch(
            &gateway,
            addressing,
            &api,
            "GET",
            &format!("/{SERVING_STAGE}/{RESOURCE}"),
        )
        .await;
        assert_eq!(
            (still.status, still.body.as_str()),
            (200, STATUS_BODY),
            "case {case:?}: expected the surviving stage to keep serving, got {} with {:?}",
            still.status,
            still.body
        );
    }

    // 3. The api itself. Its records are gone, so every address of its endpoint resolves no
    //    api at all — and every one of them is the endpoint's own refusal.
    let deleted = gateway
        .call("DELETE", &format!("/restapis/{api}"), None)
        .await;
    assert_eq!(
        deleted.status, 202,
        "case DeleteRestApi: expected 202, got {} with {:?}",
        deleted.status, deleted.body
    );
    for addressing in Addressing::ALL {
        for row in rows() {
            let case = format!("{addressing:?}: {} ({} {})", row.case, row.verb, row.path);
            let answered = fetch(&gateway, addressing, &api, row.verb, &row.path).await;
            forbidden(&case, &answered);
            assert!(
                !answered.body.contains(STATUS_BODY) && !answered.body.contains(ROOT_BODY),
                "case {case:?}: a gone api must serve no integration of its own, got {:?}",
                answered.body
            );
        }
    }
}

#[tokio::test]
async fn an_endpoint_this_plane_never_served_is_not_claimed_by_it() {
    let gateway = Gateway::new();
    // One deleted api, whose endpoint IS this plane's, and one live api beside it — so the
    // rows below are declined for the id they name and not because this plane answers nothing.
    let deleted = api_serving_two_sibling_stages(&gateway, "boundary-deleted").await;
    let live = api_serving_two_sibling_stages(&gateway, "boundary-live").await;
    let dropped = gateway
        .call("DELETE", &format!("/restapis/{deleted}"), None)
        .await;
    assert_eq!(
        dropped.status, 202,
        "case DeleteRestApi: expected 202, got {} with {:?}",
        dropped.status, dropped.body
    );

    // An id nothing of this plane ever minted is no endpoint of its own: the `execute-api`
    // endpoint space is shared with API Gateway V2, whose apis are reached at the same shape,
    // so such an address is left exactly as it was rather than answered here. The rows span
    // the two things that can make an id unknown — one shaped like an id nothing minted, and
    // one that is no id shape at all — at every addressing.
    for addressing in Addressing::ALL {
        for unminted in ["zzz9999999", "not-an-api-id"] {
            let case = format!("{addressing:?}: the endpoint of {unminted:?}");
            let answered = fetch(&gateway, addressing, unminted, "GET", "/live/status").await;
            assert_ne!(
                (answered.status, answered.body.clone()),
                forbidden_answer(),
                "case {case:?}: an id this plane never served must not be answered as its own \
                 endpoint, got {} with {:?}",
                answered.status,
                answered.body
            );
        }
    }

    // And the live api beside the deleted one keeps serving every address of ITS endpoint: the
    // refusal above is about the api that is gone, not about the plane.
    for addressing in Addressing::ALL {
        let case = format!("{addressing:?}: the live api beside the deleted one");
        let served = fetch(
            &gateway,
            addressing,
            &live,
            "GET",
            &format!("/{SERVING_STAGE}/{RESOURCE}"),
        )
        .await;
        assert_eq!(
            (served.status, served.body.as_str()),
            (200, STATUS_BODY),
            "case {case:?}: expected the live api to keep serving, got {} with {:?}",
            served.status,
            served.body
        );
        // The deleted api's endpoint answers the same refusal a LIVE api gives for a stage it
        // does not serve, which is what makes it the endpoint's own answer rather than one
        // invented for a delete.
        let unserved = fetch(
            &gateway,
            addressing,
            &live,
            "GET",
            &format!("/never-deployed/{RESOURCE}"),
        )
        .await;
        forbidden(&format!("{case}: a stage it does not serve"), &unserved);
        let after = fetch(
            &gateway,
            addressing,
            &deleted,
            "GET",
            &format!("/{SERVING_STAGE}/{RESOURCE}"),
        )
        .await;
        assert_eq!(
            (after.status, after.body.as_str()),
            (unserved.status, unserved.body.as_str()),
            "case {case:?}: expected the gone api's endpoint to answer as an unserved stage \
             does, got {} with {:?} against {} with {:?}",
            after.status,
            after.body,
            unserved.status,
            unserved.body
        );
    }
}
