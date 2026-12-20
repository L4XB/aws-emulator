// SPDX-License-Identifier: CC0-1.0

//! The operation a request ADDRESSED when the REST route lookup matched it to no operation
//! at all, only because a `@required` query-bound member of that route is absent.
//!
//! RULE: a request whose method and path are the ones an operation of this service binds IS
//! that operation's request. A member that operation requires in the query string and the
//! request does not carry is a statement about the REQUEST — this service's modelled
//! `ValidationException` (HTTP 400) naming the absent member, exactly as a required member
//! absent from a BODY is already answered — and never a report that the operation is not
//! implemented.
//!
//! WHY it has to be answered here: every `@required` `@httpQuery` / `@httpHeader` member is
//! part of the ROUTE the framework matches, so a candidate route whose required binding the
//! request does not carry is not selected at all (`route_lookup`,
//! `vendor/smithy-schema-server/src/rest_xml.rs`, which this model's `restJson1` protocol
//! routes through). That rule exists to tell several operations apart on ONE method + URI
//! template by the shape of the request; it picks BETWEEN operations and cannot un-name the
//! only operation a route has. With no route selected the request falls to the
//! unknown-operation tail, which for a REST envelope is HTTP 501 `NotImplemented` — the
//! claim that nobody has written the operation yet ([`crate::scaffolded`], whose doc says
//! that claim must not answer a bad request), and a class an SDK retry policy keeps
//! retrying.
//!
//! Naming the operation from [`smithy_server_runtime::Service::override_operation`] hands
//! such a request to the operation it addressed, so the centralized request walk's own
//! boundary refuses it: the generated input carries the model's `@required` members as
//! non-optional fields, so the codec that cannot build one reports the member it stopped at
//! and the framework words it in this service's envelope (HTTP 400, `ValidationException`,
//! `1 validation error detected: Value null at '<member>' failed to satisfy constraint:
//! Member must not be null`). The handler never runs, so a refused request writes nothing.
//!
//! NOTHING about a route is written down here. Which requests an operation addresses is read
//! off that operation's own generated input schema — which carries its `@http` method and
//! URI pattern — by the shared reader every service with such a route uses
//! ([`::service_common::addresses_modeled_http_route`]), and the operation is then taken
//! from the generated routing table under its own `Operation::NAME`, so this layer and that
//! table cannot disagree about which requests the table already resolves.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_schema::Schema;
use smithy_server_runtime::{ErasedOperation, ErasedServiceDefinition, Operation};

/// The operations of this service whose model binds a `@required` member to the query
/// string, as `(the operation's name, its generated input schema)`.
///
/// Source: the model. `smithy_query(query="shape",shape="GetFileRequest,GetFolderRequest,
/// ListGitBranchesRequest,ListRepositoriesRequest,DeleteGitConnectionRequest,
/// GetApiKeyRequest,GetRestoreWindowRequest,ListApiKeysRequest,ListPlanViolationsRequest,
/// DeleteEnvironmentVariablesRequest,UntagResourceRequest")` reports a member that is both
/// `required` and carries `httpQuery` on each of them; no operation of this model requires
/// a header-bound member. The crate's own suite walks the model for this class and fails on
/// an operation missing from these rows, so the model is what keeps the list whole.
///
/// The row holds no method, no URI pattern and no parameter name: those come off the schema
/// and out of the routing table, so an entry cannot fall out of step with the model. An
/// operation the model adds to this class is one row.
const ROUTES_WITH_REQUIRED_QUERY: &[(&str, &Schema)] = &[
    (
        <crate::ops::delete_environment_variables::DeleteEnvironmentVariables<()> as Operation>::NAME,
        crate::ops::types::DELETE_ENVIRONMENT_VARIABLES_INPUT_SCHEMA,
    ),
    (
        <crate::ops::delete_git_connection::DeleteGitConnection<()> as Operation>::NAME,
        crate::ops::types::DELETE_GIT_CONNECTION_INPUT_SCHEMA,
    ),
    (
        <crate::ops::get_api_key::GetApiKey<()> as Operation>::NAME,
        crate::ops::types::GET_API_KEY_INPUT_SCHEMA,
    ),
    (
        <crate::ops::get_file::GetFile<()> as Operation>::NAME,
        crate::ops::types::GET_FILE_INPUT_SCHEMA,
    ),
    (
        <crate::ops::get_folder::GetFolder<()> as Operation>::NAME,
        crate::ops::types::GET_FOLDER_INPUT_SCHEMA,
    ),
    (
        <crate::ops::get_restore_window::GetRestoreWindow<()> as Operation>::NAME,
        crate::ops::types::GET_RESTORE_WINDOW_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_api_keys::ListApiKeys<()> as Operation>::NAME,
        crate::ops::types::LIST_API_KEYS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_git_branches::ListGitBranches<()> as Operation>::NAME,
        crate::ops::types::LIST_GIT_BRANCHES_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_plan_violations::ListPlanViolations<()> as Operation>::NAME,
        crate::ops::types::LIST_PLAN_VIOLATIONS_INPUT_SCHEMA,
    ),
    (
        <crate::ops::list_repositories::ListRepositories<()> as Operation>::NAME,
        crate::ops::types::LIST_REPOSITORIES_INPUT_SCHEMA,
    ),
    (
        <crate::ops::untag_resource::UntagResource<()> as Operation>::NAME,
        crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ),
];

