// SPDX-License-Identifier: CC0-1.0

//! Whether the account this service answers for stands in the management scope of the
//! organization's Certificate inventory — the precondition an organization-scoped
//! inventory surface is served against, decided BEFORE anything about the inventory itself
//! is answered.
//!
//! The inventory is the ORGANIZATION's, not an account's: "The caller must be the
//! organization's management account or its delegated administrator. If the caller's
//! account is not in an organization, or the caller is neither of these accounts, the
//! operation returns AccessDeniedException. The message names the unmet condition"
//! (`GetInventoryConfiguration` doc). So the two refusals such a surface can answer mean
//! different things and are decided in this order: a caller outside that scope is refused
//! `AccessDeniedException` whose message names the condition it does not meet, and
//! `ResourceNotFoundException` is left to a caller INSIDE it whose organization has not
//! been configured yet — "Before the first PutInventoryConfiguration call, the operation
//! returns ResourceNotFoundException" (same doc). Collapsing the two would tell a caller
//! that may not read the organization's inventory to go and configure one instead.
//!
//! WHERE the account stands is AWS Organizations' own record of it, read through the
//! shared engine (that service's `caller_membership`, the one place "is this account in an
//! organization, and which one" is decided) — exactly as whether a notification topic
//! exists is read from Amazon SNS's store ([`crate::state::notification_topic_is_held`])
//! rather than decided a second time here. That store is read under its OWN lock, taken
//! and released before this service's store is locked.
//!
//! A caller that does not MANAGE the organization can stand in the scope only as its
//! delegated administrator for the inventory, and that standing is confirmed against an
//! inventory that exists: "Before the first PutInventoryConfiguration call ... only the
//! management account can call it; a delegated administrator receives
//! AccessDeniedException" (`ListInventoryUsages`, `ListInventoryRelatedResources` and
//! `SearchInventory` docs). So such a caller is refused while the organization has no
//! configuration at all, and stands in the scope once it has one.
//!
//! The unmet condition that refusal names is the one the service could not CONFIRM — that
//! the caller is the organization's delegated administrator for the inventory — whatever
//! AWS Organizations records of the account's membership, because confirming that standing
//! is the step that fails: the account the confirmation would be made for is the caller's
//! own, and an account in no organization has no such standing to confirm either
//! ([`NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE`], the sentence this service's
//! recorded wire carries for a caller it cannot place in the scope).

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations_store;
use ::smithy_server_runtime::OperationError;

use crate::ops::types::AccessDeniedException;

/// What a caller that is not the organization's management account is told while the
/// organization has no Certificate inventory configuration: the condition it does not
/// meet is that it could not be confirmed as the organization's delegated administrator
/// for the inventory.
///
/// The ONE sentence every caller outside the scope is refused with, whether the account is
/// recorded in an organization another account manages or in none at all: both are a
/// caller whose delegated-administrator standing could not be confirmed, which is the
/// condition the sentence names.
///
/// Entirely FIXED text — it names the unmet condition and carries nothing of the request
/// or of the organization, so there is no value to substitute into it.
pub const NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE: &str =
    "The caller could not be confirmed as the organization's delegated administrator for \
     the inventory. Try again later.";

/// Where the account this service answers for stands for the organization's Certificate
/// inventory: the three standings AWS Organizations' own reading of its roster has,
/// mirrored here so every inventory surface of this crate judges ONE value rather than
/// booleans that could disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryScope {
    /// The account is the management account of the organization it belongs to, which is
    /// the standing the inventory is served to whatever it holds.
    ManagesTheOrganization,
    /// The account belongs to an organization ANOTHER account manages, so it can stand in
    /// the inventory's scope only as that organization's delegated administrator for the
    /// inventory.
    MemberOfAnOrganization,
    /// The account belongs to no organization: neither one it created nor one it joined.
    NoOrganization,
}

impl InventoryScope {
    /// The refusal an organization-scoped inventory surface owes this caller, or `None`
    /// when it stands in the scope and the surface may answer from the store.
    ///
    /// `organization_has_a_configuration` is whether the organization has a Certificate
    /// inventory configuration at all — what the first `PutInventoryConfiguration` call
    /// creates, and what a delegated administrator's standing is confirmed against (see
    /// the module docs).
    #[must_use]
    pub fn refusal(self, organization_has_a_configuration: bool) -> Option<AccessDeniedException> {
        let unmet_condition = match self {
            Self::ManagesTheOrganization => return None,
            Self::MemberOfAnOrganization if organization_has_a_configuration => return None,
            // Both standings are a caller whose delegated-administrator standing could not
            // be confirmed, which is the one unmet condition this refusal names.
            Self::MemberOfAnOrganization | Self::NoOrganization => {
                NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE
            }
        };
        Some(AccessDeniedException {
            message: Some(unmet_condition.to_string()),
        })
    }
}

