// SPDX-License-Identifier: CC0-1.0

//! The LOAD BALANCER a deployment group routes its traffic through: the one place
//! a group's `loadBalancerInfo` is asked whether it wires the deployments that
//! group would run.
//!
//! # The rule this module implements
//!
//! `deploymentStyle` is "information about the type of deployment, in-place or
//! blue/green, that you want to run and whether to route deployment traffic behind
//! a load balancer"
//! (`smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="deploymentStyle")`),
//! and its `deploymentOption` is the half that answers the second question
//! (`smithy_query(query="shape",shape="DeploymentOption")`:
//! WITHOUT_TRAFFIC_CONTROL | WITH_TRAFFIC_CONTROL). The load balancer that option
//! puts in front of the deployment is the one `loadBalancerInfo` names — "information
//! about the load balancer used in a deployment"
//! (`smithy_query(query="doc",shape="CreateDeploymentGroupInput",member="loadBalancerInfo")`)
//! — so a group whose style routes traffic behind a load balancer while naming NO
//! load balancer and NO target group at all describes a deployment that could never
//! be performed: an EC2/on-premises deployment with traffic control registers and
//! deregisters its instances with that load balancer, and an Amazon ECS deployment
//! moves production traffic BETWEEN TASK SETS over the route it names
//! (`targetGroupPairInfoList`'s `prodTrafficRoute` is "the path used by a load
//! balancer to route production traffic when an Amazon ECS deployment is
//! complete").
//!
//! Such a group is therefore refused rather than stored —
//! `InvalidLoadBalancerInfoException` (HTTP 400), "an invalid load balancer name,
//! or no load balancer name, was specified" — by every operation that WRITES a
//! deployment group, so the groups this service holds all satisfy the condition
//! however they were written. The refusal is judged from the configuration the
//! group would HAVE (the compute platform of the application it belongs to, its
//! materialised deployment style, and the load balancer it would end up with),
//! never from which members one request happened to carry; AWS words it per
//! platform, so the platform decides the SENTENCE ([`load_balancer_refusal`]).
//!
//! A group that routes no traffic behind a load balancer is unaffected, and so is a
//! group on the compute platform whose traffic a load balancer does not move: a
//! Lambda deployment shifts traffic on a function ALIAS, so a Lambda group states
//! the traffic-controlled option with no `loadBalancerInfo` at all. The condition is
//! about the traffic the deployment moves, not about `loadBalancerInfo` being
//! required in general.
//!
//! # The second question this module answers
//!
//! A `loadBalancerInfo` that DOES name something names it by name, and a name
//! outside Elastic Load Balancing's grammar for one can never name a load
//! balancer resource. So the names a group would be stored with are read at the
//! call that gives them — their EXISTENCE is not resolved, the group may name
//! target groups the account creates afterwards — and a value that is no name is
//! refused with the same `InvalidLoadBalancerInfoException`
//! ([`target_group_name_refusal`]).
//!
//! # The third question this module answers
//!
//! Each of the members a load balancer is named in has a documented SIZE — up to 10
//! Classic Load Balancers in `elbInfoList` and up to 10 target groups in
//! `targetGroupInfoList` (`smithy_query(query="shape",shape="LoadBalancerInfo")`) —
//! so a configuration that names more of one form than a deployment group may carry
//! is refused with that member's one error as well
//! ([`load_balancer_list_size_refusal`]). The bounds are documented; that refusal's
//! WORDING is not recorded anywhere this emulator could read, so it states the rule
//! in this service's own register and is the one place to correct if a recording of
//! it appears.
//!
//! `targetGroupPairInfoList`'s own size — "a maximum size of one" — is NOT read
//! here: the pair is the move an Amazon ECS deployment makes rather than one more
//! way of naming a load balancer, and both how many pairs a configuration may carry
//! and what one pair has to hold are answered, with the two errors the model binds
//! for them and the sentences AWS states them in, by
//! [`super::target_group_pair_gate`].
//!
//! # The fourth question this module answers
//!
//! A load balancer a group DOES name is named entry by entry, and an entry carries
//! exactly one thing: `elbInfoList` holds "the load balancers to use for load
//! balancing in a deployment" when "you're using Classic Load Balancers"
//! (`smithy_query(query="shape",shape="LoadBalancerInfo")`) and each of its entries
//! "the name of the Classic Load Balancer" traffic is routed through
//! (`smithy_query(query="shape",shape="ELBInfo")`). So an entry that carries no name
//! names no load balancer, and a group may not be written with one: it is refused
//! with the same `InvalidLoadBalancerInfoException` ("an invalid load balancer name,
//! or no load balancer name, was specified") rather than stored
//! ([`elb_info_name_refusal`]), so every Classic Load Balancer a group this service
//! holds names, it names by name. A `targetGroupInfoList` entry, and a target group
//! of a `targetGroupPairInfoList` pair, carry their one name the same way, so an
//! entry carrying none is read as carrying no name rather than skipped
//! ([`target_group_name_refusal`]).

