// SPDX-License-Identifier: CC0-1.0

//! The TYPED DATE AND TIME LITERALS of this dialect, and the INTERVAL
//! arithmetic written over them.
//!
//! Amazon Redshift is PostgreSQL-derived, so a statement writes an instant as a
//! typed literal (`TIMESTAMP '2026-01-01 00:00:00'`, `DATE '2026-01-01'`,
//! `TIME '10:20:30'`) and a span of time as an `INTERVAL` literal, which it
//! SCALES by a number and adds to or subtracts from an instant
//! (`TIMESTAMP '…' + (n * INTERVAL '1 second')`). The engine behind this service
//! has neither form: it reads the type name in front of a literal as an alias
//! and `INTERVAL` as nothing at all, so the statement fails at the operator. So
//! both are read here, off the statement's own parse, and handed to the engine as
//! work it really does:
//!
//! * a typed literal of a date or time type is the VALUE it denotes
//!   ([`respell_instant_literal`]), written in the one text form the engine holds
//!   and compares such a value in ([`date_parts::written_timestamp`]);
//! * the `+` or `-` of an instant and an interval is that instant SHIFTED by the
//!   span ([`respell_interval_arithmetic`]), computed by the implementation of
//!   `DATEADD` this emulator already registers on every connection
//!   ([`date_parts`]) — on the CALENDAR for the months a span carries, and as a
//!   duration for its microseconds, which is the arithmetic this server
//!   documents ("when adding an interval value to a timestamp, the months are
//!   added first").
//!
//! A span is read in the two independent fields one carries — calendar MONTHS
//! and MICROSECONDS — because a month is not a fixed number of days: adding one
//! month to the last day of January is not the same instant as adding 30 days to
//! it. Each field is carried as the NUMERIC EXPRESSION it is rather than as a
//! number, so a span the statement scales by an expression of its own
//! (`(a.n * 500) * INTERVAL '1 second'`) is the span that expression names, and
//! the engine is what computes it per row.
//!
//! Nothing else is rewritten: an interval the statement writes anywhere other
//! than beside an instant, one written as a range of fields (`'1 2' DAY TO
//! HOUR`), a typed literal of a zoned type, and a span written over an operand
//! chain deeper than [`MAX_OPERAND_DEPTH`] are left exactly as the caller wrote
//! them, for the engine to report on. Every pass this module makes is bounded
//! by that depth and by [`MAX_INTERVAL_FIELDS`], and an operand of the
//! statement is MOVED into what replaces it rather than re-rendered as text, so
//! neither the stack a reading takes nor the text it builds is the caller's to
//! choose.

use sqlparser::ast::{BinaryOperator, DataType, Expr, Interval, TimezoneInfo, UnaryOperator};
use sqlparser::ast::{
    Function, FunctionArg, FunctionArgExpr, FunctionArguments, Value as SqlValue, ValueWithSpan,
};
use sqlparser::dialect::RedshiftSqlDialect;
use sqlparser::parser::Parser;

use crate::state::date_parts;

/// The function an instant shifted by one field of a span is computed by:
/// `DATEADD(<date part>, <count>, <instant>)`, the implementation
/// [`date_parts::install`] registers on every connection.
const SHIFT_FUNCTION: &str = "dateadd";

/// The date parts the two fields of a span are counted in, as
/// [`date_parts::unit_named`] publishes them.
const MONTH_PART: &str = "month";
const MICROSECOND_PART: &str = "microsecond";

/// How many quantity-and-unit fields one interval LITERAL is read as carrying.
///
/// An emulator bound on the work reading one costs: a span of every unit this
/// dialect publishes is written in a few dozen of them, so a literal past this
/// is left for the engine to report on rather than read here.
const MAX_INTERVAL_FIELDS: usize = 64;

