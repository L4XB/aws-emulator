// SPDX-License-Identifier: CC0-1.0

//! The SCHEMA of a metadata form type: which members the type declares, which of them it
//! marks as summarised, and how a form instance whose content document carries a member
//! the type does not declare is refused.
//!
//! A metadata form is an instance OF a form type, and the type's model is the schema of
//! that instance: `CreateFormType` takes a Smithy structure as the type's `model.smithy`
//! (smithy_query shape="Model" — `smithy` is the union's only member) and a read of the
//! type reports that same structure back, so the members the structure declares are the
//! members an instance may carry. Nothing in the model text is interpreted beyond those
//! member names and the TRAITS annotating them: the schema of a member's TARGET shape is
//! not part of a form type's stored model, so only the top level of a content document is
//! decided here.
//!
//! The service reports a document carrying an undeclared member as a schema violation
//! against the form's node of the schema ([`form_schema_node`]), and a violation is
//! refused BEFORE anything is stored, so a refused call leaves the store as it was.
//!
//! A time series form type also marks which of its members are SUMMARISED
//! ([`SUMMARY_MEMBER_TRAIT`]), and that marking is what decides the summary document of a
//! form instance ([`summary_content`]) — the projection of the stored content the
//! operations that report a summary of a data point serve.

use std::collections::BTreeSet;

/// The Smithy IDL keyword that opens the shape a form type's model declares — the only
/// shape kind a form's content is an instance of, since a form instance is a document of
/// named members.
const STRUCTURE_KEYWORD: &str = "structure";

/// How much of a form type's model text this reading looks at: the modelled ceiling of the
/// `smithy` member, 1..100000 CHARACTERS (smithy_query shape="Model"), counted the way
/// that constraint counts, so a whole stored model is read and nothing longer than one is.
///
/// The reading of the model is BOUNDED and iterative: it walks the text once, never
/// recurses on anything a caller controls, and gives up past [`MAX_MODEL_NESTING`] levels
/// of nesting — a model it cannot read states no member set, so the content of a form
/// naming it is checked against nothing rather than refused.
const MAX_MODEL_TEXT_LEN: usize = 100_000;

/// How deeply nested a model text this reading follows. Smithy nests a member's traits and
/// their arguments, which is a level or two; far past that the text is not a shape
/// declaration this reading can place members in.
const MAX_MODEL_NESTING: usize = 32;

/// How many shape bodies this reading keeps from one model text: a form type declares the
/// form's own structure and the shapes its members target, so a handful. A CHOSEN bound,
/// which exists so the reading of one model cannot grow the emulator's heap however the
/// text is written.
const MAX_MODEL_SHAPES: usize = 64;

/// The suffix DataZone's form type NAMES carry over the name of the form itself: the data
/// quality form type is `amazon.datazone.DataQualityResultFormType` and the form it
/// declares is `DataQualityResultForm`, so the schema node a content document is reported
/// against is the type's name without this suffix.
const FORM_TYPE_NAME_SUFFIX: &str = "Type";

/// The node of the schema a form's content document sits at, as a refusal names it: the
/// form type's own name, unqualified (the service's namespace is not part of the node) and
/// without the `Type` suffix a form TYPE's name carries over the form's
/// ([`FORM_TYPE_NAME_SUFFIX`]).
///
/// Derived from the `typeIdentifier` the request named and from nothing else, so the same
/// form type is reported under the same node on every call.
#[must_use]
pub fn form_schema_node(form_type_name: &str) -> String {
    let unqualified = unqualified_name(form_type_name);
    match unqualified.strip_suffix(FORM_TYPE_NAME_SUFFIX) {
        Some(form) if !form.is_empty() => form.to_string(),
        _ => unqualified.to_string(),
    }
}

/// A form type's own name, without the namespace a qualified `FormTypeIdentifier` carries:
/// the name the model declares the form's structure under, and the one reading of a type
/// name both the schema node and the model lookup go through.
#[must_use]
fn unqualified_name(form_type_name: &str) -> &str {
    form_type_name
        .split('.')
        .next_back()
        .unwrap_or(form_type_name)
}

