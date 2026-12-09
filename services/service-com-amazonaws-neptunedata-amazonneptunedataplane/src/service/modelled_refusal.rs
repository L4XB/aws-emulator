// SPDX-License-Identifier: CC0-1.0

//! How a wrapper in front of an operation answers a refusal in one of that operation's own
//! MODELLED error shapes.
//!
//! An `override_operation` wrapper judges something about the request before the framework's
//! walk reads it (see [`super::graph_summary_mode`] and [`super::boolean_query_values`]), so
//! when the answer is a refusal it has to render that refusal itself. The rendering is the
//! same for every such wrapper and for every error shape: the SAME four facts the
//! framework's own error tail renders a modelled failure from — the error shape, its schema,
//! its wire code and its modelled HTTP status — put through this service's own protocol, so
//! the answer is the one the handler itself would have given. It lives here once so the
//! wrappers cannot drift apart in how they word the envelope.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::smithy_server_runtime::Service;

/// `refusal` as this service answers it: serialized into the modelled error envelope its
/// protocol declares, under `error_code` and `http_status`.
///
/// `req` is the request being refused: the framework's own renderer, the fallback when the
/// modelled shape cannot be serialized, reads the protocol it is served in off it.
pub fn modelled_refusal_response(
    svc: &dyn Service,
    req: &RtRequest,
    refusal: &dyn SerializableStruct,
    schema: &Schema,
    error_code: &str,
    http_status: u16,
) -> RtResponse {
    let definition = svc.definition();
    match definition
        .protocol()
        .serialize_error(refusal, schema, error_code, http_status)
    {
        Ok(response) => response,
        Err(unserializable) => definition.framework_error_response(unserializable, req),
    }
}