/// How deep an OPERAND CHAIN this reading descends before it stops reading.
///
/// A chain of infix operators (`… * a * a * a`) is parsed in a loop, so its tree
/// is as deep as the chain is long while the parser's own nesting guard stays at
/// nothing: the descent below is therefore bounded here, so the stack it takes
/// is not the caller's to choose. Generous against the arithmetic a warehouse
/// client writes a span with — the expressions a span is scaled by are a handful
/// of operators each — and a span written past it is left for the engine to
/// report on, as every other shape this reading does not cover is.
const MAX_OPERAND_DEPTH: usize = 32;

/// How many NODES of one operand this reading looks at before it stops reading.
///
/// The companion bound to the depth above, for the same reason and over the same
/// walk ([`carriable`]): what it costs to decide whether an operand may be
/// carried is the caller's to grow otherwise. Generous against the expressions a
/// warehouse client scales a span by, which are a handful of operators each.
const MAX_OPERAND_NODES: usize = 4_096;

/// Re-spell a TYPED DATE OR TIME LITERAL as the value it denotes, and report
/// whether this expression was one.
///
/// `TIMESTAMP '2026-01-01 00:00:00'` is that instant, which the engine holds as
/// the text form this warehouse writes a timestamp in; a literal whose text is
/// no value of the type it names is left as written, so the engine is what
/// reports on it.
pub(super) fn respell_instant_literal(expr: &mut Expr) -> bool {
    let Some(written) = instant_literal(expr) else {
        return false;
    };
    *expr = Expr::Value(SqlValue::SingleQuotedString(written).with_empty_span());
    true
}

/// The value a typed date or time literal denotes, and `None` for every other
/// expression.
fn instant_literal(expr: &Expr) -> Option<String> {
    let Expr::TypedString(typed) = expr else {
        return None;
    };
    let text = quoted_text(&typed.value)?;
    match &typed.data_type {
        // A ZONED literal names an instant at an offset, which is a value of
        // another type: it is left as written rather than read as a civil time.
        DataType::Timestamp(_, zone) | DataType::Time(_, zone) if zoned(zone) => None,
        DataType::Timestamp(..) | DataType::Datetime(..) => date_parts::written_timestamp(&text),
        DataType::Date => date_parts::written_date(&text),
        DataType::Time(..) => date_parts::written_time(&text),
        _ => None,
    }
}

/// Whether a type name carries a TIME ZONE, which makes a literal of it a value
/// of a zoned type rather than the civil instant its text spells.
fn zoned(zone: &TimezoneInfo) -> bool {
    matches!(zone, TimezoneInfo::WithTimeZone | TimezoneInfo::Tz)
}

/// Re-spell the `+` or `-` of an INSTANT and an INTERVAL as the shift that gives
/// the instant it denotes, and report whether this expression was one.
pub(super) fn respell_interval_arithmetic(expr: &mut Expr) -> bool {
    let Some(shifted) = shifted_instant(expr) else {
        return false;
    };
    *expr = shifted;
    true
}

/// The shift an expression asks for: an instant and a span added or subtracted.
///
/// An interval added to an interval is a span of its own and no instant at all,
/// and an instant subtracted FROM an interval is no form of this dialect's —
/// both are left as the caller wrote them.
fn shifted_instant(expr: &Expr) -> Option<Expr> {
    let Expr::BinaryOp { left, op, right } = expr else {
        return None;
    };
    let span_of = |operand: &Expr| span_at(operand, 0);
    match op {
        BinaryOperator::Plus => match (span_of(left), span_of(right)) {
            (None, Some(span)) => shift(left, &span),
            (Some(span), None) => shift(right, &span),
            (Some(_), Some(_)) | (None, None) => None,
        },
        BinaryOperator::Minus => match (span_of(left), span_of(right)) {
            (None, Some(span)) => shift(left, &span.negated()?),
            _ => None,
        },
        _ => None,
    }
}

