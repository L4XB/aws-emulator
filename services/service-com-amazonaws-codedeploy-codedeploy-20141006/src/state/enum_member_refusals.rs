// SPDX-License-Identifier: CC0-1.0

//! What CodeDeploy answers for an input member whose value is outside the value set
//! its ENUMERATED type declares: the modelled error of that member's domain, and the
//! sentence that error words it with.
//!
//! Every operation of this service declares, beside its name and id refusals, an
//! error for each member group it takes — the automatic rollback configuration, the
//! wait a deployment is continued from, the compute platform, the revision, the
//! minimum healthy hosts, the traffic routing configuration, the blue/green
//! configuration, the instance tags, the triggers (the crate root's `OPERATIONS.md`
//! lists each operation's errors). A value outside such a member's value set is one
//! the service cannot act on, so it is THAT error the refusal carries, worded as
//! that error words it: fixed text, with only what the request itself stated
//! standing in it. The generic clause the constraint walk builds names a member PATH
//! and the value set the model happens to carry, neither of which belongs in this
//! service's answer.
//!
//! This module is the one place those answers are written, so every operation
//! carrying a member answers it identically. It is consulted from
//! [`crate::service::EmulatedService::override_refusal`], which is where a refusal
//! the framework's validating walk raises before any handler runs is worded — and,
//! for the two answers that seam cannot render (the sentence naming the compute
//! platform of the deployment group the request is about, and an error that carries
//! no sentence at all), from [`crate::service::enum_refusal_precedence`], which
//! reads that platform from this service's own store.
//!
//! A member whose error states NO sentence of its own for a value outside its set
//! keeps the clause the walk built, which names the member and the constraint it
//! failed: that clause is not CodeDeploy's wording, but it is what the recorded
//! service has not been observed to word otherwise, and inventing a sentence for it
//! would be worse than naming the member. Such a member still answers its own error
//! CODE, which is what a client branches on.

use crate::ops::types::{DEPLOYMENT_READY_ACTION_VALUES, INSTANCE_ACTION_VALUES};

/// The step the constraint walk adds for every move from a collection into one of
/// its elements, after the segment naming the element's position or key
/// (`autoRollbackConfiguration.events.1.member`). It names no member of any shape,
/// so [`member_chain`] drops it together with the segment in front of it.
const COLLECTION_STEP: &str = "member";

/// What a value outside an enumerated member's value set is refused with: the
/// modelled error's shape name, and the sentence that error owns for it.
#[derive(Debug, Clone)]
pub struct EnumRefusal {
    /// The modelled error shape's name, which is what a client branches on.
    pub code: &'static str,
    /// The sentence that error words this refusal with, or `None` where it owns
    /// none — the caller then keeps the clause the constraint walk built, which
    /// names the member and the constraint it failed.
    pub sentence: Option<String>,
}

impl EnumRefusal {
    /// The refusal reported under `code` with no sentence of its own.
    fn coded(code: &'static str) -> Self {
        Self {
            code,
            sentence: None,
        }
    }

    /// The refusal reported under `code`, worded as `sentence` where the request
    /// carried a value to word it from.
    fn worded(code: &'static str, sentence: Option<String>) -> Self {
        Self { code, sentence }
    }
}

/// `InvalidAutoRollbackConfigException`: an automatic rollback configuration
/// "specified in an invalid format … an invalid triggering event type".
const INVALID_AUTO_ROLLBACK_CONFIG: &str = "InvalidAutoRollbackConfigException";
/// `InvalidDeploymentWaitTypeException`: the wait a deployment is continued from.
const INVALID_DEPLOYMENT_WAIT_TYPE: &str = "InvalidDeploymentWaitTypeException";
/// `InvalidComputePlatformException`: the platform an application, a deployment
/// configuration or a deployment group runs on.
const INVALID_COMPUTE_PLATFORM: &str = "InvalidComputePlatformException";
/// `InvalidRevisionException`: the application revision a deployment takes, which is
/// where the archive the bundle type names belongs.
const INVALID_REVISION: &str = "InvalidRevisionException";
/// `InvalidMinimumHealthyHostValueException`: how many instances a deployment keeps
/// available, whether for the deployment as a whole or per Availability Zone.
const INVALID_MINIMUM_HEALTHY_HOST_VALUE: &str = "InvalidMinimumHealthyHostValueException";
/// `InvalidTrafficRoutingConfigurationException`: how a deployment shifts traffic.
const INVALID_TRAFFIC_ROUTING_CONFIGURATION: &str = "InvalidTrafficRoutingConfigurationException";
/// `InvalidBlueGreenDeploymentConfigurationException`: the options a blue/green
/// deployment of a group runs by.
pub const INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION: &str =
    "InvalidBlueGreenDeploymentConfigurationException";
