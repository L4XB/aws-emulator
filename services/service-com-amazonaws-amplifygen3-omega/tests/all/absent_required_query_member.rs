// SPDX-License-Identifier: CC0-1.0

//! A request that leaves out a member its operation requires in the QUERY STRING, end to
//! end over HTTP, on every route of this model that binds one.
//!
//! The RULE under test: a request whose method and path are the ones an operation of this
//! service binds IS that operation's request, so a `@required` request-observable member it
//! does not carry is a statement about the REQUEST — this service's `ValidationException`
//! (HTTP 400) in the framework's own absent-member sentence, naming the member — and never
//! a report that the operation is not implemented (the framework's unknown-operation 501,
//! which for a REST envelope says `operation <METHOD> <PATH> is not implemented in this
//! emulator`). The framework's required-binding check exists to tell several operations
//! apart on ONE method + URI template by the shape of the request (`route_lookup`,
//! `vendor/smithy-schema-server/src/rest_xml.rs`); it picks BETWEEN operations and cannot
//! un-name the only operation a route has. Because such a request is refused before any
//! handler runs, it also changes nothing a later caller sees.
//!
//! The rows are DERIVED FROM THE MODEL rather than written out here: the suite walks this
//! service's own Smithy model for every operation whose input binds a `@required` member to
//! the query string or to a header, so the class is covered whole and an operation the
//! model adds to it is covered the day it arrives. They span what the rule generalises over:
//! the HTTP method (GET and DELETE), the member's type (a string, an ARN, an enum, a list),
//! how many required parameters the route has (one, two and five), and whether the route
//! also carries path labels (none, one, two, and a labelled ARN).
//!
//! The negative rows matter as much: a request that addresses NO route of this service — an
//! unknown path, a path one segment past a route's, a method the route does not have —
//! keeps the protocol's own routing answer, so the rule cannot turn every unrouted request
//! into a refusal.
//!
//! The absent-member sentence is the FRAMEWORK's own
//! (`aws_smithy_schema_server::missing_member_message`), so the clause each row expects is
//! built from its published form rather than from a copy of the handler's wording.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use service_com_amazonaws_amplifygen3_omega::service::required_query_route::operations_with_required_query;

use crate::git_repository_file_read::{percent_encoded, Emulator};

/// This service's Smithy model, so the routes below are the model's own rather than a copy
/// of them that can drift.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-amplifygen3-omega.json"
));

/// The operations this model binds a `@required` member to the query string on, asserted to
/// be what the walk below finds, so a walk that silently stopped finding routes cannot pass
/// for a fix (`smithy_query(query="shape",shape="GetFileRequest,GetFolderRequest,
/// ListGitBranchesRequest,ListRepositoriesRequest,DeleteGitConnectionRequest,
/// GetApiKeyRequest,GetRestoreWindowRequest,ListApiKeysRequest,ListPlanViolationsRequest,
/// DeleteEnvironmentVariablesRequest,UntagResourceRequest")`).
const KNOWN_OPERATIONS: &[&str] = &[
    "DeleteEnvironmentVariables",
    "DeleteGitConnection",
    "GetApiKey",
    "GetFile",
    "GetFolder",
    "GetRestoreWindow",
    "ListApiKeys",
    "ListGitBranches",
    "ListPlanViolations",
    "ListRepositories",
    "UntagResource",
];

/// One route of this service whose input binds a `@required` member to the query string or
/// to a header, as this model declares it.
#[derive(Debug)]
struct RequiredBindingRoute {
    /// The operation's shape name.
    operation: String,
    /// Its `@http` method.
    method: String,
    /// Its `@http` URI pattern, labels unfilled.
    uri: String,
    /// Each `@required` member bound to the query string: the parameter name on the wire
    /// and the member path a refusal names it by.
    query: Vec<(String, String)>,
    /// Each `@required` member bound to a header, named the same way.
    headers: Vec<(String, String)>,
}

