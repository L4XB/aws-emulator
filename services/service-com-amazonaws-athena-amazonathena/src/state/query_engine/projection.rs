// SPDX-License-Identifier: CC0-1.0

//! The NAME and the TYPE a projected column has by the STATEMENT'S OWN projection,
//! whatever the engine under [`super`] answered for it.
//!
//! A column's type is a property of the EXPRESSION projected, not of the values that
//! expression happened to produce: Athena types `count(...)` as a 64-bit integer whether it
//! counts three rows or none, and an average as a double even where every value averaged was
//! NULL. The engine under [`super`] answers only the storage class of the values it produced
//! — all its integers are 64-bit, and it narrows nothing — so a column it computed is typed
//! here, off the parse of the submitted statement, and only the columns no signature fixes
//! are left to the values (see [`super::ColumnType::widened`]).
//!
//! A column's NAME is a property of the projection in the same way: Athena names a projected
//! EXPRESSION the query does not alias after that expression's POSITION in the select list
//! ([`crate::state::catalog_sql::statement::unnamed_column`], the one place this tree spells
//! that name), never after the text of the expression, while a projected column REFERENCE
//! keeps the name of the column it reads. The engine under [`super`] answers a computed
//! column's name as the SQL text that produced it, so the projected name is read here and
//! that name is what a result set reports — in its metadata and in the header line of the
//! results object written from it.
//!
//! Nothing here decides an ANSWER from the statement's text: the rows and the values are the
//! engine's, and what this reading contributes is the name and the type the projected
//! expression has.

use ::sqlparser::ast::{
    BinaryOperator, DataType, Expr, Function, Query, Select, SelectItem, SetExpr,
    Statement as SqlStatement, TableFactor, UnaryOperator, Value as SqlValue, Values,
    WildcardAdditionalOptions,
};

use super::checked_arithmetic;
use super::exact_decimal::{self, EXACT_DECIMAL_FUNCTION, MAX_DECIMAL_PRECISION};
use super::relation_columns::ENGINE_VALUES_COLUMN_PREFIX;
use super::temporal_casts;
use super::trino_syntax;
use super::typed_literals::{self, TEMPORAL_LITERAL_FUNCTION};
use super::{ColumnType, SourceColumnTypes};
use crate::state::catalog_sql::statement::{parse_statements, unnamed_column};

