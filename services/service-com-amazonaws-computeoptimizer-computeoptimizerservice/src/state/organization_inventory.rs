// SPDX-License-Identifier: CC0-1.0

//! WHICH organization the account belongs to, and which accounts that organization HOLDS.
//!
//! AWS Organizations is the service that records an account's membership of an organization,
//! so no operation of THIS API creates one and none is seeded here: the organization a Compute
//! Optimizer request is answered against is read from the AWS Organizations store that holds
//! it, when the request asks for it — exactly as the instance, volume, database, function and
//! Amazon ECS service analyses are projected from the inventories that own those resources
//! ([`super::ec2_inventory`], [`super::ebs_inventory`], [`super::rds_inventory`],
//! [`super::lambda_inventory`], [`super::ecs_analysis`]).
//!
//! What THIS API writes about a member account is its ENROLLMENT and nothing else
//! ([`super::OrganizationMemberStore`]), which is what `UpdateEnrollmentStatus` writes for
//! "member accounts of the organization", `GetEnrollmentStatusesForOrganization` reports and
//! `GetEnrollmentStatus` counts over.
//!
//! [`organization_membership`] is the ONE reading every organization-facing surface of this
//! service takes — the reader of the organization's enrollment statuses, the
//! organization-wide `includeMemberAccounts` of `UpdateEnrollmentStatus` and of every
//! `Export*Recommendations`, the organization-level preference scope, and the `accountIds` a
//! reader may name — so no two of them can disagree about whether the caller manages an
//! organization or about which accounts it holds.
//!
//! Reads only: the organization roster is another service's state, and nothing here writes to
//! it, nor to this service's own store. It is read under its OWN lock, taken and released
//! before anything else is read; and the roster read out of it is bounded by
//! [`MAX_ORGANIZATION_MEMBER_ACCOUNTS`], so no number of accounts another service's store
//! holds can size the work one request does.

use super::*;

use ::service_com_amazonaws_organizations_awsorganizationsv20161128 as organizations;

/// How many member accounts ONE request reads out of the organization roster, whatever that
/// roster holds: the ceiling of the projection itself, so the work behind a call is bounded by
/// a number THIS service states rather than by how many accounts the organization was given.
///
/// Stated as a multiple of the largest page the reader of those accounts hands out
/// ([`ENROLLMENT_STATUSES_MAX_PAGE_SIZE`]) rather than as a figure of its own, so the bound can
/// never cut a page short; past it the projection stops rather than growing with the roster.
/// The same shape of bound the Amazon EC2 and Lambda projections of this service take
/// ([`MAX_ANALYSED_INSTANCES`]).
pub const MAX_ORGANIZATION_MEMBER_ACCOUNTS: usize = 2 * ENROLLMENT_STATUSES_MAX_PAGE_SIZE;

/// Where the account this service answers for stands in the organization AWS Organizations
/// records for it: the three cases that service's own reading of its roster has
/// (`organizations::state::CallerMembership`), mirrored here so every role test of this crate
/// takes ONE value rather than booleans that could disagree.
///
/// A mirror rather than that type itself, so this crate's own surface states the standings ITS
/// rules are written against and a reader of them needs no second crate's API; the translation
/// is one match in [`organization_membership`], the only place the foreign reading is taken. A
/// delegated administrator is not a standing of its own here: AWS Organizations records one as a
/// member account, which is where this crate counts it until that service's own record of
/// delegated administrators is read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OrganizationStanding {
    /// The account belongs to no organization — a standalone account, which answers for
    /// itself alone and is the manager of its own account.
    #[default]
    NoOrganization,
    /// The account belongs to an organization ANOTHER account manages: a member account,
    /// which neither manages that organization nor is its delegated administrator.
    MemberAccount,
    /// The account is the management account of the organization it belongs to.
    ManagementAccount,
}

