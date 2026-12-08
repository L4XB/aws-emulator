// SPDX-License-Identifier: CC0-1.0

//! The REQUEST LINE this endpoint's dataset LIST operations are addressed by, beside the
//! one this crate's model snapshot binds for each of them.
//!
//! The snapshot binds every dataset listing as `POST <collection>/list`
//! (`smithy_query(query="operation",
//! operation="ListDatasets,ListDatasetVersions,ListDatasetExamples")` — `POST
//! /datasets/list`, `POST /datasets/{datasetId}/versions/list`, `POST
//! /datasets/{datasetId}/examples/list`), while a client of this endpoint reads the same
//! three collections the way a REST collection is read: `GET <collection>` — `GET
//! /datasets`, `GET /datasets/{datasetId}/versions`, `GET /datasets/{datasetId}/examples`.
//! Both address ONE operation of this service, so both are served by it: a listing is a
//! read of a collection, and which of the two request lines a client was generated for
//! cannot change whether the collection can be enumerated at all.
//!
//! Nothing about a route is transcribed here. Each collection read is derived from the
//! operation's OWN `@http` binding — the modelled URI with its trailing `list` segment
//! dropped — so a route renamed in the model takes its collection read with it rather than
//! leaving a literal behind, and the match is made by the tree's one URI-pattern matcher
//! (`service_common::path_matches_http_uri`).
//!
//! HOW it is served: the request is re-presented as the modelled one
//! ([`as_modelled_request`]) and handed to the operation the service already serves under
//! that route ([`CollectionRead`]), so deserialization, this service's refusal wording, its
//! authorization gate, the handler and the response serializer are the ones every other
//! request of that operation goes through. Only the request LINE is rewritten, and only on
//! the dispatched copy: the [`OperationContext`] still carries the parts the client sent.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The three operations whose collection is read at a second request line, named by their
/// own input schemas so the route itself is always the model's.
static COLLECTION_LISTINGS: &[&Schema] = &[
    crate::ops::types::LIST_DATASETS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATASET_VERSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATASET_EXAMPLES_INPUT_SCHEMA,
];

/// The method a collection read is made with.
const COLLECTION_READ_METHOD: &str = "GET";

/// The trailing segment the modelled listing route carries and its collection read does
/// not.
const LIST_SEGMENT: &str = "list";

/// Which of a listing's members a collection read carries as a QUERY parameter, each with
/// the JSON form the modelled request states it in.
///
/// The modelled requests take all three in the body (`smithy_query(query="operation",
/// operation="ListDatasets,ListDatasetVersions,ListDatasetExamples")`: `maxResults` targets
/// `Integer`, `nextToken` and `datasetVersion` target strings), so a value a collection read
/// put in the query is moved into the body it belongs to rather than dropped — a page size
/// and a continuation token are what a caller pages a collection with, and a listing that
/// ignored them would answer the first page for every request. A member no collection read
/// carries is simply absent, exactly as it is on the modelled route.
const QUERY_BORNE_MEMBERS: &[(&str, MemberForm)] = &[
    ("maxResults", MemberForm::Number),
    ("nextToken", MemberForm::Text),
    ("datasetVersion", MemberForm::Text),
];

/// The JSON form a member moved out of the query is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MemberForm {
    /// A number, as the modelled `Integer` member takes it.
    Number,
    /// A string.
    Text,
}

/// The modelled listing path `method` + `path` addresses as a collection read, or `None`
/// when it addresses none.
///
/// The returned path is the request's own path with the modelled route's trailing `list`
/// segment appended, so every `@httpLabel` of the modelled route is filled with the value
/// the request carried at that segment.
pub(crate) fn addressed(method: &str, path: &str) -> Option<String> {
    if !method.eq_ignore_ascii_case(COLLECTION_READ_METHOD) {
        return None;
    }
    let path = path.trim_end_matches('/');
    COLLECTION_LISTINGS.iter().find_map(|schema| {
        let binding = schema.http()?;
        let collection = binding
            .uri()
            .trim_end_matches('/')
            .strip_suffix(LIST_SEGMENT)?
            .trim_end_matches('/');
        ::service_common::path_matches_http_uri(collection, path)
            .then(|| format!("{path}/{LIST_SEGMENT}"))
    })
}

/// `req`, a collection read, as the modelled listing request it addresses: the modelled
/// method and path, and the members the read carried in its query moved into the body the
/// modelled request takes them in.
///
/// `None` when `req` addresses no collection read, or when the re-presented request line is
/// not one the runtime API accepts — which the caller answers exactly as the framework
/// answers a request that named no modelled operation, rather than serving an operation a
/// request it never received.
pub(crate) fn as_modelled_request(req: &RtRequest) -> Option<RtRequest> {
    let path = ::service_common::uri_path(req.uri());
    let modelled = addressed(req.method(), path)?;
    let body = body_from_query(query_of(req.uri()));
    let mut out = RtRequest::new(::aws_smithy_types::body::SdkBody::from(body.clone()));
    out.set_uri(modelled.as_str()).ok()?;
    out.set_method("POST").ok()?;
    for (name, value) in req.headers().iter() {
        // `append`, not `insert`: a repeated or multi-valued header must keep every value,
        // exactly as the router's own request rebuild does.
        out.headers_mut().append(name.to_string(), value.to_string());
    }
    // The body is this request's own, so the headers that DESCRIBE a body are this
    // request's too, whatever the collection read carried.
    out.headers_mut().insert("content-type", "application/json");
    out.headers_mut()
        .insert("content-length", body.len().to_string());
    Some(out)
}

