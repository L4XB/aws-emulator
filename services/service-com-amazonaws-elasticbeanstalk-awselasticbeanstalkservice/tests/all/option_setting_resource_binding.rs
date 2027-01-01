// SPDX-License-Identifier: CC0-1.0

//! Which RESOURCE each option of a configuration set is set on, and which LAYER
//! its value came from, driven end to end over this service's awsQuery surface.
//!
//! RULE under test, two halves of the same projection:
//!
//! * an option that configures ONE named resource of the Amazon CloudFormation
//!   stack Elastic Beanstalk builds for an environment is reported bound to that
//!   resource — `ResourceName` carries the resource's logical id, in the settings
//!   list and in the per-option detail alike — and an option that configures no
//!   single one of them carries none; a setting a client writes back with the
//!   resource a read reported is the SAME setting, not a second one;
//! * `OptionSource` names the layer of the configuration chain the value came
//!   from, identified by that layer's own name: the saved configuration where the
//!   set being read is a template that holds the setting (`SavedConfig` with the
//!   template's name), the API where a request wrote it onto a running
//!   environment, and the service for a value the platform version put there —
//!   including the options the service RESOLVES for the environment it
//!   provisions, which the catalogue publishes no fixed default for.
//!
//! So a client can address a resource-scoped option (it has the resource to send
//! back) and can tell the settings a saved configuration PINS from the platform
//! defaults around them.
//!
//! RECORDED BEHAVIOUR, not modelled: `ConfigurationOptionSetting$ResourceName`
//! is modelled ("a unique resource name for the configuration option setting")
//! but WHICH resource each option binds to is not, and neither
//! `OptionSettingDetails` nor `OptionSource` is in the model at all — both come
//! from the `DescribeConfigurationSettings` answers in this project's recorded
//! corpus. The table below therefore states the bindings here rather than reading
//! them from the service, so a service that binds an option to another resource
//! fails these tests.
//!
//! Each row of that table is a different point in the class: a namespace whose
//! whole option set configures one resource, a namespace whose options are spread
//! across five resources of the stack (the two scaling policies and the two
//! alarms the Auto Scaling trigger drives, with its alarm-level options on the
//! alarm it scales in at), one option of a namespace bound where its siblings are
//! not, and options bound to no resource at all.
//!
//! The HTTP harness (`Emulator`) is `all/lifecycle.rs`'s, the option encoders and
//! the settings reader are `all/configuration_templates.rs`'s and the detail
//! reader is `all/effective_configuration_option_set.rs`'s, so nothing here
//! reaches into the store and no second copy of any of them can drift.

use crate::configuration_templates::{
    as_params, created, option_params, published_stack_of_category,
    reported_options as reported_settings,
};
use crate::effective_configuration_option_set::{only_set, reported_details, ReportedSource};
use crate::lifecycle::{Answer, Emulator};
use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The application every configuration set below belongs to.
const APPLICATION: &str = "resource-binding-app";

/// The Auto Scaling group namespace, whose every option configures the group.
const ASG: &str = "aws:autoscaling:asg";
/// The trigger namespace, whose options are spread across the two scaling
/// policies and the two alarms that drive the group.
const TRIGGER: &str = "aws:autoscaling:trigger";
/// The instance-launch namespace, whose options that set a PROPERTY of the
/// resource the environment's instances are launched from configure that
/// resource — which is not the same resource in the two kinds of configuration
/// set — while the ones the platform implements beside it configure no single
/// resource of the stack.
const LAUNCH: &str = "aws:autoscaling:launchconfiguration";
/// The namespace of the network an environment runs in.
const VPC: &str = "aws:ec2:vpc";