/// The aggregate and window functions whose result type Athena fixes whatever they are
/// applied to, each with that type.
///
/// Source: Athena's SQL reference, which is Trino's — its aggregate functions chapter gives
/// `count` and `count_if` the 64-bit integer type and `avg` the double type over every
/// numeric argument, and its window functions chapter gives the ranking functions
/// (`row_number`, `rank`, `dense_rank`, `ntile`) the 64-bit integer type. A function whose
/// result type DEPENDS on its argument — `sum`, `min`, `max`, the value window functions — is
/// deliberately absent: its type is the argument's, which the values the engine produced
/// already report.
const FIXED_RESULT_FUNCTIONS: &[(&str, ColumnType)] = &[
    ("count", ColumnType::BigInt),
    ("count_if", ColumnType::BigInt),
    // `approx_distinct(x)` is "the approximate number of distinct input values", which the
    // same chapter gives the 64-bit integer type whatever x is.
    ("approx_distinct", ColumnType::BigInt),
    // The truth-valued folds of that chapter — `bool_and(x)`, `bool_or(x)` and the `every(x)`
    // alias — answer a boolean whatever they fold.
    ("bool_and", ColumnType::Boolean),
    ("bool_or", ColumnType::Boolean),
    ("every", ColumnType::Boolean),
    ("row_number", ColumnType::BigInt),
    ("rank", ColumnType::BigInt),
    ("dense_rank", ColumnType::BigInt),
    ("ntile", ColumnType::BigInt),
    ("avg", ColumnType::Double),
    // The date/time readings of Athena's own library whose result type their signature fixes:
    // `from_iso8601_timestamp(string) → timestamp(3) with time zone` — the reading carries the
    // ZONE the text it reads may state, which is why its own type is the zoned one —
    // `from_iso8601_date(string) → date` and `date_format(timestamp, format) → varchar`.
    ("from_iso8601_timestamp", ColumnType::ZonedTimestamp),
    ("from_iso8601_date", ColumnType::Date),
    ("date_format", ColumnType::VarChar),
    // `date_parse(string, format) → timestamp` reads the other way, and
    // `from_unixtime(unixtime) → timestamp` names the instant a count of seconds since the
    // epoch addresses.
    ("date_parse", ColumnType::Timestamp),
    ("from_unixtime", ColumnType::Timestamp),
    // The same pair under the JVM datetime formatter's own pattern notation:
    // `format_datetime(timestamp, format) → varchar` renders an instant by one and
    // `parse_datetime(string, format) → timestamp with time zone` reads one under it — the
    // zoned type for the same reason `from_iso8601_timestamp`'s is zoned, the reading
    // carrying the offset its text may state.
    ("format_datetime", ColumnType::VarChar),
    ("parse_datetime", ColumnType::ZonedTimestamp),
    // The COLLECTION readings of the same reference whose own signature fixes a type whatever
    // collection they are given (see [`super::trino_collections`]): `cardinality(x) → bigint`
    // and `array_position(x, element) → bigint` answer a count and a position,
    // `contains(x, element) → boolean` a truth value, and `array_join(x, delimiter) → varchar`
    // the elements written out as text. A reading whose result is one ELEMENT of the
    // collection, or a collection of its own, is deliberately absent: its type is the
    // element's, which the values the engine produced already report.
    ("cardinality", ColumnType::BigInt),
    ("array_position", ColumnType::BigInt),
    ("contains", ColumnType::Boolean),
    ("array_join", ColumnType::VarChar),
    // The readings of those same chapters whose result is itself a COLLECTION — `array_sort`,
    // `array_distinct` and `slice` answer an array of their argument's elements, and
    // `map_keys(x) → array(K)` and `map_values(x) → array(V)` answer the halves of a map's
    // entries — so each is typed, and its values rendered, as the array it is (see
    // [`super::ColumnType::Array`]).
    ("array_sort", ColumnType::Array),
    ("array_distinct", ColumnType::Array),
    // `array_agg(x)` answers "an array created from the input x elements", so the fold's own
    // result is the collection it built (see [`super::trino_aggregates`]).
    ("array_agg", ColumnType::Array),
    ("slice", ColumnType::Array),
    ("map_keys", ColumnType::Array),
    ("map_values", ColumnType::Array),
    // `map(array(K), array(V))` answers "a map created using the given key/value arrays", which
    // is typed, and rendered, as the map it is (see [`super::ColumnType::Map`]).
    ("map", ColumnType::Map),
    // The MATH readings whose signature fixes an approximate result whatever they are applied
    // to: Trino's own chapter gives `power`, `sqrt`, `cbrt`, `ln`, `log2`, `log10`, `log`,
    // `exp` and the trigonometric readings the `double` type. `ceil`, `floor`, `truncate`,
    // `mod` and `sign` are deliberately absent: each answers a value of its argument's own
    // type, which the values the engine produced already report.
    ("power", ColumnType::Double),
    ("pow", ColumnType::Double),
    ("sqrt", ColumnType::Double),
    ("cbrt", ColumnType::Double),
    ("ln", ColumnType::Double),
    ("log2", ColumnType::Double),
    ("log10", ColumnType::Double),
    ("log", ColumnType::Double),
    ("exp", ColumnType::Double),
    ("sin", ColumnType::Double),
    ("cos", ColumnType::Double),
    ("tan", ColumnType::Double),
    ("asin", ColumnType::Double),
    ("acos", ColumnType::Double),
    ("atan", ColumnType::Double),
    ("atan2", ColumnType::Double),
    ("degrees", ColumnType::Double),
    ("radians", ColumnType::Double),
    ("pi", ColumnType::Double),
    ("e", ColumnType::Double),
    // The NON-FINITE values of the approximate type, and the readings that ask about one:
    // `nan() → double` and `infinity() → double` answer a double, and `is_nan(x)`,
    // `is_finite(x)` and `is_infinite(x)` a truth value.
    ("nan", ColumnType::Double),
    ("infinity", ColumnType::Double),
    ("is_nan", ColumnType::Boolean),
    ("is_finite", ColumnType::Boolean),
    ("is_infinite", ColumnType::Boolean),
    ("to_unixtime", ColumnType::Double),
    // The STRING readings whose signature fixes a type: a position and a code point are whole
    // numbers, `starts_with` and `ends_with` truth values, and the rest character data — except
    // `split`, which answers the array of the fields it split out.
    ("strpos", ColumnType::BigInt),
    ("codepoint", ColumnType::Integer),
    ("starts_with", ColumnType::Boolean),
    ("ends_with", ColumnType::Boolean),
    ("lower", ColumnType::VarChar),
    ("upper", ColumnType::VarChar),
    ("lpad", ColumnType::VarChar),
    ("rpad", ColumnType::VarChar),
    ("reverse", ColumnType::VarChar),
    ("split_part", ColumnType::VarChar),
    ("chr", ColumnType::VarChar),
    ("split", ColumnType::Array),
    // The REGULAR-EXPRESSION readings: a match is a truth value, a count a whole number, an
    // extracted or replaced value character data, and the plural forms arrays.
    ("regexp_like", ColumnType::Boolean),
    ("regexp_count", ColumnType::BigInt),
    ("regexp_extract", ColumnType::VarChar),
    ("regexp_replace", ColumnType::VarChar),
    ("regexp_extract_all", ColumnType::Array),
    ("regexp_split", ColumnType::Array),
    // The JSON readings: `json_extract_scalar` and `json_format` answer character data,
    // `json_size` and `json_array_length` whole numbers, and the two truth-valued ones truth
    // values. `json_extract` and `json_parse` answer a JSON value, whose type is the type of
    // the value they found, which the values the engine produced already report.
    ("json_extract_scalar", ColumnType::VarChar),
    ("json_format", ColumnType::VarChar),
    ("json_size", ColumnType::BigInt),
    ("json_array_length", ColumnType::BigInt),
    ("json_array_contains", ColumnType::Boolean),
    ("is_json_scalar", ColumnType::Boolean),
    // The CALENDAR readings: the current instant carries the zone it is stated in,
    // `current_date` is a calendar day, `localtimestamp` an instant without a zone, a zone
    // conversion a zoned instant, a field or a difference a whole number, and the last day of a
    // month a calendar day. `date_add` and `date_trunc` are absent: each answers a value of its
    // argument's own type.
    ("now", ColumnType::ZonedTimestamp),
    // The same three readings under the KEYWORD names Athena's own SQL writes them as, which
    // is how a statement writes them where it calls nothing (`super::trino_syntax` names each
    // as the call of the reading it stands for before the engine is handed the statement).
    ("current_timestamp", ColumnType::ZonedTimestamp),
    ("current_date", ColumnType::Date),
    ("localtimestamp", ColumnType::Timestamp),
    ("__athena_current_date", ColumnType::Date),
    ("__athena_localtimestamp", ColumnType::Timestamp),
    ("at_timezone", ColumnType::ZonedTimestamp),
    ("with_timezone", ColumnType::ZonedTimestamp),
    ("last_day_of_month", ColumnType::Date),
    ("date_diff", ColumnType::BigInt),
    ("year", ColumnType::BigInt),
    ("quarter", ColumnType::BigInt),
    ("month", ColumnType::BigInt),
    ("week", ColumnType::BigInt),
    ("week_of_year", ColumnType::BigInt),
    ("year_of_week", ColumnType::BigInt),
    ("yow", ColumnType::BigInt),
    ("day", ColumnType::BigInt),
    ("day_of_month", ColumnType::BigInt),
    ("day_of_week", ColumnType::BigInt),
    ("dow", ColumnType::BigInt),
    ("day_of_year", ColumnType::BigInt),
    ("doy", ColumnType::BigInt),
    ("hour", ColumnType::BigInt),
    ("minute", ColumnType::BigInt),
    ("second", ColumnType::BigInt),
    ("millisecond", ColumnType::BigInt),
];

/// The aggregate and window functions whose result type is their ARGUMENT's, so a call of
/// one over a column of stored data has the type that column is declared as.
///
/// Source: the same SQL reference — its aggregate functions chapter words `min(x)` and
/// `max(x)` as "the minimum/maximum value of all input values" and `arbitrary(x)` as "an
/// arbitrary non-null value", and its window functions chapter words the value functions
/// (`first_value`, `last_value`, `nth_value`, `lag`, `lead`) as a value of the window's own
/// rows: each answers one of the values it was given, which is a value of the argument's own
/// type. `sum` is NOT one of them: it accumulates, which is why it has a rule of its own
/// ([`SUMMED_RESULT_FUNCTION`]).
const ARGUMENT_TYPED_FUNCTIONS: &[&str] = &[
    "min",
    "max",
    "arbitrary",
    // `approx_percentile(x, percentage)` answers "the approximate percentile for all input
    // values of x", which is a value of x's own type; `max_by(x, y)` and `min_by(x, y)`
    // answer "the value of x associated with the maximum/minimum value of y", which is one
    // of the values of x.
    "approx_percentile",
    "max_by",
    "min_by",
    "first_value",
    "last_value",
    "nth_value",
    "lag",
    "lead",
];

/// The aggregate that ADDS its argument up, whose result type is the argument's own except
/// over the exact-integer types: the same reference gives the sum over an integer argument
/// the 64-bit integer type, because that is the width the sum accumulates in — a total of
/// 32-bit values is not held to 32 bits.
const SUMMED_RESULT_FUNCTION: &str = "sum";

