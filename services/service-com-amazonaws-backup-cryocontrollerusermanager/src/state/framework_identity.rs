// SPDX-License-Identifier: CC0-1.0

//! What makes two audit frameworks the SAME framework to AWS Backup.
//!
//! # The rule this module implements
//!
//! A framework is what it EVALUATES: the controls it holds and the scope each
//! control is evaluated over. Two frameworks carrying the same controls under the
//! same scope would evaluate exactly the same backup practices, so AWS Backup
//! holds at most one of them per account — a create whose controls duplicate
//! those of a framework the account already holds is refused as a framework that
//! already exists, under whatever NAME it asked for, and nothing is stored
//! (`crate::ops::create_framework`, whose refusal is
//! [`super::framework_already_exists`]).
//!
//! The comparison is over what the controls MEAN rather than over the bytes the
//! request stated them in: a control is addressed by its `ControlName`, so the
//! ORDER the list states its controls in does not change which practices the
//! framework evaluates, and neither does the order of one control's input
//! parameters or of the identifiers, resource types and tags its
//! `ControlScope` names (the model types each of those as a list or a map of its
//! own — `smithy_query(query="shape", shape="ControlScope")`). Two control lists
//! that differ in any VALUE — a control the other does not hold, a different
//! parameter, a different scope — are different frameworks, which is what the
//! refusal tells the caller to change.

use super::{ComAmazonawsBackupCryocontrollerusermanagerState, FrameworkControl, FrameworkRecord};

/// One control reduced to what it evaluates: its name, its input parameters, and
/// the identifiers, the resource types and the tags its scope names — each of
/// them ordered, so two statements of one control reduce to one value.
type CanonicalControl = (
    String,
    Vec<(String, String)>,
    Vec<String>,
    Vec<String>,
    Vec<(String, String)>,
);

/// The controls of a framework reduced to what the framework evaluates: one
/// [`CanonicalControl`] per control, in one order.
///
/// Two lists are the same framework's controls exactly when their canonical forms
/// are equal, so the comparison belongs to this one function rather than to each
/// operation that has to make it.
#[must_use]
pub fn canonical_framework_controls(controls: &[FrameworkControl]) -> Vec<CanonicalControl> {
    let mut canonical: Vec<CanonicalControl> = controls.iter().map(canonical_control).collect();
    canonical.sort();
    canonical
}

