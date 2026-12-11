// SPDX-License-Identifier: CC0-1.0

//! The workload identity an EKS Pod Identity association carries: the record the store
//! keeps for one, its projection onto the modelled response shape, and the rules a
//! create and an update are held to.
//!
//! `CreatePodIdentityAssociation` and `UpdatePodIdentityAssociation` both take a
//! `workloadIdentityConfig` (`WorkloadIdentityConfigRequest`: `enabled`, `templateArn`,
//! `providerArn`) and the association they answer with reports a
//! `WorkloadIdentityConfigResponse` of the same three members, so what the create stored
//! and the last update changed is what every read of the association reports.
//!
//! The rules both calls are held to are the ones the model states for those members:
//!
//! * `enabled` "is required when you include `workloadIdentityConfig` in a create
//!   request", and on an update an omitted member "keeps its current value";
//! * "Provide `templateArn` and `providerArn` together";
//! * "To enable workload identity, set `enabled` to `true` and provide `templateArn` and
//!   `providerArn`" — on an update, "unless the association already has them";
//! * "You can't enable workload identity on an association that also sets
//!   `targetRoleArn`";
//! * an update clears the pair by setting both ARNs "to an empty string", and "you can do
//!   this only while workload identity is disabled, or in the same request that disables
//!   it".
//!
//! A disabled association keeps its ARNs ("The association keeps its ARNs, so you can
//! enable workload identity again without providing them"), which is why `enabled` is held
//! beside them rather than standing for their absence.

use super::*;

/// One association's workload identity configuration, as the create wrote it and the
/// updates since left it.
///
/// Held on the association record ([`PodIdentityAssociationRecord::workload_identity`])
/// and projected by [`Self::to_response`]; an association that was never given a
/// configuration holds none, and reports none.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkloadIdentityRecord {
    /// "Whether workload identity is enabled for the association. When this value is
    /// `false`, the `templateArn` and `providerArn` values, if present, aren't in effect"
    /// (`WorkloadIdentityConfigResponse$enabled`) — two states, so it is stored as the
    /// boolean it is rather than as the absence of the ARNs.
    pub enabled: bool,
    /// The IAM workload identity template ARN stored on the association, kept across a
    /// disable.
    pub template_arn: Option<String>,
    /// The IAM Workload Identity Provider ARN stored on the association, kept across a
    /// disable.
    pub provider_arn: Option<String>,
}

impl WorkloadIdentityRecord {
    /// This record as the modelled `WorkloadIdentityConfigResponse`: the three members
    /// that shape declares, read off the record and nothing else.
    #[must_use]
    pub fn to_response(&self) -> WorkloadIdentityConfigResponse {
        WorkloadIdentityConfigResponse {
            enabled: Some(self.enabled),
            template_arn: self.template_arn.clone(),
            provider_arn: self.provider_arn.clone(),
        }
    }

    /// The provider ARN an exchange against this association reports, which is the one
    /// stored here only while workload identity is ENABLED: `AssumeRoleForPodIdentity`
    /// returns `workloadIdentityProviderArn` "only for associations with workload
    /// identity enabled", and a disabled association's ARNs "aren't in effect".
    #[must_use]
    pub fn programmed_provider_arn(&self) -> Option<String> {
        self.enabled.then(|| self.provider_arn.clone()).flatten()
    }
}

/// The sentence a create that includes a `workloadIdentityConfig` without saying whether
/// workload identity is on is refused with (`WorkloadIdentityConfigRequest$enabled`: "This
/// value is required when you include `workloadIdentityConfig` in a create request").
pub const WORKLOAD_IDENTITY_ENABLED_REQUIRED: &str =
    "When workloadIdentityConfig is specified in a create request, enabled must be specified";

/// The sentence a request that names one of the two workload identity ARNs without the
/// other is refused with (`WorkloadIdentityConfigRequest$templateArn`: "Provide
/// `templateArn` and `providerArn` together").
pub const WORKLOAD_IDENTITY_ARNS_TOGETHER: &str =
    "templateArn and providerArn must be specified together";

/// The sentence a request that would leave workload identity enabled without both ARNs is
/// refused with ("To enable workload identity, set `enabled` to `true` and provide
/// `templateArn` and `providerArn`").
pub const WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS: &str =
    "When workload identity is enabled, templateArn and providerArn must be specified";

/// The sentence a request that would leave workload identity enabled on an association
/// that also names a target role is refused with ("You can't enable workload identity on
/// an association that also sets `targetRoleArn`").
pub const WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE: &str =
    "Workload identity cannot be enabled on an association that specifies targetRoleArn";

