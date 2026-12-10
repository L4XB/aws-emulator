// SPDX-License-Identifier: CC0-1.0

//! What this service PUBLISHES about an ARN of its own once the resource it named is gone.
//!
//! The Amazon Chime SDK family binds the same three generic tagging routes
//! (`GET /tags?arn=…`, `POST /tags?operation=tag-resource`,
//! `POST /tags?operation=untag-resource`) in five of its six models, and a tagging request
//! names no service: for the two writes the resource ARN travels in the request BODY. So
//! whichever member a client's request reached serves the call for every member's resource,
//! and that member cannot read the owning member's store.
//!
//! RULE pinned here: a delete of one of this service's own resources records, in the family's
//! shared ARN-keyed directory, that the ARN names no resource any more — together with the
//! whole refusal this service itself serves for a tagging call naming it (class, `Code`,
//! sentence) — and a create that hands the same ARN out again releases that record. Dropping
//! the tags alone would leave a sibling serving the shared routes reporting a deleted
//! resource as a live, untagged one, and keeping the record past a re-create would have it
//! refuse a live one.
//!
//! The table spans what the rule generalises over: which resource kind this service mints (a
//! channel, a channel FLOW), whether the deleted resource carried tags and where they came
//! from (the create, a later `TagResource`, none at all), and whether its id was one the
//! caller chose or one this service minted. The published record is compared field by field
//! with what this service's own three tagging routes answer for the same ARN, so a row cannot
//! pass on a record carrying a refusal this service does not serve.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_tags::{Withdrawal, WithdrawnClass};
use smithy_server_runtime::MultiServiceRouter;

// The restJson1 label/query encoder this binary's other suites already state: one copy for
// the whole test target, so two suites cannot encode an ARN differently.
use super::channel_messaging::encode;

/// The `AppInstanceArn` every resource below is created under.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// The `x-amz-chime-bearer` identity every request is made as.
const BEARER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice";
/// A processor Lambda ARN inside the modelled `LambdaFunctionArn` pattern, for the channel
/// flows the rows create.
const PROCESSOR_LAMBDA: &str = "arn:aws:lambda:us-east-1:111122223333:function:redact";

/// The emulator under test, plus the ENGINE it was mounted on.
///
/// The engine is kept because the record this suite is about is not in a response of this
/// service: it lives in the family's shared directory, which is where a sibling member
/// serving the same tagging routes reads it from. Reaching it through the service's own
/// accessor is reaching the one directory every member shares.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        // ONE shared engine, exactly as `router/src/lib.rs` builds it.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router
            .set_request_authentication(false)
            .register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, method: &str, uri: &str, body: Option<&Value>) -> (u16, Value) {
        let bytes = match body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize the request")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://messaging-chime.us-east-1.amazonaws.com{uri}"))
            .header("host", "messaging-chime.us-east-1.amazonaws.com")
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/chime/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("content-type", "application/json")
            .header("x-amz-chime-bearer", BEARER)
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, body)
    }

    /// `CreateChannel`, with `ChannelId` when the row names one, answering the minted ARN.
    async fn create_channel(
        &self,
        case: &str,
        name: &str,
        token: &str,
        channel_id: Option<&str>,
        tags: &[(&str, &str)],
    ) -> String {
        let mut request = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": name,
            "ClientRequestToken": token,
        });
        if let Some(channel_id) = channel_id {
            request["ChannelId"] = json!(channel_id);
        }
        if !tags.is_empty() {
            request["Tags"] = wire_tags(tags);
        }
        let (status, body) = self.call("POST", "/channels", Some(&request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateChannel to answer 201, got {status} {body:?}"
        );
        arn_member(case, &body, "ChannelArn")
    }

    /// `CreateChannelFlow` with one processor, answering the minted ARN.
    async fn create_channel_flow(
        &self,
        case: &str,
        name: &str,
        token: &str,
        tags: &[(&str, &str)],
    ) -> String {
        let mut request = json!({
            "AppInstanceArn": APP_INSTANCE,
            "Name": name,
            "ClientRequestToken": token,
            "Processors": [{
                "Name": "p1",
                "Configuration": { "Lambda": {
                    "ResourceArn": PROCESSOR_LAMBDA,
                    "InvocationType": "ASYNC",
                } },
                "ExecutionOrder": 1,
                "FallbackAction": "CONTINUE",
            }],
        });
        if !tags.is_empty() {
            request["Tags"] = wire_tags(tags);
        }
        let (status, body) = self.call("POST", "/channel-flows", Some(&request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected CreateChannelFlow to answer 201, got {status} {body:?}"
        );
        arn_member(case, &body, "ChannelFlowArn")
    }

    /// The three tagging routes of this service, each answered for `resource_arn`.
    async fn tagging_answers(&self, resource_arn: &str) -> Vec<(&'static str, u16, Value)> {
        let list = self
            .call("GET", &format!("/tags?arn={}", encode(resource_arn)), None)
            .await;
        let tagged = self
            .call(
                "POST",
                "/tags?operation=tag-resource",
                Some(&json!({
                    "ResourceARN": resource_arn,
                    "Tags": [{ "Key": "env", "Value": "dev" }],
                })),
            )
            .await;
        let untagged = self
            .call(
                "POST",
                "/tags?operation=untag-resource",
                Some(&json!({ "ResourceARN": resource_arn, "TagKeys": ["env"] })),
            )
            .await;
        vec![
            ("ListTagsForResource", list.0, list.1),
            ("TagResource", tagged.0, tagged.1),
            ("UntagResource", untagged.0, untagged.1),
        ]
    }

    /// What the family's shared directory holds for `resource_arn`: the refusal its owning
    /// member published for it, or `None` while the ARN names a live resource.
    fn published_refusal(&self, resource_arn: &str) -> Option<Withdrawal> {
        directory(&self.engine)
            .lock()
            .withdrawn_refusal(resource_arn)
            .cloned()
    }

    /// The tags the shared directory holds for `resource_arn`.
    fn published_tags(&self, resource_arn: &str) -> Vec<(String, String)> {
        directory(&self.engine).lock().tags_of(resource_arn)
    }
}

