// SPDX-License-Identifier: CC0-1.0

//! The `aws:createTags` action of an Automation runbook: the step that really TAGS the
//! resources it names, in the service that owns each of them.
//!
//! "aws:createTags — create or overwrite tags for an Amazon EC2 resource, an Amazon Web
//! Services Systems Manager managed node, a maintenance window or a parameter" (the Systems
//! Manager Automation action reference). A tag is not this service's to invent for another
//! service's resource: the resource belongs to the service that minted it, and that service
//! is the only one that can hold a tag on it and the only one that can report it. So the step
//! CALLS the API that tags the kind of resource it names — Amazon EC2's `CreateTags` for an
//! Amazon EC2 resource, and this service's own `AddTagsToResource` for a managed node, a
//! maintenance window or a parameter — through the same in-process seam an
//! `aws:executeAwsApi` step's call is dispatched on ([`super::aws_api_step`]), signed as the
//! role the automation runs as.
//!
//! WHICH of those a step means is its `ResourceType`, and a step that declares none means the
//! action's documented default: "ResourceType … (Optional) The type of resource(s) you want
//! to tag. Default: EC2" (same reference) — which is why a runbook tagging a VPC and its
//! security group needs no `ResourceType` at all.
//!
//! Nothing is recorded here: what the step comes to is what the called service answered, and
//! the tag a later read reports is that service's own.

use ::serde_json::{json, Map, Value};

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::AwsAccess;

use super::{text_input, ActionOutcome, ClaimedAction, ACTION_CEILING};

/// The action this module runs, as the Automation action reference names it.
pub const ACTION_CREATE_TAGS: &str = "aws:createTags";

/// The input naming the resources the step tags: "ResourceIds — the IDs of the resource(s)
/// you want to tag" (same reference).
pub const RESOURCE_IDS_INPUT: &str = "ResourceIds";

/// The input naming WHICH KIND of resource those ids name (same reference).
pub const RESOURCE_TYPE_INPUT: &str = "ResourceType";

/// The input carrying the tags themselves: "Tags — the tags to add" (same reference), each a
/// `Key` and a `Value`.
pub const TAGS_INPUT: &str = "Tags";

/// Every input `aws:createTags` DEFINES, in the order the action reference lists them — which
/// is the vocabulary a runbook's step is held to ([`crate::state::automation_action_inputs`]).
pub const CREATE_TAGS_INPUTS: &[&str] = &[RESOURCE_IDS_INPUT, RESOURCE_TYPE_INPUT, TAGS_INPUT];

/// The `ResourceType` values the action takes: "EC2 | MaintenanceWindow | Parameter |
/// ManagedInstance" (same reference).
pub const RESOURCE_TYPE_EC2: &str = "EC2";
pub const RESOURCE_TYPE_MAINTENANCE_WINDOW: &str = "MaintenanceWindow";
pub const RESOURCE_TYPE_PARAMETER: &str = "Parameter";
pub const RESOURCE_TYPE_MANAGED_INSTANCE: &str = "ManagedInstance";

/// What a step that declares no [`RESOURCE_TYPE_INPUT`] tags: "Default: EC2" (same
/// reference).
pub const DEFAULT_RESOURCE_TYPE: &str = RESOURCE_TYPE_EC2;

/// Amazon EC2's signing name, and the operation that tags one of its resources
/// (`CreateTags`).
const EC2_SERVICE: &str = "ec2";
const EC2_CREATE_TAGS: &str = "CreateTags";

/// This service's own signing name, and the operation that tags a managed node, a maintenance
/// window or a parameter (`AddTagsToResource`, whose `ResourceType` is the
/// `ResourceTypeForTagging` of the resource).
const SSM_SERVICE: &str = "ssm";
const SSM_ADD_TAGS: &str = "AddTagsToResource";

/// How many resources one step tags.
///
/// The EMULATOR's own guard, not an AWS quota: the ids come from the step's own resolved
/// inputs, so what a runbook's content can make one step call is bounded here rather than by
/// however many references that content carries.
pub const MAX_RESOURCES_PER_STEP: usize = 200;