/// The organization the account this emulator presents belongs to, as AWS Organizations
/// records it: where that account STANDS in one, and which accounts it holds besides it.
///
/// A snapshot, taken before this service's own store is locked, so the two stores are never
/// held at once. Every surface whose answer depends on the caller's organization role decides
/// it from this one value.
#[derive(Debug, Clone, Default)]
pub struct OrganizationMembership {
    /// Where the account this service answers for stands in the organization AWS Organizations
    /// records for it.
    standing: OrganizationStanding,
    /// The organization's member accounts other than the account this service answers for, in
    /// account-id order — which is also the order a page of them walks, so the account id a
    /// page boundary names places that boundary in the sequence even once the roster it was
    /// read from has moved on. At most [`MAX_ORGANIZATION_MEMBER_ACCOUNTS`] of
    /// them.
    member_account_ids: Vec<String>,
}

impl OrganizationMembership {
    /// Whether the account this service answers for MANAGES an organization — whether it is an
    /// organization's management account.
    ///
    /// AWS Organizations is what records an account's membership of an organization, so the
    /// account manages one exactly when that service holds an organization this account
    /// created: an emulator whose Organizations store records none presents a standalone
    /// account, and one that records an organization this account only BELONGS to presents a
    /// member account, neither of which may be served an organization-wide surface. The ONE
    /// test for the whole crate, so every operation whose surface is served only to a
    /// management account — the reader of the organization's enrollment statuses, and every
    /// operation taking the organization-wide `includeMemberAccounts` — judges the caller the
    /// same way.
    pub fn manages_an_organization(&self) -> bool {
        self.standing == OrganizationStanding::ManagementAccount
    }

    /// Whether the account this service answers for belongs to an organization ANOTHER account
    /// manages — a member account of one, which is neither its management account nor its
    /// delegated administrator.
    ///
    /// The companion of [`Self::manages_an_organization`] for the restrictions the model states
    /// the other way round: not "this surface needs an organization of your own", but "within
    /// your organization, only its manager may do this". The two are different questions, and a
    /// standalone account answers NO to both — it has no organization whose manager could be
    /// asked for, and none whose manager it is not.
    pub fn belongs_to_another_accounts_organization(&self) -> bool {
        self.standing == OrganizationStanding::MemberAccount
    }

    /// The organization's member accounts other than the caller's own, in account-id order:
    /// the accounts `GetEnrollmentStatusesForOrganization` reports a row for, that an
    /// `UpdateEnrollmentStatus` including member accounts writes enrollment into, and that
    /// `GetEnrollmentStatus$numberOfMemberAccountsOptedIn` counts.
    ///
    /// The caller's own account is not among them: its enrollment is its OWN record, which
    /// `GetEnrollmentStatus` reports.
    pub fn member_account_ids(&self) -> &[String] {
        &self.member_account_ids
    }

    /// Whether the organization holds `account_id` as a member account other than the
    /// caller's own.
    pub fn holds_member_account(&self, account_id: &str) -> bool {
        self.member_account_ids.iter().any(|held| held == account_id)
    }

    /// Whether this service can be asked about `account_id`: the account the emulator
    /// presents, or an account AWS Organizations records as a member of the organization that
    /// account manages.
    ///
    /// A management account "specif[ies] the member account for which you want to return
    /// recommendations" by naming it, so the accounts a request may name are the caller's own
    /// and the member accounts of its organization — the very accounts
    /// `GetEnrollmentStatusesForOrganization` reports a row for. An account outside that set is
    /// one this service answers nothing about, and is refused with [`CROSS_ACCOUNT_MESSAGE`].
    ///
    /// Each account's analysis is its OWN: this emulator records an analysis for the account
    /// it presents only, so a request admitted for a member account is answered from that
    /// account's rows — none — rather than from another account's.
    ///
    /// The ONE test for the whole crate, so no two surfaces that take an account id differ on
    /// which accounts they answer for.
    pub fn answers_for_account(&self, account_id: &str) -> bool {
        !is_foreign_account(account_id) || self.holds_member_account(account_id)
    }

