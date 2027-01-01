// SPDX-License-Identifier: CC0-1.0

//! The ORDER a read of a configuration set reports its option settings in, and
//! which of the two lists it reports them in, driven end to end over this
//! service's awsQuery surface.
//!
//! RULE under test: `DescribeConfigurationSettings` reports the effective option
//! set of a configuration as ONE list ordered by the option each entry names —
//! `Namespace` first, then `OptionName` — whatever layer put that entry in the
//! set: the parameters of the stack the platform version supplies, the options
//! its catalogue defines and the settings the configuration itself holds are all
//! placed by the option they name rather than by the layer they come from, so a
//! client that diffs two configurations of one platform version, or one
//! configuration against that version's defaults, finds the same option at the
//! same place in both. Beside that list the answer carries one detail entry per
//! reported setting, about the same options.
//!
//! So an option a request supplied is read back at its OWN (`Namespace`,
//! `OptionName`) rather than displaced by a parameter of the stack, which is what
//! a deploy-then-verify pipeline reads the set to confirm.
//!
//! RECORDED BEHAVIOUR, not modelled: `ConfigurationSettingsDescription` models
//! `OptionSettings` as a `ConfigurationOptionSettingsList` and says nothing about
//! its order, and `OptionSettingDetails` is not in the model at all — both come
//! from the `DescribeConfigurationSettings` answers in this project's recorded
//! corpus, which report the modelled list in the order above and carry the
//! unmodelled detail list in the order the service resolved the set in (the
//! parameters the platform supplies, then its catalogue, then what the
//! configuration added). The two lists are therefore compared here as the same
//! SET of options rather than position for position.
//!
//! The rows span what the rule generalises over: which KIND of configuration set
//! is read (a saved template and a provisioned environment's configuration), what
//! the configuration writes (nothing, an option the catalogue defines a default
//! for, an option it defines no default for, and a property it does not define at
//! all) and how many settings it writes. Which options a platform version's
//! catalogue holds varies by runtime, which
//! `all/effective_configuration_option_set.rs` sweeps; the order below has to
//! hold whatever the set contains.
//!
//! The HTTP harness (`Emulator`) is `all/lifecycle.rs`'s, the option encoders are
//! `all/configuration_templates.rs`'s, the create-then-read is
//! `all/option_setting_resource_binding.rs`'s and the detail reader is
//! `all/effective_configuration_option_set.rs`'s, so nothing here reaches into
//! the store and no second copy of any of them can drift.

use std::collections::BTreeSet;

use crate::configuration_templates::created;
use crate::effective_configuration_option_set::{option_key, reported_details, OptionKey};
use crate::lifecycle::Emulator;
use crate::option_setting_resource_binding::{configuration_set, SetKind};

/// The application every configuration set below belongs to.
const APPLICATION: &str = "option-set-order-app";

/// The namespace of the parameters the platform version supplies to the stack it
/// builds — the layer whose entries the projection used to report ahead of the
/// rest of the set.
const PARAMETER: &str = "aws:cloudformation:template:parameter";
/// The namespace that sorts FIRST in every platform version's set, so an entry of
/// it has to precede the parameters above.
const FIRST_NAMESPACE: &str = "aws:autoscaling:asg";
/// The namespace of the environment properties an application reads: options the
/// CALLER names, which no catalogue defines.
const APP_ENV: &str = "aws:elasticbeanstalk:application:environment";

/// One row: which kind of set is read, the name it is created under, and the
/// settings the request writes on it as `(Namespace, OptionName, Value,
/// ResourceName)`.
struct OrderCase {
    case: &'static str,
    kind: SetKind,
    name: &'static str,
    written: &'static [(&'static str, &'static str, &'static str, &'static str)],
}

