// SPDX-License-Identifier: CC0-1.0

//! What one `CreateBillingView` call was asked for, remembered under the
//! `clientToken` that asked: the record a replay of that token is answered
//! from, and the record a token reused for a DIFFERENT request is recognised
//! against.
//!
//! A `clientToken` names a REQUEST and not merely its outcome: "A unique,
//! case-sensitive identifier you specify to ensure idempotency of the request
//! … If the original request completes successfully, any subsequent retries
//! complete successfully without performing any further actions with an
//! idempotent request" (`CreateBillingView$clientToken`). So what a token is
//! remembered with is the ARN the call minted AND the attributes it was asked
//! to mint the view with — the way every other `@idempotencyToken` writer of
//! this crate remembers its own ([`super::CreditTransfer`],
//! [`super::CreditSplit`], the attestation
//! [`ComAmazonawsBillingAwsbillingState::attestation_of_client_token`] resolves)
//! — so a replay of the same request is answered with the view it already
//! minted and a second, DIFFERENT request under that token is recognised as
//! the reuse it is instead of being told a view it never asked for is its own.

use std::collections::BTreeMap;

use super::{
    remember_under_token, same_data_filter_expression, ComAmazonawsBillingAwsbillingState,
    Expression, MAX_IDEMPOTENCY_TOKENS,
};

/// What one completed `CreateBillingView` was asked for, remembered under the
/// `clientToken` that asked: the ARN the call minted and the attributes the
/// request carried.
///
/// The attributes are the ones the REQUEST stated, collected through the very
/// rules the create collects them through (a source list as the set
/// [`super::add_source_views`] makes of it, a tag set as
/// [`super::requested_tag_set`] keys it) — not read back off the stored view: a
/// view's definition and tags move after it is created (`UpdateBillingView`,
/// `AssociateSourceViews`, `DisassociateSourceViews`, `TagResource`,
/// `UntagResource`), and a retry of the original create is still a retry of
/// that request afterwards.
#[derive(Debug, Clone)]
pub struct BillingViewCreation {
    /// The ARN of the view the call minted — the `arn` a replay is answered
    /// with, and the resource a reuse of the token conflicts with.
    pub arn: String,
    /// The `name` the request asked for.
    pub name: String,
    /// The `description` the request carried, which is `None` when it carried
    /// none (distinct from the empty description, as on the view itself).
    pub description: Option<String>,
    /// The source views the request named, as the SET the create stores.
    pub source_views: Vec<String>,
    /// The `dataFilterExpression` the request carried, if any.
    pub data_filter_expression: Option<Expression>,
    /// The tag set the request asked for, keyed by tag key.
    pub tags: BTreeMap<String, Option<String>>,
}

impl BillingViewCreation {
    /// Whether a request asking for these attributes is a retry of the create
    /// this record was made by, i.e. carries the same parameters.
    ///
    /// Every attribute of the view a create mints is compared, and each one
    /// compares as the create would STORE it: a request differing only where
    /// the service's own collecting rules erase the difference — a `sourceViews`
    /// list naming one source twice, a `resourceTags` list in another arrival
    /// order — asks for the same view and is the same request, exactly as a
    /// retry spelling a `creditId` with leading zeros is for
    /// [`super::CreditTransfer::was_made_by`]. The data filter compares through
    /// the one equality this service defines for an [`Expression`]
    /// ([`same_data_filter_expression`]), the comparison its other writer
    /// already decides a definition change by.
    pub fn was_made_by(
        &self,
        name: &str,
        description: Option<&str>,
        source_views: &[String],
        data_filter_expression: Option<&Expression>,
        tags: &BTreeMap<String, Option<String>>,
    ) -> bool {
        self.name == name
            && self.description.as_deref() == description
            && self.source_views == source_views
            && &self.tags == tags
            && match (
                self.data_filter_expression.as_ref(),
                data_filter_expression,
            ) {
                (Some(held), Some(requested)) => same_data_filter_expression(held, requested),
                (None, None) => true,
                _ => false,
            }
    }
}

impl ComAmazonawsBillingAwsbillingState {
    /// The create `client_token` has already completed, or `None` when this
    /// store remembers none under that token.
    pub fn billing_view_creation_of_token(
        &self,
        client_token: &str,
    ) -> Option<&BillingViewCreation> {
        self.idempotency_tokens.get(client_token)
    }

    /// Remember `creation` as what the request carrying `client_token` made,
    /// replacing a record already held under that token.
    ///
    /// Answers `false` without keeping anything when the store is already at
    /// [`MAX_IDEMPOTENCY_TOKENS`] — the predicate
    /// [`ComAmazonawsBillingAwsbillingState::has_room_for_another_view`]
    /// decides, so a caller that asked it first is never refused here.
    ///
    /// The write itself is the one every `clientToken` record store of this
    /// service keeps a record by ([`remember_under_token`]).
    pub fn record_billing_view_creation(
        &mut self,
        client_token: String,
        creation: BillingViewCreation,
    ) -> bool {
        remember_under_token(
            &mut self.idempotency_tokens,
            client_token,
            creation,
            MAX_IDEMPOTENCY_TOKENS,
        )
    }
}