/// `InvalidEC2TagException`: an Amazon EC2 instance tag a group or a replacement
/// environment selects instances by.
const INVALID_EC2_TAG: &str = "InvalidEC2TagException";
/// `InvalidTargetInstancesException`: the instances a blue/green deployment takes as
/// its replacement environment.
pub const INVALID_TARGET_INSTANCES: &str = "InvalidTargetInstancesException";
/// `InvalidTriggerConfigException`: the notification triggers a group publishes.
const INVALID_TRIGGER_CONFIG: &str = "InvalidTriggerConfigException";
/// `InvalidInputException`: an input "specified in an invalid format", which is the
/// only error `CreateDeployment` declares for the MODE it is to run in.
const INVALID_INPUT: &str = "InvalidInputException";
/// `InvalidZonalDeploymentConfigurationException`: the `ZonalConfig` object a
/// deployment configuration deploys one Availability Zone at a time by.
const INVALID_ZONAL_DEPLOYMENT_CONFIGURATION: &str =
    "InvalidZonalDeploymentConfigurationException";
/// `InvalidLifecycleEventHookExecutionStatusException`: the result a validation
/// function reports for a deployment's lifecycle event hook.
const INVALID_LIFECYCLE_EVENT_HOOK_EXECUTION_STATUS: &str =
    "InvalidLifecycleEventHookExecutionStatusException";

/// The compute platforms the `InvalidComputePlatformException` sentence names, in
/// the order the service names them.
///
/// The first three are `ComputePlatform`'s modelled members
/// (`smithy_query(query="shape",shape="ComputePlatform")`: Server | Lambda | ECS);
/// the service's own set has since grown a container-orchestrator platform that this
/// model revision predates, and the sentence states the set the SERVICE accepts
/// rather than the set this revision of the model carries.
const COMPUTE_PLATFORMS: &[&str] = &["Server", "Lambda", "ECS", "Kubernetes"];

/// The minimum-healthy-hosts types the service keeps for its own PREDEFINED
/// deployment configurations, which a caller may therefore not set.
///
/// `MinimumHealthyHosts.type`'s own documentation states it
/// (`smithy_query(query="shape",shape="MinimumHealthyHosts")`): CodeDeployDefault.OneAtATime
/// "returns a minimum healthy instance type of MOST_CONCURRENCY and a value of 1 …
/// (You cannot set the type to MOST_CONCURRENCY, only to HOST_COUNT or
/// FLEET_PERCENT.)" — so the type exists, the predefined configurations use it, and
/// a request that states it is refused for being reserved rather than for being
/// unknown.
const RESERVED_MINIMUM_HEALTHY_HOSTS_TYPES: &[&str] = &["MOST_CONCURRENCY"];

/// The modes a deployment can run in, in the order the service names them in its
/// sentence: `DeploymentMode`'s members as the model DECLARES them
/// (`smithy_query(query="shape",shape="DeploymentMode")`: STANDARD | RESTART), which
/// is not the order the generated value set holds them in — that one is sorted,
/// while the sentence states the service's own.
const DEPLOYMENT_MODES: &[&str] = &["STANDARD", "RESTART"];

/// `InvalidAutoRollbackConfigException`: the sentence an automatic rollback
/// configuration earns for naming an event that triggers no rollback.
///
/// Fixed text with the offending event, in double quotes, as the request stated it:
/// the events that DO trigger a rollback are `AutoRollbackEvent`'s members and the
/// sentence names neither them nor the member path the event travelled under.
#[must_use]
pub fn auto_rollback_event_message(event: &str) -> String {
    format!("Invalid autoRollback event: \"{event}\"")
}

/// `InvalidDeploymentWaitTypeException`: the sentence a deployment continued from a
/// wait the service does not hold deployments in earns.
///
/// Fixed text naming the kind of value and the value the request stated.
#[must_use]
pub fn deployment_wait_type_message(wait_type: &str) -> String {
    format!("Deployment Wait Type: {wait_type} is invalid")
}

