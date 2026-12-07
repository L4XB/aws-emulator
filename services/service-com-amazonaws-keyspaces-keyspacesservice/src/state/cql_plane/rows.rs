// SPDX-License-Identifier: CC0-1.0

//! The ROWS a table of this service holds, the CQL types a column declares them in, and the
//! order its keys put them in.
//!
//! A table's schema is the one the control plane stored for it
//! (`SchemaDefinition$allColumns`, `$partitionKeys`, `$clusteringKeys`, `$staticColumns`), so
//! the types here are read OFF that schema rather than declared a second time: a column's
//! `type` is a CQL type name ([`ColumnType::parse`]), the values written into it are read as
//! that type ([`CqlValue::parse`]), and what travels on the wire is that type's own
//! representation (`super::protocol`).
//!
//! The order is the table's own: a row belongs to the partition its partition-key values name,
//! and inside a partition rows are ordered by the clustering keys in the direction each one
//! DECLARED (`ClusteringKey$orderBy`) — which is what a range read of one partition returns,
//! and what an `ORDER BY` either keeps or reverses ([`clustering_order`]).

use ::std::collections::BTreeMap;
use ::std::net::IpAddr;
use ::std::time::SystemTime;

/// The most rows one table of this emulator holds.
///
/// CHOSEN, not published: Amazon Keyspaces stores a table without any row count limit, so this
/// is the emulator's own bound on what one process keeps in memory — the same ground every
/// other `MAX_` of this crate stands on. A write past it is refused rather than silently
/// dropping a row somebody else wrote.
pub const MAX_ROWS_PER_TABLE: usize = 10_000;

/// How deep a nested type expression is read before the reading stops.
///
/// CHOSEN: a bound on what CALLER-supplied text can cost, not a property of CQL. A column's
/// `type` is a string a caller supplied (`ColumnDefinition$type`), the reading of a
/// parameterised type is recursive, and a type nested past this is a type no schema a client
/// writes declares — so past it the type is kept as [`ColumnType::Other`] rather than another
/// frame of stack.
pub const MAX_TYPE_DEPTH: usize = 32;

/// A CQL data type, as a column of a stored schema declares it.
///
/// Parsed from the `type` the control plane holds for the column, which is "any supported
/// Cassandra data type, including collections and other user-defined types"
/// (`ColumnDefinition$type`). A type this data plane does not serve is kept as
/// [`ColumnType::Other`] under the name it was declared with, so a report of the schema still
/// names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColumnType {
    Ascii,
    Text,
    Int,
    BigInt,
    SmallInt,
    TinyInt,
    Varint,
    Counter,
    Boolean,
    Double,
    Float,
    Decimal,
    Blob,
    Uuid,
    TimeUuid,
    Timestamp,
    Date,
    Time,
    Inet,
    List(Box<ColumnType>),
    Set(Box<ColumnType>),
    Map(Box<ColumnType>, Box<ColumnType>),
    /// A type this data plane holds no values of: a user-defined type, a tuple, a vector or a
    /// duration, under the name the schema declared.
    Other(String),
}

impl ColumnType {
    /// The type `declared` names, with `frozen<…>` read as the type it freezes — frozen is a
    /// storage property of a value, not a different type on the wire.
    ///
    /// Bounded by [`MAX_TYPE_DEPTH`]: a type nested deeper than that is kept whole, under the
    /// name it was declared with.
    #[must_use]
    pub fn parse(declared: &str) -> Self {
        Self::read(declared, 0)
    }