/// The query string of `uri`, empty when it carries none.
fn query_of(uri: &str) -> &str {
    uri.split_once('?').map_or("", |(_, query)| query)
}

/// The modelled request's body for a collection read whose query carried `query`: a JSON
/// object holding each [`QUERY_BORNE_MEMBERS`] member the query bound, in that member's own
/// form, and nothing else.
fn body_from_query(query: &str) -> Vec<u8> {
    let mut members = ::serde_json::Map::new();
    for (member, form) in QUERY_BORNE_MEMBERS {
        let Some(bound) = ::service_common::bound_query_parameter(query, member) else {
            continue;
        };
        let value = match form {
            // A value outside the member's own form is left for the modelled walk to
            // refuse: it is passed through as the text the caller sent rather than
            // silently dropped.
            MemberForm::Number => bound
                .parse::<i64>()
                .map_or_else(|_| ::serde_json::Value::String(bound.clone()), |number| {
                    ::serde_json::Value::from(number)
                }),
            MemberForm::Text => ::serde_json::Value::String(bound.clone()),
        };
        members.insert((*member).to_string(), value);
    }
    ::serde_json::Value::Object(members).to_string().into_bytes()
}

/// Serves a collection read with the operation this service already serves the modelled
/// listing route with.
///
/// Holds nothing: the operation is the one the service names for the re-presented request
/// ([`Service::override_operation`]), so the wrapping every modelled operation of this
/// service is served behind — its authorization gate and its refusal wording — applies to a
/// collection read exactly as it does to the modelled form, and this file cannot grow a
/// second copy of either.
#[derive(Debug, Default)]
pub(crate) struct CollectionRead;

impl ErasedOperation for CollectionRead {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let Some(modelled) = as_modelled_request(req) else {
                return svc.definition().routing_error_response(req);
            };
            // The re-presented request is the modelled POST, which no collection read
            // matches, so this resolves the listing operation itself and never this
            // adapter again.
            match svc.override_operation(&modelled) {
                Some(operation) => operation.run(svc, &modelled, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    //! What the mapping has to be true of, read off the model rather than off a request.
    //! The end-to-end half — that a collection read answers the same page the modelled
    //! route does — is `tests/all/dataset_collection_reads.rs`.

    use super::*;

    /// Every modelled listing of the family is reachable as the collection read of the
    /// path it lists, with the route taken from the model rather than written here.
    #[test]
    fn every_listing_is_addressed_by_the_collection_it_lists() {
        for schema in COLLECTION_LISTINGS {
            let binding = schema.http().expect("the model binds the listing a route");
            let modelled = binding.uri().to_string();
            let collection = modelled
                .strip_suffix(&format!("/{LIST_SEGMENT}"))
                .expect("a listing route ends in the list segment");
            // The labels filled with a value of their own, as a request carries them.
            let filled: Vec<String> = collection
                .trim_matches('/')
                .split('/')
                .map(|segment| {
                    if segment.starts_with('{') {
                        "d-0123456789".to_string()
                    } else {
                        segment.to_string()
                    }
                })
                .collect();
            let path = format!("/{}", filled.join("/"));
            assert_eq!(
                addressed("GET", &path).as_deref(),
                Some(format!("{path}/{LIST_SEGMENT}").as_str()),
                "case {modelled:?}: the collection read must name the modelled listing, got {:?}",
                addressed("GET", &path)
            );
            // The modelled request line itself is NOT a collection read: it resolves
            // through the generated table, so the adapter can never re-enter itself.
            assert_eq!(
                addressed(binding.method(), &format!("{path}/{LIST_SEGMENT}")),
                None,
                "case {modelled:?}: the modelled route must not be read as a collection read"
            );
        }
    }

    /// A path of another family, and a method that is not a read, address nothing here.
    #[test]
    fn nothing_else_is_addressed_as_a_collection_read() {
        let rows = [
            ("GET", "/memories"),
            ("GET", "/datasets/d-1/generations"),
            ("POST", "/datasets"),
            ("DELETE", "/datasets/d-1"),
            ("GET", "/datasets/d-1/versions/extra"),
        ];
        for (method, path) in rows {
            assert_eq!(
                addressed(method, path),
                None,
                "case {method} {path}: must address no collection read, got {:?}",
                addressed(method, path)
            );
        }
    }

    /// The members a collection read carries in its query are moved into the body in the
    /// form the modelled request states them in, and nothing else is.
    #[test]
    fn the_query_borne_members_are_moved_into_the_modelled_body() {
        let rows = [
            ("", "{}"),
            ("maxResults=25", "{\"maxResults\":25}"),
            ("nextToken=abc", "{\"nextToken\":\"abc\"}"),
            ("datasetVersion=3", "{\"datasetVersion\":\"3\"}"),
            (
                "maxResults=2&nextToken=t%2Fk",
                "{\"maxResults\":2,\"nextToken\":\"t/k\"}",
            ),
            ("filter=ignored", "{}"),
            ("maxResults=many", "{\"maxResults\":\"many\"}"),
        ];
        for (query, expected) in rows {
            let body = String::from_utf8(body_from_query(query)).expect("the body is text");
            assert_eq!(
                body, expected,
                "case {query:?}: expected body {expected}, got {body}"
            );
        }
    }
}
