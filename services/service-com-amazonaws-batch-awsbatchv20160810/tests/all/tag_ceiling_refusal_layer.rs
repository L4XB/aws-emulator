// SPDX-License-Identifier: CC0-1.0

//! WHICH ERROR a request past the user-tag ceiling is answered under, over both layers that
//! take a tag map — driven end to end over the restJson1 wire this service speaks.
//!
//! The RULE asserted here: **a refusal of a `tags` map is answered by the LAYER the call was
//! made to, in that layer's own error and its own words. An operation of Batch's own control
//! plane declares exactly `ClientException` (HTTP 400) and `ServerException` (HTTP 500)
//! (`smithy_query(query="operation",operation="CreateComputeEnvironment")`), and its own
//! frontend counts the entries the REQUEST carried, so a map past the ceiling is refused
//! `ClientException` stating `Number of tags exceeds <the maximum>.` inside that frontend's
//! envelope. The tagging endpoint bound to `/v1/tags/{resourceArn}` is a layer in front of that
//! plane: it owns the RESULTANT tag set of the resource, and refuses one past the ceiling under
//! its own `BadRequestException` with its own sentence about that set, bare.** Recorded
//! evidence: `CreateComputeEnvironment` carrying 51 tags answers `ClientException` with
//! `Error executing request, Exception : Number of tags exceeds 50., RequestId: <id>`, while a
//! `CreateConsumableResource` carrying 51 answers the TAGGING layer's `BadRequestException`
//! over the resultant-set sentence: that plane's create hands its map to the tagging layer, so
//! which layer judges a create's map is a fact of the plane the create belongs to
//! (`src/service.rs`'s `TAG_LAYER_JUDGED_OPERATIONS`).
//!
//! Why it matters: a client branches on the code, and an SDK built from this model cannot match
//! a shape the operation's error set does not declare — a `BadRequestException` from a create
//! reaches such a client as an unmodelled failure rather than as the client fault it is.
//!
//! The rows differ along what the rule generalises over: how far past the ceiling the map goes,
//! and which layer the map was handed to.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state::{self, limits};

use crate::job_lifecycle::{
    batch_service_role, compute_environment, error_code, error_message, Batch,
};
use crate::refusal_contract::enveloped;
use crate::resource_tags::{tag, tags_body};

/// The modelled client fault of every operation of Batch's own plane, written out as the
/// literal a client sees rather than taken from the crate's constant.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The code the TAGGING endpoint answers its own refusals under, written out the same way.
const TAGGING_BAD_REQUEST: &str = "BadRequestException";

/// `count` distinct tags, as the `tags` member of a request.
fn many_tags(count: usize) -> Value {
    tags_body(
        &(0..count)
            .map(|index| (format!("key-{index}"), index.to_string()))
            .collect::<Vec<(String, String)>>(),
    )
}

/// Assert the answer is the tag-ceiling refusal the TAGGING endpoint words: its own code, over
/// the sentence it states the resultant set's rule in, bare.
fn assert_tagging_refusal(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        TAGGING_BAD_REQUEST,
        "case {case:?}: expected {TAGGING_BAD_REQUEST}, got {body}"
    );
    assert_eq!(
        error_message(body),
        state::tag_set_limit_message(),
        "case {case:?}: expected the resultant-set sentence {:?}, got {:?}",
        state::tag_set_limit_message(),
        error_message(body)
    );
}

/// Assert the answer is the tag-ceiling refusal Batch's OWN frontend words: the modelled
/// `ClientException`, over the count sentence, inside that frontend's envelope.
fn assert_control_plane_refusal(case: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} {body}"
    );
    assert_eq!(
        error_code(body),
        CLIENT_EXCEPTION,
        "case {case:?}: expected the modelled {CLIENT_EXCEPTION}, got {body}"
    );
    let stated = error_message(body);
    let (detail, _request_id) = enveloped(case, &stated);
    assert_eq!(
        detail,
        state::tag_count_message(),
        "case {case:?}: expected the envelope to state {:?}, got {stated:?}",
        state::tag_count_message()
    );
}

/// RULE: the create refuses an oversized tag map with the `ClientException` it declares over its
/// own count sentence, and the tagging endpoint with its own `BadRequestException` over the
/// resultant-set sentence.
#[tokio::test]
async fn the_tag_ceiling_is_refused_by_the_layer_that_was_called() {
    let batch = Batch::new();
    // A resource for the tagging endpoint's half of each row to write to.
    let environment = compute_environment(&batch, "tag-layer-env").await;

    for over in [1, 2, limits::MAX_TAGS_PER_RESOURCE] {
        let count = limits::MAX_TAGS_PER_RESOURCE + over;

        // Batch's own plane: the map arrives beside the resource the create describes.
        let name = format!("tag-layer-created-{count}");
        let case = format!("CreateComputeEnvironment carrying {count} tags");
        let (status, refused) = batch
            .call(
                "/v1/createcomputeenvironment",
                json!({
                    "computeEnvironmentName": &name,
                    "type": "UNMANAGED",
                    "state": "ENABLED",
                    "serviceRole": batch_service_role(),
                    "tags": many_tags(count),
                }),
            )
            .await;
        assert_control_plane_refusal(&case, status, &refused);
        let described = batch
            .ok(
                "/v1/describecomputeenvironments",
                json!({"computeEnvironments": [&name]}),
            )
            .await;
        assert!(
            described["computeEnvironments"]
                .as_array()
                .is_none_or(|found| found.is_empty()),
            "case {case:?}: a refused create must store no environment, got {described}"
        );

        // The tagging endpoint's own write of the same map.
        let case = format!("TagResource carrying {count} tags");
        let (status, refused) = tag(&batch, &environment, many_tags(count)).await;
        assert_tagging_refusal(&case, status, &refused);

        // The consumable-resource plane's create, whose map that same layer judges: the
        // ceiling is one rule, and which layer weighs a create's map is the plane's.
        let name = format!("tag-layer-resource-{count}");
        let case = format!("CreateConsumableResource carrying {count} tags");
        let (status, refused) = batch
            .call(
                "/v1/createconsumableresource",
                json!({
                    "consumableResourceName": &name,
                    "totalQuantity": 1,
                    "tags": many_tags(count),
                }),
            )
            .await;
        assert_tagging_refusal(&case, status, &refused);
        let (status, described) = batch
            .call(
                "/v1/describeconsumableresource",
                json!({"consumableResource": &name}),
            )
            .await;
        assert_ne!(
            status, 200,
            "case {case:?}: a refused create must store no consumable resource, got {status} \
             {described}"
        );
    }

    // The other side of the rule: a map AT the ceiling is accepted by the create, so what is
    // refused above is the ceiling and not the member.
    let at_the_ceiling = many_tags(limits::MAX_TAGS_PER_RESOURCE);
    let (status, accepted) = batch
        .call(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": "tag-layer-at-the-ceiling",
                "type": "UNMANAGED",
                "state": "ENABLED",
                "serviceRole": batch_service_role(),
                "tags": at_the_ceiling,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case at the ceiling: {} tags must be accepted, got {status} {accepted}",
        limits::MAX_TAGS_PER_RESOURCE
    );
}