/// The CALENDAR readings whose result type is the type of the date/time value they are applied
/// to, with WHICH argument carries that value.
///
/// Source: Trino's date and time functions chapter — `date_add(unit, value, timestamp)` "adds
/// an interval value of type unit to timestamp" and `date_trunc(unit, x)` answers "x truncated
/// to unit": each answers a value of the same type it was given, so adding a month to a `date`
/// answers a `date` and truncating a `timestamp` answers a `timestamp`. A reading whose
/// signature fixes a type whatever it is applied to is in [`FIXED_RESULT_FUNCTIONS`] instead.
const CALENDAR_ARGUMENT_FUNCTIONS: &[(&str, usize)] = &[("date_add", 2), ("date_trunc", 1)];

/// The type each column of the statement `sql` projects has by its own expression, in
/// projection order — `None` for a column whose type the statement does not fix, which is
/// the one left to the values the run produced.
///
/// A WILDCARD stands for the columns of the relations the statement reads, so it contributes
/// as many columns as those relations hold: the ones a relation the statement WRITES OUT
/// carries are typed by the statement's own text as well ([`RelationColumns`]), and a wildcard
/// over them projects those types.
///
/// The answer is EMPTY where the projection's columns cannot be matched up with the result's
/// one for one: text that is no single query, a set operation, and a wildcard over a relation
/// whose columns the statement's own text does not name. A caller uses the answer only when it
/// is as long as the result set is wide.
pub(super) fn fixed_column_types(
    sql: &str,
    source_types: &SourceColumnTypes,
) -> Vec<Option<ColumnType>> {
    let Some(select) = projected_select(sql) else {
        return Vec::new();
    };
    let read = RelationColumns::of(&select, source_types, 0);
    let mut types = Vec::with_capacity(select.projection.len());
    for item in &select.projection {
        match item {
            SelectItem::UnnamedExpr(expression) => {
                types.push(fixed_type_of_read(expression, source_types, &read));
            }
            SelectItem::ExprWithAlias { expr, .. } => {
                types.push(fixed_type_of_read(expr, source_types, &read));
            }
            // A wildcard that states what it leaves out, renames or replaces projects columns
            // this reading does not name, so the projection is matched up with the result not
            // at all rather than by a width this reading guessed at.
            SelectItem::Wildcard(options) if options == &WildcardAdditionalOptions::default() => {
                match read.projected_by_a_wildcard() {
                    Some(expanded) => types.extend(expanded),
                    None => return Vec::new(),
                }
            }
            SelectItem::Wildcard(..) | SelectItem::QualifiedWildcard(..) => return Vec::new(),
        }
    }
    types
}

/// How many relations deep one statement is read before this reading stops: a relation nested
/// deeper than that is one whose columns nothing here names.
const MAX_RELATION_DEPTH: usize = 8;

/// The columns the relations one query reads carry, where the statement's OWN TEXT names them:
/// an inline table whose rows the statement writes out, and a derived query whose projection
/// names one column each.
///
/// Such a relation is declared by no catalog entry and by nothing the engine under [`super`]
/// holds — the relation is the statement's own — so the type of one of its columns is what the
/// expressions standing in that column fix, which is the same reading a PROJECTED expression is
/// typed by ([`fixed_type_of_read`]). What this adds is where those expressions are written: a
/// reference to such a column has the type its relation gives it, and a wildcard over such a
/// relation projects exactly those columns.
#[derive(Debug, Default)]
struct RelationColumns {
    /// One entry per relation read, in the order the `FROM` clause names them: its columns,
    /// each the name it carries and the type the statement fixes for it.
    relations: Vec<Vec<(String, Option<ColumnType>)>>,
    /// Whether the columns of EVERY relation the query reads are named here — what decides
    /// whether a wildcard over them can be matched up with the result at all.
    names_every_relation: bool,
}

impl RelationColumns {
    /// The columns the relations `select` reads carry, as its own text names them.
    fn of(select: &Select, source_types: &SourceColumnTypes, depth: usize) -> Self {
        let mut held = Self::default();
        if depth >= MAX_RELATION_DEPTH {
            return held;
        }
        held.names_every_relation = true;
        for table in &select.from {
            let read = ::std::iter::once(&table.relation)
                .chain(table.joins.iter().map(|join| &join.relation));
            for factor in read {
                match written_relation(factor, source_types, depth) {
                    Some(columns) => held.relations.push(columns),
                    None => held.names_every_relation = false,
                }
            }
        }
        held
    }

    /// The type the statement fixes for the column `name`, and `None` where it fixes none —
    /// which is also what a name two of the relations read carry under DIFFERENT types answers,
    /// since such a reference names no one column.
    fn column(&self, name: &str) -> Option<ColumnType> {
        let folded = name.to_ascii_lowercase();
        let mut found: Option<Option<ColumnType>> = None;
        for columns in &self.relations {
            for (column, column_type) in columns {
                if !column.eq_ignore_ascii_case(&folded) {
                    continue;
                }
                match found {
                    None => found = Some(*column_type),
                    Some(held) if held == *column_type => {}
                    Some(_) => return None,
                }
            }
        }
        found.flatten()
    }

    /// The types a WILDCARD projects: every column those relations carry, in the order the
    /// relations are read and their columns declared — and `None` where any relation the query
    /// reads carries columns this reading does not name, since the width of the projection is
    /// then unknown.
    fn projected_by_a_wildcard(&self) -> Option<Vec<Option<ColumnType>>> {
        self.names_every_relation.then(|| {
            self.relations
                .iter()
                .flat_map(|columns| columns.iter().map(|(_, column_type)| *column_type))
                .collect()
        })
    }
}

/// The columns one relation of a `FROM` clause carries, where the statement's own text names
/// them — `None` for a relation whose columns it does not, which is every relation read out of
/// stored data (those the engine and the catalog declare) and every form this reading does not
/// name a column list for.
fn written_relation(
    factor: &TableFactor,
    source_types: &SourceColumnTypes,
    depth: usize,
) -> Option<Vec<(String, Option<ColumnType>)>> {
    let TableFactor::Derived {
        subquery, alias, ..
    } = factor
    else {
        return None;
    };
    let mut columns = written_columns(subquery, source_types, depth.saturating_add(1))?;
    // A relation alias may name the relation's COLUMNS as well, position by position, and those
    // are the names they carry for the rest of the statement.
    let renamed = alias
        .as_ref()
        .map(|alias| alias.columns.as_slice())
        .filter(|columns| !columns.is_empty());
    if let Some(renamed) = renamed {
        if renamed.len() != columns.len() {
            return None;
        }
        for (column, named) in columns.iter_mut().zip(renamed) {
            column.0 = named.name.value.clone();
        }
    }
    Some(columns)
}