/// Tag the resources the step names and answer what the step came to.
pub async fn run(claimed: &ClaimedAction, access: Option<&AwsAccess>) -> ActionOutcome {
    let resources = text_list(&claimed.inputs, RESOURCE_IDS_INPUT);
    if resources.is_empty() {
        return missing(RESOURCE_IDS_INPUT, claimed);
    }
    if resources.len() > MAX_RESOURCES_PER_STEP {
        return ActionOutcome::Failed(format!(
            "The {} action of step {} names {} resources, more than the \
             {MAX_RESOURCES_PER_STEP} this emulator tags in one step",
            claimed.action,
            claimed.step_name,
            resources.len()
        ));
    }
    let tags = declared_tags(&claimed.inputs);
    if tags.is_empty() {
        return missing(TAGS_INPUT, claimed);
    }
    let resource_type = text_input(&claimed.inputs, RESOURCE_TYPE_INPUT)
        .unwrap_or_else(|| DEFAULT_RESOURCE_TYPE.to_string());
    let Some(access) = access else {
        return ActionOutcome::Failed(format!(
            "The {} action of step {} could not tag the resources it names: this emulator has \
             no in-process seam to dispatch the call on",
            claimed.action, claimed.step_name
        ));
    };
    // One call per API: Amazon EC2 tags every named resource in ONE call, and this service's
    // own tagging operation takes one resource per call ("the resource ID you want to tag",
    // `AddTagsToResourceRequest$ResourceId`).
    let calls = if resource_type == RESOURCE_TYPE_EC2 {
        vec![(
            EC2_SERVICE,
            EC2_CREATE_TAGS,
            json!({ "Resources": resources, "Tags": tags }),
        )]
    } else {
        resources
            .iter()
            .map(|resource| {
                (
                    SSM_SERVICE,
                    SSM_ADD_TAGS,
                    json!({
                        "ResourceType": resource_type,
                        "ResourceId": resource,
                        "Tags": tags,
                    }),
                )
            })
            .collect()
    };
    for (service, api, body) in calls {
        // The span this call is given: the action's own ceiling, cut short by what is left of
        // the step's own `timeoutSeconds` window ([`super::within`]).
        let within_span = super::within(claimed, ACTION_CEILING);
        match access
            .call_within(service, api, &claimed.region, &body.to_string(), within_span)
            .await
        {
            Ok(answer) if (200..300).contains(&answer.status) => {}
            Ok(answer) => {
                return ActionOutcome::Verification(super::aws_api_step::client_error(api, &answer))
            }
            // A call that did not finish inside the step's OWN window established nothing: the
            // step stays parked and is reported as having outlived that window rather than as
            // a call this emulator refused.
            Err(_) if super::window_closed(claimed) => {
                return ActionOutcome::NotRun(format!(
                    "the {} action of step {} did not finish inside the window its \
                     timeoutSeconds gave it",
                    claimed.action, claimed.step_name
                ))
            }
            Err(refusal) => {
                return ActionOutcome::Failed(format!(
                    "The {} action of step {} could not call {service}:{api}: {}",
                    claimed.action,
                    claimed.step_name,
                    super::aws_api_step::not_made(&refusal, within_span)
                ))
            }
        }
    }
    // The action answers no document of its own — the tag it made is the called service's
    // state, read back there — so a step that declared outputs over it has none to select, and
    // one that declared none produces nothing and succeeds, which is what a call made for its
    // effect alone does.
    if claimed.outputs.is_empty() {
        return ActionOutcome::Succeeded(::std::collections::BTreeMap::new());
    }
    match super::selectors::selected(&Value::Null, &claimed.outputs) {
        Ok(selected) => ActionOutcome::Succeeded(selected),
        Err(why) => ActionOutcome::Failed(why),
    }
}