/// `InvalidComputePlatformException`: the sentence a compute platform the service
/// does not run applications, configurations or groups on earns.
///
/// The value is the request's own, including one that differs from a platform the
/// service runs only in case — the platforms are case sensitive — and the bracketed
/// set is the one the service accepts ([`COMPUTE_PLATFORMS`]).
#[must_use]
pub fn compute_platform_message(compute_platform: &str) -> String {
    format!(
        "ComputePlatform '{compute_platform}' is not valid. Valid values are [{}]",
        COMPUTE_PLATFORMS.join(", ")
    )
}

/// `InvalidRevisionException`: the sentence a revision stored in Amazon S3 earns for
/// naming a bundle type that is no archive the service unpacks.
///
/// Entirely fixed text — it names the archive types a revision bundle may be, and
/// nothing of the request stands in it. The three it names are the ARCHIVE members
/// of `BundleType` (`smithy_query(query="shape",shape="BundleType")`: tar | tgz |
/// zip | YAML | JSON, the last two being the formats a Lambda or Amazon ECS AppSpec
/// is written in rather than a bundle), asserted against that modelled set by this
/// module's tests.
pub const BUNDLE_TYPE_MUST_BE_AN_ARCHIVE: &str = "BundleType must be either tar, zip or tgz";

/// `InvalidMinimumHealthyHostValueException`: the sentence a deployment
/// configuration earns for stating a minimum-healthy-hosts type the service keeps
/// for its own predefined configurations.
///
/// Fixed text with the type the request stated standing in front of it.
#[must_use]
pub fn reserved_type_message(reserved_type: &str) -> String {
    format!("{reserved_type} type is reserved for predefined deployment configurations")
}

/// `InvalidZonalDeploymentConfigurationException`: the sentence a zonal
/// configuration earns for stating a per-zone minimum-healthy-hosts type the service
/// does not have.
///
/// Entirely fixed text: it names the SETTING and the member of it that is at fault,
/// in the words the service names them by, and nothing of the request stands in it.
pub const ZONAL_MINIMUM_HEALTHY_HOSTS_TYPE_INVALID: &str =
    "The 'Type' value specified for the 'Minimum healthy hosts per zone' setting is not valid.";

/// `InvalidTrafficRoutingConfigurationException`: the sentence a deployment
/// configuration earns for stating a way of shifting traffic the service does not
/// have.
///
/// Fixed text with the type the request stated at the end of it.
#[must_use]
pub fn traffic_routing_type_message(routing_type: &str) -> String {
    format!("Unknown traffic routing type {routing_type}")
}

/// `InvalidEC2TagException`: the sentence an Amazon EC2 instance tag filter earns
/// for selecting instances by a part of the tag the service does not filter on.
///
/// Fixed text with the type the request stated appended to it, undelimited, exactly
/// as the service appends it.
#[must_use]
pub fn ec2_tag_filter_type_message(filter_type: &str) -> String {
    format!("Unknown EC2 Tag Filter type provided:{filter_type}")
}

/// `InvalidInputException`: the sentence a deployment earns for asking to run in a
/// mode the service does not have.
///
/// Fixed text with the mode the request stated in front of it and the modes a
/// deployment CAN run in at the end ([`DEPLOYMENT_MODES`]).
#[must_use]
pub fn deployment_mode_message(deployment_mode: &str) -> String {
    format!(
        "{deployment_mode} is not a valid deploymentMode. Valid values are {}.",
        DEPLOYMENT_MODES.join(" and ")
    )
}

/// `InvalidTriggerConfigException`: the sentence a deployment group's trigger earns
/// for subscribing to an event the service does not publish notifications for.
///
/// Entirely fixed text: it names the KIND of value at fault, and nothing of the
/// request stands in it.
pub const TRIGGER_EVENT_TYPE_INVALID: &str = "Invalid Trigger event type";

/// `InvalidBlueGreenDeploymentConfigurationException`: the sentence a blue/green
/// configuration earns for naming an action on the replacement environment's
/// readiness that no deployment takes.
///
/// The actions it names are `DeploymentReadyAction`'s members
/// (`smithy_query(query="shape",shape="DeploymentReadyAction")`), and the action the
/// request stated closes the sentence.
#[must_use]
pub fn deployment_ready_action_message(action: &str) -> String {
    format!(
        "Deployment ready option action can only be {}. You entered {action}",
        DEPLOYMENT_READY_ACTION_VALUES.join(" or ")
    )
}

/// `InvalidBlueGreenDeploymentConfigurationException`: the sentence a blue/green
/// configuration earns for naming a way of provisioning the replacement environment
/// that the service does not provision one by.
///
/// Fixed text with the action the request stated, in double quotes, exactly as the
/// rollback-event sentence carries its event.
#[must_use]
pub fn green_fleet_provisioning_action_message(action: &str) -> String {
    format!("Invalid green fleet provisioning action: \"{action}\"")
}

