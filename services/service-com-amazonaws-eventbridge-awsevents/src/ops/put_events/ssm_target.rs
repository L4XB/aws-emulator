// SPDX-License-Identifier: CC0-1.0

//! The two AWS Systems Manager targets a rule delivers to, and the call each delivery makes.
//!
//! Systems Manager is the one service EventBridge addresses TWO kinds of resource of, and the
//! two are invoked by different API calls — "to invoke a command on multiple EC2 instances
//! with one rule, you can use the `RunCommandParameters` field" (`PutTargets`), while a
//! runbook target starts an Automation execution of it — so the resource type of the target's
//! ARN is what says which call a handover makes:
//!
//! * `document/<name>` is a COMMAND document: the delivery sends that command to the nodes the
//!   target's `RunCommandParameters` describe (`ssm:SendCommand`), which is the one member
//!   `PutTargets` requires of such a target ("contains the criteria (either `InstanceIds` or a
//!   tag) used to specify which EC2 instances are to be sent the command");
//! * `automation-definition/<name>` — optionally with the `:<version>` an automation
//!   definition's ARN carries — is a RUNBOOK: the delivery starts one execution of it
//!   (`ssm:StartAutomationExecution`).
//!
//! WHAT the command or the execution runs with is what the TARGET receives: a target that
//! reshapes the event ("Input: valid JSON text passed to the target", an `InputPath` or an
//! `InputTransformer`) is how a client states the document's parameters, and both calls take
//! them in the one shape Systems Manager states a document's parameters in — a mapping of a
//! parameter's name to the list of values it runs with. A body that is not such a mapping
//! states no parameter: the event envelope is an event, not a parameter document, so such a
//! delivery runs the document with the defaults the document itself declares and the document
//! decides whether that is enough.
//!
//! Split out of the parent for length, the way the ECS task target is: it is a self-contained
//! concern, and nothing of the dispatch passes depends on how it makes its call.

use ::std::collections::HashMap;

use super::*;

/// The ARN namespace of AWS Systems Manager, whose documents a rule runs.
pub(super) const SSM_ARN_NAMESPACE: &str = "ssm";

/// The resource type a Systems Manager COMMAND document's ARN names.
pub(super) const DOCUMENT_RESOURCE_TYPE: &str = "document";

/// The resource type a Systems Manager AUTOMATION DEFINITION's ARN names.
pub(super) const AUTOMATION_DEFINITION_RESOURCE_TYPE: &str = "automation-definition";

/// The action a Run Command document target's delivery performs, which the target's role has
/// to be allowed to do ("Actions defined by AWS Systems Manager", IAM Service Authorization
/// Reference).
pub(super) const SEND_COMMAND_ACTION: &str = "ssm:SendCommand";

/// The action an automation-definition target's delivery performs.
pub(super) const START_AUTOMATION_EXECUTION_ACTION: &str = "ssm:StartAutomationExecution";

/// The name of the document the ARN `arn` names, when it names one of `resource_type` — and
/// the version named after it, for the `<name>:<version>` form an automation definition's ARN
/// carries.
///
/// `None` when the ARN names another resource type or carries no name at all: a target naming
/// no document addresses nothing this service could run.
pub(super) fn named_document<'a>(
    arn: &'a str,
    resource_type: &str,
) -> Option<(&'a str, Option<&'a str>)> {
    let named = ::service_common::arn::resource_id_of_type(arn, resource_type)?;
    // A document name carries no separator of its own, so a resource field with a further
    // `/` in it addresses something else; the `:` is the version separator.
    if named.is_empty() || named.contains('/') {
        return None;
    }
    let (name, version) = match named.split_once(':') {
        Some((name, version)) => (name, Some(version)),
        None => (named, None),
    };
    (!name.is_empty() && version.is_none_or(|version| !version.is_empty()))
        .then_some((name, version))
}

/// The version an automation definition's ARN names when the call runs the DEFAULT version of
/// the runbook: "you can specify `$DEFAULT`, `$LATEST`, or a specific version number"
/// (`StartAutomationExecutionRequest$DocumentVersion`), and the default is what a call that
/// names no version runs.
pub(super) const DEFAULT_DOCUMENT_VERSION: &str = "$DEFAULT";

/// The RESOURCE a delivery to the COMMAND document target of `handover` performs its
/// `ssm:SendCommand` on: the document the target names, without the version its ARN may pin.
///
/// Systems Manager publishes that action's resource as the document alone
/// (`arn:<partition>:ssm:<region>:<account>:document/<DocumentName>`, IAM Service
/// Authorization Reference), and a version a target pins travels in the call's own
/// `DocumentVersion` member — so a grant written over the document covers the delivery whether
/// or not the target pinned a version.
///
/// Answered as a slice of the target's own ARN, so nothing is composed here: a target naming
/// no document at all is handed to the decision exactly as it was written.
pub(super) fn command_document_resource<'a>(handover: &Handover<'a>) -> &'a str {
    let arn = handover.target.arn.as_str();
    match named_document(arn, DOCUMENT_RESOURCE_TYPE) {
        Some((_, Some(version))) => arn.strip_suffix(&format!(":{version}")).unwrap_or(arn),
        _ => arn,
    }
}

