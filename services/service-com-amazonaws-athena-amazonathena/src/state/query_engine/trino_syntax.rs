// SPDX-License-Identifier: CC0-1.0

//! The SYNTAX FORMS of Athena's own SQL that the engine under [`super`] has no production for.
//!
//! Athena's query language is Trino's, which writes several expressions in forms the engine
//! under [`super`] (SQLite) cannot parse at all, or parses as something else entirely:
//!
//! * an ARRAY written out, `ARRAY[1, 2, 3]` — the engine reads the bracket after a name as a
//!   syntax error;
//! * the CURRENT instant, written as the keywords `current_timestamp`, `current_date` and
//!   `localtimestamp` — which the engine has keywords of its own for, under its own value and
//!   its own rendering, and no call at all;
//! * a time span, `date '2024-01-31' + interval '1' month` — the engine has no interval literal;
//! * a zone conversion, `timestamp '…' AT TIME ZONE 'America/Los_Angeles'` — the engine has no
//!   such production;
//! * a position, `position('l' IN 'hello')` — which the engine parses as a membership test
//!   against a TABLE called `hello`, and then refuses as naming no such table.
//!
//! What this module does is name each of those in a production the engine does have: a call of
//! a function Athena's own SQL already carries, over the same operands, so what the engine
//! computes is what Athena computes. The array becomes the document this engine carries a
//! collection as ([`super::trino_collections`]); the current instant, the time span and the
//! zone conversion become the calendar readings of Athena's own library
//! ([`super::trino_calendar`]); and the position becomes `strpos`, the reading Trino's own
//! chapter gives that form ([`super::trino_strings`]).
//!
//! The rewrite is on the PARSE — the statement is re-rendered from the tree it changed, so
//! nothing is spliced into the submitted text — and it runs in TWO passes, because of where
//! each belongs in the chain: the forms that carry a date/time literal are named before those
//! literals are read ([`as_calls`]), and the array constructor after the table functions that
//! read their ROWS from one have been expanded ([`as_documents`]), so `UNNEST(ARRAY[…])` still
//! names its own rows.

use ::rusqlite::functions::Context;
use ::rusqlite::types::{Value, ValueRef};
use ::serde_json::Value as Json;
use ::sqlparser::ast::{
    AccessExpr, DataType, DateTimeField, Expr, Function, FunctionArg, FunctionArgExpr,
    FunctionArgumentList, FunctionArguments, Ident, ObjectName, ObjectNamePart, Subscript,
    UnaryOperator, Value as SqlValue,
};

use super::trino_calendar::{AT_TIMEZONE, CURRENT_DATE, LOCALTIMESTAMP, NOW};
use super::trino_collections;
use super::ColumnType;
use crate::state::catalog_sql::hive_types;
use crate::state::catalog_sql::statement::{self as parse, parse_statements};

/// The name the engine function that builds an ARRAY from the elements written out is
/// registered and called under.
///
/// It carries the prefix every name this crate puts in a statement of its own carries (see
/// `super::table_functions`), so it is no name of Athena's own SQL.
pub(super) const ARRAY_FUNCTION: &str = "__athena_array";

/// How Athena's own SQL writes a ROW: the keyword in front of the fields, which this reader
/// hands on as a call of that name and as the type name of a row type.
const ROW_CONSTRUCTOR: &str = "row";

/// Athena's own name for the collection type whose values are KEYS against VALUES, which is
/// also how a cast to it names it.
const MAP_TYPE: &str = "map";

/// The reading the `position(x IN y)` form names: Trino's own chapter words that form as
/// "returns the position of the first occurrence of x in y", which is `strpos(y, x)`.
const STRING_POSITION: &str = "strpos";

/// The reading `date_add` is called under, which is what a time span added to a date/time value
/// names ([`super::trino_calendar`]).
const DATE_ADD: &str = "date_add";

/// Register the array constructor on `connection`, so a statement the rewriting below has put
/// it in is planned and run by the engine like any other call.
pub(super) fn register_trino_syntax(
    connection: &::rusqlite::Connection,
) -> ::rusqlite::Result<()> {
    // VARIADIC: an array is written out with as many elements as the statement lists, and the
    // engine's own cap on how many arguments a call takes is what bounds that.
    connection.create_scalar_function(
        ARRAY_FUNCTION,
        -1,
        super::READING_FLAGS,
        elements_of,
    )
}