/// The trait DataZone annotates a time series form type's SUMMARISED members with, as a
/// read of such a type reports it in its `model.smithy`: the members it marks are the ones
/// a summary of a data point of that form carries, and the members it does not mark are
/// served only by a read of the whole data point.
///
/// SOURCE: the trait is DataZone's own (it is not declared by the service model, which
/// models the form-type API rather than the traits a form type's model may use); it is the
/// annotation the user guide documents for the summarised attributes of a time series form
/// and the one the service's own data quality form type carries
/// ([`super::MANAGED_FORM_TYPES`]).
pub const SUMMARY_MEMBER_TRAIT: &str = "amazon.datazone#timeSeriesSummary";

/// The members the form type's model declares, when the model declares a structure to read
/// them from.
///
/// `None` for a model this reading cannot place a structure in — a model is stored exactly
/// as the create supplied it, so a text that declares no structure body states no member
/// set, and a content document is then checked against nothing. A model declaring several
/// structures is read at the one named after the form type (`expected_structure`), since
/// that is the shape the form is an instance of; the others are the targets its members
/// point at.
#[must_use]
pub fn declared_form_members(
    expected_structure: &str,
    model_smithy: &str,
) -> Option<BTreeSet<String>> {
    let body = form_structure_body(expected_structure, model_smithy)?;
    let mut members = BTreeSet::new();
    read_statements(body, |statement| {
        if let Some(member) = statement.member {
            members.insert(member.to_string());
        }
    })?;
    Some(members)
}

/// The members the form type's model marks as SUMMARISED ([`SUMMARY_MEMBER_TRAIT`]), when
/// the model declares a structure to read them from.
///
/// An EMPTY set for a readable model that marks none: the type then has no summarised
/// member, which is a member set the summary of its forms holds nothing from, as distinct
/// from the `None` of a model no member set at all could be read from.
#[must_use]
pub fn summary_form_members(
    expected_structure: &str,
    model_smithy: &str,
) -> Option<BTreeSet<String>> {
    let body = form_structure_body(expected_structure, model_smithy)?;
    let mut members = BTreeSet::new();
    read_statements(body, |statement| {
        if let Some(member) = statement.member {
            if statement.annotated_with(SUMMARY_MEMBER_TRAIT) {
                members.insert(member.to_string());
            }
        }
    })?;
    Some(members)
}

/// `content` as the SUMMARY document of the form type it is an instance of: the JSON
/// object holding just those of its members the type marks as summarised
/// ([`summary_form_members`]), each with the value the stored document carries for it.
///
/// `None` when there is nothing to project onto — a model no member set could be read from
/// ([`declared_form_members`]), or a content that is not a document of members — so the
/// stored content stands as it is instead of being replaced by a projection that was never
/// computed. A type that declares members but marks none as summarised projects onto the
/// EMPTY document, which is the summary of a form whose type summarises nothing.
#[must_use]
pub fn summary_content(form_type_name: &str, model_smithy: &str, content: &str) -> Option<String> {
    let summarised = summary_form_members(unqualified_name(form_type_name), model_smithy)?;
    let document: serde_json::Value = serde_json::from_str(content).ok()?;
    let members = document.as_object()?;
    let projected: serde_json::Map<String, serde_json::Value> = members
        .iter()
        .filter(|(member, _)| summarised.contains(member.as_str()))
        .map(|(member, value)| (member.clone(), value.clone()))
        .collect();
    serde_json::to_string(&serde_json::Value::Object(projected)).ok()
}

/// The body of the structure a form of this type is an instance of: the one named after the
/// form type, else the first the model declares (the others are the shapes its members
/// target).
fn form_structure_body<'a>(expected_structure: &str, model_smithy: &'a str) -> Option<&'a str> {
    let bodies = structure_bodies(model_smithy);
    Some(
        bodies
            .iter()
            .find(|(name, _)| *name == expected_structure)
            .or_else(|| bodies.first())?
            .1,
    )
}

/// The `ValidationException` message a form whose content document carries a member its
/// form type does not declare is refused with.
///
/// Fixed text apart from two substitutions, both read off the request: the node the form's
/// schema sits at ([`form_schema_node`], from the posted `typeIdentifier`) and the path of
/// the offending member inside the posted content. Nothing else about the request, the
/// caller or the store appears in it.
#[must_use]
pub fn undeclared_content_member_message(schema_node: &str, member_path: &str) -> String {
    format!(
        "$.{schema_node}.{member_path}: is not defined in the schema and the schema does \
         not allow additional properties"
    )
}

