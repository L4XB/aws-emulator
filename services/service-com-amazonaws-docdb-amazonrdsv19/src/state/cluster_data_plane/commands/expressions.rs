// SPDX-License-Identifier: CC0-1.0

//! The EXPRESSIONS a pipeline resolves over a document, and the stages made of them.
//!
//! An aggregation expression is what a pipeline stage computes a value WITH: a `$`-prefixed
//! string is the field at that path, a document whose one field name is `$`-prefixed is that
//! OPERATOR applied to the operands beside it, and anything else is the literal it is. So
//! `{ $multiply: ["$price", "$quantity"] }` is a number computed from two of the document's
//! fields, not a document with one `$multiply` field in it — and a stage that emitted the
//! latter would hand a client a value no arithmetic produced.
//!
//! The same reading holds wherever an expression appears: the key of a `$group`, the argument of
//! one of its accumulators, a computed field of a `$project`, the fields a `$addFields` adds,
//! the document a `$replaceRoot` promotes. Every one of them resolves through [`evaluate`].
//!
//! An operator this endpoint does not serve is refused BY NAME
//! ([`super::fault::unrecognized_expression`]), never resolved to the document it was written
//! as: a client must be able to tell an expression this emulator does not compute from one it
//! computed differently.

use super::*;

/// A whole number as an integer and anything else as a double, which is how the engine types
/// the result of a sum over integers.
pub(super) fn whole_or_double(total: f64) -> Bson {
    match total.fract() == 0.0 && total.abs() <= f64::from(i32::MAX) {
        true => Bson::Int32(total as i32),
        false => Bson::Double(total),
    }
}

/// One aggregation expression over a document.
///
/// An expression nested deeper than the plane's own ceiling
/// ([`query::MAX_NESTING_DEPTH`]) is REFUSED by name: the nesting is the client's, so what
/// bounds the walk is that ceiling rather than this process's stack.
///
/// And the BYTES it materialises while it resolves are bounded too ([`Materialised`]), which
/// depth alone does not reach: an operator that joins its operands produces more than it was
/// given, so one nested inside itself doubles what it holds at every level while staying well
/// inside the depth ceiling.
pub(super) fn evaluate(expression: &Bson, document: &Document) -> Result<Bson, WireFault> {
    let mut materialised = Materialised::default();
    evaluate_at(expression, document, 0, &mut materialised)
}

/// The BYTES one expression has materialised while it resolves: every value it built, charged as
/// it was built and refused past [`MAX_PIPELINE_MATERIALISED_BYTES`] — the same ceiling the rest
/// of a pipeline command is held to.
///
/// Monotonic over one expression: a budget that only ever grows bounds what resolving it asks of
/// this process by the total it built, which is the one reading an operator nested inside itself
/// cannot escape. It lives for one expression over one document, so what it bounds is the peak
/// a single value's resolution reaches rather than a whole stage's output
/// ([`super::run_stages`] bounds that).
#[derive(Debug, Default)]
pub(super) struct Materialised {
    bytes: usize,
}

impl Materialised {
    /// Charge the bytes of a value this expression just built.
    fn charge(&mut self, value: &Bson) -> Result<(), WireFault> {
        self.bytes = self.bytes.saturating_add(value_size(value, 0));
        if self.bytes > MAX_PIPELINE_MATERIALISED_BYTES {
            return Err(fault::over_capacity(format!(
                "this emulator materialises at most {MAX_PIPELINE_MATERIALISED_BYTES} bytes in \
                 one command, and resolving this expression has reached {}",
                self.bytes
            )));
        }
        Ok(())
    }
}

