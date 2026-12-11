// SPDX-License-Identifier: CC0-1.0

//! The agreement acceptances an account holds: what one records, which values name one,
//! and which requests the status it is in refuses.
//!
//! An acceptance is the account's own record that it accepted an agreement
//! (`AgreementAcceptance`: "describes an agreement that your account accepted, and the
//! version that you accepted"), so unlike the agreement itself
//! ([`super::AGREEMENTS`]) it IS state: a create mints one, an update moves its status or
//! the version it records, a delete removes it. "An account has at most one agreement
//! acceptance for each agreement, in any status"
//! (`CreateAgreementAcceptance`), so the agreement an acceptance names is what makes two
//! of them the same one — and that rule is also what bounds this store: it can hold no
//! more acceptances than there are published agreements.
//!
//! Which values address an acceptance, and how one that addresses none is refused, lives
//! here for the same reason it does for the other resources of this service: the four
//! operations that take an `AcceptanceIdOrArn` must tell a bad request apart from a
//! missing resource the same way.

use std::time::SystemTime;

use super::{
    resource_conflict, resource_not_found, ComAmazonawsEndusermessagingEndusermessagingState,
    UnreachableResource,
};

/// The `agreement-acceptance` resource segment of an acceptance's ARN, and the
/// `resourceType` an error about one reports — in the same hyphenated resource vocabulary
/// every other resource of this service is named by.
pub const AGREEMENT_ACCEPTANCE_RESOURCE: &str = "agreement-acceptance";

/// The resource prefix a system-generated `acceptanceId` carries, which is what
/// [`ComAmazonawsEndusermessagingEndusermessagingState::mint_agreement_acceptance_id`]
/// mints every identifier of this resource with: this resource's initials, as the other
/// minted identifiers of this API carry theirs (`bp-`, `ncc-`).
pub const ACCEPTANCE_ID_PREFIX: &str = "aa";

/// The longest a bare `acceptanceId` is, as `AcceptanceIdOrArn`'s `@length(1..256)`
/// declares it (`smithy_query(query="shape",shape="AcceptanceIdOrArn")`).
const ACCEPTANCE_ID_MAX_LENGTH: usize = 256;

/// The member every operation that addresses an acceptance carries the identifier on.
pub const ACCEPTANCE_ID_MEMBER: &str = "acceptanceId";

/// The member an update carries a requested status on.
pub const ACCEPTANCE_STATUS_MEMBER: &str = "acceptanceStatus";

/// The member an update carries the version it accepts on.
pub const ACCEPTED_AGREEMENT_VERSION_MEMBER: &str = "acceptedAgreementVersion";

/// `acceptanceStatus` of an acceptance that is in force — a member of
/// `crate::ops::types::ACCEPTANCE_STATUS_VALUES`.
pub const ACCEPTED_STATUS: &str = "ACCEPTED";

/// `acceptanceStatus` of an acceptance the account withdrew, which keeps the record
/// visible (`DeleteAgreementAcceptance`: "to withdraw your acceptance but keep the record
/// visible, use UpdateAgreementAcceptance with an acceptanceStatus of WITHDRAWN").
pub const WITHDRAWN_STATUS: &str = "WITHDRAWN";

/// `acceptanceStatus` of an acceptance AWS revoked. `AgreementAcceptance$acceptanceStatus`
/// documents it as AWS's alone to set ("only AWS sets the REVOKED status"), so no request
/// may ask for it.
pub const REVOKED_STATUS: &str = "REVOKED";

/// The conflict `Reason` token for a create refused because the account already holds an
/// acceptance of that agreement.
pub const AGREEMENT_ALREADY_ACCEPTED_REASON: &str = "AGREEMENT_ALREADY_ACCEPTED";

/// The conflict `Reason` token for a request refused because the acceptance it names is
/// revoked.
pub const ACCEPTANCE_REVOKED_REASON: &str = "ACCEPTANCE_REVOKED";