/// One row: the option, and the logical id of the stack resource it is set on —
/// in a SAVED configuration and in the configuration of a PROVISIONED
/// environment, which differ only for the instance-launch namespace — the empty
/// string where it is set on no single resource of that stack.
///
/// The logical ids are the ones Elastic Beanstalk's environment stack gives those
/// resources; the recorded answers bind the group's options, the scale-in policy,
/// the security group, the subnets the group launches into and the
/// instance-launch options (on the launch configuration for a saved
/// configuration and on the launch template for a provisioned environment, the
/// resource `DescribeEnvironmentResources` reports every environment here in use
/// of), and the rest of the table follows the same rule for the resources that
/// stack holds.
const BINDINGS: &[(&str, &str, &str, &str)] = &[
    (ASG, "MinSize", GROUP, GROUP),
    (ASG, "MaxSize", GROUP, GROUP),
    (ASG, "Cooldown", GROUP, GROUP),
    (ASG, "Availability Zones", GROUP, GROUP),
    (
        TRIGGER,
        "UpperBreachScaleIncrement",
        "AWSEBAutoScalingScaleUpPolicy",
        "AWSEBAutoScalingScaleUpPolicy",
    ),
    (
        TRIGGER,
        "LowerBreachScaleIncrement",
        "AWSEBAutoScalingScaleDownPolicy",
        "AWSEBAutoScalingScaleDownPolicy",
    ),
    (
        TRIGGER,
        "UpperThreshold",
        "AWSEBCloudwatchAlarmHigh",
        "AWSEBCloudwatchAlarmHigh",
    ),
    (TRIGGER, "LowerThreshold", ALARM_LOW, ALARM_LOW),
    // The options of that namespace which configure the ALARMS the trigger
    // drives rather than one alarm's own threshold: the metric watched, the
    // statistic and unit it is read in, the period it is sampled over, how many
    // periods are evaluated and how long it may stay beyond its limit are
    // properties of a CloudWatch alarm, and the recorded answers report them on
    // the alarm the trigger scales in at.
    (TRIGGER, "MeasureName", ALARM_LOW, ALARM_LOW),
    (TRIGGER, "Statistic", ALARM_LOW, ALARM_LOW),
    (TRIGGER, "Unit", ALARM_LOW, ALARM_LOW),
    (TRIGGER, "Period", ALARM_LOW, ALARM_LOW),
    (TRIGGER, "EvaluationPeriods", ALARM_LOW, ALARM_LOW),
    (TRIGGER, "BreachDuration", ALARM_LOW, ALARM_LOW),
    ("aws:elb:healthcheck", "Interval", BALANCER, BALANCER),
    ("aws:elb:healthcheck", "Target", BALANCER, BALANCER),
    ("aws:elb:loadbalancer", "CrossZone", BALANCER, BALANCER),
    (
        "aws:elb:loadbalancer",
        "LoadBalancerHTTPPort",
        BALANCER,
        BALANCER,
    ),
    // An option that sets a PROPERTY of the resource the environment's instances
    // are launched from is set on that resource — whichever of the two it is.
    (LAUNCH, "InstanceType", LAUNCH_CONFIGURATION, LAUNCH_TEMPLATE),
    (LAUNCH, "EC2KeyName", LAUNCH_CONFIGURATION, LAUNCH_TEMPLATE),
    (
        LAUNCH,
        "MonitoringInterval",
        LAUNCH_CONFIGURATION,
        LAUNCH_TEMPLATE,
    ),
    (
        LAUNCH,
        "BlockDeviceMappings",
        LAUNCH_CONFIGURATION,
        LAUNCH_TEMPLATE,
    ),
    // And the options of that same namespace the platform implements BESIDE that
    // resource configure no single resource of the stack: the metadata service
    // the instances answer on, the SSH ingress the environment's security group
    // allows, whether Elastic Beanstalk's own security group is created at all,
    // and whether the environment's tags propagate to what a launch creates.
    (LAUNCH, "DisableIMDSv1", "", ""),
    (LAUNCH, "SSHSourceRestriction", "", ""),
    (LAUNCH, "DisableDefaultEC2SecurityGroup", "", ""),
    (LAUNCH, "LaunchTemplateTagPropagationEnabled", "", ""),
    (LAUNCH, "ImageId", LAUNCH_CONFIGURATION, LAUNCH_TEMPLATE),
    (
        LAUNCH,
        "SecurityGroups",
        LAUNCH_CONFIGURATION,
        LAUNCH_TEMPLATE,
    ),
    (
        LAUNCH,
        "IamInstanceProfile",
        LAUNCH_CONFIGURATION,
        LAUNCH_TEMPLATE,
    ),
    // The VPC the environment runs in is named on the security group the service
    // creates inside it, and the subnets it launches instances into are the ones
    // the Auto Scaling group spans; the rest of that namespace configures other
    // resources of the stack or the environment as a whole.
    (VPC, "VPCId", "AWSEBSecurityGroup", "AWSEBSecurityGroup"),
    (VPC, "Subnets", GROUP, GROUP),
    (VPC, "ELBScheme", "", ""),
    // The environment as a whole, the deployment and the stack's own parameters
    // are bound to no single resource of it.
    ("aws:elasticbeanstalk:command", "BatchSize", "", ""),
    ("aws:elasticbeanstalk:environment", "EnvironmentType", "", ""),
    (
        "aws:cloudformation:template:parameter",
        "InstanceTypeFamily",
        "",
        "",
    ),
];