/// The RESOURCE a delivery to the AUTOMATION DEFINITION target of `handover` performs its
/// `ssm:StartAutomationExecution` on: the definition the target names AND the version this
/// start runs.
///
/// Systems Manager publishes that action's resource WITH the version
/// (`arn:<partition>:ssm:<region>:<account>:automation-definition/<name>:<VersionId>`, IAM
/// Service Authorization Reference), which is why a policy written for a runbook names it that
/// way — so the version is part of the resource here rather than a member of the call alone.
/// A target whose ARN pins none runs the runbook's DEFAULT version
/// ([`DEFAULT_DOCUMENT_VERSION`]), so that is the version the grant is decided over.
pub(super) fn automation_definition_resource(handover: &Handover<'_>) -> String {
    let arn = handover.target.arn.as_str();
    match named_document(arn, AUTOMATION_DEFINITION_RESOURCE_TYPE) {
        Some((_, Some(_))) => arn.to_string(),
        Some((_, None)) => format!("{arn}:{DEFAULT_DOCUMENT_VERSION}"),
        // A target naming no automation definition at all is handed to the decision exactly
        // as it was written: nothing is composed for an ARN this delivery cannot read.
        None => arn.to_string(),
    }
}

/// The name the SDK layer that relays a delivery's call reports AWS Systems Manager by, which
/// is what the envelope of a refusal that service answered states ([`super::outcome`]). Read by
/// the OpsCenter ingress delivery too ([`super::ops_item_target`]), whose call is made on the
/// same service.
pub(super) const SSM_SERVICE_NAME: &str = "AWSSimpleSystemsManagement";

/// Send the command this handover's target names to the nodes its `RunCommandParameters`
/// describe, and answer what came of it.
pub(super) async fn send_command(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut Clients,
    region: &str,
    handover: &Handover<'_>,
    body: &str,
) -> crate::state::InvocationOutcome {
    let target = handover.target;
    let Some((_, version)) = named_document(&target.arn, DOCUMENT_RESOURCE_TYPE) else {
        return crate::state::InvocationOutcome::NotAttempted(
            "the target ARN names no command document".to_string(),
        );
    };
    // `RunCommandParameters` is what `PutTargets` requires of such a target, so a target
    // reaching this without one names no node to send to.
    let Some(criteria) = target.run_command_targets.as_ref() else {
        return crate::state::InvocationOutcome::NotAttempted(
            "the target carries no RunCommandParameters, so it names no node to send the \
             command to"
                .to_string(),
        );
    };
    // The document is named by the ARN the TARGET carries, which is the spelling
    // `SendCommandRequest$DocumentName` takes for a document named by its ARN — so the
    // command a client reads back names the document the target does. The one exception is a
    // target whose ARN pins a VERSION after the document: the version travels in its own
    // member, so the ARN is split for that form.
    let (document, version) = match version {
        None => (target.arn.clone(), None),
        Some(version) => (
            target.arn.trim_end_matches(&format!(":{version}")).to_string(),
            Some(version.to_string()),
        ),
    };
    let parameters = match document_parameters(target, body) {
        StatedParameters::NotAParameterDocument => return not_a_parameter_document(),
        StatedParameters::None => None,
        StatedParameters::Stated(parameters) => Some(parameters),
    };
    let mut request = clients
        .ssm(callback, region)
        .send_command()
        .document_name(document)
        .set_document_version(version)
        // "A user-defined string. Any string is interpreted as a comment"
        // (`SendCommandRequest$Comment`): the rule that sent the command, which is what tells
        // a client reading the command history which rule's firing sent it.
        .comment(sent_by(handover.rule))
        .set_parameters(parameters);
    for criterion in criteria {
        let built = ::aws_sdk_ssm::types::Target::builder()
            .key(&criterion.key)
            .set_values(Some(criterion.values.clone()))
            .build();
        request = request.targets(built);
    }
    outcome(request.send().await, SSM_SERVICE_NAME)
}

