// SPDX-License-Identifier: CC0-1.0

//! The SERVICE ROLE a request asks this service to assume, decided ahead of the request's
//! own members.
//!
//! # The stage
//!
//! Several of this API's operations hand the service a role to act under — a run's
//! `roleArn`, an import or export job's — and whether the caller may hand it over is an
//! AUTHORIZATION decision, taken by the layer in front of the application: the layer
//! resolves the role the request names, and a value it cannot resolve to a role at all
//! authorizes nobody, so the call is refused there and the application — its
//! deserialization, its modelled-constraint walk and its handlers — is never reached.
//!
//! The recorded answer for such a request is the front door's own refusal of a caller it
//! could not authorize and not any shape this model declares: HTTP
//! [`service_common::front_door::UNAUTHORIZED_STATUS`] with the one fixed sentence
//! [`service_common::front_door::UNAUTHORIZED_MESSAGE`] — so a client reads an
//! authorization failure, which it retries by fixing the role it passes, rather than the
//! input-validation failure the modelled `^arn:.+$` pattern on that member would raise
//! behind the door.
//!
//! # Why it lives here
//!
//! The modelled constraints of a request's members are evaluated by the centralized walk
//! before any handler of this crate runs, so no handler and no wording seam can answer
//! AHEAD of them: the earliest seam this crate owns is `Service::override_operation`,
//! which is handed the request itself. That is where this stage is served from, and what
//! it answers is [`service_common::front_door::UnauthorizedTarget`] — the fleet's one
//! statement of that verdict, so this service cannot word it differently from any other.
//!
//! # What counts as a role the layer can resolve
//!
//! An IAM role is named by its ARN ([`service_common::arn::IAM_ROLE`]):
//! `arn:<partition>:iam::<account>:role/<name>`. A value that is not one — a bare
//! `role/<name>`, an ARN of some other service's resource, an ARN of an IAM user — names
//! no role for the layer to authorize, whichever operation carried it, so every operation
//! that names a role is held to the same rule.

use aws_smithy_runtime_api::http::Request as RtRequest;
use serde_json::Value;
use service_common::front_door::UnauthorizedTarget;

/// The member every operation of this API names the role it is handed under, in its own
/// request body (`StartRun`, the import and export jobs) or inside the setting a batch
/// shares between its runs (`StartRunBatch`'s `defaultRunSetting`).
const ROLE_ARN_MEMBER: &str = "roleArn";

/// How deep into a request body the member is looked for: the body itself and the
/// structures it carries. A role is named by the request or by one structure inside it, so
/// nothing deeper is read.
const MAX_DEPTH: usize = 4;

/// The refusal this stage serves, as the one value `Service::override_operation` hands
/// back a reference to.
pub(crate) static UNAUTHORIZED_ROLE: UnauthorizedTarget = UnauthorizedTarget;

/// Whether `req` hands this service a role the authorization layer cannot resolve, so the
/// call is refused at that layer instead of being served.
///
/// A request that names no role at all is not this stage's business and is passed through
/// untouched: the stage decides the role it was handed, never the absence of one, which is
/// the modelled requirement the walk behind the door answers.
pub(crate) fn names_a_role_that_authorizes_nobody(req: &RtRequest) -> bool {
    let Some(body) = req.body().bytes() else {
        // A body the transport did not buffer names nothing this stage can read; the
        // request is served and the layers behind the door decide it.
        return false;
    };
    // The cheap check first: a body that does not carry the member's name cannot carry the
    // member, so nothing is parsed for the requests that name no role — which is most of
    // them, including the reads whose body is a stored file's bytes.
    if !carries_the_member_name(body) {
        return false;
    }
    let Ok(document) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    roles_named_in(&document, MAX_DEPTH)
        .into_iter()
        .any(|role| !service_common::arn::IAM_ROLE.admits(role))
}

