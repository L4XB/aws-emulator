// SPDX-License-Identifier: CC0-1.0

//! WHICH SERIALIZATION a deployed method whose integration is of type `AWS` forwards from a
//! QUEUE action: the one the call was placed asking that api for.
//!
//! RULE: an `AWS` integration places the call for a client of the METHOD, which reads the
//! answer with a JSON parser, so the integration request asks the api for `application/json`
//! unless the configuration maps another `Accept` onto it
//! (`integration.request.header.Accept`), and an api that serves its documents in more than
//! one serialization answers the one that ask names. Amazon SQS is such an api: its request
//! form is the legacy AWS QUERY one (an `application/x-www-form-urlencoded` body whose
//! `Action` field names the operation), whose answers are the XML documents
//! `<{Action}Response><{Action}Result>…` and
//! `<ErrorResponse><Error><Type/><Code/><Message/></Error><RequestId/></ErrorResponse>`,
//! and a caller that asks for `application/json` is answered the same envelope as a JSON
//! document. Whichever it is, the stage with no response template forwards the backend's own
//! bytes and media type, so what a client reads is the queue api's own answer.
//!
//! Only a cross-service suite can pin this: the queue and the sentence its refusal is worded
//! with are Amazon SQS's, the role that lets the call be made is IAM's, and the api, the
//! stage and the integration are API Gateway's.
//!
//! The rows vary what the rule generalises over: WHETHER the configuration asks for a
//! serialization of its own and WHERE that ask comes from (nothing at all, a static value of
//! either serialization, a method request header the call carries and the same header when it
//! does not), crossed with the OUTCOME the api answers (a served send and a refused one,
//! whose documents are the two forms of that envelope). Each row also pins that only the
//! served sends reached the queue.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sqs_amazonsqs::scaffolded::MISSING_PARAMETER;

use crate::events_rest_api_stage_target::{
    apigw, emulator, policy, resource, role, sqs, APIGATEWAY_TRUST, REGION, STAGE,
};

/// The `Type` an error document carries for a refusal the CALLER caused, and the sentence a
/// required parameter's absence is worded with — both read from the one place this crate
/// states what the queue api answers ([`crate::sqs_query_documents`]).
use crate::sqs_query_documents::{missing_parameter_sentence, SENDER_FAULT};

/// The media type the query form's own documents are carried under, which is what the stage
/// forwards for a configuration that asked the api for it.
const XML_CONTENT_TYPE: &str = "text/xml";

/// The media type the same envelope is carried under for a call placed asking for it, which
/// is every call whose configuration asks for no other.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The header one row's integration reads its ask off, declared on the method as an optional
/// request parameter so the mapping has a source to resolve.
const ASK_HEADER: &str = "x-accept";

/// The group the served rows send under, which a FIFO queue's sends must name.
const GROUP: &str = "orders";

/// What one request to the deployed stage answered.
struct Answer {
    status: u16,
    content_type: Option<String>,
    text: String,
}

/// One request to the api's own invoke endpoint, carrying `asked` as [`ASK_HEADER`] when the
/// row states one — as a client of a public method sends it, with no credential.
async fn invoke(
    router: &MultiServiceRouter,
    api: &str,
    path: &str,
    body: &str,
    asked: Option<&str>,
) -> Answer {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/{STAGE}{path}"))
        .header("host", &host)
        .header("content-type", "text/plain");
    if let Some(asked) = asked {
        request = request.header(ASK_HEADER, asked);
    }
    let request = request
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string),
        text: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// The statuses every method below declares an integration response for: the default for a
/// success and one selecting the refusal's own status. Neither declares a response template,
/// so the body a client reads is the backend's own.
const MAPPED_STATUSES: &[(&str, Option<&str>)] = &[("200", None), ("400", Some("400"))];

/// The api every method below is put on: the REST api's id, its root resource, the queue the
/// integration addresses and the role the call is made under — the configuration the rows
/// share, which only [`Configured`] varies.
struct Deployed {
    api: String,
    root: String,
    uri: String,
    credentials: String,
}

