// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-codedeploy-codedeploy-20141006` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// The machinery the pre-dispatch layers below share: reading a request the
/// framework's validating walk would refuse, and answering it with one of this
/// service's own modelled errors instead.
pub mod precedence;

/// What a deployment group's create and update answer BEFORE a refusal of the
/// request body: the service role the group is to run as. The framework's walk
/// refuses a modelled constraint before any handler runs, so this is the one seam
/// where that order can be kept.
pub mod role_precedence;

/// What a request addressed to an application answers before a refusal of another
/// member's maximum length: the application itself.
pub mod application_precedence;

/// What a request whose body states a value outside an enumerated member's value
/// set answers where the refusal seam below cannot word it: the sentence naming the
/// deployment group's own compute platform, and the error that carries no sentence
/// at all.
pub mod enum_refusal_precedence;

/// Whether IAM lets the principal that signed a request perform the action it asked
/// for, on the resource it addressed: who the caller is, what the account's IAM
/// records say it may do, and the sentence a refusal is worded with.
pub mod caller_authorization;

/// The `mod` lines of this crate's HAND-WRITTEN type modules, which a model
/// update must not be able to drop. See `src/ops/types_local/mod.rs`.
#[path = "ops/types_local/mod.rs"]
pub mod types_local;

/// The answer for a member the request did not give: the modelled error's code,
/// and the fixed sentence that error carries.
type AbsentAnswer = Option<(&'static str, &'static str)>;