/// The columns the relation a derived query carries: the ones its projection names, or the
/// values of an inline table's rows.
fn written_columns(
    query: &Query,
    source_types: &SourceColumnTypes,
    depth: usize,
) -> Option<Vec<(String, Option<ColumnType>)>> {
    match query.body.as_ref() {
        SetExpr::Select(select) => {
            let read = RelationColumns::of(select, source_types, depth);
            let mut columns = Vec::with_capacity(select.projection.len());
            for (position, item) in select.projection.iter().enumerate() {
                let projected = match item {
                    SelectItem::UnnamedExpr(expression) => expression,
                    SelectItem::ExprWithAlias { expr, .. } => expr,
                    // A wildcard's width is the relation's own rather than the select list's,
                    // so a query carrying one names no column list here.
                    SelectItem::Wildcard(..) | SelectItem::QualifiedWildcard(..) => return None,
                };
                columns.push((
                    projected_name(item, position)?,
                    fixed_type_of_read(projected, source_types, &read),
                ));
            }
            Some(columns)
        }
        SetExpr::Values(values) => Some(inline_table_columns(values, source_types)),
        // A set operation's columns are the ones both its bodies carry, which is a reading of
        // two projections rather than of one: nothing here claims a column list for it.
        _ => None,
    }
}

/// The columns an INLINE TABLE carries: one per value of its rows, under the name the engine
/// gives the columns of such a relation, and typed by what the row expressions standing in each
/// column fix.
///
/// A column every row types the same way has that type. A row whose expression fixes NO type
/// says nothing about the column — a value of a declared type and a literal stand in the same
/// column, and it is the declaration that types it — while two rows that fix DIFFERENT types
/// have the type that holds both where one does ([`widest`]), and none at all otherwise, which
/// leaves the column to the values the run produced.
fn inline_table_columns(
    values: &Values,
    source_types: &SourceColumnTypes,
) -> Vec<(String, Option<ColumnType>)> {
    let width = values.rows.iter().map(Vec::len).max().unwrap_or_default();
    // A relation whose rows are not all of one width is no relation of this grammar; what each
    // row holds is read by position all the same, so a position no row fills is typed by
    // nothing.
    let read = RelationColumns::default();
    (0..width)
        .map(|position| {
            let mut held: Option<ColumnType> = None;
            let mut agreed = true;
            for row in &values.rows {
                let Some(found) = row
                    .get(position)
                    .and_then(|expression| fixed_type_of_read(expression, source_types, &read))
                else {
                    continue;
                };
                held = match held {
                    None => Some(found),
                    Some(held) => match widest(held, found) {
                        Some(widest) => Some(widest),
                        None => {
                            agreed = false;
                            break;
                        }
                    },
                };
            }
            (
                format!(
                    "{ENGINE_VALUES_COLUMN_PREFIX}{}",
                    position.saturating_add(1)
                ),
                agreed.then_some(held).flatten(),
            )
        })
        .collect()
}

/// The type that holds the values of BOTH `held` and `found`, and `None` where neither type
/// holds the other's values — in which case the column the two stand in is typed by nothing.
///
/// Source: Trino's type-coercion rule for the exact-numeric type, under which the common type of
/// two `decimal(p, s)` keeps every digit of each: its scale is the greater of the two scales and
/// its whole part the greater of the two whole parts, bounded by the largest precision the type
/// has.
fn widest(held: ColumnType, found: ColumnType) -> Option<ColumnType> {
    if held == found {
        return Some(held);
    }
    let largest = i32::try_from(MAX_DECIMAL_PRECISION).unwrap_or(i32::MAX);
    match (held, found) {
        (
            ColumnType::Decimal {
                precision: held,
                scale: held_scale,
            },
            ColumnType::Decimal {
                precision: found,
                scale: found_scale,
            },
        ) => {
            let scale = held_scale.max(found_scale);
            let whole = held
                .saturating_sub(held_scale)
                .max(found.saturating_sub(found_scale));
            Some(ColumnType::Decimal {
                precision: whole.saturating_add(scale).clamp(1, largest),
                scale,
            })
        }
        _ => None,
    }
}

/// The name the statement `sql` PROJECTS each of its columns under, in projection order —
/// `None` for a column the projection names nothing of its own for, which is the one the
/// engine's own name already reports.
///
/// A projected EXPRESSION the query does not alias is named by its POSITION in the select
/// list ([`unnamed_column`]); a projected column reference carries the name of the column it
/// reads, and an aliased projection the alias — both of which the engine answers already, so
/// neither is renamed here.
///
/// EMPTY under exactly the conditions [`fixed_column_types`] is empty, and for the same
/// reason: the projection's columns cannot be matched up with the result's one for one. A
/// caller uses the answer only when it is as long as the result set is wide.
pub(super) fn projected_names(sql: &str) -> Vec<Option<String>> {
    let Some(items) = projected_items(sql) else {
        return Vec::new();
    };
    let mut names = Vec::with_capacity(items.len());
    for (position, item) in items.iter().enumerate() {
        let named = match item {
            // A column reference projects the column it reads, under that column's own name.
            SelectItem::UnnamedExpr(Expr::Identifier(..) | Expr::CompoundIdentifier(..))
            | SelectItem::ExprWithAlias { .. } => None,
            SelectItem::UnnamedExpr(..) => Some(unnamed_column(position)),
            SelectItem::Wildcard(..) | SelectItem::QualifiedWildcard(..) => return Vec::new(),
        };
        names.push(named);
    }
    names
}

/// The NAME each column the statement `sql` projects CARRIES, in projection order: the alias
/// where the projection names one, the column's own name where it projects a reference, and the
/// name its POSITION gives an expression the query does not alias ([`unnamed_column`]).
///
/// EMPTY under exactly the conditions [`projected_names`] is empty, and for the same reason:
/// the projection's columns cannot be matched up with the result's one for one. A caller uses
/// the answer only when it is as long as the result set is wide.
pub(super) fn projected_column_names(sql: &str) -> Vec<String> {
    let Some(items) = projected_items(sql) else {
        return Vec::new();
    };
    let mut names = Vec::with_capacity(items.len());
    for (position, item) in items.iter().enumerate() {
        let Some(named) = projected_name(item, position) else {
            return Vec::new();
        };
        names.push(named);
    }
    names
}

/// The NAME the projection gives the column it projects at `position` — the alias where it
/// names one, the column's own name where it projects a reference, and the name its POSITION
/// gives an expression the query does not alias ([`unnamed_column`]).
///
/// `None` for a WILDCARD, which names no one column: it stands for as many columns as the
/// relation it reads holds.
fn projected_name(item: &SelectItem, position: usize) -> Option<String> {
    Some(match item {
        SelectItem::ExprWithAlias { alias, .. } => alias.value.clone(),
        SelectItem::UnnamedExpr(Expr::Identifier(ident)) => ident.value.clone(),
        SelectItem::UnnamedExpr(Expr::CompoundIdentifier(parts)) => parts.last()?.value.clone(),
        SelectItem::UnnamedExpr(..) => unnamed_column(position),
        SelectItem::Wildcard(..) | SelectItem::QualifiedWildcard(..) => return None,
    })
}

/// The items ONE query's select list projects, or `None` for text that is no single query of
/// one select list — which is what leaves both readings above empty.
///
/// Parsed through the one reader this crate reads a submitted statement with, so the bounds
/// it holds a parse to (the token count, the recursion limit) hold here too.
fn projected_items(sql: &str) -> Option<Vec<SelectItem>> {
    projected_select(sql).map(|select| select.projection)
}