/// The refusal a form's `content` is due against the model of the form type it names, or
/// `None` when the content is one that model admits.
///
/// The content of a form is a JSON document of the form type's members, so a member the
/// type does not declare is refused ([`undeclared_content_member_message`]), naming the
/// FIRST such member. A content this reading cannot resolve a member set or a document of
/// members for — a model that declares no structure, or a content that is not a JSON
/// object — states no undeclared member, so it is left to the rest of the form's
/// resolution.
#[must_use]
pub fn content_schema_refusal(
    form_type_name: &str,
    model_smithy: &str,
    content: &str,
) -> Option<String> {
    let schema_node = form_schema_node(form_type_name);
    let declared = declared_form_members(unqualified_name(form_type_name), model_smithy)?;
    let document: serde_json::Value = serde_json::from_str(content).ok()?;
    let members = document.as_object()?;
    let undeclared = members.keys().find(|member| !declared.contains(*member))?;
    Some(undeclared_content_member_message(&schema_node, undeclared))
}

/// Every structure the model text declares, as `(name, body)` pairs in the order they are
/// declared — the body being what stands between the structure's own braces.
///
/// ONE forward pass: the cursor only ever moves past the keyword it has considered or past
/// the body it has read, the body is looked for at the first non-whitespace character
/// after the shape's name and nowhere further on, and the walk ends at the first body
/// nothing closes (every character past it stands inside it). So no character of the model
/// is scanned twice however the text is written, and at most [`MAX_MODEL_SHAPES`] bodies
/// are kept.
fn structure_bodies(model_smithy: &str) -> Vec<(&str, &str)> {
    let mut bodies = Vec::new();
    // A model longer than one the service stores is not read at all, so the work this
    // reading does is bounded by the member's own modelled ceiling, counted the way the
    // model's `@length` counts it.
    if model_smithy.chars().count() > MAX_MODEL_TEXT_LEN {
        return bodies;
    }
    let mut cursor = 0usize;
    while bodies.len() < MAX_MODEL_SHAPES {
        let Some(found) = model_smithy[cursor..].find(STRUCTURE_KEYWORD) else {
            break;
        };
        let at = cursor + found;
        cursor = at + STRUCTURE_KEYWORD.len();
        // The keyword stands on its own: a member or a shape name that merely ends in
        // these letters does not open a structure.
        if model_smithy[..at]
            .chars()
            .next_back()
            .is_some_and(|before| !before.is_whitespace())
        {
            continue;
        }
        let rest = &model_smithy[cursor..];
        let name_at = match rest.find(|c: char| !c.is_whitespace()) {
            Some(offset) if offset > 0 => offset,
            _ => continue,
        };
        let name_len = rest[name_at..]
            .find(|c: char| !is_name_char(c))
            .unwrap_or(rest.len() - name_at);
        if name_len == 0 {
            continue;
        }
        let name = &rest[name_at..name_at + name_len];
        let after_name = &rest[name_at + name_len..];
        // The body opens at the first character past the name that is not whitespace:
        // anything else standing there is not a shape body, and looking no further is what
        // keeps the walk forward-only.
        let Some(open) = after_name.find(|c: char| !c.is_whitespace()) else {
            break;
        };
        cursor += name_at + name_len + open;
        if !after_name[open..].starts_with('{') {
            continue;
        }
        let Some((body, read)) = braced_body(&after_name[open..]) else {
            break;
        };
        bodies.push((name, body));
        cursor += read;
    }
    bodies
}