/// Where the account this service answers for stands, as AWS Organizations records it.
///
/// A snapshot: the foreign store is locked, read and released here, before this service's
/// own store is touched. An engine that carries no AWS Organizations store at all records
/// no organization for the account, which is the same standing as an account that belongs
/// to none.
pub fn caller_scope<Eng: Send + Sync + 'static>(engine: &Eng) -> InventoryScope {
    let Some(roster) = organizations_store::service_state(engine) else {
        return InventoryScope::NoOrganization;
    };
    let membership = roster.lock().caller_membership();
    match membership {
        organizations_store::CallerMembership::ManagementAccount => {
            InventoryScope::ManagesTheOrganization
        }
        organizations_store::CallerMembership::MemberAccount => {
            InventoryScope::MemberOfAnOrganization
        }
        organizations_store::CallerMembership::NoOrganization => InventoryScope::NoOrganization,
    }
}

/// The HTTP status ACM answers this refusal with: the 400 of a client error, which is
/// what the service returns when it cannot place the caller in the inventory's management
/// scope, rather than the 403 the modelled `AccessDeniedException` shape's `@httpError`
/// declares (`smithy_query(query="shape", shape="AccessDeniedException")`).
///
/// Two things about an answer are decided by the MODEL for a modelled error — the shape,
/// and with it the `__type` a client branches on, and the `@httpError` status — and here
/// only the second differs, so the refusal cannot be constructed as a plain variant of
/// the operation's `#[operation_error]` enum and is carried by [`Refusable`] instead.
/// Clients, and the proxies in front of them, branch on the status CLASS before they parse
/// a body, so the status is part of the answer rather than a detail of it.
///
/// Nothing else moves: the refusal IAM itself takes on an action this caller may not
/// perform ([`super::authorization`]) stays the 403 that shape declares, because that is a
/// different condition.
const OUTSIDE_THE_SCOPE_STATUS: u16 = 400;

/// The `__type` this refusal is named by, which is the modelled shape's own name: only the
/// STATUS differs from the model's declaration, and a client branches on the code.
const OUTSIDE_THE_SCOPE_CODE: &str = "AccessDeniedException";

/// One inventory operation's error channel, widened by the organization-scope refusal
/// above.
///
/// `Channel` is the operation's own channel — its modelled errors, the scaffold's 501 and
/// the framework's synthetic `ValidationException` — rendered exactly as it is rendered
/// without this wrapper. `OutsideTheScope` is the refusal this module words, rendered
/// under the modelled shape at [`OUTSIDE_THE_SCOPE_STATUS`]. An operation carries it by
/// declaring `type Error = Refusable<{Op}ErrorModeled>` and keeps writing
/// `Err(SomeModeledError.into())` for every modelled failure.
#[derive(Debug)]
pub enum Refusable<E> {
    /// The operation's own error channel.
    Channel(crate::scaffolded::Scaffolded<E>),
    /// The caller does not stand in the inventory's management scope.
    OutsideTheScope(AccessDeniedException),
}

impl<E> From<crate::scaffolded::Scaffolded<E>> for Refusable<E> {
    fn from(channel: crate::scaffolded::Scaffolded<E>) -> Self {
        Self::Channel(channel)
    }
}

impl<E: ::std::fmt::Display> ::std::fmt::Display for Refusable<E> {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::Channel(error) => write!(f, "{error}"),
            Self::OutsideTheScope(refused) => write!(
                f,
                "{OUTSIDE_THE_SCOPE_CODE}: {}",
                refused.message.as_deref().unwrap_or_default()
            ),
        }
    }
}

/// `source()` forwards to the wrapped failure rather than taking the default `None`.
impl<E: ::std::error::Error + 'static> ::std::error::Error for Refusable<E> {
    fn source(&self) -> Option<&(dyn ::std::error::Error + 'static)> {
        match self {
            Self::Channel(error) => error.source(),
            Self::OutsideTheScope(_) => None,
        }
    }
}

/// Every method delegates: the operation's own channel renders a modelled error exactly as
/// it would without this wrapper, and the scope refusal renders under the modelled shape
/// at the status this service answers it with.
impl<E: OperationError> OperationError for Refusable<E> {
    fn as_serializable(&self) -> &dyn SerializableStruct {
        match self {
            Self::Channel(error) => error.as_serializable(),
            Self::OutsideTheScope(refused) => refused,
        }
    }

