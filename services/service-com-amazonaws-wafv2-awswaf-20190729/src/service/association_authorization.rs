// SPDX-License-Identifier: CC0-1.0

//! Whether IAM lets the caller PUT a web ACL in front of a protected resource, or TAKE one
//! away — the decision the two association mutations take before they resolve or write
//! anything.
//!
//! ## The rule
//!
//! Both calls act on the PROTECTED resource, which belongs to another service, so the
//! permission each needs is that service's own rather than WAF's: "this call requires
//! permissions that are specific to the protected resource type" (`AssociateWebACL` and
//! `DisassociateWebACL`'s own documentation, each of which sends the reader to the per-kind
//! permission list in the WAF Developer Guide). The action the owning service publishes is
//! carried per catalogued resource form and per DIRECTION of the change
//! ([`crate::state::ProtectedResourceForm::association_action`]) — one service publishes a
//! single action covering both (an API Gateway REST API stage's
//! [`crate::state::API_GATEWAY_SET_WEB_ACL_ACTION`]), another one action per direction (an
//! Amazon Cognito user pool's [`crate::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION`] and
//! [`crate::state::COGNITO_DISASSOCIATE_WEB_ACL_ACTION`]) — and it is asked for ON THE
//! PROTECTED RESOURCE's own ARN, the `ResourceArn` the request carries. A caller whose
//! identity-based policies do not allow that action is refused with the AWS-common
//! `AccessDeniedException` BEFORE the resource is resolved or a binding is touched, so a
//! refused call changes nothing and tells its caller nothing about what the account holds.
//! Holding WAF's own action for the operation is not that permission and does not stand in
//! for it.
//!
//! A resource kind the catalogue carries no action for is decided by nothing here: an
//! action name is a string the owning service publishes, and this module refuses on an
//! action only where that list names one.
//!
//! WHO the caller is, what it may do and how the refusal is worded are not this module's:
//! they are the one caller gate this service takes every such decision through
//! ([`super::caller_authorization`]), which this module only hands the action and the
//! resource.

use crate::state::AssociationChange;

/// The refusal this request is answered with when IAM does not allow the caller to make
/// `change` to the web ACL in front of the resource `resource_arn` names, and `None` when
/// nothing refuses it.
///
/// `None` covers three cases, each of which refuses nothing: a resource kind the catalogue
/// publishes no owning-service action for that direction, a caller the gate does not bound
/// (see [`super::caller_authorization`]), and a caller whose policies allow the action.
///
/// Asked with NO store guard of this service held, and BEFORE the resource the request names
/// is resolved: the decision is about the request's action and resource, so it does not
/// depend on whether that resource exists — which is what keeps a refused call from telling
/// an unauthorized caller whether it does.
#[must_use]
pub fn denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    resource_arn: &str,
    change: AssociationChange,
) -> Option<String> {
    let action = crate::state::protected_resource_form(resource_arn)?.association_action(change)?;
    super::caller_authorization::denial(engine, ctx, action, resource_arn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the action is carried per resource KIND and per direction, so the catalogue
    /// answers the owning service's own action where that service publishes one and none for
    /// a kind it publishes none for.
    #[test]
    fn the_action_is_read_off_the_resource_kind_and_the_direction() {
        // (case, a resource ARN of that kind, the action carried for putting a web ACL in
        // front of it, the action carried for taking one away)
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "an API Gateway REST API stage",
                "arn:aws:apigateway:us-west-2::/restapis/a1b2c3d4e5/stages/prod",
                Some(crate::state::API_GATEWAY_SET_WEB_ACL_ACTION),
                Some(crate::state::API_GATEWAY_SET_WEB_ACL_ACTION),
            ),
            (
                "a Cognito user pool",
                "arn:aws:cognito-idp:us-west-2:123456789012:userpool/us-west-2_aBcDeFgHi",
                Some(crate::state::COGNITO_ASSOCIATE_WEB_ACL_ACTION),
                Some(crate::state::COGNITO_DISASSOCIATE_WEB_ACL_ACTION),
            ),
            (
                "an Application Load Balancer",
                "arn:aws:elasticloadbalancing:us-west-2:123456789012:loadbalancer/app/prod/50dc6c495c0c9188",
                None,
                None,
            ),
            (
                "an AppSync GraphQL API",
                "arn:aws:appsync:us-west-2:123456789012:apis/abcdefghijklmnopqrstuvwxyz",
                None,
                None,
            ),
            ("an ARN of no protected resource kind", "arn:aws:s3:::a-bucket", None, None),
            ("not an ARN at all", "prod", None, None),
        ];
        for (case, resource_arn, attaching, detaching) in rows {
            let form = crate::state::protected_resource_form(resource_arn);
            let carried = |change| form.and_then(|form| form.association_action(change));
            assert_eq!(
                carried(AssociationChange::PutInFront),
                *attaching,
                "case {case:?}: expected {attaching:?} for putting a web ACL in front, got {:?}",
                carried(AssociationChange::PutInFront)
            );
            assert_eq!(
                carried(AssociationChange::TakeAway),
                *detaching,
                "case {case:?}: expected {detaching:?} for taking one away, got {:?}",
                carried(AssociationChange::TakeAway)
            );
        }
    }
}