use ::service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10 as elbv2;

use crate::ops::types::{DeploymentStyle, LoadBalancerInfo};

use super::appspec::COMPUTE_PLATFORM_LAMBDA;
use super::ecs_blue_green::COMPUTE_PLATFORM_ECS;
use super::DEPLOYMENT_OPTION_WITH_TRAFFIC_CONTROL;

/// `InvalidLoadBalancerInfoException` (HTTP 400): the sentence an Amazon ECS
/// deployment group that names no load balancer is refused with.
///
/// Entirely fixed text: what is missing is the member itself, so there is no name,
/// id or value of the request or of this account's state to stand in it.
pub const ECS_LOAD_BALANCER_INFO_REQUIRED: &str =
    "For ECS deployment group, loadBalancerInfo must be specified";

/// `InvalidLoadBalancerInfoException` (HTTP 400): the sentence a deployment group
/// whose style routes traffic behind a load balancer, on a platform that moves
/// that traffic BY the load balancer, and that names none, is refused with.
///
/// Recorded behaviour. The whole sentence is fixed text — it names the member that
/// holds no load balancer and both forms one may be named in — and the single
/// interpolated token is the `deploymentOption` value the group states, the member
/// the condition is read off. It is the sentence AWS states this family of refusals
/// in: [`ELB_INFO_NAME_REQUIRED`], the one for an `elbInfoList` ENTRY that carries
/// no name, is the same clause naming that member instead.
fn load_balancer_or_target_group_required(deployment_option: &str) -> String {
    format!(
        "The specification for load balancing in the deployment group is invalid. The \
         deploymentOption value is set to {deployment_option}, but no load balancer or target \
         group has been specified in loadBalancerInfo."
    )
}

/// The refusal a deployment group of this configuration earns, or `None` when the
/// group describes a deployment that can be performed.
///
/// `compute_platform` is the platform of the application the group belongs to,
/// `deployment_style` the style the group would HAVE (materialised by
/// [`super::effective_deployment_style`], so the server-side default decides for a
/// request that named neither member), and `load_balancer_info` the load balancer
/// configuration it would end up with.
///
/// The condition is read off the style's `deploymentOption` — "whether to route
/// deployment traffic behind a load balancer" — so it holds for every platform
/// whose traffic a load balancer is what moves, and the sentence differs only in
/// how AWS words it per platform: an Amazon ECS group is told the member is
/// required of its platform ([`ECS_LOAD_BALANCER_INFO_REQUIRED`]), while an
/// EC2/on-premises group — whose traffic control registers and deregisters its
/// INSTANCES with the load balancer it names — is told which option it set and what
/// that option needs ([`load_balancer_or_target_group_required`]). A Lambda
/// deployment shifts traffic on a function ALIAS and reaches no load balancer to
/// shift it with, so a Lambda group states the traffic-controlled option with no
/// `loadBalancerInfo` at all and is left alone.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored and ahead of the gates that resolve the group's targets against the
/// services owning them: a group that names no load balancer is refused for the
/// load balancer it lacks, whatever those targets resolve to.
#[must_use]
pub fn load_balancer_refusal(
    compute_platform: &str,
    deployment_style: Option<&DeploymentStyle>,
    load_balancer_info: Option<&LoadBalancerInfo>,
) -> Option<String> {
    let deployment_option = traffic_controlled_option(deployment_style)?;
    if load_balancer_info.is_some_and(names_a_load_balancer) {
        return None;
    }
    match compute_platform {
        COMPUTE_PLATFORM_ECS => Some(ECS_LOAD_BALANCER_INFO_REQUIRED.to_string()),
        COMPUTE_PLATFORM_LAMBDA => None,
        // Server (EC2/on-premises), as everywhere else in this crate: the platform
        // `compute_platform` holds when it is neither of the two above.
        _ => Some(load_balancer_or_target_group_required(deployment_option)),
    }
}