/// What one method's own configuration states: the resource path it is reached at, the
/// request template it renders, and the serialization it asks the api for, if any.
struct Configured<'a> {
    part: &'a str,
    template: &'a str,
    asks_for: Option<String>,
}

/// One `POST /{part}` method whose `AWS` integration renders `configured.template` against
/// the queue `deployed.uri` names, under `deployed.credentials`, mapping
/// `configured.asks_for` onto the integration request's `Accept` where the row states one —
/// answering the resource path it is reached at.
async fn queue_method(
    router: &MultiServiceRouter,
    deployed: &Deployed,
    configured: &Configured<'_>,
) -> String {
    let Deployed {
        api,
        root,
        uri,
        credentials,
    } = deployed;
    let part = configured.part;
    let resource_id = resource(router, api, root, part).await;
    let method = format!("/restapis/{api}/resources/{resource_id}/methods/POST");
    // The header one row's ask is read off, declared OPTIONAL: a call that carries it maps a
    // value and a call that does not maps nothing.
    let mut declared = ::serde_json::Map::new();
    declared.insert(format!("method.request.header.{ASK_HEADER}"), json!(false));
    apigw(
        router,
        part,
        "PUT",
        &method,
        Some(json!({
            "authorizationType": "NONE",
            "requestParameters": Value::Object(declared),
        })),
        201,
    )
    .await;
    let mut request_parameters = json!({
        "integration.request.header.Content-Type": "'application/x-www-form-urlencoded'",
    });
    if let Some(asks_for) = &configured.asks_for {
        request_parameters["integration.request.header.Accept"] = json!(asks_for);
    }
    apigw(
        router,
        part,
        "PUT",
        &format!("{method}/integration"),
        Some(json!({
            "type": "AWS",
            // `integrationHttpMethod` travels under its `jsonName`, which is what
            // `smithy_query(query="operation",operation="PutIntegration")` reports for it.
            // Every call of a query api is a POST, whatever verb the METHOD carries.
            "httpMethod": "POST",
            "uri": uri,
            "credentials": credentials,
            "requestParameters": request_parameters,
            "passthroughBehavior": "NEVER",
            "requestTemplates": { "text/plain": configured.template },
        })),
        201,
    )
    .await;
    for (status, pattern) in MAPPED_STATUSES {
        apigw(
            router,
            part,
            "PUT",
            &format!("{method}/responses/{status}"),
            Some(json!({})),
            201,
        )
        .await;
        let mut response = json!({ "statusCode": status });
        if let Some(pattern) = pattern {
            response["selectionPattern"] = json!(pattern);
        }
        apigw(
            router,
            part,
            "PUT",
            &format!("{method}/integration/responses/{status}"),
            Some(response),
            201,
        )
        .await;
    }
    format!("/{part}")
}

/// One row: the route it is sent through, what the client asks for, the body it sends, and
/// what the queue api owes it — the status, whether the answer is the JSON serialization of
/// the envelope, and the legacy query code and sentence a refused row carries.
struct Row {
    case: &'static str,
    route: String,
    asked: Option<&'static str>,
    body: &'static str,
    status: u16,
    as_json: bool,
    refusal: Option<(String, String)>,
}

