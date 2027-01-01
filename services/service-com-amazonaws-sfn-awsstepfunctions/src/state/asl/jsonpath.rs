// SPDX-License-Identifier: CC0-1.0

//! JSONPath, as the Amazon States Language reads it: the paths a state selects data
//! with, the payload templates it builds documents with, and the comparators one
//! `Choice` rule decides on.
//!
//! One concern, split out of [`super`] so that the language's OTHER half — what a
//! definition is and what running one does — is read apart from how one path or one
//! template is evaluated. Every item is `pub(super)` and reached exactly as it was
//! before: the module root re-exports this file's items, so the walk
//! ([`super::walk`]) and the definition's own validation ([`super::diagnose`]) name
//! them unqualified through their `use super::*`.

use super::*;

/// [`payload_template`], carrying how deeply the template itself nests so the
/// descent is bounded by [`MAX_PAYLOAD_DEPTH`] rather than by the thread's stack, and
/// what the whole template may still build.
pub(super) fn render_template(
    node: &Value,
    input: &Value,
    context: &Value,
    depth: usize,
    budget: &mut TemplateBudget,
) -> Result<Value, Failure> {
    if depth > MAX_PAYLOAD_DEPTH {
        return Err(named(
            PARAMETER_PATH_ERROR,
            format!(
                "the payload template nests more than the {MAX_PAYLOAD_DEPTH} levels this service \
                 evaluates"
            ),
        ));
    }
    match node {
        Value::Object(members) => {
            // A member whose value the template RESOLVES is placed after the members it
            // writes as literals: the service builds the document by writing the
            // template's own members and then putting each resolved one, which moves it
            // behind them. Both groups keep the order the template writes them in, and
            // every member is evaluated in that same order, so a failure is reported for
            // the first member the template wrote that could not be resolved. A resolved
            // member whose name a LITERAL member of the same object also writes keeps
            // that literal's place, because it is the same member being written twice.
            let mut written = Map::with_capacity(members.len());
            let mut resolved = Vec::new();
            for (key, value) in members {
                budget.spend(key.len() + 3)?;
                match key.strip_suffix(".$") {
                    Some(stripped) => {
                        let text = value.as_str().ok_or_else(|| {
                            named(
                                PARAMETER_PATH_ERROR,
                                format!(
                                    "'{key}' must be a JSONPath or intrinsic-function string, not \
                                     {value}"
                                ),
                            )
                        })?;
                        let built = template_expression(key, text, input, context)?;
                        budget.spend(measure_payload(&built, UNNAMED_PRODUCER)?)?;
                        resolved.push((stripped.to_string(), built));
                    }
                    None => {
                        written.insert(
                            key.clone(),
                            render_template(value, input, context, depth + 1, budget)?,
                        );
                    }
                }
            }
            for (name, built) in resolved {
                written.insert(name, built);
            }
            Ok(Value::Object(written))
        }
        Value::Array(items) => {
            let mut rendered = Vec::with_capacity(items.len());
            for item in items {
                budget.spend(1)?;
                rendered.push(render_template(item, input, context, depth + 1, budget)?);
            }
            Ok(Value::Array(rendered))
        }
        other => {
            budget.spend(measure_payload(other, UNNAMED_PRODUCER)?)?;
            Ok(other.clone())
        }
    }
}

/// Evaluate the value of a `"<name>.$"` member of a payload template, saying which
/// member a path that selected nothing was written for.
///
/// A template member names the field it builds, so that is what the service reports a
/// path it could not resolve against: "The JSONPath '<path>' specified for the field
/// '<field>' could not be found in the input '<document>'". The document is the one the
/// path was evaluated against — the context object for a path that begins with `$$`,
/// the template's own input for every other — and it is reported WHOLE: showing what
/// the path was looked for in is what the message exists for, so nothing of it is
/// clipped here (the cause as a whole is held to the bytes the modelled `SensitiveCause`
/// carries). The state names itself around the diagnosis ([`names_its_state`]).
pub(super) fn template_expression(
    field: &str,
    text: &str,
    input: &Value,
    context: &Value,
) -> Result<Value, Failure> {
    if text.starts_with("States.") {
        return intrinsic(text, input, context);
    }
    select_optional(text, input, context)?.ok_or_else(|| {
        let searched = if is_context_path(text) { context } else { input };
        runtime(format!(
            "{CONTEXT_PATH_OPENING}{text}' specified for the field '{field}' could not be found in \
             the input '{}'",
            reported_document(searched)
        ))
    })
}

/// Evaluate the value of a `"<name>.$"` member: a path or an intrinsic function.
pub(super) fn expression(text: &str, input: &Value, context: &Value) -> Result<Value, Failure> {
    if text.starts_with("States.") {
        return intrinsic(text, input, context);
    }
    select(text, input, context)
}

/// Evaluate a JSONPath against the state's input, or against the context object when
/// it begins with `$$`.
///
/// A path the document does not carry a value for is the state's own failure, reported
/// with [`no_results_for_path`] — which the state that evaluated it names itself
/// around ([`diagnosed`]) — whatever the document along the path looks like: SEARCHING a
/// path is not applying anything to the document, so a step that reached a value carrying
/// no members selected nothing exactly as a step the document does not carry did. The
/// conflict [`REFERENCE_PATH_CONFLICT_ERROR`] reports belongs to a reference path being
/// APPLIED to the document — a result PLACED through one ([`set_at_reference_path`]) and
/// the items a `Map` state READS through one ([`select_reference_path`]), each of which
/// applies the path's steps rather than searching for them.
pub(super) fn select(path: &str, input: &Value, context: &Value) -> Result<Value, Failure> {
    match select_optional(path, input, context)? {
        Some(value) => Ok(value),
        None => Err(runtime(no_results_for_path(path))),
    }
}

/// [`select`], telling a value the document does not carry (`Ok(None)`) apart from a
/// path this service REFUSES (`Err`).
///
/// ASL's presence and type tests (`IsPresent`, `IsNull`, …) are the only comparators
/// defined for a path the input may not carry, so they are the only caller that reads
/// the `None`: a path the service refuses stays a failure there too, exactly as it is
/// under every other comparator.
pub(super) fn select_optional(
    path: &str,
    input: &Value,
    context: &Value,
) -> Result<Option<Value>, Failure> {
    // "paths that begin with $$ ... are evaluated against the Context Object", with
    // the first `$` naming that object and the rest being the path into it.
    if is_context_path(path) {
        return select_path(&path[1..], context);
    }
    // A path whose first term is `$<name>` reads the VARIABLE of that name — the
    // values an `Assign` stored ([`variable_reference`]) — and the rest of it selects
    // a place inside that value, exactly as it would inside the state's own data. A
    // variable nothing reaching this state assigned carries no value, so such a path
    // selects nothing, which is the same answer a path the document does not carry
    // gives.
    if let Some((name, into)) = variable_reference(path) {
        // Reading a variable is work the definition asked for, exactly as evaluating a
        // path into the state's own data is: the text is charged here, so a reference
        // the scope does not carry is not a free leaf ([`select_path`] charges the rest).
        if !spend_work(u64::try_from(path.len()).unwrap_or(u64::MAX)) {
            return Err(out_of_work());
        }
        let Some(value) = scoped_variable(name) else {
            return Ok(None);
        };
        return select_path(&format!("${into}"), &value);
    }
    match path.strip_prefix('$') {
        Some(_) => select_path(path, input),
        None => Err(runtime(format!(
            "'{path}' is not a JSONPath: a path begins with '$'"
        ))),
    }
}