/// Start one execution of the runbook this handover's target names, and answer what came of
/// it.
///
/// The start is made AS a session of the target's role ([`target_role_session`]) where one can
/// be opened, so the execution Systems Manager records names that session as the principal
/// that ran the automation ("the Amazon Resource Name (ARN) of the user who ran the
/// automation", `AutomationExecution$ExecutedBy`).
pub(super) async fn start_automation_execution(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    clients: &mut Clients,
    stores: &Stores<'_>,
    region: &str,
    handover: &Handover<'_>,
    body: &str,
) -> crate::state::InvocationOutcome {
    let target = handover.target;
    let named = named_document(&target.arn, AUTOMATION_DEFINITION_RESOURCE_TYPE);
    let Some((name, version)) = named else {
        return crate::state::InvocationOutcome::NotAttempted(
            "the target ARN names no automation definition".to_string(),
        );
    };
    let parameters = match document_parameters(target, body) {
        StatedParameters::NotAParameterDocument => return not_a_parameter_document(),
        StatedParameters::None => None,
        StatedParameters::Stated(parameters) => Some(parameters),
    };
    let session = target_role_session::open(stores, handover, target.role_arn.as_deref());
    let signed = session
        .as_ref()
        .map(|session| target_role_session::ssm_signed_as(callback, region, session));
    let answer = signed
        .as_ref()
        .unwrap_or_else(|| clients.ssm(callback, region))
        .start_automation_execution()
        .document_name(name)
        .set_document_version(version.map(str::to_string))
        .set_parameters(parameters)
        // "A unique identifier you provide to ensure idempotency of the request"
        // (`StartAutomationExecutionRequest$ClientToken`): the identity of this
        // INVOCATION — the event this execution was started for and the target it was
        // started by — so one event delivered twice to one target starts one execution
        // rather than two, while each target of a rule that names the same runbook starts
        // its own. The token is modelled as a UUID, so it is the one the two parts name
        // through the shared derivation (`::service_common::stable_uuid_bytes`) rather
        // than a value composed here.
        .client_token(::service_common::uuid_from_random_bytes(
            ::service_common::stable_uuid_bytes(&[handover.event_id, &target.id]),
        ))
        .send()
        .await;
    // The session existed for THIS call, so it is given up on every path out of it.
    target_role_session::forget(stores, session);
    outcome(answer, SSM_SERVICE_NAME)
}

/// What the document parameters of this delivery STATE: a mapping of a parameter's name to
/// the list of values it runs with, read off what the target receives.
enum StatedParameters {
    /// The target asked for the event as published, so it states no parameter document at
    /// all: the document runs with the defaults it declares itself.
    None,
    /// The target's own input IS a parameter document, and these are its parameters.
    Stated(HashMap<String, Vec<String>>),
    /// The target's own input is NOT a parameter document: it states a member whose value is
    /// not the list of values a parameter runs with. Nothing is handed over for it.
    NotAParameterDocument,
}

/// The document parameters this delivery runs with: what the TARGET receives, when that is a
/// mapping of a parameter's name to the list of values it runs with.
///
/// A target that reshapes the event is how a client states those parameters ("Input: valid
/// JSON text passed to the target. In this case, nothing from the event itself is passed to
/// the target"), and `Parameters` is modelled as a map of a name to a list of values in both
/// calls — so a body of that shape IS the parameter document. A target that asked for the
/// event AS PUBLISHED states no parameter document: the envelope is an event rather than a
/// parameter document, so such a delivery runs the document with the defaults the document
/// declares rather than with members the document never named.
///
/// A target that DID state an input of its own and stated something other than a parameter
/// document — a member carrying an object, a number or a bare string where the list of a
/// parameter's values belongs — states parameters the call cannot be made with, so the
/// delivery FAILS rather than running the document as if the client had stated nothing
/// ([`StatedParameters::NotAParameterDocument`]).
fn document_parameters(target: &CompiledTarget, body: &str) -> StatedParameters {
    // Read only for a target that asked for something other than the event as published: the
    // envelope is never a parameter document, so nothing is parsed for one that did not.
    if !target.reshapes() {
        return StatedParameters::None;
    }
    let Some(document) = crate::state::parse_delivered_event(body) else {
        return StatedParameters::NotAParameterDocument;
    };
    let Some(stated) = document.as_object() else {
        return StatedParameters::NotAParameterDocument;
    };
    let mut parameters: HashMap<String, Vec<String>> = HashMap::new();
    for (name, values) in stated {
        let Some(values) = values.as_array() else {
            return StatedParameters::NotAParameterDocument;
        };
        let mut stated_values: Vec<String> = Vec::with_capacity(values.len());
        for value in values {
            let Some(value) = value.as_str() else {
                return StatedParameters::NotAParameterDocument;
            };
            stated_values.push(value.to_string());
        }
        parameters.insert(name.clone(), stated_values);
    }
    // A target that stated the EMPTY document named no parameter, which is a document of no
    // parameters rather than a malformed one: the call is made with none.
    match parameters.is_empty() {
        true => StatedParameters::None,
        false => StatedParameters::Stated(parameters),
    }
}

/// How a delivery whose target stated something other than a parameter document is recorded:
/// the call was not made, and this is why.
///
/// The condition is the one EventBridge reports for every delivery whose own INPUT was not one
/// a target may be handed ([`crate::state::INVALID_JSON`], with AWS's own sentence for it):
/// what a Systems Manager target is handed is the parameter document of the call it makes, so
/// an input that is not one is no input for that target — a fact about the input rather than
/// about the identity the call would have been made as or the resource it addressed. RECORDED
/// behaviour: an input that wraps the document instead of stating its parameters is
/// dead-lettered under that condition and that sentence.
fn not_a_parameter_document() -> crate::state::InvocationOutcome {
    crate::state::InvocationOutcome::Failed {
        code: crate::state::INVALID_JSON.to_string(),
        message: crate::state::INPUT_IS_NOT_JSON.to_string(),
    }
}

/// What the comment of a command one rule's firing sent carries: the rule that sent it.
fn sent_by(rule: &str) -> String {
    format!("Sent by the EventBridge rule {rule}")
}
