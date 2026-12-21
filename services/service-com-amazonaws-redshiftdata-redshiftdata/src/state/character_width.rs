// SPDX-License-Identifier: CC0-1.0

//! The WIDTH a character column declares, and what the warehouse stores for a
//! value wider than it.
//!
//! A data warehouse declares a character column's width in BYTES — "the maximum
//! number of bytes" a `CHAR(n)` or `VARCHAR(n)` holds, which is why a value of
//! four multibyte characters does not fit a `VARCHAR(4)` — and that width is a
//! CONSTRAINT on what the column may hold, not a hint: a value whose UTF-8
//! encoding is wider is refused, and the statement that wrote it fails carrying
//! the value-too-long sentence. The one exception is an overflow of BLANKS: a
//! value every byte of which past the width is a blank is stored CUT to the
//! width, because those blanks say nothing about the value.
//!
//! The engine behind this service declares no such constraint. It reads
//! `VARCHAR(4)` as an affinity — the declaration says how a value is converted,
//! never how wide it may be — so a value of any length is stored in any
//! character column, which is data the warehouse cannot hold at all.
//!
//! So the constraint is put where the engine has none, in the two halves the
//! rest of this crate's engine-side semantics are built from (see
//! [`super::warehouse_types`] for the same shape):
//!
//! * the engine function this registers on every connection ([`install`]): one
//!   that answers the value a column of a given declaration STORES, and refuses
//!   in the warehouse's own words for a value no such column can hold;
//! * the rewriting that puts it around every value a statement WRITES into such
//!   a column ([`enforced`]): the engine computes the value, and the call around
//!   it decides what the column takes.
//!
//! The rewrite is on the PARSE — the statement is re-rendered from the tree it
//! changed — so nothing is spliced into the submitted text, and the value the
//! check sees is the value the engine computed rather than a literal read out of
//! that text: a parameter, a function call and a subquery are all constrained
//! the same way.
//!
//! A `COPY` reads its values out of Amazon S3 rather than from a statement, so
//! it applies the same rule at the point it reads a field
//! ([`super::copy_load`]) — one rule, read from here by both.

use rusqlite::functions::{Context, FunctionFlags};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, Error, Result};
use sqlparser::ast::{
    AssignmentTarget, Expr, Function, FunctionArg, FunctionArgExpr, FunctionArgumentList,
    FunctionArguments, Ident, ObjectName, ObjectNamePart, Query, SelectItem, SetExpr, Statement,
    TableFactor, TableObject, Value as SqlValue,
};

use super::join_planning::DeclaredColumns;

/// The name the engine function is registered and called under.
///
/// It is no name of the warehouse's own SQL: the leading underscores mark it as
/// a name this crate writes into a statement of its own, so a statement of the
/// caller's cannot be mistaken for one the rewriting below produced.
pub const WIDTH_FUNCTION: &str = "__redshift_character_width";

/// How many arguments it takes: the value, the width the column declares, and
/// the type the refusal names.
const WIDTH_ARGUMENTS: i32 = 3;

/// The BLANK a character value may overflow its column's width with: the space
/// the warehouse's own documentation calls a blank, which is what a padded value
/// carries.
const BLANK: u8 = b' ';

/// What a character column's declaration says about the values it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Declared {
    /// The width it declares, in BYTES.
    pub width: usize,
    /// The type a refusal names, as the warehouse's engine spells it.
    pub type_name: &'static str,
}

/// The CHARACTER types of the warehouse, each spelled as a declaration may
/// spell it, with the type a refusal names it by and the width a declaration
/// naming none gives it.
///
/// Source: the Amazon Redshift *Database Developer Guide*, "Character types" —
/// the fixed-length family `CHAR`/`CHARACTER`/`NCHAR`/`BPCHAR` and the
/// variable-length family `VARCHAR`/`CHARACTER VARYING`/`NVARCHAR`/`TEXT`, whose
/// lengths that chapter states "in bytes". A declaration naming no length takes
/// the default the same chapter gives it: one byte for the fixed-length family
/// and 256 for the variable-length one (the same defaults this crate already
/// reports for such a column, see [`super::column_metadata`]). The type name is
/// the one that family's engine states a refusal with, which is the SQL standard
/// spelling rather than the alias a declaration used.
const CHARACTER_TYPES: &[(&str, &str, usize)] = &[
    ("char", FIXED_LENGTH_TYPE, 1),
    ("character", FIXED_LENGTH_TYPE, 1),
    ("nchar", FIXED_LENGTH_TYPE, 1),
    ("bpchar", FIXED_LENGTH_TYPE, 1),
    ("varchar", VARYING_TYPE, 256),
    ("character varying", VARYING_TYPE, 256),
    ("nvarchar", VARYING_TYPE, 256),
    ("text", VARYING_TYPE, 256),
];

