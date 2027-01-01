// SPDX-License-Identifier: CC0-1.0

//! The options the instance-launch namespace defines, from the catalogue that
//! publishes them to the configuration a launched environment reports, driven end
//! to end over this service's awsQuery surface.
//!
//! RULE under test: an option the published reference defines in a namespace the
//! catalogue describes is an option of every platform version, so the catalogue
//! publishes it with its own type and default, a configuration naming it is
//! ACCEPTED rather than reported as naming no configuration setting, the
//! environment that carries it reaches `Ready`, and the resolved configuration set
//! of that environment reports the value the request wrote. A boolean option is
//! published the way the model lets it be — the declared `Scalar` value type whose
//! `ValueOptions` are the two values `false` | `true` — and
//! its two values are both settable. A boolean option the catalogue publishes a
//! default for defaults to `false`; one it publishes no default for stands at no
//! value until a configuration sets it.
//!
//! The rows span what the rule generalises over: WHICH option of the namespace is
//! set (one whose value the launch reads, one it reads no behaviour from), WHICH
//! kind of value it takes (a boolean, a free-form string, a number) and, for the
//! boolean ones, BOTH values they take. The option names and their published
//! shape come from Elastic Beanstalk's "general options for all environments"
//! reference
//! (`https://docs.aws.amazon.com/elasticbeanstalk/latest/dg/command-options-general.html`),
//! named here because the rows are written by hand: the catalogue is what the
//! emulator publishes, so what it is checked against cannot be read out of it.
//! `all/general_option_catalog_coverage.rs` is the suite that walks the whole
//! reference for the refusal; this one takes the namespace whose options a LAUNCH
//! reads and follows each of them through to the environment's own configuration.
//!
//! The second test is the one behaviour the reference states for
//! `DisableDefaultEC2SecurityGroup`: with it on, Elastic Beanstalk keeps its own
//! default security group OFF the environment's instances, so the groups those
//! instances come up in are exactly the ones the configuration names. It is
//! asserted where the launch reads them — in Amazon EC2's own store, through that
//! service's own reading of a launch-template version's groups, which is what
//! every launch made from that version applies to the instance it creates — so an
//! environment this service reports but whose launch Amazon EC2 holds other
//! groups for fails it.
//!
//! The HTTP harness (`Emulator`, `Answer`) is `all/lifecycle.rs`'s, the option
//! encoder and the settings reader are `all/configuration_templates.rs`'s and the
//! option-description reader is `all/configuration_options.rs`'s, so this suite
//! keeps no second copy of any of them.

use service_com_amazonaws_ec2_amazonec2::state as ec2;
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::configuration_options::{reported_options as published_descriptions, ReportedOption};
use crate::configuration_templates::{
    as_params, created, option_params, reported_options as reported_settings,
};
use crate::harness::{wait_for_status, Answer, Emulator, SOLUTION_STACK};

/// The application every environment below is launched under.
const APPLICATION: &str = "instance-launch-options-app";

/// The namespace whose options say how an environment's instances are LAUNCHED,
/// as the published reference names it.
const NAMESPACE: &str = "aws:autoscaling:launchconfiguration";

/// The option of that namespace that keeps Elastic Beanstalk's own default
/// security group off the environment's instances, and the option naming the
/// groups the configuration itself puts them in.
const DISABLE_DEFAULT_SECURITY_GROUP: &str = "DisableDefaultEC2SecurityGroup";
/// See [`DISABLE_DEFAULT_SECURITY_GROUP`].
const SECURITY_GROUPS: &str = "SecurityGroups";

/// The fixed half of the sentence an unresolved option specification is reported
/// with — what a configuration naming a published option must NOT earn.
const UNKNOWN_SETTING: &str = "Unknown configuration setting.";

/// The status a launched environment settles in.
const READY: &str = "Ready";

/// One option of the namespace, with a value it takes: the case it stands for,
/// the option's name, the value the request sets it to, whether the catalogue
/// publishes it as a boolean, and whether the catalogue publishes a DEFAULT for
/// it — the options the platform implements through the launch template itself
/// (whether the environment's tags propagate to what a launch creates) have
/// none, so nothing stands behind them until a configuration states one.
struct Row {
    case: &'static str,
    option: &'static str,
    value: &'static str,
    boolean: bool,
    defaulted: bool,
}