/// The logical ids the rows above name, spelled once each: the Auto Scaling
/// group, the load balancer, and the two resources an environment's instances are
/// launched from.
const GROUP: &str = "AWSEBAutoScalingGroup";
/// See [`GROUP`].
const BALANCER: &str = "AWSEBLoadBalancer";
/// See [`GROUP`].
const LAUNCH_CONFIGURATION: &str = "AWSEBAutoScalingLaunchConfiguration";
/// See [`GROUP`].
const LAUNCH_TEMPLATE: &str = "AWSEBEC2LaunchTemplate";
/// See [`GROUP`]: the CloudWatch alarm the Auto Scaling trigger scales the group
/// in at, which the alarm-level options of that trigger are set on.
const ALARM_LOW: &str = "AWSEBCloudwatchAlarmLow";

/// Which kind of configuration set a case reads, with the action that creates one
/// and the member that names it on the create and on the read.
///
/// `pub(crate)` along with [`configuration_set`]: every suite that reads a
/// configuration set of BOTH kinds drives the two the same way, so the choice and
/// the create-then-read it implies live here once rather than in each of them.
#[derive(Clone, Copy)]
pub(crate) enum SetKind {
    /// A saved configuration: `CreateConfigurationTemplate`.
    Template,
    /// The configuration of a running environment: `CreateEnvironment`.
    Environment,
}

impl SetKind {
    pub(crate) fn request(self) -> (&'static str, &'static str) {
        match self {
            Self::Template => ("CreateConfigurationTemplate", "TemplateName"),
            Self::Environment => ("CreateEnvironment", "EnvironmentName"),
        }
    }

    /// The column of [`BINDINGS`] this kind of set is read against.
    fn expected_resource(self, row: &(&str, &str, &'static str, &'static str)) -> &'static str {
        match self {
            Self::Template => row.2,
            Self::Environment => row.3,
        }
    }

    /// Which stack this kind of set's options are set on the resources OF, as the
    /// service names it — `pub(crate)` for the same reason the rest of this enum
    /// is, so a suite that asks what a reported setting is bound to reads the
    /// answer from the service rather than restating it.
    pub(crate) fn stack(self) -> eb::state::ConfigurationSetStack {
        match self {
            Self::Template => eb::state::ConfigurationSetStack::SavedConfiguration,
            Self::Environment => eb::state::ConfigurationSetStack::Environment,
        }
    }
}

/// Create the configuration set `name` of kind `kind` with the settings
/// `written`, then read it back, and answer the one configuration-settings
/// description the read carries.
///
/// The set is created on a Python platform version and belongs to the
/// application `application`, which the caller has created.
pub(crate) async fn configuration_set(
    emulator: &Emulator,
    application: &str,
    kind: SetKind,
    name: &str,
    written: &[(&str, &str, &str, &str)],
    case: &str,
) -> Answer {
    let stack = published_stack_of_category("Python").name();
    let (action, identifier) = kind.request();
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), application.to_string()),
        (identifier.to_string(), name.to_string()),
        ("SolutionStackName".to_string(), stack),
    ];
    params.extend(option_params(written));
    created(emulator, action, &as_params(&params)).await;
    let read = created(
        emulator,
        "DescribeConfigurationSettings",
        &[("ApplicationName", application), (identifier, name)],
    )
    .await;
    only_set(&read, case)
}