    /// The same reading, `depth` levels into a nested type.
    ///
    /// Every level borrows the text it was given rather than copying it, so reading a nested
    /// type costs the text once however deep it goes.
    fn read(declared: &str, depth: usize) -> Self {
        let declared = declared.trim();
        if let Some((constructor, arguments)) = split_constructor(declared) {
            if depth >= MAX_TYPE_DEPTH {
                return Self::Other(declared.to_string());
            }
            let arguments = split_arguments(arguments);
            let next = depth + 1;
            return match (constructor, arguments.as_slice()) {
                (name, [inner]) if name.eq_ignore_ascii_case("frozen") => Self::read(inner, next),
                (name, [element]) if name.eq_ignore_ascii_case("list") => {
                    Self::List(Box::new(Self::read(element, next)))
                }
                (name, [element]) if name.eq_ignore_ascii_case("set") => {
                    Self::Set(Box::new(Self::read(element, next)))
                }
                (name, [key, value]) if name.eq_ignore_ascii_case("map") => Self::Map(
                    Box::new(Self::read(key, next)),
                    Box::new(Self::read(value, next)),
                ),
                _ => Self::Other(declared.to_string()),
            };
        }
        // A LEAF: the type's own name, lower-cased here and not on the way down, so reading a
        // nested type copies no more than the leaf it is reading.
        match declared.to_ascii_lowercase().as_str() {
            "ascii" => Self::Ascii,
            "text" | "varchar" => Self::Text,
            "int" => Self::Int,
            "bigint" => Self::BigInt,
            "smallint" => Self::SmallInt,
            "tinyint" => Self::TinyInt,
            "varint" => Self::Varint,
            "counter" => Self::Counter,
            "boolean" => Self::Boolean,
            "double" => Self::Double,
            "float" => Self::Float,
            "decimal" => Self::Decimal,
            "blob" => Self::Blob,
            "uuid" => Self::Uuid,
            "timeuuid" => Self::TimeUuid,
            "timestamp" => Self::Timestamp,
            "date" => Self::Date,
            "time" => Self::Time,
            "inet" => Self::Inet,
            _ => Self::Other(declared.to_string()),
        }
    }

    /// The type's name as CQL spells it, which is what a schema view reports for the column
    /// and what a refusal names the type by.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::Ascii => "ascii".to_string(),
            Self::Text => "text".to_string(),
            Self::Int => "int".to_string(),
            Self::BigInt => "bigint".to_string(),
            Self::SmallInt => "smallint".to_string(),
            Self::TinyInt => "tinyint".to_string(),
            Self::Varint => "varint".to_string(),
            Self::Counter => "counter".to_string(),
            Self::Boolean => "boolean".to_string(),
            Self::Double => "double".to_string(),
            Self::Float => "float".to_string(),
            Self::Decimal => "decimal".to_string(),
            Self::Blob => "blob".to_string(),
            Self::Uuid => "uuid".to_string(),
            Self::TimeUuid => "timeuuid".to_string(),
            Self::Timestamp => "timestamp".to_string(),
            Self::Date => "date".to_string(),
            Self::Time => "time".to_string(),
            Self::Inet => "inet".to_string(),
            Self::List(element) => format!("list<{}>", element.name()),
            Self::Set(element) => format!("set<{}>", element.name()),
            Self::Map(key, value) => format!("map<{}, {}>", key.name(), value.name()),
            Self::Other(declared) => declared.clone(),
        }
    }
}

/// `name<arguments>` split into its two halves, for a value that is written that way.
fn split_constructor(declared: &str) -> Option<(&str, &str)> {
    let open = declared.find('<')?;
    let close = declared.rfind('>')?;
    (close > open).then(|| (declared[..open].trim(), &declared[open + 1..close]))
}

/// The comma-separated arguments of a type constructor, split at the commas that belong to
/// THIS constructor — a nested `map<text, list<int>>` keeps its own.
///
/// The arguments BORROW the text they were split out of, so a nested type is not copied once
/// per level on the way down.
fn split_arguments(arguments: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = Vec::new();
    let mut depth = 0_usize;
    let mut start = 0_usize;
    for (at, character) in arguments.char_indices() {
        match character {
            '<' => depth += 1,
            '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(arguments[start..at].trim());
                start = at + character.len_utf8();
            }
            _ => {}
        }
    }
    let last = arguments[start..].trim();
    if !last.is_empty() {
        parts.push(last);
    }
    parts
}

/// One value of a column, read as that column's declared type.
///
/// The variants are the shapes a value is COMPARED and ENCODED in, not one per CQL type: every
/// integral type holds an integer, `uuid` and `timeuuid` hold the same sixteen bytes, and
/// `timestamp`, `date` and `time` each hold a count in their own unit.
#[derive(Debug, Clone)]
pub enum CqlValue {
    /// The value a column no write has set holds, which is the absence of a cell.
    Null,
    Text(String),
    Integer(i128),
    Real(f64),
    Decimal { unscaled: i128, scale: i32 },
    Bool(bool),
    Blob(Vec<u8>),
    Uuid([u8; 16]),
    /// A count in the unit of the column's own type: milliseconds for `timestamp`, days for
    /// `date`, nanoseconds for `time`.
    Instant(i64),
    Address(IpAddr),
    /// The elements of a `list` or a `set`, in the order they are stored in.
    Elements(Vec<CqlValue>),
    /// The entries of a `map`, by key.
    Entries(Vec<(CqlValue, CqlValue)>),
}