/// `InvalidBlueGreenDeploymentConfigurationException`: the sentence a blue/green
/// configuration earns for an original-environment action that is neither of the two
/// a successful deployment can take.
///
/// The two actions are `InstanceAction`'s members
/// (`smithy_query(query="shape",shape="InstanceAction")`), the action is the
/// request's own, and the platform is the one the deployment group's application
/// runs on, as the service spells it in this sentence.
#[must_use]
pub fn blue_instance_termination_action_message(action: &str, compute_platform: &str) -> String {
    format!(
        "Target termination action can only be either {} and not {action} for the {} blue green \
         deployment.",
        INSTANCE_ACTION_VALUES.join(" or "),
        compute_platform.to_uppercase()
    )
}

/// The MEMBERS a violated path names, with the steps a collection contributes
/// dropped.
///
/// The walk spells a list element as `<1-based position>.member` and a map entry as
/// `<key>.member` (`vendor/smithy-schema-server/src/constraints.rs`), so a path
/// descends through positions and keys as well as through members; a rule about
/// WHICH member was refused is about the members alone, and reading them this way
/// makes one rule cover a member wherever it is nested and however many collections
/// stand between.
fn member_chain(path: &str) -> Vec<&str> {
    let mut chain = Vec::new();
    let mut segments = path.split('.').peekable();
    while let Some(segment) = segments.next() {
        if segments.peek() == Some(&COLLECTION_STEP) {
            segments.next();
            continue;
        }
        chain.push(segment);
    }
    chain
}