/// How a refusal names the fixed-length family.
const FIXED_LENGTH_TYPE: &str = "character";

/// How a refusal names the variable-length family.
const VARYING_TYPE: &str = "character varying";

/// The widest a `VARCHAR` is, in bytes, which is what the length `MAX` names:
/// the *Character types* chapter's own maximum for that type.
const WIDEST_VARYING: usize = 65_535;

/// The length `MAX` a declaration may name instead of a number.
const WIDEST_LENGTH: &str = "max";

/// What a column declared `written` holds, or `None` when that declaration is
/// not a character type's — a column of any other type, and one declared with no
/// type at all, which this constraint says nothing about.
#[must_use]
pub fn declared(written: &str) -> Option<Declared> {
    let (name, length) = split(written);
    let (_, type_name, default) = CHARACTER_TYPES
        .iter()
        .find(|(alias, _, _)| name == *alias)?;
    Some(Declared {
        width: length.unwrap_or(*default),
        type_name,
    })
}

/// A declaration's type NAME and the length it carries: its words with the
/// spacing collapsed and folded, and the number inside its parentheses.
///
/// A length that is not a number is no length — except `MAX`, which the dialect
/// writes for the widest value of the type.
fn split(written: &str) -> (String, Option<usize>) {
    let (head, inside) = match written.split_once('(') {
        Some((head, rest)) => (head, rest.split_once(')').map(|(length, _)| length)),
        None => (written, None),
    };
    let name = head
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ")
        .to_ascii_lowercase();
    let length = inside.and_then(|length| {
        let length = length.trim();
        if length.eq_ignore_ascii_case(WIDEST_LENGTH) {
            return Some(WIDEST_VARYING);
        }
        length.parse().ok()
    });
    (name, length)
}

/// The bytes a character column of `width` bytes STORES for `value`, or `None`
/// for a value no such column can hold.
///
/// A value that fits is stored whole. One that does not is stored cut to the
/// width when every byte past the width is a blank, and is otherwise no value of
/// the column at all.
#[must_use]
pub fn fitted_bytes(value: &[u8], width: usize) -> Option<&[u8]> {
    if value.len() <= width {
        return Some(value);
    }
    value[width..]
        .iter()
        .all(|byte| *byte == BLANK)
        .then(|| &value[..width])
}

/// The same for a character string. The cut is at a character boundary whenever
/// it happens at all: the byte at the width is a blank, which is no part of a
/// multibyte character.
#[must_use]
pub fn fitted(value: &str, width: usize) -> Option<&str> {
    fitted_bytes(value.as_bytes(), width).and_then(|fitted| std::str::from_utf8(fitted).ok())
}

/// `value` cut to AT MOST `width` bytes at a character boundary: the longest
/// prefix of it a column of that width holds, whatever the overflow carries.
///
/// What the rule above stores is a value that fits or a blank overflow cut to
/// the width; this is the cut a LOAD asked to truncate its columns makes instead
/// of rejecting the row ([`super::copy_load`]), so a character is never cut in
/// half.
#[must_use]
pub fn cut_to(value: &str, width: usize) -> &str {
    if value.len() <= width {
        return value;
    }
    let mut end = width;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

/// How the warehouse states that a value is wider than the column it was written
/// into: the type that column declares, carrying its declared width.
#[must_use]
pub fn too_long_message(declared: &Declared) -> String {
    format!(
        "value too long for type {}({})",
        declared.type_name, declared.width
    )
}

/// Register the constraint on `connection`, so a statement the rewriting below
/// has put it in is planned and run by the engine like any other call.
pub fn install(connection: &Connection) -> Result<()> {
    // Deterministic: what a column stores for a value depends on nothing but
    // that value and the column's declaration.
    let pure = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    connection.create_scalar_function(WIDTH_FUNCTION, WIDTH_ARGUMENTS, pure, stored)
}

/// What the column stores for the value this call was handed.
///
/// A value of a type that is not a character string is answered unchanged: the
/// engine's own affinity converts it on the way into the column, and nothing
/// here second-guesses that conversion.
fn stored(ctx: &Context<'_>) -> Result<Value> {
    let declared = Declared {
        width: ctx.get::<i64>(1).ok().and_then(|width| usize::try_from(width).ok()).unwrap_or(0),
        type_name: type_name(&ctx.get::<String>(2).unwrap_or_default()),
    };
    match ctx.get_raw(0) {
        ValueRef::Null => Ok(Value::Null),
        ValueRef::Integer(integer) => Ok(Value::Integer(integer)),
        ValueRef::Real(real) => Ok(Value::Real(real)),
        ValueRef::Text(bytes) => fitted_bytes(bytes, declared.width)
            .map(|fitted| Value::Text(String::from_utf8_lossy(fitted).into_owned()))
            .ok_or_else(|| failed(too_long_message(&declared))),
        ValueRef::Blob(bytes) => fitted_bytes(bytes, declared.width)
            .map(|fitted| Value::Blob(fitted.to_vec()))
            .ok_or_else(|| failed(too_long_message(&declared))),
    }
}

/// The type name a call carries, read back as one of the two families' own
/// names: the rewriting writes one of them, and anything else is reported as the
/// variable-length family, whose refusal is the one a character column states.
fn type_name(written: &str) -> &'static str {
    if written == FIXED_LENGTH_TYPE {
        FIXED_LENGTH_TYPE
    } else {
        VARYING_TYPE
    }
}