/// Where a variant sits among the others, so two values of different shapes still have one
/// total order — which is what a key made of several columns needs.
fn rank(value: &CqlValue) -> u8 {
    match value {
        CqlValue::Null => 0,
        CqlValue::Bool(_) => 1,
        CqlValue::Integer(_) => 2,
        CqlValue::Real(_) => 3,
        CqlValue::Decimal { .. } => 4,
        CqlValue::Instant(_) => 5,
        CqlValue::Text(_) => 6,
        CqlValue::Blob(_) => 7,
        CqlValue::Uuid(_) => 8,
        CqlValue::Address(_) => 9,
        CqlValue::Elements(_) => 10,
        CqlValue::Entries(_) => 11,
    }
}

impl Ord for CqlValue {
    fn cmp(&self, other: &Self) -> ::std::cmp::Ordering {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => left.cmp(right),
            (Self::Integer(left), Self::Integer(right)) => left.cmp(right),
            (Self::Real(left), Self::Real(right)) => left.total_cmp(right),
            (
                Self::Decimal {
                    unscaled: left,
                    scale: left_scale,
                },
                Self::Decimal {
                    unscaled: right,
                    scale: right_scale,
                },
            ) => (left, left_scale).cmp(&(right, right_scale)),
            (Self::Bool(left), Self::Bool(right)) => left.cmp(right),
            (Self::Blob(left), Self::Blob(right)) => left.cmp(right),
            (Self::Uuid(left), Self::Uuid(right)) => left.cmp(right),
            (Self::Instant(left), Self::Instant(right)) => left.cmp(right),
            (Self::Address(left), Self::Address(right)) => left.cmp(right),
            (Self::Elements(left), Self::Elements(right)) => left.cmp(right),
            (Self::Entries(left), Self::Entries(right)) => left.cmp(right),
            (left, right) => rank(left).cmp(&rank(right)),
        }
    }
}

impl PartialOrd for CqlValue {
    fn partial_cmp(&self, other: &Self) -> Option<::std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for CqlValue {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == ::std::cmp::Ordering::Equal
    }
}

impl Eq for CqlValue {}