/// What this service answers for the value `value` refused at `path` for being
/// outside its enumerated member's value set, or `None` where the member belongs to
/// no error of this service — the framework's own refusal then stands.
///
/// `path` is the walk's dotted path to the refused member and `value` what the
/// request stated there, absent only for a member the model marks `@sensitive`
/// (this service marks none).
#[must_use]
pub fn enum_member_refusal(path: &str, value: Option<&str>) -> Option<EnumRefusal> {
    let chain = member_chain(path);
    let refusal = match chain.as_slice() {
        // The events that trigger an automatic rollback, on every operation that
        // configures one.
        ["autoRollbackConfiguration", "events"] => EnumRefusal::worded(
            INVALID_AUTO_ROLLBACK_CONFIG,
            value.map(auto_rollback_event_message),
        ),
        // The wait `ContinueDeployment` releases a deployment from.
        ["deploymentWaitType"] => EnumRefusal::worded(
            INVALID_DEPLOYMENT_WAIT_TYPE,
            value.map(deployment_wait_type_message),
        ),
        // The platform an application or a deployment configuration is created for.
        ["computePlatform"] => {
            EnumRefusal::worded(INVALID_COMPUTE_PLATFORM, value.map(compute_platform_message))
        }
        // The mode a deployment runs in.
        ["deploymentMode"] => {
            EnumRefusal::worded(INVALID_INPUT, value.map(deployment_mode_message))
        }
        // The result a validation function reports for a lifecycle event hook. A
        // value the enum does not hold is a status the hook execution cannot be
        // completed with, exactly as a member of the enum that is no validation
        // RESULT is, so both are refused with the one sentence the handler already
        // words that refusal with
        // ([`crate::state::lifecycle_hook::unsupported_hook_status_message`]) — the
        // value the caller has to change, and nothing of the member path or the
        // model's value set.
        ["status"] => EnumRefusal::worded(
            INVALID_LIFECYCLE_EVENT_HOOK_EXECUTION_STATUS,
            value.map(crate::state::lifecycle_hook::unsupported_hook_status_message),
        ),
        // The archive a revision stored in Amazon S3 is bundled as, wherever the
        // revision travels: a deployment's, a registration's, a batch of them.
        [.., "s3Location", "bundleType"] => EnumRefusal::worded(
            INVALID_REVISION,
            Some(BUNDLE_TYPE_MUST_BE_AN_ARCHIVE.to_string()),
        ),
        // How many instances a deployment keeps available, for the deployment as a
        // whole. A type the service RESERVES for its predefined configurations is
        // refused for being reserved; any other value is a type the service does not
        // have at all.
        ["minimumHealthyHosts", "type"] => EnumRefusal::worded(
            INVALID_MINIMUM_HEALTHY_HOST_VALUE,
            value
                .filter(|stated| RESERVED_MINIMUM_HEALTHY_HOSTS_TYPES.contains(stated))
                .map(reserved_type_message),
        ),
        // The same, PER AVAILABILITY ZONE — which is a member of the zonal
        // configuration, so it is that object the refusal is about: the service
        // names the setting rather than the value it was given.
        ["zonalConfig", "minimumHealthyHostsPerZone", "type"] => EnumRefusal::worded(
            INVALID_ZONAL_DEPLOYMENT_CONFIGURATION,
            Some(ZONAL_MINIMUM_HEALTHY_HOSTS_TYPE_INVALID.to_string()),
        ),
        // How a deployment configuration shifts traffic.
        ["trafficRoutingConfig", "type"] => EnumRefusal::worded(
            INVALID_TRAFFIC_ROUTING_CONFIGURATION,
            value.map(traffic_routing_type_message),
        ),
        ["trafficRoutingConfig", ..] => EnumRefusal::coded(INVALID_TRAFFIC_ROUTING_CONFIGURATION),
        // When the replacement environment of a blue/green deployment starts taking
        // traffic.
        ["blueGreenDeploymentConfiguration", "deploymentReadyOption", "actionOnTimeout"] => {
            EnumRefusal::worded(
                INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION,
                value.map(deployment_ready_action_message),
            )
        }
        // How the replacement environment of a blue/green deployment is
        // provisioned.
        ["blueGreenDeploymentConfiguration", "greenFleetProvisioningOption", "action"] => {
            EnumRefusal::worded(
                INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION,
                value.map(green_fleet_provisioning_action_message),
            )
        }
        // Every other option of a group's blue/green configuration: what becomes of
        // the original environment, and when the replacement one takes traffic. The
        // sentence for the first of them also names the group's compute platform,
        // which only a layer holding this service's store can resolve
        // ([`blue_instance_termination_action_message`]).
        ["blueGreenDeploymentConfiguration", ..] => {
            EnumRefusal::coded(INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION)
        }
        // The Amazon EC2 instance tags a deployment group selects its instances by,
        // whether stated as one list of filters or as a set of such lists.
        ["ec2TagFilters", "type"] | ["ec2TagSet", "ec2TagSetList", "type"] => EnumRefusal::worded(
            INVALID_EC2_TAG,
            value.map(ec2_tag_filter_type_message),
        ),
        ["ec2TagFilters", ..] | ["ec2TagSet", ..] => EnumRefusal::coded(INVALID_EC2_TAG),
        // The instances a blue/green deployment takes as its replacement
        // environment, which it selects by tags of their own.
        ["targetInstances", ..] => EnumRefusal::coded(INVALID_TARGET_INSTANCES),
        // The events a deployment group's triggers publish a notification for.
        ["triggerConfigurations", "triggerEvents"] => EnumRefusal::worded(
            INVALID_TRIGGER_CONFIG,
            Some(TRIGGER_EVENT_TYPE_INVALID.to_string()),
        ),
        ["triggerConfigurations", ..] => EnumRefusal::coded(INVALID_TRIGGER_CONFIG),
        _ => return None,
    };
    Some(refusal)
}

#[cfg(test)]
mod tests {
    //! WHICH error each enumerated member is refused with and HOW that error words
    //! it. The same rules are asserted end to end, through the operations a client
    //! calls, in `tests/all/enum_member_refusals.rs`.

    use super::*;
    use crate::ops::types::{BUNDLE_TYPE_VALUES, COMPUTE_PLATFORM_VALUES, DEPLOYMENT_MODE_VALUES};

