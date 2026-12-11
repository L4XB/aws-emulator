// SPDX-License-Identifier: CC0-1.0

//! The resource-type check an ARN member of a request goes through before anything is
//! looked up, and the refusal it states.
//!
//! Every ARN member of this service's operations names ONE resource type: a `GatewayARN`
//! names a gateway, a `FileShareARN` a file share, a `PoolARN` a custom tape pool. The
//! model spells that type inside the ARN itself — `TapeARN`'s pattern is
//! `arn:<partition>:storagegateway:<region>:<account>:tape/<barcode>` and `VolumeARN`'s
//! `…:gateway/<gatewayId>/volume/vol-<id>` — so an ARN carries the type of the resource it
//! names, and a member handed an ARN of ANOTHER type was handed a value that member does
//! not accept.
//!
//! That is a malformed parameter, not a missing resource, and the two are told apart by
//! `error.errorCode`: a wrong-typed value is [`super::ERROR_CODE_INVALID_PARAMETERS`] and
//! never a resource kind's `<Resource>NotFound`, because the resource kind the caller
//! asked about is not the one its ARN names. A caller branches on exactly that
//! distinction — a not-found is the benign outcome of a delete that already happened,
//! while this is a bug in the request — so the check runs AHEAD of every lookup, and the
//! not-found path is left to the ARNs that really do name this member's resource type.
//!
//! The message carries the one thing that varies, the ARN as the request supplied it, so a
//! caller reading it sees which value was refused.

use ::service_common::arn;

use super::{invalid_gateway_request, ARN_NAMESPACE, ERROR_CODE_INVALID_PARAMETERS};
use crate::ops::types::InvalidGatewayRequestException;

/// The resource type a gateway's ARN names, as a `GatewayARN` spells it.
pub const GATEWAY_RESOURCE: &str = "gateway";

/// The resource type a file share's ARN names, as a `FileShareARN` spells it.
pub const FILE_SHARE_RESOURCE: &str = "share";

/// The fixed half of the refusal's message: everything before the supplied ARN.
const INVALID_RESOURCE_PREFIX: &str = "Invalid resource ";

/// The id of the `resource_type` resource `value` names, or `None` when `value` is not an
/// ARN of this service naming a resource of that type.
///
/// The ARN fields, the vendor and the `<type>/<id>` reading all come from the workspace's
/// one ARN parse ([`arn::parse_of`], [`arn::resource_id_of_type`]), restricted to this
/// service's own vendor field. What is added here is what this service writes on top of
/// that form: it spells a resource as `<type>/<id>` with ONE non-empty id, so the `:`
/// separator the shared reading also admits is not this service's, and a deeper resource
/// path — how it spells a resource that hangs off another one, a volume being
/// `gateway/<gatewayId>/volume/vol-<id>` — names a different type and not this one.
pub(super) fn resource_id_of<'a>(value: &'a str, resource_type: &str) -> Option<&'a str> {
    let parsed = arn::parse_of(value, ARN_NAMESPACE)?;
    if parsed.resource_type() != resource_type {
        return None;
    }
    let id = arn::resource_id_of_type(value, resource_type)?;
    // The type matched, so the resource field begins with it; what follows is the
    // separator, and only `/` is this service's.
    let separated_by_slash = parsed.resource[resource_type.len()..].starts_with('/');
    (separated_by_slash && !id.is_empty() && !id.contains('/')).then_some(id)
}

/// Whether `value` names a resource of type `resource_type` in this service.
pub(super) fn names_resource(value: &str, resource_type: &str) -> bool {
    resource_id_of(value, resource_type).is_some()
}

/// The refusal for an ARN member handed a value that is not an ARN of the resource type
/// that member names: the generic "the request itself was malformed" code, and the
/// supplied value quoted back.
pub(super) fn invalid_resource(value: &str) -> InvalidGatewayRequestException {
    invalid_gateway_request(
        ERROR_CODE_INVALID_PARAMETERS,
        format!("{INVALID_RESOURCE_PREFIX}{value}"),
    )
}

/// The refusal an ARN member's value states when it does not name a `resource_type`
/// resource, or `None` when it does — the one call a handler places ahead of its lookup.
pub fn wrong_resource(value: &str, resource_type: &str) -> Option<InvalidGatewayRequestException> {
    (!names_resource(value, resource_type)).then(|| invalid_resource(value))
}

#[cfg(test)]
mod tests {
    use super::super::{tape_pool_arn, ERROR_CODE_GATEWAY_NOT_FOUND};
    use super::*;

    /// A region and account to build ARNs for: any pair, since neither takes part in the
    /// resource-type decision.
    const REGION: &str = "us-west-2";
    const ACCOUNT: &str = "000000000000";