impl RequiredBindingRoute {
    /// This route's path, with every `@httpLabel` placeholder filled by a value a caller
    /// could send.
    fn path(&self) -> String {
        let (path, _query) = self
            .uri
            .split_once('?')
            .unwrap_or((self.uri.as_str(), ""));
        path.split('/')
            .map(|segment| match segment.strip_prefix('{') {
                Some(label) => percent_encoded(label_value(label.trim_end_matches(['}', '+']))),
                None => segment.to_string(),
            })
            .collect::<Vec<String>>()
            .join("/")
    }

    /// This route's request target, carrying every required query parameter except
    /// `omitted`.
    fn target(&self, omitted: Option<&str>) -> String {
        let query: Vec<String> = self
            .query
            .iter()
            .filter(|(name, _)| Some(name.as_str()) != omitted)
            .map(|(name, _)| format!("{name}={}", percent_encoded("a-value")))
            .collect();
        let path = self.path();
        if query.is_empty() {
            path
        } else {
            format!("{path}?{}", query.join("&"))
        }
    }
}

/// A value a caller could send for the `@httpLabel` member `label`.
///
/// Only the SHAPE of the path matters to the rule under test — a label value outside what
/// its member declares is refused by the boundary, which is still a refusal and not a
/// routing failure — so one filler per label of this model is enough.
fn label_value(label: &str) -> &'static str {
    match label {
        "resourceArn" => "arn:aws:amplifygen3:us-east-1:000000000000:app/an-app",
        _ => "an-app",
    }
}