/// Read the value a REFERENCE PATH names, APPLYING the path's steps to the document one
/// at a time.
///
/// A reference path is "a Path with syntax limited so that it can identify only a single
/// node", and such a path is APPLIED to the document rather than searched in it: a MEMBER
/// step is applied to an object and an INDEX step to an array, so a step that reaches a
/// value of neither kind cannot be applied at all. That is the conflict
/// [`REFERENCE_PATH_CONFLICT_ERROR`] reports — the same failure, worded the same way
/// ([`unable_to_apply_step`]), as the step of a path a result is PLACED through
/// ([`set_at_reference_path`]), and no retrier or catcher takes either over
/// ([`super::errors_match`]).
///
/// A step naming a place the document does not carry — a member of an object that does
/// not hold it, an index past the end of an array — is the same conflict: applying a step
/// is not searching for it, so there is nothing to apply the rest of the path to. Only a
/// text that is no reference path at all is left to the reading itself ([`select`]).
pub(super) fn select_reference_path(
    path: &str,
    input: &Value,
    context: &Value,
) -> Result<Value, Failure> {
    if let Some(conflict) = unappliable_step(path, input, context) {
        return Err(named(REFERENCE_PATH_CONFLICT_ERROR, conflict));
    }
    select(path, input, context)
}

/// The conflict the first step of `path` that cannot be APPLIED to the value it reaches
/// words, and `None` where every step of it applies — which includes a text that is no
/// reference path at all, reported by the reading itself ([`select`]).
///
/// The document is the one the path is evaluated against, chosen exactly as
/// [`select_optional`] chooses it: the context object for a path that begins with `$$`,
/// the value of the variable a path names one of, and the state's own data for every
/// other.
fn unappliable_step(path: &str, input: &Value, context: &Value) -> Option<String> {
    if let Some((name, into)) = variable_reference(path) {
        // A variable nothing assigned carries no value at all, so no step of the path was
        // applied to anything.
        let value = scoped_variable(name)?;
        return conflicted_step(&format!("${into}"), &value);
    }
    match is_context_path(path) {
        true => conflicted_step(&path[1..], context),
        false => conflicted_step(path, input),
    }
}

/// [`unappliable_step`] against ONE document: the steps are followed from its root, and
/// the first that cannot be applied to the value it reaches is the one reported — a member
/// of a value that is not an object or that does not carry it, an index of a value that is
/// not an array or that the array does not reach.
///
/// Whichever step that is, the document the diagnosis names is the one the path was
/// APPLIED TO — `root`, whole — rather than the value the traversal had reached when the
/// step failed ([`unable_to_apply_step`]).
///
/// The walk is bounded by the path's own segments ([`MAX_PATH_SEGMENTS`], which
/// [`reference_segments`] holds every path to) and reads the document without copying any
/// of it.
fn conflicted_step(expression: &str, root: &Value) -> Option<String> {
    let segments = reference_segments(expression).ok()?;
    let mut cursor = root;
    for segment in &segments {
        cursor = match segment {
            Segment::Key(key) => match cursor.as_object().and_then(|members| members.get(key)) {
                // The step applies: the value it named is where the next one is applied.
                Some(held) => held,
                None => return Some(unable_to_apply_step(key, root)),
            },
            Segment::Index(index) => match cursor.as_array().and_then(|items| items.get(*index)) {
                Some(held) => held,
                None => return Some(unable_to_apply_step(&index.to_string(), root)),
            },
            // A reference path carries no selector over the members of a value, so none of
            // these is a segment of one ([`reference_segments`], which refuses each).
            Segment::Wildcard | Segment::Filter(_) | Segment::Descendant => return None,
        };
    }
    None
}

/// Whether `path` is evaluated against the context object rather than against the
/// state's data: "paths that begin with $$ ... are evaluated against the Context
/// Object."
pub(super) fn is_context_path(path: &str) -> bool {
    path.starts_with("$$")
}

/// Whether `text` is a path the Amazon States Language can READ — judged by the same
/// reading an evaluation performs ([`select_optional`]), so text a field is written with
/// is accepted here exactly when a run of that field would resolve it as a path.
///
/// A path's SYNTAX is a fact about the text alone: which document it is evaluated
/// against and whether that document carries the place it names are not. So the three
/// openings the language gives a path are resolved here and the rest of the text is split
/// into the segments the service follows ([`path_segments`]): the context object (`$$`,
/// whose first mark names that object), a variable (`$<name>`, whose first term names the
/// variable and whose remainder selects inside its value, [`variable_reference`]), and the
/// state's own data (`$`). Text that opens with the mark and carries something no segment
/// can be read out of names no node of any document, whatever that document turns out to
/// be, so a field written with it is a defect of the submitted definition rather than a
/// failure to report once per execution.
pub(super) fn parses_as_a_path(text: &str) -> bool {
    if is_context_path(text) {
        return path_segments(&text[1..]).is_ok();
    }
    if let Some((_, into)) = variable_reference(text) {
        return path_segments(&format!("${into}")).is_ok();
    }
    path_segments(text).is_ok()
}

/// Evaluate `expression` against `root` as the Amazon States Language reads a PATH.
///
/// The expression is a CALLER's, so what it may ask for is bounded BEFORE the engine
/// evaluates it: it must be no longer than [`MAX_PATH_CHARS`] and it must be a path this
/// service follows — `$`, `.name`, `['name']`, `[index]`, `[*]`, and at most
/// [`MAX_DEEP_SCANS`] `..`, at most [`MAX_PATH_SEGMENTS`] of them ([`path_segments`]). A
/// union or a slice would multiply the node list by its own length and is refused.
///
/// What such a path SELECTS is one node or several, and which of the two is the path's
/// own shape: a path of single-node segments alone is a REFERENCE path ("a Path with
/// syntax limited so that it can identify only a single node"), so it answers the one
/// node it names and the absence of one; a path carrying the WILDCARD names every node
/// its segments match, so it answers the LIST of those nodes in document order — which
/// is the value a field that takes a Path (an `InputPath`, an `OutputPath`, a payload
/// template's `"<name>.$"`) is given. A `ResultPath` is a reference path by the
/// language's own definition, and is read as one wherever it is applied
/// ([`set_at_reference_path`]).
///
/// The guard is STRUCTURAL, not textual: the engine is handed [`canonical_path`]'s
/// rendering of the segments the parse produced, never the caller's own text, so no
/// syntax the parse does not produce can reach the engine however the caller's text would
/// otherwise have parsed. The node list such a path builds is bounded by the document it
/// is evaluated against — a state's data, which this service bounds at
/// [`MAX_PAYLOAD_BYTES`] — because a selecting segment names at most one node per value
/// that document carries and at most [`MAX_DEEP_SCANS`] of its segments is a deep scan.
/// What the evaluation may cost is therefore charged BEFORE the engine runs it, from that
/// document's own size, and the nodes it really built are charged after as well
/// ([`work_meter`]).
pub(super) fn select_path(expression: &str, root: &Value) -> Result<Option<Value>, Failure> {
    if expression.len() > MAX_PATH_CHARS {
        return Err(runtime(format!(
            "a path of {} bytes is longer than the {MAX_PATH_CHARS} this service evaluates",
            expression.len()
        )));
    }
    // Parsing the path and following its segments is work the definition asked for, and
    // a single-node path identifies one node, so what it costs is the length of the path
    // itself ([`work_meter`]); a selecting path's own nodes are charged below.
    if !spend_work(u64::try_from(expression.len()).unwrap_or(u64::MAX)) {
        return Err(out_of_work());
    }
    let segments = path_segments(expression).map_err(|why| {
        runtime(format!(
            "'{expression}' is not a path this service evaluates: {why}"
        ))
    })?;
    // A path that selects a LIST is charged what it MAY cost before the engine is asked
    // for anything: a selecting segment names at most one node per value the document
    // carries, which its byte count bounds, so the work the whole evaluation may do is
    // that count once per selecting segment. An oversized or too deeply nested document
    // is charged the ceiling this service bounds one at, so the charge is never lower
    // than what the engine could build from it.
    if selects_many(&segments) {
        let document = counted_bytes(root, MAX_PAYLOAD_BYTES).unwrap_or(MAX_PAYLOAD_BYTES);
        let selecting = segments.iter().filter(|segment| selects_many(::std::slice::from_ref(segment))).count();
        let may_cost = u64::try_from(document)
            .unwrap_or(u64::MAX)
            .saturating_mul(u64::try_from(selecting).unwrap_or(u64::MAX));
        if !spend_work(may_cost) {
            return Err(out_of_work());
        }
    }
    let canonical = canonical_path(&segments);
    let parsed = JsonPath::parse(&canonical).map_err(|error| {
        runtime(format!(
            "'{expression}' is not a JSONPath this service can evaluate: {error}"
        ))
    })?;
    let nodes = parsed.query(root);
    if selects_many(&segments) {
        if !spend_work(u64::try_from(nodes.len()).unwrap_or(u64::MAX)) {
            return Err(out_of_work());
        }
        // The path selects a LIST, so the value is that list however many nodes matched:
        // one that matched none selected the list of no nodes rather than nothing at all.
        return Ok(Some(Value::Array(
            nodes.into_iter().cloned().collect::<Vec<Value>>(),
        )));
    }
    match nodes.len() {
        1 => Ok(nodes.first().cloned()),
        // The document does not carry this path, which is an ANSWER for ASL's
        // presence and type tests and a failure for every other comparator.
        0 => Ok(None),
        many => Err(runtime(format!(
            "the path '{expression}' selected {many} values, and a reference path must select \
             exactly one"
        ))),
    }
}

