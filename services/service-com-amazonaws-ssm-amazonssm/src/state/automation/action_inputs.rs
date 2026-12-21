// SPDX-License-Identifier: CC0-1.0

//! The inputs each Automation ACTION defines, and the refusal of a runbook whose step
//! declares one its action does not.
//!
//! A step of a schemaVersion 0.3 runbook declares an `action` and the `inputs` that action
//! takes, and each action takes a DEFINED set of them (the Systems Manager Automation action
//! reference lists the inputs of every action, action by action). An input outside that set
//! is not something the action ignores: Systems Manager validates a step's inputs against the
//! action's own input schema when the document is SUPPLIED and refuses the body, so a runbook
//! whose step passes a member of some other API's request — an Amazon EC2 `DryRun` to
//! `aws:createTags`, say — never becomes a document a caller can start.
//!
//! WHICH actions are held to this is every action whose inputs this emulator holds the SCHEMA
//! of ([`ACTION_INPUTS`]): the actions whose work it performs by dispatching a call of its
//! own, where the input set is exactly what that call is built out of. Two classes are not in
//! that table and are not validated here:
//!
//! * the actions that carry ANOTHER API's parameters — `aws:executeAwsApi`,
//!   `aws:assertAwsResourceProperty` and `aws:waitForAwsResourceProperty` take "the API
//!   operation's parameters as inputs of the step", so what a step of one may declare is the
//!   named API's own request shape rather than a list of the action's own; a parameter that API
//!   does not take is refused by that API when the step runs;
//! * every action the walk itself decides — a branch, a wait, a pause, a loop — and every
//!   action this emulator runs nothing for: this crate holds no input schema for them, so a
//!   body declaring one is left to the readings that are about the content as a whole.
//!
//! Read where the rest of a runbook's own structure is read
//! ([`super::runbook::loop_rejection`] and its siblings): at the create and the update, on the
//! body the CALL supplied, so what is stored is a runbook whose every step the service would
//! really run.

use ::std::collections::BTreeSet;

use super::runbook::MAX_RUNBOOK_STEPS;

/// The inputs each action this emulator holds the input schema of defines, as
/// `(action, inputs)` — each list in the order the Systems Manager Automation action reference
/// lists that action's inputs, which is the order the refusal of an unknown input states them
/// in.
///
/// An action this table does not name is one whose inputs are not validated here (see the
/// module docs).
pub const ACTION_INPUTS: &[(&str, &[&str])] = &[
    (
        super::actions::create_tags_step::ACTION_CREATE_TAGS,
        super::actions::create_tags_step::CREATE_TAGS_INPUTS,
    ),
    (
        super::actions::run_command_step::ACTION_RUN_COMMAND,
        super::actions::run_command_step::RUN_COMMAND_INPUTS,
    ),
    (
        super::instance_state::ACTION_CHANGE_INSTANCE_STATE,
        &[
            "InstanceIds",
            "CheckStateOnly",
            "DesiredState",
            "Force",
            "AdditionalInstanceStates",
            "DesiredStateTransitionTimeout",
        ],
    ),
    // "aws:executeScript … runs the Python or PowerShell script provided using the specified
    // runtime and handler", with the script's own payload and the attachment it may be read
    // from beside them (same reference).
    (
        super::ACTION_EXECUTE_SCRIPT,
        &["Runtime", "Handler", "Script", "InputPayload", "Attachment"],
    ),
];

/// The inputs `action` defines, or `None` for an action whose input set is not closed.
#[must_use]
pub fn inputs_of(action: &str) -> Option<&'static [&'static str]> {
    ACTION_INPUTS
        .iter()
        .find(|(named, _)| *named == action)
        .map(|(_, inputs)| *inputs)
}