/// A persisted agreement acceptance: everything the acceptance operations report.
#[derive(Debug, Clone)]
pub struct AgreementAcceptanceRecord {
    /// The minted `acceptanceId`.
    pub id: String,
    /// `acceptanceArn`, built once at create time from the request's Region.
    pub arn: String,
    /// `accountId` — the account that accepted the agreement, which is the one account
    /// this emulator presents.
    pub account_id: String,
    /// `homeRegion` — "the AWS Region where you created the agreement acceptance".
    pub home_region: String,
    /// `acceptanceStatus`, one of [`ACCEPTED_STATUS`], [`WITHDRAWN_STATUS`],
    /// [`REVOKED_STATUS`].
    pub status: String,
    /// `agreementName` — the agreement these terms belong to, which is what makes two
    /// acceptances the same one.
    pub agreement_name: String,
    /// `acceptedAgreementVersion` — the version of that agreement the account accepted.
    pub accepted_agreement_version: String,
    pub created_at: SystemTime,
    /// `updatedAt` — when the acceptance last CHANGED, absent until it changes at all.
    pub updated_at: Option<SystemTime>,
    /// The tags this acceptance carries, in the order they were written.
    pub tags: Vec<(String, String)>,
}

/// The ARN of an agreement acceptance in `region`.
#[must_use]
pub fn agreement_acceptance_arn(region: &str, acceptance_id: &str) -> String {
    ::engine::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("{AGREEMENT_ACCEPTANCE_RESOURCE}/{acceptance_id}"),
    )
}

/// Whether `candidate` is a bare `acceptanceId`: the system-generated identifier this
/// service mints, its resource prefix followed by a hyphen and a body of the
/// identifier shape's own character class, inside that shape's length.
fn is_acceptance_id(candidate: &str) -> bool {
    candidate.len() <= ACCEPTANCE_ID_MAX_LENGTH
        && candidate
            .strip_prefix(ACCEPTANCE_ID_PREFIX)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|body| {
                !body.is_empty() && body.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
}

/// The `acceptanceId` a well-formed `AcceptanceIdOrArn` names, whichever of the two forms
/// it took, or `None` for a value that is neither.
///
/// A bare identifier names itself; an ARN of this service's `agreement-acceptance`
/// resource names the identifier in its resource field. Whether that identifier reaches a
/// stored acceptance is a separate question, asked after this one.
#[must_use]
pub fn acceptance_id_of(id_or_arn: &str) -> Option<&str> {
    if is_acceptance_id(id_or_arn) {
        return Some(id_or_arn);
    }
    let id = super::resource_id_from_arn(id_or_arn, AGREEMENT_ACCEPTANCE_RESOURCE)?;
    is_acceptance_id(id).then_some(id)
}

/// `ValidationException` for an `AcceptanceIdOrArn` that is not an identifier of an
/// agreement acceptance at all — neither a bare `acceptanceId` nor the ARN of one.
///
/// Such a value can name an acceptance in no state, so it is a refusal about the input
/// rather than about a missing resource, exactly as the identifier gates of this
/// service's other resources are ([`super::invalid_brand_profile_id`]). The fixed text is
/// this refusal's; the only variable part is the value the request gave.
#[must_use]
pub fn invalid_acceptance_id(
    member: &str,
    id_or_arn: &str,
) -> crate::ops::types::ValidationException {
    let stated = format!("invalid agreement acceptance ID format: {id_or_arn}");
    crate::ops::types::ValidationException {
        message: stated.clone(),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: member.to_string(),
            message: stated,
        }]),
    }
}

/// `ResourceNotFoundException` for an `AcceptanceIdOrArn` that names no stored
/// acceptance. The message is built from the request, so it names the value given.
#[must_use]
pub fn agreement_acceptance_not_found(
    id_or_arn: &str,
) -> crate::ops::types::ResourceNotFoundException {
    resource_not_found(AGREEMENT_ACCEPTANCE_RESOURCE, id_or_arn)
}

/// `ConflictException` for a create of an acceptance the account already holds for that
/// agreement, in whatever status.
#[must_use]
pub fn agreement_already_accepted_conflict(
    acceptance_id: &str,
) -> crate::ops::types::ConflictException {
    resource_conflict(
        AGREEMENT_ALREADY_ACCEPTED_REASON,
        AGREEMENT_ACCEPTANCE_RESOURCE,
        acceptance_id,
    )
}