/// The rows the rule is asserted over.
const ROWS: &[OrderCase] = &[
    OrderCase {
        case: "a saved configuration that writes nothing",
        kind: SetKind::Template,
        name: "order-bare-template",
        written: &[],
    },
    OrderCase {
        case: "a saved configuration that writes one option the catalogue defaults",
        kind: SetKind::Template,
        name: "order-written-template",
        written: &[("aws:autoscaling:asg", "MaxSize", "6", "")],
    },
    OrderCase {
        case: "a provisioned environment whose request wrote three settings, one of \
               them a property no catalogue defines",
        kind: SetKind::Environment,
        name: "order-written-env",
        written: &[
            (APP_ENV, "SPRING_PROFILES_ACTIVE", "prod", ""),
            ("aws:elasticbeanstalk:container:python", "NumThreads", "40", ""),
            // An option the catalogue defines no default for, so the write is
            // what puts a value behind it.
            ("aws:autoscaling:launchconfiguration", "RootVolumeSize", "20", ""),
        ],
    },
    OrderCase {
        case: "a provisioned environment whose request wrote nothing",
        kind: SetKind::Environment,
        name: "order-bare-env",
        written: &[],
    },
];

#[tokio::test]
async fn a_read_reports_one_option_set_ordered_by_the_option_each_entry_names() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    for OrderCase {
        case,
        kind,
        name,
        written,
    } in ROWS
    {
        let set = configuration_set(&emulator, APPLICATION, *kind, name, written, case).await;
        let reported: Vec<OptionKey> = set
            .elements_at("OptionSettings/member")
            .iter()
            .map(option_key)
            .collect();
        assert!(
            reported.len() > 1,
            "case {case:?}: expected the effective option set, got {}",
            set.body
        );

        // The whole list is in ascending order by the option each entry names,
        // and no option is reported twice.
        let by_the_option: Vec<(String, String)> = reported
            .iter()
            .map(|(namespace, option_name, _)| (namespace.clone(), option_name.clone()))
            .collect();
        let mut in_order = by_the_option.clone();
        in_order.sort();
        assert_eq!(
            by_the_option, in_order,
            "case {case:?}: expected the set ordered by namespace then option name, got {:?}",
            by_the_option
        );
        let once: BTreeSet<(String, String)> = by_the_option.iter().cloned().collect();
        assert_eq!(
            once.len(),
            by_the_option.len(),
            "case {case:?}: expected every option once, got {by_the_option:?}"
        );

        // So the parameters the platform SUPPLIES stand where they sort rather
        // than ahead of the set: an option of the namespace that sorts first
        // comes before the first parameter of the stack.
        let first_parameter = by_the_option
            .iter()
            .position(|(namespace, _)| namespace == PARAMETER)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the supplied stack parameters in the set")
            });
        let first_of_the_first_namespace = by_the_option
            .iter()
            .position(|(namespace, _)| namespace == FIRST_NAMESPACE)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the Auto Scaling group's options in the set")
            });
        assert!(
            first_of_the_first_namespace < first_parameter,
            "case {case:?}: expected {FIRST_NAMESPACE} before {PARAMETER}, got \
             {first_of_the_first_namespace} and {first_parameter}"
        );

        // A setting the request wrote is reported at the place its OWN option
        // sorts to, whether or not the catalogue defines that option.
        for (namespace, option_name, value, _) in *written {
            let at = by_the_option
                .iter()
                .position(|reported_option| {
                    (reported_option.0.as_str(), reported_option.1.as_str())
                        == (*namespace, *option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the written {namespace}/{option_name} in the \
                         set, got {by_the_option:?}"
                    )
                });
            let expected_at = by_the_option
                .iter()
                .filter(|reported_option| {
                    (reported_option.0.as_str(), reported_option.1.as_str())
                        < (*namespace, *option_name)
                })
                .count();
            assert_eq!(
                at, expected_at,
                "case {case:?}: expected the written {namespace}/{option_name} at the place its \
                 option sorts to, got {at}"
            );
            let in_force = set
                .elements_at("OptionSettings/member")
                .get(at)
                .and_then(|member| member.value("Value").map(str::to_string));
            assert_eq!(
                in_force.as_deref(),
                Some(*value),
                "case {case:?}: expected the written {namespace}/{option_name} in force at \
                 {value:?}, got {in_force:?}"
            );
        }

        // And the detail list is about the same options, one entry each.
        let detailed: Vec<OptionKey> = reported_details(&set)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(
            detailed.iter().cloned().collect::<BTreeSet<OptionKey>>(),
            reported.iter().cloned().collect::<BTreeSet<OptionKey>>(),
            "case {case:?}: expected a detail about every reported setting, got {}",
            set.body
        );
        assert_eq!(
            detailed.len(),
            reported.len(),
            "case {case:?}: expected one detail per reported setting, got {}",
            set.body
        );
    }
}