/// The engine error the constraint reports: the value is wider than the column
/// it was written into.
fn failed(message: String) -> Error {
    Error::UserFunctionError(message.into())
}

/// Put the constraint around every value `statement` writes into a character
/// column, and report whether anything was wrapped.
///
/// `columns` is what the engine declares about the relations the statement
/// names, which is where each target column's declaration is read from — so the
/// width enforced is the one the table was really created with and never one
/// read off the statement.
pub fn enforced(statement: &mut Statement, columns: &dyn DeclaredColumns) -> bool {
    match statement {
        Statement::Insert(insert) => {
            let TableObject::TableName(name) = &insert.table else {
                return false;
            };
            let Some(table) = sole_name(name) else {
                return false;
            };
            let targets = insert_targets(&table, &insert.columns, columns);
            if targets.iter().all(Option::is_none) {
                return false;
            }
            insert
                .source
                .as_deref_mut()
                .is_some_and(|source| constrained_source(source, &targets))
        }
        Statement::Update {
            table, assignments, ..
        } => {
            let TableFactor::Table { name, .. } = &table.relation else {
                return false;
            };
            let Some(table) = sole_name(name) else {
                return false;
            };
            let held = columns.declared_columns(&table);
            let mut changed = false;
            for assignment in assignments {
                let AssignmentTarget::ColumnName(column) = &assignment.target else {
                    continue;
                };
                let Some(column) = column.0.last().and_then(ObjectNamePart::as_ident) else {
                    continue;
                };
                let Some(target) = declaration_of(&held, &column.value) else {
                    continue;
                };
                constrain(&mut assignment.value, &target);
                changed = true;
            }
            changed
        }
        _ => false,
    }
}

/// The name a relation is held under, when the statement names it with the ONE
/// part an engine name has by the time the constraint is applied — every name a
/// statement wrote has had its schema merged into it by then
/// ([`super::redshift_sql`]).
fn sole_name(name: &ObjectName) -> Option<String> {
    let [part] = name.0.as_slice() else {
        return None;
    };
    Some(part.as_ident()?.value.clone())
}

/// The declaration of each column an insert's values map onto, in the order the
/// record's values are written in: the columns the statement NAMES, or every
/// column of the table in the order it declares them when the statement names
/// none.
fn insert_targets(
    table: &str,
    named: &[Ident],
    columns: &dyn DeclaredColumns,
) -> Vec<Option<Declared>> {
    let held = columns.declared_columns(table);
    if named.is_empty() {
        return held.iter().map(|(_, written)| declared(written)).collect();
    }
    named
        .iter()
        .map(|column| declaration_of(&held, &column.value))
        .collect()
}

/// The declaration of the column `name`, among the ones a relation declares.
fn declaration_of(columns: &[(String, String)], name: &str) -> Option<Declared> {
    columns
        .iter()
        .find(|(held, _)| held.eq_ignore_ascii_case(name))
        .and_then(|(_, written)| declared(written))
}