impl CqlValue {
    /// The value the CQL literal `literal` names for a column of `declared` type, or the
    /// sentence a refusal of that literal carries.
    ///
    /// `column` names the column the literal was written for, which is what the refusal
    /// names — CQL reports a constant it cannot read as that column's type by naming both
    /// (`Invalid <kind> constant (<literal>) for "<column>" of type <type>`).
    pub fn parse(literal: &str, declared: &ColumnType, column: &str) -> Result<Self, String> {
        let literal = literal.trim();
        if literal.eq_ignore_ascii_case("null") {
            return Ok(Self::Null);
        }
        let quoted = is_quoted(literal);
        let text = unquote(literal);
        let text = text.as_str();
        let refused = || invalid_constant(literal, column, declared);
        match declared {
            ColumnType::Ascii | ColumnType::Text | ColumnType::Other(_) => {
                Ok(Self::Text(text.to_string()))
            }
            ColumnType::Int
            | ColumnType::BigInt
            | ColumnType::SmallInt
            | ColumnType::TinyInt
            | ColumnType::Varint
            | ColumnType::Counter => text
                .parse::<i128>()
                .map(Self::Integer)
                .map_err(|_| refused()),
            ColumnType::Double | ColumnType::Float => {
                text.parse::<f64>().map(Self::Real).map_err(|_| refused())
            }
            ColumnType::Decimal => parse_decimal(text).ok_or_else(refused),
            ColumnType::Boolean => match text.to_ascii_lowercase().as_str() {
                "true" => Ok(Self::Bool(true)),
                "false" => Ok(Self::Bool(false)),
                _ => Err(refused()),
            },
            ColumnType::Blob => parse_blob(text).map(Self::Blob).ok_or_else(refused),
            ColumnType::Uuid | ColumnType::TimeUuid => {
                parse_uuid(text).map(Self::Uuid).ok_or_else(refused)
            }
            ColumnType::Timestamp => parse_timestamp(text, quoted)
                .map(Self::Instant)
                .ok_or_else(refused),
            ColumnType::Date | ColumnType::Time => {
                text.parse::<i64>().map(Self::Instant).map_err(|_| refused())
            }
            ColumnType::Inet => text
                .parse::<IpAddr>()
                .map(Self::Address)
                .map_err(|_| refused()),
            ColumnType::List(element) | ColumnType::Set(element) => {
                let mut values = Vec::new();
                for part in collection_items(literal) {
                    values.push(Self::parse(&part, element, column)?);
                }
                if matches!(declared, ColumnType::Set(_)) {
                    values.sort();
                    values.dedup();
                }
                Ok(Self::Elements(values))
            }
            ColumnType::Map(key_type, value_type) => {
                let mut entries: Vec<(Self, Self)> = Vec::new();
                for part in collection_items(literal) {
                    let (key, value) = split_entry(&part).ok_or_else(refused)?;
                    entries.push((
                        Self::parse(&key, key_type, column)?,
                        Self::parse(&value, value_type, column)?,
                    ));
                }
                entries.sort_by(|left, right| left.0.cmp(&right.0));
                entries.dedup_by(|left, right| left.0 == right.0);
                Ok(Self::Entries(entries))
            }
        }
    }
}

/// CQL's own sentence for a constant a column's type cannot be read from: the kind of constant
/// it is, the constant itself, the column and its type.
fn invalid_constant(literal: &str, column: &str, declared: &ColumnType) -> String {
    let kind = match () {
        () if is_quoted(literal) => "STRING",
        () if literal.starts_with("0x") => "HEX",
        () if literal.contains('.') => "FLOAT",
        () => "INTEGER",
    };
    format!(
        "Invalid {kind} constant ({literal}) for \"{column}\" of type {}",
        declared.name()
    )
}

/// Whether a literal is a quoted string, which is how CQL writes a textual constant.
fn is_quoted(literal: &str) -> bool {
    (literal.starts_with('\'') && literal.ends_with('\'') && literal.len() >= 2)
        || (literal.starts_with("$$") && literal.ends_with("$$") && literal.len() >= 4)
}

/// A literal without its string delimiters, with CQL's doubled quote read as the one quote it
/// escapes.
fn unquote(literal: &str) -> String {
    if literal.starts_with("$$") && literal.ends_with("$$") && literal.len() >= 4 {
        return literal[2..literal.len() - 2].to_string();
    }
    if literal.starts_with('\'') && literal.ends_with('\'') && literal.len() >= 2 {
        return literal[1..literal.len() - 1].replace("''", "'");
    }
    literal.to_string()
}

/// The unscaled value and scale of a decimal constant: `12.34` is 1234 at scale 2, which is
/// exactly the pair the wire carries.
fn parse_decimal(text: &str) -> Option<CqlValue> {
    let (digits, scale) = match text.split_once('.') {
        Some((whole, fraction)) => (
            format!("{whole}{fraction}"),
            i32::try_from(fraction.len()).ok()?,
        ),
        None => (text.to_string(), 0),
    };
    Some(CqlValue::Decimal {
        unscaled: digits.parse::<i128>().ok()?,
        scale,
    })
}

/// The bytes a `0x…` blob constant names.
fn parse_blob(text: &str) -> Option<Vec<u8>> {
    let digits = text.strip_prefix("0x").or_else(|| text.strip_prefix("0X"))?;
    ::hex::decode(digits).ok()
}

/// The sixteen bytes a UUID constant names, in the hyphenated form CQL writes one in.
fn parse_uuid(text: &str) -> Option<[u8; 16]> {
    let digits: String = text.chars().filter(|character| *character != '-').collect();
    if digits.len() != 32 {
        return None;
    }
    let bytes = ::hex::decode(digits).ok()?;
    bytes.try_into().ok()
}