/// The ONE select the statement `sql` is, or `None` for text that is no single query of one
/// select list; see [`projected_items`], which is the half of it that reads the select list.
fn projected_select(sql: &str) -> Option<Select> {
    let parsed = parse_statements(sql)
        .and_then(|mut statements| (statements.len() == 1).then(|| statements.remove(0)))?;
    let SqlStatement::Query(query) = parsed else {
        return None;
    };
    let query: &Query = query.as_ref();
    let SetExpr::Select(select) = query.body.as_ref() else {
        return None;
    };
    Some(select.as_ref().clone())
}

/// The type `expression` has whatever it evaluates to, where Athena's own signature for it
/// gives it one.
///
/// Five readings, each a property of the EXPRESSION and not of a value:
///
/// * a CAST names the type its value is read to, which is the type the column has;
/// * a BOOLEAN-valued expression — the `TRUE`/`FALSE` literal, a comparison, a logical
///   operator, a null or range test — is boolean, however the engine under [`super`] stores
///   the answer (it has no boolean type and answers 1 and 0);
/// * an exact-decimal reading ([`super::exact_decimal`]) is the `DECIMAL` of the precision
///   and scale that reading names;
/// * a function whose result type Athena fixes ([`FIXED_RESULT_FUNCTIONS`]) has that type;
/// * a function whose result type is its ARGUMENT's ([`ARGUMENT_TYPED_FUNCTIONS`],
///   [`SUMMED_RESULT_FUNCTION`]) over a column of stored data has the type that column is
///   DECLARED as, which is a property of the catalog entry and not of the values the run
///   happened to read.
///
/// `read` is what the statement's own text fixes for the columns of the relations it WRITES OUT
/// ([`RelationColumns`]), which is where a reference to one of those columns takes its type
/// from.
fn fixed_type_of_read(
    expression: &Expr,
    source_types: &SourceColumnTypes,
    read: &RelationColumns,
) -> Option<ColumnType> {
    match expression {
        // A parenthesised expression is the expression inside it.
        Expr::Nested(inner) => fixed_type_of_read(inner, source_types, read),
        Expr::Function(function) => fixed_result_type(function)
            .or_else(|| calendar_argument_type(function, source_types, read))
            .or_else(|| argument_typed_result(function, source_types, read)),
        Expr::Cast { data_type, .. } => cast_type(data_type),
        // A COLUMN REFERENCE to a relation the statement WRITES OUT has the type that
        // relation's own text fixes for it, whatever that type is: nothing else declares such a
        // column, so the engine holds its values in whichever storage class the expressions
        // standing in it produced.
        //
        // A reference to a column of STORED data is left to the engine's own declaration, which
        // already names its type — except where that declared type is a COLLECTION: the engine
        // holds such a column as the document the stored object carried it in, so its
        // declaration names character data where the catalog declared a collection (see
        // [`super::LocalColumn::reported`]).
        Expr::Identifier(..) | Expr::CompoundIdentifier(..) => named_column(expression)
            .and_then(|named| read.column(&named))
            .or_else(|| {
                declared_column_type(expression, source_types)
                    .filter(|declared| matches!(declared, ColumnType::Array))
            }),
        Expr::Value(value) => matches!(value.value, SqlValue::Boolean(..))
            .then_some(ColumnType::Boolean),
        // Every operator below answers a truth value: the comparisons, the logical
        // connectives and the tests a predicate is written with.
        Expr::BinaryOp { op, .. } if answers_a_truth_value(op) => Some(ColumnType::Boolean),
        Expr::UnaryOp {
            op: UnaryOperator::Not,
            ..
        } => Some(ColumnType::Boolean),
        Expr::IsNull(..)
        | Expr::IsNotNull(..)
        | Expr::IsTrue(..)
        | Expr::IsNotTrue(..)
        | Expr::IsFalse(..)
        | Expr::IsNotFalse(..)
        | Expr::IsDistinctFrom(..)
        | Expr::IsNotDistinctFrom(..)
        | Expr::Between { .. }
        | Expr::Like { .. }
        | Expr::ILike { .. }
        | Expr::InList { .. }
        | Expr::InSubquery { .. }
        | Expr::Exists { .. } => Some(ColumnType::Boolean),
        _ => None,
    }
}

/// Whether `op` answers a TRUTH VALUE whatever it is applied to: the comparison operators
/// and the logical connectives, each of which Athena types boolean.
fn answers_a_truth_value(op: &BinaryOperator) -> bool {
    matches!(
        op,
        BinaryOperator::Eq
            | BinaryOperator::NotEq
            | BinaryOperator::Lt
            | BinaryOperator::LtEq
            | BinaryOperator::Gt
            | BinaryOperator::GtEq
            | BinaryOperator::And
            | BinaryOperator::Or
            | BinaryOperator::Xor
    )
}

/// The type a CAST's target names, as the result set reports it — `None` for a type this
/// engine computes no value of, which is left to the value the run produced.
///
/// Each integer width is reported under its OWN name, which is the type a column DECLARED in
/// that width reports as well (`crate::state::catalog_sql::data::engine_type`), so one type
/// name is reported for a value whichever of the two named it.
fn cast_type(data_type: &DataType) -> Option<ColumnType> {
    match data_type {
        DataType::Boolean | DataType::Bool => Some(ColumnType::Boolean),
        // A cast to a DATE/TIME type is typed by the type it names, exactly as the reading that
        // replaces such a cast is ([`temporal_casts`]): a statement the engine is handed carries
        // that reading, and one read before the rewrite — a view's own query, whose columns are
        // typed where the view is resolved — carries the cast itself.
        DataType::Date => Some(ColumnType::Date),
        DataType::Time(..) => Some(ColumnType::Time),
        DataType::Timestamp(_, zone) => Some(match zone {
            ::sqlparser::ast::TimezoneInfo::WithTimeZone
            | ::sqlparser::ast::TimezoneInfo::Tz => ColumnType::ZonedTimestamp,
            _ => ColumnType::Timestamp,
        }),
        DataType::TinyInt(..) | DataType::Int8(..) => Some(ColumnType::TinyInt),
        DataType::SmallInt(..) | DataType::Int16 => Some(ColumnType::SmallInt),
        DataType::Int(..) | DataType::Integer(..) | DataType::Int32 => {
            Some(ColumnType::Integer)
        }
        DataType::BigInt(..) => Some(ColumnType::BigInt),
        DataType::Float(..)
        | DataType::Real
        | DataType::Double(..)
        | DataType::DoublePrecision => Some(ColumnType::Double),
        DataType::Char(..)
        | DataType::Varchar(..)
        | DataType::CharVarying(..)
        | DataType::Text
        | DataType::String(..) => Some(ColumnType::VarChar),
        DataType::Binary(..) | DataType::Varbinary(..) | DataType::Blob(..) => {
            Some(ColumnType::VarBinary)
        }
        // A cast to the EXACT-NUMERIC type is typed by the precision and scale that type
        // declares ([`exact_decimal::athena_decimal`], the one reading of them), exactly as the
        // reading that replaces such a cast where the statement PROJECTS it is
        // ([`exact_decimal`]): the cast itself is what a statement carries wherever that
        // rewriting does not reach, and both name the same type.
        DataType::Decimal(..) | DataType::Numeric(..) | DataType::Dec(..) => {
            let (precision, scale) = exact_decimal::athena_decimal(data_type)?;
            Some(ColumnType::Decimal {
                precision: i32::try_from(precision).ok()?,
                scale: i32::try_from(scale).ok()?,
            })
        }
        _ => None,
    }
}