#[tokio::test]
async fn a_stage_forwards_the_serialization_its_integration_asked_for() {
    let router = emulator();

    let fifo_name = "asked-serialization.fifo";
    let created = sqs(
        &router,
        "the FIFO queue",
        "CreateQueue",
        &json!({
            "QueueName": fifo_name,
            "Attributes": { "FifoQueue": "true", "ContentBasedDeduplication": "true" },
        }),
    )
    .await;
    let fifo_url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("setup CreateQueue({fifo_name}): no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        &router,
        "the FIFO queue",
        "GetQueueAttributes",
        &json!({ "QueueUrl": fifo_url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let fifo_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup GetQueueAttributes: no QueueArn in {attributes}"))
        .to_string();
    let account = fifo_arn.split(':').nth(4).unwrap_or_default().to_string();

    // One role this api can assume that may send to this queue, so no row is refused for the
    // role rather than by the queue service.
    let sender = role(
        &router,
        "asked-serialization-sender",
        APIGATEWAY_TRUST,
        Some(&policy("sqs:SendMessage", &fifo_arn)),
    )
    .await;

    let api_body = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "asked-serialization" })),
        201,
    )
    .await;
    let api = api_body["id"]
        .as_str()
        .unwrap_or_else(|| panic!("setup CreateRestApi: no id in {api_body}"))
        .to_string();
    let root = api_body["rootResourceId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup CreateRestApi: no rootResourceId in {api_body}"))
        .to_string();

    let deployed = Deployed {
        api: api.clone(),
        root,
        uri: format!("arn:aws:apigateway:{REGION}:sqs:path/{account}/{fifo_name}"),
        credentials: sender,
    };
    // A send that names NO message group, which that queue refuses, and the same send naming
    // one, which it serves.
    let ungrouped = "Action=SendMessage&MessageBody=$util.urlEncode($input.body)";
    let grouped =
        format!("Action=SendMessage&MessageGroupId={GROUP}&MessageBody=$util.urlEncode($input.body)");

    // The four configurations the rows are sent through: each outcome with no ask of its own
    // and with one the configuration fixes.
    let refused_unasked = queue_method(
        &router,
        &deployed,
        &Configured {
            part: "refused-unasked",
            template: ungrouped,
            asks_for: None,
        },
    )
    .await;
    let refused_asked = queue_method(
        &router,
        &deployed,
        &Configured {
            part: "refused-asked",
            template: ungrouped,
            asks_for: Some(format!("'{JSON_CONTENT_TYPE}'")),
        },
    )
    .await;
    // The configuration that asks for the form's OWN serialization, which overrides the one
    // the gateway places a call for.
    let refused_asked_xml = queue_method(
        &router,
        &deployed,
        &Configured {
            part: "refused-asked-xml",
            template: ungrouped,
            asks_for: Some(format!("'{XML_CONTENT_TYPE}'")),
        },
    )
    .await;
    let served_unasked = queue_method(
        &router,
        &deployed,
        &Configured {
            part: "served-unasked",
            template: &grouped,
            asks_for: None,
        },
    )
    .await;
    // The ask read off the CALL rather than fixed by the configuration: the header the method
    // declares, which a client may or may not send.
    let served_mapped = queue_method(
        &router,
        &deployed,
        &Configured {
            part: "served-mapped",
            template: &grouped,
            asks_for: Some(format!("method.request.header.{ASK_HEADER}")),
        },
    )
    .await;

    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    let missing_group = Some((
        MISSING_PARAMETER.to_string(),
        missing_parameter_sentence("MessageGroupId"),
    ));
    let rows: Vec<Row> = vec![
        Row {
            case: "a refusal placed with no ask of its own",
            route: refused_unasked,
            asked: None,
            body: "the first order",
            status: 400,
            as_json: true,
            refusal: missing_group.clone(),
        },
        Row {
            case: "a refusal, asked for as JSON by the configuration",
            route: refused_asked,
            asked: None,
            body: "the second order",
            status: 400,
            as_json: true,
            refusal: missing_group.clone(),
        },
        Row {
            case: "a refusal whose configuration asks for the form's own XML",
            route: refused_asked_xml,
            asked: None,
            body: "the third order",
            status: 400,
            as_json: false,
            refusal: missing_group.clone(),
        },
        Row {
            case: "a served send placed with no ask of its own",
            route: served_unasked,
            asked: None,
            body: "the grouped order",
            status: 200,
            as_json: true,
            refusal: None,
        },
        Row {
            case: "a served send whose ask the call itself carries",
            route: served_mapped.clone(),
            asked: Some(XML_CONTENT_TYPE),
            body: "the xml-ask order",
            status: 200,
            as_json: false,
            refusal: None,
        },
        Row {
            case: "a served send whose ask the call does not carry",
            route: served_mapped,
            asked: None,
            body: "the unasked order",
            status: 200,
            as_json: true,
            refusal: None,
        },
    ];

    for row in &rows {
        let answered = invoke(&router, &api, &row.route, row.body, row.asked).await;
        let text = &answered.text;
        let owed_media_type = match row.as_json {
            true => JSON_CONTENT_TYPE,
            false => XML_CONTENT_TYPE,
        };
        assert_eq!(
            (answered.status, answered.content_type.as_deref()),
            (row.status, Some(owed_media_type)),
            "case {:?}: expected HTTP {} and the media type the configuration asked for, got \
             {} with {:?} and {text:?}",
            row.case,
            row.status,
            answered.status,
            answered.content_type
        );
        match &row.refusal {
            // A refusal: the fault side, the legacy query code and the sentence, read out of
            // the envelope with the parser the serialization owes.
            Some((code, sentence)) => {
                let read = match row.as_json {
                    true => {
                        let document = crate::sqs_query_documents::document(row.case, text);
                        let member = |name: &str| {
                            document["Error"][name]
                                .as_str()
                                .unwrap_or_default()
                                .to_string()
                        };
                        (
                            member("Type"),
                            member("Code"),
                            member("Message"),
                            document["RequestId"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    }
                    false => {
                        assert!(
                            text.contains("<ErrorResponse"),
                            "case {:?}: expected the envelope that protocol words a failure \
                             in, got {text:?}",
                            row.case
                        );
                        (
                            crate::query_wire::element(text, "Type"),
                            crate::query_wire::element(text, "Code"),
                            crate::query_wire::element(text, "Message"),
                            crate::query_wire::opt_element(text, "RequestId").unwrap_or_default(),
                        )
                    }
                };
                assert_eq!(
                    (read.0.as_str(), read.1.as_str(), read.2.as_str()),
                    (SENDER_FAULT, code.as_str(), sentence.as_str()),
                    "case {:?}: expected the fault, the class and the sentence that api words \
                     this refusal with, got {text:?}",
                    row.case
                );
                assert!(
                    !read.3.is_empty(),
                    "case {:?}: expected the document to name the request, got {text:?}",
                    row.case
                );
            }
            // A served send: the id the queue minted and the digest of the body, under the
            // operation's own envelope.
            None => {
                let (message_id, digest) = match row.as_json {
                    true => {
                        let document = crate::sqs_query_documents::document(row.case, text);
                        let result = &document["SendMessageResponse"]["SendMessageResult"];
                        (
                            result["MessageId"].as_str().unwrap_or_default().to_string(),
                            result["MD5OfMessageBody"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    }
                    false => {
                        assert!(
                            text.contains("<SendMessageResponse"),
                            "case {:?}: expected the operation's own response element, got \
                             {text:?}",
                            row.case
                        );
                        (
                            crate::query_wire::element(text, "MessageId"),
                            crate::query_wire::element(text, "MD5OfMessageBody"),
                        )
                    }
                };
                assert!(
                    !message_id.is_empty() && !digest.is_empty(),
                    "case {:?}: expected the id the queue minted and the digest of the body, \
                     got {text:?}",
                    row.case
                );
            }
        }
    }

    // What the queue HOLDS: the messages the SERVED rows sent and nothing else, because a
    // refused call enqueues nothing — whichever serialization its refusal was carried in.
    let held = sqs(
        &router,
        "the FIFO queue after every row",
        "ReceiveMessage",
        &json!({ "QueueUrl": fifo_url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    let mut bodies: Vec<String> = held
        .get("Messages")
        .and_then(Value::as_array)
        .map(|messages| {
            messages
                .iter()
                .filter_map(|message| message.get("Body").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    bodies.sort();
    let mut owed = vec![
        "the grouped order".to_string(),
        "the xml-ask order".to_string(),
        "the unasked order".to_string(),
    ];
    owed.sort();
    assert_eq!(
        bodies, owed,
        "expected only the messages the served rows sent, got {held}"
    );
}