/// Whether `segments` name a list of nodes rather than one node: a path carrying the
/// wildcard or a filter does, and a path of single-node segments alone does not.
///
/// Read by the definition's own validation as well as by the evaluation here
/// ([`super::diagnose`]): a field the language declares as a REFERENCE PATH may not carry
/// such a selector, which is judged where the definition is submitted.
pub(super) fn selects_many(segments: &[Segment]) -> bool {
    segments.iter().any(|segment| {
        matches!(
            segment,
            Segment::Wildcard | Segment::Filter(_) | Segment::Descendant
        )
    })
}

/// One segment of a path.
pub(super) enum Segment {
    Key(String),
    Index(usize),
    /// The wildcard (`[*]`, `.*`): every member of the object, or every entry of the
    /// array, the segment is applied to. A path carrying one selects a LIST
    /// ([`select_path`]), so it is no segment of a REFERENCE path
    /// ([`reference_segments`]).
    Wildcard,
    /// A FILTER selector (`[?(@.Name == 'bucket')]`): the members of the value the
    /// segment is applied to whose own value compares as the expression says
    /// ([`Filter`]). It selects a LIST as the wildcard does, so it is no segment of a
    /// reference path either.
    Filter(Filter),
    /// The DESCENDANT step (`..`), which applies the segment written after it to the
    /// value it is applied to AND to every value nested inside it — "the deep scan",
    /// `$..name`. It selects a LIST like the two above, so it is no segment of a
    /// reference path; and it is never the LAST segment of a path, because what it names
    /// is where the next segment is applied ([`segments_of`]).
    Descendant,
}

/// The ONE comparison a filter selector this service follows makes: what it reads out of
/// each member of the value the selector is applied to, the comparison it makes, and the
/// literal it compares against.
///
/// A filter is evaluated over the members of the ONE value its segment is applied to, so
/// what it costs is the size of that value — bounded, as a wildcard's node list is, by
/// the document the path is evaluated against ([`select_path`]). What it may compare is
/// held to this one shape for the same reason the other selectors are held to theirs: a
/// comparison of a RELATIVE path against a LITERAL reads one value per member and
/// answers, while an expression over two paths, a function or a conjunction of them
/// would walk the document again per member.
pub(super) struct Filter {
    /// The segments of the relative path (`@`, `@.Name`, `@['a'][0]`) the comparison
    /// reads out of each member; empty for `@` itself, the member as a whole.
    at: Vec<Segment>,
    /// The comparison the expression wrote, as the JSONPath operator it is.
    comparison: &'static str,
    /// The literal the comparison is against.
    literal: Value,
}

/// Split a reference path (`$`, `$.a.b`, `$['a'][0]`) into its segments.
///
/// A reference path is "a Path with syntax limited so that it can identify only a single
/// node", which is what the language's `ResultPath` is: the WILDCARD, a FILTER and the
/// DESCENDANT step are therefore refused here, in every form they are written in, as a
/// comma-separated union already is — each names a list of nodes rather than one place. A
/// field that takes a PATH reads the same text through [`path_segments`] instead, where
/// those selectors are segments of their own.
pub(super) fn reference_segments(path: &str) -> Result<Vec<Segment>, String> {
    let segments = path_segments(path)?;
    if selects_many(&segments) {
        return Err(format!(
            "'{path}' carries a selector over the members of a value, and a reference path names \
             one place rather than a list of them"
        ));
    }
    Ok(segments)
}

/// Split a PATH (`$`, `$.a.b`, `$['a'][0]`, `$.a[*].b`, `$.a[?(@.b == 'c')]`) into its
/// segments.
///
/// The path text comes from a definition the model bounds only at 1 MiB, so the
/// number of segments is capped at [`MAX_PATH_SEGMENTS`]: a path names a place, or the
/// places one selector spans, in a document — so it is short, and a longer one is
/// refused rather than walked.
///
/// A segment is one of four things: a name or an index, which names exactly ONE place; a
/// WILDCARD, which names the members of the one value it is applied to; a FILTER, which
/// names the members of that value its own comparison holds for ([`Filter`]); or the
/// DESCENDANT step, which applies the selector after it at every depth of that value and
/// which a path may carry at most [`MAX_DEEP_SCANS`] of. So the node list a path builds is
/// bounded by the document it is evaluated against — while a comma-separated union and a
/// slice are refused in both the `.name` and the `['name']` form, since each would select
/// a list of nodes whose length neither the path text nor the document bounds.
pub(super) fn path_segments(path: &str) -> Result<Vec<Segment>, String> {
    segments_of(path, Nesting::Outer)
}

/// Whether the path being split is the one a field was written with, or the RELATIVE one
/// inside a filter's own comparison.
///
/// What it decides is that a filter's comparison reads a path of plain segments: so this
/// split descends into a filter's own text exactly ONCE, whatever a caller nests, and the
/// parse cannot be walked into this thread's stack by a path that nests selectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nesting {
    Outer,
    InAFilter,
}