/// The milliseconds a timestamp constant names: a count of milliseconds as CQL writes one, or
/// a quoted date and time, read through the one calendar reading this workspace shares.
fn parse_timestamp(text: &str, quoted: bool) -> Option<i64> {
    if !quoted {
        return text.parse::<i64>().ok();
    }
    if let Ok(millis) = text.parse::<i64>() {
        return Some(millis);
    }
    ::service_common::sql_dialect_time::epoch_seconds_of(text)
        .and_then(|seconds| seconds.checked_mul(1_000))
}

/// The items of a collection constant — `{a, b}`, `[a, b]` or `{k: v}` — split at the commas
/// that belong to it.
fn collection_items(literal: &str) -> Vec<String> {
    let inner = literal
        .trim()
        .trim_start_matches(['{', '['])
        .trim_end_matches(['}', ']']);
    let mut items: Vec<String> = Vec::new();
    let mut depth = 0_usize;
    let mut quoted = false;
    let mut current = String::new();
    for character in inner.chars() {
        match character {
            '\'' => {
                quoted = !quoted;
                current.push(character);
            }
            '{' | '[' | '(' if !quoted => {
                depth += 1;
                current.push(character);
            }
            '}' | ']' | ')' if !quoted => {
                depth = depth.saturating_sub(1);
                current.push(character);
            }
            ',' if depth == 0 && !quoted => {
                items.push(current.trim().to_string());
                current = String::new();
            }
            _ => current.push(character),
        }
    }
    let last = current.trim();
    if !last.is_empty() {
        items.push(last.to_string());
    }
    items
}

/// The key and the value halves of one map entry, split at the colon between them.
fn split_entry(entry: &str) -> Option<(String, String)> {
    let mut quoted = false;
    for (at, character) in entry.char_indices() {
        match character {
            '\'' => quoted = !quoted,
            ':' if !quoted => {
                return Some((
                    entry[..at].trim().to_string(),
                    entry[at + 1..].trim().to_string(),
                ));
            }
            _ => {}
        }
    }
    None
}

/// The primary key of one row: the values of the partition-key columns, then of the clustering
/// columns, each in the order the schema declares them.
pub type PrimaryKey = (Vec<CqlValue>, Vec<CqlValue>);

/// One stored row: the cells a write set, and the instant a `USING TTL` write made it due to
/// expire.
#[derive(Debug, Clone, Default)]
pub struct StoredRow {
    /// The value of every column of the row that holds one, keyed by column name — the key
    /// columns included, so a projection reads every column the same way.
    pub cells: BTreeMap<String, CqlValue>,
    /// When the clock owes this row its expiry, for a row written `USING TTL`, and `None` for
    /// one written without: "the TTL value is the number of seconds data is retained"
    /// (Amazon Keyspaces `TimeToLive`). Never slept for: [`TableRows::expire`] compares it
    /// against the clock.
    pub expires_at: Option<SystemTime>,
}

/// The rows one table holds, by primary key.
///
/// A [`::std::collections::BTreeMap`] because a read walks a RANGE of one partition's
/// clustering values and a scan walks every row in one total order; the map's own order is the
/// ascending order of the key values, and the direction each clustering column declared is
/// applied where the rows are ordered for a reader ([`clustering_order`]).
#[derive(Debug, Clone, Default)]
pub struct TableRows {
    stored: BTreeMap<PrimaryKey, StoredRow>,
}