/// `ConflictException` for an update of an acceptance AWS revoked, which
/// `UpdateAgreementAcceptance` refuses ("you can't update an agreement acceptance while
/// its status is REVOKED").
#[must_use]
pub fn acceptance_revoked_conflict(acceptance_id: &str) -> crate::ops::types::ConflictException {
    resource_conflict(
        ACCEPTANCE_REVOKED_REASON,
        AGREEMENT_ACCEPTANCE_RESOURCE,
        acceptance_id,
    )
}

/// `ValidationException` for a delete of an acceptance AWS revoked, which
/// `DeleteAgreementAcceptance` refuses ("you can't delete an agreement acceptance while
/// its status is REVOKED").
///
/// A `ValidationException` because that operation models no `ConflictException` to answer
/// with: the refusal is about the request as a whole — the acceptance it addressed cannot
/// be deleted at all while AWS holds it revoked — so no `fieldList` names a member at
/// fault, exactly as this service's other whole-request refusals name none
/// ([`super::nothing_to_update`]).
#[must_use]
pub fn revoked_acceptance_not_deletable() -> crate::ops::types::ValidationException {
    crate::ops::types::ValidationException {
        message: format!(
            "An agreement acceptance cannot be deleted while its status is {REVOKED_STATUS}"
        ),
        field_list: None,
    }
}

/// `ValidationException` for a request asking for a status only AWS sets.
///
/// The fixed text names the status and the rule; `fieldList` names the member the value
/// arrived on.
#[must_use]
pub fn status_only_aws_sets() -> crate::ops::types::ValidationException {
    let stated = format!("Only AWS sets the {REVOKED_STATUS} status");
    crate::ops::types::ValidationException {
        message: stated.clone(),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: ACCEPTANCE_STATUS_MEMBER.to_string(),
            message: stated,
        }]),
    }
}

/// `ValidationException` for an update that accepts again without naming the version it
/// accepts, which `UpdateAgreementAcceptanceInput$acceptanceStatus` requires ("to change
/// the status from WITHDRAWN to ACCEPTED, you must also specify
/// acceptedAgreementVersion").
///
/// The member at fault is the one the request has to add, so that is the member
/// `fieldList` names; the fixed text states the rule and names the two statuses it is
/// about.
#[must_use]
pub fn accepting_again_needs_a_version() -> crate::ops::types::ValidationException {
    let stated = format!(
        "Changing the status from {WITHDRAWN_STATUS} to {ACCEPTED_STATUS} requires \
         {ACCEPTED_AGREEMENT_VERSION_MEMBER}"
    );
    crate::ops::types::ValidationException {
        message: stated.clone(),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: ACCEPTED_AGREEMENT_VERSION_MEMBER.to_string(),
            message: stated,
        }]),
    }
}

/// `ValidationException` for an update that withdraws an acceptance and names a version to
/// accept in the same request, which
/// `UpdateAgreementAcceptanceInput$acceptedAgreementVersion` forbids ("don't specify it
/// together with an acceptanceStatus of WITHDRAWN").
///
/// The two members ask for opposite things, and the one the caller can drop is the
/// version, so that is the member `fieldList` names.
#[must_use]
pub fn version_with_a_withdrawal() -> crate::ops::types::ValidationException {
    let stated = format!(
        "{ACCEPTED_AGREEMENT_VERSION_MEMBER} must not be specified with an \
         {ACCEPTANCE_STATUS_MEMBER} of {WITHDRAWN_STATUS}"
    );
    crate::ops::types::ValidationException {
        message: stated.clone(),
        field_list: Some(vec![crate::ops::types::ValidationExceptionField {
            path: ACCEPTED_AGREEMENT_VERSION_MEMBER.to_string(),
            message: stated,
        }]),
    }
}