/// [`path_segments`], told whether it is splitting the path a field was written with or
/// the relative path inside a filter ([`Nesting`]).
fn segments_of(path: &str, nesting: Nesting) -> Result<Vec<Segment>, String> {
    let mut rest = path
        .strip_prefix('$')
        .ok_or_else(|| format!("'{path}' is not a path: one begins with '$'"))?;
    let mut segments = Vec::new();
    while !rest.is_empty() {
        if segments.len() >= MAX_PATH_SEGMENTS {
            return Err(format!(
                "'{path}' names more than the {MAX_PATH_SEGMENTS} path segments this \
                 service follows"
            ));
        }
        // The DESCENDANT step: `..` applies the selector written after it at every depth
        // of the value it is applied to. The step is a segment of its own, so the
        // selector after it is read exactly as the same selector written without it —
        // the bare member name of `$..name`, and the subscript of `$..[*]`.
        if let Some(tail) = rest.strip_prefix(DESCENDANT) {
            if tail.is_empty() {
                return Err(format!(
                    "'{path}' ends in '{DESCENDANT}', and the deep scan names where the \
                     selector after it is applied"
                ));
            }
            // ONE deep scan per path ([`MAX_DEEP_SCANS`]): a second one is applied to
            // every node the first selected, which multiplies the node list by the
            // document instead of being bounded by it, so it is refused here as a union
            // or a slice is — before the engine is handed anything.
            if segments
                .iter()
                .filter(|segment| matches!(segment, Segment::Descendant))
                .count()
                >= MAX_DEEP_SCANS
            {
                return Err(format!(
                    "'{path}' carries more than the {MAX_DEEP_SCANS} deep scan this service \
                     follows"
                ));
            }
            segments.push(Segment::Descendant);
            // A subscript is read from its own `[`, and a bare name through the `.` the
            // step's second character already is.
            rest = match tail.starts_with('[') {
                true => tail,
                false => &rest[1..],
            };
            continue;
        }
        if let Some(tail) = rest.strip_prefix('.') {
            // A `.` written BEFORE a subscript is a separator and names nothing of its
            // own (`$.['a']`, `$.[0]`): what names the place is the subscript after it,
            // read exactly as the same subscript written without the dot.
            if tail.starts_with('[') {
                rest = tail;
                continue;
            }
            let end = tail
                .find(['.', '['])
                .unwrap_or(tail.len());
            let (name, tail) = tail.split_at(end);
            if name.is_empty() {
                return Err(format!("'{path}' carries an empty member name"));
            }
            // `.*` is the wildcard written in the dot form: every member of the value it
            // is applied to.
            if name == WILDCARD {
                segments.push(Segment::Wildcard);
                rest = tail;
                continue;
            }
            if name.contains(SELECTOR_CHARS) {
                return Err(format!(
                    "'{path}' carries the member name '{name}', and a path names one member, or \
                     the wildcard, rather than a list of them"
                ));
            }
            // The DOT form spells a member name as the identifier it is, and the BRACKET
            // form is the one that reads a name the shorthand cannot spell: a name carrying
            // WHITESPACE is such a name, so text writing one after the dot names no member
            // of any document — it is the bracket form, written without its brackets.
            if name.contains(char::is_whitespace) {
                return Err(format!(
                    "'{path}' carries the member name '{name}' after a '.', and the shorthand \
                     spells a name without whitespace: a name carrying it is read in brackets"
                ));
            }
            segments.push(Segment::Key(name.to_string()));
            rest = tail;
            continue;
        }
        if let Some(tail) = rest.strip_prefix('[') {
            // The subscript ends at the first `]` OUTSIDE a quoted string, because a
            // quoted member name and a filter's own literal may carry one.
            let end = closing_bracket(tail)
                .ok_or_else(|| format!("'{path}' has an unclosed '['"))?;
            let (inside, tail) = tail.split_at(end);
            rest = &tail[1..];
            let inside = inside.trim();
            if inside == WILDCARD {
                segments.push(Segment::Wildcard);
                continue;
            }
            // `?` opens a FILTER expression over the members of the value this segment is
            // applied to — in the path a field was written with. A filter's own
            // comparison reads a path of plain segments, so one written inside that
            // relative path names no selector this service follows.
            if inside.starts_with(FILTER) {
                if nesting == Nesting::InAFilter {
                    return Err(format!(
                        "'{path}' carries the filter '{inside}', and a filter's comparison reads a \
                         member of each entry rather than another filter"
                    ));
                }
                segments.push(Segment::Filter(filter_of(path, inside)?));
                continue;
            }
            // A subscript opening with a quote names a MEMBER, and the name is the quoted
            // string itself ([`quoted_member`]): the bracket form is how the language
            // writes a name the dot shorthand cannot spell, so a `,`, a quote of the other
            // kind or a `*` INSIDE the string is a character of that member's name. Text
            // that is not ONE quoted string — a string nothing closes, or one followed by
            // more text — is a UNION of names, which selects as many nodes as it lists: it
            // names neither one place nor the members of one value, so it is no segment of
            // a path this service follows, whatever the outer quotes suggest.
            if inside.starts_with('\'') || inside.starts_with('"') {
                let Some(name) = quoted_member(inside) else {
                    return Err(format!(
                        "'{path}' carries the subscript '{inside}', and a path names one member, \
                         or the wildcard, rather than a list of them"
                    ));
                };
                segments.push(Segment::Key(name));
                continue;
            }
            let index = inside.parse::<usize>().map_err(|_| {
                format!(
                    "'{path}' carries the subscript '{inside}', which is neither a quoted member \
                     name, an array index, the wildcard nor a filter"
                )
            })?;
            segments.push(Segment::Index(index));
            continue;
        }
        return Err(format!(
            "'{path}' is not a path: a segment is either '.name' or '[...]'"
        ));
    }
    Ok(segments)
}

/// What a REFERENCE PATH's own parse says about a subscript of `path` that no reference
/// path may carry, or `None` when every subscript it writes is one.
///
/// A reference path "can identify only a single node", so a subscript of one names a
/// member or a position and never a SELECTOR over the members of a value: the wildcard, a
/// filter, a union and a slice are each outside it. What the service states about such a
/// subscript is which characters one may open with ([`REFERENCE_PATH_SUBSCRIPT`], RECORDED
/// text), so the diagnosis is about the `[` that could not be read and not about the whole
/// path.
///
/// Read off the path's TEXT, subscript by subscript through the same quote-aware matcher
/// the parse uses ([`closing_bracket`]), because that is what the diagnosis is about: a
/// subscript nothing closes is no subscript at all, and text carrying none says nothing
/// here — a definition writing one of those is left to the state that APPLIES the path,
/// which reports what it could not do with it ([`set_at_reference_path`]).
pub(super) fn reference_path_subscript(path: &str) -> Option<&'static str> {
    let mut rest = path;
    while let Some(opened) = rest.find('[') {
        let tail = &rest[opened + 1..];
        let end = closing_bracket(tail)?;
        let inside = tail[..end].trim();
        let names_one_place = inside.starts_with('\'')
            || inside.starts_with('"')
            || inside.starts_with('[')
            || (!inside.is_empty() && inside.bytes().all(|byte| byte.is_ascii_digit()));
        if !names_one_place {
            return Some(REFERENCE_PATH_SUBSCRIPT);
        }
        rest = &tail[end..];
    }
    None
}

/// What the service states about a subscript a reference path may not carry: the
/// characters one may open with.
///
/// RECORDED text, word for word, and the whole of what the diagnosis says — WHICH field
/// carried the path is what the diagnostic's own location names.
const REFERENCE_PATH_SUBSCRIPT: &str = "'[' must be followed by ' or '['";

/// What a REFERENCE PATH's own parse says about the character `path` writes after the
/// root marker it opens with, or `None` when the path opens as one.
///
/// A reference path selects in the data it is written from, so the only things that may
/// follow its root marker are the two ways the language steps into a value — a `.`
/// naming a member and a `[` opening a subscript — or nothing at all, which is the root
/// itself. Any other character makes the text the NAME it reads as (`$myvar` names a
/// variable, which is a value of its own and not a node of the data) rather than a step
/// into the data, so no run could place a value through it.
///
/// Read only where the language takes a RAW reference path ([`super::diagnose`]'s
/// `REFERENCE_PATH_FIELDS`): a member the language RESOLVES a path at may name a variable
/// instead, so the character after the marker is open there. The counterpart of
/// [`reference_path_subscript`] and of the root diagnosis
/// ([`super::REFERENCE_PATH_ROOT_DIAGNOSIS`]): that one is about a path with no opening at
/// all, this one about what was written after the opening.
pub(super) fn reference_path_opening(path: &str) -> Option<&'static str> {
    let rest = path.strip_prefix('$')?;
    let opens_a_step = rest.is_empty() || rest.starts_with('.') || rest.starts_with('[');
    (!opens_a_step).then_some(REFERENCE_PATH_OPENING)
}

/// What the service states about a reference path whose root marker is followed by
/// something that steps nowhere: the two characters one may be followed by.
///
/// RECORDED text, word for word, and the whole of what the diagnosis says — WHICH field
/// carried the path is what the diagnostic's own location names, and the submitted text
/// is not quoted into it.
const REFERENCE_PATH_OPENING: &str = "Initial '$' must be followed by '.' or '['";