/// The `deploymentOption` of a style that routes the deployment's traffic behind a
/// load balancer, and `None` for one that routes none: the member states which of
/// the two it is, and the value is what the refusal recites.
fn traffic_controlled_option(deployment_style: Option<&DeploymentStyle>) -> Option<&str> {
    deployment_style
        .and_then(|style| style.deployment_option.as_deref())
        .map(str::trim)
        .filter(|option| *option == DEPLOYMENT_OPTION_WITH_TRAFFIC_CONTROL)
}

/// Whether a load balancer is named by a VALUE that is a name at all: a member that
/// is absent, empty or whitespace names nothing, exactly as omitting the entry does.
fn is_a_name(name: Option<&String>) -> bool {
    name.is_some_and(|name| !name.trim().is_empty())
}

/// Whether `load_balancer_info` names a load balancer AT ALL.
///
/// The three member lists are the three forms one can be named in — Classic Load
/// Balancers in `elbInfoList`, Application and Network Load Balancer target groups
/// in `targetGroupInfoList`, and the target-group pair an Amazon ECS deployment
/// moves traffic between in `targetGroupPairInfoList`
/// (`smithy_query(query="shape",shape="LoadBalancerInfo")`) — so a configuration
/// whose every list is absent or empty names none, exactly as omitting the member
/// does. Whether an entry names a load balancer the account HOLDS is another
/// question, and not this one; that an entry carries a name at all is
/// [`elb_info_name_refusal`]'s, which refuses one that does not before any group is
/// stored with it.
fn names_a_load_balancer(load_balancer_info: &LoadBalancerInfo) -> bool {
    let named = load_balancer_info
        .elb_info_list
        .as_deref()
        .map_or(0, <[_]>::len)
        + load_balancer_info
            .target_group_info_list
            .as_deref()
            .map_or(0, <[_]>::len)
        + load_balancer_info
            .target_group_pair_info_list
            .as_deref()
            .map_or(0, <[_]>::len);
    named > 0
}

/// How THIS service names the subject of a target group NAME clause.
///
/// Elastic Load Balancing states the same clause with two subjects, and which one
/// belongs to the operation that reports it: a create that TAKES a `Name` states
/// `Target group name '<value>' …`, a call that is HANDED one states `The target
/// group name '<value>' …` (`elbv2::state::TARGET_GROUP_NAME_SUBJECT` and
/// `…::SELECTED_TARGET_GROUP_NAME_SUBJECT`). A deployment group is handed the name,
/// so this service states the clause with the definite subject — the same register
/// its own value refusals use ("The service role ARN <value> was specified in an
/// invalid format", [`crate::state::invalid_role_message`]).
const TARGET_GROUP_NAME_SUBJECT: &str = "The target group name";

/// The `loadBalancerInfo` member a target group name was carried in: the form an
/// Application or Network Load Balancer's target groups are named in.
const TARGET_GROUP_INFO_LIST_MEMBER: &str = "targetGroupInfoList";

/// The `loadBalancerInfo` member a target group name was carried in: the pair an
/// Amazon ECS deployment moves production traffic between.
const TARGET_GROUP_PAIR_INFO_LIST_MEMBER: &str = "targetGroupPairInfoList";

/// The `loadBalancerInfo` member Classic Load Balancers are named in.
const ELB_INFO_LIST_MEMBER: &str = "elbInfoList";

/// How many Classic Load Balancers one `loadBalancerInfo` may name: "You can add up
/// to 10 load balancers to the array"
/// (`smithy_query(query="shape",shape="LoadBalancerInfo")`, `elbInfoList`).
const MAX_ELB_INFO: usize = 10;