/// The resource ids a step's resolved input names: the elements of the list it declares, and
/// the one value a step that declared a single string names.
///
/// A `StringList` input resolves to a JSON array, and a runbook that passes a document
/// parameter of that type through a single `{{ … }}` reference resolves to the COMMA-SEPARATED
/// spelling of that list — the same spelling every other reference to a list resolves to in
/// this crate ([`crate::state::document_references`]) — so both are read here.
fn text_list(inputs: &Map<String, Value>, member: &str) -> Vec<String> {
    match inputs.get(member) {
        Some(Value::Array(values)) => values
            .iter()
            .filter_map(|value| value.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect(),
        Some(Value::String(text)) => text
            .split(',')
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// The tags the step declares, as the `Key`/`Value` pairs the called API takes.
///
/// Only a pair carrying a non-empty `Key` is a tag: a value the step left out is the empty
/// value, which is a tag AWS holds ("the value of the tag", which may be empty).
fn declared_tags(inputs: &Map<String, Value>) -> Vec<Value> {
    let Some(Value::Array(declared)) = inputs.get(TAGS_INPUT) else {
        return Vec::new();
    };
    declared
        .iter()
        .filter_map(|tag| {
            let key = tag.get("Key").and_then(Value::as_str)?.trim();
            if key.is_empty() {
                return None;
            }
            let value = tag.get("Value").and_then(Value::as_str).unwrap_or_default();
            Some(json!({ "Key": key, "Value": value }))
        })
        .collect()
}

/// The step's failure for a step that named none of the resources or none of the tags the
/// action acts on.
fn missing(member: &str, claimed: &ClaimedAction) -> ActionOutcome {
    ActionOutcome::Failed(format!(
        "The {} action of step {} declares no {member} to tag",
        claimed.action, claimed.step_name
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the resources a step names are read off its resolved input whichever spelling
    /// that input carries — the elements of a list, or the comma-separated value a reference
    /// to a `StringList` parameter resolves to — and a value naming nothing is no resource.
    ///
    /// The rows span what the reading generalises over: the form of the value (a list, one
    /// string, a comma-separated string, a value of neither form), the count, and the spacing
    /// around each element.
    #[test]
    fn the_resources_a_step_names_are_read_from_either_spelling_of_its_input() {
        let rows: &[(&str, Value, Vec<&str>)] = &[
            (
                "a list of two ids",
                json!({"ResourceIds": ["vpc-00000000000000001", "sg-00000000000000002"]}),
                vec!["vpc-00000000000000001", "sg-00000000000000002"],
            ),
            (
                "a list of one id",
                json!({"ResourceIds": ["vpc-00000000000000001"]}),
                vec!["vpc-00000000000000001"],
            ),
            (
                "one id as a single string",
                json!({"ResourceIds": "vpc-00000000000000001"}),
                vec!["vpc-00000000000000001"],
            ),
            (
                "the comma-separated spelling a list reference resolves to",
                json!({"ResourceIds": "vpc-00000000000000001,sg-00000000000000002"}),
                vec!["vpc-00000000000000001", "sg-00000000000000002"],
            ),
            (
                "the same spelling written with spaces",
                json!({"ResourceIds": "vpc-00000000000000001, sg-00000000000000002"}),
                vec!["vpc-00000000000000001", "sg-00000000000000002"],
            ),
            ("an empty list", json!({"ResourceIds": []}), Vec::new()),
            ("an empty string", json!({"ResourceIds": ""}), Vec::new()),
            (
                "a value of no textual form at all",
                json!({"ResourceIds": 7}),
                Vec::new(),
            ),
            ("no such input", json!({}), Vec::new()),
        ];
        for (case, inputs, expected) in rows {
            let inputs = inputs.as_object().cloned().unwrap_or_default();
            let read = text_list(&inputs, RESOURCE_IDS_INPUT);
            assert_eq!(
                read,
                expected
                    .iter()
                    .map(|id| (*id).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the ids {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a tag the step declares travels as the `Key`/`Value` pair the called API takes,
    /// a tag whose value the step left out travels with the empty value, and an entry naming
    /// no key is no tag at all.
    #[test]
    fn the_tags_a_step_declares_travel_as_key_and_value_pairs() {
        let rows: &[(&str, Value, Value)] = &[
            (
                "a key and a value",
                json!({"Tags": [{"Key": "Owner", "Value": "discovery"}]}),
                json!([{"Key": "Owner", "Value": "discovery"}]),
            ),
            (
                "two tags",
                json!({"Tags": [
                    {"Key": "Owner", "Value": "discovery"},
                    {"Key": "Stage", "Value": "probe"}
                ]}),
                json!([
                    {"Key": "Owner", "Value": "discovery"},
                    {"Key": "Stage", "Value": "probe"}
                ]),
            ),
            (
                "a key with no value",
                json!({"Tags": [{"Key": "Owner"}]}),
                json!([{"Key": "Owner", "Value": ""}]),
            ),
            (
                "an entry naming no key",
                json!({"Tags": [{"Value": "discovery"}]}),
                json!([]),
            ),
            ("no tags at all", json!({"Tags": []}), json!([])),
        ];
        for (case, inputs, expected) in rows {
            let inputs = inputs.as_object().cloned().unwrap_or_default();
            let read = Value::Array(declared_tags(&inputs));
            assert_eq!(
                &read, expected,
                "case {case:?}: expected the tags {expected}, got {read}"
            );
        }
    }
}