/// What a REFERENCE PATH's own parse says about a STEP of `path` written outside a
/// subscript that names more than one node, or `None` when every step it writes names one.
///
/// A reference path "can identify only a single node in a JSON structure", so the steps it
/// writes between its subscripts name ONE member each: the deep scan ([`DESCENDANT`]), which
/// applies what follows it at every depth, and the wildcard ([`WILDCARD`]), which names
/// every member of the value it is applied to, each name a LIST instead — text no run could
/// place a value through. The diagnosis NAMES the step it could not admit, which is the one
/// variable part of it, and the FIRST such step of the path is the one reported: one field
/// is one problem to fix.
///
/// Read off the path's own text step by step, so a `*` or a `.` inside a QUOTED member name
/// (`$['a.b']`, `$['*']`) is a character of that name rather than a step, and a subscript is
/// left to the reading of subscripts ([`reference_path_subscript`], which states which
/// characters one may open with): the two diagnoses are about different parts of a path, and
/// this one is about the steps written outside them.
pub(super) fn reference_path_step(path: &str) -> Option<&'static str> {
    let mut rest = path.strip_prefix('$')?;
    while !rest.is_empty() {
        if rest.starts_with(DESCENDANT) {
            return Some(DESCENDANT);
        }
        if let Some(tail) = rest.strip_prefix('[') {
            // A subscript nothing closes is no subscript, and says nothing here.
            let end = closing_bracket(tail)?;
            rest = &tail[end + 1..];
            continue;
        }
        let Some(tail) = rest.strip_prefix('.') else {
            // Anything else after the root marker is what the OPENING diagnosis is about.
            return None;
        };
        let end = tail.find(['.', '[']).unwrap_or(tail.len());
        let (named, after) = tail.split_at(end);
        if named == WILDCARD {
            return Some(WILDCARD);
        }
        rest = after;
    }
    None
}

/// What the service states about a step of a reference path that names more than one node:
/// that the step is illegal, and the step itself.
///
/// RECORDED text. The step is quoted as the path writes it — it is the subject of the
/// sentence — and nothing else of the submitted value reaches the caller through it: WHICH
/// field carried the path is what the diagnostic's own location names.
pub(super) fn illegal_step_diagnosis(step: &str) -> String {
    format!("Illegal '{step}'")
}

/// The member name the subscript `inside` names, read as the quoted string it opens with:
/// the characters up to the matching quote, with a backslash escape standing for the
/// character written after it — so a quote, a comma or a wildcard mark inside the string
/// is a character of the name, which is what the bracket form is written for.
///
/// `None` when the text is not ONE quoted string: a string nothing closes, or one followed
/// by further text, which is how a UNION of names is written (`['a','b']`) and which names
/// a list of nodes rather than one member.
fn quoted_member(inside: &str) -> Option<String> {
    let mut characters = inside.chars();
    let quote = characters.next()?;
    let mut name = String::new();
    loop {
        match characters.next()? {
            '\\' => name.push(characters.next()?),
            character if character == quote => break,
            character => name.push(character),
        }
    }
    characters.next().is_none().then_some(name)
}

/// Where the subscript `tail` opened closes: the `]` that matches it — outside a quoted
/// string, whose own escapes are read as the string carries them, and outside any
/// subscript nested in it, which is what a filter's own relative path carries
/// (`?(@['key'] == 'a')`). `None` for a subscript nothing closes.
fn closing_bracket(tail: &str) -> Option<usize> {
    let bytes = tail.as_bytes();
    let mut quote: Option<u8> = None;
    let mut nested = 0usize;
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        match quote {
            Some(_) if byte == b'\\' => at += 1,
            Some(opened) if byte == opened => quote = None,
            Some(_) => {}
            None if byte == b'\'' || byte == b'"' => quote = Some(byte),
            None if byte == b'[' => nested += 1,
            None if byte == b']' => match nested {
                0 => return Some(at),
                _ => nested -= 1,
            },
            None => {}
        }
        at += 1;
    }
    None
}

/// The FILTER the subscript `inside` writes (`?(@.Name == 'bucket')`, `?@.Name == 1`), or
/// why it is not one this service follows.
///
/// `path` is the whole path, which every refusal names so a cause says which path carried
/// the expression.
fn filter_of(path: &str, inside: &str) -> Result<Filter, String> {
    let expression = inside
        .strip_prefix(FILTER)
        .unwrap_or(inside)
        .trim();
    // A filter's expression may be written inside one pair of parentheses, which is the
    // form the AWS SDKs' own examples write: `?(@.a == 'b')` and `?@.a == 'b'` are the
    // same expression.
    let expression = expression
        .strip_prefix('(')
        .and_then(|open| open.strip_suffix(')'))
        .unwrap_or(expression)
        .trim();
    let (at, comparison) = comparison_in(expression).ok_or_else(|| {
        format!(
            "'{path}' carries the filter '{inside}', and a filter this service follows compares a \
             member of each entry against a literal"
        )
    })?;
    let (read, literal) = expression.split_at(at);
    let literal = literal_of(path, inside, &literal[comparison.len()..])?;
    let read = read.trim().strip_prefix(RELATIVE).ok_or_else(|| {
        format!(
            "'{path}' carries the filter '{inside}', whose comparison reads something other than \
             a member of each entry ('{RELATIVE}')"
        )
    })?;
    // What the comparison READS out of each entry is a path into that entry, so it is the
    // same reading as a path into the state's own data — and it must name ONE value, or
    // there is nothing to compare: a selector over the entry's own members is refused
    // here as it is in a reference path, and a filter nested in it is refused by the split
    // itself ([`Nesting`]).
    let at = segments_of(&format!("${read}"), Nesting::InAFilter).map_err(|why| {
        format!("'{path}' carries the filter '{inside}', whose comparison reads {why}")
    })?;
    if selects_many(&at) {
        return Err(format!(
            "'{path}' carries the filter '{inside}', whose comparison reads a selector over the \
             members of each entry rather than one value of it"
        ));
    }
    Ok(Filter {
        at,
        comparison,
        literal,
    })
}

/// Where the comparison of the filter expression `expression` is, and which comparison it
/// is; `None` for an expression carrying none.
///
/// The scan skips what a quoted string carries, so an operator written inside a literal is
/// part of that literal.
fn comparison_in(expression: &str) -> Option<(usize, &'static str)> {
    let bytes = expression.as_bytes();
    let mut quote: Option<u8> = None;
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        match quote {
            Some(_) if byte == b'\\' => {
                at += 2;
                continue;
            }
            Some(opened) if byte == opened => quote = None,
            Some(_) => {}
            None if byte == b'\'' || byte == b'"' => quote = Some(byte),
            None if byte.is_ascii() => {
                if let Some(comparison) = COMPARISONS
                    .iter()
                    .find(|comparison| expression[at..].starts_with(**comparison))
                {
                    return Some((at, comparison));
                }
            }
            None => {}
        }
        at += 1;
    }
    None
}

/// The literal the filter `inside` of `path` compares against: a quoted string, a number,
/// a flag or null — the JSON values a comparison is written against.
fn literal_of(path: &str, inside: &str, text: &str) -> Result<Value, String> {
    let text = text.trim();
    let refused = || {
        format!(
            "'{path}' carries the filter '{inside}', whose comparison is against '{text}' rather \
             than against a literal string, number, flag or null"
        )
    };
    if let Some(quoted) = text
        .strip_prefix('\'')
        .and_then(|value| value.strip_suffix('\''))
        .or_else(|| {
            text.strip_prefix('"')
                .and_then(|value| value.strip_suffix('"'))
        })
    {
        return unescaped(quoted).map(Value::String).ok_or_else(refused);
    }
    match text {
        "true" => Ok(Value::Bool(true)),
        "false" => Ok(Value::Bool(false)),
        "null" => Ok(Value::Null),
        number => number
            .parse::<::serde_json::Number>()
            .map(Value::Number)
            .map_err(|_| refused()),
    }
}

/// `quoted`, the inside of a filter's quoted literal, as the text it stands for: the two
/// quotes and the backslash are the escapes such a literal carries. `None` for text
/// carrying an escape this does not read, which is a literal rather than a value.
fn unescaped(quoted: &str) -> Option<String> {
    let mut text = String::with_capacity(quoted.len());
    let mut characters = quoted.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            text.push(character);
            continue;
        }
        match characters.next() {
            Some(escaped @ ('\\' | '\'' | '"')) => text.push(escaped),
            _ => return None,
        }
    }
    Some(text)
}

/// The comparisons a filter expression may be written with, longest first so `<=` is not
/// read as `<`: the JSONPath operators, which are the comparisons the language's own
/// `Choice` rules make too.
const COMPARISONS: &[&str] = &["==", "!=", "<=", ">=", "<", ">"];