/// `instant` shifted by `span`, as the calls the engine computes it with: the
/// calendar MONTHS first and the MICROSECONDS over them, which is the order this
/// server adds the fields of a span in.
///
/// The calls are READ by the same parser this module's caller reads the
/// statement with, from this module's OWN text, and the operands are moved into
/// the arguments they belong in ([`call_on`]) — so nothing here assembles a
/// syntax tree by hand, and no expression of the caller's is ever rendered back
/// to text. An operand this reading will not CARRY ([`carriable`]) leaves the
/// expression exactly as the caller wrote it. A span of nothing still shifts, by
/// a count of zero: the value is the instant the operand denotes.
fn shift(instant: &Expr, span: &Span) -> Option<Expr> {
    if !carriable(instant) {
        return None;
    }
    let mut shifted = bracketed(instant.clone());
    if !span.months.is_zero() {
        shifted = call_on(MONTH_PART, span.months.value.clone(), shifted)?;
    }
    if !span.micros.is_zero() || span.months.is_zero() {
        shifted = call_on(MICROSECOND_PART, span.micros.value.clone(), shifted)?;
    }
    Some(shifted)
}

/// Whether an operand of the statement is one this reading will CARRY into what
/// replaces the expression: shallow enough, and small enough.
///
/// The tree a statement is rewritten into is rendered, walked and dropped
/// recursively by the caller, so an operand a rewrite moves into it has to be
/// bounded in the same way the reading of a span is ([`MAX_OPERAND_DEPTH`],
/// [`MAX_OPERAND_NODES`]) — an operator chain is parsed in a LOOP, so the
/// parser's own nesting guard bounds nothing about it. Measured with an explicit
/// stack and no recursion of its own, over the operand's own chain of operators,
/// which is the shape that carries a depth the parser does not bound. An operand
/// past either bound leaves the expression as the caller wrote it, for the engine
/// to report on, exactly as every other shape this module does not read does.
fn carriable(expr: &Expr) -> bool {
    let mut pending: Vec<(&Expr, usize)> = vec![(expr, 1)];
    let mut seen = 0_usize;
    while let Some((node, depth)) = pending.pop() {
        if depth > MAX_OPERAND_DEPTH {
            return false;
        }
        seen = seen.saturating_add(1);
        if seen > MAX_OPERAND_NODES {
            return false;
        }
        let under = depth.saturating_add(1);
        match node {
            Expr::Nested(inner)
            | Expr::UnaryOp { expr: inner, .. }
            | Expr::Cast { expr: inner, .. } => pending.push((inner.as_ref(), under)),
            Expr::BinaryOp { left, right, .. } => {
                pending.push((left.as_ref(), under));
                pending.push((right.as_ref(), under));
            }
            // Every other form nests through a nested PARSE, which the parser's
            // own guard bounds, so its depth is not this walk's to measure.
            _ => {}
        }
    }
    true
}

/// `DATEADD('<part>', <count>, <instant>)` over the two operands given.
///
/// The call is parsed from this module's own text, with both operands written as
/// a placeholder, and the placeholders are then REPLACED by the operands — which
/// is how an expression of the statement reaches the call without being rendered
/// to text.
fn call_on(part: &str, count: Expr, instant: Expr) -> Option<Expr> {
    let mut call = parsed_expr(&format!("{SHIFT_FUNCTION}('{part}', 0, 0)"))?;
    let Expr::Function(Function {
        args: FunctionArguments::List(arguments),
        ..
    }) = &mut call
    else {
        return None;
    };
    let [_part, counted, shifted] = arguments.args.as_mut_slice() else {
        return None;
    };
    *counted = FunctionArg::Unnamed(FunctionArgExpr::Expr(count));
    *shifted = FunctionArg::Unnamed(FunctionArgExpr::Expr(instant));
    Some(call)
}

/// One expression read by the dialect's own parser, over text this module wrote.
fn parsed_expr(text: &str) -> Option<Expr> {
    Parser::new(&RedshiftSqlDialect {})
        .try_with_sql(text)
        .ok()?
        .parse_expr()
        .ok()
}