impl TableRows {
    /// How many rows the table holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.stored.len()
    }

    /// Whether the table holds no row at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.stored.is_empty()
    }

    /// The row `key` names, or `None` for a key no write has stored.
    #[must_use]
    pub fn row(&self, key: &PrimaryKey) -> Option<&StoredRow> {
        self.stored.get(key)
    }

    /// The row `key` names as a value to WRITE, created empty when that key holds none.
    ///
    /// Every write of this plane goes through here, because a CQL write is an UPSERT: it sets
    /// the columns the statement named and leaves every other column of the row as it stands.
    pub fn row_mut(&mut self, key: &PrimaryKey) -> &mut StoredRow {
        self.stored.entry(key.clone()).or_default()
    }

    /// Drop the row `key` names.
    pub fn remove(&mut self, key: &PrimaryKey) {
        self.stored.remove(key);
    }

    /// Drop every row of the partition `partition` names, which is what a delete restricted to
    /// the partition key alone removes.
    pub fn remove_partition(&mut self, partition: &[CqlValue]) {
        self.stored
            .retain(|(stored, _), _| stored.as_slice() != partition);
    }

    /// Every row the table holds, in the ascending order of its keys.
    pub fn iter(&self) -> impl Iterator<Item = (&PrimaryKey, &StoredRow)> {
        self.stored.iter()
    }

    /// Drop every row whose time to live has run out at `now`.
    ///
    /// The expiry was owed by the CLOCK — the row's retention ended at that instant whether or
    /// not anybody read the table — so materialising it on a read changes nothing a later
    /// caller would have seen anyway.
    pub fn expire(&mut self, now: SystemTime) {
        self.stored
            .retain(|_, row| row.expires_at.is_none_or(|due| now < due));
    }

    /// Whether storing a row under a key the table does not hold would take it past
    /// [`MAX_ROWS_PER_TABLE`].
    #[must_use]
    pub fn at_capacity(&self, key: &PrimaryKey) -> bool {
        !self.stored.contains_key(key) && self.stored.len() >= MAX_ROWS_PER_TABLE
    }
}