/// What opens a filter expression inside a subscript.
const FILTER: &str = "?";

/// What a filter's comparison reads each member of the value it is applied to by.
const RELATIVE: &str = "@";

/// The subscript that names every member of the value it is applied to.
const WILDCARD: &str = "*";

/// The step that applies the selector after it at every depth of the value it is applied
/// to: "the deep scan" `..`.
const DESCENDANT: &str = "..";

/// The most deep scans ONE path may carry.
///
/// EMULATOR BOUND on the work a path may ask for, and the reason the node list a path
/// builds stays bounded by the document it is evaluated against: a deep scan names every
/// value nested in the one it is applied to, so a SECOND one is applied to every node the
/// first selected and the list grows by a factor of the document per step rather than
/// being held to it. One step keeps the total bounded by the document's own size, which
/// this service bounds ([`MAX_PAYLOAD_BYTES`]) and charges before the engine runs
/// ([`select_path`]). A path carrying more is refused by the parse ([`segments_of`]), as a
/// union and a slice are.
const MAX_DEEP_SCANS: usize = 1;

/// The characters a member name of a path may not carry, because each one turns a
/// selector of one member into one that selects a list the path text does not bound: the
/// union separator `,` and the two quotes a union's members are written in. The wildcard
/// `*` is here too, so a name is the one member it spells: the wildcard is read as the
/// whole subscript it is ([`path_segments`]) rather than as part of a name.
pub(super) const SELECTOR_CHARS: &[char] = &['*', ',', '\'', '"'];

/// The canonical path for `segments`: `$['name'][0][*][?@['a'] == 'b']`, with every
/// member name quoted and every quote and backslash inside it escaped.
///
/// This is the ONLY expression handed to the JSONPath engine. The caller's path text
/// is parsed into segments and then WRITTEN OUT again from them, so the engine
/// evaluates a path this module produced rather than one a caller wrote: a text that
/// would otherwise have parsed as a union, a slice or a filter over anything but one
/// member of each entry cannot reach it, and the node list it builds is bounded by the
/// segments the parse counted over the document they are applied to.
pub(super) fn canonical_path(segments: &[Segment]) -> String {
    let mut path = String::from("$");
    write_segments(&mut path, segments);
    path
}

/// Write `segments` onto `path`, which already carries what they are applied to: the
/// root for a whole path, and the entry a filter's comparison reads out of.
fn write_segments(path: &mut String, segments: &[Segment]) {
    for segment in segments {
        match segment {
            Segment::Key(key) => {
                path.push_str("['");
                path.push_str(&quoted_text(key));
                path.push_str("']");
            }
            Segment::Index(index) => {
                path.push('[');
                path.push_str(&index.to_string());
                path.push(']');
            }
            Segment::Wildcard => path.push_str("[*]"),
            // The descendant step stands before the selector it applies, which every
            // branch here writes in its BRACKETED form — `$..['name']`, `$..[0]`,
            // `$..[*]`, `$..[?…]` — each of them a descendant segment of RFC 9535.
            Segment::Descendant => path.push_str(".."),
            Segment::Filter(filter) => {
                path.push_str("[?");
                path.push_str(RELATIVE);
                write_segments(path, &filter.at);
                path.push(' ');
                path.push_str(filter.comparison);
                path.push(' ');
                path.push_str(&written_literal(&filter.literal));
                path.push(']');
            }
        }
    }
}

/// `text` as the inside of a single-quoted JSONPath string: every quote and backslash
/// escaped, so the text stands for itself rather than closing the literal.
fn quoted_text(text: &str) -> String {
    let mut written = String::with_capacity(text.len());
    for character in text.chars() {
        if character == '\\' || character == '\'' {
            written.push('\\');
        }
        written.push(character);
    }
    written
}

/// The literal `value` as a filter's comparison is written against it: a string in single
/// quotes, and every other JSON value as its own text.
fn written_literal(value: &Value) -> String {
    match value {
        Value::String(text) => format!("'{}'", quoted_text(text)),
        other => other.to_string(),
    }
}

/// `raw` with `result` placed at the reference path `path`.
///
/// "If the ResultPath matches an item in the state's input, only that input item is
/// overwritten", and a path the input does not carry yet is created.
///
/// The two ways this fails are different failures, and the language names each: a text
/// that is not a reference path at all was applied to nothing
/// ([`RESULT_PATH_ERROR`]), while a reference path whose segments CONFLICT with the
/// document it names a place in — a member of a value that is not an object, an index
/// of a value that is not an array — is the conflict
/// [`REFERENCE_PATH_CONFLICT_ERROR`] reports, which ends the execution wherever it is
/// raised ([`errors_match`]).
pub(super) fn set_at_reference_path(raw: &Value, path: &str, result: Value) -> Result<Value, Failure> {
    let segments = reference_segments(path).map_err(|why| named(RESULT_PATH_ERROR, why))?;
    let mut target = raw.clone();
    assign(&mut target, &segments, result, raw)
        .map_err(|why| named(REFERENCE_PATH_CONFLICT_ERROR, why))?;
    Ok(target)
}

/// Place `result` at `segments` within `target`, creating the objects it names.
///
/// A segment that names no place in the document it is applied to is the conflict the
/// language reports ([`unable_to_apply_step`]): the step itself, and `applied_to` — the
/// document the path as a whole was applied to, which the caller holds before anything of
/// it is walked, rather than the value the descent had reached when the step failed.
///
/// Every segment names ONE place, because a result is placed through a REFERENCE path
/// ([`set_at_reference_path`]) — the only caller, whose parse refuses a selector over the
/// members of a value ([`reference_segments`]): a wildcard and a filter name those members
/// rather than a place to put one, so neither reaches here for any path and each is
/// reported as the step it is.
///
/// Walked ITERATIVELY, so the descent costs no stack: the path's segment count is a
/// caller's choice, and [`MAX_PATH_SEGMENTS`] bounds the WORK rather than having to
/// bound the recursion depth.
pub(super) fn assign(
    target: &mut Value,
    segments: &[Segment],
    result: Value,
    applied_to: &Value,
) -> Result<(), String> {
    let mut cursor = target;
    for segment in segments {
        cursor = match segment {
            Segment::Wildcard => return Err(unable_to_apply_step(WILDCARD, applied_to)),
            Segment::Descendant => return Err(unable_to_apply_step(DESCENDANT, applied_to)),
            Segment::Filter(_) => return Err(unable_to_apply_step(FILTER, applied_to)),
            Segment::Key(key) => {
                if cursor.is_null() {
                    *cursor = Value::Object(Map::new());
                }
                if !cursor.is_object() {
                    return Err(unable_to_apply_step(key, applied_to));
                }
                let Some(object) = cursor.as_object_mut() else {
                    return Err(unable_to_apply_step(key, applied_to));
                };
                object.entry(key.clone()).or_insert(Value::Null)
            }
            Segment::Index(index) => {
                // The conflict is worded from the IMMUTABLE reading of the document,
                // before the slot is taken mutably: an index of a value that is not an
                // array, and one the array does not carry, each name no place in it.
                let conflicted = match cursor.as_array() {
                    Some(items) if *index < items.len() => None,
                    _ => Some(unable_to_apply_step(&index.to_string(), applied_to)),
                };
                if let Some(conflict) = conflicted {
                    return Err(conflict);
                }
                let Some(slot) = cursor
                    .as_array_mut()
                    .and_then(|items| items.get_mut(*index))
                else {
                    return Err(unable_to_apply_step(&index.to_string(), applied_to));
                };
                slot
            }
        };
    }
    *cursor = result;
    Ok(())
}