/// About how many BYTES a value holds, walked no deeper than the plane walks anything else:
/// below that ceiling a value counts as the fixed size of the one field holding it, which is
/// enough for a budget and costs no deeper walk than the nesting a write may store.
fn value_size(value: &Bson, depth: usize) -> usize {
    /// What a value that is not a string, an array, a document or binary counts as: a number, an
    /// object id, a date — each a handful of bytes on the wire.
    const SCALAR_BYTES: usize = 16;
    if depth > query::MAX_NESTING_DEPTH {
        return SCALAR_BYTES;
    }
    match value {
        Bson::String(text) => SCALAR_BYTES + text.len(),
        Bson::Binary(binary) => SCALAR_BYTES + binary.bytes.len(),
        Bson::Array(elements) => elements
            .iter()
            .map(|element| SCALAR_BYTES + value_size(element, depth + 1))
            .sum::<usize>()
            .saturating_add(SCALAR_BYTES),
        Bson::Document(fields) => fields
            .iter()
            .map(|(field, value)| {
                SCALAR_BYTES + field.len() + value_size(value, depth + 1)
            })
            .sum::<usize>()
            .saturating_add(SCALAR_BYTES),
        _ => SCALAR_BYTES,
    }
}

/// The expression's value, or `None` where it is a FIELD PATH the document does not hold —
/// which is the one case a stage leaves the field out rather than writing a null.
pub(super) fn evaluate_present(
    expression: &Bson,
    document: &Document,
) -> Result<Option<Bson>, WireFault> {
    if let Bson::String(text) = expression {
        if let Some(path) = field_path(text) {
            return Ok(query::value_at(document, path).cloned());
        }
    }
    evaluate(expression, document).map(Some)
}

pub(super) fn evaluate_at(
    expression: &Bson,
    document: &Document,
    depth: usize,
    materialised: &mut Materialised,
) -> Result<Bson, WireFault> {
    if depth > query::MAX_NESTING_DEPTH {
        return Err(fault::failed_to_parse(format!(
            "the expression exceeds the maximum nesting depth of {}",
            query::MAX_NESTING_DEPTH
        )));
    }
    let value = match expression {
        Bson::String(text) => resolve(text, document)?,
        // Every element of an array is itself an expression, which is what makes an operator's
        // operands expressions of their own.
        Bson::Array(elements) => {
            let mut resolved: Vec<Bson> = Vec::with_capacity(elements.len());
            for element in elements {
                resolved.push(evaluate_at(element, document, depth + 1, materialised)?);
            }
            Bson::Array(resolved)
        }
        Bson::Document(fields) => match operator_of(fields)? {
            Some((name, argument)) => {
                operator(name, argument, document, depth, materialised)?
            }
            // No `$`-prefixed field: a document of expressions, one per field.
            None => {
                let mut resolved = Document::new();
                for (field, value) in fields {
                    resolved.insert(
                        field.clone(),
                        evaluate_at(value, document, depth + 1, materialised)?,
                    );
                }
                Bson::Document(resolved)
            }
        },
        other => other.clone(),
    };
    // Every value this expression built is charged as it is built, so an expression is refused
    // while it grows rather than once it has been materialised.
    materialised.charge(&value)?;
    Ok(value)
}

/// The field path a `$`-prefixed string names, or `None` for a string that is a literal or a
/// variable.
fn field_path(text: &str) -> Option<&str> {
    match text.strip_prefix('$') {
        Some(path) if !path.starts_with('$') => Some(path),
        _ => None,
    }
}

/// What a string expression resolves to: the field at its path, the variable it names, or the
/// literal string it is.
fn resolve(text: &str, document: &Document) -> Result<Bson, WireFault> {
    if let Some(variable) = text.strip_prefix("$$") {
        // The two variables that name the document a stage is looking at, which is the only
        // one this endpoint binds.
        return match variable {
            "ROOT" | "CURRENT" => Ok(Bson::Document(document.clone())),
            other => Err(fault::unrecognized_expression(&format!("$${other}"))),
        };
    }
    match field_path(text) {
        Some(path) => Ok(query::value_at(document, path).cloned().unwrap_or(Bson::Null)),
        None => Ok(Bson::String(text.to_string())),
    }
}