/// `expr` in brackets, where it is an expression brackets change the reading of.
///
/// What is built here is a TREE rather than text, but the statement it becomes
/// part of is rendered as text for the engine, and this dialect's rendering of a
/// binary operator writes no brackets of its own — so an operand that is itself
/// an operator carries them, and one that cannot be read two ways does not.
fn bracketed(expr: Expr) -> Expr {
    match expr {
        Expr::Value(_)
        | Expr::Identifier(_)
        | Expr::CompoundIdentifier(_)
        | Expr::Nested(_)
        | Expr::Function(_)
        | Expr::TypedString(_) => expr,
        composite => Expr::Nested(Box::new(composite)),
    }
}

/// One whole number as this dialect writes it.
fn number_literal(value: i64) -> Expr {
    Expr::Value(SqlValue::Number(value.to_string(), false).with_empty_span())
}

/// A span of time, in the two independent fields one carries: calendar MONTHS,
/// and MICROSECONDS.
#[derive(Debug, Clone)]
struct Span {
    /// The calendar months of the span.
    months: Amount,
    /// The microseconds of the span.
    micros: Amount,
}

impl Span {
    /// The span a literal denotes: a fixed count of each field.
    fn fixed(months: i64, micros: i64) -> Self {
        Self {
            months: Amount::constant(months),
            micros: Amount::constant(micros),
        }
    }

    /// The two spans added, field by field.
    fn plus(&self, other: &Self) -> Self {
        Self {
            months: self.months.plus(&other.months),
            micros: self.micros.plus(&other.micros),
        }
    }

    /// This span taken `factor` times, which is what a number multiplied by an
    /// interval denotes.
    fn times(&self, factor: &Amount) -> Self {
        Self {
            months: self.months.times(factor),
            micros: self.micros.times(factor),
        }
    }

    /// The same span in the other direction.
    fn negated(&self) -> Option<Self> {
        Some(Self {
            months: self.months.negated()?,
            micros: self.micros.negated()?,
        })
    }
}

/// One field of a span: the NUMERIC EXPRESSION it is, and the constant it is
/// when the statement wrote one — so a span of literals stays a span of
/// literals, and one the statement scales by an expression carries that
/// expression for the engine to compute per row.
#[derive(Debug, Clone)]
struct Amount {
    /// The field as an expression, already bracketed so it composes into
    /// another expression whatever it is made of. An expression of the
    /// statement's own is MOVED in here, never re-rendered.
    value: Expr,
    /// The constant this field is, or `None` when it is an expression of the
    /// statement.
    constant: Option<i64>,
}

impl Amount {
    /// A fixed count.
    fn constant(value: i64) -> Self {
        Self {
            value: number_literal(value),
            constant: Some(value),
        }
    }

    /// The count an expression of the statement is.
    fn of(expr: &Expr) -> Self {
        Self {
            value: bracketed(expr.clone()),
            constant: None,
        }
    }

    /// Whether this field counts nothing, which is a field no shift is made
    /// for.
    fn is_zero(&self) -> bool {
        self.constant == Some(0)
    }

    /// The two counts added. Two constants are added here, so a span of
    /// literals reaches the engine as the one number it is.
    fn plus(&self, other: &Self) -> Self {
        if self.is_zero() {
            return other.clone();
        }
        if other.is_zero() {
            return self.clone();
        }
        if let (Some(first), Some(second)) = (self.constant, other.constant) {
            if let Some(sum) = first.checked_add(second) {
                return Self::constant(sum);
            }
        }
        Self {
            value: operation(self.value.clone(), BinaryOperator::Plus, other.value.clone()),
            constant: None,
        }
    }

    /// This count taken `factor` times.
    fn times(&self, factor: &Self) -> Self {
        if self.is_zero() || factor.is_zero() {
            return Self::constant(0);
        }
        if let (Some(count), Some(scale)) = (self.constant, factor.constant) {
            if let Some(product) = count.checked_mul(scale) {
                return Self::constant(product);
            }
        }
        Self {
            value: operation(
                self.value.clone(),
                BinaryOperator::Multiply,
                factor.value.clone(),
            ),
            constant: None,
        }
    }