/// The type Athena's own signature fixes for the reading `named`, whatever it is applied to —
/// `None` for a name whose result type its argument decides, and for every other name.
///
/// The one place [`FIXED_RESULT_FUNCTIONS`] is read by NAME rather than off a parsed call, for a
/// reader that has the name already (`super::checked_arithmetic`).
pub(super) fn signature_type(named: &str) -> Option<ColumnType> {
    FIXED_RESULT_FUNCTIONS
        .iter()
        .find(|(fixed, _)| *fixed == named)
        .map(|(_, column_type)| *column_type)
}

/// The fixed result type of `function`, if it is one of [`FIXED_RESULT_FUNCTIONS`] or the
/// exact-decimal reading, whose type is the precision and scale it was called with.
///
/// The name is the LAST part of the function's name — a qualified name names the same
/// function — read without its quoting and folded, because a function name is matched
/// without regard to case.
fn fixed_result_type(function: &Function) -> Option<ColumnType> {
    let name = folded_function_name(function)?;
    if name == EXACT_DECIMAL_FUNCTION {
        return exact_decimal_type(function);
    }
    // A typed date/time literal is typed by the type its own literal names, which the reading
    // that replaced it carries (see [`typed_literals`]).
    if name == TEMPORAL_LITERAL_FUNCTION {
        return typed_literals::projected_type(function);
    }
    // A cast to a date/time type, and the `TRY_CAST` form of one, are typed by the type the
    // cast named, which the reading that replaced it carries (see [`temporal_casts`]).
    if let Some(reported) = temporal_casts::projected_type(function) {
        return Some(reported);
    }
    // An ARRAY written out is typed as the collection it is, and checked arithmetic by the
    // width its own expression has (see [`trino_syntax`], [`checked_arithmetic`]).
    if let Some(reported) =
        trino_syntax::projected_type(function).or_else(|| checked_arithmetic::projected_type(function))
    {
        return Some(reported);
    }
    signature_type(&name)
}

/// The type a call whose result type is its ARGUMENT's has, read off the declared type of the
/// column that argument names — `None` for any other function, for a call over an expression
/// that is no column reference, and for a column the run read no declaration of.
///
/// The argument is read as a column REFERENCE alone: an expression computed from a column has
/// the type of that computation, which no declaration decides. A `sum` over one of the
/// exact-integer types is the one call whose type is not literally its argument's — it
/// accumulates into the 64-bit integer type ([`SUMMED_RESULT_FUNCTION`]).
fn argument_typed_result(
    function: &Function,
    source_types: &SourceColumnTypes,
    read: &RelationColumns,
) -> Option<ColumnType> {
    let name = folded_function_name(function)?;
    let summed = name == SUMMED_RESULT_FUNCTION;
    if !summed && !ARGUMENT_TYPED_FUNCTIONS.contains(&name.as_str()) {
        return None;
    }
    let declared = declared_argument_type(function, source_types, read)?;
    Some(match declared {
        ColumnType::TinyInt | ColumnType::SmallInt | ColumnType::Integer | ColumnType::BigInt
            if summed =>
        {
            ColumnType::BigInt
        }
        declared => declared,
    })
}

/// The type a CALENDAR reading answers, which is the type of the date/time value it was applied
/// to ([`CALENDAR_ARGUMENT_FUNCTIONS`]) — read off that argument's OWN expression, which is
/// where a typed literal, a cast and a reading of the current instant each carry their type.
///
/// Only a date/time type is answered: a calendar reading over an expression of any other type
/// answers no value of these types, so the column is left to the values the run produced.
fn calendar_argument_type(
    function: &Function,
    source_types: &SourceColumnTypes,
    read: &RelationColumns,
) -> Option<ColumnType> {
    use ::sqlparser::ast::{FunctionArg, FunctionArgExpr, FunctionArgumentList, FunctionArguments};

    let name = folded_function_name(function)?;
    let (_, at) = CALENDAR_ARGUMENT_FUNCTIONS
        .iter()
        .find(|(named, _)| *named == name.as_str())?;
    let FunctionArguments::List(FunctionArgumentList { args, .. }) = &function.args else {
        return None;
    };
    let FunctionArg::Unnamed(FunctionArgExpr::Expr(argument)) = args.get(*at)? else {
        return None;
    };
    let reported = fixed_type_of_read(argument, source_types, read)?;
    matches!(
        reported,
        ColumnType::Date | ColumnType::Time | ColumnType::Timestamp | ColumnType::ZonedTimestamp
    )
    .then_some(reported)
}

/// The type of the column one call's FIRST argument names, where that argument is a reference
/// to a column of the stored data the run read or to one of a relation the statement writes out.
fn declared_argument_type(
    function: &Function,
    source_types: &SourceColumnTypes,
    read: &RelationColumns,
) -> Option<ColumnType> {
    use ::sqlparser::ast::{FunctionArg, FunctionArgExpr, FunctionArgumentList, FunctionArguments};

    let FunctionArguments::List(FunctionArgumentList { args, .. }) = &function.args else {
        return None;
    };
    let [FunctionArg::Unnamed(FunctionArgExpr::Expr(argument)), ..] = &args[..] else {
        return None;
    };
    named_column(argument)
        .and_then(|named| read.column(&named))
        .or_else(|| declared_column_type(argument, source_types))
}

/// The declared type of the column `expression` REFERS to, and `None` where it refers to no
/// one column of the stored data the run read.
fn declared_column_type(
    expression: &Expr,
    source_types: &SourceColumnTypes,
) -> Option<ColumnType> {
    *source_types.get(&named_column(expression)?.to_ascii_lowercase())?
}

/// The name of the column `expression` REFERS to, and `None` where it refers to no one column.
///
/// A qualified name's LAST part is the column; the ones in front of it name the relation it is
/// read from.
fn named_column(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Nested(inner) => named_column(inner),
        Expr::Identifier(ident) => Some(ident.value.clone()),
        Expr::CompoundIdentifier(parts) => Some(parts.last()?.value.clone()),
        _ => None,
    }
}