/// One control reduced to what it evaluates — see [`CanonicalControl`].
///
/// An absent collection and an empty one state the same scope, and a parameter
/// stating only one of its two members states the other as nothing, so each is
/// reduced to the same value.
fn canonical_control(control: &FrameworkControl) -> CanonicalControl {
    let mut parameters: Vec<(String, String)> = control
        .control_input_parameters
        .iter()
        .flatten()
        .map(|parameter| {
            (
                parameter.parameter_name.clone().unwrap_or_default(),
                parameter.parameter_value.clone().unwrap_or_default(),
            )
        })
        .collect();
    parameters.sort();
    let scope = control.control_scope.as_ref();
    let mut resource_ids: Vec<String> = scope
        .and_then(|scope| scope.compliance_resource_ids.clone())
        .unwrap_or_default();
    resource_ids.sort();
    let mut resource_types: Vec<String> = scope
        .and_then(|scope| scope.compliance_resource_types.clone())
        .unwrap_or_default();
    resource_types.sort();
    let mut tags: Vec<(String, String)> = scope
        .and_then(|scope| scope.tags.as_ref())
        .map(|tags| {
            tags.iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default();
    tags.sort();
    (
        control.control_name.clone(),
        parameters,
        resource_ids,
        resource_types,
        tags,
    )
}

impl ComAmazonawsBackupCryocontrollerusermanagerState {
    /// The framework this account already holds that `controls` would duplicate,
    /// or `None` when no stored framework evaluates the same practices.
    ///
    /// The ONE place that question is asked, so the create that refuses a
    /// duplicate and any later reader of this rule agree about which frameworks
    /// are the same.
    #[must_use]
    pub fn framework_with_the_same_controls(
        &self,
        controls: &[FrameworkControl],
    ) -> Option<&FrameworkRecord> {
        let canonical = canonical_framework_controls(controls);
        self.frameworks
            .values()
            .find(|framework| canonical_framework_controls(&framework.controls) == canonical)
    }
}

#[cfg(test)]
mod tests {
    use crate::ops::types::{ControlInputParameter, ControlScope};

    use super::*;

    /// One control of `name` carrying `scope`.
    fn control(name: &str, scope: Option<ControlScope>) -> FrameworkControl {
        FrameworkControl {
            control_name: name.to_string(),
            control_input_parameters: None,
            control_scope: scope,
        }
    }

    /// A scope naming `types` as the resource types it covers.
    fn scope_of_types(types: &[&str]) -> ControlScope {
        ControlScope {
            compliance_resource_ids: None,
            compliance_resource_types: Some(types.iter().map(|value| (*value).to_string()).collect()),
            tags: None,
        }
    }

    /// RULE: two control lists are the same framework's exactly when they
    /// evaluate the same controls under the same scope — the ORDER they are
    /// stated in is not part of that, and any difference in value is.
    #[test]
    fn controls_are_the_same_framework_when_they_evaluate_the_same_practices() {
        let encrypted = control("BACKUP_RECOVERY_POINT_ENCRYPTED", None);
        let retained = control("BACKUP_RECOVERY_POINT_MINIMUM_RETENTION_CHECK", None);
        let scoped = control(
            "BACKUP_RECOVERY_POINT_ENCRYPTED",
            Some(scope_of_types(&["EBS", "RDS"])),
        );
        let scoped_reordered = control(
            "BACKUP_RECOVERY_POINT_ENCRYPTED",
            Some(scope_of_types(&["RDS", "EBS"])),
        );
        let scoped_narrower = control(
            "BACKUP_RECOVERY_POINT_ENCRYPTED",
            Some(scope_of_types(&["EBS"])),
        );
        let parameterized = FrameworkControl {
            control_name: "BACKUP_LAST_RECOVERY_POINT_CREATED".to_string(),
            control_input_parameters: Some(vec![ControlInputParameter {
                parameter_name: Some("recoveryPointAgeValue".to_string()),
                parameter_value: Some("3".to_string()),
            }]),
            control_scope: None,
        };
        let parameterized_differently = FrameworkControl {
            control_input_parameters: Some(vec![ControlInputParameter {
                parameter_name: Some("recoveryPointAgeValue".to_string()),
                parameter_value: Some("4".to_string()),
            }]),
            ..parameterized.clone()
        };

        // (case, one list, the other, do they state the same framework?)
        let cases: Vec<(&str, Vec<FrameworkControl>, Vec<FrameworkControl>, bool)> = vec![
            ("one identical control", vec![encrypted.clone()], vec![encrypted.clone()], true),
            (
                "the same two controls in the other order",
                vec![encrypted.clone(), retained.clone()],
                vec![retained.clone(), encrypted.clone()],
                true,
            ),
            (
                "the same scope stated in the other order",
                vec![scoped.clone()],
                vec![scoped_reordered],
                true,
            ),
            (
                "an absent scope against an empty one",
                vec![encrypted.clone()],
                vec![control(
                    "BACKUP_RECOVERY_POINT_ENCRYPTED",
                    Some(ControlScope::default()),
                )],
                true,
            ),
            (
                "one control against two",
                vec![encrypted.clone()],
                vec![encrypted.clone(), retained.clone()],
                false,
            ),
            (
                "a different control of the same count",
                vec![encrypted.clone()],
                vec![retained.clone()],
                false,
            ),
            (
                "the same control under a narrower scope",
                vec![scoped],
                vec![scoped_narrower],
                false,
            ),
            (
                "the same control with a different parameter",
                vec![parameterized.clone()],
                vec![parameterized_differently],
                false,
            ),
            ("two empty lists", vec![], vec![], true),
        ];

        for (case, one, other, same) in cases {
            let got = canonical_framework_controls(&one) == canonical_framework_controls(&other);
            assert_eq!(
                got, same,
                "case {case:?}: expected the lists to state the same framework={same}, got {got} \
                 for {one:?} and {other:?}"
            );
        }
    }
}
