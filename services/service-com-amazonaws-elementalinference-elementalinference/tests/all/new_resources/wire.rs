// SPDX-License-Identifier: CC0-1.0

//! The request bodies the suites beside this module build, beyond the ones
//! [`crate::harness`] already states.
//!
//! The wire itself — the router that mounts the service, the signed request builder and
//! the poll-until helper — is the crate's one harness, re-exported here so a suite in
//! this directory names one module and no second copy of the plumbing exists. What is
//! written out below is only what those suites vary and the harness fixes: a function's
//! target and request expression, a feed's own output list, and a clipping config with no
//! data source attached for a schedule action to attach one to.

pub(crate) use crate::harness::{call, message_of, poll_until, router};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The error code a refusal of this service carries (`restJson1` renders it in `__type`),
/// or the empty string on a success — so a table may hold a served row beside a refused
/// one.
pub(crate) fn error_code(body: &Value) -> &str {
    body["__type"].as_str().unwrap_or("")
}

/// A `CreateFunction` body: `name`, `target` and `requestExpression` are the three members
/// the operation requires
/// (`smithy_query(query="operation",operation="CreateFunction")`).
///
/// [`crate::harness::minimal_function`] is the smallest of these; this is the builder for a
/// suite that varies the target or the expression, which is what the derived media context
/// is read off.
pub(crate) fn function_body(name: &str, target: Value, request_expression: &str) -> Value {
    json!({
        "name": name,
        "target": target,
        "requestExpression": request_expression
    })
}

/// The `passthrough` member of the `FunctionTarget` union: "Send the request nowhere."
pub(crate) fn passthrough_target() -> Value {
    json!({"passthrough": {}})
}

/// The `bedrock` member of the `FunctionTarget` union. `api`'s "only valid value is
/// INVOKE_MODEL" (`BedrockFunctionTarget$api`), and the model is a model id, which the
/// member's pattern spells `<provider>.<rest>`.
pub(crate) fn bedrock_target() -> Value {
    json!({"bedrock": {"api": "INVOKE_MODEL", "model": "anthropic.claude-3-haiku"}})
}

/// A `CreateFeed` body named `name` carrying `outputs`.
pub(crate) fn feed_body(name: &str, outputs: Value) -> Value {
    json!({"name": name, "outputs": outputs})
}

/// One output named `name` carrying `config`, enabled — the three members `CreateOutput`
/// requires.
///
/// [`crate::harness::output`] builds the config from a KIND; this is the builder for a
/// suite that states the config itself.
pub(crate) fn output(name: &str, config: Value) -> Value {
    json!({"name": name, "outputConfig": config, "status": "ENABLED"})
}

/// A cropping `outputConfig`, the smallest member of the `OutputConfig` union a feed can
/// carry — the harness's own, so one copy states it.
pub(crate) fn cropping_config() -> Value {
    crate::harness::output_config("cropping")
}

/// A clipping `outputConfig` with no data source attached, which a schedule action can
/// then attach a game to. [`crate::harness::output_config`] attaches one, so this is the
/// config a suite about attaching it starts from.
pub(crate) fn clipping_config() -> Value {
    json!({"clipping": {"callbackMetadata": "season opener"}})
}

/// Create one feed through the wire path and return its id.
///
/// [`crate::harness::create_feed`] creates the smallest feed; this is for a suite that
/// states the feed's outputs itself.
pub(crate) async fn create_feed(router: &MultiServiceRouter, name: &str, outputs: Value) -> String {
    let (status, created) = call(router, "POST", "/v1/feed", Some(feed_body(name, outputs))).await;
    assert_eq!(
        status, 202,
        "CreateFeed({name:?}) is accepted, got {status} with {created}"
    );
    created["id"]
        .as_str()
        .unwrap_or_else(|| panic!("a created feed carries an id, got {created}"))
        .to_string()
}