/// What stands between the brace `text` opens with and the brace that closes it, with how
/// many bytes that span took (braces included) — or `None` when nothing closes it, or when
/// it nests deeper than [`MAX_MODEL_NESTING`].
///
/// A bracket inside a QUOTED span is text rather than nesting (a trait argument may carry
/// one), so quoted spans are skipped ([`Quoting`]).
fn braced_body(text: &str) -> Option<(&str, usize)> {
    let mut depth = 0usize;
    let mut quoting = Quoting::default();
    for (at, character) in text.char_indices() {
        if quoting.consumes(character) {
            continue;
        }
        match character {
            '{' | '[' | '(' => {
                depth += 1;
                if depth > MAX_MODEL_NESTING {
                    return None;
                }
            }
            '}' | ']' | ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some((&text[1..at], at + character.len_utf8()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Whether the scan is inside a quoted span of the model text, and whether the character
/// before it escaped the next one.
///
/// What a quoted span holds is TEXT — a documentation trait's argument, an enum value —
/// whatever brackets, separators or colons stand in it, so a reading of the model's own
/// structure walks past it rather than counting it.
#[derive(Debug, Default)]
struct Quoting {
    inside: bool,
    escaped: bool,
}

impl Quoting {
    /// Take the next character, answering whether the quoting state consumed it — i.e.
    /// whether it is part of a quoted span and so says nothing about the model's
    /// structure.
    fn consumes(&mut self, character: char) -> bool {
        if self.inside {
            if self.escaped {
                self.escaped = false;
            } else if character == '\\' {
                self.escaped = true;
            } else if character == '"' {
                self.inside = false;
            }
            return true;
        }
        if character == '"' {
            self.inside = true;
            return true;
        }
        false
    }
}

/// One statement of a structure's body: its whole text, and the member it declares when it
/// declares one.
///
/// A member is `name: Target`, optionally preceded by trait annotations; the statements are
/// separated by a newline or a comma, so a trait on a line of its own is a statement that
/// declares NO member and annotates the next one that does ([`Statement::annotated_with`]).
#[derive(Debug, Clone, Copy)]
struct Statement<'a> {
    text: &'a str,
    member: Option<&'a str>,
    /// The statements standing between the previous member and this one — a trait on a line
    /// of its own is one of them — so the traits ahead of a member are read with it. Filled
    /// by [`read_statements`], which is what sees the run.
    leading: &'a str,
}

impl<'a> Statement<'a> {
    /// Whether the traits annotating this statement's member apply `trait_id`: the traits in
    /// the statement itself, and those of the trait-only statements standing ahead of it.
    fn annotated_with(&self, trait_id: &str) -> bool {
        applies_trait(self.text, trait_id) || applies_trait(self.leading, trait_id)
    }
}

/// Hand every statement a structure's body holds to `read`, in the order the body declares
/// them, each with the run of trait-only statements standing ahead of it.
///
/// ONE pass over the body, keeping NOTHING: a reading of the body holds only what it takes
/// from a statement, so the memory one model costs is the member set it states and not the
/// text it is written in. A trait's own arguments are nested, so only a separator and a `:`
/// at the body's own level are read, and a body nesting deeper than [`MAX_MODEL_NESTING`]
/// states no statements at all (`None`), so the content of a form naming it is checked
/// against nothing. A quoted span is text, so nothing in it separates or nests
/// ([`Quoting`]).
fn read_statements<'a>(body: &'a str, mut read: impl FnMut(Statement<'a>)) -> Option<()> {
    let mut depth = 0usize;
    let mut statement_at = 0usize;
    // Where the run of statements that have declared no member since the last one did
    // begins, so each member's statement carries the traits standing ahead of it.
    let mut leading_at = 0usize;
    let mut colon_at: Option<usize> = None;
    let mut quoting = Quoting::default();
    for (at, character) in body.char_indices() {
        if quoting.consumes(character) {
            continue;
        }
        match character {
            '{' | '[' | '(' => {
                depth += 1;
                if depth > MAX_MODEL_NESTING {
                    return None;
                }
            }
            '}' | ']' | ')' => depth = depth.saturating_sub(1),
            ':' if depth == 0 && colon_at.is_none() => colon_at = Some(at),
            '\n' | ',' if depth == 0 => {
                let statement = statement_of(body, statement_at, leading_at, colon_at, at);
                if statement.member.is_some() {
                    leading_at = at + character.len_utf8();
                }
                read(statement);
                statement_at = at + character.len_utf8();
                colon_at = None;
            }
            _ => {}
        }
    }
    read(statement_of(
        body,
        statement_at,
        leading_at,
        colon_at,
        body.len(),
    ));
    Some(())
}

/// One statement of `body`, spanning `statement_at..end`, with the run of statements that
/// have declared no member since `leading_at` as the traits standing ahead of it.
fn statement_of(
    body: &str,
    statement_at: usize,
    leading_at: usize,
    colon_at: Option<usize>,
    end: usize,
) -> Statement<'_> {
    Statement {
        text: &body[statement_at..end],
        member: member_name(body, statement_at, colon_at),
        leading: &body[leading_at..statement_at],
    }
}

/// Whether `text` applies the trait `trait_id` — written as the id itself or with the
/// namespace the IDL lets a `use` statement drop, so `@amazon.datazone#aTrait` and
/// `@aTrait` are the same application.
///
/// A `@` inside a QUOTED span is text (a documentation trait may carry one), so quoted
/// spans are walked past rather than read as applications ([`Quoting`]).
fn applies_trait(text: &str, trait_id: &str) -> bool {
    let wanted = trait_shorthand(trait_id);
    let mut quoting = Quoting::default();
    for (at, character) in text.char_indices() {
        if quoting.consumes(character) {
            continue;
        }
        if character != '@' {
            continue;
        }
        let rest = &text[at + character.len_utf8()..];
        let len = rest
            .find(|c: char| !is_trait_id_char(c))
            .unwrap_or(rest.len());
        if len > 0 && trait_shorthand(&rest[..len]) == wanted {
            return true;
        }
    }
    false
}

/// A trait id's own name, without the namespace a qualified application carries: what an
/// application written with the namespace and one written without it have in common.
fn trait_shorthand(trait_id: &str) -> &str {
    let after_namespace = trait_id.rsplit('#').next().unwrap_or(trait_id);
    after_namespace
        .split('.')
        .next_back()
        .unwrap_or(after_namespace)
}

/// Whether `c` may appear in a trait's id — a shape id, i.e. a name, the `.` of a namespace
/// and the `#` that separates the two.
fn is_trait_id_char(c: char) -> bool {
    is_name_char(c) || c == '.' || c == '#'
}

/// The member one statement of a structure body declares: the last word before the
/// statement's own `:`, when that word is a member name.
fn member_name(body: &str, statement_at: usize, colon_at: Option<usize>) -> Option<&str> {
    let colon_at = colon_at?;
    let candidate = body[statement_at..colon_at].split_whitespace().next_back()?;
    (!candidate.is_empty()
        && candidate.chars().all(is_name_char)
        && candidate.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_'))
    .then_some(candidate)
}

/// Whether `c` may appear in a Smithy shape or member name (`\w`, as the model's own name
/// patterns spell it).
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_members_of_a_managed_form_type() {
        let data_quality = super::super::managed_form_type("amazon.datazone.DataQualityResultFormType")
            .expect("the service defines the data quality form type");
        let members = declared_form_members("DataQualityResultFormType", data_quality.model_smithy)
            .expect("its model declares a structure");
        assert_eq!(
            members.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["evaluations", "evaluationsCount", "passingPercentage"],
            "the declared members must be the ones the model annotates, got {members:?}"
        );
    }

    #[test]
    fn a_trait_with_arguments_does_not_hide_its_member() {
        let model = "structure Annotated {\n    @amazon.datazone#searchable(modes:[\"LEXICAL\"])\n    tableName: String\n\n    @required region: String\n}";
        let members =
            declared_form_members("Annotated", model).expect("the model declares a structure");
        assert_eq!(
            members.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["region", "tableName"],
            "a trait's arguments are not members, got {members:?}"
        );
    }

    /// The summarised members of a model are the ones its text ANNOTATES, however the
    /// annotation is written: on a line of its own, inline ahead of the member, beside
    /// another trait, or with the namespace a `use` statement lets the IDL drop. A trait
    /// NAME inside a quoted span is text, and a trait annotating one member does not reach
    /// the next.
    #[test]
    fn the_summarised_members_are_the_annotated_ones() {
        for (label, model, expected) in [
            (
                "the service's own data quality form type",
                super::super::managed_form_type("amazon.datazone.DataQualityResultFormType")
                    .expect("the service defines the data quality form type")
                    .model_smithy
                    .to_string(),
                vec!["evaluationsCount", "passingPercentage"],
            ),
            (
                "an annotation inline ahead of its member",
                "structure Inline {\n    @amazon.datazone#timeSeriesSummary rows: Integer\n    note: String\n}".to_string(),
                vec!["rows"],
            ),
            (
                "an annotation beside another trait",
                "structure Beside {\n    @amazon.datazone#searchable\n    @amazon.datazone#timeSeriesSummary\n    rows: Integer\n\n    note: String\n}".to_string(),
                vec!["rows"],
            ),
            (
                "the annotation written without its namespace",
                "structure Short {\n    @timeSeriesSummary\n    rows: Integer\n\n    note: String\n}".to_string(),
                vec!["rows"],
            ),
            (
                "members separated by commas",
                "structure Commas { @amazon.datazone#timeSeriesSummary rows: Integer, note: String }".to_string(),
                vec!["rows"],
            ),
            (
                "the trait NAME inside a documentation trait",
                "structure Quoted {\n    @documentation(\"not @amazon.datazone#timeSeriesSummary\")\n    rows: Integer\n}".to_string(),
                Vec::new(),
            ),
            (
                "a model that annotates nothing",
                "structure Plain {\n    rows: Integer\n}".to_string(),
                Vec::new(),
            ),
        ] {
            let structure = model
                .split_whitespace()
                .nth(1)
                .expect("the model names its structure")
                .to_string();
            let summarised = summary_form_members(&structure, &model)
                .unwrap_or_else(|| panic!("case {label:?}: the model declares a structure"));
            assert_eq!(
                summarised.iter().map(String::as_str).collect::<Vec<_>>(),
                expected,
                "case {label:?}: expected the summarised members {expected:?}, got {summarised:?}"
            );
        }
    }

    /// The summary document of a form instance holds exactly the members its type marks as
    /// summarised and that the stored content carries, in the order the stored document
    /// declares them — whatever else that document carries. Content there is nothing to
    /// project (not a document of members) states no projection, so the stored content
    /// stands.
    #[test]
    fn the_summary_document_holds_only_the_summarised_members() {
        let model = super::super::managed_form_type("amazon.datazone.DataQualityResultFormType")
            .expect("the service defines the data quality form type")
            .model_smithy;
        for (label, content, expected) in [
            (
                "every member of the form",
                "{\"evaluations\":[{\"status\":\"PASS\"}],\"passingPercentage\":100.0,\"evaluationsCount\":1}",
                Some("{\"passingPercentage\":100.0,\"evaluationsCount\":1}"),
            ),
            (
                "one summarised member only",
                "{\"evaluationsCount\":7}",
                Some("{\"evaluationsCount\":7}"),
            ),
            (
                "no summarised member at all",
                "{\"evaluations\":[]}",
                Some("{}"),
            ),
            ("an empty document", "{}", Some("{}")),
            ("content that is not a document of members", "not json", None),
        ] {
            assert_eq!(
                summary_content("amazon.datazone.DataQualityResultFormType", model, content)
                    .as_deref(),
                expected,
                "case {label:?}: expected the summary {expected:?}, got {:?}",
                summary_content("amazon.datazone.DataQualityResultFormType", model, content)
            );
        }
        // A type that declares members but marks none summarises to the empty document,
        // which is distinct from a model no member set could be read from at all.
        assert_eq!(
            summary_content(
                "QualityMetricsForm",
                "structure QualityMetricsForm {\n    score: Double\n}",
                "{\"score\":0.5}"
            )
            .as_deref(),
            Some("{}"),
            "a type that marks no member summarises to the empty document"
        );
        assert_eq!(
            summary_content("Unreadable", "", "{\"score\":0.5}"),
            None,
            "a model no member set could be read from states no projection"
        );
    }

    /// A bracket, a separator or a colon inside a QUOTED span is text, so it neither nests
    /// nor separates: the members declared after such a trait are still read, and a
    /// document carrying them is admitted rather than refused against a member set that
    /// stopped early.
    #[test]
    fn a_quoted_trait_argument_does_not_hide_the_members_after_it() {
        for (label, model) in [
            (
                "an unbalanced brace in a documentation trait",
                "structure Quoted {\n    @documentation(\"values like { or ( and a, comma: here\")\n    reading: Double\n\n    unit: String\n}",
            ),
            (
                "a bracket inside a trait's own list argument",
                "structure Quoted {\n    @amazon.datazone#searchable(modes:[\"(\"])\n    reading: Double\n\n    unit: String\n}",
            ),
            (
                "an escaped quote inside the argument",
                "structure Quoted {\n    @documentation(\"a \\\" then { \")\n    reading: Double\n\n    unit: String\n}",
            ),
        ] {
            let members =
                declared_form_members("Quoted", model).expect("the model declares a structure");
            assert_eq!(
                members.iter().map(String::as_str).collect::<Vec<_>>(),
                vec!["reading", "unit"],
                "case {label:?}: a quoted trait argument must not hide the members after it, got {members:?}"
            );
            assert!(
                content_schema_refusal("Quoted", model, "{\"reading\":1,\"unit\":\"C\"}").is_none(),
                "case {label:?}: a document of declared members must not be refused, got {:?}",
                content_schema_refusal("Quoted", model, "{\"reading\":1,\"unit\":\"C\"}")
            );
            assert_eq!(
                content_schema_refusal("Quoted", model, "{\"sensor\":\"probe\"}"),
                Some(undeclared_content_member_message("Quoted", "sensor")),
                "case {label:?}: an undeclared member must still be refused"
            );
        }
    }

    #[test]
    fn the_schema_node_drops_the_namespace_and_the_type_suffix() {
        for (form_type, expected) in [
            ("amazon.datazone.DataQualityResultFormType", "DataQualityResultForm"),
            ("amazon.datazone.GlueTableFormType", "GlueTableForm"),
            ("QualityMetricsForm", "QualityMetricsForm"),
            ("Type", "Type"),
        ] {
            assert_eq!(
                form_schema_node(form_type),
                expected,
                "case {form_type:?}: expected node {expected}, got {}",
                form_schema_node(form_type)
            );
        }
    }

    /// A model text this reading cannot place a structure in states no member set, so the
    /// content of a form naming it is left to the rest of the form's resolution instead of
    /// being refused against a schema that was never read. The rows are the ways a stored
    /// model text can be unreadable: empty, truncated mid-declaration, another shape kind,
    /// a body that is never closed, nesting past the bound, and a text far longer than the
    /// member's own ceiling.
    #[test]
    fn an_unreadable_model_states_no_member_set() {
        let deep = format!("structure Deep {{{}", "a: X { ".repeat(MAX_MODEL_NESTING + 2));
        let oversized = format!(
            "structure Big {{\n    member: String\n}}{}",
            " ".repeat(MAX_MODEL_TEXT_LEN)
        );
        for (label, model) in [
            ("an empty model", String::new()),
            ("a keyword with no shape", "structure".to_string()),
            ("a declaration cut off before its body", "structure Cut".to_string()),
            ("another shape kind", "list Names {\n    member: String\n}".to_string()),
            ("a body nothing closes", "structure Open {\n    a: String".to_string()),
            ("nesting past the bound", deep),
            ("a text longer than the ceiling", oversized),
            ("a text of only separators", ",,,\n\n:::".to_string()),
        ] {
            assert!(
                declared_form_members("Whatever", &model).is_none(),
                "case {label:?}: an unreadable model must state no member set, got {:?}",
                declared_form_members("Whatever", &model)
            );
            assert!(
                content_schema_refusal("Whatever", &model, "{\"anything\":1}").is_none(),
                "case {label:?}: nothing is refused against a model that was not read, got {:?}",
                content_schema_refusal("Whatever", &model, "{\"anything\":1}")
            );
        }
    }

    /// A content document this reading cannot take members from is not refused either: the
    /// rows are a content that is not JSON, one truncated mid-document, one that is a JSON
    /// value rather than an object, and one nested far deeper than any form's members.
    #[test]
    fn a_content_that_is_not_a_document_of_members_is_not_refused() {
        let model = "structure Readings {\n    reading: Double\n}";
        let deep = format!("{}{}", "[".repeat(5_000), "]".repeat(5_000));
        for (label, content) in [
            ("not JSON at all", "reading = 1".to_string()),
            ("a truncated document", "{\"reading\":".to_string()),
            ("a JSON value, not an object", "42".to_string()),
            ("a JSON list", "[{\"reading\":1}]".to_string()),
            ("a document nested past any parser's limit", deep),
        ] {
            assert!(
                content_schema_refusal("Readings", model, &content).is_none(),
                "case {label:?}: a content that is no document of members states no undeclared member, got {:?}",
                content_schema_refusal("Readings", model, &content)
            );
        }
        // And the member the model does declare is still read from a document that IS one.
        assert_eq!(
            content_schema_refusal("Readings", model, "{\"reading\":1,\"sensor\":\"probe\"}"),
            Some(undeclared_content_member_message("Readings", "sensor")),
            "an undeclared member of a readable document must be refused"
        );
    }
}