    /// RULE: the member a value was refused at decides the error, whatever
    /// collections it was nested in and whichever operation carried it.
    #[test]
    fn a_refused_member_names_its_own_error() {
        // Rows differ along the member, the operation that carries it and the
        // nesting between the input and the member: a list element, a list of
        // lists, a structure inside a structure, and a top-level member.
        let cases: &[(&str, &str, Option<&str>)] = &[
            (
                "an automatic rollback event",
                "autoRollbackConfiguration.events.1.member",
                Some(INVALID_AUTO_ROLLBACK_CONFIG),
            ),
            (
                "the wait a deployment is continued from",
                "deploymentWaitType",
                Some(INVALID_DEPLOYMENT_WAIT_TYPE),
            ),
            (
                "an application's compute platform",
                "computePlatform",
                Some(INVALID_COMPUTE_PLATFORM),
            ),
            (
                "a deployment revision's bundle type",
                "revision.s3Location.bundleType",
                Some(INVALID_REVISION),
            ),
            (
                "a registered revision's bundle type",
                "revisions.2.member.s3Location.bundleType",
                Some(INVALID_REVISION),
            ),
            (
                "the minimum healthy hosts type",
                "minimumHealthyHosts.type",
                Some(INVALID_MINIMUM_HEALTHY_HOST_VALUE),
            ),
            (
                "the minimum healthy hosts type per Availability Zone",
                "zonalConfig.minimumHealthyHostsPerZone.type",
                Some(INVALID_ZONAL_DEPLOYMENT_CONFIGURATION),
            ),
            (
                "the mode a deployment runs in",
                "deploymentMode",
                Some(INVALID_INPUT),
            ),
            (
                "the traffic routing type",
                "trafficRoutingConfig.type",
                Some(INVALID_TRAFFIC_ROUTING_CONFIGURATION),
            ),
            (
                "the action taken on the original environment",
                "blueGreenDeploymentConfiguration.terminateBlueInstancesOnDeploymentSuccess.action",
                Some(INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION),
            ),
            (
                "the action taken when the replacement environment is ready",
                "blueGreenDeploymentConfiguration.deploymentReadyOption.actionOnTimeout",
                Some(INVALID_BLUE_GREEN_DEPLOYMENT_CONFIGURATION),
            ),
            (
                "an instance tag filter type inside a tag set of tag sets",
                "ec2TagSet.ec2TagSetList.1.member.3.member.type",
                Some(INVALID_EC2_TAG),
            ),
            (
                "a replacement environment's tag filter type",
                "targetInstances.tagFilters.1.member.type",
                Some(INVALID_TARGET_INSTANCES),
            ),
            (
                "a trigger's event type",
                "triggerConfigurations.1.member.triggerEvents.2.member",
                Some(INVALID_TRIGGER_CONFIG),
            ),
            // A member no error of this service is about keeps the framework's
            // refusal, which names it and the constraint it failed.
            ("a deployment status filter", "includeOnlyStatuses.1.member", None),
            ("a revision listing's sort column", "sortBy", None),
        ];

        for (case, path, expected) in cases {
            let answered = enum_member_refusal(path, Some("OUTSIDE_THE_SET"));
            let code = answered.as_ref().map(|refusal| refusal.code);
            assert_eq!(
                code, *expected,
                "case {case:?}: expected {expected:?}, got {code:?}"
            );
        }
    }