/// How Systems Manager states that a step declares inputs its action does not define.
///
/// The two lists are the variable parts: `known` is the action's own input set, in the order
/// the action reference lists it, and `provided` the inputs the step declared, in the order
/// the body supplied them. Everything else is fixed text, including the doubled brackets
/// around each list and the full stop that ends the sentence.
#[must_use]
pub fn unknown_inputs_message(known: &[&str], provided: &[String]) -> String {
    format!(
        "Unknown input names provided. Known=[ [{}] ], Provided=[ [{}] ].",
        known.join(", "),
        provided.join(", ")
    )
}

/// Why `content` declares a step whose inputs its action does not define, or `None` when
/// every step it declares carries only inputs its own action takes.
///
/// Read when a document is SUPPLIED rather than when it is started, the way the rest of a
/// runbook's structure is ([`super::runbook::loop_rejection`]). Every step of the body is
/// read, including the steps an `aws:loop` runs inside it, because each of those is a step of
/// this same runbook. Content this reading cannot make sense of at all is left to the
/// readings that are about the content as a whole, so this adds no refusal of its own for it.
///
/// The body is read as the DOCUMENT TREE rather than as a JSON rendering of it, because the
/// refusal states the inputs in the order the body supplied them and only that tree keeps the
/// order a mapping was written in.
#[must_use]
pub fn step_input_rejection(content: &str) -> Option<String> {
    let tree = super::super::load_single_document(content).ok()?;
    let map = tree.as_hash()?;
    let declared = super::super::mapping_get(map, super::super::DOCUMENT_MAIN_STEPS)?.as_vec()?;
    step_rejection(declared, MAX_NESTED_BODIES)
}

/// How deep the bodies of a runbook's own loops are read.
///
/// The descent below is over CALLER-SUPPLIED content, so it carries its own bound rather than
/// relying on the content's: a body nesting a loop inside a loop without end is read this many
/// levels down and no further, which is well past what a runbook's own nesting
/// ([`super::super::MAX_DOCUMENT_DEPTH`], the bound the body is admitted under at all) can
/// reach.
const MAX_NESTED_BODIES: usize = 16;

/// The same reading of a list of step declarations, including the bodies their loops run.
///
/// `budget` is how many levels are left to read; a body deeper than that is left to the
/// readings that are about the content as a whole, which is also what admits the body's
/// nesting in the first place.
fn step_rejection(declared: &[::yaml_rust2::Yaml], budget: usize) -> Option<String> {
    let budget = budget.checked_sub(1)?;
    for step in declared.iter().take(MAX_RUNBOOK_STEPS) {
        let Some(declaration) = step.as_hash() else {
            continue;
        };
        if let Some(why) = one_step_rejection(declaration) {
            return Some(why);
        }
        if let Some(why) = step_rejection(body_of(declaration), budget) {
            return Some(why);
        }
    }
    None
}

/// Why ONE step declaration carries an input its action does not define.
fn one_step_rejection(declaration: &::yaml_rust2::yaml::Hash) -> Option<String> {
    let action = super::super::mapping_get(declaration, "action")?.as_str()?;
    let known = inputs_of(action)?;
    let inputs = super::super::mapping_get(declaration, "inputs")?.as_hash()?;
    let allowed: BTreeSet<&str> = known.iter().copied().collect();
    let provided: Vec<String> = inputs
        .iter()
        .filter_map(|(member, _)| member.as_str().map(str::to_string))
        .collect();
    provided
        .iter()
        .any(|member| !allowed.contains(member.as_str()))
        .then(|| unknown_inputs_message(known, &provided))
}