    /// The same count in the other direction, or `None` for a constant whose
    /// negation is no count this reads.
    fn negated(&self) -> Option<Self> {
        match self.constant {
            Some(value) => value.checked_neg().map(Self::constant),
            // Written as a subtraction from zero rather than behind a sign,
            // which keeps the rendered statement free of two signs in a row —
            // the pair that opens a COMMENT in this grammar.
            None => Some(Self {
                value: operation(
                    number_literal(0),
                    BinaryOperator::Minus,
                    self.value.clone(),
                ),
                constant: None,
            }),
        }
    }
}

/// The two operands under one arithmetic operator, each bracketed where brackets
/// change its reading.
fn operation(left: Expr, operator: BinaryOperator, right: Expr) -> Expr {
    Expr::BinaryOp {
        left: Box::new(bracketed(left)),
        op: operator,
        right: Box::new(bracketed(right)),
    }
}

/// The span an INTERVAL operand denotes, and `None` for an expression that is no
/// span: the literal itself, one scaled by a number, two spans added or
/// subtracted, and either of those in brackets or behind a sign.
///
/// `depth` is how many links of the operand chain have been descended already:
/// a chain longer than [`MAX_OPERAND_DEPTH`] is not read at all, so the stack
/// this descent takes and the text it builds are bounded whatever the statement
/// carries.
fn span_at(expr: &Expr, depth: usize) -> Option<Span> {
    if depth >= MAX_OPERAND_DEPTH {
        return None;
    }
    let span_of = |operand: &Expr| span_at(operand, depth.saturating_add(1));
    match expr {
        Expr::Interval(interval) => literal_span(interval),
        Expr::Nested(inner) => span_of(inner),
        Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr: inner,
        } => span_of(inner),
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr: inner,
        } => span_of(inner)?.negated(),
        Expr::BinaryOp {
            left,
            op: BinaryOperator::Multiply,
            right,
        } => match (span_of(left), span_of(right)) {
            // The factor is an expression of the statement's own, which the span
            // CARRIES: one this reading will not carry leaves the whole
            // expression as the caller wrote it ([`carriable`]).
            (Some(span), None) => carriable(right).then(|| span.times(&Amount::of(right))),
            (None, Some(span)) => carriable(left).then(|| span.times(&Amount::of(left))),
            // A span multiplied by a span is no span at all.
            (Some(_), Some(_)) | (None, None) => None,
        },
        Expr::BinaryOp {
            left,
            op: BinaryOperator::Plus,
            right,
        } => Some(span_of(left)?.plus(&span_of(right)?)),
        Expr::BinaryOp {
            left,
            op: BinaryOperator::Minus,
            right,
        } => Some(span_of(left)?.plus(&span_of(right)?.negated()?)),
        _ => None,
    }
}

/// The span one interval LITERAL denotes.
///
/// Either form it is written in: the units inside the quotes
/// (`INTERVAL '1 day 2 hours'`) or one named after them (`INTERVAL '2' DAY`),
/// which is the same span written the other way round. A span written as a RANGE
/// of fields (`'1 2' DAY TO HOUR`) is a pair of counts rather than one and is
/// left as the caller wrote it.
fn literal_span(interval: &Interval) -> Option<Span> {
    if interval.last_field.is_some() {
        return None;
    }
    let written = written_quantity(&interval.value)?;
    let text = match &interval.leading_field {
        Some(field) => format!("{written} {field}"),
        None => written,
    };
    read_span(&text)
}