/// The modelled error's code for a value that is present but not one the service
/// accepts, with the sentence that error carries for it.
///
/// `None` in the sentence position keeps the clause the framework built from the
/// request, which names the member and the constraint it failed. `Some(builder)`
/// is for a member whose error states the offending VALUE in the service's own
/// sentence instead; the builder is handed that value.
type InvalidAnswer = Option<(&'static str, Option<fn(&str) -> String>)>;

/// The `InvalidRegistrationStatusException` sentence: the registration status
/// the request asked to filter on, which is the one thing the caller has to
/// change, stated as the error's own sentence rather than as the constraint
/// validator's generic echo. The statuses that exist are the members of
/// `RegistrationStatus` (the generated
/// `crate::ops::types::REGISTRATION_STATUS_VALUES`).
fn invalid_registration_status(value: &str) -> String {
    format!("Registration status {value} is not valid.")
}

/// The sentence an error that states NONE of its own carries: the empty one.
///
/// An `Invalid…Exception` usually keeps the clause the framework built from the
/// request (see [`REFUSAL_CODES`]), but one CodeDeploy answers with the error
/// SHAPE alone — the code a client branches on and no prose beside it — carries no
/// sentence at all, and a clause about a member path is not the service's wording
/// for it. The refused value is handed in and deliberately not quoted back.
fn no_sentence(_value: &str) -> String {
    String::new()
}

/// The `InvalidAutoScalingGroupProcessToSuspendException` sentence: the process
/// name the request asked CodeDeploy to suspend, stated as the error's own
/// sentence — which tells a process a deployment may not suspend apart from a name
/// that is no Auto Scaling process at all — rather than as the constraint
/// validator's generic echo. The rule and both sentences live in
/// [`crate::state::auto_scaling_processes`], so every operation taking the member
/// words the refusal identically.
fn invalid_auto_scaling_process(value: &str) -> String {
    crate::state::auto_scaling_processes::unsuspendable_process_message(value)
}

/// The `InvalidDeployedStateFilterException` sentence: the value the request
/// asked a revision listing to filter on, stated as the error's own sentence
/// rather than as the constraint validator's generic echo of the member path and
/// the value set. The rule and the sentence live in
/// [`crate::state::invalid_deployed_state_filter_message`].
fn invalid_deployed_state_filter(value: &str) -> String {
    crate::state::invalid_deployed_state_filter_message(value)
}

/// The `InvalidSortByException` sentence: the column the request asked a revision
/// listing to sort on, as the error's own sentence. See
/// [`crate::state::invalid_sort_by_message`].
fn invalid_sort_by(value: &str) -> String {
    crate::state::invalid_sort_by_message(value)
}

/// The `InvalidSortOrderException` sentence: the order the request asked for, as
/// the error's own sentence. See [`crate::state::invalid_sort_order_message`].
fn invalid_sort_order(value: &str) -> String {
    crate::state::invalid_sort_order_message(value)
}

/// What CodeDeploy answers for a refused input member: the modelled error for an
/// ABSENT (or empty) value — with the fixed sentence that error carries — and
/// the modelled error for a value that is present but not one the service
/// accepts. `None` in either position means this service models no such error
/// for that member, so the framework's default wording stands for that case.
///
/// A `…RequiredException` means "you did not give me this", which is a fact
/// about the REQUEST AS A WHOLE and not about the shape of a value, so its
/// message is the error's own sentence (held beside the rest of this service's
/// client-error wording in [`crate::state`]) and never the constraint
/// validator's "Value '' at '<member>' failed to satisfy constraint …" clause.
/// An `Invalid…Exception` IS about the value, so it keeps the clause the
/// framework built from the request: that clause names the member and the
/// constraint it failed, which is what the caller has to fix — except where the
/// error states a sentence of its own for the particular constraint that failed,
/// which is what [`invalid_sentence`] answers.
///
/// Every error here is a shape this service's model declares for the operations
/// carrying that member — see the crate root's `OPERATIONS.md`, which lists each
/// operation's errors.
const REFUSAL_CODES: &[(&str, AbsentAnswer, InvalidAnswer)] = &[
    (
        "applicationName",
        Some((
            "ApplicationNameRequiredException",
            crate::state::APPLICATION_NAME_MISSING,
        )),
        Some(("InvalidApplicationNameException", None)),
    ),
    (
        "applicationNames",
        Some((
            "ApplicationNameRequiredException",
            crate::state::APPLICATION_NAME_MISSING,
        )),
        Some(("InvalidApplicationNameException", None)),
    ),
    // `UpdateApplication`'s rename target: an `ApplicationName` like the others,
    // and that operation models the same pair of codes for it.
    (
        "newApplicationName",
        Some((
            "ApplicationNameRequiredException",
            crate::state::APPLICATION_NAME_MISSING,
        )),
        Some(("InvalidApplicationNameException", None)),
    ),
    (
        "deploymentGroupName",
        Some((
            "DeploymentGroupNameRequiredException",
            crate::state::DEPLOYMENT_GROUP_NAME_MISSING,
        )),
        Some(("InvalidDeploymentGroupNameException", None)),
    ),
    // The BATCH reader's list of names (`BatchGetDeploymentGroups`): the same
    // error shape about a different thing — a list naming no group at all — so
    // it states the minimum the list has to carry, as `revisions` and
    // `deploymentIds` do.
    (
        "deploymentGroupNames",
        Some((
            "DeploymentGroupNameRequiredException",
            crate::state::AT_LEAST_ONE_DEPLOYMENT_GROUP_NAME_MISSING,
        )),
        Some(("InvalidDeploymentGroupNameException", None)),
    ),
    // `UpdateDeploymentGroup`'s two group names: the one that identifies the
    // group and the rename target. Both carry a `DeploymentGroupName`
    // (`smithy_query(query="operation",operation="UpdateDeploymentGroup")`), and
    // that operation models the same pair of codes for them as the
    // single-resource member above.
    (
        "currentDeploymentGroupName",
        Some((
            "DeploymentGroupNameRequiredException",
            crate::state::DEPLOYMENT_GROUP_NAME_MISSING,
        )),
        Some(("InvalidDeploymentGroupNameException", None)),
    ),
    (
        "newDeploymentGroupName",
        Some((
            "DeploymentGroupNameRequiredException",
            crate::state::DEPLOYMENT_GROUP_NAME_MISSING,
        )),
        Some(("InvalidDeploymentGroupNameException", None)),
    ),
    (
        "deploymentConfigName",
        Some((
            "DeploymentConfigNameRequiredException",
            crate::state::DEPLOYMENT_CONFIG_NAME_MISSING,
        )),
        Some(("InvalidDeploymentConfigNameException", None)),
    ),
    (
        "deploymentId",
        Some((
            "DeploymentIdRequiredException",
            crate::state::DEPLOYMENT_ID_MISSING,
        )),
        Some(("InvalidDeploymentIdException", None)),
    ),
    // See `deploymentGroupNames`: the batch reader's list of ids
    // (`BatchGetDeployments`) has its own sentence.
    (
        "deploymentIds",
        Some((
            "DeploymentIdRequiredException",
            crate::state::AT_LEAST_ONE_DEPLOYMENT_ID_MISSING,
        )),
        Some(("InvalidDeploymentIdException", None)),
    ),
    (
        "instanceName",
        Some((
            "InstanceNameRequiredException",
            crate::state::INSTANCE_NAME_MISSING,
        )),
        Some(("InvalidInstanceNameException", None)),
    ),
    (
        "instanceNames",
        Some((
            "InstanceNameRequiredException",
            crate::state::INSTANCE_NAME_MISSING,
        )),
        Some(("InvalidInstanceNameException", None)),
    ),
    (
        "instanceId",
        Some((
            "InstanceIdRequiredException",
            crate::state::INSTANCE_ID_MISSING,
        )),
        None,
    ),
    (
        "instanceIds",
        Some((
            "InstanceIdRequiredException",
            crate::state::INSTANCE_ID_MISSING,
        )),
        None,
    ),
    (
        "targetId",
        Some((
            "DeploymentTargetIdRequiredException",
            crate::state::DEPLOYMENT_TARGET_ID_MISSING,
        )),
        Some(("InvalidDeploymentTargetIdException", None)),
    ),
    (
        "targetIds",
        Some((
            "DeploymentTargetIdRequiredException",
            crate::state::DEPLOYMENT_TARGET_ID_MISSING,
        )),
        Some(("InvalidDeploymentTargetIdException", None)),
    ),
    (
        "serviceRoleArn",
        Some(("RoleRequiredException", crate::state::ROLE_MISSING)),
        Some(("InvalidRoleException", None)),
    ),
    (
        // The framework reports a violated member by its lowerCamel name, even
        // where the model spells it capitalised (`ResourceArn` on TagResource /
        // UntagResource / ListTagsForResource).
        "resourceArn",
        Some((
            "ResourceArnRequiredException",
            crate::state::RESOURCE_ARN_MISSING,
        )),
        Some(("InvalidArnException", None)),
    ),
    (
        "revision",
        Some((
            "RevisionRequiredException",
            crate::state::REVISION_LOCATION_MISSING,
        )),
        Some(("InvalidRevisionException", None)),
    ),
    // The tag members of the tagging operations: `tags` on `TagResource` (the
    // framework reports the model's capitalised `Tags` as `tags`, as it does
    // `ResourceArn` above) and on the two on-premises tag operations, and
    // `tagKeys` on `UntagResource`. A request that carries no such member names
    // no tag at all, which is `TagRequiredException`; a member the request DOES
    // carry is a list of tag changes the handler applies, empty included, so it
    // never arrives here. `tags` is OPTIONAL on `CreateApplication` and
    // `CreateDeploymentGroup`, so its absence is no refusal there.
    (
        "tags",
        Some(("TagRequiredException", crate::state::TAG_MISSING)),
        None,
    ),
    (
        "tagKeys",
        Some(("TagRequiredException", crate::state::TAG_MISSING)),
        None,
    ),
    // The ON-PREMISES tag selectors a deployment group carries, in both forms the
    // selector takes: the flat filter list and the grouped tag set
    // (`crate::state::instance_selection`). A filter under either of them is a
    // `TagFilter` whose `Type` is a modelled value set
    // (`smithy_query(query="shape",shape="TagFilterType")`: KEY_ONLY | VALUE_ONLY |
    // KEY_AND_VALUE), and a filter outside it is a tag CodeDeploy cannot read —
    // which is exactly what `InvalidTagException` states ("The tag was specified in
    // an invalid format"), the error these operations already answer a filter list
    // past its maximum with. The error carries no sentence of its own for it
    // ([`no_sentence`]), so the code is the whole answer. A member the request did
    // not give names no selector and is no refusal: both are optional.
    (
        "onPremisesInstanceTagFilters",
        None,
        Some(("InvalidTagException", Some(no_sentence))),
    ),
    (
        "onPremisesTagSet",
        None,
        Some(("InvalidTagException", Some(no_sentence))),
    ),
    (
        "revisions",
        Some((
            "RevisionRequiredException",
            crate::state::AT_LEAST_ONE_REVISION_MISSING,
        )),
        Some(("InvalidRevisionException", None)),
    ),
    (
        "deploymentStyle",
        None,
        Some(("InvalidDeploymentStyleException", None)),
    ),
    // Value-set members: a refusal can only ever be "not one of the values".
    (
        "computePlatform",
        None,
        Some(("InvalidComputePlatformException", None)),
    ),
    (
        "fileExistsBehavior",
        None,
        Some(("InvalidFileExistsBehaviorException", None)),
    ),
    (
        "includeOnlyStatuses",
        None,
        Some(("InvalidDeploymentStatusException", None)),
    ),
    (
        "registrationStatus",
        None,
        Some((
            "InvalidRegistrationStatusException",
            Some(invalid_registration_status),
        )),
    ),
    ("tagFilters", None, Some(("InvalidTagFilterException", None))),
    (
        "deploymentWaitType",
        None,
        Some(("InvalidDeploymentWaitTypeException", None)),
    ),
    (
        // The result a validation function reports for a lifecycle event hook. A
        // value outside `LifecycleEventStatus` is answered ahead of this table,
        // from [`crate::state::enum_member_refusals`], which words it as CodeDeploy
        // words it; this entry carries the code for every other way the value can
        // be refused.
        "status",
        None,
        Some(("InvalidLifecycleEventHookExecutionStatusException", None)),
    ),
    (
        "sortBy",
        None,
        Some(("InvalidSortByException", Some(invalid_sort_by))),
    ),
    (
        "sortOrder",
        None,
        Some(("InvalidSortOrderException", Some(invalid_sort_order))),
    ),
    (
        "deployed",
        None,
        Some((
            "InvalidDeployedStateFilterException",
            Some(invalid_deployed_state_filter),
        )),
    ),
    (
        "instanceStatusFilter",
        None,
        Some(("InvalidInstanceStatusException", None)),
    ),
    (
        "instanceTypeFilter",
        None,
        Some(("InvalidInstanceTypeException", None)),
    ),
    (
        // The framework reports a violated member by the ROOT segment of its
        // path, and `EC2DeploymentOptions` carries exactly one member — the
        // `autoScalingGroupProcessesToSuspend` list, whose entries are the
        // modelled process names — so a refusal under this member is a refusal of
        // one of those names, and CodeDeploy answers it with its own error and its
        // own sentence about that name.
        "ec2DeploymentOptions",
        None,
        Some((
            "InvalidAutoScalingGroupProcessToSuspendException",
            Some(invalid_auto_scaling_process),
        )),
    ),
    // `targetFilters` is a map whose KEY is the enumerated filter name, and the
    // framework captures no key constraints, so such a value is not refused at the
    // boundary at all and there is nothing here to word.
];

/// Every member of this service that carries an APPLICATION NAME: the three
/// listed in [`REFUSAL_CODES`], all refused with
/// `InvalidApplicationNameException`. The sentences
/// [`invalid_sentence`] states for them are about the KIND of name, not about
/// the member, so none of them depends on which operation was called.
const APPLICATION_NAME_MEMBERS: &[&str] =
    &["applicationName", "applicationNames", "newApplicationName"];

/// Every member of this service that carries a DEPLOYMENT GROUP NAME and is
/// answered from [`REFUSAL_CODES`]: the single-resource member, the batch
/// reader's list, and the update's current name and rename target, all refused
/// with `InvalidDeploymentGroupNameException`. As
/// with [`APPLICATION_NAME_MEMBERS`], the sentences [`invalid_sentence`] states
/// for them are about the KIND of name rather than about the member, so none of
/// them depends on which operation was called.
const DEPLOYMENT_GROUP_NAME_MEMBERS: &[&str] = &[
    "deploymentGroupName",
    "deploymentGroupNames",
    "currentDeploymentGroupName",
    "newDeploymentGroupName",
];

/// Every member of this service that carries a DEPLOYMENT CONFIGURATION NAME,
/// refused with `InvalidDeploymentConfigNameException`. As with the two kinds of
/// name above, the sentence [`invalid_sentence`] states for it is about the KIND
/// of name rather than about the member or the operation.
const DEPLOYMENT_CONFIG_NAME_MEMBERS: &[&str] = &["deploymentConfigName"];

/// The member of this service whose value is a DEPLOYMENT STYLE: a structure
/// whose two members each carry an enumerated value
/// (`smithy_query(query="shape",shape="DeploymentStyle")`). A value outside
/// either member's value set is a style CodeDeploy cannot run, which is what
/// `InvalidDeploymentStyleException` states.
const DEPLOYMENT_STYLE_MEMBER: &str = "deploymentStyle";

/// The `InvalidDeploymentStyleException` sentence for a style member whose value
/// is outside its modelled value set: the member named in prose, then the values
/// that member admits.
///
/// Both parts are DERIVED — the member from the violated path, the values from
/// the constraint the value failed — so the sentence cannot name a member or a
/// value the model does not, and the member the style stated is not echoed back.
fn invalid_deployment_style(path: &str, allowed: &[String]) -> String {
    let member = path.split('.').next_back().unwrap_or(path);
    format!("{} can only be {}", prose_member(member), allowed.join(" or "))
}

/// A lowerCamel member name as a sentence names it: the first letter
/// capitalised, and every later word of the name separated by a space
/// (`deploymentType` -> "Deployment type").
fn prose_member(member: &str) -> String {
    let mut prose = String::with_capacity(member.len() + 1);
    for (index, character) in member.chars().enumerate() {
        match character {
            upper if upper.is_uppercase() && index > 0 => {
                prose.push(' ');
                prose.extend(upper.to_lowercase());
            }
            first if index == 0 => prose.extend(first.to_uppercase()),
            other => prose.push(other),
        }
    }
    prose
}

/// The sentence a member's `Invalid…Exception` owns for the particular
/// constraint the value failed, or `None` to keep the clause the framework built
/// from the request.
///
/// A constraint failure is a different FACT per constraint: a value outside a
/// name's character set and one past its maximum length are two refusals, and
/// CodeDeploy answers each with its own sentence — about the character set, and
/// about the limit — rather than echoing the value and the constraint
/// expression. A constraint no sentence is written for here keeps that clause,
/// which names the member and what it failed.
fn invalid_sentence(path: &str, kind: &ViolationKind) -> Option<String> {
    let member = path.split('.').next()?;
    let application_name = APPLICATION_NAME_MEMBERS.contains(&member);
    let deployment_group_name = DEPLOYMENT_GROUP_NAME_MEMBERS.contains(&member);
    let deployment_config_name = DEPLOYMENT_CONFIG_NAME_MEMBERS.contains(&member);
    match kind {
        ViolationKind::Pattern(_) if application_name => {
            Some(crate::state::APPLICATION_NAME_INVALID_CHARACTERS.to_string())
        }
        ViolationKind::Pattern(_) if deployment_group_name => {
            Some(crate::state::DEPLOYMENT_GROUP_NAME_INVALID_CHARACTERS.to_string())
        }
        ViolationKind::Pattern(_) if deployment_config_name => {
            Some(crate::state::DEPLOYMENT_CONFIG_NAME_INVALID_CHARACTERS.to_string())
        }
        ViolationKind::MaxLength(max) if application_name => {
            Some(crate::state::application_name_too_long_message(*max))
        }
        ViolationKind::MaxLength(max) if deployment_group_name => {
            Some(crate::state::deployment_group_name_too_long_message(*max))
        }
        ViolationKind::MaxLength(max) if deployment_config_name => {
            Some(crate::state::deployment_config_name_too_long_message(*max))
        }
        ViolationKind::EnumValue(allowed) if member == DEPLOYMENT_STYLE_MEMBER => {
            Some(invalid_deployment_style(path, allowed))
        }
        _ => None,
    }
}

/// What this service answers for ONE refused member: the code a client branches
/// on, and the sentence to state it with.
struct RefusalAnswer {
    /// The modelled error shape's name.
    code: &'static str,
    /// The sentence that error owns for this refusal. `None` keeps the clause
    /// the framework built from the request, which is the right answer for a
    /// value that is present and unacceptable where the error states no sentence
    /// of its own.
    sentence: Option<String>,
}

/// The error [`EmulatedService::override_refusal`] answers for `member` failing
/// `kind`.
///
/// A member absent from the request and one sent empty are the SAME refusal to
/// CodeDeploy — both mean "you did not give me this name" — so a `@length`
/// minimum failure maps to the member's `…RequiredException` alongside an absent
/// one; every other constraint failure means the value itself is not one the
/// service accepts.
///
/// A value outside an ENUMERATED member's value set is answered ahead of the table
/// below, from [`crate::state::enum_member_refusals`]: that refusal is about a
/// member of a VALUE SET rather than about a member of the input, so it is read from
/// the whole path the value sat at rather than from the input member it descended
/// from.
fn refusal_answer(violation: &Violation) -> Option<RefusalAnswer> {
    // A value outside an ENUMERATED member's value set is answered by the member's
    // own domain error, worded as that error words it: the rule and every sentence
    // live in [`crate::state::enum_member_refusals`], so each is written once for
    // every operation that carries the member. A member that module names no error
    // for falls through to the table below.
    if let ViolationKind::EnumValue(_) = violation.kind {
        if let Some(refusal) = crate::state::enum_member_refusals::enum_member_refusal(
            &violation.path,
            violation.value.as_deref(),
        ) {
            return Some(RefusalAnswer {
                code: refusal.code,
                sentence: refusal.sentence,
            });
        }
    }
    // The path is rooted at the top-level input member and descends from there
    // (`includeOnlyStatuses.1.member`), so the root segment is the member the
    // caller sent.
    let member = violation.path.split('.').next()?;
    let absent = matches!(
        violation.kind,
        ViolationKind::MissingRequiredMember | ViolationKind::MinLength(_)
    );
    let (_, for_absent, for_invalid) = REFUSAL_CODES
        .iter()
        .find(|(name, _, _)| *name == member)?;
    if absent {
        let (code, sentence) = (*for_absent)?;
        return Some(RefusalAnswer {
            code,
            sentence: Some(sentence.to_string()),
        });
    }
    let (code, sentence) = (*for_invalid)?;
    // The error's own sentence for the constraint this value failed, where it
    // has one.
    if let Some(owned) = invalid_sentence(&violation.path, &violation.kind) {
        return Some(RefusalAnswer {
            code,
            sentence: Some(owned),
        });
    }
    Some(RefusalAnswer {
        code,
        // A sentence built from the value is only available where the request
        // carried one; an absent value cannot be named, so that case keeps the
        // framework's clause.
        sentence: sentence.zip(violation.value.as_deref()).map(|(build, value)| build(value)),
    })
}

/// The `com-amazonaws-codedeploy-codedeploy-20141006` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The role-precedence layer, held so [`Service::override_operation`] can hand
    /// the router a borrow of it.
    role_precedence: role_precedence::RolePrecedence<Eng>,
    /// The application-precedence layer, held for the same reason.
    application_precedence: application_precedence::ApplicationPrecedence<Eng>,
    /// The enum-refusal layer, held for the same reason.
    enum_refusal_precedence: enum_refusal_precedence::EnumRefusalPrecedence<Eng>,
}

