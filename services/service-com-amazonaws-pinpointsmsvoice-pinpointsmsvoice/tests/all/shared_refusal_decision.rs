// SPDX-License-Identifier: CC0-1.0

//! The ONE decision that words a refused request, reached from every operation that refuses
//! one.
//!
//! RULE: which of this service's two bad-request sentences a refused request is answered with
//! is decided from the findings its parameters earned, in one place, so the same unusable
//! parameter earns the same sentence whichever operation read it: a `@required` URI parameter
//! that bound no value at all is the request-binding layer's `Missing required request
//! parameters: [<Member>]`, by the MODELLED member name, and everything else reached this
//! service's own validation, which answers `The following parameter is null, empty or invalid:
//! ['<param>']` by its own lower-camel spelling.
//!
//! The suite drives that one decision through operations that reach it from DIFFERENT
//! carriers: `CreateConfigurationSet`, whose `ConfigurationSetName` is a body member its own
//! validation reads, `DeleteConfigurationSet`, whose `ConfigurationSetName` is a `@required`
//! URI label, and `CreateConfigurationSetEventDestination`, where that label can bind nothing
//! at all because the path continues past it — so both layers of the decision are exercised
//! across three operations.
//!
//! Each row's expected answer is derived FROM THE RULE ([`one_sentence`]), written out here
//! independently of the module that implements it: asking that module for the sentence would
//! compare it with itself and pass whatever it said.
//!
//! The suite drives the real `restJson1` router, so these are the bytes an AWS SDK
//! `pinpoint-sms-voice` client sends.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_pinpointsmsvoice_pinpointsmsvoice::{
    ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState, EmulatedService,
};

/// The emulator under test: the service mounted on the production router, over the one shared
/// engine.
struct Harness {
    router: MultiServiceRouter,
}

/// One HTTP answer: the status, the `x-amzn-errortype` header, and the parsed JSON body
/// (`Value::Null` when empty).
struct Answer {
    status: u16,
    error_type_header: String,
    body: Value,
}

impl Answer {
    /// The `__type` discriminator of a `restJson1` error envelope, or `""` on a success.
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }

    /// The detail text under the member this service reports it in.
    fn message(&self) -> &str {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
}

impl Harness {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // The suite drives unsigned requests; signature verification is the framework's own
        // concern and is covered where it lives.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        // This suite is about how a malformed request is WORDED, which is answered ahead of
        // the authorization decision — the account holds the entitlement this API's
        // resource-scoped actions need, so a row whose parameters are usable reaches the
        // store rather than that decision.
        engine
            .state::<ComAmazonawsPinpointsmsvoicePinpointsmsvoiceState>()
            .lock()
            .legacy_surface_entitled = true;
        Self { router }
    }

    /// Send one request and read the answer back.
    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Answer {
        let payload = body.map_or_else(bytes::Bytes::new, |value| {
            bytes::Bytes::from(value.to_string())
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!(
                "https://sms-voice.pinpoint.us-east-1.amazonaws.com{path}"
            ))
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/sms-voice/aws4_request, \
                 SignedHeaders=host, Signature=00",
            )
            .header("content-type", "application/json")
            .body(payload)
            .expect("the test request must build");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Answer {
            status,
            error_type_header,
            body,
        }
    }

    /// The configuration set names this service reports for the region every request of this
    /// suite is signed for — read back through the reader, not out of the store.
    async fn listed_set_names(&self) -> Vec<String> {
        let listed = self.call("GET", "/v1/sms-voice/configuration-sets", None).await;
        assert_eq!(
            listed.status, 200,
            "listing the configuration sets must be served, got {} {:?}",
            listed.status, listed.body
        );
        listed
            .body
            .get("ConfigurationSets")
            .and_then(Value::as_array)
            .expect("the listing must carry ConfigurationSets")
            .iter()
            .map(|name| {
                name.as_str()
                    .expect("every listed name is a string")
                    .to_string()
            })
            .collect()
    }
}

/// WHERE one parameter of a request failed, which is the only thing that decides which of this
/// service's two sentences the whole request is refused with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layer {
    /// The parameter bound no value at all, so the request never named a target and the
    /// request-binding layer reports it — by the MODELLED member name.
    Binding,
    /// A value bound that this service's own validation cannot use, so that layer names the
    /// parameter by the service's own spelling.
    Validation,
}

/// The ONE sentence a request whose parameters failed as `findings` — `(modelled member name,
/// layer)`, in the order the input binds them — must be refused with, or `None` where nothing
/// is unusable.
///
/// This is the RULE: the earlier layer answers alone when any parameter failed in it, and
/// either way its sentence names every parameter that failed in it, in the order given, in
/// that layer's spelling (the validation layer lowercases the member's first character).
fn one_sentence(findings: &[(&str, Layer)]) -> Option<String> {
    let bound_nothing: Vec<&str> = findings
        .iter()
        .filter(|(_, layer)| *layer == Layer::Binding)
        .map(|(member, _)| *member)
        .collect();
    if !bound_nothing.is_empty() {
        return Some(format!(
            "Missing required request parameters: [{}]",
            bound_nothing.join(", ")
        ));
    }

    let unreadable: Vec<String> = findings
        .iter()
        .filter(|(_, layer)| *layer == Layer::Validation)
        .map(|(member, _)| {
            let mut characters = member.chars();
            let spelled: String = match characters.next() {
                Some(first) => first.to_lowercase().chain(characters).collect(),
                None => String::new(),
            };
            format!("'{spelled}'")
        })
        .collect();
    (!unreadable.is_empty()).then(|| {
        format!(
            "The following parameter is null, empty or invalid: [{}]",
            unreadable.join(", ")
        )
    })
}