/// The rows the rule is asserted over — one per kind of value an option of this
/// namespace takes, with both values of each boolean one.
const ROWS: &[Row] = &[
    Row {
        case: "the default security group kept off the instances",
        option: DISABLE_DEFAULT_SECURITY_GROUP,
        value: "true",
        boolean: true,
        defaulted: true,
    },
    Row {
        case: "the default security group left as the platform attaches it",
        option: DISABLE_DEFAULT_SECURITY_GROUP,
        value: "false",
        boolean: true,
        defaulted: true,
    },
    Row {
        case: "the instance metadata service's first version disabled",
        option: "DisableIMDSv1",
        value: "true",
        boolean: true,
        defaulted: true,
    },
    Row {
        case: "the environment's tags propagated by its launch template",
        option: "LaunchTemplateTagPropagationEnabled",
        value: "true",
        boolean: true,
        defaulted: false,
    },
    Row {
        case: "the addresses allowed to reach the instances over SSH, a string",
        option: "SSHSourceRestriction",
        value: "tcp,22,22,10.0.0.0/8",
        boolean: false,
        defaulted: false,
    },
    Row {
        case: "the root volume's provisioned throughput, a number",
        option: "RootVolumeThroughput",
        value: "125",
        boolean: false,
        defaulted: false,
    },
];

/// The environment name row `index` is launched under.
fn environment_name(index: usize) -> String {
    format!("launch-option-env-{index}")
}

/// The one description `published` carries for `option` of this namespace.
fn described<'a>(published: &'a [ReportedOption], case: &str, option: &str) -> &'a ReportedOption {
    let found: Vec<&ReportedOption> = published
        .iter()
        .filter(|description| description.namespace == NAMESPACE && description.name == option)
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: {NAMESPACE}/{option} must be described exactly once, got {found:?}"
    );
    found[0]
}

/// The values the resolved configuration set in `answer` reports for `option` of
/// this namespace.
fn echoed(answer: &Answer, case: &str, option: &str) -> Vec<String> {
    let sets = answer.elements_at("ConfigurationSettings/member");
    assert_eq!(
        sets.len(),
        1,
        "case {case:?}: expected exactly one configuration set, got body {}",
        answer.body
    );
    reported_settings(&sets[0])
        .into_iter()
        .filter(|(namespace, option_name, _, _)| namespace == NAMESPACE && option_name == option)
        .map(|(_, _, value, _)| value)
        .collect()
}

#[tokio::test]
async fn every_published_instance_launch_option_is_accepted_and_echoed_by_its_environment() {
    let emulator = Emulator::with_compute_services();
    let stack = SOLUTION_STACK.as_str();

    // What the platform version PUBLISHES for each option: the catalogue is read
    // over the wire from the operation that owns it, so nothing below restates a
    // shape this service does not publish.
    let catalogue = created(
        &emulator,
        "DescribeConfigurationOptions",
        &[("SolutionStackName", stack)],
    )
    .await;
    let published = published_descriptions(&catalogue);
    let boolean_values: Vec<String> = eb::state::BOOLEAN_VALUE_OPTIONS
        .iter()
        .map(|value| (*value).to_string())
        .collect();
    for row in ROWS {
        let description = described(&published, row.case, row.option);
        assert_eq!(
            description.value_type,
            eb::state::OPTION_VALUE_TYPE_SCALAR,
            "case {:?}: expected {}/{} to be published as a scalar, got {description:?}",
            row.case,
            NAMESPACE,
            row.option
        );
        if row.boolean {
            assert_eq!(
                description.value_options, boolean_values,
                "case {:?}: expected the two boolean values, got {description:?}",
                row.case
            );
            assert_eq!(
                description.default_value.as_deref(),
                row.defaulted.then_some(eb::state::BOOLEAN_FALSE),
                "case {:?}: expected the published default, got {description:?}",
                row.case
            );
        }
    }

    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // The launches go out together, so the whole table waits one transition span
    // rather than one per row.
    for (index, row) in ROWS.iter().enumerate() {
        let environment = environment_name(index);
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("EnvironmentName".to_string(), environment.clone()),
            ("SolutionStackName".to_string(), stack.to_string()),
        ];
        params.extend(option_params(&[(NAMESPACE, row.option, row.value, "")]));
        let launched = emulator
            .call("CreateEnvironment", &as_params(&params))
            .await;
        assert_eq!(
            launched.status, 200,
            "case {:?}: expected 200 from CreateEnvironment, got {} and body {}",
            row.case, launched.status, launched.body
        );
        assert!(
            !launched.body.contains(UNKNOWN_SETTING),
            "case {:?}: {}/{} is a published option, so the launch must not report it \
             unresolved, got body {}",
            row.case,
            NAMESPACE,
            row.option,
            launched.body
        );
    }

    for (index, row) in ROWS.iter().enumerate() {
        let environment = environment_name(index);
        wait_for_status(&emulator, row.case, &environment, READY).await;
        let settings = created(
            &emulator,
            "DescribeConfigurationSettings",
            &[
                ("ApplicationName", APPLICATION),
                ("EnvironmentName", environment.as_str()),
            ],
        )
        .await;
        assert_eq!(
            echoed(&settings, row.case, row.option),
            vec![row.value.to_string()],
            "case {:?}: expected the environment to report the value it was launched with, \
             got body {}",
            row.case,
            settings.body
        );
    }
}

