// SPDX-License-Identifier: CC0-1.0

//! What ONE STEP of a caller-supplied document body has to declare, the sentence a step that
//! declares less than that is refused with, and WHERE in the submitted body a fault its
//! reading found lies.
//!
//! [`super::parse_supplied_document_content`] holds a body to the top-level member its schema
//! version makes mandatory ([`super::required_steps_member`]); this module holds the STEPS
//! that member carries to the members a step declaration cannot be read without. A step is
//! what Systems Manager runs — "the name of the step" and the action it performs — so a step
//! declaring neither names nothing to run and nothing to report results under, which is why a
//! body carrying one is refused rather than registered as a version nothing can execute.
//!
//! The refusal states WHERE the fault is, the way this service states the position of a
//! malformed JSON body: a body of any size is otherwise impossible to correct from the
//! sentence alone. Every position here is read off the PARSER rather than guessed — the same
//! parser that reads the body ([`super::load_single_document`]), driven here over its own
//! event stream, whose every event carries the position of the token that produced it — and
//! it is the position the body's READING had reached when the fault was found: for a step
//! missing a member, the step's own declaration, whose reading is what ended without the
//! member; for a declared schema version, the token after the value, the value itself having
//! been read before it could be judged.
//!
//! One walk answers both, so the positions two refusals of one body state are measured the
//! same way — and the walk is BOUNDED before the parser is handed anything: untrusted
//! content is held to the documented size and to the nesting guard, and the walk's own stack
//! of containers is capped besides, so neither the parser's descent nor this receiver's
//! memory grows with a body's nesting ([`walk`], [`MAX_WALK_DEPTH`]).

use std::collections::BTreeSet;

use ::yaml_rust2::parser::{Event, MarkedEventReceiver, Parser};
use ::yaml_rust2::scanner::Marker;

/// The member a body declares the Systems Manager document schema it is written in as.
pub const SCHEMA_VERSION_MEMBER: &str = "schemaVersion";

/// The member a step declares the action Systems Manager performs for it as.
pub const STEP_MEMBER_ACTION: &str = "action";

/// The member a step declares its own name as.
pub const STEP_MEMBER_NAME: &str = "name";

/// The member a step declares how many times the service tries its action as
/// (`StepExecution$MaxAttempts`, "the maximum number of tries to run the action of the
/// step"): a count, so a step declaring it declares a positive integer.
pub const STEP_MEMBER_MAX_ATTEMPTS: &str = "maxAttempts";

/// The members every step of a `mainSteps` body declares, in the order this service reports
/// a step that declares none of them for.
///
/// Source: the step syntax of the schema generations whose steps are
/// [`super::DOCUMENT_MAIN_STEPS`] ("Systems Manager document schemas and features" in the
/// AWS Systems Manager User Guide, and `aws:runShellScript`'s own step examples): a step
/// carries the `action` it performs and the `name` it is addressed by — the name a
/// `GetCommandInvocation` asks one step's results by and a runbook's `nextStep` routes to
/// ([`crate::state::automation::runbook`], which reads a step the same way). The action
/// comes first because it is what the step RUNS: a declaration carrying a name and no action
/// names a step that does nothing.
pub const REQUIRED_STEP_MEMBERS: &[&str] = &[STEP_MEMBER_ACTION, STEP_MEMBER_NAME];

/// How this service states that a step of the submitted body declares no `member`: fixed
/// text naming that member and the position the step's declaration ended at, both 1-based.
///
/// RECORDED BEHAVIOUR (corpus `simparity-wire-aws-v1`, fixture
/// `ssm-update-document-content-refusals`): an `UpdateDocument` whose content carries a step
/// with no `action` is refused `InvalidDocumentContent` carrying this sentence with the
/// position of that step in the submitted content. Nothing of the content itself is repeated
/// back — the sentence says which member is missing and where, not what the caller sent.
#[must_use]
pub fn missing_step_member_message(member: &str, line: usize, column: usize) -> String {
    format!("Missing \"{member}\" in step detail. at Line: {line}, Column: {column}")
}