    /// Why an `includeMemberAccounts` the request carries cannot be honoured, or `None` when
    /// it can.
    ///
    /// The member is the organization-wide switch every operation that takes it conditions on
    /// the caller's role: it asks for the resources, or the enrollment, of "all member
    /// accounts of the organization", which only a management account or delegated
    /// administrator has. So asking for them while managing no organization
    /// ([`Self::manages_an_organization`]) is refused with [`INCLUDE_MEMBER_ACCOUNTS_MESSAGE`]
    /// before anything is written, rather than accepted as a call over an organization no
    /// account of this emulator belongs to. Asking NOT to include them is what a standalone
    /// account's own call carries and is always honoured.
    pub fn include_member_accounts_rejection(
        &self,
        include_member_accounts: bool,
    ) -> Option<&'static str> {
        (include_member_accounts && !self.manages_an_organization())
            .then_some(INCLUDE_MEMBER_ACCOUNTS_MESSAGE)
    }

    /// Why a `scope` a preference operation carries cannot be honoured, or `None` when it can.
    ///
    /// An organization-level scope ([`SCOPE_ORGANIZATION`]) names the preference of a whole
    /// organization, which the model admits for one caller only wherever it is addressed —
    /// creating it, returning it and deleting it alike: "You can create recommendation
    /// preferences at the organization level (for management accounts of an organization only),
    /// account level, and resource level" (`PutRecommendationPreferences$scope`), "You can
    /// return recommendation preferences that are created at the organization level (for
    /// management accounts of an organization only), account level, and resource level"
    /// (`GetRecommendationPreferencesRequest$scope`), and "You can delete recommendation
    /// preferences that are created at the organization level (for management accounts of an
    /// organization only), account level, and resource level"
    /// (`DeleteRecommendationPreferencesRequest$scope`). A caller that manages no organization
    /// ([`Self::manages_an_organization`]) has no organization to set, read or clear a
    /// preference for, so the request is refused — with the crate's one wording for the
    /// condition ([`INCLUDE_MEMBER_ACCOUNTS_MESSAGE`]) — rather than stored as a record every
    /// resource of the account would then inherit ([`account_scope_precedence`]), answered as a
    /// page of an organization's preferences, or answered as a deletion at a level the caller
    /// cannot operate at. The ONE test for every preference surface that takes a `scope`, so no
    /// two of them judge one and the same `Scope` object differently. Every other scope level
    /// names the caller's own account or one of its resources and is always honoured.
    pub fn organization_scope_rejection(&self, scope: Option<&Scope>) -> Option<&'static str> {
        let names_the_organization =
            scope.and_then(|scope| scope.name.as_deref()) == Some(SCOPE_ORGANIZATION);
        (names_the_organization && !self.manages_an_organization())
            .then_some(INCLUDE_MEMBER_ACCOUNTS_MESSAGE)
    }

    /// Why a `savingsEstimationMode` the preference writer carries cannot be honoured, or
    /// `None` when it can.
    ///
    /// The member is the one preference whose model documentation restricts WHO may turn it on
    /// rather than which resources it applies to: "Specify the `AfterDiscounts` status to
    /// activate the preference, or specify `BeforeDiscounts` to deactivate the preference.
    /// Only the account manager or delegated administrator of your organization can activate
    /// this preference" (`PutRecommendationPreferences$savingsEstimationMode`). The preference
    /// activates the savings reported net of the discounts the PAYER holds, which is the
    /// organization's own record rather than a member account's, so an account that belongs to
    /// an organization ANOTHER account manages
    /// ([`Self::belongs_to_another_accounts_organization`]) is refused the ACTIVATING value —
    /// with the writer's wording for the condition
    /// ([`SAVINGS_ESTIMATION_MODE_ACTIVATION_MESSAGE`]) — rather than handed a preference the
    /// model says it cannot activate and a reader would then answer net of discounts it does
    /// not hold.
    ///
    /// The sentence restricts the activation within an ORGANIZATION ("of your organization"),
    /// so it leaves alone a caller that is the manager of the account it asks for: the
    /// organization's management account, and a standalone account, which belongs to no
    /// organization whose manager could be asked for. The DEACTIVATING value is restricted
    /// nowhere — it is what the service does for an account that sets no preference at all —
    /// and is honoured for every caller.
    pub fn savings_estimation_mode_rejection(
        &self,
        savings_estimation_mode: Option<&str>,
    ) -> Option<&'static str> {
        let activates = savings_estimation_mode == Some(SAVINGS_ESTIMATION_AFTER_DISCOUNTS);
        (activates && self.belongs_to_another_accounts_organization())
            .then_some(SAVINGS_ESTIMATION_MODE_ACTIVATION_MESSAGE)
    }
}