/// The OPERATOR a document expression names, refusing one written beside other fields: an
/// operator expression is one field, so a second field is a document the client meant as an
/// operator and this endpoint would otherwise read as a literal.
fn operator_of(fields: &Document) -> Result<Option<(&str, &Bson)>, WireFault> {
    let Some((name, argument)) = fields.iter().next() else {
        return Ok(None);
    };
    if !name.starts_with('$') {
        return Ok(None);
    }
    if fields.len() > 1 {
        return Err(fault::failed_to_parse(format!(
            "an expression specification must contain exactly one field, the name of the \
             expression. Found {} fields in {}",
            fields.len(),
            query::render_key(fields)
        )));
    }
    Ok(Some((name.as_str(), argument)))
}

/// The operands an operator was written with: every element of an array argument, or the one
/// argument it carries.
fn operands(
    argument: &Bson,
    document: &Document,
    depth: usize,
    materialised: &mut Materialised,
) -> Result<Vec<Bson>, WireFault> {
    match argument {
        Bson::Array(elements) => {
            let mut resolved: Vec<Bson> = Vec::with_capacity(elements.len());
            for element in elements {
                resolved.push(evaluate_at(element, document, depth + 1, materialised)?);
            }
            Ok(resolved)
        }
        single => Ok(vec![evaluate_at(single, document, depth + 1, materialised)?]),
    }
}

/// Exactly `wanted` operands, refusing an operator written with any other number of them.
fn exactly(
    name: &str,
    wanted: usize,
    values: Vec<Bson>,
) -> Result<Vec<Bson>, WireFault> {
    if values.len() != wanted {
        return Err(fault::bad_value(format!(
            "Expression {name} takes exactly {wanted} arguments. {} were passed in.",
            values.len()
        )));
    }
    Ok(values)
}

/// The number a value is, for an operator that takes numbers.
fn number(value: &Bson) -> Option<f64> {
    match value {
        Bson::Int32(value) => Some(f64::from(*value)),
        Bson::Int64(value) => Some(*value as f64),
        Bson::Double(value) => Some(*value),
        _ => None,
    }
}

/// Whether a value is MISSING as an operator reads it: a path the document does not hold
/// resolves to null, and an arithmetic or string operator over one answers null rather than
/// treating it as a zero or an empty string.
fn absent(value: &Bson) -> bool {
    matches!(value, Bson::Null | Bson::Undefined)
}

/// The numbers of every operand, or `None` where one of them is missing — which is what makes
/// an arithmetic operator over a missing field answer null.
fn numbers(name: &str, values: &[Bson]) -> Result<Option<Vec<f64>>, WireFault> {
    let mut resolved: Vec<f64> = Vec::with_capacity(values.len());
    for value in values {
        if absent(value) {
            return Ok(None);
        }
        let Some(number) = number(value) else {
            return Err(fault::bad_value(format!(
                "{name} only supports numeric types, not {}",
                query::render_value(value)
            )));
        };
        resolved.push(number);
    }
    Ok(Some(resolved))
}