/// The sentence a request that clears the two ARNs while workload identity stays enabled
/// is refused with ("Clear the ARNs ... You can do this only while workload identity is
/// disabled, or in the same request that disables it").
pub const WORKLOAD_IDENTITY_CLEAR_NEEDS_DISABLED: &str =
    "templateArn and providerArn can only be cleared while workload identity is disabled";

/// What the request says about one of the two ARNs: nothing, a value, or the empty string
/// an update clears it with.
enum ArnChange<'a> {
    /// The member is absent: it keeps whatever the association holds.
    Absent,
    /// The member names an ARN.
    Set(&'a str),
    /// The member is the empty string, which is how an update clears the pair.
    Cleared,
}

impl<'a> ArnChange<'a> {
    fn of(member: Option<&'a String>) -> Self {
        match member.map(|value| value.trim()) {
            None => Self::Absent,
            Some("") => Self::Cleared,
            Some(value) => Self::Set(value),
        }
    }
}

/// The pair of ARNs a request leaves on the association, starting from `current`, or the
/// refusal that pair breaks: the two members travel together, so one named without the
/// other changes nothing and is refused rather than half-applied.
fn merged_arns(
    requested: &WorkloadIdentityConfigRequest,
    current: (Option<String>, Option<String>),
) -> Result<(Option<String>, Option<String>), &'static str> {
    let template = ArnChange::of(requested.template_arn.as_ref());
    let provider = ArnChange::of(requested.provider_arn.as_ref());
    match (template, provider) {
        (ArnChange::Absent, ArnChange::Absent) => Ok(current),
        (ArnChange::Set(template), ArnChange::Set(provider)) => {
            Ok((Some(template.to_string()), Some(provider.to_string())))
        }
        (ArnChange::Cleared, ArnChange::Cleared) => Ok((None, None)),
        // Everything else names one of the pair and not the other — including a request
        // that sets one and clears the other, which is no more a pair than naming one
        // alone.
        _ => Err(WORKLOAD_IDENTITY_ARNS_TOGETHER),
    }
}

/// The configuration a `CreatePodIdentityAssociation` stores for the association it
/// writes, or the refusal the request earns.
///
/// `None` for a create that includes no `workloadIdentityConfig`: an association that was
/// never given one holds none, and reports none.
///
/// `target_role_arn` is the create's own `targetRoleArn`, because workload identity and a
/// target role cannot both be set on one association.
pub fn created_workload_identity(
    requested: Option<&WorkloadIdentityConfigRequest>,
    target_role_arn: Option<&str>,
) -> Result<Option<WorkloadIdentityRecord>, &'static str> {
    let Some(requested) = requested else {
        return Ok(None);
    };
    // The create has no stored value to fall back on, so an omitted `enabled` says
    // nothing at all about the configuration it asks for.
    let Some(enabled) = requested.enabled else {
        return Err(WORKLOAD_IDENTITY_ENABLED_REQUIRED);
    };
    let (template_arn, provider_arn) = merged_arns(requested, (None, None))?;
    let record = WorkloadIdentityRecord {
        enabled,
        template_arn,
        provider_arn,
    };
    enabled_is_admitted(&record, target_role_arn)?;
    Ok(Some(record))
}

/// The configuration an `UpdatePodIdentityAssociation` leaves on `current`, or the refusal
/// the request earns.
///
/// Every member of the request is optional and an omitted one "keeps its current value",
/// so the result is the stored configuration with what the request states applied to it;
/// an association that held none starts from a disabled configuration with no ARNs, which
/// is what it has.
///
/// `target_role_arn` is the target role the association carries AFTER the update, because
/// the rule is about the association the update leaves behind: the same request may enable
/// workload identity and clear the target role.
pub fn updated_workload_identity(
    current: Option<&WorkloadIdentityRecord>,
    requested: &WorkloadIdentityConfigRequest,
    target_role_arn: Option<&str>,
) -> Result<Option<WorkloadIdentityRecord>, &'static str> {
    let held = current.cloned().unwrap_or_default();
    let (template_arn, provider_arn) =
        merged_arns(requested, (held.template_arn, held.provider_arn))?;
    let record = WorkloadIdentityRecord {
        // "Changing the ARNs doesn't change `enabled`", and an omitted member keeps its
        // current value.
        enabled: requested.enabled.unwrap_or(held.enabled),
        template_arn,
        provider_arn,
    };
    // "Clear the ARNs: ... You can do this only while workload identity is disabled, or in
    // the same request that disables it" — judged on the association the update leaves,
    // which is what both halves of that sentence describe.
    if record.enabled
        && record.template_arn.is_none()
        && requested
            .template_arn
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
    {
        return Err(WORKLOAD_IDENTITY_CLEAR_NEEDS_DISABLED);
    }
    enabled_is_admitted(&record, target_role_arn)?;
    Ok(Some(record))
}