/// The diagnosis for a reference-path STEP that names no place in the document it was
/// applied to: the step as the path wrote it, and that document as this service reports
/// it ([`reported_document`]).
///
/// It is what a `ResultPath` the state's result cannot be placed through reports
/// ([`REFERENCE_PATH_CONFLICT_ERROR`]): a member of a value that is not an object, an
/// index of a value that is not an array.
///
/// `applied_to` is the WHOLE document the path expression was applied to — the state's
/// input for the paths read out of it, the document a result is placed into for a
/// `ResultPath` — and never the sub-document the descent had narrowed to when the step
/// failed: what the diagnosis is for is telling the author which document lacked the
/// step, so a path that is legal against the document's own shape must not be shown as
/// having been applied to a value nested inside it.
fn unable_to_apply_step(step: &str, applied_to: &Value) -> String {
    format!(
        "Unable to apply step \"{step}\" to input {}",
        reported_document(applied_to)
    )
}

// ---------------------------------------------------------------------------
// Choice conditions
// ---------------------------------------------------------------------------

/// Whether one choice rule matches.
pub(super) fn condition_matches(
    rule: &Map<String, Value>,
    input: &Value,
    context: &Value,
) -> Result<bool, Failure> {
    condition_matches_at(rule, input, context, 1)
}

/// [`condition_matches`] for one rule — or one nested `And`/`Or`/`Not` condition —
/// carrying how deeply the condition tree nests, so the descent is bounded by
/// [`MAX_EXPRESSION_DEPTH`] rather than by the thread's stack: the tree is a
/// caller's, in a definition bounded only in bytes.
pub(super) fn condition_matches_at(
    rule: &Map<String, Value>,
    input: &Value,
    context: &Value,
    depth: usize,
) -> Result<bool, Failure> {
    if depth > MAX_EXPRESSION_DEPTH {
        return Err(runtime(format!(
            "a choice rule nests conditions more than the {MAX_EXPRESSION_DEPTH} levels this \
             service evaluates"
        )));
    }
    // Every NODE of the tree is charged, not only the paths and the globs its leaves
    // evaluate: the leaf count of an `And`/`Or` tree is the PRODUCT of its breadth over
    // its depth, each of which is bounded on its own, and a leaf can be answered without
    // reading any document at all (a presence test over a variable nothing assigned). So
    // the traversal itself is what bounds the tree ([`work_meter`]).
    if !spend_work(1) {
        return Err(out_of_work());
    }
    if let Some(conditions) = rule.get("And") {
        for condition in nested_conditions(conditions, "And")? {
            if !condition_matches_at(condition, input, context, depth + 1)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    if let Some(conditions) = rule.get("Or") {
        for condition in nested_conditions(conditions, "Or")? {
            if condition_matches_at(condition, input, context, depth + 1)? {
                return Ok(true);
            }
        }
        return Ok(false);
    }
    if let Some(condition) = rule.get("Not") {
        let condition = condition
            .as_object()
            .ok_or_else(|| runtime("'Not' must carry a single condition object".to_string()))?;
        return Ok(!condition_matches_at(condition, input, context, depth + 1)?);
    }

    let variable = rule
        .get("Variable")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            runtime("a choice rule must carry a string 'Variable' and one comparator".to_string())
        })?;
    let (operator, operand) = rule
        .iter()
        // The members that are not comparators: the path the rule tests, where it
        // sends the execution, the comment it carries, and the variables it assigns
        // on the way there ("you can use Assign in a Choice rule").
        .find(|(key, _)| !matches!(key.as_str(), "Variable" | "Next" | "Comment" | "Assign"))
        .ok_or_else(|| {
            runtime(format!(
                "the choice rule on '{variable}' carries no comparator"
            ))
        })?;
    compare(operator, variable, operand, input, context)
}

/// The condition objects of an `And`/`Or` member.
pub(super) fn nested_conditions<'a>(
    node: &'a Value,
    member: &str,
) -> Result<Vec<&'a Map<String, Value>>, Failure> {
    let items = node.as_array().filter(|items| !items.is_empty()).ok_or_else(|| {
        runtime(format!("'{member}' must carry a non-empty array of conditions"))
    })?;
    if items.len() > MAX_CHOICE_RULES {
        return Err(runtime(format!(
            "'{member}' carries {} conditions, more than the {MAX_CHOICE_RULES} this service \
             evaluates",
            items.len()
        )));
    }
    items
        .iter()
        .map(|item| {
            item.as_object().ok_or_else(|| {
                runtime(format!("every condition of '{member}' must be a JSON object"))
            })
        })
        .collect()
}

/// Evaluate one comparator of a choice rule.
///
/// Two kinds of problem are told apart here. A STRUCTURAL defect of the definition —
/// a comparator name the language does not define, an operand that is not a JSONPath
/// string for a `*Path` comparator, a path this service refuses — fails the execution,
/// because the rule says nothing that can be decided. A judgement about the DATA does
/// not: ASL's typed comparators are type-strict and never coerce (the service "doesn't
/// attempt to match a numeric field to a string value"), so a rule whose operands are
/// not of the type it compares simply does NOT match, and the `And`/`Or`/`Not` around
/// it and the rules after it go on being evaluated — down to the state's `Default`.
pub(super) fn compare(
    operator: &str,
    variable: &str,
    operand: &Value,
    input: &Value,
    context: &Value,
) -> Result<bool, Failure> {
    // The presence and type tests are the only comparators ASL defines for a path the
    // input may not carry at all, so they are answered before the variable is read.
    if let Some(test) = operator.strip_prefix("Is") {
        let expected = operand.as_bool().ok_or_else(|| {
            runtime(format!("'{operator}' must be compared against a boolean"))
        })?;
        // A path this service REFUSES is a failure here too; only a value the
        // document does not carry is the absence these tests are defined for.
        let value = select_optional(variable, input, context)?;
        let holds = match (test, &value) {
            ("Present", value) => value.is_some(),
            (_, None) => false,
            ("Null", Some(value)) => value.is_null(),
            ("Numeric", Some(value)) => value.is_number(),
            ("String", Some(value)) => value.is_string(),
            ("Boolean", Some(value)) => value.is_boolean(),
            ("Timestamp", Some(value)) => value
                .as_str()
                .is_some_and(|text| iso_millis(text).is_ok()),
            (other, _) => {
                return Err(runtime(format!(
                    "'Is{other}' is not a comparator this service evaluates"
                )));
            }
        };
        return Ok(holds == expected);
    }

    let value =
        select(variable, input, context).map_err(|failure| choice_path_failure(failure, variable))?;
    let (family, operand) = match operator.strip_suffix("Path") {
        Some(family) => {
            let path = operand.as_str().ok_or_else(|| {
                runtime(format!("'{operator}' must be given a JSONPath string"))
            })?;
            let operand = select(path, input, context)
                .map_err(|failure| choice_path_failure(failure, path))?;
            // The `*Path` form READS this comparator's own operand out of the
            // document, so the value it selects has to be one the comparator can read
            // as an operand at all: no comparator reads one from null, and the
            // timestamp families read an instant out of a STRING. A path that selects
            // such a value leaves the rule undecidable — reported as the KIND of
            // unreadable value it selected ([`unreadable_operand`]) — rather than
            // deciding it does not match, which is what a value of a type the family
            // merely does not compare (a numeral written as a string under a numeric
            // comparator) is.
            if let Some(diagnosis) = unreadable_operand(family, &operand, path) {
                return Err(runtime(diagnosis));
            }
            (family, operand)
        }
        None => (operator, operand.clone()),
    };

    let undefined = || {
        runtime(format!(
            "'{operator}' is not a comparator this service evaluates"
        ))
    };
    if let Some(comparison) = family.strip_prefix("String") {
        // "StringMatches […] a string that may contain one or more wildcards": the
        // only comparator of this family that is not one of the four orderings.
        if comparison == "Matches" {
            // Type-strict: only a string is a candidate for a string comparator, and a
            // value of any other type is simply not matched.
            let (Some(text), Some(pattern)) = (value.as_str(), operand.as_str()) else {
                return Ok(false);
            };
            return glob_matches(pattern, text);
        }
        let comparison = Comparison::named(comparison).ok_or_else(undefined)?;
        let (Some(left), Some(right)) = (value.as_str(), operand.as_str()) else {
            return Ok(false);
        };
        return Ok(comparison.holds_for(utf16_order(left, right)));
    }
    if let Some(comparison) = family.strip_prefix("Numeric") {
        let comparison = Comparison::named(comparison).ok_or_else(undefined)?;
        let (Some(left), Some(right)) = (value.as_f64(), operand.as_f64()) else {
            return Ok(false);
        };
        let Some(order) = left.partial_cmp(&right) else {
            return Ok(false);
        };
        return Ok(comparison.holds_for(order));
    }
    if let Some(comparison) = family.strip_prefix("Boolean") {
        // `BooleanEquals` is the whole family: the language defines no ordering over
        // booleans.
        if comparison != "Equals" {
            return Err(undefined());
        }
        let (Some(left), Some(right)) = (value.as_bool(), operand.as_bool()) else {
            return Ok(false);
        };
        return Ok(left == right);
    }
    if let Some(comparison) = family.strip_prefix("Timestamp") {
        let comparison = Comparison::named(comparison).ok_or_else(undefined)?;
        let (Some(left), Some(right)) = (value.as_str(), operand.as_str()) else {
            return Ok(false);
        };
        // A string that is no ISO 8601 timestamp is not a value of the type this
        // family compares either, so it does not match rather than failing the run.
        let (Ok(left), Ok(right)) = (iso_millis(left), iso_millis(right)) else {
            return Ok(false);
        };
        return Ok(comparison.holds_for(left.cmp(&right)));
    }
    Err(undefined())
}