/// The name of `function` as a call is matched by: the LAST part of its name — a qualified name
/// names the same function — read without its quoting and folded, because a function name is
/// matched without regard to case.
fn folded_function_name(function: &Function) -> Option<String> {
    Some(
        function
            .name
            .0
            .last()?
            .to_string()
            .trim_matches('"')
            .to_ascii_lowercase(),
    )
}

/// The `DECIMAL` type an exact-decimal reading produces: the precision and the scale its
/// call names, which the rewriting that built the call wrote as whole numbers.
fn exact_decimal_type(function: &Function) -> Option<ColumnType> {
    use ::sqlparser::ast::{FunctionArg, FunctionArgExpr, FunctionArgumentList, FunctionArguments};

    let FunctionArguments::List(FunctionArgumentList { args, .. }) = &function.args else {
        return None;
    };
    let [_, precision, scale] = &args[..] else {
        return None;
    };
    let whole = |argument: &FunctionArg| -> Option<i32> {
        let FunctionArg::Unnamed(FunctionArgExpr::Expr(Expr::Value(value))) = argument else {
            return None;
        };
        let SqlValue::Number(digits, _) = &value.value else {
            return None;
        };
        digits.parse::<i32>().ok()
    };
    Some(ColumnType::Decimal {
        precision: whole(precision)?,
        scale: whole(scale)?,
    })
}

