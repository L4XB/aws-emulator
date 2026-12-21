// SPDX-License-Identifier: CC0-1.0

//! Subscriptions: the access a decision on a subscription request materialises, and the
//! one view every operation that reports a subscription renders it through.
//!
//! A subscription is the ACCESS itself, not the ask for it: "Gets a subscription in
//! Amazon DataZone" (smithy_query operation="GetSubscription") reports a principal's
//! granted access to a published listing, and it is created by accepting the request that
//! asked for it — so a stored subscription always names the request it came from
//! ([`Subscription::subscription_request_id`]).
//!
//! What is STORED is only the identity of the access: its status, the principal and the
//! listing revision it is on, and who created or last changed it. Everything a response
//! reports ABOUT those references — a project's name, a listing's name, the published
//! entity, the asset scope the decision narrowed the access to — is resolved from the
//! domain on every read through [`subscription_view`], which renders them with the same
//! helpers [`super::subscription_request_view`] uses, so the request and the subscription
//! cannot describe one catalog record differently.

use super::{date_time, Domain, SubscribedListingRef, SubscribedPrincipalRef, SubscriptionRequest};
use crate::ops::types::{SubscribedListing, SubscribedLocation, SubscribedPrincipal};

/// The `SubscriptionStatus` members (model enum
/// `com.amazonaws.datazone#SubscriptionStatus`: APPROVED | CANCELLED | REVOKED).
///
/// A subscription exists because a decision granted the access, so it is created
/// [`SUBSCRIPTION_STATUS_APPROVED`]; `RevokeSubscription` and `CancelSubscription` are
/// what move it to one of the other two. None of the three is in-progress, so the status a
/// stored subscription reports owes the clock no transition — a WITHDRAWN subscription
/// owes it a removal instead ([`Subscription::retire_at_ms`]).
pub const SUBSCRIPTION_STATUS_APPROVED: &str = "APPROVED";
pub const SUBSCRIPTION_STATUS_CANCELLED: &str = "CANCELLED";
pub const SUBSCRIPTION_STATUS_REVOKED: &str = "REVOKED";

/// The span between the SUBSCRIBER withdrawing its subscription and the record leaving the
/// domain ([`settle_subscriptions`]).
///
/// A CHOSEN span: the service does not document how long a withdrawn subscription is still
/// reported for. It is deliberately non-zero, because the cancellation's own answer reports
/// the record and a caller that reads it straight back must still find it; and it is
/// bounded, because a caller that polls the listing to see the withdrawal drain must see it
/// drain.
pub const SUBSCRIPTION_RETIREMENT_MS: i64 = 3_000;

/// The `ConflictException` message `RevokeSubscription` refuses a subscription whose
/// access has already been given up by a CANCEL with: the ask conflicts with the status
/// the subscription currently carries.
///
/// Fixed text around two variable parts read from the request and the store — the
/// subscription addressed and the status it carries. The fixed text is this service's own
/// convention, shared with the `ConflictException` `CreateSubscriptionRequest` refuses a
/// domain whose status cannot take a request with, rather than text recorded from the
/// service: no recording exercises this refusal, so a later one can correct the wording.
/// A repeated REVOKE is not refused with it: `RevokeSubscription` reports an
/// already-REVOKED subscription as it stands, because the operation is `@idempotent`.
pub fn cannot_revoke_message(identifier: &str, status: &str) -> String {
    format!("Subscription {identifier} is {status}, so it cannot be revoked")
}

/// One stored subscription.
#[derive(Debug, Clone)]
pub struct Subscription {
    /// The subscription's own `SubscriptionId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`].
    pub id: String,
    pub domain_id: String,
    /// One of [`SUBSCRIPTION_STATUS_APPROVED`] / [`SUBSCRIPTION_STATUS_CANCELLED`] /
    /// [`SUBSCRIPTION_STATUS_REVOKED`].
    pub status: String,
    /// The subscription request whose acceptance created this subscription — the
    /// `subscriptionRequestId` a reported subscription carries, and what
    /// `ListSubscriptions` filters by.
    pub subscription_request_id: String,
    /// The principal the access is held by, as the request named it: the identity only,
    /// resolved for a response by [`super::subscribed_principal`].
    pub principal: SubscribedPrincipalRef,
    /// The listing revision the access is ON — the pair the accepted request pinned, so
    /// the subscription reports the catalog record the ask was made against.
    pub listing: SubscribedListingRef,
    pub created_by: String,
    pub created_at_ms: i64,
    /// The caller of the last change to the subscription, and the instant of it.
    ///
    /// A subscription is not ORIGINATED by the call that records it: the access is
    /// materialised by a DECISION taken on an ask this store already held, so that call is
    /// itself a change to what the domain holds, and the principal that made it is the
    /// subscription's last updater as well as its creator. `updated_by` therefore carries
    /// [`Self::created_by`] from the moment the subscription exists, and each later change
    /// to it ([`Subscription::record_revocation`], [`Subscription::record_cancellation`])
    /// replaces it; `updated_at_ms` equals [`Self::created_at_ms`] until one of those runs.
    pub updated_by: Option<String>,
    pub updated_at_ms: i64,
    /// Whether the permissions were retained when the access was given up — the
    /// `retainPermissions` a revoke carries. Absent while nothing has given it up.
    pub retain_permissions: Option<bool>,
    /// When this subscription leaves the domain, once the SUBSCRIBER has withdrawn it.
    ///
    /// `None` for a subscription the subscriber still holds a record of — one that still
    /// grants the access, and one the PRODUCER revoked, which leaves the subscription
    /// recorded as revoked for both sides to read. A cancellation is the subscriber giving
    /// its own subscription up, so nothing holds the record afterwards and the domain owes
    /// its removal [`SUBSCRIPTION_RETIREMENT_MS`] after that call
    /// ([`Subscription::record_cancellation`]), which [`settle_subscriptions`] materialises
    /// whether or not anybody calls.
    pub retire_at_ms: Option<i64>,
}