/// Why the value a `Choice` comparator's `*Path` operand selected at `path` is one that
/// comparator cannot READ as its operand, or `None` where it can.
///
/// `family` is the comparator without its `Path` suffix, which is the family that
/// decides what reading an operand means: the timestamp families compare the instants
/// their operands denote, and an instant is written as a string, so a value of any
/// other type names no instant to compare against. Null is no operand for any family:
/// it is the absence of a value rather than a value of some type.
///
/// The two are told APART in the diagnosis, as the service tells them apart: a null is
/// a value the document carries and nothing can be compared with
/// ([`null_comparator_value_at_path`]), while a value of another type is one the
/// comparator cannot read at that path ([`invalid_comparator_value_at_path`]) — and a
/// path that selected nothing at all is the third of the three
/// ([`invalid_choice_condition_path`], reported where the path is resolved). Each names
/// one authoring mistake, so a reader acting on the cause can tell them apart.
fn unreadable_operand(family: &str, operand: &Value, path: &str) -> Option<String> {
    if operand.is_null() {
        return Some(null_comparator_value_at_path(path));
    }
    if family.starts_with("Timestamp") && !operand.is_string() {
        return Some(invalid_comparator_value_at_path(path));
    }
    None
}

/// How this service ORDERS two strings: by UTF-16 CODE UNIT, which is the collation the
/// `String*` comparators of a `Choice` rule decide on.
///
/// A string is ordered by the units of its UTF-16 encoding rather than by the scalar
/// values of its characters, and the two orders DISAGREE: a character outside the basic
/// multilingual plane is encoded as a surrogate pair, whose leading unit sits in the
/// surrogate block (`U+D800`..`U+DFFF`) and therefore below every scalar above it, so
/// such a character sorts BELOW a character of a higher scalar value that the encoding
/// writes as one unit. Ordering by scalar value would invert the comparison for every
/// supplementary-plane operand, and a `Choice` would take a branch the definition does
/// not dictate.
///
/// The encoding is read off the maintained one ([`str::encode_utf16`]) and compared unit
/// by unit, so nothing here decodes or re-encodes text of its own.
pub(super) fn utf16_order(left: &str, right: &str) -> std::cmp::Ordering {
    left.encode_utf16().cmp(right.encode_utf16())
}

/// One of the five comparisons ASL's `String*`, `Numeric*` and `Timestamp*` comparator
/// families each define, read from the comparator's own suffix.
#[derive(Clone, Copy, Debug)]
pub(super) enum Comparison {
    Equals,
    LessThan,
    LessThanEquals,
    GreaterThan,
    GreaterThanEquals,
}

impl Comparison {
    /// The comparison `suffix` names, or `None` when the language defines none by that
    /// name — which is a comparator this service cannot evaluate rather than a
    /// comparison that holds for nothing.
    pub(super) fn named(suffix: &str) -> Option<Self> {
        match suffix {
            "Equals" => Some(Self::Equals),
            "LessThan" => Some(Self::LessThan),
            "LessThanEquals" => Some(Self::LessThanEquals),
            "GreaterThan" => Some(Self::GreaterThan),
            "GreaterThanEquals" => Some(Self::GreaterThanEquals),
            _ => None,
        }
    }

    /// Whether the candidate ordering `order` satisfies this comparison.
    pub(super) fn holds_for(self, order: std::cmp::Ordering) -> bool {
        use std::cmp::Ordering::{Equal, Greater, Less};
        match self {
            Self::Equals => order == Equal,
            Self::LessThan => order == Less,
            Self::LessThanEquals => order != Greater,
            Self::GreaterThan => order == Greater,
            Self::GreaterThanEquals => order != Less,
        }
    }
}

/// One token of a `StringMatches` glob.
pub(super) enum Glob {
    /// A literal character, which an escape (`\\*`) also produces.
    Char(char),
    /// `*`, which "matches zero or more characters".
    Star,
}

/// `StringMatches`' glob: "The only character that has any special meaning is '*',
/// which matches zero or more characters", escaped as `\\*`.
///
/// Matched with explicit BACKTRACKING over the last wildcard, so a pattern whose
/// literal also occurs earlier in the text still matches: a leftmost-first scan that
/// never reconsidered would answer `false` for `a*bc` against `abcbc`, which the glob
/// does match, and a `Choice` would then take a branch the definition does not
/// dictate. A pattern longer than [`MAX_GLOB_CHARS`] is REFUSED rather than reported
/// as no match, for the same reason: a ceiling this emulator sets is a failure, never
/// an answer about the data.
pub(super) fn glob_matches(pattern: &str, text: &str) -> Result<bool, Failure> {
    if pattern.chars().count() > MAX_GLOB_CHARS {
        return Err(runtime(format!(
            "a 'StringMatches' pattern of {} characters is longer than the {MAX_GLOB_CHARS} this \
             service matches",
            pattern.chars().count()
        )));
    }
    // Matching backtracks over the last wildcard, so the match costs at most the
    // pattern's length times the text's: the PRODUCT of a pattern a definition wrote
    // and a value its data carries, which is what this walk is charged for
    // ([`work_meter`]) before the match is made.
    let cost = u64::try_from(pattern.chars().count())
        .unwrap_or(u64::MAX)
        .saturating_mul(u64::try_from(text.chars().count()).unwrap_or(u64::MAX));
    if !spend_work(cost) {
        return Err(out_of_work());
    }
    let mut tokens: Vec<Glob> = Vec::new();
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                if let Some(escaped) = characters.next() {
                    tokens.push(Glob::Char(escaped));
                }
            }
            '*' => tokens.push(Glob::Star),
            other => tokens.push(Glob::Char(other)),
        }
    }

    let text: Vec<char> = text.chars().collect();
    let mut token = 0usize;
    let mut at = 0usize;
    // Where to resume if the current attempt fails: the wildcard last passed, and
    // the position it had consumed up to.
    let mut star: Option<usize> = None;
    let mut after_star = 0usize;
    while at < text.len() {
        match tokens.get(token) {
            Some(Glob::Char(expected)) if *expected == text[at] => {
                token += 1;
                at += 1;
            }
            Some(Glob::Star) => {
                star = Some(token);
                after_star = at;
                token += 1;
            }
            _ => match star {
                // The wildcard consumes one more character and the attempt is made
                // again from there.
                Some(resume) => {
                    token = resume + 1;
                    after_star += 1;
                    at = after_star;
                }
                None => return Ok(false),
            },
        }
    }
    // Trailing wildcards may match nothing at all.
    while matches!(tokens.get(token), Some(Glob::Star)) {
        token += 1;
    }
    Ok(token == tokens.len())
}