/// One operator applied to its operands.
fn operator(
    name: &str,
    argument: &Bson,
    document: &Document,
    depth: usize,
    materialised: &mut Materialised,
) -> Result<Bson, WireFault> {
    // The operators whose arguments are NOT all resolved first, because what they resolve
    // depends on what the first of them answered.
    match name {
        // A literal is the value it was written as, whatever it looks like: this is how a
        // client writes a document that has a `$`-prefixed field of its own.
        "$literal" => return Ok(argument.clone()),
        "$cond" => return conditional(argument, document, depth, materialised),
        "$switch" => return switch(argument, document, depth, materialised),
        "$ifNull" => {
            let values = operands(argument, document, depth, materialised)?;
            if values.len() < 2 {
                return Err(fault::bad_value(
                    "$ifNull needs at least two arguments: the value and what stands in for it",
                ));
            }
            // Every operand but the LAST is a value this chooses between; the last stands in
            // for them where none of them is there.
            let (candidates, fallback) = values.split_at(values.len() - 1);
            return Ok(candidates
                .iter()
                .find(|value| !absent(value))
                .cloned()
                .unwrap_or_else(|| fallback[0].clone()));
        }
        _ => {}
    }
    let values = operands(argument, document, depth, materialised)?;
    match name {
        "$add" => Ok(match numbers(name, &values)? {
            None => Bson::Null,
            Some(numbers) => whole_or_double(numbers.iter().sum()),
        }),
        "$multiply" => Ok(match numbers(name, &values)? {
            None => Bson::Null,
            Some(numbers) => whole_or_double(numbers.iter().product()),
        }),
        "$subtract" => {
            let values = exactly(name, 2, values)?;
            Ok(match numbers(name, &values)? {
                None => Bson::Null,
                Some(numbers) => whole_or_double(numbers[0] - numbers[1]),
            })
        }
        "$divide" => {
            let values = exactly(name, 2, values)?;
            match numbers(name, &values)? {
                None => Ok(Bson::Null),
                Some(numbers) => match numbers[1] == 0.0 {
                    true => Err(fault::bad_value("can't $divide by zero")),
                    false => Ok(whole_or_double(numbers[0] / numbers[1])),
                },
            }
        }
        "$mod" => {
            let values = exactly(name, 2, values)?;
            match numbers(name, &values)? {
                None => Ok(Bson::Null),
                Some(numbers) => match numbers[1] == 0.0 {
                    true => Err(fault::bad_value("can't $mod by zero")),
                    false => Ok(whole_or_double(numbers[0] % numbers[1])),
                },
            }
        }
        "$pow" => {
            let values = exactly(name, 2, values)?;
            Ok(match numbers(name, &values)? {
                None => Bson::Null,
                Some(numbers) => whole_or_double(numbers[0].powf(numbers[1])),
            })
        }
        "$abs" | "$ceil" | "$floor" | "$sqrt" | "$trunc" => {
            let values = exactly(name, 1, values)?;
            Ok(match numbers(name, &values)? {
                None => Bson::Null,
                Some(numbers) => whole_or_double(match name {
                    "$abs" => numbers[0].abs(),
                    "$ceil" => numbers[0].ceil(),
                    "$floor" => numbers[0].floor(),
                    "$sqrt" => numbers[0].sqrt(),
                    _ => numbers[0].trunc(),
                }),
            })
        }
        "$round" => {
            // One operand is the number, and a second — where the client wrote one — is how
            // many places to round it to.
            let Some(value) = values.first() else {
                return Err(fault::bad_value(
                    "Expression $round takes at least 1 argument. 0 were passed in.",
                ));
            };
            let places = match values.get(1) {
                None => 0.0,
                Some(places) => number(places).unwrap_or_default(),
            };
            let Some(numbers) = numbers(name, std::slice::from_ref(value))? else {
                return Ok(Bson::Null);
            };
            let factor = 10_f64.powf(places);
            Ok(whole_or_double((numbers[0] * factor).round() / factor))
        }
        "$eq" | "$ne" | "$gt" | "$gte" | "$lt" | "$lte" => {
            let values = exactly(name, 2, values)?;
            let ordering = query::compare(&values[0], &values[1]);
            Ok(Bson::Boolean(match name {
                "$eq" => ordering.is_eq(),
                "$ne" => ordering.is_ne(),
                "$gt" => ordering.is_gt(),
                "$gte" => ordering.is_ge(),
                "$lt" => ordering.is_lt(),
                _ => ordering.is_le(),
            }))
        }
        "$cmp" => {
            let values = exactly(name, 2, values)?;
            Ok(Bson::Int32(
                match query::compare(&values[0], &values[1]) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                },
            ))
        }
        "$and" => Ok(Bson::Boolean(values.iter().all(query::truthy))),
        "$or" => Ok(Bson::Boolean(values.iter().any(query::truthy))),
        "$not" => {
            let values = exactly(name, 1, values)?;
            Ok(Bson::Boolean(!query::truthy(&values[0])))
        }
        "$concat" => {
            let mut text = String::new();
            for value in &values {
                if absent(value) {
                    return Ok(Bson::Null);
                }
                let Bson::String(part) = value else {
                    return Err(fault::bad_value(format!(
                        "$concat only supports strings, not {}",
                        query::render_value(value)
                    )));
                };
                // Refused as it GROWS rather than once it has grown: joining produces more
                // than it was given, so the ceiling is asked before each part goes on.
                if text.len().saturating_add(part.len()) > MAX_PIPELINE_MATERIALISED_BYTES {
                    return Err(fault::over_capacity(format!(
                        "this emulator materialises at most \
                         {MAX_PIPELINE_MATERIALISED_BYTES} bytes in one command, and $concat \
                         would join more than that"
                    )));
                }
                text.push_str(part);
            }
            Ok(Bson::String(text))
        }
        "$toLower" | "$toUpper" => {
            let values = exactly(name, 1, values)?;
            let text = match &values[0] {
                Bson::String(text) => text.clone(),
                value if absent(value) => String::new(),
                value => query::render_value(value),
            };
            Ok(Bson::String(match name {
                "$toLower" => text.to_lowercase(),
                _ => text.to_uppercase(),
            }))
        }
        "$strLenBytes" | "$strLenCP" => {
            let values = exactly(name, 1, values)?;
            let Bson::String(text) = &values[0] else {
                return Err(fault::bad_value(format!(
                    "{name} requires a string argument, found {}",
                    query::render_value(&values[0])
                )));
            };
            let length = match name {
                "$strLenBytes" => text.len(),
                _ => text.chars().count(),
            };
            Ok(Bson::Int32(i32::try_from(length).unwrap_or(i32::MAX)))
        }
        "$split" => {
            let values = exactly(name, 2, values)?;
            match (&values[0], &values[1]) {
                (Bson::String(text), Bson::String(separator)) if !separator.is_empty() => {
                    Ok(Bson::Array(
                        text.split(separator.as_str())
                            .map(|part| Bson::String(part.to_string()))
                            .collect(),
                    ))
                }
                (left, right) if absent(left) || absent(right) => Ok(Bson::Null),
                _ => Err(fault::bad_value(
                    "$split takes a string and a non-empty separator",
                )),
            }
        }
        "$size" => {
            let values = exactly(name, 1, values)?;
            match &values[0] {
                Bson::Array(elements) => Ok(Bson::Int32(
                    i32::try_from(elements.len()).unwrap_or(i32::MAX),
                )),
                other => Err(fault::bad_value(format!(
                    "The argument to $size must be an array, but was of type: {}",
                    query::render_value(other)
                ))),
            }
        }
        "$isArray" => {
            let values = exactly(name, 1, values)?;
            Ok(Bson::Boolean(matches!(&values[0], Bson::Array(_))))
        }
        "$arrayElemAt" => {
            let values = exactly(name, 2, values)?;
            let Bson::Array(elements) = &values[0] else {
                return Ok(Bson::Null);
            };
            let Some(at) = number(&values[1]) else {
                return Err(fault::bad_value("$arrayElemAt takes a numeric index"));
            };
            let at = match at < 0.0 {
                true => elements.len() as f64 + at,
                false => at,
            };
            Ok(usize::try_from(at as i64)
                .ok()
                .and_then(|at| elements.get(at).cloned())
                .unwrap_or(Bson::Null))
        }
        "$reverseArray" => {
            let values = exactly(name, 1, values)?;
            match &values[0] {
                Bson::Array(elements) => {
                    let mut reversed = elements.clone();
                    reversed.reverse();
                    Ok(Bson::Array(reversed))
                }
                value if absent(value) => Ok(Bson::Null),
                _ => Err(fault::bad_value(
                    "The argument to $reverseArray must be an array",
                )),
            }
        }
        "$concatArrays" => {
            let mut joined: Vec<Bson> = Vec::new();
            for value in &values {
                match value {
                    Bson::Array(elements) => {
                        // As `$concat` above: the ceiling is asked before the elements go on,
                        // because joining is what grows a value past what it was given.
                        within_accumulated_values(
                            "$concatArrays",
                            joined.len().saturating_add(elements.len()),
                        )?;
                        joined.extend(elements.iter().cloned());
                    }
                    value if absent(value) => return Ok(Bson::Null),
                    _ => {
                        return Err(fault::bad_value(
                            "$concatArrays only supports arrays",
                        ))
                    }
                }
            }
            Ok(Bson::Array(joined))
        }
        "$in" => {
            let values = exactly(name, 2, values)?;
            let Bson::Array(elements) = &values[1] else {
                return Err(fault::bad_value(
                    "$in requires an array as a second argument",
                ));
            };
            Ok(Bson::Boolean(
                elements
                    .iter()
                    .any(|element| query::compare(element, &values[0]).is_eq()),
            ))
        }
        "$type" => {
            let values = exactly(name, 1, values)?;
            Ok(Bson::String(query::type_name(&values[0]).to_string()))
        }
        // The accumulators in their EXPRESSION form, over the values of one array rather than
        // over the members of a group — which is what they mean outside a `$group`.
        "$sum" | "$avg" | "$min" | "$max" => {
            let over = match values.as_slice() {
                [Bson::Array(elements)] => elements.clone(),
                other => other.to_vec(),
            };
            accumulate(name, &over)
        }
        other => Err(fault::unrecognized_expression(other)),
    }
}