impl Subscription {
    /// Whether the access this subscription records still stands, i.e. whether there is
    /// anything left for a give-up operation to take away.
    ///
    /// A subscription exists because a decision granted the access, so only
    /// [`SUBSCRIPTION_STATUS_APPROVED`] carries it; the other two members both mean the
    /// access has already been given up. The one rule a give-up operation asks, so
    /// `RevokeSubscription` and `CancelSubscription` cannot decide it differently.
    pub fn grants_access(&self) -> bool {
        self.status == SUBSCRIPTION_STATUS_APPROVED
    }

    /// Give the access up by REVOKING it: the terminal status, whether the permissions
    /// were retained, and the caller and instant that took it away.
    ///
    /// The one writer of a revocation, so a response can never report a status this
    /// store did not persist.
    pub fn record_revocation(
        &mut self,
        revoked_by: String,
        retain_permissions: Option<bool>,
        now: i64,
    ) {
        self.status = SUBSCRIPTION_STATUS_REVOKED.to_string();
        self.retain_permissions = retain_permissions;
        self.updated_by = Some(revoked_by);
        self.updated_at_ms = now;
    }

    /// Give the access up by CANCELLING it: the terminal status the SUBSCRIBER's own
    /// give-up leaves, the caller and instant that took it, and the instant the record it
    /// withdraws leaves the domain.
    ///
    /// The one writer of a cancellation, so a response can never report a status this
    /// store did not persist. `retain_permissions` is left as it stands: the operation
    /// takes no such member (smithy_query operation="CancelSubscription"), so a
    /// cancellation says nothing about the permissions and whatever a revoke recorded
    /// about them keeps reading back.
    pub fn record_cancellation(&mut self, cancelled_by: String, now: i64) {
        self.status = SUBSCRIPTION_STATUS_CANCELLED.to_string();
        self.updated_by = Some(cancelled_by);
        self.updated_at_ms = now;
        self.retire_at_ms = Some(now + SUBSCRIPTION_RETIREMENT_MS);
    }

    /// Whether the SUBSCRIBER has withdrawn this subscription, i.e. whether the domain
    /// already owes the record's removal ([`Self::retire_at_ms`]).
    ///
    /// Such a record is on its way out of the domain, so nothing is held through the
    /// projects it names any more — which is what [`project_holds_subscriptions`] asks.
    pub fn is_withdrawn(&self) -> bool {
        self.retire_at_ms.is_some()
    }

    /// This subscription's position in the one total order a listing of subscriptions
    /// pages over: the instant it was last changed, then its own id.
    ///
    /// `updatedAt` is the ordering the model states — `ListSubscriptions`'s `sortBy` is
    /// `@deprecated` with "Results are always sorted by updatedAt" (smithy_query
    /// operation="ListSubscriptions") — so the field is not the caller's to pick; only
    /// `sortOrder` is. Two subscriptions changed in the same millisecond are ordered by
    /// id after it, which is what makes the key TOTAL, so a page's token (which carries
    /// this key) resumes after exactly one of them.
    ///
    /// Formed by [`super::instant_order_key`], the one place the bias and padding that
    /// make the text order of such a key its numeric order are written.
    pub fn order_key(&self) -> String {
        super::instant_order_key(self.updated_at_ms, &self.id)
    }
}