    fn variant_schema(&self) -> &'static Schema {
        match self {
            Self::Channel(error) => error.variant_schema(),
            Self::OutsideTheScope(_) => &crate::ops::types::SCHEMA_ACCESS_DENIED_EXCEPTION,
        }
    }

    fn shape_name(&self) -> &'static str {
        match self {
            Self::Channel(error) => error.shape_name(),
            Self::OutsideTheScope(_) => OUTSIDE_THE_SCOPE_CODE,
        }
    }

    fn http_status(&self) -> u16 {
        match self {
            Self::Channel(error) => error.http_status(),
            Self::OutsideTheScope(_) => OUTSIDE_THE_SCOPE_STATUS,
        }
    }

    fn query_error_code(&self) -> Option<&'static str> {
        match self {
            Self::Channel(error) => error.query_error_code(),
            // Nothing to honour: this service speaks awsJson1_1, on which the shape's
            // `awsQueryError` trait is inert.
            Self::OutsideTheScope(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the refusal reaches the wire under the modelled shape's own name and at the
    /// status this service answers the condition with.
    #[test]
    fn the_refusal_is_named_by_the_modelled_shape_and_answered_as_a_client_error() {
        let refused: Refusable<
            crate::ops::get_inventory_configuration::GetInventoryConfigurationErrorModeled,
        > = Refusable::OutsideTheScope(AccessDeniedException {
            message: Some(NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE.to_string()),
        });
        assert_eq!(
            refused.shape_name(),
            "AccessDeniedException",
            "case \"the wire code\": the refusal must be named by the modelled shape, got {:?}",
            refused.shape_name()
        );
        assert_eq!(
            refused.http_status(),
            400,
            "case \"the wire status\": expected the 400 of a client error, got {}",
            refused.http_status()
        );
    }

    /// RULE: a caller the service cannot place in the inventory's management scope is
    /// refused, with the sentence naming the condition IT does not meet; a caller inside
    /// the scope is refused nothing, and whether the organization has a configuration is
    /// then left to the surface to answer.
    #[test]
    fn a_caller_outside_the_scope_is_refused_with_the_condition_it_does_not_meet() {
        // (case, the standing, whether the organization has a configuration, the sentence
        // the refusal states — `None` when the caller stands in the scope)
        let rows: &[(&str, InventoryScope, bool, Option<&str>)] = &[
            (
                "the management account before the first save",
                InventoryScope::ManagesTheOrganization,
                false,
                None,
            ),
            (
                "the management account once the organization is configured",
                InventoryScope::ManagesTheOrganization,
                true,
                None,
            ),
            (
                "a member account before the first save",
                InventoryScope::MemberOfAnOrganization,
                false,
                Some(NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE),
            ),
            (
                "a member account once the organization is configured",
                InventoryScope::MemberOfAnOrganization,
                true,
                None,
            ),
            (
                "an account in no organization before the first save",
                InventoryScope::NoOrganization,
                false,
                Some(NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE),
            ),
            (
                "an account in no organization with a configuration stored",
                InventoryScope::NoOrganization,
                true,
                Some(NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE),
            ),
        ];

        for (case, scope, configured, expected) in rows {
            let refusal = scope.refusal(*configured);
            let stated = refusal.as_ref().and_then(|refused| refused.message.as_deref());
            assert_eq!(
                stated, *expected,
                "case {case:?}: expected the refusal {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: the sentence names the condition the service could not confirm, so every
    /// caller it cannot place in the scope — a member account and an account in no
    /// organization alike — reads the same unmet condition.
    #[test]
    fn every_caller_outside_the_scope_reads_one_unmet_condition() {
        let member = InventoryScope::MemberOfAnOrganization
            .refusal(false)
            .and_then(|refused| refused.message);
        let standalone = InventoryScope::NoOrganization
            .refusal(false)
            .and_then(|refused| refused.message);
        assert_eq!(
            member, standalone,
            "case \"one unmet condition\": expected both standings to read the same \
             sentence, got {member:?} and {standalone:?}"
        );
        assert_eq!(
            member.as_deref(),
            Some(NOT_CONFIRMED_AS_DELEGATED_ADMINISTRATOR_MESSAGE),
            "case \"one unmet condition\": expected the delegated-administrator sentence, got \
             {member:?}"
        );
    }
}