    fn arn(resource: &str) -> String {
        format!("arn:aws:{ARN_NAMESPACE}:{REGION}:{ACCOUNT}:{resource}")
    }

    /// RULE: an ARN member's value names its own resource type, and the id inside it is
    /// what the member addresses.
    #[test]
    fn an_arn_of_the_expected_type_yields_its_resource_id() {
        // The resource types this service's ARNs spell, as the crate's own ARN builders
        // and the model's `TapeARN` / `VolumeARN` patterns give them.
        let cases: &[(&str, &str, &str)] = &[
            ("a gateway ARN", GATEWAY_RESOURCE, "sgw-00001111"),
            ("a file share ARN", FILE_SHARE_RESOURCE, "share-00001111"),
            (
                "a custom tape pool ARN",
                super::super::TAPE_POOL_RESOURCE,
                "pool-00001111",
            ),
            // A type no implemented operation takes yet: the rule is about the ARN, not
            // about which member carried it.
            ("a tape ARN", "tape", "TAPE00001111"),
        ];
        for (case, resource_type, id) in cases {
            let value = arn(&format!("{resource_type}/{id}"));
            let read = resource_id_of(&value, resource_type);
            assert_eq!(
                read,
                Some(*id),
                "case {case}: expected the id {id:?} of {value}, got {read:?}"
            );
            assert!(
                wrong_resource(&value, resource_type).is_none(),
                "case {case}: {value} names a {resource_type}, so nothing may refuse it"
            );
        }
    }

    /// RULE: a value that is not an ARN of the member's own resource type is refused as a
    /// malformed parameter, whatever else it is.
    #[test]
    fn a_value_that_is_not_an_arn_of_the_expected_type_is_refused() {
        // (case, the member's resource type, the value supplied)
        let cases: &[(&str, &str, String)] = &[
            (
                "a gateway ARN where a file share is expected",
                FILE_SHARE_RESOURCE,
                arn(&format!("{GATEWAY_RESOURCE}/sgw-00001111")),
            ),
            (
                "a tape pool ARN where a gateway is expected",
                GATEWAY_RESOURCE,
                tape_pool_arn(REGION, "pool-00001111"),
            ),
            (
                "a tape ARN where a file share is expected",
                FILE_SHARE_RESOURCE,
                arn("tape/TAPE00001111"),
            ),
            (
                "a volume ARN, which hangs off a gateway, where a gateway is expected",
                GATEWAY_RESOURCE,
                arn(&format!("{GATEWAY_RESOURCE}/sgw-00001111/volume/vol-00001111")),
            ),
            (
                "a gateway ARN with no id at all",
                GATEWAY_RESOURCE,
                arn(&format!("{GATEWAY_RESOURCE}/")),
            ),
            (
                "a resource portion carrying no type",
                GATEWAY_RESOURCE,
                arn("sgw-00001111"),
            ),
            (
                "another service's ARN",
                GATEWAY_RESOURCE,
                format!("arn:aws:s3:::amzn-s3-demo-bucket/{GATEWAY_RESOURCE}/sgw-00001111"),
            ),
            (
                "an ARN with no partition",
                GATEWAY_RESOURCE,
                format!("arn::{ARN_NAMESPACE}:{REGION}:{ACCOUNT}:{GATEWAY_RESOURCE}/sgw-1111"),
            ),
            (
                "a value that is no ARN at all",
                GATEWAY_RESOURCE,
                format!("{GATEWAY_RESOURCE}/sgw-00001111"),
            ),
            (
                "an ARN cut short before its resource",
                GATEWAY_RESOURCE,
                format!("arn:aws:{ARN_NAMESPACE}:{REGION}:{ACCOUNT}"),
            ),
        ];
        for (case, resource_type, value) in cases {
            assert_eq!(
                resource_id_of(value, resource_type),
                None,
                "case {case}: {value} must name no {resource_type}"
            );
            let refusal = wrong_resource(value, resource_type)
                .unwrap_or_else(|| panic!("case {case}: {value} must be refused"));
            let code = refusal
                .error
                .as_ref()
                .and_then(|error| error.error_code.clone());
            assert_eq!(
                code.as_deref(),
                Some(ERROR_CODE_INVALID_PARAMETERS),
                "case {case}: expected the malformed-parameter code, got {code:?}"
            );
            assert_ne!(
                code.as_deref(),
                Some(ERROR_CODE_GATEWAY_NOT_FOUND),
                "case {case}: a wrong-typed ARN is never a missing resource"
            );
            assert_eq!(
                refusal.message.as_deref(),
                Some(format!("Invalid resource {value}").as_str()),
                "case {case}: expected the supplied ARN quoted back, got {:?}",
                refusal.message
            );
        }
    }
}