/// The ARRAY the elements of one call make up, as the JSON document this engine carries a
/// collection as.
///
/// An element the engine holds as text that READS as a document of its own is carried as that
/// document, which is what makes an array of arrays, and of the arrays another reading answered,
/// one document the collection readings then address ([`super::trino_collections`]).
fn elements_of(context: &Context<'_>) -> ::rusqlite::Result<Value> {
    let mut elements = Vec::with_capacity(context.len());
    for index in 0..context.len() {
        elements.push(element_of(context.get_raw(index)));
    }
    Ok(Value::Text(Json::Array(elements).to_string()))
}

/// One engine value as the ELEMENT it is inside a collection: the document value of the same
/// type, so the collection holds the value that was given.
///
/// An element the engine holds as text that READS as a document of its own is carried as that
/// document, which is what makes an array of arrays, and of the arrays another reading answered,
/// one document the collection readings then address ([`super::trino_collections`]).
pub(super) fn element_of(value: ValueRef<'_>) -> Json {
    match value {
        ValueRef::Null => Json::Null,
        ValueRef::Integer(number) => Json::from(number),
        ValueRef::Real(number) => Json::from(number),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            let text = String::from_utf8_lossy(bytes).into_owned();
            match ::serde_json::from_str::<Json>(&text) {
                Ok(held @ (Json::Array(..) | Json::Object(..))) => held,
                _ => Json::String(text),
            }
        }
    }
}

/// The type a column one of the calls this rewriting writes produced reports, where the call
/// itself fixes one.
pub(super) fn projected_type(function: &Function) -> Option<ColumnType> {
    let named = function
        .name
        .0
        .last()?
        .to_string()
        .trim_matches('"')
        .to_ascii_lowercase();
    if named == ARRAY_FUNCTION {
        return Some(ColumnType::Array);
    }
    // A ROW the statement wrote out, and one whose fields a cast named, are each reported and
    // rendered as a value of the row type (see [`trino_collections::rendered_row`]).
    if named == trino_collections::ROW_FUNCTION || named == trino_collections::ROW_FIELDS_FUNCTION
    {
        return Some(ColumnType::Row);
    }
    // A CAST to a collection type reports the type the cast named, which the call carries as
    // its first argument.
    if named == trino_collections::TYPED_COLLECTION_FUNCTION {
        return collection_cast_type(function);
    }
    None
}

/// The type a CAST to a collection type reports: the one its call names.
fn collection_cast_type(function: &Function) -> Option<ColumnType> {
    let FunctionArguments::List(FunctionArgumentList { args, .. }) = &function.args else {
        return None;
    };
    let [FunctionArg::Unnamed(FunctionArgExpr::Expr(named)), ..] = &args[..] else {
        return None;
    };
    let Expr::Value(value) = named else {
        return None;
    };
    let SqlValue::SingleQuotedString(named) = &value.value else {
        return None;
    };
    match named.as_str() {
        hive_types::ARRAY_TYPE => Some(ColumnType::Array),
        MAP_TYPE => Some(ColumnType::Map),
        ROW_CONSTRUCTOR => Some(ColumnType::Row),
        _ => None,
    }
}

/// `sql` with the current instant, a time span, a zone conversion and a position each named
/// where the engine has a production for it — or `None` when the statement carries none of
/// them, in which case the submitted text is what the engine runs.
///
/// This pass runs BEFORE the date/time literals are read, so a literal standing in one of these
/// forms is still the literal the statement wrote when the reading of it comes round.
pub(super) fn as_calls(sql: &str) -> Option<String> {
    // Parsed through the one reader this crate reads a submitted statement with, so the bounds
    // it holds a parse to (the token count, the recursion limit) hold here too.
    let mut statements = parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    let mut statement = statements.remove(0);
    // Walked through the one walk over a statement's expressions in this crate.
    let rewritten =
        parse::replace_expressions(&mut statement, &mut |expression| call_for(expression));
    rewritten.then(|| statement.to_string())
}