/// The family's shared tag directory on this engine, through the accessor every member of the
/// family reaches it by.
fn directory(
    engine: &engine::InMemoryEngine,
) -> engine::ServiceState<service_common::chime_tags::ChimeTagDirectory> {
    service_com_amazonaws_chimesdkmessaging_chimemessagingservice::state::chime_tags(engine)
        .expect("the shared Chime tag directory is reachable on this engine")
}

fn wire_tags(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

fn arn_member(case: &str, body: &Value, name: &str) -> String {
    body[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no {name} in {body:?}"))
        .to_string()
}

fn string_member(body: &Value, name: &str) -> Option<String> {
    body.get(name).and_then(Value::as_str).map(str::to_string)
}

/// Which resource kind the row deletes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A channel, whose ARN carries the `ChannelId` the caller may choose.
    Channel {
        /// `Some` when the row names the id itself, `None` when this service mints it.
        channel_id: Option<&'static str>,
    },
    /// A channel flow, whose id this service always mints.
    ChannelFlow,
}

/// One row of the table.
struct Case {
    case: &'static str,
    /// A per-row suffix, so each row's resources and idempotency tokens are its own.
    id: &'static str,
    kind: Kind,
    /// Tags the CREATE carries.
    created_with: &'static [(&'static str, &'static str)],
    /// Tags a later `TagResource` adds, before the delete.
    tagged_with: &'static [(&'static str, &'static str)],
}

#[tokio::test]
async fn a_delete_publishes_this_services_own_refusal_for_the_arn_it_releases() {
    let rows = [
        Case {
            case: "a channel under a caller-chosen id, tagged at create time",
            id: "d1",
            kind: Kind::Channel {
                channel_id: Some("chosen-d1"),
            },
            created_with: &[("env", "dev")],
            tagged_with: &[],
        },
        Case {
            case: "a channel under an id this service minted, tagged after the create",
            id: "d2",
            kind: Kind::Channel { channel_id: None },
            created_with: &[],
            tagged_with: &[("team", "core"), ("tier", "gold")],
        },
        Case {
            case: "a channel carrying no tags at all",
            id: "d3",
            kind: Kind::Channel { channel_id: None },
            created_with: &[],
            tagged_with: &[],
        },
        Case {
            case: "a channel flow tagged at create time and again afterwards",
            id: "d4",
            kind: Kind::ChannelFlow,
            created_with: &[("env", "dev")],
            tagged_with: &[("team", "core")],
        },
        Case {
            case: "a channel flow carrying no tags at all",
            id: "d5",
            kind: Kind::ChannelFlow,
            created_with: &[],
            tagged_with: &[],
        },
    ];

    for Case {
        case,
        id,
        kind,
        created_with,
        tagged_with,
    } in rows
    {
        let emulator = Emulator::new();
        let (arn, delete_path) = match kind {
            Kind::Channel { channel_id } => {
                let arn = emulator
                    .create_channel(
                        case,
                        &format!("c-{id}"),
                        &format!("tok-{id}"),
                        channel_id,
                        created_with,
                    )
                    .await;
                (arn.clone(), format!("/channels/{}", encode(&arn)))
            }
            Kind::ChannelFlow => {
                let arn = emulator
                    .create_channel_flow(case, &format!("f-{id}"), &format!("tok-{id}"), created_with)
                    .await;
                (arn.clone(), format!("/channel-flows/{}", encode(&arn)))
            }
        };

        if !tagged_with.is_empty() {
            let (status, body) = emulator
                .call(
                    "POST",
                    "/tags?operation=tag-resource",
                    Some(&json!({ "ResourceARN": arn, "Tags": wire_tags(tagged_with) })),
                )
                .await;
            assert_eq!(
                status, 204,
                "case {case:?}: expected TagResource on the live resource to answer 204, got \
                 {status} {body:?}"
            );
        }

        // While the resource is live nothing is published against its ARN, so what the
        // assertions below are about is the delete and not the create.
        assert_eq!(
            emulator.published_refusal(&arn),
            None,
            "case {case:?}: a live resource's ARN must carry no published refusal"
        );

        let (status, body) = emulator.call("DELETE", &delete_path, None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected the delete of {arn} to answer 204, got {status} {body:?}"
        );

        // The refusal this service ITSELF serves for the released ARN, read off its own three
        // tagging routes: the status and shape the model declares for an ARN that names no
        // resource (HTTP 400 `BadRequestException`), the `Code` a client branches on, and the
        // sentence.
        let answers = emulator.tagging_answers(&arn).await;
        for (operation, status, body) in &answers {
            assert_eq!(
                (*status, string_member(body, "Code").as_deref()),
                (400, Some("NotFound")),
                "case {case:?} ({operation} after the delete): expected this service's own \
                 refusal for an ARN it holds no resource under, got {status} {body:?}"
            );
            assert_eq!(
                string_member(body, "Message"),
                Some(format!("resource {arn} does not exist")),
                "case {case:?} ({operation} after the delete): expected the refusal to name \
                 the ARN it is about, got {body:?}"
            );
        }

        // And the record the delete published: the same refusal, whole, so a sibling serving
        // the family's shared routes answers what this service answers rather than reporting a
        // deleted resource as a live, untagged one.
        let served = &answers[0].2;
        assert_eq!(
            emulator.published_refusal(&arn),
            Some(Withdrawal {
                class: WithdrawnClass::InvalidRequest,
                code: string_member(served, "Code").unwrap_or_default(),
                message: string_member(served, "Message").unwrap_or_default(),
            }),
            "case {case:?}: expected the delete to publish this service's own refusal for \
             {arn}, carrying the class of the 400 shape it serves"
        );
        // The tags go with the resource, whichever route wrote them.
        assert_eq!(
            emulator.published_tags(&arn),
            Vec::<(String, String)>::new(),
            "case {case:?}: expected the delete to leave no tags behind for {arn}"
        );
    }
}

#[tokio::test]
async fn a_recreated_channel_releases_the_record_its_earlier_delete_published() {
    let emulator = Emulator::new();

    // The `ChannelId` is the caller's to choose, so the ARN of a deleted channel is one this
    // service hands out again — and the resource it names then exists.
    for (case, channel_id) in [
        ("an id the caller chose", "reborn"),
        ("an id at the modelled `ChannelId` minimum length", "r"),
    ] {
        let first = emulator
            .create_channel(
                case,
                "first",
                &format!("tok-first-{channel_id}"),
                Some(channel_id),
                &[("env", "dev")],
            )
            .await;
        let (status, body) = emulator
            .call("DELETE", &format!("/channels/{}", encode(&first)), None)
            .await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected DeleteChannel to answer 204, got {status} {body:?}"
        );
        assert!(
            emulator.published_refusal(&first).is_some(),
            "case {case:?}: expected the delete to publish a refusal for {first}"
        );

        let again = emulator
            .create_channel(
                case,
                "again",
                &format!("tok-again-{channel_id}"),
                Some(channel_id),
                &[],
            )
            .await;
        assert_eq!(
            again, first,
            "case {case:?}: re-creating under the same ChannelId must mint the same ARN"
        );
        assert_eq!(
            emulator.published_refusal(&again),
            None,
            "case {case:?}: expected the re-create to release the record its delete published \
             for {again}"
        );

        // So the live channel is served again, by this service and by any sibling reading the
        // same directory: a listing reports the tags it now carries (none), and both writes
        // are served.
        for (operation, status, body) in emulator.tagging_answers(&again).await {
            let expected = if operation == "ListTagsForResource" {
                200
            } else {
                204
            };
            assert_eq!(
                status, expected,
                "case {case:?} ({operation} on the re-created channel): expected it served \
                 with {expected}, got {status} {body:?}"
            );
        }
    }
}