#[tokio::test]
async fn the_instances_come_up_in_the_groups_the_configuration_names() {
    let emulator = Emulator::with_compute_services();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Both values of the option, so the assertion is not about one of them: the
    // groups the configuration NAMES reach the instances either way, and with the
    // default group kept off they are the only groups those instances come up in.
    let named = "hardened-instances";
    for (index, disabled) in eb::state::BOOLEAN_VALUE_OPTIONS.iter().enumerate() {
        let case = format!("{DISABLE_DEFAULT_SECURITY_GROUP}={disabled}");
        let environment = format!("named-group-env-{index}");
        let mut params = vec![
            ("ApplicationName".to_string(), APPLICATION.to_string()),
            ("EnvironmentName".to_string(), environment.clone()),
            (
                "SolutionStackName".to_string(),
                SOLUTION_STACK.to_string(),
            ),
        ];
        params.extend(option_params(&[
            (NAMESPACE, SECURITY_GROUPS, named, ""),
            (NAMESPACE, DISABLE_DEFAULT_SECURITY_GROUP, disabled, ""),
        ]));
        created(&emulator, "CreateEnvironment", &as_params(&params)).await;
        wait_for_status(&emulator, &case, &environment, READY).await;

        let resources = created(
            &emulator,
            "DescribeEnvironmentResources",
            &[("EnvironmentName", environment.as_str())],
        )
        .await;
        let template_id = resources
            .values_at("EnvironmentResources/LaunchTemplates/member/Id")
            .first()
            .map(|id| (*id).to_string())
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the environment to name a launch template, got body {}",
                    resources.body
                )
            });

        // THE GROUPS, read out of the store of the service that owns the launch
        // template, through that service's own reading of a version's groups.
        let state = ec2::service_state(emulator.engine().as_ref())
            .expect("the Amazon EC2 store is reachable on this engine");
        let store = state.lock();
        let version = store
            .launch_templates
            .get(&template_id)
            .and_then(|record| record.versions.values().next_back().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected Amazon EC2 to hold the template {template_id:?}")
            });
        let groups: Vec<String> = ec2::launch_template_security_groups(&version.data)
            .into_iter()
            .map(|(id, name)| id.or(name).unwrap_or_default())
            .collect();
        assert!(
            groups.contains(&named.to_string()),
            "case {case:?}: expected the instances to come up in the groups the configuration \
             names, got {groups:?}"
        );
        if *disabled == eb::state::BOOLEAN_TRUE {
            assert_eq!(
                groups,
                vec![named.to_string()],
                "case {case:?}: with the default security group kept off, the configuration's \
                 own groups are the only ones the instances come up in, got {groups:?}"
            );
        }
    }
}