/// The configuration an update that says NOTHING about workload identity leaves on
/// `current`, or the refusal the rest of the request earns from it.
///
/// An omitted member keeps its current value, so the configuration itself is untouched —
/// but the association's target role may have changed in the same request, and workload
/// identity that stays enabled still excludes one.
pub fn retained_workload_identity(
    current: Option<&WorkloadIdentityRecord>,
    target_role_arn: Option<&str>,
) -> Result<Option<WorkloadIdentityRecord>, &'static str> {
    let Some(current) = current else {
        return Ok(None);
    };
    enabled_is_admitted(current, target_role_arn)?;
    Ok(Some(current.clone()))
}

/// Whether the configuration `record` leaves the association in may be ENABLED: the two
/// rules that hold on an enabled association, whichever call left it that way.
///
/// A disabled configuration is held to neither — it keeps the ARNs it has, or none, and
/// an association that is not using workload identity may name a target role.
fn enabled_is_admitted(
    record: &WorkloadIdentityRecord,
    target_role_arn: Option<&str>,
) -> Result<(), &'static str> {
    if !record.enabled {
        return Ok(());
    }
    if record.template_arn.is_none() || record.provider_arn.is_none() {
        return Err(WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS);
    }
    if target_role_arn.is_some() {
        return Err(WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE_ARN: &str = "arn:aws:iam::000000000000:workload-identity-template/template";
    const PROVIDER_ARN: &str = "arn:aws:iam::000000000000:workload-identity-provider/provider";
    const OTHER_TEMPLATE_ARN: &str =
        "arn:aws:iam::000000000000:workload-identity-template/other-template";
    const OTHER_PROVIDER_ARN: &str =
        "arn:aws:iam::000000000000:workload-identity-provider/other-provider";
    const TARGET_ROLE_ARN: &str = "arn:aws:iam::111122223333:role/target";

    /// What one of the rows below expects: the configuration the call leaves, or the
    /// refusal it earns.
    type Outcome = Result<Option<WorkloadIdentityRecord>, &'static str>;

    /// One row of the create table: the case, the request, the association's target role
    /// and the expected outcome.
    type CreateRow = (
        &'static str,
        Option<WorkloadIdentityConfigRequest>,
        Option<&'static str>,
        Outcome,
    );

    /// One row of the update table: the case, the stored configuration, the request, the
    /// target role the association carries after the update and the expected outcome.
    type UpdateRow<'a> = (
        &'static str,
        Option<&'a WorkloadIdentityRecord>,
        WorkloadIdentityConfigRequest,
        Option<&'static str>,
        Outcome,
    );

    /// One row of the table for an update that states no configuration: the case, the
    /// stored one, the target role after the update and the expected outcome.
    type RetainRow<'a> = (
        &'static str,
        Option<&'a WorkloadIdentityRecord>,
        Option<&'static str>,
        Outcome,
    );

    fn requested(
        enabled: Option<bool>,
        template_arn: Option<&str>,
        provider_arn: Option<&str>,
    ) -> WorkloadIdentityConfigRequest {
        WorkloadIdentityConfigRequest {
            enabled,
            template_arn: template_arn.map(str::to_string),
            provider_arn: provider_arn.map(str::to_string),
        }
    }

    fn enabled_record() -> WorkloadIdentityRecord {
        WorkloadIdentityRecord {
            enabled: true,
            template_arn: Some(TEMPLATE_ARN.to_string()),
            provider_arn: Some(PROVIDER_ARN.to_string()),
        }
    }

    /// RULE: a create stores exactly the configuration the request states, and refuses one
    /// the model's rules do not admit. The table spans what the rule generalises over:
    /// whether the member is there at all, whether `enabled` is stated, whether the ARNs
    /// come as a pair, and whether the association also names a target role.
    #[test]
    fn a_create_stores_the_configuration_the_rules_admit() {
        let cases: Vec<CreateRow> = vec![
            ("no configuration at all", None, None, Ok(None)),
            (
                "no configuration, with a target role",
                None,
                Some(TARGET_ROLE_ARN),
                Ok(None),
            ),
            (
                "enabled with both ARNs",
                Some(requested(Some(true), Some(TEMPLATE_ARN), Some(PROVIDER_ARN))),
                None,
                Ok(Some(enabled_record())),
            ),
            (
                "disabled with both ARNs",
                Some(requested(Some(false), Some(TEMPLATE_ARN), Some(PROVIDER_ARN))),
                None,
                Ok(Some(WorkloadIdentityRecord {
                    enabled: false,
                    ..enabled_record()
                })),
            ),
            (
                "disabled with no ARNs, beside a target role",
                Some(requested(Some(false), None, None)),
                Some(TARGET_ROLE_ARN),
                Ok(Some(WorkloadIdentityRecord::default())),
            ),
            (
                "enabled without saying so",
                Some(requested(None, Some(TEMPLATE_ARN), Some(PROVIDER_ARN))),
                None,
                Err(WORKLOAD_IDENTITY_ENABLED_REQUIRED),
            ),
            (
                "only the template ARN",
                Some(requested(Some(true), Some(TEMPLATE_ARN), None)),
                None,
                Err(WORKLOAD_IDENTITY_ARNS_TOGETHER),
            ),
            (
                "only the provider ARN",
                Some(requested(Some(true), None, Some(PROVIDER_ARN))),
                None,
                Err(WORKLOAD_IDENTITY_ARNS_TOGETHER),
            ),
            (
                "enabled with no ARNs",
                Some(requested(Some(true), None, None)),
                None,
                Err(WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS),
            ),
            (
                "enabled beside a target role",
                Some(requested(Some(true), Some(TEMPLATE_ARN), Some(PROVIDER_ARN))),
                Some(TARGET_ROLE_ARN),
                Err(WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE),
            ),
        ];

        for (case, request, target_role_arn, expected) in cases {
            let actual = created_workload_identity(request.as_ref(), target_role_arn);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an update applies what the request states to the stored configuration and
    /// keeps every member it omits. The table spans what the rule generalises over: which
    /// members the request carries, whether the association held a configuration already,
    /// and whether the result would be enabled.
    #[test]
    fn an_update_applies_what_it_states_and_keeps_the_rest() {
        let enabled = enabled_record();
        let disabled_with_arns = WorkloadIdentityRecord {
            enabled: false,
            ..enabled_record()
        };
        let cases: Vec<UpdateRow<'_>> = vec![
            (
                "enable an association that held nothing, with both ARNs",
                None,
                requested(Some(true), Some(TEMPLATE_ARN), Some(PROVIDER_ARN)),
                None,
                Ok(Some(enabled.clone())),
            ),
            (
                "enable an association that already has the ARNs",
                Some(&disabled_with_arns),
                requested(Some(true), None, None),
                None,
                Ok(Some(enabled.clone())),
            ),
            (
                "disable, keeping the ARNs",
                Some(&enabled),
                requested(Some(false), None, None),
                None,
                Ok(Some(disabled_with_arns.clone())),
            ),
            (
                "change both ARNs without changing enabled",
                Some(&enabled),
                requested(None, Some(OTHER_TEMPLATE_ARN), Some(OTHER_PROVIDER_ARN)),
                None,
                Ok(Some(WorkloadIdentityRecord {
                    enabled: true,
                    template_arn: Some(OTHER_TEMPLATE_ARN.to_string()),
                    provider_arn: Some(OTHER_PROVIDER_ARN.to_string()),
                })),
            ),
            (
                "clear the ARNs in the request that disables",
                Some(&enabled),
                requested(Some(false), Some(""), Some("")),
                None,
                Ok(Some(WorkloadIdentityRecord::default())),
            ),
            (
                "clear the ARNs while already disabled",
                Some(&disabled_with_arns),
                requested(None, Some(""), Some("")),
                None,
                Ok(Some(WorkloadIdentityRecord::default())),
            ),
            (
                "clear the ARNs while workload identity stays enabled",
                Some(&enabled),
                requested(None, Some(""), Some("")),
                None,
                Err(WORKLOAD_IDENTITY_CLEAR_NEEDS_DISABLED),
            ),
            (
                "change one ARN only",
                Some(&enabled),
                requested(None, Some(OTHER_TEMPLATE_ARN), None),
                None,
                Err(WORKLOAD_IDENTITY_ARNS_TOGETHER),
            ),
            (
                "clear one ARN and set the other",
                Some(&enabled),
                requested(Some(false), Some(""), Some(OTHER_PROVIDER_ARN)),
                None,
                Err(WORKLOAD_IDENTITY_ARNS_TOGETHER),
            ),
            (
                "enable an association that has no ARNs",
                None,
                requested(Some(true), None, None),
                None,
                Err(WORKLOAD_IDENTITY_ENABLE_NEEDS_ARNS),
            ),
            (
                "enable while the association keeps a target role",
                Some(&disabled_with_arns),
                requested(Some(true), None, None),
                Some(TARGET_ROLE_ARN),
                Err(WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE),
            ),
            (
                "stay disabled while the association keeps a target role",
                Some(&disabled_with_arns),
                requested(None, Some(OTHER_TEMPLATE_ARN), Some(OTHER_PROVIDER_ARN)),
                Some(TARGET_ROLE_ARN),
                Ok(Some(WorkloadIdentityRecord {
                    enabled: false,
                    template_arn: Some(OTHER_TEMPLATE_ARN.to_string()),
                    provider_arn: Some(OTHER_PROVIDER_ARN.to_string()),
                })),
            ),
        ];

        for (case, current, request, target_role_arn, expected) in cases {
            let actual = updated_workload_identity(current, &request, target_role_arn);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an update that says nothing about workload identity keeps the stored
    /// configuration, and the association it leaves is still held to the rules an enabled
    /// configuration carries — the target role one of them excludes may be set by the very
    /// same request.
    #[test]
    fn an_update_that_says_nothing_keeps_the_configuration_and_its_rules() {
        let enabled = enabled_record();
        let disabled_with_arns = WorkloadIdentityRecord {
            enabled: false,
            ..enabled_record()
        };
        let cases: Vec<RetainRow<'_>> = vec![
            ("an association that holds none", None, None, Ok(None)),
            (
                "an association that holds none, given a target role",
                None,
                Some(TARGET_ROLE_ARN),
                Ok(None),
            ),
            (
                "an enabled configuration, nothing else changed",
                Some(&enabled),
                None,
                Ok(Some(enabled.clone())),
            ),
            (
                "a disabled configuration, given a target role",
                Some(&disabled_with_arns),
                Some(TARGET_ROLE_ARN),
                Ok(Some(disabled_with_arns.clone())),
            ),
            (
                "an enabled configuration, given a target role",
                Some(&enabled),
                Some(TARGET_ROLE_ARN),
                Err(WORKLOAD_IDENTITY_EXCLUDES_TARGET_ROLE),
            ),
        ];

        for (case, current, target_role_arn, expected) in cases {
            let actual = retained_workload_identity(current, target_role_arn);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the provider ARN an exchange is programmed with is the stored one only while
    /// workload identity is enabled.
    #[test]
    fn only_an_enabled_configuration_programs_a_provider_arn() {
        let cases: Vec<(&str, WorkloadIdentityRecord, Option<&str>)> = vec![
            ("enabled with both ARNs", enabled_record(), Some(PROVIDER_ARN)),
            (
                "disabled, keeping its ARNs",
                WorkloadIdentityRecord {
                    enabled: false,
                    ..enabled_record()
                },
                None,
            ),
            (
                "enabled with no provider ARN",
                WorkloadIdentityRecord {
                    enabled: true,
                    template_arn: Some(TEMPLATE_ARN.to_string()),
                    provider_arn: None,
                },
                None,
            ),
            ("nothing configured", WorkloadIdentityRecord::default(), None),
        ];

        for (case, record, expected) in cases {
            let actual = record.programmed_provider_arn();
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the response reports the three members the record holds, so a read of the
    /// association answers what the create or the last update left.
    #[test]
    fn the_response_reports_the_stored_configuration() {
        let cases: Vec<(&str, WorkloadIdentityRecord)> = vec![
            ("enabled with both ARNs", enabled_record()),
            (
                "disabled, keeping its ARNs",
                WorkloadIdentityRecord {
                    enabled: false,
                    ..enabled_record()
                },
            ),
            ("nothing configured", WorkloadIdentityRecord::default()),
        ];

        for (case, record) in cases {
            let reported = record.to_response();
            assert_eq!(
                reported.enabled,
                Some(record.enabled),
                "case {case:?}: expected enabled {:?}, got {:?}",
                Some(record.enabled),
                reported.enabled
            );
            assert_eq!(
                reported.template_arn, record.template_arn,
                "case {case:?}: expected templateArn {:?}, got {:?}",
                record.template_arn, reported.template_arn
            );
            assert_eq!(
                reported.provider_arn, record.provider_arn,
                "case {case:?}: expected providerArn {:?}, got {:?}",
                record.provider_arn, reported.provider_arn
            );
        }
    }
}