/// The operation `req` addressed, taken from the generated routing table — or `None` for
/// every other request, which keeps the answer it already had.
///
/// Asked from [`smithy_server_runtime::Service::override_operation`]. The routing key is
/// consulted FIRST and a request it names an operation for is left alone, so nothing that
/// routes today routes differently: this reads only the requests that would otherwise be
/// answered as naming no operation at all. The operation comes out of the table, so it is
/// the same instance — over the same shared engine, declaring the same auth schemes — the
/// table would have served had the request carried the member.
pub(crate) fn addressed_route<'a>(
    definition: &'a dyn ErasedServiceDefinition,
    req: &RtRequest,
) -> Option<&'a dyn ErasedOperation> {
    if definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .is_ok()
    {
        return None;
    }
    let (operation, _) = ROUTES_WITH_REQUIRED_QUERY
        .iter()
        .find(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))?;
    definition.routing_table().get(operation)
}

/// The operations [`addressed_route`] can name, for the suite that checks this list against
/// the model.
pub fn operations_with_required_query() -> impl Iterator<Item = &'static str> {
    ROUTES_WITH_REQUIRED_QUERY.iter().map(|(name, _)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_types::body::SdkBody;

    /// A request to `method` `uri` carrying no body.
    fn request(method: &str, uri: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::empty());
        req.set_method(method).expect("a valid method");
        req.set_uri(uri).expect("a valid uri");
        req
    }

    /// Whether `req` addresses the route of one operation of the table — the question
    /// [`addressed_route`] asks once the routing key has named nothing.
    fn addresses_a_required_query_route(req: &RtRequest) -> bool {
        ROUTES_WITH_REQUIRED_QUERY
            .iter()
            .any(|(_, schema)| ::service_common::addresses_modeled_http_route(req, schema))
    }

    /// RULE: the route is read off the model, so exactly the method and the path shape each
    /// `@http` trait binds are addressed — whatever the query string, and no other method,
    /// depth or path.
    #[test]
    fn only_the_modelled_method_and_path_of_a_route_are_addressed() {
        for (case, method, uri, expected) in [
            ("the file route with no query string", "GET", "/git-connections/file", true),
            (
                "the file route carrying only some of its required parameters",
                "GET",
                "/git-connections/file?provider=GITHUB&owner=an-org",
                true,
            ),
            (
                "the file route carrying every required parameter",
                "GET",
                "/git-connections/file?provider=GITHUB&owner=an-org&repositoryPath=an-org/an-app\
                 &filePath=package.json&branch=main",
                true,
            ),
            (
                "an absolute-form request target, the form an AWS SDK sends",
                "GET",
                "https://localhost:9297/git-connections/file",
                true,
            ),
            ("the folder route of the same plane", "GET", "/git-connections/folder", true),
            ("a labelled route of this model", "DELETE", "/tags/an-arn", true),
            (
                "a labelled route reached through its own labels",
                "DELETE",
                "/apps/an-app/environments/an-environment/environment-variables",
                true,
            ),
            // Negative rows: a request that addresses no route of this class keeps the
            // answer it already had, so the rule cannot turn every unrouted request into a
            // refusal.
            ("the writer of the file route's path", "POST", "/git-connections/file", false),
            ("a path no route of this model binds", "GET", "/git-connections/files", false),
            (
                "a segment past the file route's path",
                "GET",
                "/git-connections/file/extra",
                false,
            ),
            ("the collection path with no label", "DELETE", "/tags", false),
            (
                "a route of this model that requires no query-bound member",
                "GET",
                "/git-connections/connections",
                false,
            ),
        ] {
            let addressed = addresses_a_required_query_route(&request(method, uri));
            assert_eq!(
                addressed, expected,
                "case {case:?} ({method} {uri}): expected addressed={expected}, got {addressed}"
            );
        }
    }
}