/// `$cond`: the second operand when the first is true, and the third when it is not — written
/// either as three operands or as `if`/`then`/`else`.
fn conditional(
    argument: &Bson,
    document: &Document,
    depth: usize,
    materialised: &mut Materialised,
) -> Result<Bson, WireFault> {
    let (condition, then, otherwise) = match argument {
        Bson::Document(fields) if fields.contains_key("if") => (
            fields.get("if").cloned().unwrap_or(Bson::Null),
            fields.get("then").cloned().unwrap_or(Bson::Null),
            fields.get("else").cloned().unwrap_or(Bson::Null),
        ),
        Bson::Array(elements) if elements.len() == 3 => (
            elements[0].clone(),
            elements[1].clone(),
            elements[2].clone(),
        ),
        _ => {
            return Err(fault::bad_value(
                "$cond takes either three arguments or an object with if, then and else",
            ))
        }
    };
    // Only the branch that was CHOSEN is resolved, which is what makes a `$cond` guard the
    // expression inside it.
    let taken = match query::truthy(&evaluate_at(&condition, document, depth + 1, materialised)?) {
        true => then,
        false => otherwise,
    };
    evaluate_at(&taken, document, depth + 1, materialised)
}

/// `$switch`: the first branch whose `case` holds, or the `default` where none does.
fn switch(
    argument: &Bson,
    document: &Document,
    depth: usize,
    materialised: &mut Materialised,
) -> Result<Bson, WireFault> {
    let Bson::Document(spec) = argument else {
        return Err(fault::bad_value("$switch requires an object as its argument"));
    };
    let Some(Bson::Array(branches)) = spec.get("branches") else {
        return Err(fault::bad_value("$switch requires a branches array"));
    };
    for branch in branches {
        let Bson::Document(branch) = branch else {
            return Err(fault::bad_value("every $switch branch must be an object"));
        };
        let case = branch.get("case").cloned().unwrap_or(Bson::Null);
        if query::truthy(&evaluate_at(&case, document, depth + 1, materialised)?) {
            let then = branch.get("then").cloned().unwrap_or(Bson::Null);
            return evaluate_at(&then, document, depth + 1, materialised);
        }
    }
    match spec.get("default") {
        Some(default) => evaluate_at(default, document, depth + 1, materialised),
        None => Err(fault::bad_value(
            "$switch could not find a matching branch for an input, and no default was specified.",
        )),
    }
}