    /// RULE: a sentence this service owns states the error's own fixed text with
    /// only the value the request stated in it — never the member path, never the
    /// constraint, and never the model's value set.
    #[test]
    fn a_sentence_states_the_rule_and_the_requests_own_value() {
        // Rows differ along the member and along the VALUE the request stated, which
        // is the part of each sentence that varies.
        let cases: &[(&str, &str, &str, &str)] = &[
            (
                "an event that triggers no rollback",
                "autoRollbackConfiguration.events.1.member",
                "DEPLOYMENT_ABANDONED",
                "Invalid autoRollback event: \"DEPLOYMENT_ABANDONED\"",
            ),
            (
                "an event named in the wrong case",
                "autoRollbackConfiguration.events.3.member",
                "deployment_failure",
                "Invalid autoRollback event: \"deployment_failure\"",
            ),
            (
                "a wait a deployment is never held in",
                "deploymentWaitType",
                "BAKE_WAIT",
                "Deployment Wait Type: BAKE_WAIT is invalid",
            ),
            (
                "a platform the service does not run",
                "computePlatform",
                "Windows",
                "ComputePlatform 'Windows' is not valid. Valid values are [Server, Lambda, ECS, \
                 Kubernetes]",
            ),
            (
                "a platform the service runs, in the wrong case",
                "computePlatform",
                "ecs",
                "ComputePlatform 'ecs' is not valid. Valid values are [Server, Lambda, ECS, \
                 Kubernetes]",
            ),
            (
                // Nothing of the request stands in this one: the rule is about the
                // archive types a bundle may be.
                "a bundle that is no archive the service unpacks",
                "revision.s3Location.bundleType",
                "rar",
                "BundleType must be either tar, zip or tgz",
            ),
            (
                "a bundle type named in the wrong case",
                "revision.s3Location.bundleType",
                "ZIP",
                "BundleType must be either tar, zip or tgz",
            ),
            (
                "a minimum healthy hosts type the predefined configurations use",
                "minimumHealthyHosts.type",
                "MOST_CONCURRENCY",
                "MOST_CONCURRENCY type is reserved for predefined deployment configurations",
            ),
            (
                // The per-zone setting is a member of the ZONAL configuration, so
                // the service names that setting rather than the value it was
                // given.
                "a per-zone type the service does not have",
                "zonalConfig.minimumHealthyHostsPerZone.type",
                "MOST_CONCURRENCY",
                "The 'Type' value specified for the 'Minimum healthy hosts per zone' setting is \
                 not valid.",
            ),
            (
                "a way of shifting traffic the service does not have",
                "trafficRoutingConfig.type",
                "TimeBasedStepwise",
                "Unknown traffic routing type TimeBasedStepwise",
            ),
            (
                "a mode no deployment runs in",
                "deploymentMode",
                "RESTARTED",
                "RESTARTED is not a valid deploymentMode. Valid values are STANDARD and RESTART.",
            ),
            (
                "a mode named in the wrong case",
                "deploymentMode",
                "restart",
                "restart is not a valid deploymentMode. Valid values are STANDARD and RESTART.",
            ),
            (
                "a tag part the service does not filter instances on",
                "ec2TagFilters.1.member.type",
                "KEY_OR_VALUE",
                "Unknown EC2 Tag Filter type provided:KEY_OR_VALUE",
            ),
            (
                "the same, stated in a tag set of tag lists and in the wrong case",
                "ec2TagSet.ec2TagSetList.1.member.2.member.type",
                "key_and_value",
                "Unknown EC2 Tag Filter type provided:key_and_value",
            ),
            (
                "a way of provisioning a replacement environment the service has not",
                "blueGreenDeploymentConfiguration.greenFleetProvisioningOption.action",
                "COPY_EXISTING",
                "Invalid green fleet provisioning action: \"COPY_EXISTING\"",
            ),
            (
                "an action on the replacement environment's readiness that none takes",
                "blueGreenDeploymentConfiguration.deploymentReadyOption.actionOnTimeout",
                "PAUSE_DEPLOYMENT",
                "Deployment ready option action can only be CONTINUE_DEPLOYMENT or \
                 STOP_DEPLOYMENT. You entered PAUSE_DEPLOYMENT",
            ),
            (
                // Nothing of the request stands in this one either: the rule is
                // about the KIND of value.
                "an event the service publishes no notification for",
                "triggerConfigurations.1.member.triggerEvents.1.member",
                "DeploymentBegin",
                "Invalid Trigger event type",
            ),
        ];

        for (case, path, value, expected) in cases {
            let answered = enum_member_refusal(path, Some(value))
                .and_then(|refusal| refusal.sentence)
                .unwrap_or_default();
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
            assert!(
                !answered.contains("failed to satisfy constraint")
                    && !answered.contains("enum value set"),
                "case {case:?}: a sentence states the rule rather than the constraint validator's \
                 clause, got {answered:?}"
            );
            assert!(
                !path.contains('.') || !answered.contains(path),
                "case {case:?}: a sentence names no member path, got {answered:?}"
            );
        }
    }

    /// RULE: a member whose error owns no sentence for a value outside its set, and
    /// a refusal that carries no value to word one from, keep the clause the
    /// constraint walk built.
    #[test]
    fn a_member_without_a_sentence_keeps_the_frameworks_clause() {
        // Rows differ along WHY no sentence is stated: the error owns none for the
        // member, the value is not one the sentence is about, or no value arrived.
        let cases: &[(&str, &str, Option<&str>)] = &[
            (
                // Worded by the layer that can resolve the deployment group's
                // compute platform, which this table cannot
                // ([`crate::service::enum_refusal_precedence`]).
                "the action taken on the original environment",
                "blueGreenDeploymentConfiguration.terminateBlueInstancesOnDeploymentSuccess.action",
                Some("DESTROY"),
            ),
            (
                "an on-premises instance tag filter type",
                "onPremisesInstanceTagFilters.1.member.type",
                Some("KEY_OR_VALUE"),
            ),
            (
                "a minimum healthy hosts type the service does not have at all",
                "minimumHealthyHosts.type",
                Some("HOST_PERCENT"),
            ),
            (
                "an automatic rollback event the request did not state",
                "autoRollbackConfiguration.events.1.member",
                None,
            ),
        ];

        for (case, path, value) in cases {
            let answered = enum_member_refusal(path, *value);
            let sentence = answered.and_then(|refusal| refusal.sentence);
            assert!(
                sentence.is_none(),
                "case {case:?}: expected no sentence of this service's own, got {sentence:?}"
            );
        }
    }