/// How two rows of one partition compare, given the direction each clustering column declared
/// (`ClusteringKey$orderBy`, `ASC` or `DESC`) and whether the reader asked for the reverse.
///
/// "You can define the sort order of your clustering columns … ASC or DESC" and a query may
/// then read a partition in that order or in its reverse (Amazon Keyspaces, ordering results).
/// So the comparison is the declared direction per column, with every column flipped when
/// `reversed` — a CQL `ORDER BY` reverses the whole clustering order or keeps it, never
/// reorders one column against another.
#[must_use]
pub fn clustering_order(
    left: &[CqlValue],
    right: &[CqlValue],
    descending: &[bool],
    reversed: bool,
) -> ::std::cmp::Ordering {
    for (at, (left_value, right_value)) in left.iter().zip(right.iter()).enumerate() {
        let mut ordering = left_value.cmp(right_value);
        if descending.get(at).copied().unwrap_or(false) {
            ordering = ordering.reverse();
        }
        if reversed {
            ordering = ordering.reverse();
        }
        if ordering != ::std::cmp::Ordering::Equal {
            return ordering;
        }
    }
    left.len().cmp(&right.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a column's declared CQL type is read as the type it names, with `frozen<…>` read
    /// as the type it freezes and a parameterised type carrying its own arguments.
    #[test]
    fn a_declared_type_reads_as_the_cql_type_it_names() {
        // binary, identifier and calendar scalars, either spelling of the text type, mixed
        // case, each collection constructor, a nested collection, a frozen type and a type
        // this plane serves no values of.
        // The rows span what the reading generalises over: the textual, integral, floating,
        // binary, identifier and calendar scalars, either spelling of the text type, mixed
        // case, each collection constructor, a nested collection, a frozen type and a type
        // this plane serves no values of.
        let rows: &[(&str, ColumnType)] = &[
            ("text", ColumnType::Text),
            ("varchar", ColumnType::Text),
            ("ASCII", ColumnType::Ascii),
            ("int", ColumnType::Int),
            ("bigint", ColumnType::BigInt),
            ("double", ColumnType::Double),
            ("blob", ColumnType::Blob),
            ("uuid", ColumnType::Uuid),
            ("timeuuid", ColumnType::TimeUuid),
            ("timestamp", ColumnType::Timestamp),
            ("inet", ColumnType::Inet),
            ("list<int>", ColumnType::List(Box::new(ColumnType::Int))),
            ("set<text>", ColumnType::Set(Box::new(ColumnType::Text))),
            (
                "map<text, int>",
                ColumnType::Map(Box::new(ColumnType::Text), Box::new(ColumnType::Int)),
            ),
            (
                "map<text, list<int>>",
                ColumnType::Map(
                    Box::new(ColumnType::Text),
                    Box::new(ColumnType::List(Box::new(ColumnType::Int))),
                ),
            ),
            ("frozen<set<int>>", ColumnType::Set(Box::new(ColumnType::Int))),
            ("address", ColumnType::Other("address".to_string())),
        ];
        for (declared, expected) in rows {
            let parsed = ColumnType::parse(declared);
            assert_eq!(
                parsed, *expected,
                "case {declared:?}: expected {expected:?}, got {parsed:?}"
            );
        }

        // Past the depth the reading goes to, a nested type is kept WHOLE rather than read
        // another level deeper: a column's type is text a caller supplied, so what reading it
        // costs is bounded however deeply it is nested.
        let levels = MAX_TYPE_DEPTH + 5;
        let nested = format!(
            "{}int{}",
            "list<".repeat(levels),
            ">".repeat(levels)
        );
        let read = ColumnType::parse(&nested);
        let mut depth = 0_usize;
        let mut innermost = &read;
        while let ColumnType::List(inner) = innermost {
            depth += 1;
            innermost = inner;
        }
        assert!(
            depth <= MAX_TYPE_DEPTH,
            "case \"a type nested past the bound\": expected at most {MAX_TYPE_DEPTH} levels \
             read, got {depth}"
        );
        assert!(
            matches!(innermost, ColumnType::Other(_)),
            "case \"a type nested past the bound\": expected the rest kept whole, got \
             {innermost:?}"
        );
    }

    /// RULE: a CQL constant is read as the column's own type, and a constant that type cannot
    /// be read from is refused naming the constant, the column and the type.
    #[test]
    fn a_constant_is_read_as_the_columns_declared_type() {
        let rows: &[(&str, &str, ColumnType, Result<CqlValue, &str>)] = &[
            ("'hot'", "sensor", ColumnType::Text, Ok(CqlValue::Text("hot".to_string()))),
            ("'it''s'", "sensor", ColumnType::Text, Ok(CqlValue::Text("it's".to_string()))),
            ("4", "seq", ColumnType::Int, Ok(CqlValue::Integer(4))),
            ("-7", "seq", ColumnType::BigInt, Ok(CqlValue::Integer(-7))),
            ("2.5", "reading", ColumnType::Double, Ok(CqlValue::Real(2.5))),
            ("true", "flag", ColumnType::Boolean, Ok(CqlValue::Bool(true))),
            ("0x0a0b", "raw", ColumnType::Blob, Ok(CqlValue::Blob(vec![10, 11]))),
            ("NULL", "note", ColumnType::Text, Ok(CqlValue::Null)),
            (
                "12.34",
                "price",
                ColumnType::Decimal,
                Ok(CqlValue::Decimal { unscaled: 1234, scale: 2 }),
            ),
            (
                "'not a number'",
                "seq",
                ColumnType::Int,
                Err("Invalid STRING constant ('not a number') for \"seq\" of type int"),
            ),
        ];
        for (literal, column, declared, expected) in rows {
            let parsed = CqlValue::parse(literal, declared, column);
            match expected {
                Ok(value) => assert_eq!(
                    parsed.as_ref(),
                    Ok(value),
                    "case {literal:?}: expected {value:?}, got {parsed:?}"
                ),
                Err(message) => assert_eq!(
                    parsed.as_ref().err().map(String::as_str),
                    Some(*message),
                    "case {literal:?}: expected the refusal {message:?}, got {parsed:?}"
                ),
            }
        }
    }

    /// RULE: inside a partition, rows are ordered by the clustering columns in the direction
    /// each one declared, and a reader asking for the reverse gets that order reversed.
    #[test]
    fn clustering_values_order_by_their_declared_direction() {
        let ascending = [CqlValue::Integer(2)];
        let higher = [CqlValue::Integer(5)];
        let rows: &[(&str, &[bool], bool, ::std::cmp::Ordering)] = &[
            ("one ascending column", &[false], false, ::std::cmp::Ordering::Less),
            ("one ascending column reversed", &[false], true, ::std::cmp::Ordering::Greater),
            ("one descending column", &[true], false, ::std::cmp::Ordering::Greater),
            ("one descending column reversed", &[true], true, ::std::cmp::Ordering::Less),
        ];
        for (case, descending, reversed, expected) in rows {
            let ordering = clustering_order(&ascending, &higher, descending, *reversed);
            assert_eq!(
                ordering, *expected,
                "case {case:?}: expected {expected:?}, got {ordering:?}"
            );
        }
    }
}