#[tokio::test]
async fn every_option_is_reported_on_the_stack_resource_it_is_set_on() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Both kinds of configuration set are read, and the written settings name no
    // resource of their own: the binding is the OPTION's, not something a caller
    // has to send.
    for (kind, name, case) in [
        (
            SetKind::Template,
            "bound-template",
            "a saved configuration template",
        ),
        (
            SetKind::Environment,
            "bound-env",
            "a running environment's configuration",
        ),
    ] {
        let written = [
            (ASG, "MinSize", "2", ""),
            (TRIGGER, "LowerThreshold", "1500000", ""),
        ];
        let set = configuration_set(&emulator, APPLICATION, kind, name, &written, case).await;
        let settings = reported_settings(&set);
        let details = reported_details(&set);

        for row in BINDINGS {
            let (namespace, option_name) = (row.0, row.1);
            let resource = kind.expected_resource(row);
            let reported = settings
                .iter()
                .find(|(reported_namespace, reported_name, _, _)| {
                    (reported_namespace.as_str(), reported_name.as_str())
                        == (namespace, option_name)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected {namespace}/{option_name} in the resolved set, \
                         got {}",
                        set.body
                    )
                });
            assert_eq!(
                reported.3, resource,
                "case {case:?}: expected {namespace}/{option_name} set on {resource:?}, got \
                 {:?}",
                reported.3
            );
            let detailed = details
                .iter()
                .find(|((detail_namespace, detail_name, _), _)| {
                    (detail_namespace.as_str(), detail_name.as_str()) == (namespace, option_name)
                })
                .map(|((_, _, detail_resource), _)| detail_resource.clone());
            assert_eq!(
                detailed.as_deref(),
                Some(resource),
                "case {case:?}: expected the detail of {namespace}/{option_name} on \
                 {resource:?}, got {detailed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_setting_written_back_on_the_resource_a_read_reported_is_the_same_setting() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    let case = "a template whose setting is written back on its reported resource";
    let template = "round-trip-template";
    let set = configuration_set(
        &emulator,
        APPLICATION,
        SetKind::Template,
        template,
        &[(ASG, "MinSize", "2", "")],
        case,
    )
    .await;
    let reported = reported_settings(&set)
        .into_iter()
        .find(|(namespace, option_name, _, _)| {
            (namespace.as_str(), option_name.as_str()) == (ASG, "MinSize")
        })
        .unwrap_or_else(|| panic!("case {case:?}: expected the written option in the set"));
    assert!(
        !reported.3.is_empty(),
        "case {case:?}: this option is set on a resource, so the read names it, got {reported:?}"
    );

    // The settings a read reported, sent back verbatim at a new value.
    let written_back = [(ASG, "MinSize", "5", reported.3.as_str())];
    let mut params: Vec<(String, String)> = vec![
        ("ApplicationName".to_string(), APPLICATION.to_string()),
        ("TemplateName".to_string(), template.to_string()),
    ];
    params.extend(option_params(&written_back));
    created(
        &emulator,
        "UpdateConfigurationTemplate",
        &as_params(&params),
    )
    .await;

    let read = created(
        &emulator,
        "DescribeConfigurationSettings",
        &[
            ("ApplicationName", APPLICATION),
            ("TemplateName", template),
        ],
    )
    .await;
    let set = only_set(&read, case);
    let minimums: Vec<(String, String, String, String)> = reported_settings(&set)
        .into_iter()
        .filter(|(namespace, option_name, _, _)| {
            (namespace.as_str(), option_name.as_str()) == (ASG, "MinSize")
        })
        .collect();
    assert_eq!(
        minimums.len(),
        1,
        "case {case:?}: writing a setting back on the resource the read named must not double \
         it, got {minimums:?}"
    );
    assert_eq!(
        (minimums[0].2.as_str(), minimums[0].3.as_str()),
        ("5", reported.3.as_str()),
        "case {case:?}: expected the option in force at the value written back, on the same \
         resource, got {minimums:?}"
    );
}

#[tokio::test]
async fn an_option_the_service_resolves_is_attributed_to_it_without_a_value_in_force() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // Rows differ along the one thing the rule turns on: whether the SERVICE is
    // what resolves the option's value for the environment it provisions. All
    // five are options the published catalogue states no default for, so none of
    // them has a value in force in a set that writes nothing — the attribution is
    // therefore not a function of the value.
    //
    // Source: the recorded `DescribeConfigurationSettings` answers named in this
    // suite's module docs attribute the machine image and the custom Availability
    // Zones to the service, and the instances' security groups and the subnets
    // they are launched into to no layer.
    let resolved_by_the_service = ReportedSource::Named(
        eb::state::OPTION_SOURCE_SERVICE.to_string(),
        eb::state::OPTION_SOURCE_SERVICE.to_string(),
    );
    let rows = [
        (ASG, "Custom Availability Zones", &resolved_by_the_service),
        (LAUNCH, "ImageId", &resolved_by_the_service),
        (LAUNCH, "SecurityGroups", &ReportedSource::NamesNothing),
        (LAUNCH, "EC2KeyName", &ReportedSource::NamesNothing),
        (VPC, "Subnets", &ReportedSource::NamesNothing),
    ];

    for (kind, name, case) in [
        (
            SetKind::Template,
            "resolved-template",
            "a saved configuration that writes none of them",
        ),
        (
            SetKind::Environment,
            "resolved-env",
            "an environment launched writing none of them",
        ),
    ] {
        let set = configuration_set(&emulator, APPLICATION, kind, name, &[], case).await;
        let settings = reported_settings(&set);
        let details = reported_details(&set);

        for (namespace, option_name, expected) in &rows {
            let in_force = settings
                .iter()
                .find(|(reported_namespace, reported_name, _, _)| {
                    (reported_namespace.as_str(), reported_name.as_str())
                        == (*namespace, *option_name)
                })
                .map(|(_, _, value, _)| value.clone());
            assert_eq!(
                in_force.as_deref(),
                Some(""),
                "case {case:?}: {namespace}/{option_name} is published with no default, so a set \
                 that writes nothing has no value in force for it, got {in_force:?}"
            );
            let source = details
                .iter()
                .find(|((detail_namespace, detail_name, _), _)| {
                    (detail_namespace.as_str(), detail_name.as_str()) == (*namespace, *option_name)
                })
                .map(|(_, source)| source.clone());
            assert_eq!(
                source.as_ref(),
                Some(*expected),
                "case {case:?}: expected {namespace}/{option_name} attributed to {expected:?}, \
                 got {source:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_setting_is_attributed_to_the_layer_of_the_set_that_holds_it() {
    let emulator = Emulator::new();
    created(
        &emulator,
        "CreateApplication",
        &[("ApplicationName", APPLICATION)],
    )
    .await;

    // The same two settings on each kind of set, so only the LAYER differs: a
    // saved configuration holds its own, an environment holds what a request
    // deployed onto it.
    let written = [
        (ASG, "MinSize", "3", ""),
        (
            "aws:elasticbeanstalk:application:environment",
            "STAGE",
            "qa",
            "",
        ),
    ];
    for (kind, name, case, expected) in [
        (
            SetKind::Template,
            "attributed-template",
            "a saved configuration template holds the setting",
            ReportedSource::Named(
                "attributed-template".to_string(),
                eb::state::OPTION_SOURCE_SAVED_CONFIG.to_string(),
            ),
        ),
        (
            SetKind::Template,
            "second-attributed-template",
            "a second template, identified by ITS own name",
            ReportedSource::Named(
                "second-attributed-template".to_string(),
                eb::state::OPTION_SOURCE_SAVED_CONFIG.to_string(),
            ),
        ),
        (
            SetKind::Environment,
            "attributed-env",
            "a request deployed the setting onto a running environment",
            ReportedSource::Named(
                eb::state::OPTION_SOURCE_API.to_string(),
                eb::state::OPTION_SOURCE_API.to_string(),
            ),
        ),
    ] {
        let set = configuration_set(&emulator, APPLICATION, kind, name, &written, case).await;
        let details = reported_details(&set);
        for (namespace, option_name, _, _) in &written {
            let source = details
                .iter()
                .find(|((detail_namespace, detail_name, _), _)| {
                    (detail_namespace.as_str(), detail_name.as_str()) == (*namespace, *option_name)
                })
                .map(|(_, source)| source.clone());
            assert_eq!(
                source.as_ref(),
                Some(&expected),
                "case {case:?}: expected {namespace}/{option_name} attributed to {expected:?}, \
                 got {source:?}"
            );
        }

        // An option the set does NOT hold is the platform version's own,
        // whichever kind of set is read: the layer is about who holds the
        // setting, not about the operation that answered.
        let untouched = details
            .iter()
            .find(|((namespace, option_name, _), _)| {
                (namespace.as_str(), option_name.as_str()) == (ASG, "Cooldown")
            })
            .map(|(_, source)| source.clone());
        assert_eq!(
            untouched,
            Some(ReportedSource::Named(
                eb::state::OPTION_SOURCE_SERVICE.to_string(),
                eb::state::OPTION_SOURCE_SERVICE.to_string(),
            )),
            "case {case:?}: an option nobody set is the platform version's own, got {untouched:?}"
        );
    }
}