/// How many target groups one `loadBalancerInfo` may name: "You can add up to 10
/// target groups to the array"
/// (`smithy_query(query="shape",shape="LoadBalancerInfo")`, `targetGroupInfoList`).
const MAX_TARGET_GROUP_INFO: usize = 10;

/// The refusal a deployment group earns for naming MORE load balancers of one form
/// than a `loadBalancerInfo` may carry, or `None` when every list is within its
/// bound.
///
/// Each of the members a load balancer is NAMED in has a documented size, and each
/// is a bound on the configuration rather than on one value in it, so it is read off
/// the lists the group would be stored with — before their entries are read, since a
/// list too long is refused however well formed its entries are — and answered with
/// the one error this member has, `InvalidLoadBalancerInfoException` (HTTP 400). The
/// lists are read in the order `LoadBalancerInfo` declares them.
///
/// `targetGroupPairInfoList` is read by [`super::target_group_pair_gate`] instead,
/// which answers its size with the error the model binds for a pair.
///
/// The sentence states the form that was over-named, the bound it exceeded and the
/// member that carries it, in the register this service's other quota refusals use
/// ("The maximum number of deployment groups was exceeded: 100 are allowed per
/// application"): its variable parts are the documented BOUND and the member the
/// request over-named, so the caller is told which list to shorten and to what.
///
/// NOTE on fidelity: the BOUNDS are the member's own documentation, but no recording
/// of this refusal's wording was available, so the sentence states the rule in this
/// service's register; if a recorded one becomes readable, this is the only place it
/// has to change.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored.
#[must_use]
pub fn load_balancer_list_size_refusal(
    load_balancer_info: Option<&LoadBalancerInfo>,
) -> Option<String> {
    let load_balancer_info = load_balancer_info?;
    let lists = [
        (
            "load balancers",
            ELB_INFO_LIST_MEMBER,
            load_balancer_info
                .elb_info_list
                .as_deref()
                .map_or(0, <[_]>::len),
            MAX_ELB_INFO,
        ),
        (
            "target groups",
            TARGET_GROUP_INFO_LIST_MEMBER,
            load_balancer_info
                .target_group_info_list
                .as_deref()
                .map_or(0, <[_]>::len),
            MAX_TARGET_GROUP_INFO,
        ),
    ];
    lists
        .into_iter()
        .find(|(_, _, carried, bound)| carried > bound)
        .map(|(subject, member, _, bound)| {
            // The clause states the bound, so it reads for a bound of one as well as
            // for a bound of ten.
            let verb = if bound == 1 { "is" } else { "are" };
            format!(
                "The maximum number of {subject} was exceeded: {bound} {verb} allowed in {member}."
            )
        })
}

/// `InvalidLoadBalancerInfoException` (HTTP 400): the sentence a deployment group
/// whose `elbInfoList` carries an entry naming no Classic Load Balancer is refused
/// with.
///
/// Recorded behaviour, and entirely fixed text: the member the nameless entry sits in
/// and the traffic option the sentence recites are CONSTANTS of the way AWS words
/// this refusal, not values echoed from the request, and what is missing is a name,
/// so there is nothing of the request or of this account's state to interpolate.
///
/// The traffic option the sentence recites is NOT a condition the refusal is judged
/// on, which is why [`elb_info_name_refusal`] does not read `deploymentStyle`: the
/// recorded refusal was answered for a group whose materialised style routes no
/// traffic behind a load balancer (established by replaying that update with the
/// refusal keyed on the option alone, which left it served), so reading the option
/// would answer the recorded call with a success. What is read is the entry, and the
/// sentence is how AWS words that entry being nameless. If a recording ever shows
/// such an entry ACCEPTED, this const and the gate below are the two places to
/// revise.
pub const ELB_INFO_NAME_REQUIRED: &str = "The specification for load balancing in the \
     deployment group is invalid. The deploymentOption value is set to WITH_TRAFFIC_CONTROL, \
     but no load balancer name has been specified in elbInfoList.";