/// How this service states that a step of the submitted body declares a COUNT that is no
/// positive integer: fixed text naming that member and the position its value lies at, both
/// 1-based — the same shape as the sentence above, which is the one family of step-detail
/// refusals.
///
/// RECORDED BEHAVIOUR: a `CreateDocument` whose Automation step declares a `maxAttempts` of
/// zero is refused `InvalidDocumentContent` carrying this sentence and a position suffix, and
/// nothing is stored under that name. The value itself is not repeated back — the sentence
/// says which member is not a count and where.
#[must_use]
pub fn not_a_positive_integer_message(member: &str, line: usize, column: usize) -> String {
    format!(
        "\"{member}\" is not a positive integer in step detail. at Line: {line}, Column: {column}"
    )
}

/// Where the body's own reading had reached when the top-level `schemaVersion` it declares
/// was judged, as a 1-based line and column, or `None` for content declaring none (or
/// content the parser cannot read, which [`super::parse_document_content`] has already
/// refused).
///
/// The value has to be READ before it can be judged, so the reading has moved on to the
/// token after it: that token's own position is this one. A body whose schema version is its
/// last member reaches the end of the mapping, which is that token.
#[must_use]
pub fn schema_version_position(content: &str) -> Option<(usize, usize)> {
    walk(content)?.schema_version_position
}

/// Why one of the steps `content` declares is no step Systems Manager could run, or `None`
/// when every step it declares carries the members a step is read by, each with a value that
/// member may hold.
///
/// Read over the parser's own event stream, so the position the refusal states is the
/// parser's rather than one computed from the bytes: the steps are the elements of the
/// top-level [`super::DOCUMENT_MAIN_STEPS`] sequence, the position reported for a step
/// missing a member is the one its declaration ENDS at, and the position reported for a
/// member whose value is no count is the value's own. Content the parser cannot read at all
/// is not this check's to refuse — [`super::parse_document_content`] has already
/// refused it — so a parse failure here yields `None`.
///
/// Only the FIRST such step is reported: the sentence states one member of one step, which
/// is what a caller corrects before the next is reached. A declaration MISSING a member is
/// reported before one whose value is unusable, because a step is read by its members first.
#[must_use]
pub fn step_detail_rejection(content: &str) -> Option<String> {
    let scan = walk(content)?;
    if let Some((member, line, column)) = scan.missing {
        return Some(missing_step_member_message(member, line, column));
    }
    let (member, line, column) = scan.not_a_count?;
    Some(not_a_positive_integer_message(member, line, column))
}

/// The walk over `content`'s event stream, or `None` for content this module does not walk
/// at all.
///
/// The PRE-FLIGHT bounds are applied here rather than trusted from the caller, so no path
/// reaches the parser without them: the loader descends once per nested collection, so the
/// content is first held to the documented size and to the nesting guard
/// ([`super::guard_document_content`], which measures the content's length, its flow openers
/// — whose count IS their depth bound — and each line's indentation), and the walk's own
/// stack is capped besides ([`MAX_WALK_DEPTH`]). Content outside those bounds is refused by
/// the body parse that owns the sentence for it, so nothing here needs to state one; the
/// same holds for content the parser cannot read at all.
fn walk(content: &str) -> Option<StepScan> {
    super::guard_document_content(content).ok()?;
    let mut scan = StepScan::default();
    Parser::new_from_str(content).load(&mut scan, false).ok()?;
    Some(scan)
}

/// How deep the walk's own stack of containers goes.
///
/// The deepest body this service reads at all ([`crate::state::MAX_DOCUMENT_DEPTH`]): a step
/// declaration is an element of a top-level sequence, so every frame this walk needs sits
/// within the first two, and nesting past the ceiling is COUNTED rather than pushed
/// ([`StepScan::unwalked`]) so the walk's memory cannot grow with a body's nesting.
const MAX_WALK_DEPTH: usize = crate::state::MAX_DOCUMENT_DEPTH;

