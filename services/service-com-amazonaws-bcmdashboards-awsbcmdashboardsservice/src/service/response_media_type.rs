// SPDX-License-Identifier: CC0-1.0

//! The media type this service's responses announce — one value.
//!
//! # What the wire shows
//!
//! The model declares `aws.protocols#awsJson1_0`
//! (`smithy_query(query="service_info",model_path="services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json")`),
//! which implies `application/x-amz-json-1.0`, and the framework's renderers stamp exactly
//! that value — `AwsJson10()` for a serialized body, the service macro's per-protocol
//! pre-dispatch declaration for a framework-rendered one. The recorded wire of this service
//! carries it on every response a client receives: the dashboard catalog's own read and its
//! listing answer under it, as do the request validator's refusal, an unroutable request, a
//! transport-level failure and the authentication refusal the router renders in front of the
//! service.
//!
//! So this service re-announces nothing: no seam of [`crate::service`] touches the
//! `content-type` header, and the value below is named here once so every suite that pins it
//! reads the same string (`tests/all/response_media_type.rs` across the layers that answer,
//! and `tests/all/shared_media_type_rule.rs` across the media type the request announced).
//!
//! The REQUEST side is untouched by it: the media type a caller sends is never re-read,
//! requests route by `X-Amz-Target: AWSBCMDashboardsService.<Operation>`, and the awsJson
//! `1.0` and `1.1` codecs are the same JSON over the same body, so a call sent under either
//! one reads byte for byte.

use service_common::response_media_type::AWS_JSON_1_0;

/// The media type every response of this service announces: the one the model's protocol
/// trait implies, taken from the tree's single statement of that value
/// ([`service_common::response_media_type`]).
pub const ANNOUNCED_MEDIA_TYPE: &str = AWS_JSON_1_0;

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value this service announces is the one its protocol trait implies, which is
    /// the awsJson `1.0` media type and not the `1.1` one the other awsJson version implies.
    #[test]
    fn the_announced_value_is_the_protocols_own_media_type() {
        assert_eq!(
            ANNOUNCED_MEDIA_TYPE, "application/x-amz-json-1.0",
            "case \"the announced media type\": expected the awsJson1_0 media type, got \
             {ANNOUNCED_MEDIA_TYPE}"
        );
    }
}