/// The refusal a deployment group earns for an `elbInfoList` ENTRY that carries no
/// Classic Load Balancer name, or `None` when every entry the list carries names one.
///
/// `load_balancer_info` is the specification the group would be stored with. An entry
/// of `elbInfoList` carries exactly one thing — "the name of the Classic Load
/// Balancer" traffic is routed through
/// (`smithy_query(query="shape",shape="ELBInfo")`) — so an entry without it names no
/// load balancer, and a specification is read entry by entry rather than by how many
/// entries it holds: one nameless entry is enough, whatever else the list names. A
/// value that is blank is no more a name than an absent one, since whitespace names
/// no resource, while whether a name that IS one names a load balancer this account
/// HOLDS is another question, and not this one ([`load_balancer_refusal`] asks what a
/// group's compute platform needs; this asks only whether a name was given).
///
/// A list with no entry at all, and a specification carrying no list, say nothing
/// about any load balancer and are left to the question of what the group's platform
/// and style REQUIRE.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored, so a refused group keeps the `loadBalancerInfo` it already held.
#[must_use]
pub fn elb_info_name_refusal(
    load_balancer_info: Option<&LoadBalancerInfo>,
) -> Option<&'static str> {
    let nameless = load_balancer_info?
        .elb_info_list
        .iter()
        .flatten()
        .any(|elb| !is_a_name(elb.name.as_ref()));
    nameless.then_some(ELB_INFO_NAME_REQUIRED)
}

/// THIS service's sentence for a target group name longer than a target group name
/// can be, which is what a `loadBalancerInfo` carrying one is refused with.
///
/// Recorded behaviour: the fixed text states the clause and spells the maximum
/// inline, and names the `loadBalancerInfo` MEMBER the rejected value came from —
/// `InvalidLoadBalancerInfoException` also covers a missing or invalid Classic Load
/// Balancer name, so the sentence is the only thing that tells a caller of a
/// multi-member configuration which list to fix. The variable parts are the value
/// the request gave, copied verbatim and unquoted, and the member it was given in.
///
/// The maximum is the one the service that owns target groups publishes
/// (`CreateTargetGroupInput$Name`: "A maximum of 32 alphanumeric characters
/// including hyphens are allowed"), read through that service's own constant so
/// this emulator states one bound.
fn target_group_name_too_long(member: &str, name: &str) -> String {
    format!(
        "The target group name {name} specified in {member} exceeds the maximum allowed \
         length of {} characters.",
        elbv2::state::TARGET_GROUP_NAME_MAX_LENGTH
    )
}

/// The refusal ONE target group name earns, given the `loadBalancerInfo` member it
/// was carried in, or `None` when the value is a target group name.
///
/// The LENGTH clause is this service's own ([`target_group_name_too_long`]); every
/// other clause of the grammar — the character set, the hyphen rule, an empty value
/// — is read, and stated, through the service that owns target groups, so the rules
/// live in one place. The clauses are read in the order AWS reports them: the length
/// before the character set.
fn target_group_name_clause(member: &str, name: &str) -> Option<String> {
    if name.chars().count() > elbv2::state::TARGET_GROUP_NAME_MAX_LENGTH {
        return Some(target_group_name_too_long(member, name));
    }
    elbv2::state::check_target_group_name_as(TARGET_GROUP_NAME_SUBJECT, name).err()
}

