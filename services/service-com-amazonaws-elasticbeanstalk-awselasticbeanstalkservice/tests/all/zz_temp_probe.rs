// SPDX-License-Identifier: CC0-1.0

//! The ORDER invariant of the resolved configuration set, swept over EVERY
//! platform version this service publishes, checked against the catalogue
//! derivations directly rather than over the wire.
//!
//! `all/reported_option_set_order.rs` drives the rule end to end over the
//! awsQuery surface for a handful of configuration sets; this suite sweeps the
//! whole published platform catalogue, so a version whose runtime table the HTTP
//! rows do not name cannot resolve a set that breaks it:
//!
//! * the settings list a read reports is ordered by the option each entry names —
//!   `Namespace` first, then `OptionName` — whatever layer put the entry there,
//!   so the parameters the platform version supplies stand where they sort rather
//!   than ahead of the catalogue's own options;
//! * the detail list beside it is about the same options, one entry each, in the
//!   order the service resolved the set in: the parameters first, since that list
//!   reports the layers rather than the options.
//!
//! Both hold for a set of EITHER kind — a saved configuration and the
//! configuration of a provisioned environment — since which kind a set is decides
//! only which stack resource an option is reported ON.

use std::collections::BTreeSet;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// A setting written on the configuration: one option the catalogue of every
/// version defines, and one property no catalogue defines, so the sweep covers a
/// set whose own settings displace a default and one that adds an option
/// outright.
fn written() -> Vec<eb::ops::types::ConfigurationOptionSetting> {
    vec![
        eb::ops::types::ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some("aws:autoscaling:asg".to_string()),
            option_name: Some("MaxSize".to_string()),
            value: Some("7".to_string()),
        },
        eb::ops::types::ConfigurationOptionSetting {
            resource_name: None,
            namespace: Some(eb::state::NAMESPACE_APPLICATION_ENVIRONMENT.to_string()),
            option_name: Some("STAGE".to_string()),
            value: Some("qa".to_string()),
        },
    ]
}

#[test]
fn every_published_platform_version_resolves_a_set_ordered_by_its_options() {
    for stack in eb::state::SOLUTION_STACKS {
        let case = stack.name();
        for worker_capable in [false, true] {
            let catalogue = eb::state::published_configuration_options(Some(stack), worker_capable);
            let supplied = eb::state::platform_supplied_options(Some(stack));
            for settings in [Vec::new(), written()] {
                for set in eb::state::ConfigurationSetStack::EVERY_KIND.iter().copied() {
                    the_order_holds(&case, &catalogue, &supplied, &settings, set);
                }
            }
        }
    }
}

/// The two invariants above, for the set the platform version whose catalogue is
/// `catalogue` and whose supplied options are `supplied` resolves from `settings`
/// as a set of kind `set`.
fn the_order_holds(
    case: &str,
    catalogue: &[&'static eb::state::ConfigurationOption],
    supplied: &[(&'static str, &'static str)],
    settings: &[eb::ops::types::ConfigurationOptionSetting],
    set: eb::state::ConfigurationSetStack,
) {
    let resolved = eb::state::resolved_option_settings(catalogue, supplied, settings, set);
    let details = eb::state::resolved_option_setting_details(
        catalogue,
        supplied,
        settings,
        &eb::state::ConfigurationSettingSource::api(),
        set,
    );
    let named = |namespace: &Option<String>, option_name: &Option<String>| {
        (
            namespace.clone().unwrap_or_default(),
            option_name.clone().unwrap_or_default(),
        )
    };
    let reported: Vec<(String, String)> = resolved
        .iter()
        .map(|setting| named(&setting.namespace, &setting.option_name))
        .collect();
    assert!(
        reported.len() > 1,
        "case {case:?}: expected the effective option set, got {reported:?}"
    );

    let mut in_order = reported.clone();
    in_order.sort();
    assert_eq!(
        reported, in_order,
        "case {case:?}: expected the set ordered by namespace then option name"
    );

    // Which is why a parameter of the stack stands where it sorts: the options of
    // the namespace that sorts first come before it.
    for (namespace, option_name) in supplied {
        let at = reported
            .iter()
            .position(|reported_option| {
                (reported_option.0.as_str(), reported_option.1.as_str())
                    == (*namespace, *option_name)
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the supplied {namespace}/{option_name} in the set")
            });
        let expected_at = reported
            .iter()
            .filter(|reported_option| {
                (reported_option.0.as_str(), reported_option.1.as_str()) < (*namespace, *option_name)
            })
            .count();
        assert_eq!(
            at, expected_at,
            "case {case:?}: expected the supplied {namespace}/{option_name} at the place its \
             option sorts to, got {at}"
        );
    }

    // The detail list is about the same options, one entry each, and reports the
    // layers in the order the set was resolved in: the parameters the platform
    // supplies come first there.
    let detailed: Vec<(String, String)> = details
        .iter()
        .map(|detail| named(&detail.namespace, &detail.option_name))
        .collect();
    assert_eq!(
        detailed.iter().cloned().collect::<BTreeSet<(String, String)>>(),
        reported.iter().cloned().collect::<BTreeSet<(String, String)>>(),
        "case {case:?}: the detail list must be about the same options as the settings list"
    );
    assert_eq!(
        detailed.len(),
        reported.len(),
        "case {case:?}: expected one detail per reported setting, got {detailed:?}"
    );
    let first_supplied = supplied
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: the platform version must supply a parameter"));
    assert_eq!(
        detailed.first().map(|(namespace, option_name)| (
            namespace.as_str(),
            option_name.as_str()
        )),
        Some(*first_supplied),
        "case {case:?}: expected the detail list to open on the parameters the platform supplies"
    );
}