/// Put the constraint around every value the SOURCE of an insert produces for a
/// constrained column, and report whether anything was wrapped.
///
/// A source written as rows of VALUES carries one expression per column, and a
/// source written as a query one projected expression per column. A projection
/// this cannot map onto the columns one for one — a wildcard, which stands for
/// however many columns its relation declares — is left exactly as written: the
/// values it produces are a relation's own, and that relation's columns carry
/// their own declarations.
fn constrained_source(source: &mut Query, targets: &[Option<Declared>]) -> bool {
    let mut changed = false;
    match source.body.as_mut() {
        SetExpr::Values(values) => {
            for row in &mut values.rows {
                for (index, value) in row.iter_mut().enumerate() {
                    let Some(Some(target)) = targets.get(index) else {
                        continue;
                    };
                    constrain(value, target);
                    changed = true;
                }
            }
        }
        SetExpr::Select(select) => {
            if select.projection.iter().any(|item| {
                !matches!(
                    item,
                    SelectItem::UnnamedExpr(_) | SelectItem::ExprWithAlias { .. }
                )
            }) {
                return false;
            }
            for (index, item) in select.projection.iter_mut().enumerate() {
                let Some(Some(target)) = targets.get(index) else {
                    continue;
                };
                match item {
                    SelectItem::UnnamedExpr(value)
                    | SelectItem::ExprWithAlias { expr: value, .. } => {
                        constrain(value, target);
                        changed = true;
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    changed
}

/// Replace one value with the call that answers what its column stores for it.
fn constrain(value: &mut Expr, target: &Declared) {
    let taken = std::mem::replace(value, Expr::Identifier(Ident::new("")));
    *value = call(
        vec![
            taken,
            Expr::Value(SqlValue::Number(target.width.to_string(), false).with_empty_span()),
            Expr::Value(
                SqlValue::SingleQuotedString(target.type_name.to_string()).with_empty_span(),
            ),
        ],
    );
}

/// One call of the constraint over `arguments`, built as the tree the statement
/// is re-rendered from.
fn call(arguments: Vec<Expr>) -> Expr {
    Expr::Function(Function {
        name: ObjectName(vec![ObjectNamePart::Identifier(Ident::new(WIDTH_FUNCTION))]),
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

    /// Which declarations carry a width, and what that width is: every alias of
    /// both character families, each with and without a declared length, and the
    /// types that declare no character width at all.
    #[test]
    fn a_character_declaration_carries_the_width_it_names() {
        let cases = [
            ("VARCHAR(4)", Some((4, VARYING_TYPE))),
            ("varchar(65535)", Some((65535, VARYING_TYPE))),
            // A length the dialect writes for the widest value of the type.
            ("VARCHAR(MAX)", Some((WIDEST_VARYING, VARYING_TYPE))),
            ("character varying (12)", Some((12, VARYING_TYPE))),
            ("NVARCHAR(7)", Some((7, VARYING_TYPE))),
            // The documented defaults for a declaration naming no length.
            ("VARCHAR", Some((256, VARYING_TYPE))),
            ("TEXT", Some((256, VARYING_TYPE))),
            ("CHAR(8)", Some((8, FIXED_LENGTH_TYPE))),
            ("character(3)", Some((3, FIXED_LENGTH_TYPE))),
            ("BPCHAR", Some((1, FIXED_LENGTH_TYPE))),
            ("CHAR", Some((1, FIXED_LENGTH_TYPE))),
            // Not character types: no width of this kind at all.
            ("INTEGER", None),
            ("DECIMAL(10,2)", None),
            ("VARBYTE(64)", None),
            ("SUPER", None),
            ("", None),
        ];
        for (written, expected) in cases {
            let read = declared(written).map(|read| (read.width, read.type_name));
            assert_eq!(
                read, expected,
                "case {written:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// What a column of a given width stores for a value: the value whole where
    /// it fits in BYTES, cut to the width where everything past it is a blank,
    /// and nothing at all otherwise.
    #[test]
    fn a_column_stores_a_value_that_fits_in_bytes_or_cuts_a_blank_overflow() {
        let cases = [
            // Fits, counted in bytes.
            ("abcd", 4, Some("abcd")),
            ("ab", 4, Some("ab")),
            ("", 4, Some("")),
            // Four characters, five bytes: wider than four bytes.
            ("abcé", 4, None),
            ("é", 1, None),
            ("é", 2, Some("é")),
            // Every byte past the width is a blank, so the value is cut to it.
            ("ab    ", 2, Some("ab")),
            ("ab    ", 4, Some("ab  ")),
            ("ab    ", 6, Some("ab    ")),
            ("é    ", 2, Some("é")),
            // A blank overflow is blanks ALONE: one other character in it makes
            // the value one the column cannot hold.
            ("ab   c", 2, None),
            ("ab\t", 2, None),
            // The width every column of the fixed-length family takes by
            // default.
            ("a", 1, Some("a")),
            ("ab", 1, None),
            ("a ", 1, Some("a")),
        ];
        for (value, width, expected) in cases {
            let stored = fitted(value, width);
            assert_eq!(
                stored, expected,
                "case {value:?} into width {width}: expected {expected:?}, got {stored:?}"
            );
        }
    }

    /// The refusal names the type the column declares, carrying its width.
    #[test]
    fn the_refusal_names_the_declared_type_and_width() {
        let cases = [
            ("VARCHAR(4)", "value too long for type character varying(4)"),
            ("TEXT", "value too long for type character varying(256)"),
            ("CHAR(8)", "value too long for type character(8)"),
        ];
        for (written, expected) in cases {
            let declaration =
                declared(written).unwrap_or_else(|| panic!("case {written:?}: must be a width"));
            let message = too_long_message(&declaration);
            assert_eq!(
                message, expected,
                "case {written:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