/// The span the text of an interval literal denotes: quantity-and-unit fields,
/// each in a unit this dialect publishes a date part for, summed.
fn read_span(text: &str) -> Option<Span> {
    let mut fields = text.split_whitespace();
    let (mut months, mut micros) = (0_i64, 0_i64);
    let mut read = 0_usize;
    while let Some(quantity) = fields.next() {
        if read >= MAX_INTERVAL_FIELDS {
            return None;
        }
        read = read.saturating_add(1);
        let (field_months, field_micros) = field_span(quantity, fields.next()?)?;
        months = months.checked_add(field_months)?;
        micros = micros.checked_add(field_micros)?;
    }
    (read > 0).then(|| Span::fixed(months, micros))
}

/// The span one `<quantity> <unit>` field of a literal denotes, as a count of
/// calendar months and a count of microseconds.
///
/// The unit is one this dialect publishes a date part for
/// ([`date_parts::unit_named`]), and one that names a SPAN a literal is written
/// in: a part naming a field of an instant (the day of the week, the day of the
/// year) names no span to count, and `epoch` names the count of seconds since
/// 1970 that an instant is read AS rather than a unit a span is written in — so
/// a literal written in any of them is no interval, and is left for the engine
/// to report on.
fn field_span(quantity: &str, unit: &str) -> Option<(i64, i64)> {
    if !date_parts::names_a_span(unit) {
        return None;
    }
    let named = date_parts::unit_named(unit)?;
    if named == date_parts::Unit::Epoch {
        return None;
    }
    let counted = quantity.trim();
    if let Some(per_month) = date_parts::months_per_unit(named) {
        // A count of CALENDAR units is a whole count of them: a fraction of a
        // month is no count of months, and is left for the engine to report on.
        let whole = counted.parse::<i64>().ok()?;
        return Some((whole.checked_mul(per_month)?, 0));
    }
    let per_unit = date_parts::micros_per_unit(named)?;
    if let Ok(whole) = counted.parse::<i64>() {
        return Some((0, whole.checked_mul(per_unit)?));
    }
    // "field values can have fractional parts": as much of the unit as the
    // quantity names, which for a fixed unit is a fixed duration.
    let fraction = counted.parse::<f64>().ok()?;
    #[allow(clippy::cast_precision_loss)]
    let micros = (fraction * per_unit as f64).trunc();
    #[allow(clippy::cast_precision_loss)]
    let within = micros.is_finite() && micros.abs() < i64::MAX as f64;
    if !within {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let counted_micros = micros as i64;
    Some((0, counted_micros))
}

/// The quantity an interval's own operand is written as: the text a quoted
/// literal spells, a number, or either behind a sign. `None` for an interval
/// over an expression, which names no literal span.
fn written_quantity(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Value(value) => match &value.value {
            SqlValue::Number(digits, _) => Some(digits.clone()),
            _ => quoted_text(value),
        },
        Expr::UnaryOp {
            op: UnaryOperator::Minus,
            expr: inner,
        } => written_quantity(inner).map(|written| format!("-{}", written.trim())),
        Expr::UnaryOp {
            op: UnaryOperator::Plus,
            expr: inner,
        } => written_quantity(inner),
        _ => None,
    }
}