/// `sql` with every COLLECTION the statement writes out named as the document this engine
/// carries one as, and every reading INTO one named as the call that answers it — or `None`
/// when the statement writes and reads none.
///
/// Four forms, all of them written rather than called: an ARRAY written out, a SUBSCRIPT of one
/// (or of a map), a ROW written out, and a CAST to a row type whose fields carry names.
///
/// This pass runs AFTER the table functions are expanded, so an array a statement reads its
/// ROWS from is still the array that expansion names rows for
/// ([`super::table_functions`]).
pub(super) fn as_documents(sql: &str) -> Option<String> {
    let written = sql.to_ascii_uppercase();
    if !written.contains("ARRAY")
        && !written.contains("ROW")
        && !written.contains("MAP")
        && !sql.contains('[')
    {
        return None;
    }
    let mut statements = parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    let mut statement = statements.remove(0);
    // Walked through the one walk over a statement's expressions in this crate.
    let rewritten = parse::replace_expressions(&mut statement, &mut |expression| {
        collection_call(expression)
    });
    rewritten.then(|| statement.to_string())
}

/// The call that names a COLLECTION `expression` writes out, or a reading into one, where the
/// engine has a production for neither — and `None` for every other expression.
fn collection_call(expression: &Expr) -> Option<Expr> {
    match expression {
        // `ARRAY[…]`: the elements written out, as the document a collection is carried as.
        Expr::Array(array) => Some(call(ARRAY_FUNCTION, array.elem.clone())),
        // `x[n]` and `m[k]`: the element at a position, or the value under a key — which the
        // engine reads as no production at all. A chain of them (`x[1][2]`) is applied in the
        // order it was written, so each step addresses what the one before it answered.
        Expr::CompoundFieldAccess { root, access_chain } => {
            let mut addressed = root.as_ref().clone();
            for access in access_chain {
                let AccessExpr::Subscript(Subscript::Index { index }) = access else {
                    return None;
                };
                addressed = call(
                    trino_collections::SUBSCRIPT_FUNCTION,
                    vec![addressed, index.clone()],
                );
            }
            Some(addressed)
        }
        // `ROW(…)` and the bare tuple `(a, b)` it may also be written as: the fields written
        // out, each under the name its own position gives it.
        Expr::Function(function) if is_row_constructor(function) => {
            Some(row_call(&row_arguments(function)?, &[]))
        }
        Expr::Tuple(fields) if fields.len() > 1 => Some(row_call(fields, &[])),
        // `CAST(x AS ROW(f t, …))`: the row's fields take the names the type declares, which
        // is all such a cast does to the values. A cast to any other COLLECTION type names the
        // type the column reports and leaves the value as it stands: a value of a collection
        // type is already carried as the document that collection is.
        Expr::Cast {
            expr, data_type, ..
        } => {
            if let Some(named) = declared_fields(data_type) {
                // A row written out in the cast itself is built with those names, so the
                // values are named once rather than named and then renamed.
                return Some(match expr.as_ref() {
                    Expr::Function(function) if is_row_constructor(function) => {
                        row_call(&row_arguments(function)?, &named)
                    }
                    Expr::Tuple(fields) if fields.len() == named.len() => {
                        row_call(fields, &named)
                    }
                    held => call(
                        trino_collections::ROW_FIELDS_FUNCTION,
                        std::iter::once(held.clone())
                            .chain(named.iter().map(|named| text(named)))
                            .collect(),
                    ),
                });
            }
            let named = collection_type_name(data_type)?;
            Some(call(
                trino_collections::TYPED_COLLECTION_FUNCTION,
                vec![text(named), expr.as_ref().clone()],
            ))
        }
        _ => None,
    }
}