/// The project that PUBLISHED what `subscription` is on: the project that owns the
/// listing revision the subscription records, i.e. the one that published the entity and
/// whose owners the ask for access was reviewed by.
///
/// `None` when the catalog no longer holds that listing revision, so a caller asking
/// about the publishing project of such a subscription is answered that this store cannot
/// resolve one rather than with a guess.
///
/// One resolution of that reference, so the listing filter `ListSubscriptions` applies and
/// the guard `DeleteProject` applies cannot name different projects for one access.
pub fn publishing_project_id<'a>(
    domain: &'a Domain,
    subscription: &Subscription,
) -> Option<&'a str> {
    super::listing_revision_publisher(domain, &subscription.listing)
}

/// The `ValidationException` message a project delete is refused with while subscriptions
/// are still held through the project.
///
/// Entirely fixed text — recorded from the service — so it echoes nothing of the request
/// or of the store back.
pub const PROJECT_SUBSCRIPTIONS_FOUND_MESSAGE: &str =
    "Project could not be deleted. Subscriptions found";

/// Whether a subscription this domain holds is held THROUGH the project `project_id`:
/// either it was granted TO that project ([`Subscription::principal`]), or that project
/// published the listing it is ON ([`publishing_project_id`]).
///
/// The STATUS does not come into it: what the deletion check counts is the subscription
/// RECORD the project is named on, whatever the access it records now says — a record the
/// PRODUCER revoked still names the project, and removing the project would leave it naming
/// one nothing resolves, so a revocation does not clear the check. A record the SUBSCRIBER
/// has WITHDRAWN does not count ([`Subscription::is_withdrawn`]): the domain already owes
/// its removal, so nothing is held through the project any more. Asking to skip the check
/// clears it, and takes the records it counted with the project
/// ([`remove_project_subscriptions`]).
pub fn project_holds_subscriptions(domain: &Domain, project_id: &str) -> bool {
    domain
        .subscriptions
        .values()
        .filter(|subscription| !subscription.is_withdrawn())
        .any(|subscription| subscription_is_held_through(domain, subscription, project_id))
}

/// Whether `subscription` names the project `project_id` on either side: as the principal
/// the access is held by, or as the project that published the listing it is on.
///
/// The one reference rule, so the check that refuses a project's delete and the removal
/// that carries the records away with it cannot disagree about which subscriptions a
/// project is named on.
fn subscription_is_held_through(
    domain: &Domain,
    subscription: &Subscription,
    project_id: &str,
) -> bool {
    matches!(
        &subscription.principal,
        SubscribedPrincipalRef::Project(id) if id == project_id
    ) || publishing_project_id(domain, subscription) == Some(project_id)
}

/// Remove from `domain` every subscription held through the project `project_id`, and
/// answer how many went.
///
/// What a project's removal takes with it: a subscription names the project on one of its
/// two sides ([`subscription_is_held_through`]), so once the project is gone the record
/// would name a project nothing resolves — it is retired instead, which is what makes the
/// listing of subscriptions drain once the projects an access ran between are torn down.
/// Nothing to do for a project no subscription is held through, which is every project a
/// delete the check ADMITTED removes.
pub fn remove_project_subscriptions(domain: &mut Domain, project_id: &str) -> usize {
    let retired: Vec<String> = domain
        .subscriptions
        .values()
        .filter(|subscription| subscription_is_held_through(domain, subscription, project_id))
        .map(|subscription| subscription.id.clone())
        .collect();
    for id in &retired {
        domain.subscriptions.remove(id);
    }
    retired.len()
}

/// Retire from `domain` every subscription whose removal the clock already owes at `now`:
/// one the SUBSCRIBER withdrew, [`SUBSCRIPTION_RETIREMENT_MS`] after that call
/// ([`Subscription::retire_at_ms`]).
///
/// Writes exactly what was already owed at this instant whether or not anybody called,
/// which is what lets a reporting operation reach it — so the listing of a domain's
/// subscriptions drains once the withdrawals it reported fall due, and a read of a retired
/// subscription is a miss like a read of one nothing created.
pub fn settle_subscriptions(domain: &mut Domain, now: i64) {
    domain
        .subscriptions
        .retain(|_, subscription| subscription.retire_at_ms.is_none_or(|due| due > now));
}

/// Materialise in `domain` the APPROVED subscription the access of its ACCEPTED
/// subscription request `request_id` is held under, stored at the id `id` with
/// `created_by` as the principal whose call resolved the request.
///
/// `None` — and nothing written — when the domain holds no request under `request_id`, or
/// that request records no principal or no listing to subscribe
/// ([`approved_subscription`]).
///
/// The ONE place an ACCEPTED request's access is recorded, so every path that resolves a
/// request to `ACCEPTED` — a reviewer's decision, or the ask resolving itself because the
/// asker already owns what it asked for — leaves the same record behind.
pub fn record_approved_subscription(
    domain: &mut Domain,
    id: String,
    request_id: &str,
    created_by: String,
    now: i64,
) -> Option<()> {
    let request = domain.subscription_requests.get(request_id)?;
    let subscription = approved_subscription(id.clone(), request, created_by, now)?;
    domain.subscriptions.insert(id, subscription);
    Some(())
}