/// The text one QUOTED literal of the statement spells, and `None` for a value
/// that is not one.
fn quoted_text(value: &ValueWithSpan) -> Option<String> {
    match &value.value {
        SqlValue::SingleQuotedString(text)
        | SqlValue::DoubleQuotedString(text)
        | SqlValue::EscapedStringLiteral(text)
        | SqlValue::UnicodeStringLiteral(text) => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One expression, read by the same parser the statement is read with.
    fn expression(sql: &str) -> Expr {
        parsed_expr(sql).unwrap_or_else(|| panic!("{sql} must be read as an expression"))
    }

    /// RULE: the span a statement writes is read, and the instant it shifts is
    /// CARRIED into the call that computes it — up to the bounds this reading
    /// holds itself to, past which the expression is left exactly as the caller
    /// wrote it.
    ///
    /// The rows span the depth bound from one link up to just inside it.
    #[test]
    fn a_span_scaled_within_the_bounds_is_read() {
        for links in [1_usize, 8, MAX_OPERAND_DEPTH - 8] {
            // The factor the span is scaled by is a left-associative chain of
            // `links` multiplications, whose tree is as deep as it is long.
            let scaled = "1 * ".repeat(links);
            let written = format!("ts + ({scaled}INTERVAL '1 second')");
            let mut expr = expression(&written);
            assert!(
                respell_interval_arithmetic(&mut expr),
                "case {links} links: the span must be read, got {expr}"
            );
            assert!(
                expr.to_string().contains(SHIFT_FUNCTION),
                "case {links} links: a span that is read is computed by {SHIFT_FUNCTION}, \
                 got {expr}"
            );
        }
    }

    /// RULE: an operand chain DEEPER than the reading descends leaves the
    /// expression exactly as the caller wrote it.
    #[test]
    fn an_operand_chain_past_the_depth_bound_is_left_as_written() {
        let scaled = "1 * ".repeat(MAX_OPERAND_DEPTH + 8);
        let written = format!("ts + ({scaled}INTERVAL '1 second')");
        let mut expr = expression(&written);
        assert!(
            !respell_interval_arithmetic(&mut expr),
            "an operand chain past the depth bound must be declined, got {expr}"
        );
        assert_eq!(
            expr.to_string(),
            expression(&written).to_string(),
            "an expression this reading declines is left exactly as written"
        );
    }

    /// RULE: and so does an operand of more NODES than the reading looks at,
    /// whatever its depth.
    #[test]
    fn an_operand_of_more_nodes_than_the_reading_looks_at_is_left_as_written() {
        // A BALANCED sum doubles its nodes with each level it adds, so it
        // passes the depth bound and not the node one.
        let mut balanced = "1".to_string();
        for _ in 0..13 {
            balanced = format!("({balanced} + {balanced})");
        }
        let written = format!("ts + ({balanced} * INTERVAL '1 second')");
        let mut expr = expression(&written);
        assert!(
            !respell_interval_arithmetic(&mut expr),
            "an operand of more nodes than the reading looks at must be declined"
        );
    }

    /// RULE: the span an interval literal denotes is the sum of its
    /// quantity-and-unit fields, in the two fields a span carries — and a
    /// literal whose unit names no span is no interval.
    #[test]
    fn a_literal_denotes_the_span_its_fields_add_up_to() {
        // (the literal, the months it is, the microseconds it is)
        let rows = [
            ("INTERVAL '1 second'", Some((0_i64, 1_000_000_i64))),
            ("INTERVAL '90 minutes'", Some((0, 5_400_000_000))),
            ("INTERVAL '1 year 2 months'", Some((14, 0))),
            ("INTERVAL '1 day 2 hours'", Some((0, 93_600_000_000))),
            ("INTERVAL '-2 weeks'", Some((0, -1_209_600_000_000))),
            ("INTERVAL '0.5 hours'", Some((0, 1_800_000_000))),
            ("INTERVAL '2' DAY", Some((0, 172_800_000_000))),
            // A part the vocabulary publishes for a FIELD of an instant names
            // no span, and a word it does not publish is no unit at all.
            ("INTERVAL '1 dow'", None),
            ("INTERVAL '1 fortnight'", None),
            // `epoch` is how an instant is READ as a count of seconds, not a
            // unit a span is written in.
            ("INTERVAL '1 epoch'", None),
            // A quantity with no unit, and a range of fields, are not read.
            ("INTERVAL '1'", None),
            ("INTERVAL '1 2' DAY TO HOUR", None),
        ];
        for (written, expected) in rows {
            let read = span_at(&expression(written), 0).map(|span| {
                (
                    span.months.constant.unwrap_or_default(),
                    span.micros.constant.unwrap_or_default(),
                )
            });
            assert_eq!(
                read, expected,
                "case {written:?}: expected the span {expected:?}, got {read:?}"
            );
        }
    }
}