/// What the preference writer answers a caller that cannot ACTIVATE the savings estimation
/// mode preference: the condition the member states — "Only the account manager or delegated
/// administrator of your organization can activate this preference"
/// (`PutRecommendationPreferences$savingsEstimationMode`) — worded as this service words its
/// other refusal for a caller whose organization role does not carry a surface
/// ([`crate::ops::get_enrollment_statuses_for_organization::NOT_A_MANAGEMENT_ACCOUNT_MESSAGE`]):
/// it states what the caller cannot do and the account roles that can, and takes nothing from
/// the request.
pub const SAVINGS_ESTIMATION_MODE_ACTIVATION_MESSAGE: &str =
    "You can't activate the savings estimation mode preference. This might be because you \
     aren't the account manager or delegated administrator of your organization.";

/// The organization AWS Organizations records for the account this emulator presents.
///
/// An emulator that does not hold the AWS Organizations store and one whose account belongs to
/// no organization read the same standalone membership — never an organization this service
/// made up; an account that belongs to an organization ANOTHER account manages reads that
/// standing and no member account, since a member account is answered none of the organization's
/// roster.
///
/// The roster READ is the organization's own account records minus its management account,
/// whose enrollment is its own record rather than a member row, ordered by account id and
/// bounded by [`MAX_ORGANIZATION_MEMBER_ACCOUNTS`].
pub fn organization_membership<Eng: Send + Sync + 'static>(engine: &Eng) -> OrganizationMembership {
    let Some(roster) = organizations::state::service_state(engine) else {
        return OrganizationMembership::default();
    };
    let roster = roster.lock();
    // Which organization the CALLING account belongs to, and where it stands in it, is AWS
    // Organizations' own reading of its roster
    // (`organizations::state::ComAmazonawsOrganizationsAwsorganizationsv20161128State::caller_membership`),
    // so this takes that answer rather than deciding membership a second time here.
    let standing = match roster.caller_membership() {
        organizations::state::CallerMembership::NoOrganization => {
            OrganizationStanding::NoOrganization
        }
        organizations::state::CallerMembership::MemberAccount => {
            OrganizationStanding::MemberAccount
        }
        organizations::state::CallerMembership::ManagementAccount => {
            OrganizationStanding::ManagementAccount
        }
    };
    if standing != OrganizationStanding::ManagementAccount {
        return OrganizationMembership {
            standing,
            member_account_ids: Vec::new(),
        };
    }
    // The management account the roster is filtered against comes from the SAME organization
    // record the standing above was read from, so the two cannot disagree: a reading that holds
    // no organization holds no management account to filter by either, and takes the standalone
    // membership rather than filtering the roster against an account id nothing names.
    let Some(organization) = roster.caller_organization() else {
        return OrganizationMembership::default();
    };
    let management_account = organization.master_account_id.clone();
    // The roster is keyed by account id in a sorted map, so taking the ids in iteration order
    // is account-id order; the ceiling stops the projection rather than growing with it.
    let member_account_ids: Vec<String> = roster
        .accounts
        .keys()
        .filter(|account_id| **account_id != management_account)
        .take(MAX_ORGANIZATION_MEMBER_ACCOUNTS)
        .cloned()
        .collect();
    OrganizationMembership {
        standing,
        member_account_ids,
    }
}