/// The subscription a decision that ACCEPTS `request` materialises, with the id
/// `id` and `created_by` as the principal whose call took the decision.
///
/// `None` when the stored request records no principal or no listing: a reported
/// subscription requires both (smithy_query operation="GetSubscription"), and the
/// modelled `subscribedPrincipals`/`subscribedListings` are 1..1, so a request that
/// somehow recorded neither materialises nothing rather than a subscription missing a
/// member the model requires.
///
/// The one place a subscription is BUILT, reached through the one place one is recorded
/// ([`record_approved_subscription`]), so no path that resolves a request to ACCEPTED can
/// leave a differently-shaped record behind than another.
pub fn approved_subscription(
    id: String,
    request: &SubscriptionRequest,
    created_by: String,
    now: i64,
) -> Option<Subscription> {
    Some(Subscription {
        id,
        domain_id: request.domain_id.clone(),
        status: SUBSCRIPTION_STATUS_APPROVED.to_string(),
        subscription_request_id: request.id.clone(),
        principal: request.principals.first()?.clone(),
        listing: request.listings.first()?.clone(),
        // The decision that materialised the access is a change to what the domain holds,
        // so the principal that took it is the record's last updater as well as its
        // creator — see [`Subscription::updated_by`].
        updated_by: Some(created_by.clone()),
        created_by,
        created_at_ms: now,
        updated_at_ms: now,
        retain_permissions: None,
        // Nothing has withdrawn the subscription the decision just materialised.
        retire_at_ms: None,
    })
}

/// A stored subscription as every operation that reports one answers it.
///
/// `GetSubscriptionOutput`, `RevokeSubscriptionOutput` and `CancelSubscriptionOutput`
/// declare the same members (smithy_query
/// operation="GetSubscription,RevokeSubscription,CancelSubscription"), so the view is
/// built once here and each handler maps it onto its own generated output struct: a read
/// and a status change cannot then report one stored subscription differently.
#[derive(Debug, Clone)]
pub struct SubscriptionView {
    pub id: String,
    pub created_by: String,
    pub updated_by: Option<String>,
    pub domain_id: String,
    pub status: String,
    pub created_at: ::aws_smithy_types::DateTime,
    pub updated_at: ::aws_smithy_types::DateTime,
    pub subscribed_principal: SubscribedPrincipal,
    pub subscribed_listing: SubscribedListing,
    pub subscription_request_id: Option<String>,
    pub retain_permissions: Option<bool>,
    pub default_subscribed_location: Option<SubscribedLocation>,
}

/// The stored subscription `subscription` of `domain`, as a response reports it.
///
/// `None` when the listing the subscription is on is no longer in the domain's catalog:
/// `subscribedListing` is required, so such a subscription cannot be reported at all and
/// the handler answers a server fault rather than a response missing a required member —
/// the rule [`super::subscription_request_view`] applies to the same reference.
///
/// The asset scope and permissions reported for the listing are the ones the ACCEPTED
/// request carries, since a decision records on that request what it narrowed the access
/// to; a request the store no longer holds leaves them absent rather than inventing a
/// narrowing this store cannot stand behind.
///
/// `defaultSubscribedLocation` is read off that same request: the location is asked for
/// when the request is made and nothing updates it afterwards (no modelled input member
/// carries one on a subscription — smithy_query
/// operation="GetSubscription,RevokeSubscription,CancelSubscription"), so the
/// subscription reports the default its request asked for rather than a second copy that
/// could drift from it.
pub fn subscription_view(
    domain: &Domain,
    subscription: &Subscription,
) -> Option<SubscriptionView> {
    let request = domain
        .subscription_requests
        .get(&subscription.subscription_request_id);
    let asset_scopes = request.map(|request| request.asset_scopes.as_slice());
    let asset_permissions = request.map(|request| request.asset_permissions.as_slice());
    Some(SubscriptionView {
        id: subscription.id.clone(),
        created_by: subscription.created_by.clone(),
        updated_by: subscription.updated_by.clone(),
        domain_id: subscription.domain_id.clone(),
        status: subscription.status.clone(),
        created_at: date_time(subscription.created_at_ms),
        updated_at: date_time(subscription.updated_at_ms),
        subscribed_principal: super::subscribed_principal(domain, &subscription.principal),
        subscribed_listing: super::subscription_requests::subscribed_listing(
            domain,
            asset_scopes.unwrap_or_default(),
            asset_permissions.unwrap_or_default(),
            &subscription.listing,
        )?,
        subscription_request_id: Some(subscription.subscription_request_id.clone()),
        retain_permissions: subscription.retain_permissions,
        default_subscribed_location: request
            .and_then(|request| request.default_subscribed_location.clone()),
    })
}