/// Compare timestamp expressions by instant even when their displayed zones differ.
/// Leave ordinary text and unzoned comparisons to the usual SQL operators.
pub(super) fn clock_comparison(expression: &Expr, types: &SourceColumnTypes) -> Option<Expr> {
    let Expr::BinaryOp { left, op, right } = expression else {
        return None;
    };
    if !matches!(
        op,
        BinaryOperator::Eq
            | BinaryOperator::NotEq
            | BinaryOperator::Lt
            | BinaryOperator::LtEq
            | BinaryOperator::Gt
            | BinaryOperator::GtEq
    ) {
        return None;
    }
    let key = |expr: &Expr| {
        let kind = fixed_type_of_read(expr, types, &RelationColumns::default())
            .or_else(|| declared_column_type(expr, types));
        (kind == Some(ColumnType::ZonedTimestamp)).then(|| {
            Box::new(trino_syntax::call(
                super::trino_calendar::INSTANT_KEY,
                vec![expr.clone()],
            ))
        })
    };
    Some(Expr::BinaryOp {
        left: key(left)?,
        op: op.clone(),
        right: key(right)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The declared types of the columns the cases below read, as the stored objects a run
    /// materialises declare them.
    fn source_types() -> SourceColumnTypes {
        [
            ("amount", Some(ColumnType::BigInt)),
            ("quantity", Some(ColumnType::Integer)),
            ("price", Some(ColumnType::Double)),
            ("label", Some(ColumnType::VarChar)),
            ("active", Some(ColumnType::Boolean)),
            // A name two of the objects declare differently carries no type.
            ("mixed", None),
        ]
        .into_iter()
        .map(|(name, column_type)| (name.to_string(), column_type))
        .collect()
    }

    /// RULE: an aggregate or window function whose result type is its ARGUMENT's reports the
    /// type the stored column that argument names is declared as — except for the sum of an
    /// exact-integer column, which accumulates in the 64-bit integer type.
    ///
    /// The rows span what the rule generalises over: which function is called, the declared
    /// type of the argument (both integer widths, an approximate type, character data, a
    /// boolean), how the argument is written (bare, qualified, quoted, parenthesised), the
    /// case the call is written in, whether the call carries a window, a column no object
    /// declares and one two objects declare differently, and the expressions the rule does
    /// not reach (a computed argument, another function).
    #[test]
    fn an_argument_typed_aggregate_reports_the_declared_type_of_its_argument() {
        // (case, the statement, the types its projection fixes)
        let cases: Vec<(&str, &str, Vec<Option<ColumnType>>)> = vec![
            (
                "the sum of a 64-bit integer column",
                "SELECT sum(amount) AS total FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "the sum of a 32-bit integer column, which accumulates wider",
                "SELECT sum(quantity) AS total FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "the sum of an approximate column, which stays approximate",
                "SELECT sum(price) AS total FROM items",
                vec![Some(ColumnType::Double)],
            ),
            (
                "the least and greatest of an integer column",
                "SELECT min(amount) AS lo, max(amount) AS hi FROM items",
                vec![Some(ColumnType::BigInt), Some(ColumnType::BigInt)],
            ),
            (
                "the least of a 32-bit integer column, which stays as declared",
                "SELECT min(quantity) AS lo FROM items",
                vec![Some(ColumnType::Integer)],
            ),
            (
                "the greatest of a character column",
                "SELECT max(label) AS last FROM items",
                vec![Some(ColumnType::VarChar)],
            ),
            (
                "the greatest of a boolean column",
                "SELECT max(active) AS any_active FROM items",
                vec![Some(ColumnType::Boolean)],
            ),
            (
                "a windowed sum",
                "SELECT sum(amount) OVER (PARTITION BY label) AS running FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "a value window function",
                "SELECT first_value(price) OVER (ORDER BY amount) AS first FROM items",
                vec![Some(ColumnType::Double)],
            ),
            (
                "a qualified argument",
                "SELECT sum(items.amount) AS total FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "a quoted argument",
                "SELECT sum(\"amount\") AS total FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "a parenthesised argument",
                "SELECT sum((amount)) AS total FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "the call written in upper case",
                "SELECT SUM(amount) AS total FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "a column no stored object declares",
                "SELECT sum(unknown_column) AS total FROM items",
                vec![None],
            ),
            (
                "a column two stored objects declare differently",
                "SELECT max(mixed) AS latest FROM items",
                vec![None],
            ),
            (
                "an argument computed from a column, whose type no declaration decides",
                "SELECT sum(amount * 2) AS total FROM items",
                vec![None],
            ),
            (
                "a counting aggregate, whose type its own signature fixes",
                "SELECT count(amount) AS n FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "an average over an integer column, which is approximate",
                "SELECT avg(amount) AS mean FROM items",
                vec![Some(ColumnType::Double)],
            ),
        ];

        let source_types = source_types();
        for (case, sql, expected) in &cases {
            let actual = fixed_column_types(sql, &source_types);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the fixed types {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the columns of a relation the statement WRITES OUT are typed by that relation's
    /// own text, so a reference to one of them and a wildcard standing for them report those
    /// types rather than the storage class the engine produced the values in.
    ///
    /// The rows span what the rule generalises over: the type the text fixes (a boolean, a
    /// calendar day, the exact-numeric type at two precisions), the form the relation is
    /// written in (an inline table, a derived query, two of them joined), how the columns are
    /// projected (a wildcard, by name, under an aggregate, beside another expression), and the
    /// relations whose columns the text does NOT name — which are typed where they were before.
    #[test]
    fn the_columns_a_statement_writes_out_are_typed_by_its_own_text() {
        // (case, the statement, the types its projection fixes)
        let cases: Vec<(&str, &str, Vec<Option<ColumnType>>)> = vec![
            (
                "a wildcard over an inline table of typed nulls",
                "SELECT * FROM (VALUES (CAST(NULL AS boolean), CAST(NULL AS date))) AS t(b, d)",
                vec![Some(ColumnType::Boolean), Some(ColumnType::Date)],
            ),
            (
                "one column of that relation, read by name",
                "SELECT d FROM (VALUES (CAST(NULL AS boolean), CAST(NULL AS date))) AS t(b, d)",
                vec![Some(ColumnType::Date)],
            ),
            (
                "the same column, read through the relation's own name",
                "SELECT t.d FROM (VALUES (CAST(NULL AS boolean), CAST(NULL AS date))) AS t(b, d)",
                vec![Some(ColumnType::Date)],
            ),
            (
                "a wildcard over a derived query",
                "SELECT * FROM (SELECT CAST(NULL AS boolean) AS b) AS t",
                vec![Some(ColumnType::Boolean)],
            ),
            (
                "two written relations joined",
                "SELECT * FROM (VALUES (CAST(NULL AS boolean))) AS t(b) \
                 CROSS JOIN (VALUES (CAST(NULL AS date))) AS u(d)",
                vec![Some(ColumnType::Boolean), Some(ColumnType::Date)],
            ),
            (
                "an exact-numeric column two rows declare at different precisions",
                "SELECT * FROM (VALUES (CAST(NULL AS decimal(4,1))), \
                 (CAST(NULL AS decimal(3,1)))) AS t(m)",
                vec![Some(ColumnType::Decimal {
                    precision: 4,
                    scale: 1,
                })],
            ),
            (
                "an aggregate over a written column",
                "SELECT max(m) AS most FROM (VALUES (CAST(NULL AS decimal(4,1)))) AS t(m)",
                vec![Some(ColumnType::Decimal {
                    precision: 4,
                    scale: 1,
                })],
            ),
            (
                "a wildcard beside a projected expression",
                "SELECT *, count(*) AS n FROM (VALUES (CAST(NULL AS boolean))) AS t(b)",
                vec![Some(ColumnType::Boolean), Some(ColumnType::BigInt)],
            ),
            (
                "a column of untyped literals, which the values decide",
                "SELECT * FROM (VALUES (1), (2)) AS t(n)",
                vec![None],
            ),
            (
                "a column two written relations carry under different types",
                "SELECT b FROM (VALUES (CAST(NULL AS boolean))) AS t(b) \
                 CROSS JOIN (VALUES (CAST(NULL AS date))) AS u(b)",
                vec![None],
            ),
            (
                "a wildcard over a relation the statement does not write out",
                "SELECT * FROM items",
                Vec::new(),
            ),
            (
                "a relation whose alias names more columns than its rows hold",
                "SELECT * FROM (VALUES (1)) AS t(a, b)",
                Vec::new(),
            ),
        ];

        let source_types = source_types();
        for (case, sql, expected) in &cases {
            let actual = fixed_column_types(sql, &source_types);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the fixed types {expected:?}, got {actual:?}"
            );
        }
    }

    /// A projected expression whose signature fixes its type is typed by that signature, one
    /// whose type depends on its argument is left to the values, and a projection that
    /// cannot be matched up with the result's columns one for one is not typed at all.
    #[test]
    fn the_types_read_off_a_projection_are_the_ones_its_signatures_fix() {
        // (case, the statement, the types its projection fixes). The rows differ along the
        // kind of projected expression, the number of columns, whether the function is
        // written in another case or qualified, and whether the projection can be matched up
        // with the result's columns at all.
        let cases: Vec<(&str, &str, Vec<Option<ColumnType>>)> = vec![
            (
                "a counting aggregate over every row",
                "SELECT count(*) AS n FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "the same aggregate written without an alias",
                "SELECT count(*) FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "a counting aggregate in upper case over distinct values",
                "SELECT COUNT(DISTINCT name) AS names FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "an average, whose type no value decides",
                "SELECT avg(price) AS mean FROM items",
                vec![Some(ColumnType::Double)],
            ),
            (
                "a ranking window function",
                "SELECT row_number() OVER (ORDER BY id) AS position FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "an aggregate whose type is its argument's",
                "SELECT sum(price) AS total, max(price) AS dearest FROM items",
                vec![None, None],
            ),
            (
                "a mix of fixed and value-decided columns",
                "SELECT id, count(*) AS n, price * 2 AS doubled FROM items",
                vec![None, Some(ColumnType::BigInt), None],
            ),
            (
                "a parenthesised aggregate",
                "SELECT (count(*)) AS n FROM items",
                vec![Some(ColumnType::BigInt)],
            ),
            (
                "a projection carrying a wildcard",
                "SELECT *, count(*) AS n FROM items",
                Vec::new(),
            ),
            (
                "a statement that is no query at all",
                "INSERT INTO items VALUES (1)",
                Vec::new(),
            ),
            ("text that parses as nothing", "not a statement", Vec::new()),
        ];

        for (case, sql, expected) in &cases {
            let actual = fixed_column_types(sql, &SourceColumnTypes::new());
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the fixed types {expected:?}, got {actual:?}"
            );
        }
    }

    /// A projected expression the query does not alias is named by its POSITION in the
    /// select list; a projected column reference and an aliased projection are named by the
    /// projection itself, so neither is renamed.
    #[test]
    fn an_unaliased_projected_expression_is_named_by_its_position() {
        // (case, the statement, the name the projection gives each column). The rows differ
        // along the kind of projected expression (aggregate, arithmetic, literal, function,
        // column reference), the position the unaliased one sits at, how wide the projection
        // is, and whether it can be matched up with the result's columns at all.
        let cases: Vec<(&str, &str, Vec<Option<String>>)> = vec![
            (
                "an unaliased aggregate, the only column",
                "SELECT count(*) FROM items",
                vec![Some("_col0".to_string())],
            ),
            (
                "the same aggregate under an alias",
                "SELECT count(*) AS n FROM items",
                vec![None],
            ),
            (
                "an unaliased expression after a named column",
                "SELECT id, price * 2 FROM items",
                vec![None, Some("_col1".to_string())],
            ),
            (
                "two unaliased literals",
                "SELECT 1, 'two'",
                vec![Some("_col0".to_string()), Some("_col1".to_string())],
            ),
            (
                "an unaliased expression between two aliased ones",
                "SELECT min(id) AS lowest, max(id), count(*) AS n FROM items",
                vec![None, Some("_col1".to_string()), None],
            ),
            (
                "a qualified column reference",
                "SELECT items.id FROM items",
                vec![None],
            ),
            (
                "a projection carrying a wildcard",
                "SELECT *, count(*) FROM items",
                Vec::new(),
            ),
            (
                "a statement that is no query at all",
                "INSERT INTO items VALUES (1)",
                Vec::new(),
            ),
            ("text that parses as nothing", "not a statement", Vec::new()),
        ];

        for (case, sql, expected) in &cases {
            let actual = projected_names(sql);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected the projected names {expected:?}, got {actual:?}"
            );
        }
    }
}