/// Athena's own name for the COLLECTION type `data_type` names, and `None` for every other
/// type — which is a cast the engine performs itself.
///
/// The reader under this crate has no production for a PARAMETERIZED collection type at all
/// (`super::super::catalog_sql::parameterized_types` is what makes the statement readable), and
/// neither has the engine: a cast to one is answered by naming the type the column reports,
/// which is the collection's own name.
fn collection_type_name(data_type: &DataType) -> Option<&'static str> {
    match data_type {
        DataType::Array(..) => Some(hive_types::ARRAY_TYPE),
        DataType::Map(..) => Some(MAP_TYPE),
        DataType::Custom(name, _) => match folded(name)?.as_str() {
            hive_types::ARRAY_TYPE => Some(hive_types::ARRAY_TYPE),
            MAP_TYPE => Some(MAP_TYPE),
            ROW_CONSTRUCTOR => Some(ROW_CONSTRUCTOR),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `function` is the ROW constructor rather than a call of a reading.
fn is_row_constructor(function: &Function) -> bool {
    folded(&function.name).is_some_and(|named| named == ROW_CONSTRUCTOR)
}

/// The fields `function` writes out, where it is the row constructor.
fn row_arguments(function: &Function) -> Option<Vec<Expr>> {
    let FunctionArguments::List(FunctionArgumentList { args, .. }) = &function.args else {
        return None;
    };
    args.iter()
        .map(|argument| match argument {
            FunctionArg::Unnamed(FunctionArgExpr::Expr(expression)) => Some(expression.clone()),
            _ => None,
        })
        .collect()
}

/// The call that builds the row `fields`, under `named` where the type declares a name for each
/// field and under each field's own position where it does not.
fn row_call(fields: &[Expr], named: &[String]) -> Expr {
    let mut arguments = Vec::with_capacity(fields.len().saturating_mul(2));
    for (position, field) in fields.iter().enumerate() {
        let declared = named.get(position).cloned().unwrap_or_else(|| {
            format!(
                "{}{position}",
                trino_collections::ANONYMOUS_FIELD_PREFIX
            )
        });
        arguments.push(text(&declared));
        arguments.push(field.clone());
    }
    call(trino_collections::ROW_FUNCTION, arguments)
}

/// The FIELD NAMES a row type declares, in order, and `None` for every other type.
///
/// The reader under this crate has no production for a row type at all: it reads the field list
/// as a flat list of WORDS, so a field is read back off it as a NAME followed by the TYPE of
/// that field — and a list whose every second word names no type is no field list this reading
/// can pair up, so the cast is left exactly as the statement wrote it.
fn declared_fields(data_type: &DataType) -> Option<Vec<String>> {
    let DataType::Custom(name, modifiers) = data_type else {
        return None;
    };
    if folded(name)? != ROW_CONSTRUCTOR || modifiers.is_empty() || modifiers.len() % 2 != 0 {
        return None;
    }
    if !modifiers
        .iter()
        .skip(1)
        .step_by(2)
        .all(|declared| hive_types::names_a_type(declared))
    {
        return None;
    }
    Some(modifiers.iter().step_by(2).cloned().collect())
}

/// One name as the character literal a call carries it as.
pub(super) fn text(named: &str) -> Expr {
    Expr::Value(SqlValue::SingleQuotedString(named.to_string()).with_empty_span())
}

/// The call that names `expression` where the engine has a production for it, and `None` for
/// every other expression — which is left exactly as it was written.
fn call_for(expression: &Expr) -> Option<Expr> {
    match expression {
        // `position(x IN y)`: where x first stands inside y.
        Expr::Position { expr, r#in } => Some(call(
            STRING_POSITION,
            vec![r#in.as_ref().clone(), expr.as_ref().clone()],
        )),
        // `x AT TIME ZONE z`: the same instant, written as the calendar fields z writes it
        // with.
        Expr::AtTimeZone {
            timestamp,
            time_zone,
        } => Some(call(
            AT_TIMEZONE,
            vec![timestamp.as_ref().clone(), time_zone.as_ref().clone()],
        )),
        // `x + interval 'n' unit` and `x - interval 'n' unit`: the value moved that many units
        // along the calendar, which is what `date_add` answers.
        Expr::BinaryOp { left, op, right } => {
            let forward = match op {
                ::sqlparser::ast::BinaryOperator::Plus => true,
                ::sqlparser::ast::BinaryOperator::Minus => false,
                _ => return None,
            };
            // The span may be written on either side of a sum, and only on the right of a
            // difference: taking a value away from a span names nothing.
            if let Some(moved) = span_of(right).and_then(|(unit, count)| {
                moved_by(left.as_ref().clone(), unit, count, forward)
            }) {
                return Some(moved);
            }
            if !forward {
                return None;
            }
            span_of(left)
                .and_then(|(unit, count)| moved_by(right.as_ref().clone(), unit, count, true))
        }
        // The keywords the engine has its own reading of, each named as the call of Athena's
        // own reading instead.
        Expr::Function(function) => {
            let named = current_reading(&folded(&function.name)?)?;
            // A statement that already writes the call is handed on as it stands: only the
            // KEYWORD form, which carries no argument list at all, is named here.
            matches!(function.args, FunctionArguments::None)
                .then(|| call(named, Vec::new()))
        }
        Expr::Identifier(ident) => {
            let named = current_reading(&ident.value.to_ascii_lowercase())?;
            Some(call(named, Vec::new()))
        }
        _ => None,
    }
}

/// The reading the keyword `named` stands for, and `None` for every other name.
///
/// Source: Trino's date and time functions chapter, which gives `current_timestamp` and `now()`
/// the same reading — "the current timestamp with time zone" — `current_date` the current
/// calendar day, and `localtimestamp` the current instant without a zone.
fn current_reading(named: &str) -> Option<&'static str> {
    match named {
        "current_timestamp" => Some(NOW),
        "current_date" => Some(CURRENT_DATE),
        "localtimestamp" => Some(LOCALTIMESTAMP),
        _ => None,
    }
}

/// The name of `object` as a call is matched by: its LAST part, read without its quoting and
/// folded, because a function name is matched without regard to case.
fn folded(object: &ObjectName) -> Option<String> {
    Some(
        object
            .0
            .last()?
            .to_string()
            .trim_matches('"')
            .to_ascii_lowercase(),
    )
}

/// The TIME SPAN `expression` is written as — the unit it counts in and how many of them — and
/// `None` for every other expression.
///
/// Only a span of a whole count is one: a count the statement computes is no literal of
/// Athena's interval grammar, and a unit this calendar does not count in is left as written.
fn span_of(expression: &Expr) -> Option<(&'static str, i64)> {
    let Expr::Interval(interval) = expression else {
        return None;
    };
    let unit = match interval.leading_field.as_ref()? {
        DateTimeField::Year => "year",
        DateTimeField::Quarter => "quarter",
        DateTimeField::Month => "month",
        DateTimeField::Week(..) => "week",
        DateTimeField::Day => "day",
        DateTimeField::Hour => "hour",
        DateTimeField::Minute => "minute",
        DateTimeField::Second => "second",
        DateTimeField::Millisecond | DateTimeField::Milliseconds => "millisecond",
        _ => return None,
    };
    Some((unit, whole_count(&interval.value)?))
}

/// The whole count `expression` is written as — a number, or the text of one, either of which
/// Athena's interval grammar writes a span's count as — and `None` for everything else.
fn whole_count(expression: &Expr) -> Option<i64> {
    match expression {
        Expr::Value(value) => match &value.value {
            SqlValue::Number(digits, _) => digits.trim().parse::<i64>().ok(),
            SqlValue::SingleQuotedString(text) | SqlValue::DoubleQuotedString(text) => {
                text.trim().parse::<i64>().ok()
            }
            _ => None,
        },
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr,
        } => whole_count(expr).and_then(i64::checked_neg),
        Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr,
        } => whole_count(expr),
        Expr::Nested(inner) => whole_count(inner),
        _ => None,
    }
}