/// What ONE field of a `$project` says about itself.
enum Projected {
    /// `1` or `true`: the field as the document holds it.
    Keep,
    /// `0` or `false`: the field is left out.
    Drop,
    /// Anything else: an expression, whose value the field takes.
    Computed(Bson),
}

/// How a `$project` field was written: a number or a boolean keeps or drops the field, and
/// every other value is the expression the field takes its value from.
fn projected(value: &Bson) -> Projected {
    match value {
        Bson::Boolean(_) | Bson::Int32(_) | Bson::Int64(_) | Bson::Double(_) => {
            match query::truthy(value) {
                true => Projected::Keep,
                false => Projected::Drop,
            }
        }
        other => Projected::Computed(other.clone()),
    }
}

/// `$project`: the document a pipeline's projection stage produces.
///
/// A field written as a number or a boolean KEEPS or DROPS what the document holds at that
/// path; any other value is an EXPRESSION the field takes its value from, which is what lets a
/// stage rename a field (`{ region: "$_id" }`) or compute one. Mixing kept and dropped fields
/// is refused as the engine refuses it, `_id` excepted: it is kept unless the stage drops it.
pub(super) fn project_stage(
    document: &Document,
    spec: &Document,
) -> Result<Document, WireFault> {
    if spec.is_empty() {
        return Err(fault::failed_to_parse(
            "Invalid $project :: caused by :: specification must have at least one field",
        ));
    }
    let keeps = spec.iter().any(|(field, value)| {
        field != "_id" && !matches!(projected(value), Projected::Drop)
    });
    let drops = spec
        .iter()
        .any(|(field, value)| field != "_id" && matches!(projected(value), Projected::Drop));
    if keeps && drops {
        return Err(fault::bad_value(
            "Projection cannot have a mix of inclusion and exclusion.",
        ));
    }
    if !keeps {
        // An exclusion: everything the document holds but the fields the stage drops.
        let mut kept = document.clone();
        for (field, _) in spec {
            query::unset_path(&mut kept, field)?;
        }
        return Ok(kept);
    }
    let mut kept = Document::new();
    // `_id` is kept unless the stage drops it, and it is written FIRST, which is the order the
    // engine sends a projected document in.
    let drops_id = spec
        .get("_id")
        .is_some_and(|value| matches!(projected(value), Projected::Drop));
    if !drops_id {
        if let Some(id) = document.get("_id") {
            kept.insert("_id".to_string(), id.clone());
        }
    }
    for (field, value) in spec {
        match projected(value) {
            Projected::Drop => continue,
            Projected::Keep => {
                if field == "_id" {
                    continue;
                }
                if let Some(held) = query::value_at(document, field) {
                    let held = held.clone();
                    query::set_path(&mut kept, field, held)?;
                }
            }
            // A computed field whose expression is a path the document does not hold is left
            // out, as the engine leaves it out, rather than written as a null.
            Projected::Computed(expression) => {
                if let Some(computed) = evaluate_present(&expression, document)? {
                    query::set_path(&mut kept, field, computed)?;
                }
            }
        }
    }
    Ok(kept)
}

/// `$addFields` (and its other name `$set`): the document with every field the stage names set
/// to what its expression resolves to, leaving everything else as it was.
pub(super) fn added_fields(
    document: &Document,
    spec: &Document,
) -> Result<Document, WireFault> {
    let mut with = document.clone();
    for (field, expression) in spec {
        match evaluate_present(expression, document)? {
            Some(value) => query::set_path(&mut with, field, value)?,
            None => {
                query::unset_path(&mut with, field)?;
            }
        }
    }
    Ok(with)
}