/// The refusal a deployment group earns for a TARGET GROUP NAME its
/// `loadBalancerInfo` carries that is no target group name at all, or `None` when
/// every name it carries is one.
///
/// A target group's EXISTENCE is not resolved here — a group is stored naming
/// target groups the account may create afterwards — but the NAME is read at the
/// call that gives it, because a value outside Elastic Load Balancing's name
/// grammar can never name one: "This name must be unique per region and cannot be
/// changed after creation. A maximum of 32 alphanumeric characters including
/// hyphens are allowed, but the name must not begin or end with a hyphen"
/// (`CreateTargetGroupInput$Name`).
///
/// The grammar and the CLAUSE a value broke belong to the service that owns target
/// groups, so both are read through the ONE place this emulator states them
/// (`elbv2::state::check_target_group_name_as`, which reports the clauses in the
/// order AWS reports them — the length before the character set), EXCEPT the length
/// clause, which this service words itself and whose recorded sentence names the
/// `loadBalancerInfo` member the rejected value came from
/// ([`target_group_name_too_long`]). What this service supplies for the remaining
/// clauses is the SUBJECT they are stated with ([`TARGET_GROUP_NAME_SUBJECT`]), so
/// the refusal names the value the request gave and the one rule it broke rather
/// than reciting every rule.
///
/// Both members that carry such a name are read: `targetGroupInfoList`, the form
/// an Application or Network Load Balancer's target groups are named in, and the
/// `targetGroups` of each `targetGroupPairInfoList` entry, the pair an Amazon ECS
/// deployment moves traffic between. The first value that is no name is the one
/// answered, in the order the request names them, and the sentence names the member
/// it was carried in.
///
/// An entry carries exactly one thing — "the name of the target group"
/// (`smithy_query(query="shape",shape="TargetGroupInfo")`) — so an entry WITHOUT it
/// names as little as one carrying a blank, and the two are read as the same value:
/// no name at all, refused with the clause Elastic Load Balancing states for a name
/// that is empty. This is the reading [`elb_info_name_refusal`] gives the entries of
/// the other member a load balancer is named by name in, so a deployment group this
/// service holds names every target group it names by name.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored: the refusal is judged from the configuration the group would HAVE,
/// whichever members one request happened to carry.
#[must_use]
pub fn target_group_name_refusal(load_balancer_info: Option<&LoadBalancerInfo>) -> Option<String> {
    let load_balancer_info = load_balancer_info?;
    let named_directly = load_balancer_info
        .target_group_info_list
        .iter()
        .flatten()
        .map(|target_group| (TARGET_GROUP_INFO_LIST_MEMBER, target_group));
    let named_in_a_pair = load_balancer_info
        .target_group_pair_info_list
        .iter()
        .flatten()
        .flat_map(|pair| pair.target_groups.iter().flatten())
        .map(|target_group| (TARGET_GROUP_PAIR_INFO_LIST_MEMBER, target_group));
    named_directly
        .chain(named_in_a_pair)
        .map(|(member, target_group)| (member, target_group.name.as_deref().unwrap_or_default()))
        .find_map(|(member, name)| target_group_name_clause(member, name))
}

#[cfg(test)]
mod tests {
    use super::{
        elb_info_name_refusal, load_balancer_or_target_group_required, load_balancer_refusal,
        ECS_LOAD_BALANCER_INFO_REQUIRED, ELB_INFO_NAME_REQUIRED,
    };
    use crate::ops::types::{
        DeploymentStyle, ELBInfo, LoadBalancerInfo, TargetGroupInfo, TargetGroupPairInfo,
    };
    use crate::state::effective_deployment_style;

    /// The style a request's two members materialise to, which is what the gate
    /// judges.
    fn style(
        deployment_type: Option<&str>,
        deployment_option: Option<&str>,
    ) -> Option<DeploymentStyle> {
        effective_deployment_style(Some(DeploymentStyle {
            deployment_type: deployment_type.map(str::to_string),
            deployment_option: deployment_option.map(str::to_string),
        }))
    }

    /// A `loadBalancerInfo` naming one Classic Load Balancer.
    fn classic() -> LoadBalancerInfo {
        LoadBalancerInfo {
            elb_info_list: Some(vec![ELBInfo {
                name: Some("classic-elb".to_string()),
            }]),
            ..LoadBalancerInfo::default()
        }
    }

    /// A `loadBalancerInfo` naming one target group.
    fn target_group() -> LoadBalancerInfo {
        LoadBalancerInfo {
            target_group_info_list: Some(vec![TargetGroupInfo {
                name: Some("tg-blue".to_string()),
            }]),
            ..LoadBalancerInfo::default()
        }
    }

    /// A `loadBalancerInfo` naming the pair an Amazon ECS deployment moves traffic
    /// between.
    fn pair() -> LoadBalancerInfo {
        LoadBalancerInfo {
            target_group_pair_info_list: Some(vec![TargetGroupPairInfo::default()]),
            ..LoadBalancerInfo::default()
        }
    }