/// The call that moves `moved` by `count` units of `unit`, forward or back as `forward` states.
fn moved_by(moved: Expr, unit: &str, count: i64, forward: bool) -> Option<Expr> {
    let signed = if forward { count } else { count.checked_neg()? };
    Some(call(
        DATE_ADD,
        vec![
            Expr::Value(SqlValue::SingleQuotedString(unit.to_string()).with_empty_span()),
            Expr::Value(SqlValue::Number(signed.to_string(), false).with_empty_span()),
            moved,
        ],
    ))
}

/// One call of `named` over `arguments`, built as the tree the statement is re-rendered from.
pub(super) fn call(named: &str, arguments: Vec<Expr>) -> Expr {
    Expr::Function(Function {
        name: ObjectName(vec![ObjectNamePart::Identifier(Ident::new(named))]),
        uses_odbc_syntax: false,
        parameters: FunctionArguments::None,
        args: FunctionArguments::List(FunctionArgumentList {
            duplicate_treatment: None,
            args: arguments
                .into_iter()
                .map(|argument| FunctionArg::Unnamed(FunctionArgExpr::Expr(argument)))
                .collect(),
            clauses: Vec::new(),
        }),
        filter: None,
        null_treatment: None,
        over: None,
        within_group: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each syntax form the engine has no production for is named as the call of the
    /// reading Athena's own library gives it, over the same operands; every other statement is
    /// handed on as written.
    ///
    /// The rows differ along the form named, the unit and the sign of a time span, which side of
    /// a sum the span stands on, and whether the statement carries such a form at all.
    #[test]
    fn each_syntax_form_is_named_as_the_call_of_the_reading_it_stands_for() {
        // (case, the statement submitted, the fragments the rewrite must carry: `None` for the
        // text as written)
        let cases: Vec<(&str, &str, Option<Vec<&str>>)> = vec![
            ("no form of its own", "SELECT 1 AS one", None),
            (
                "a position inside a string",
                "SELECT position('l' IN 'hello') AS pos",
                Some(vec!["strpos('hello', 'l')"]),
            ),
            (
                "the current instant",
                "SELECT current_timestamp AS ts",
                Some(vec!["now()"]),
            ),
            (
                "the current day",
                "SELECT current_date AS today",
                Some(vec!["__athena_current_date()"]),
            ),
            (
                "the current instant without a zone",
                "SELECT localtimestamp AS ts",
                Some(vec!["__athena_localtimestamp()"]),
            ),
            (
                "a reading a statement already writes as a call",
                "SELECT now() AS ts",
                None,
            ),
            (
                "a month added to a date",
                "SELECT date '2024-01-31' + interval '1' month AS next_month",
                Some(vec!["date_add('month', 1, DATE '2024-01-31')"]),
            ),
            (
                "a day taken off a date",
                "SELECT date '2024-01-31' - interval '1' day AS before",
                Some(vec!["date_add('day', -1, DATE '2024-01-31')"]),
            ),
            (
                "a span written in front of the value it moves",
                "SELECT interval '2' hour + timestamp '2024-01-31 00:00:00' AS later",
                Some(vec![
                    "date_add('hour', 2, TIMESTAMP '2024-01-31 00:00:00')",
                ]),
            ),
            (
                "a zone conversion",
                "SELECT timestamp '2012-10-31 01:00 UTC' AT TIME ZONE 'America/Los_Angeles' AS t",
                Some(vec![
                    "at_timezone(TIMESTAMP '2012-10-31 01:00 UTC', 'America/Los_Angeles')",
                ]),
            ),
            (
                "an ordinary sum, which the engine computes as it stands",
                "SELECT 1 + 2 AS three",
                None,
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = as_calls(sql);
            match expected {
                None => assert!(
                    actual.is_none(),
                    "case {case:?}: expected the statement to be handed on as written, got \
                     {actual:?}"
                ),
                Some(fragments) => {
                    let rewritten = actual.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the statement to be rewritten, got none")
                    });
                    for fragment in fragments {
                        assert!(
                            rewritten.contains(fragment),
                            "case {case:?}: expected the rewrite to carry {fragment:?}, got \
                             {rewritten:?}"
                        );
                    }
                }
            }
        }
    }

    /// RULE: an array written out is named as the document this engine carries a collection as,
    /// wherever it stands.
    #[test]
    fn an_array_written_out_is_named_as_the_document_it_is_carried_as() {
        // (case, the statement submitted, what the engine must be handed)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("no array at all", "SELECT 1 AS one", None),
            (
                "an array of numbers",
                "SELECT cardinality(ARRAY[1, 2, 3]) AS n",
                Some("SELECT cardinality(__athena_array(1, 2, 3)) AS n"),
            ),
            (
                "an array of strings",
                "SELECT array_join(ARRAY['x', 'y'], '-') AS j",
                Some("SELECT array_join(__athena_array('x', 'y'), '-') AS j"),
            ),
            (
                "an array of arrays",
                "SELECT cardinality(ARRAY[ARRAY[1], ARRAY[2]]) AS n",
                Some(
                    "SELECT cardinality(__athena_array(__athena_array(1), __athena_array(2))) \
                     AS n",
                ),
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = as_documents(sql);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the elements written out make up the document a collection reading then addresses,
    /// and an element that is itself a document is carried as that document.
    #[test]
    fn the_elements_written_out_make_up_the_document_the_collection_is_carried_as() {
        let connection = ::rusqlite::Connection::open_in_memory().expect("an engine to register on");
        register_trino_syntax(&connection).expect("the constructor must register");

        // (the call, the document it builds)
        let cases: Vec<(&str, &str)> = vec![
            ("__athena_array(1, 2, 3)", "[1,2,3]"),
            ("__athena_array('a', 'b')", r#"["a","b"]"#),
            ("__athena_array()", "[]"),
            ("__athena_array(1, NULL)", "[1,null]"),
            ("__athena_array(__athena_array(1))", "[[1]]"),
            ("__athena_array(1.5)", "[1.5]"),
        ];

        for (expression, expected) in &cases {
            let answered: Option<String> = connection
                .query_row(&format!("SELECT {expression}"), [], |row| row.get(0))
                .unwrap_or_else(|error| panic!("case {expression:?}: the engine refused: {error}"));
            assert_eq!(
                answered.as_deref(),
                Some(*expected),
                "case {expression:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