impl<Eng: Send + Sync + 'static> EmulatedService<Eng> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            role_precedence: role_precedence::RolePrecedence::new(Arc::clone(&engine)),
            application_precedence: application_precedence::ApplicationPrecedence::new(Arc::clone(
                &engine,
            )),
            enum_refusal_precedence: enum_refusal_precedence::EnumRefusalPrecedence::new(engine),
        }
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // Return `Some(op)` to serve a request the model's routing key cannot name
        // correctly; `None` (the default) lets the generated routing table resolve
        // it. `req` is the whole request, so a decision that depends on the body —
        // the `Action` form field on a query protocol, say — is reachable here.
        //
        // EDITED HERE, because the decision needs the OPERATION, which only this
        // seam knows: a request whose body the framework's validating walk would
        // refuse, sent to an operation that judges the service role a deployment
        // group is to run as BEFORE it judges the body. The walk runs before any
        // handler does, so without this seam the member refusal pre-empts the
        // modelled `InvalidRoleException`. See [`role_precedence`], which claims
        // nothing else; every other request keeps the generated routing table as
        // its only source.
        //
        // The protocol is the one THIS request arrived in: the model declares
        // more than one wire format for this service, so the codec that names the
        // operation and reads the body is selected per request and never the
        // first-declared one.
        let wire = self.entry.wire_protocol(req);
        let protocol = wire.protocol();
        let key = protocol.routing_key(req).ok()?;
        if self.role_precedence.has_a_question(key, protocol, req) {
            return Some(&self.role_precedence as &dyn ErasedOperation);
        }
        // The role is judged BEFORE the application only where the role's own VALUE
        // is at fault, which is what the layer above answers; everything else the
        // request names ahead of the body — the application it is addressed to —
        // is answered here. A request neither layer has a question about keeps the
        // generated routing table as its only source.
        if self.application_precedence.has_a_question(key, protocol, req) {
            return Some(&self.application_precedence as &dyn ErasedOperation);
        }
        // Last of the three, because everything above is answered AHEAD of the
        // body's own members: this layer only words two members' refusals, one in
        // the sentence that names the compute platform of the deployment group the
        // request is about — a platform no member of the request carries — and one
        // in a modelled error that carries no sentence at all, which the refusal
        // seam below cannot render.
        if self
            .enum_refusal_precedence
            .has_a_question(key, protocol, req)
        {
            return Some(&self.enum_refusal_precedence as &dyn ErasedOperation);
        }
        None
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // CodeDeploy does NOT answer a generic `ValidationException` for an input it
        // will not accept: every name and id member has its own pair of modelled
        // error shapes — one for "you did not give me this", one for "what you gave
        // me is not a valid one" — and a client branches on those codes. The
        // framework refuses a modelled constraint before any handler runs, so this
        // seam is the only place those codes can be chosen. A member the table does
        // not name keeps the framework's default wording.
        let Refusal::Invalid(violations) = refusal else {
            return None;
        };
        // The first refused member, which is the one the service names.
        let violation = violations.first()?;
        let answer = refusal_answer(violation)?;
        Some(Refused {
            code: answer.code.to_string(),
            // An error that owns a sentence for this refusal states it; anything
            // else keeps the clause the framework built from the request, which
            // names the member and the constraint it failed.
            message: answer.sentence.unwrap_or_else(|| violation.message()),
        })
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
