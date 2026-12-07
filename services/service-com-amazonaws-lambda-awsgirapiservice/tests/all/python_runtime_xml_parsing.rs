// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for PARSING AN XML DOCUMENT from a Python handler, with the standard
//! library alone.
//!
//! RULE: the managed Python runtime ships the whole standard library, so a handler that
//! parses a document with the XML modules the library is built over — `xml.etree.ElementTree`,
//! `xml.dom.minidom` and `xml.sax`, each of which parses through `xml.parsers.expat` — reads
//! the document it was handed rather than failing on an import. The runtime of this emulator
//! REGISTERS the extension those modules are written over
//! (`state::execution::python::ALLOWED_NATIVE_MODULES`), because parsing text reaches nothing
//! outside this process.
//!
//! The rows differ along what the rule generalises over: WHICH of the standard library's XML
//! entry points the handler parses with, what it reads out of the document (an element's text,
//! an attribute, a child element's text, how many elements a tag has) and what shape the
//! document takes (an empty root, a predefined entity in a child's text, elements nested two
//! deep, several children under one tag).
//!
//! Each verdict is a consequence of the handler having RUN: the value asserted is one the
//! parse produced, read out of the payload the invocation answered.

use std::io::Write as _;
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::make_activation_due;

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A SigV4 credential scope naming this service's signing name. Nothing in it is verified:
/// the harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime every function below is created with, and the handler its package exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The document every row parses: an Amazon S3 error body, which is the document a handler
/// reading a refused request's answer parses.
const DOCUMENT: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
     <Error kind=\"client\">\
     <Code>SignatureDoesNotMatch</Code>\
     <Message>The request signature we calculated does not match</Message>\
     <Resource>/probe/object.txt</Resource>\
     <Resource>/probe/other.txt</Resource>\
     </Error>";

/// The handler every row runs: it parses [`DOCUMENT`] with the entry point the event names and
/// answers what the parse produced.
const HANDLER_SOURCE: &str = r#"
import xml.dom.minidom
import xml.etree.ElementTree as ET
import xml.sax
import xml.sax.handler


class Collect(xml.sax.handler.ContentHandler):
    def __init__(self):
        self.tags = []
        self.text = []
        self.inside = False

    def startElement(self, name, attrs):
        self.tags.append(name)
        self.inside = name == "Code"

    def endElement(self, name):
        self.inside = False

    def characters(self, content):
        if self.inside:
            self.text.append(content)


def lambda_handler(event, context):
    document = event["document"]
    with_what = event["with"]
    if with_what == "element_tree":
        root = ET.fromstring(document)
        return {
            "tag": root.tag,
            "attribute": root.get("kind"),
            "code": root.find("Code").text,
            "resources": len(root.findall("Resource")),
        }
    if with_what == "minidom":
        parsed = xml.dom.minidom.parseString(document)
        root = parsed.documentElement
        return {
            "tag": root.tagName,
            "attribute": root.getAttribute("kind"),
            "code": root.getElementsByTagName("Code")[0].firstChild.data,
            "resources": len(root.getElementsByTagName("Resource")),
        }
    if with_what == "sax":
        collector = Collect()
        xml.sax.parseString(document.encode(), collector)
        return {
            "tag": collector.tags[0],
            "code": "".join(collector.text),
            "resources": collector.tags.count("Resource"),
        }
    if with_what == "etree_shape":
        root = ET.fromstring(document)
        return {
            "tag": root.tag,
            "children": len(list(root)),
            "text": "".join(root.itertext()).strip(),
        }
    raise ValueError("no such entry point: " + repr(with_what))
"#;

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }
}

/// Lambda alone on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_vec()))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A .zip deployment package holding `source` as `lambda_function.py`.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A function whose package RUNS [`HANDLER_SOURCE`], with the provisioning the create owes
/// brought FORWARD rather than slept through.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &serde_json::to_vec(&json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 10,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        }))
        .expect("the create body serializes"),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} answered {} {}",
        created.status,
        created.text()
    );
    make_activation_due(engine);
}

/// RULE: a handler parses an XML document with the standard library's own XML entry points,
/// whichever of them it reaches for.
#[tokio::test]
async fn a_handler_parses_an_xml_document_with_the_standard_library() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "xml-parsing-probe";
    given_function(&router, &engine, function).await;

    // (case, the entry point the handler parses with, the document it parses, what the parse
    // must produce)
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "the element tree",
            "element_tree",
            DOCUMENT,
            json!({
                "tag": "Error",
                "attribute": "client",
                "code": "SignatureDoesNotMatch",
                "resources": 2,
            }),
        ),
        (
            "the document object model",
            "minidom",
            DOCUMENT,
            json!({
                "tag": "Error",
                "attribute": "client",
                "code": "SignatureDoesNotMatch",
                "resources": 2,
            }),
        ),
        (
            "the event-driven parser",
            "sax",
            DOCUMENT,
            json!({
                "tag": "Error",
                "code": "SignatureDoesNotMatch",
                "resources": 2,
            }),
        ),
    ];

    for (case, with_what, document, expected) in rows {
        let answered = call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            &serde_json::to_vec(&json!({ "document": document, "with": with_what }))
                .expect("the event serializes"),
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected 200, got {} {}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.header("x-amz-function-error"),
            None,
            "case {case:?}: the handler must parse the document, got the error document {}",
            answered.text()
        );
        assert_eq!(
            answered.json(),
            *expected,
            "case {case:?}: expected {expected}, got {}",
            answered.text()
        );
    }
}

/// RULE, over the DOCUMENTS a handler is handed: what the parse answers is read out of the
/// document itself, whatever shape the document takes.
#[tokio::test]
async fn the_parse_reports_what_the_document_itself_carries() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "xml-document-shapes-probe";
    given_function(&router, &engine, function).await;

    // (case, the document the handler is handed, the root's tag, how many children it has,
    // and the text its elements carry together)
    let rows: &[(&str, &str, &str, u64, &str)] = &[
        (
            "a root with one child",
            "<Error><Code>AccessDenied</Code></Error>",
            "Error",
            1,
            "AccessDenied",
        ),
        ("an empty root", "<Error/>", "Error", 0, ""),
        (
            "a child whose text carries a predefined entity",
            "<Error><Message>one &amp; another</Message></Error>",
            "Error",
            1,
            "one & another",
        ),
        (
            "elements nested two deep",
            "<Error><Detail><Cause>upstream</Cause></Detail></Error>",
            "Error",
            1,
            "upstream",
        ),
        (
            "a root carrying several children",
            "<Error><Code>A</Code><Code>B</Code><Code>C</Code></Error>",
            "Error",
            3,
            "ABC",
        ),
    ];

    for (case, document, tag, children, text) in rows {
        let answered = call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/invocations"),
            &serde_json::to_vec(&json!({ "document": document, "with": "etree_shape" }))
                .expect("the event serializes"),
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected 200, got {} {}",
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.header("x-amz-function-error"),
            None,
            "case {case:?}: the handler must parse the document, got the error document {}",
            answered.text()
        );
        let expected = json!({ "tag": tag, "children": children, "text": text });
        assert_eq!(
            answered.json(),
            expected,
            "case {case:?}: expected {expected}, got {}",
            answered.text()
        );
    }
}