/// The member path a refusal names the Smithy member `member_name` by: its name with the
/// first character lowercased, which is the casing the envelope uses.
fn member_path(member_name: &str) -> String {
    let mut characters = member_name.chars();
    match characters.next() {
        Some(first) => first.to_lowercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// Every route of this model whose input binds a `@required` member to the query string or
/// to a header, in operation order.
///
/// Read off the model: an operation shape carrying `@http`, whose input declares a member
/// with `smithy.api#required` and either `smithy.api#httpQuery` or `smithy.api#httpHeader`.
/// Nothing about the route is written out here, so a model that moves a route, renames a
/// parameter or adds an operation to this class moves the rows with it.
fn required_binding_routes() -> Vec<RequiredBindingRoute> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the model declares shapes")
        .clone();

    let mut routes: BTreeMap<String, RequiredBindingRoute> = BTreeMap::new();
    for (shape_id, shape) in &shapes {
        if shape["type"].as_str() != Some("operation") {
            continue;
        }
        let Some(http) = shape["traits"].get("smithy.api#http") else {
            continue;
        };
        let Some(input) = shape["input"]["target"]
            .as_str()
            .and_then(|target| shapes.get(target))
        else {
            continue;
        };
        let mut query: Vec<(String, String)> = Vec::new();
        let mut headers: Vec<(String, String)> = Vec::new();
        for (member_name, member) in input["members"].as_object().into_iter().flatten() {
            if member["traits"].get("smithy.api#required").is_none() {
                continue;
            }
            if let Some(parameter) = member["traits"]
                .get("smithy.api#httpQuery")
                .and_then(Value::as_str)
            {
                query.push((parameter.to_string(), member_path(member_name)));
            }
            if let Some(header) = member["traits"]
                .get("smithy.api#httpHeader")
                .and_then(Value::as_str)
            {
                headers.push((header.to_string(), member_path(member_name)));
            }
        }
        if query.is_empty() && headers.is_empty() {
            continue;
        }
        let operation = shape_id
            .rsplit('#')
            .next()
            .expect("a shape id names a shape")
            .to_string();
        routes.insert(
            operation.clone(),
            RequiredBindingRoute {
                operation,
                method: http["method"]
                    .as_str()
                    .expect("an @http trait names a method")
                    .to_string(),
                uri: http["uri"]
                    .as_str()
                    .expect("an @http trait names a URI")
                    .to_string(),
                query,
                headers,
            },
        );
    }
    routes.into_values().collect()
}

/// Whether `reply` is the framework's unknown-operation answer for `method` `path`: the
/// claim that no operation of this emulator is bound to that route.
fn is_unrouted(reply: &crate::git_repository_file_read::Reply, method: &str, path: &str) -> bool {
    reply.status == 501
        && reply.message() == format!("operation {method} {path} is not implemented in this emulator")
}

/// RULE: the class the crate serves ahead of the routing table is the class the MODEL
/// declares — every operation whose input requires a query-bound or header-bound member,
/// and no other.
#[test]
fn the_model_declares_exactly_the_routes_the_crate_serves() {
    let modelled: BTreeSet<String> = required_binding_routes()
        .into_iter()
        .map(|route| route.operation)
        .collect();
    let known: BTreeSet<String> = KNOWN_OPERATIONS.iter().map(|op| (*op).to_string()).collect();
    assert_eq!(
        modelled, known,
        "case \"the model's own class\": expected the operations this suite was written for, \
         got {modelled:?}"
    );
    let served: BTreeSet<String> = operations_with_required_query()
        .map(|op| op.to_string())
        .collect();
    assert_eq!(
        served, modelled,
        "case \"the class the crate serves\": expected every operation the model requires a \
         query-bound member on, got {served:?}"
    );
}

/// RULE: on every route of that class, a request leaving one required query parameter out
/// is refused as a bad request naming that member, and never answered as a route nobody
/// implemented.
#[tokio::test]
async fn a_request_missing_a_required_query_member_is_refused_as_a_bad_request() {
    let emulator = Emulator::new();
    let routes = required_binding_routes();
    assert!(
        !routes.is_empty(),
        "case \"the model's own class\": expected at least one route requiring a query-bound \
         member"
    );

    for route in &routes {
        let operation = &route.operation;
        assert!(
            route.headers.is_empty(),
            "case {operation:?}: this model declares no required header-bound member; the rows \
             below only omit query parameters, so one needs covering too: {:?}",
            route.headers
        );

        // Carrying every required parameter, the route resolves through the generated table
        // exactly as before: whatever that operation answers, it is not the claim that the
        // route is unimplemented.
        let target = route.target(None);
        let full = emulator.send(&route.method, &target).await;
        assert!(
            !is_unrouted(&full, &route.method, &route.path()),
            "case {operation:?} (every required parameter present): expected the route to \
             resolve, got {} {:?}",
            full.status,
            full.body
        );

        for (parameter, path) in &route.query {
            let case = format!("{operation} without {parameter}");
            let reply = emulator
                .send(&route.method, &route.target(Some(parameter)))
                .await;
            assert_eq!(
                (reply.status, reply.error_code.as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected HTTP 400 ValidationException, got {} {:?} {:?}",
                reply.status,
                reply.error_code,
                reply.body
            );
            let expected = format!(
                "Value null at '{path}' failed to satisfy constraint: Member must not be null"
            );
            let message = reply.message();
            assert!(
                message.contains(&expected),
                "case {case:?}: expected a message carrying {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE: a request that addresses no route of this model keeps the protocol's own routing
/// answer, so naming the operation a request addressed cannot swallow every unrouted
/// request.
#[tokio::test]
async fn a_request_addressing_no_route_keeps_the_routing_answer() {
    let emulator = Emulator::new();
    for (case, method, path) in [
        ("a path no route of this model binds", "GET", "/git-connections/files"),
        ("a segment past a route's path", "GET", "/git-connections/file/extra"),
        ("the writer of a read route's path", "POST", "/git-connections/file"),
        ("the reader of a writer route's path", "GET", "/git-connections/authorization/start"),
    ] {
        let reply = emulator.send(method, path).await;
        assert!(
            is_unrouted(&reply, method, path),
            "case {case:?}: expected the framework's unknown-operation answer, got {} {:?}",
            reply.status,
            reply.body
        );
    }
}