/// The steps one step declaration runs INSIDE it: the body an `aws:loop` declares, whose
/// entries are step declarations of this same runbook.
fn body_of(declaration: &::yaml_rust2::yaml::Hash) -> &[::yaml_rust2::Yaml] {
    super::super::mapping_get(declaration, "inputs")
        .and_then(::yaml_rust2::Yaml::as_hash)
        .and_then(|inputs| super::super::mapping_get(inputs, super::runbook::LOOP_STEPS_INPUT))
        .and_then(::yaml_rust2::Yaml::as_vec)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-step runbook declaring `action` with the inputs `inputs` writes, as the JSON TEXT
    /// a caller supplies — written out rather than built from a map, because the refusal
    /// states the inputs in the order the body wrote them.
    fn runbook(action: &str, inputs: &str) -> String {
        format!(
            "{{\"schemaVersion\": \"0.3\", \"mainSteps\": [{{\"name\": \"theStep\", \
             \"action\": \"{action}\", \"inputs\": {{{inputs}}}}}]}}"
        )
    }

    /// RULE: a step declaring an input its action does not define is refused, and the refusal
    /// names the action's own input set and the inputs the step supplied; a step declaring
    /// only inputs its action takes is not.
    ///
    /// The rows span what the rule generalises over: which action the step declares (four of
    /// the actions whose input schema this emulator holds, three of them other than the one
    /// the issue cited), which input is the unknown one (another API's member, a member of
    /// ANOTHER action, a misspelling), and how many inputs the step declares.
    #[test]
    fn a_step_declaring_an_input_its_action_does_not_define_is_refused() {
        let rows: &[(&str, &str, &str, Option<&str>)] = &[
            (
                "a tagging step carrying another API's member",
                "aws:createTags",
                "\"ResourceIds\": [\"vpc-00000000000000001\"], \
                 \"Tags\": [{\"Key\": \"Owner\", \"Value\": \"discovery\"}], \"DryRun\": false",
                Some(
                    "Unknown input names provided. Known=[ [ResourceIds, ResourceType, Tags] ], \
                     Provided=[ [ResourceIds, Tags, DryRun] ].",
                ),
            ),
            (
                "the same step carrying only the inputs the action defines",
                "aws:createTags",
                "\"ResourceIds\": [\"vpc-00000000000000001\"], \"ResourceType\": \"EC2\", \
                 \"Tags\": [{\"Key\": \"Owner\", \"Value\": \"discovery\"}]",
                None,
            ),
            (
                "a command step carrying a member of another action",
                "aws:runCommand",
                "\"DocumentName\": \"AWS-RunShellScript\", \
                 \"InstanceIds\": [\"i-0123456789abcdef0\"], \"DesiredState\": \"running\"",
                Some(
                    "Unknown input names provided. Known=[ [DocumentName, InstanceIds, Targets, \
                     CloudWatchOutputConfig, Comment, DocumentHash, DocumentHashType, \
                     NotificationConfig, OutputS3BucketName, OutputS3KeyPrefix, Parameters, \
                     ServiceRoleArn, TimeoutSeconds, MaxConcurrency, MaxErrors] ], \
                     Provided=[ [DocumentName, InstanceIds, DesiredState] ].",
                ),
            ),
            (
                "a command step carrying only inputs the action defines",
                "aws:runCommand",
                "\"DocumentName\": \"AWS-RunShellScript\", \
                 \"InstanceIds\": [\"i-0123456789abcdef0\"]",
                None,
            ),
            (
                "a script step whose runtime member is misspelled",
                "aws:executeScript",
                "\"Runtimes\": \"python3.11\", \"Handler\": \"main\", \"Script\": \"x\"",
                Some(
                    "Unknown input names provided. Known=[ [Runtime, Handler, Script, \
                     InputPayload, Attachment] ], Provided=[ [Runtimes, Handler, Script] ].",
                ),
            ),
            (
                "an instance-state step carrying an unknown member",
                "aws:changeInstanceState",
                "\"InstanceIds\": [\"i-0123456789abcdef0\"], \"DesiredState\": \"running\", \
                 \"Region\": \"us-east-1\"",
                Some(
                    "Unknown input names provided. Known=[ [InstanceIds, CheckStateOnly, \
                     DesiredState, Force, AdditionalInstanceStates, \
                     DesiredStateTransitionTimeout] ], Provided=[ [InstanceIds, DesiredState, \
                     Region] ].",
                ),
            ),
            (
                // The counter-case for the actions whose input set is NOT closed: such a step
                // carries the named API's own parameters, so nothing here refuses one.
                "an API call step carrying that API's own parameters",
                "aws:executeAwsApi",
                "\"Service\": \"ec2\", \"Api\": \"CreateTags\", \"DryRun\": false",
                None,
            ),
        ];
        for (case, action, inputs, expected) in rows {
            let refused = step_input_rejection(&runbook(action, inputs));
            assert_eq!(
                refused.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }

    /// RULE: the reading applies to every step of the runbook, the steps a loop runs inside
    /// it included — each of those is a step of the same runbook.
    #[test]
    fn a_step_inside_a_loop_is_held_to_its_own_actions_inputs() {
        let content = "{\"schemaVersion\": \"0.3\", \"mainSteps\": [{\"name\": \"theLoop\", \
                       \"action\": \"aws:loop\", \"inputs\": {\"MaxIterations\": 2, \
                       \"Steps\": [{\"name\": \"inner\", \"action\": \"aws:createTags\", \
                       \"inputs\": {\"ResourceIds\": [\"vpc-00000000000000001\"], \
                       \"Tags\": [], \"DryRun\": true}}]}}]}";
        let refused = step_input_rejection(content);
        assert_eq!(
            refused.as_deref(),
            Some(
                "Unknown input names provided. Known=[ [ResourceIds, ResourceType, Tags] ], \
                 Provided=[ [ResourceIds, Tags, DryRun] ]."
            ),
            "case \"a step inside a loop\": expected the unknown-input refusal, got {refused:?}"
        );
    }

    /// RULE: the descent into the bodies a runbook's loops run is BOUNDED, so a body that
    /// nests one inside another without end is read as far as the bound and no further — it
    /// is left to the readings that are about the content as a whole rather than read down to
    /// the end of the thread's stack.
    #[test]
    fn the_descent_into_nested_bodies_is_bounded() {
        // A step carrying an input its action does not define, buried under many levels of
        // loop bodies: deeper than the descent reads, so this reading answers nothing for it.
        let mut content = String::from(
            "{\"name\": \"inner\", \"action\": \"aws:createTags\", \"inputs\": \
             {\"ResourceIds\": [\"vpc-00000000000000001\"], \"Tags\": [], \"DryRun\": true}}",
        );
        for level in 0..(MAX_NESTED_BODIES * 4) {
            content = format!(
                "{{\"name\": \"loop{level}\", \"action\": \"aws:loop\", \"inputs\": \
                 {{\"MaxIterations\": 2, \"Steps\": [{content}]}}}}"
            );
        }
        let content = format!("{{\"schemaVersion\": \"0.3\", \"mainSteps\": [{content}]}}");
        let refused = step_input_rejection(&content);
        assert_eq!(
            refused, None,
            "case \"a body nested past the bound\": expected the reading to stop at its bound, \
             got {refused:?}"
        );
        // ... and the same step one level down IS read, so the bound is what stopped the
        // descent rather than the reading having given up on nesting altogether.
        let inner = "{\"name\": \"inner\", \"action\": \"aws:createTags\", \"inputs\": \
                     {\"ResourceIds\": [\"vpc-00000000000000001\"], \"Tags\": [], \
                     \"DryRun\": true}}";
        let shallow = format!(
            "{{\"schemaVersion\": \"0.3\", \"mainSteps\": [{{\"name\": \"loop\", \
             \"action\": \"aws:loop\", \"inputs\": {{\"MaxIterations\": 2, \
             \"Steps\": [{inner}]}}}}]}}"
        );
        assert!(
            step_input_rejection(&shallow).is_some(),
            "case \"a body one level down\": expected the unknown-input refusal"
        );
    }
}