/// Assert one answer is the ONE refusal the rule words for `findings`: the modelled
/// `BadRequestException` at HTTP 400, carrying that sentence.
fn assert_refused(case: &str, answer: &Answer, findings: &[(&str, Layer)]) {
    let expected = one_sentence(findings).expect("a refused row has at least one finding");
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400, got {} {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        "BadRequestException",
        "case {case:?}: expected the modelled BadRequestException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.error_type_header, "BadRequestException",
        "case {case:?}: expected x-amzn-errortype BadRequestException, got {:?}",
        answer.error_type_header
    );
    assert_eq!(
        answer.message(),
        expected,
        "case {case:?}: expected the message {expected:?}, got {:?}",
        answer.body
    );
}

/// What a request's body carries for an optional member.
#[derive(Clone, Copy)]
enum Sent {
    /// The body has no such member at all.
    Omitted,
    /// The member carries this text.
    Text(&'static str),
}

/// How one `CreateConfigurationSet` request binds the `ConfigurationSetName` body member.
struct BodyForm {
    /// What makes this form different from the others.
    name: &'static str,
    /// What the body carries for the member.
    sent: Sent,
    /// The layer this value fails in, or `None` where it is usable.
    fails_in: Option<Layer>,
}

/// How one request binds a `{ConfigurationSetName}` URI label.
struct LabelForm {
    /// What makes this form different from the others.
    name: &'static str,
    /// The path segment this form sends, already percent-encoded.
    segment: &'static str,
    /// The layer this value fails in, or `None` where it is usable.
    fails_in: Option<Layer>,
}

/// Every form `CreateConfigurationSet` can bind its one body member in.
///
/// The usable and unusable values are the forms the member's shape
/// (`WordCharactersWithDelimiters`) admits and rejects —
/// `smithy_query(query="shape",shape="WordCharactersWithDelimiters",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`,
/// a plain string shape whose name states its form: word characters written with delimiters.
/// A body member binds nothing to the URI, so none of these is the request-binding layer's to
/// report, however it arrived.
const BODY_FORMS: &[BodyForm] = &[
    BodyForm {
        name: "no ConfigurationSetName at all",
        sent: Sent::Omitted,
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "an EMPTY ConfigurationSetName",
        sent: Sent::Text(""),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a name of one space",
        sent: Sent::Text(" "),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a name of several kinds of whitespace",
        sent: Sent::Text(" \t\r\n "),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a name with an inner space",
        sent: Sent::Text("shared decision"),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a name carrying punctuation",
        sent: Sent::Text("shared-decision!"),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a name carrying a non-ASCII letter",
        sent: Sent::Text("shäred-decision"),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a name of delimiters alone, spelling no word",
        sent: Sent::Text("-.-"),
        fails_in: Some(Layer::Validation),
    },
    BodyForm {
        name: "a usable name",
        sent: Sent::Text(FIRST_CREATED_SET),
        fails_in: None,
    },
    BodyForm {
        name: "a usable name of every admitted class together",
        sent: Sent::Text(SECOND_CREATED_SET),
        fails_in: None,
    },
];

/// Every form a `{ConfigurationSetName}` URI label can arrive in on an operation whose path
/// continues past it, so the label can bind nothing at all.
///
/// A label's own form is `NonEmptyString`'s
/// (`smithy_query(query="shape",shape="NonEmptyString",model_path="services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/smithy-model/com-amazonaws-pinpointsmsvoice-pinpointsmsvoice.json")`):
/// a value carrying content. An EMPTY segment bound nothing, so the request-binding layer
/// reports it; a BLANK one did bind and reached this service's validation.
const LABEL_FORMS: &[LabelForm] = &[
    LabelForm {
        name: "an EMPTY label",
        segment: "",
        fails_in: Some(Layer::Binding),
    },
    LabelForm {
        name: "a label of one space",
        segment: "%20",
        fails_in: Some(Layer::Validation),
    },
    LabelForm {
        name: "a label of one tab",
        segment: "%09",
        fails_in: Some(Layer::Validation),
    },
    LabelForm {
        name: "a label of several kinds of whitespace",
        segment: "%20%09%20",
        fails_in: Some(Layer::Validation),
    },
];

/// Every form the last URI segment of `DeleteConfigurationSet` can arrive in. No request can
/// bind an EMPTY value to a trailing segment, so the binding layer is exercised through the
/// operation whose path continues past the label ([`LABEL_FORMS`]).
const TRAILING_LABEL_FORMS: &[LabelForm] = &[
    LabelForm {
        name: "a label of one space",
        segment: "%20",
        fails_in: Some(Layer::Validation),
    },
    LabelForm {
        name: "a label of one tab",
        segment: "%09",
        fails_in: Some(Layer::Validation),
    },
    LabelForm {
        name: "a label of several kinds of whitespace",
        segment: "%20%09%20",
        fails_in: Some(Layer::Validation),
    },
];

/// The first name a served `CreateConfigurationSet` row creates — deleted again by the delete
/// rows, so the listing at the end shows which rows were served.
const FIRST_CREATED_SET: &str = "shared-decision-set";

/// A second served name, carrying every class `WordCharactersWithDelimiters` admits.
const SECOND_CREATED_SET: &str = "Shared_decision.2026-b";

/// The modelled member both carriers bind the configuration set's name to.
const CONFIGURATION_SET_NAME: &str = "ConfigurationSetName";

/// The `EventDestinationName` every event-destination row sends a usable value for, so the
/// label is the only unusable parameter of those requests.
const USABLE_DESTINATION: &str = "events";

/// RULE: the sentence a refused request is answered with is decided from its findings in ONE
/// place, so an unusable `ConfigurationSetName` earns the sentence of the layer it failed in —
/// the request-binding layer's, by the modelled member name, or this service's validation
/// layer's, by its own spelling — whichever operation read it and whichever carrier it arrived
/// in.
#[tokio::test]
async fn one_decision_words_the_refusal_of_every_operation_that_reaches_it() {
    let harness = Harness::new();

    // The body member: the create whose layer decision this suite is about.
    for form in BODY_FORMS {
        let mut body = json!({});
        if let Sent::Text(text) = form.sent {
            body[CONFIGURATION_SET_NAME] = json!(text);
        }
        let answer = harness
            .call("POST", "/v1/sms-voice/configuration-sets", Some(body))
            .await;

        match form.fails_in {
            Some(layer) => assert_refused(
                form.name,
                &answer,
                &[(CONFIGURATION_SET_NAME, layer)],
            ),
            None => assert_eq!(
                answer.status, 200,
                "case {:?}: expected the create to be served, got {} {:?}",
                form.name, answer.status, answer.body
            ),
        }
    }

    // Only the rows whose name was usable created anything, and the created names are what
    // this service reports — the listing is ordered by name.
    let mut expected_sets = vec![
        FIRST_CREATED_SET.to_string(),
        SECOND_CREATED_SET.to_string(),
    ];
    expected_sets.sort();
    let listed = harness.listed_set_names().await;
    assert_eq!(
        listed, expected_sets,
        "expected exactly the sets the served rows created, got {listed:?}"
    );

    // A `@required` URI label on an operation whose path continues past it: the same decision,
    // reached from a handler that always went through it, and the only place the
    // request-binding layer can be reached on the wire.
    for form in LABEL_FORMS {
        let layer = form
            .fails_in
            .expect("every label form of this suite is unusable");
        let answer = harness
            .call(
                "POST",
                &format!(
                    "/v1/sms-voice/configuration-sets/{}/event-destinations",
                    form.segment
                ),
                Some(json!({ "EventDestinationName": USABLE_DESTINATION })),
            )
            .await;
        assert_refused(form.name, &answer, &[(CONFIGURATION_SET_NAME, layer)]);
    }

    // The same label as the LAST segment of another operation's path.
    for form in TRAILING_LABEL_FORMS {
        let layer = form
            .fails_in
            .expect("every trailing label form of this suite is unusable");
        let answer = harness
            .call(
                "DELETE",
                &format!("/v1/sms-voice/configuration-sets/{}", form.segment),
                None,
            )
            .await;
        assert_refused(form.name, &answer, &[(CONFIGURATION_SET_NAME, layer)]);
    }

    // A label carrying content is not refused at all: it reaches the lookup, so only whether
    // the set exists decides the answer — which is what keeps a refusal from passing as a
    // lookup failure.
    let absent = harness
        .call(
            "DELETE",
            "/v1/sms-voice/configuration-sets/a-set-nobody-created",
            None,
        )
        .await;
    assert_eq!(
        absent.status, 404,
        "a name that merely does not exist must be HTTP 404, got {} {:?}",
        absent.status, absent.body
    );
    assert_eq!(
        absent.error_code(),
        "NotFoundException",
        "a name that merely does not exist must be the modelled NotFoundException, got {:?}",
        absent.body
    );
    let deleted = harness
        .call(
            "DELETE",
            &format!("/v1/sms-voice/configuration-sets/{FIRST_CREATED_SET}"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "deleting a set that exists must be served, got {} {:?}",
        deleted.status, deleted.body
    );

    // Every refused row left the store untouched, so the only set left is the one the served
    // delete did not remove.
    let remaining = harness.listed_set_names().await;
    assert_eq!(
        remaining,
        vec![SECOND_CREATED_SET.to_string()],
        "a refusal must leave the store untouched, got {remaining:?}"
    );
}