    /// RULE: the archive types the bundle sentence names are the members of
    /// `BundleType` that are archives, and the two it leaves out are the AppSpec
    /// formats — so the sentence cannot drift from the modelled set.
    #[test]
    fn the_bundle_sentence_names_the_modelled_archives() {
        // The AppSpec FORMATS of `BundleType`, which a bundle is not
        // (`smithy_query(query="shape",shape="BundleType")`).
        let appspec_formats = ["YAML", "JSON"];
        for member in BUNDLE_TYPE_VALUES {
            let named = BUNDLE_TYPE_MUST_BE_AN_ARCHIVE.contains(member);
            let expected = !appspec_formats.contains(member);
            assert_eq!(
                named, expected,
                "case {member:?}: expected the sentence to name it: {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: a value set a sentence states IN THE SERVICE'S OWN ORDER still holds
    /// exactly the members the model declares — the order is the service's, the
    /// membership is the model's — except where the service's set has grown past
    /// this model revision, which it may only ADD to.
    #[test]
    fn the_sentences_state_the_modelled_value_sets() {
        let mut modes = DEPLOYMENT_MODES.to_vec();
        modes.sort_unstable();
        assert_eq!(
            modes.as_slice(),
            DEPLOYMENT_MODE_VALUES,
            "case the deployment modes: expected the modelled set, got {DEPLOYMENT_MODES:?}"
        );
        for member in COMPUTE_PLATFORM_VALUES {
            assert!(
                COMPUTE_PLATFORMS.contains(member),
                "case {member:?}: expected the sentence's platforms to hold every modelled one, \
                 got {COMPUTE_PLATFORMS:?}"
            );
        }
    }

    /// RULE: the blue/green termination sentence names both actions a successful
    /// deployment can take on the original environment, the action the request
    /// stated, and the platform the deployment group runs on.
    #[test]
    fn the_termination_sentence_names_the_actions_and_the_platform() {
        // Rows differ along the compute platform the group's application runs on —
        // the platforms with a fleet of instances to terminate — and along the
        // action the request stated.
        let cases: &[(&str, &str, &str, &str)] = &[
            (
                "an action no deployment takes, on the instance platform",
                "DESTROY",
                "Server",
                "Target termination action can only be either KEEP_ALIVE or TERMINATE and not \
                 DESTROY for the SERVER blue green deployment.",
            ),
            (
                "an action named in the wrong case, on the instance platform",
                "terminate",
                "Server",
                "Target termination action can only be either KEEP_ALIVE or TERMINATE and not \
                 terminate for the SERVER blue green deployment.",
            ),
            (
                "an action no deployment takes, on the container platform",
                "STOP",
                "ECS",
                "Target termination action can only be either KEEP_ALIVE or TERMINATE and not \
                 STOP for the ECS blue green deployment.",
            ),
            (
                "an action no deployment takes, on the function platform",
                "STOP",
                "Lambda",
                "Target termination action can only be either KEEP_ALIVE or TERMINATE and not \
                 STOP for the LAMBDA blue green deployment.",
            ),
        ];

        for (case, action, compute_platform, expected) in cases {
            let answered = blue_instance_termination_action_message(action, compute_platform);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a reported lifecycle event hook status that is no validation result is
    /// refused with the hook status error and the ONE sentence this service words
    /// that refusal with, whether the value is a member of the modelled enum (the
    /// handler's path) or outside it (this one).
    #[test]
    fn a_hook_status_outside_its_set_states_the_handlers_own_sentence() {
        // Rows differ along the FORM of the value a validation function reported: a
        // result name the service does not have, one of the two it does have in
        // another case, a member of the modelled set that is no result, and a value
        // carrying separators.
        let cases: &[(&str, &str)] = &[
            ("a result name the service does not have", "Passed"),
            ("a reportable result in the wrong case", "succeeded"),
            ("a member of the set that is no result", "InProgress"),
            ("a value carrying separators", "Hook-Passed_OK"),
        ];

        for (case, value) in cases {
            let answered = enum_member_refusal("status", Some(value));
            let code = answered.as_ref().map(|refusal| refusal.code);
            assert_eq!(
                code,
                Some(INVALID_LIFECYCLE_EVENT_HOOK_EXECUTION_STATUS),
                "case {case:?}: expected the hook status error, got {code:?}"
            );
            let sentence = answered.and_then(|refusal| refusal.sentence);
            let expected = crate::state::lifecycle_hook::unsupported_hook_status_message(value);
            assert_eq!(
                sentence.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {sentence:?}"
            );
        }
    }
}