/// The modelled `AgreementAcceptance`, read back off a stored record, carrying
/// `agreement` when the caller asked for it and nothing when it did not.
///
/// Every operation that projects an acceptance reports it through here, so one record has
/// one rendering whichever operation returns it — and the agreement, which "the response
/// includes only when you request it", is the one member that differs between them.
#[must_use]
pub fn agreement_acceptance_view(
    record: &AgreementAcceptanceRecord,
    agreement: Option<crate::ops::types::Agreement>,
) -> crate::ops::types::AgreementAcceptance {
    crate::ops::types::AgreementAcceptance {
        acceptance_id: record.id.clone(),
        acceptance_arn: record.arn.clone(),
        account_id: record.account_id.clone(),
        home_region: Some(record.home_region.clone()),
        acceptance_status: record.status.clone(),
        agreement_name: record.agreement_name.clone(),
        accepted_agreement_version: record.accepted_agreement_version.clone(),
        agreement,
        created_at: super::timestamp(record.created_at),
        updated_at: record.updated_at.map(super::timestamp),
        // A resource with no tags carries no `tags` member at all, as every other
        // absent optional member of this API's responses does; a resource that carries
        // tags reports them in the order they were written.
        tags: (!record.tags.is_empty())
            .then(|| record.tags.iter().map(super::tag_view).collect()),
    }
}

/// Apply an update to a stored acceptance, answering whether that was a change.
///
/// Only the members the request supplies are considered, and each of them is a scalar
/// with no clear sentinel: a supplied value replaces the stored one and an omitted one
/// preserves it. A call that leaves every member at the value it already had changes
/// nothing at all — `updatedAt` included, since that instant reports when the acceptance
/// last changed rather than when it was last written to.
pub fn apply_agreement_acceptance_update(
    record: &mut AgreementAcceptanceRecord,
    status: Option<String>,
    accepted_version: Option<String>,
    now: SystemTime,
) -> bool {
    let mut changed = false;
    if let Some(status) = status {
        changed |= record.status != status;
        record.status = status;
    }
    if let Some(version) = accepted_version {
        changed |= record.accepted_agreement_version != version;
        record.accepted_agreement_version = version;
    }
    if changed {
        record.updated_at = Some(now);
    }
    changed
}

impl ComAmazonawsEndusermessagingEndusermessagingState {
    /// Mint a fresh, unused `acceptanceId`.
    ///
    /// The form is this resource's prefix plus a body of
    /// [`super::MINTED_ID_BODY_LENGTH`] characters drawn from fresh entropy
    /// ([`super::minted_id`]), which satisfies `AcceptanceIdOrArn`'s
    /// `@length(1..256)` and `^[A-Za-z0-9_:/-]+$`. The loop re-draws rather than ever
    /// handing back an id already in use.
    pub fn mint_agreement_acceptance_id(&mut self) -> String {
        loop {
            let id = super::minted_id(ACCEPTANCE_ID_PREFIX);
            if !self.agreement_acceptances.contains_key(&id) {
                return id;
            }
        }
    }

    /// Resolve an `AcceptanceIdOrArn` to the id of a stored acceptance.
    ///
    /// The two ways a value reaches no acceptance are different failures, so they are
    /// told apart before any lookup: a value that is not an identifier of this resource
    /// at all cannot name an acceptance in any state, and is refused as invalid input
    /// against the `member` it arrived on; an identifier of the documented form that this
    /// state holds no record for is refused as not found.
    pub fn resolve_agreement_acceptance_id(
        &self,
        member: &str,
        id_or_arn: &str,
    ) -> Result<&str, UnreachableResource> {
        let Some(id) = acceptance_id_of(id_or_arn) else {
            return Err(UnreachableResource::Invalid(invalid_acceptance_id(
                member, id_or_arn,
            )));
        };
        self.agreement_acceptances
            .get_key_value(id)
            .map(|(id, _)| id.as_str())
            .ok_or_else(|| {
                UnreachableResource::NotFound(agreement_acceptance_not_found(id_or_arn))
            })
    }

    /// The acceptance this account holds for `agreement_name`, in whatever status, or
    /// `None` when it holds none.
    ///
    /// "An account has at most one agreement acceptance for each agreement, in any
    /// status", so this answers whether a create would be a second one. The scan is over
    /// a map bounded by the published catalog.
    #[must_use]
    pub fn agreement_acceptance_of(&self, agreement_name: &str) -> Option<&AgreementAcceptanceRecord> {
        self.agreement_acceptances
            .values()
            .find(|record| record.agreement_name == agreement_name)
    }
}