/// Whether `body` carries the member's name as a JSON key at all.
fn carries_the_member_name(body: &[u8]) -> bool {
    // A body that is not a JSON object carries no member of one — which is what the reads
    // and writes whose body is a stored file's bytes arrive with, so none of them is
    // scanned.
    if body
        .iter()
        .find(|byte| !byte.is_ascii_whitespace())
        .is_none_or(|byte| *byte != b'{')
    {
        return false;
    }
    let quoted = format!("\"{ROLE_ARN_MEMBER}\"");
    body.windows(quoted.len())
        .any(|window| window == quoted.as_bytes())
}

/// Every value `document` names the role member with, down to `depth` structures.
fn roles_named_in(document: &Value, depth: usize) -> Vec<&str> {
    let mut named = Vec::new();
    collect_roles(document, depth, &mut named);
    named
}

/// [`roles_named_in`]'s walk: a structure's own role member, then the structures it holds.
fn collect_roles<'a>(document: &'a Value, depth: usize, named: &mut Vec<&'a str>) {
    if depth == 0 {
        return;
    }
    match document {
        Value::Object(members) => {
            for (member, value) in members {
                match (member.as_str(), value) {
                    (ROLE_ARN_MEMBER, Value::String(role)) => named.push(role.as_str()),
                    _ => collect_roles(value, depth - 1, named),
                }
            }
        }
        Value::Array(entries) => {
            for entry in entries {
                collect_roles(entry, depth - 1, named);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// One request carrying `body`.
    fn request(body: &str) -> RtRequest {
        RtRequest::try_from(
            ::http::Request::builder()
                .method("POST")
                .uri("https://omics.example/run")
                .body(SdkBody::from(body))
                .expect("a test request"),
        )
        .expect("a runtime request")
    }

    /// RULE: a request naming a role the layer can resolve to an IAM role is served; one
    /// naming a value that resolves to no role is refused at the authorization layer,
    /// wherever in the request the role is named.
    #[test]
    fn only_a_role_no_iam_role_arn_names_is_refused() {
        // (the case, the body, whether the role it names authorizes nobody)
        let rows: &[(&str, &str, bool)] = &[
            (
                "a run's service role",
                r#"{"roleArn":"arn:aws:iam::000000000000:role/OmicsWorkflowRole"}"#,
                false,
            ),
            (
                "a role in another partition",
                r#"{"roleArn":"arn:aws-us-gov:iam::000000000000:role/Run"}"#,
                false,
            ),
            (
                "a role path under the role name",
                r#"{"roleArn":"arn:aws:iam::000000000000:role/service-role/Run"}"#,
                false,
            ),
            ("a bare role reference", r#"{"roleArn":"role/Run"}"#, true),
            ("an empty role", r#"{"roleArn":""}"#, true),
            (
                "an ARN of an IAM user",
                r#"{"roleArn":"arn:aws:iam::000000000000:user/Someone"}"#,
                true,
            ),
            (
                "an ARN of another service's resource",
                r#"{"roleArn":"arn:aws:s3:::a-bucket/an-object"}"#,
                true,
            ),
            (
                "an ARN missing its fields",
                r#"{"roleArn":"arn:aws:iam:role/Run"}"#,
                true,
            ),
            (
                "a batch's shared run setting",
                r#"{"defaultRunSetting":{"workflowId":"1234567890","roleArn":"role/Run"}}"#,
                true,
            ),
            (
                "a batch's shared run setting naming a role",
                r#"{"defaultRunSetting":{"roleArn":"arn:aws:iam::000000000000:role/Run"}}"#,
                false,
            ),
            ("a request naming no role", r#"{"workflowId":"1234567890"}"#, false),
            ("a body that is not a document", "not json at all", false),
            ("no body", "", false),
        ];
        for (case, body, expected) in rows {
            let actual = names_a_role_that_authorizes_nobody(&request(body));
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected refused={expected}, got {actual}"
            );
        }
    }
}