/// One container the walk below is inside of.
enum Frame {
    /// A mapping, with whether the next scalar is a KEY of it, the key last read, and — for
    /// a mapping that IS a step declaration — the member names it has declared so far.
    Mapping {
        expect_key: bool,
        key: Option<String>,
        step_members: Option<BTreeSet<String>>,
    },
    /// A sequence, whose elements carry no keys.
    Sequence,
}

/// The walk over a body's event stream that finds the first step declaring less than a step
/// is read by, and the position that declaration ended at.
#[derive(Default)]
struct StepScan {
    /// The containers the walk is currently inside, outermost first.
    stack: Vec<Frame>,
    /// The depth of the top-level steps sequence, while the walk is inside it.
    steps_depth: Option<usize>,
    /// The first missing member found, with the 1-based line and column its step's
    /// declaration ended at.
    missing: Option<(&'static str, usize, usize)>,
    /// The first step member declaring a COUNT that is no positive integer, with the 1-based
    /// line and column of the value itself.
    not_a_count: Option<(&'static str, usize, usize)>,
    /// Whether the walk has just read the value of the body's top-level `schemaVersion`,
    /// so the NEXT event's position is the one its reading had reached.
    after_schema_version: bool,
    /// Where the reading had reached when the declared schema version was judged.
    schema_version_position: Option<(usize, usize)>,
    /// How many containers the walk is inside that it did NOT push, the ceiling
    /// ([`MAX_WALK_DEPTH`]) having been reached: counted so each one's close is counted off
    /// rather than popping a frame the walk still needs.
    unwalked: usize,
}

impl StepScan {
    /// Whether a container starting now is an ELEMENT of the top-level steps sequence.
    fn at_step_element(&self) -> bool {
        matches!(self.stack.last(), Some(Frame::Sequence))
            && self.steps_depth == Some(self.stack.len())
    }

    /// Whether a sequence starting now is the body's own top-level steps member.
    fn at_main_steps(&self) -> bool {
        self.stack.len() == 1
            && matches!(
                self.stack.last(),
                Some(Frame::Mapping { key: Some(key), expect_key: false, .. })
                    if key == super::DOCUMENT_MAIN_STEPS
            )
    }

    /// Note that the value the enclosing mapping was waiting for has been supplied, so the
    /// next scalar of that mapping is a key again.
    fn value_supplied(&mut self) {
        if let Some(Frame::Mapping { expect_key, .. }) = self.stack.last_mut() {
            *expect_key = true;
        }
    }

    /// Whether a container starting now is one the walk does not enter, the ceiling having
    /// been reached: counted here so its close is counted off again
    /// ([`StepScan::closed_unwalked`]).
    fn beyond_the_ceiling(&mut self) -> bool {
        let beyond = self.unwalked > 0 || self.stack.len() >= MAX_WALK_DEPTH;
        if beyond {
            self.unwalked = self.unwalked.saturating_add(1);
        }
        beyond
    }

    /// Whether the container closing now is one the walk did not enter.
    fn closed_unwalked(&mut self) -> bool {
        let unwalked = self.unwalked > 0;
        self.unwalked = self.unwalked.saturating_sub(1);
        unwalked
    }
}

impl MarkedEventReceiver for StepScan {
    fn on_event(&mut self, event: Event, mark: Marker) {
        // The position the body's reading had reached once the declared schema version was
        // read is the one the NEXT token carries, whatever kind of token that is.
        if self.after_schema_version {
            self.after_schema_version = false;
            self.schema_version_position =
                Some((mark.line(), mark.col().saturating_add(1)));
        }
        match event {
            Event::MappingStart(..) => {
                if self.beyond_the_ceiling() {
                    return;
                }
                let is_step = self.at_step_element();
                self.value_supplied();
                self.stack.push(Frame::Mapping {
                    expect_key: true,
                    key: None,
                    step_members: is_step.then(BTreeSet::new),
                });
            }
            Event::SequenceStart(..) => {
                if self.beyond_the_ceiling() {
                    return;
                }
                let is_steps = self.at_main_steps();
                self.value_supplied();
                self.stack.push(Frame::Sequence);
                if is_steps {
                    self.steps_depth = Some(self.stack.len());
                }
            }
            Event::Scalar(text, ..) => {
                if self.unwalked > 0 {
                    return;
                }
                let depth = self.stack.len();
                let mut read_schema_version = false;
                let mut not_a_count = false;
                if let Some(Frame::Mapping {
                    expect_key,
                    key,
                    step_members,
                }) = self.stack.last_mut()
                {
                    if *expect_key {
                        if let Some(declared) = step_members.as_mut() {
                            declared.insert(text.clone());
                        }
                        *key = Some(text);
                        *expect_key = false;
                    } else {
                        // The body's own `schemaVersion` is the one this walk locates: a
                        // member of that name nested inside a step or a parameter declares
                        // nothing about the body's schema.
                        read_schema_version =
                            depth == 1 && key.as_deref() == Some(SCHEMA_VERSION_MEMBER);
                        // A step's own count member is read where the step declares it: the
                        // value has to be a positive integer, so a zero, a negative number
                        // and anything that is no integer at all are each no count
                        // ([`not_a_positive_integer_message`]). Only a member of a STEP's own
                        // declaration is read this way, which is what `step_members` marks.
                        not_a_count = step_members.is_some()
                            && key.as_deref() == Some(STEP_MEMBER_MAX_ATTEMPTS)
                            && !text.parse::<i64>().is_ok_and(|count| count > 0);
                        *expect_key = true;
                    }
                }
                self.after_schema_version = read_schema_version;
                if not_a_count && self.not_a_count.is_none() {
                    self.not_a_count = Some((
                        STEP_MEMBER_MAX_ATTEMPTS,
                        mark.line(),
                        mark.col().saturating_add(1),
                    ));
                }
            }
            Event::Alias(_) => self.value_supplied(),
            Event::MappingEnd => {
                if self.closed_unwalked() {
                    return;
                }
                let closed = self.stack.pop();
                if let Some(Frame::Mapping {
                    step_members: Some(declared),
                    ..
                }) = closed
                {
                    if self.missing.is_none() {
                        if let Some(member) = REQUIRED_STEP_MEMBERS
                            .iter()
                            .find(|member| !declared.contains(**member))
                        {
                            self.missing =
                                Some((member, mark.line(), mark.col().saturating_add(1)));
                        }
                    }
                }
            }
            Event::SequenceEnd => {
                if self.closed_unwalked() {
                    return;
                }
                self.stack.pop();
                if self.steps_depth == Some(self.stack.len() + 1) {
                    self.steps_depth = None;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a body's refusal must name: the member no step declared, and the 1-based line
    /// and column that step's declaration ended at.
    type Fault<'a> = Option<(&'a str, usize, usize)>;

    /// RULE: every step of a body's top-level steps sequence declares the members a step is
    /// read by, and a body carrying one that does not is refused for the FIRST such step,
    /// naming the missing member and the position its declaration ended at.
    ///
    /// The rows differ along what the rule generalises over: which member is missing, which
    /// step of the sequence carries the fault, how the body is written (JSON on one line,
    /// JSON over several, YAML block style) and what else the step carries.
    #[test]
    fn a_step_declares_the_members_a_step_is_read_by() {
        // (case, the content, the member the refusal names, the position it reports)
        let rows: Vec<(&str, String, Fault<'_>)> = vec![
            (
                "a step carrying both members",
                r#"{"schemaVersion":"2.2","mainSteps":[{"name":"a","action":"aws:runShellScript"}]}"#
                    .to_string(),
                None,
            ),
            (
                "the only step declares no action",
                r#"{"mainSteps":[{"name":"a"}]}"#.to_string(),
                Some((STEP_MEMBER_ACTION, 1, 26)),
            ),
            (
                "the only step declares no name",
                r#"{"mainSteps":[{"action":"aws:runShellScript"}]}"#.to_string(),
                Some((STEP_MEMBER_NAME, 1, 45)),
            ),
            (
                "the SECOND step declares no action",
                r#"{"mainSteps":[{"name":"a","action":"aws:runShellScript"},{"name":"b"}]}"#
                    .to_string(),
                Some((STEP_MEMBER_ACTION, 1, 69)),
            ),
            (
                "a step over several lines",
                "{\n \"mainSteps\": [\n  {\n   \"name\": \"a\"\n  }\n ]\n}".to_string(),
                Some((STEP_MEMBER_ACTION, 5, 3)),
            ),
            (
                "a YAML body in block style",
                "schemaVersion: '2.2'\nmainSteps:\n- name: a\n".to_string(),
                Some((STEP_MEMBER_ACTION, 4, 1)),
            ),
            (
                "a body that declares no steps at all",
                r#"{"schemaVersion":"1.2","runtimeConfig":{"aws:runShellScript":{}}}"#.to_string(),
                None,
            ),
            (
                "a member of a step's own inputs is not a step",
                r#"{"mainSteps":[{"name":"a","action":"aws:runShellScript","inputs":{"runCommand":["echo"]}}]}"#
                    .to_string(),
                None,
            ),
        ];

        for (case, content, expected) in rows {
            let refusal = step_detail_rejection(&content);
            let wanted = expected
                .map(|(member, line, column)| missing_step_member_message(member, line, column));
            assert_eq!(
                refusal, wanted,
                "case {case:?}: {content} must be refused with {wanted:?}, got {refusal:?}"
            );
        }
    }

    /// RULE: the walk is BOUNDED before the parser is handed anything, so a body nesting
    /// collections to any depth ANSWERS rather than growing the walk: content past the
    /// guard's bound, or past what the parser itself reads, is refused by the body parse that
    /// owns the sentence for it, so this walk reports nothing at all for it — and a body the
    /// walk does read is refused for its missing member however deep the value beside it
    /// nests.
    ///
    /// The rows differ along the depth the body nests to: none, shallow, deeper than the
    /// walk's own ceiling, past the guard's opener bound, and far past it.
    #[test]
    fn a_deeply_nested_body_is_bounded_rather_than_walked() {
        let bound = crate::state::MAX_DOCUMENT_FLOW_OPENERS;
        // (how deep the value beside the step's name nests, whether the walk reads it)
        let rows: Vec<(usize, bool)> = vec![
            (1, true),
            (2, true),
            (16, true),
            (MAX_WALK_DEPTH * 4, false),
            (bound + 64, false),
            (bound * 4, false),
        ];

        for (depth, read) in rows {
            let nested = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
            // The step declares a name and no action, so a body the walk reads at all is
            // refused for its missing action.
            let content = format!(r#"{{"mainSteps":[{{"name":"a","inputs":{nested}}}]}}"#);
            let refusal = step_detail_rejection(&content);
            assert_eq!(
                refusal.is_some(),
                read,
                "case {depth} levels: a body the walk {} read must {} refused, got {refusal:?}",
                if read { "does" } else { "does not" },
                if read { "be" } else { "not be" }
            );
            if let Some(stated) = refusal {
                assert!(
                    stated.starts_with(&format!("Missing \"{STEP_MEMBER_ACTION}\" in step detail.")),
                    "case {depth} levels: the refusal names the missing member, got {stated:?}"
                );
            }
            assert_eq!(
                schema_version_position(&content),
                None,
                "case {depth} levels: a body declaring no schema version reports no position"
            );
        }
    }
}