    /// One row: the case, the application's compute platform, the style the request
    /// named, the load balancer configuration it carried, and the sentence the group
    /// is refused with — `None` where it is admissible.
    type Row = (
        &'static str,
        &'static str,
        Option<DeploymentStyle>,
        Option<LoadBalancerInfo>,
        Option<String>,
    );

    /// RULE: a deployment group whose style routes traffic behind a load balancer,
    /// on a platform whose traffic a load balancer moves, must name a load balancer
    /// or a target group; every other combination is left alone, and the platform
    /// decides which sentence the refusal is stated in.
    ///
    /// The platforms are `ComputePlatform`'s own values
    /// (`smithy_query(query="shape",shape="ComputePlatform")`: Server | Lambda |
    /// ECS); the rows differ along the platform, both halves of the style, and the
    /// form the absent load balancer takes (no member, an all-absent one, present
    /// but empty lists) and each form one may be named in.
    #[test]
    fn a_group_routing_traffic_that_names_no_load_balancer_is_refused() {
        let traffic_control = || style(Some("BLUE_GREEN"), Some("WITH_TRAFFIC_CONTROL"));
        let ecs_required = || Some(ECS_LOAD_BALANCER_INFO_REQUIRED.to_string());
        let required = |option: &str| Some(load_balancer_or_target_group_required(option));
        let rows: Vec<Row> = vec![
            (
                "an ECS group routing traffic with no loadBalancerInfo",
                "ECS",
                traffic_control(),
                None,
                ecs_required(),
            ),
            (
                "an ECS group routing traffic with an all-empty loadBalancerInfo",
                "ECS",
                traffic_control(),
                Some(LoadBalancerInfo::default()),
                ecs_required(),
            ),
            (
                "an ECS group routing traffic whose lists are present but empty",
                "ECS",
                traffic_control(),
                Some(LoadBalancerInfo {
                    elb_info_list: Some(Vec::new()),
                    target_group_info_list: Some(Vec::new()),
                    target_group_pair_info_list: Some(Vec::new()),
                }),
                ecs_required(),
            ),
            (
                "an ECS group routing traffic, in-place, with no loadBalancerInfo",
                "ECS",
                style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
                None,
                ecs_required(),
            ),
            (
                "an ECS group naming the target group pair",
                "ECS",
                traffic_control(),
                Some(pair()),
                None,
            ),
            (
                "an ECS group naming a target group",
                "ECS",
                traffic_control(),
                Some(target_group()),
                None,
            ),
            (
                "an ECS group naming a Classic Load Balancer",
                "ECS",
                traffic_control(),
                Some(classic()),
                None,
            ),
            (
                "an ECS group that routes no traffic behind a load balancer",
                "ECS",
                style(Some("BLUE_GREEN"), Some("WITHOUT_TRAFFIC_CONTROL")),
                None,
                None,
            ),
            (
                "an ECS group whose request named no style at all",
                "ECS",
                effective_deployment_style(None),
                None,
                None,
            ),
            (
                "a Server group routing traffic with no loadBalancerInfo",
                "Server",
                traffic_control(),
                None,
                required("WITH_TRAFFIC_CONTROL"),
            ),
            (
                "a Server group routing traffic, in-place, with no loadBalancerInfo",
                "Server",
                style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
                None,
                required("WITH_TRAFFIC_CONTROL"),
            ),
            (
                "a Server group routing traffic whose lists are present but empty",
                "Server",
                traffic_control(),
                Some(LoadBalancerInfo {
                    elb_info_list: Some(Vec::new()),
                    target_group_info_list: Some(Vec::new()),
                    target_group_pair_info_list: Some(Vec::new()),
                }),
                required("WITH_TRAFFIC_CONTROL"),
            ),
            (
                "a Server group routing traffic behind a Classic Load Balancer",
                "Server",
                traffic_control(),
                Some(classic()),
                None,
            ),
            (
                "a Server group routing traffic to a target group",
                "Server",
                traffic_control(),
                Some(target_group()),
                None,
            ),
            (
                "a Server group that routes no traffic behind a load balancer",
                "Server",
                style(Some("IN_PLACE"), Some("WITHOUT_TRAFFIC_CONTROL")),
                None,
                None,
            ),
            (
                "a Server group whose request named no style at all",
                "Server",
                effective_deployment_style(None),
                None,
                None,
            ),
            (
                "a Server group holding no style",
                "Server",
                None,
                None,
                None,
            ),
            (
                // A Lambda deployment shifts traffic on a function alias, so it
                // reaches no load balancer to name.
                "a Lambda group routing traffic with no loadBalancerInfo",
                "Lambda",
                traffic_control(),
                None,
                None,
            ),
            (
                "a Lambda group routing traffic, in-place, with no loadBalancerInfo",
                "Lambda",
                style(Some("IN_PLACE"), Some("WITH_TRAFFIC_CONTROL")),
                None,
                None,
            ),
        ];

        for (case, compute_platform, deployment_style, load_balancer_info, expected) in rows {
            let answered = load_balancer_refusal(
                compute_platform,
                deployment_style.as_ref(),
                load_balancer_info.as_ref(),
            );
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: an `elbInfoList` entry that carries no Classic Load Balancer name names
    /// no load balancer, so a deployment group may not be written with one; a list
    /// whose every entry carries a name, a list with no entry, and a specification
    /// that names its load balancer in one of the other two forms are left alone.
    ///
    /// Rows differ along the form the missing name takes (an absent member, the empty
    /// string, whitespace), where in the list the nameless entry sits, how many
    /// entries the list carries, and which of the three forms the specification uses.
    #[test]
    fn an_elb_info_entry_that_carries_no_name_is_refused() {
        /// An `elbInfoList` of the names given, `None` standing for an entry whose
        /// member is absent.
        fn elbs(names: &[Option<&str>]) -> LoadBalancerInfo {
            LoadBalancerInfo {
                elb_info_list: Some(
                    names
                        .iter()
                        .map(|name| ELBInfo {
                            name: name.map(str::to_string),
                        })
                        .collect(),
                ),
                ..LoadBalancerInfo::default()
            }
        }

        // (case, the specification the group would be stored with, whether it is
        // refused)
        let rows: Vec<(&str, Option<LoadBalancerInfo>, bool)> = vec![
            ("one entry whose name member is absent", Some(elbs(&[None])), true),
            (
                "one entry whose name is the empty string",
                Some(elbs(&[Some("")])),
                true,
            ),
            (
                "one entry whose name is whitespace",
                Some(elbs(&[Some("   ")])),
                true,
            ),
            (
                "a list of nameless entries",
                Some(elbs(&[None, Some(""), Some(" ")])),
                true,
            ),
            (
                "a nameless entry behind two named ones",
                Some(elbs(&[Some("classic-a"), Some("classic-b"), None])),
                true,
            ),
            (
                "a nameless entry ahead of a named one",
                Some(elbs(&[None, Some("classic-a")])),
                true,
            ),
            (
                // A nameless entry beside the other forms is still a nameless entry.
                "a nameless entry beside a named target group",
                Some(LoadBalancerInfo {
                    elb_info_list: Some(vec![ELBInfo { name: None }]),
                    target_group_info_list: target_group().target_group_info_list,
                    ..LoadBalancerInfo::default()
                }),
                true,
            ),
            ("one named Classic Load Balancer", Some(classic()), false),
            (
                "several named Classic Load Balancers",
                Some(elbs(&[Some("classic-a"), Some("classic-b")])),
                false,
            ),
            (
                "an elbInfoList with no entry to read",
                Some(elbs(&[])),
                false,
            ),
            (
                "a named target group instead of a Classic Load Balancer",
                Some(target_group()),
                false,
            ),
            (
                "the target group pair an Amazon ECS deployment moves traffic between",
                Some(pair()),
                false,
            ),
            (
                "a specification whose every list is absent",
                Some(LoadBalancerInfo::default()),
                false,
            ),
            ("no loadBalancerInfo at all", None, false),
        ];

        for (case, load_balancer_info, refused) in rows {
            let answered = elb_info_name_refusal(load_balancer_info.as_ref());
            let expected = refused.then_some(ELB_INFO_NAME_REQUIRED);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
