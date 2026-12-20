// SPDX-License-Identifier: CC0-1.0

//! The DATA FILE a streamed write is encoded into: the columns of the table it is
//! written against, the values one row holds for them, and the Apache Parquet
//! object that carries the rows.
//!
//! The rows a caller streams into a table have to end up in the table's own
//! storage, in the format the table's data files are stored in, because that
//! object is what an engine reading the table through its Iceberg metadata chain
//! fetches: the snapshot's manifest names the object, and the object holds the
//! rows. So a write is READ against the table's current schema — one leaf per
//! column, values matched to columns by name — and written by the Apache
//! implementation of the format rather than by an encoder written here.
//!
//! Which values a column admits is the column's own Iceberg type: a row carrying
//! a value of another type is not a row of this table, which is what the write
//! is refused with ([`unmatched_column_type_message`]), the same class as a row
//! carrying a field the table has no column for. Every leaf is written OPTIONAL,
//! because a row that names no value for a column holds none.

use super::*;

/// The Iceberg type one column of a table holds, which decides both the Parquet
/// leaf the data file writes it as and the values the column admits.
///
/// The values are the primitive types an Iceberg column may be declared with,
/// the set this service's `CreateTable` admits for a column. A NESTED type
/// (`struct`, `list`, `map`) is not one of them: such a column is not a leaf, so
/// a table declaring one has no data file written here at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataColumnType {
    Boolean,
    /// Iceberg `int`: a 32-bit integer.
    Int,
    /// Iceberg `long`: a 64-bit integer.
    Long,
    Float,
    Double,
    /// Iceberg `string`, and `uuid`, whose values travel as text.
    Text,
    /// Iceberg `binary` and `fixed[L]`, whose values travel as base64 like every
    /// other blob on an AWS wire.
    Binary,
    /// Iceberg `date`: whole days since the epoch.
    Date,
    /// Iceberg `time`: microseconds since midnight.
    Time,
    /// Iceberg `timestamp` and `timestamptz`: MICROSECONDS since the epoch, the
    /// unit Iceberg states a timestamp in.
    Timestamp,
    /// Iceberg `timestamp_ns` and `timestamptz_ns`: nanoseconds since the epoch.
    TimestampNanos,
}

impl DataColumnType {
    /// The type an Iceberg column type names, or `None` for a type that is no
    /// leaf of a data file — a nested type, or a parameterized one whose values
    /// this writer does not encode.
    #[must_use]
    pub fn of(declared: &str) -> Option<Self> {
        let declared = declared.trim();
        if declared.starts_with("fixed[") {
            return Some(Self::Binary);
        }
        match declared {
            "boolean" => Some(Self::Boolean),
            "int" => Some(Self::Int),
            "long" => Some(Self::Long),
            "float" => Some(Self::Float),
            "double" => Some(Self::Double),
            "string" | "uuid" => Some(Self::Text),
            "binary" => Some(Self::Binary),
            "date" => Some(Self::Date),
            "time" => Some(Self::Time),
            "timestamp" | "timestamptz" => Some(Self::Timestamp),
            "timestamp_ns" | "timestamptz_ns" => Some(Self::TimestampNanos),
            _ => None,
        }
    }
}

/// One column of the table a data file is written against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataColumn {
    /// The column's name, which is the member a row carries its value under.
    pub name: String,
    /// The Iceberg type the column was declared with, as the table's metadata
    /// document states it — what the refusal of a value names.
    pub declared: String,
    /// The type that declaration names.
    pub column_type: DataColumnType,
}

/// One row's value for one column, read as that column's own type.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Null,
    Boolean(bool),
    Int32(i32),
    Int64(i64),
    Float(f32),
    Double(f64),
    Text(String),
    Bytes(Vec<u8>),
}

/// How this service states a value whose type the column it is written to does
/// not hold: "each field of the payload must match a column of the table" read
/// of the VALUE as well as of the name — a value of another type is no value of
/// this column. The column and the type it was declared with are the request's
/// own and the table's own, which is what the caller must change.
#[must_use]
pub fn unmatched_column_type_message(column: &str, declared: &str) -> String {
    format!(
        "Each value of the payload must match the type of its column. The column {column} of \
         the table holds values of type {declared}."
    )
}

/// The columns a data file of `schema` is written with, and `None` when the
/// schema declares a column whose type is no leaf of such a file.
///
/// The whole schema or nothing: a file holding only the columns this writer has
/// a leaf for would be a data file that does not describe the table.
#[must_use]
pub fn data_file_columns(schema: &IcebergSchemaRecord) -> Option<Vec<DataColumn>> {
    let mut columns = Vec::with_capacity(schema.fields.len());
    for field in &schema.fields {
        // A column states its type either as the name of a primitive or as the
        // document a nested type is declared with; only the first is a leaf.
        let declared = field.field_type.as_str()?;
        columns.push(DataColumn {
            name: field.name.clone(),
            declared: declared.to_string(),
            column_type: DataColumnType::of(declared)?,
        });
    }
    Some(columns)
}

/// One value read as `column`'s own type, or the sentence the write is refused
/// with.
///
/// A value a row does not carry at all, and one carrying JSON's null, is no
/// value: the column holds none for that row.
pub fn cell_of(column: &DataColumn, value: &::serde_json::Value) -> Result<Cell, String> {
    use ::serde_json::Value;

    if value.is_null() {
        return Ok(Cell::Null);
    }
    let refused = || unmatched_column_type_message(&column.name, &column.declared);
    match column.column_type {
        DataColumnType::Boolean => value.as_bool().map(Cell::Boolean).ok_or_else(refused),
        DataColumnType::Int => value
            .as_i64()
            .and_then(|number| i32::try_from(number).ok())
            .map(Cell::Int32)
            .ok_or_else(refused),
        DataColumnType::Long
        | DataColumnType::Time
        | DataColumnType::Timestamp
        | DataColumnType::TimestampNanos => {
            value.as_i64().map(Cell::Int64).ok_or_else(refused)
        }
        // A whole number is a value of a floating-point column: JSON states no
        // difference between 1 and 1.0, so a row carrying either carries the
        // same number.
        DataColumnType::Float => value
            .as_f64()
            .map(|number| Cell::Float(number as f32))
            .ok_or_else(refused),
        DataColumnType::Double => value.as_f64().map(Cell::Double).ok_or_else(refused),
        DataColumnType::Text => match value {
            Value::String(text) => Ok(Cell::Text(text.clone())),
            _ => Err(refused()),
        },
        DataColumnType::Binary => value
            .as_str()
            .and_then(|text| ::aws_smithy_types::base64::decode(text).ok())
            .map(Cell::Bytes)
            .ok_or_else(refused),
        // Whole days since the epoch, which an Iceberg `date` value is spelled
        // as an ISO-8601 calendar date of.
        DataColumnType::Date => match value {
            Value::Number(number) => number
                .as_i64()
                .and_then(|days| i32::try_from(days).ok())
                .map(Cell::Int32)
                .ok_or_else(refused),
            Value::String(text) => epoch_days(text).map(Cell::Int32).ok_or_else(refused),
            _ => Err(refused()),
        },
    }
}

/// The whole days since the epoch the ISO-8601 calendar date `value` names, and
/// `None` for a value that is no such date.
///
/// The calendar is read by a maintained date library rather than counted here,
/// so a leap year, a month's length and a date outside the range a column holds
/// are all the library's reading and not this module's.
fn epoch_days(value: &str) -> Option<i32> {
    let date = ::chrono::NaiveDate::parse_from_str(value.trim(), ISO_DATE).ok()?;
    let epoch = ::chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?;
    i32::try_from(date.signed_duration_since(epoch).num_days()).ok()
}

/// How an Iceberg `date` value is spelled: the ISO-8601 calendar date.
const ISO_DATE: &str = "%Y-%m-%d";

/// How many rows one row group of a data object holds.
///
/// CHOSEN, as the shape of the write rather than a published figure: the rows of
/// a chunk are encoded and dropped before the next chunk is written, so what the
/// writer holds at once is one chunk and not the whole payload.
const ROWS_PER_ROW_GROUP: usize = 500;

/// The Apache Parquet object holding `rows` as `columns`, and `None` when the
/// format's implementation refused to write it.
///
/// `table` names the message type, which is the table the file belongs to.
///
/// ASYNC because encoding a payload's rows is CPU-bound: the loop hands the
/// runtime back between row groups, so a cancellation, a timeout and a graceful
/// shutdown have somewhere to land while a long payload is being written,
/// exactly as the decode that produced the rows yields as it reads them.
pub async fn data_file_body(
    table: &str,
    columns: &[DataColumn],
    rows: &[Vec<Cell>],
) -> Option<Vec<u8>> {
    use ::parquet::file::properties::WriterProperties;
    use ::parquet::file::writer::SerializedFileWriter;

    let schema = message_type(table, columns)?;
    // The codec S3 Tables settles on every table it creates
    // ([`CREATED_TABLE_PROPERTIES`]) is `zstd`, which this build of the format's
    // implementation does not carry; the object is written UNCOMPRESSED rather
    // than under a codec it would state and not have applied, which every reader
    // of the format reads.
    let properties = WriterProperties::builder()
        .set_compression(::parquet::basic::Compression::UNCOMPRESSED)
        .build();
    let mut writer = SerializedFileWriter::new(
        Vec::new(),
        ::std::sync::Arc::new(schema),
        ::std::sync::Arc::new(properties),
    )
    .inspect_err(|error| {
        ::tracing::warn!(%error, "the Parquet writer refused a streamed write's data object");
    })
    .ok()?;
    for chunk in rows.chunks(ROWS_PER_ROW_GROUP) {
        ::tokio::task::yield_now().await;
        write_row_group(&mut writer, columns, chunk)
            .inspect_err(|error| {
                ::tracing::warn!(%error, "the Parquet writer refused a streamed write's row group");
            })
            .ok()?;
    }
    writer
        .into_inner()
        .inspect_err(|error| {
            ::tracing::warn!(%error, "the Parquet writer refused a streamed write's data object");
        })
        .ok()
}

/// The Parquet message type a data object carries: one OPTIONAL leaf per column,
/// carrying the Iceberg field id of that column — the id the table's metadata
/// document numbers it with, which is how an Iceberg reader binds a column of the
/// file to a field of the schema.
fn message_type(table: &str, columns: &[DataColumn]) -> Option<::parquet::schema::types::Type> {
    use ::parquet::basic::Repetition;
    use ::parquet::schema::types::Type as SchemaType;

    let mut fields = Vec::with_capacity(columns.len());
    for (index, column) in columns.iter().enumerate() {
        let (physical, converted) = leaf_of(column.column_type);
        let leaf = SchemaType::primitive_type_builder(&column.name, physical)
            .with_repetition(Repetition::OPTIONAL)
            .with_converted_type(converted)
            .with_id(Some(i32::try_from(index.saturating_add(1)).ok()?))
            .build()
            .ok()?;
        fields.push(::std::sync::Arc::new(leaf));
    }
    SchemaType::group_type_builder(if table.is_empty() { "table" } else { table })
        .with_fields(fields)
        .build()
        .ok()
}

/// The Parquet leaf one column type is written as: its physical type and the
/// annotation that says what those bytes mean.
fn leaf_of(
    column_type: DataColumnType,
) -> (::parquet::basic::Type, ::parquet::basic::ConvertedType) {
    use ::parquet::basic::{ConvertedType, Type as PhysicalType};

    match column_type {
        DataColumnType::Boolean => (PhysicalType::BOOLEAN, ConvertedType::NONE),
        DataColumnType::Int => (PhysicalType::INT32, ConvertedType::INT_32),
        DataColumnType::Long => (PhysicalType::INT64, ConvertedType::INT_64),
        DataColumnType::Float => (PhysicalType::FLOAT, ConvertedType::NONE),
        DataColumnType::Double => (PhysicalType::DOUBLE, ConvertedType::NONE),
        DataColumnType::Text => (PhysicalType::BYTE_ARRAY, ConvertedType::UTF8),
        DataColumnType::Binary => (PhysicalType::BYTE_ARRAY, ConvertedType::NONE),
        DataColumnType::Date => (PhysicalType::INT32, ConvertedType::DATE),
        DataColumnType::Time => (PhysicalType::INT64, ConvertedType::TIME_MICROS),
        DataColumnType::Timestamp => (PhysicalType::INT64, ConvertedType::TIMESTAMP_MICROS),
        // The format's own annotations state a timestamp in milliseconds and in
        // microseconds only, so a nanosecond column carries its number with no
        // annotation rather than one that would state another unit.
        DataColumnType::TimestampNanos => (PhysicalType::INT64, ConvertedType::NONE),
    }
}

/// Write `rows` as ONE row group of the data object: each column's values as one
/// batch, with the definition level that carries the rows the column holds no
/// value for.
fn write_row_group(
    writer: &mut ::parquet::file::writer::SerializedFileWriter<Vec<u8>>,
    columns: &[DataColumn],
    rows: &[Vec<Cell>],
) -> Result<(), String> {
    use ::parquet::data_type::{
        BoolType, ByteArray, ByteArrayType, DoubleType, FloatType, Int32Type, Int64Type,
    };

    let mut row_group = writer.next_row_group().map_err(|error| error.to_string())?;
    for (index, column) in columns.iter().enumerate() {
        let mut leaf = row_group
            .next_column()
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("the Parquet schema lost the column {}", column.name))?;
        let cells: Vec<&Cell> = rows
            .iter()
            .map(|row| row.get(index).unwrap_or(&Cell::Null))
            .collect();
        // One definition level per row: 1 where the column holds a value and 0
        // where it holds none, which is how an OPTIONAL leaf carries a null.
        let definitions: Vec<i16> = cells
            .iter()
            .map(|cell| i16::from(**cell != Cell::Null))
            .collect();
        let levels = Some(definitions.as_slice());
        match column.column_type {
            DataColumnType::Boolean => {
                let present: Vec<bool> = cells
                    .iter()
                    .filter_map(|cell| match cell {
                        Cell::Boolean(held) => Some(*held),
                        _ => None,
                    })
                    .collect();
                leaf.typed::<BoolType>()
                    .write_batch(&present, levels, None)
                    .map_err(|error| error.to_string())?;
            }
            DataColumnType::Int | DataColumnType::Date => {
                let present: Vec<i32> = cells
                    .iter()
                    .filter_map(|cell| match cell {
                        Cell::Int32(held) => Some(*held),
                        _ => None,
                    })
                    .collect();
                leaf.typed::<Int32Type>()
                    .write_batch(&present, levels, None)
                    .map_err(|error| error.to_string())?;
            }
            DataColumnType::Long
            | DataColumnType::Time
            | DataColumnType::Timestamp
            | DataColumnType::TimestampNanos => {
                let present: Vec<i64> = cells
                    .iter()
                    .filter_map(|cell| match cell {
                        Cell::Int64(held) => Some(*held),
                        _ => None,
                    })
                    .collect();
                leaf.typed::<Int64Type>()
                    .write_batch(&present, levels, None)
                    .map_err(|error| error.to_string())?;
            }
            DataColumnType::Float => {
                let present: Vec<f32> = cells
                    .iter()
                    .filter_map(|cell| match cell {
                        Cell::Float(held) => Some(*held),
                        _ => None,
                    })
                    .collect();
                leaf.typed::<FloatType>()
                    .write_batch(&present, levels, None)
                    .map_err(|error| error.to_string())?;
            }
            DataColumnType::Double => {
                let present: Vec<f64> = cells
                    .iter()
                    .filter_map(|cell| match cell {
                        Cell::Double(held) => Some(*held),
                        _ => None,
                    })
                    .collect();
                leaf.typed::<DoubleType>()
                    .write_batch(&present, levels, None)
                    .map_err(|error| error.to_string())?;
            }
            DataColumnType::Text | DataColumnType::Binary => {
                let present: Vec<ByteArray> = cells
                    .iter()
                    .filter_map(|cell| match cell {
                        Cell::Text(text) => Some(ByteArray::from(text.clone().into_bytes())),
                        Cell::Bytes(bytes) => Some(ByteArray::from(bytes.clone())),
                        _ => None,
                    })
                    .collect();
                leaf.typed::<ByteArrayType>()
                    .write_batch(&present, levels, None)
                    .map_err(|error| error.to_string())?;
            }
        }
        leaf.close().map_err(|error| error.to_string())?;
    }
    row_group.close().map_err(|error| error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A column of `declared` type, as the table's metadata states one.
    fn column(name: &str, declared: &str) -> DataColumn {
        DataColumn {
            name: name.to_string(),
            declared: declared.to_string(),
            column_type: DataColumnType::of(declared)
                .unwrap_or_else(|| panic!("{declared} names a leaf")),
        }
    }

    /// RULE: every primitive type an Iceberg column may be declared with is a
    /// leaf of a data file, and a nested type is not.
    ///
    /// SOURCE for the rows: the primitive and nested type sets this service's
    /// `CreateTable` admits for a column
    /// (`crate::ops::create_table`, `ICEBERG_PRIMITIVE_TYPES` and
    /// `ICEBERG_NESTED_TYPES`).
    #[test]
    fn every_primitive_column_type_is_a_leaf_of_a_data_file() {
        // (the type a column is declared with, whether it is a leaf)
        let rows: &[(&str, bool)] = &[
            ("boolean", true),
            ("int", true),
            ("long", true),
            ("float", true),
            ("double", true),
            ("date", true),
            ("time", true),
            ("timestamp", true),
            ("timestamptz", true),
            ("timestamp_ns", true),
            ("timestamptz_ns", true),
            ("string", true),
            ("uuid", true),
            ("binary", true),
            ("fixed[16]", true),
            ("decimal(10, 2)", false),
            ("struct<a: int>", false),
            ("list<string>", false),
            ("map<string, int>", false),
        ];
        for (declared, is_leaf) in rows {
            let taken = DataColumnType::of(declared);
            assert_eq!(
                taken.is_some(),
                *is_leaf,
                "case {declared:?}: expected a leaf: {is_leaf}, got {taken:?}"
            );
        }
    }

    /// RULE: a value is read as the type of the column it is written to, and a
    /// value of another type is refused with the sentence this service states
    /// that class with.
    #[test]
    fn a_value_is_read_as_the_type_of_its_column() {
        use ::serde_json::json;

        // (case, the column's declared type, the value, the cell it reads as —
        // `None` for a value the column does not hold)
        let rows: Vec<(&str, &str, ::serde_json::Value, Option<Cell>)> = vec![
            ("a long", "long", json!(42), Some(Cell::Int64(42))),
            ("a long carrying text", "long", json!("42"), None),
            ("a string", "string", json!("sensor-a"), Some(Cell::Text("sensor-a".to_string()))),
            ("a string carrying a number", "string", json!(7), None),
            ("a double", "double", json!(21.5), Some(Cell::Double(21.5))),
            ("a double carrying a whole number", "double", json!(21), Some(Cell::Double(21.0))),
            ("a boolean", "boolean", json!(true), Some(Cell::Boolean(true))),
            ("a boolean carrying a number", "boolean", json!(1), None),
            ("an int", "int", json!(7), Some(Cell::Int32(7))),
            ("an int past the 32-bit range", "int", json!(i64::from(i32::MAX) + 1), None),
            ("a date as a calendar date", "date", json!("1970-01-02"), Some(Cell::Int32(1))),
            ("a date as whole days", "date", json!(19_000), Some(Cell::Int32(19_000))),
            ("a date that is no date", "date", json!("1970-13-02"), None),
            ("binary as base64", "binary", json!("AAEC"), Some(Cell::Bytes(vec![0, 1, 2]))),
            ("binary that is not base64", "binary", json!("!!"), None),
            // A row that carries no value for a column holds none, whatever the
            // column's type is.
            ("a null in a required-looking column", "long", json!(null), Some(Cell::Null)),
        ];
        for (case, declared, value, expected) in rows {
            let held = column("reading", declared);
            let taken = cell_of(&held, &value);
            match expected {
                Some(cell) => assert_eq!(
                    taken.as_ref().ok(),
                    Some(&cell),
                    "case {case:?}: expected {cell:?}, got {taken:?}"
                ),
                None => assert_eq!(
                    taken.as_ref().err().map(String::as_str),
                    Some(
                        unmatched_column_type_message("reading", declared).as_str()
                    ),
                    "case {case:?}: expected the sentence this service refuses such a value \
                     with, got {taken:?}"
                ),
            }
        }
    }

    /// RULE: the data object holds one row per row written, read back by the
    /// format's own reader, with the columns the table declares.
    #[tokio::test]
    async fn a_data_object_holds_the_rows_it_was_written_with() {
        use ::parquet::file::reader::FileReader;

        let columns = vec![
            column("reading_id", "long"),
            column("sensor", "string"),
            column("celsius", "double"),
        ];
        // (case, the rows written)
        let rows: Vec<(&str, Vec<Vec<Cell>>)> = vec![
            (
                "one row",
                vec![vec![
                    Cell::Int64(1),
                    Cell::Text("sensor-a".to_string()),
                    Cell::Double(21.5),
                ]],
            ),
            (
                "several rows, one of them holding no value for a column",
                vec![
                    vec![
                        Cell::Int64(1),
                        Cell::Text("sensor-a".to_string()),
                        Cell::Double(21.5),
                    ],
                    vec![Cell::Int64(2), Cell::Null, Cell::Double(-3.25)],
                    vec![
                        Cell::Int64(3),
                        Cell::Text("sensor-c".to_string()),
                        Cell::Null,
                    ],
                ],
            ),
            (
                "more rows than one row group holds",
                (0..(ROWS_PER_ROW_GROUP + 7) as i64)
                    .map(|index| {
                        vec![
                            Cell::Int64(index),
                            Cell::Text(format!("sensor-{index}")),
                            Cell::Double(f64::from(index as i32) / 2.0),
                        ]
                    })
                    .collect(),
            ),
        ];
        for (case, written) in rows {
            let body = data_file_body("clicks", &columns, &written)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: the data object is written"));
            let reader = ::parquet::file::reader::SerializedFileReader::new(
                ::bytes::Bytes::from(body),
            )
            .unwrap_or_else(|error| panic!("case {case:?}: the object reads back: {error}"));
            let held: i64 = reader
                .metadata()
                .row_groups()
                .iter()
                .map(::parquet::file::metadata::RowGroupMetaData::num_rows)
                .sum();
            assert_eq!(
                held,
                written.len() as i64,
                "case {case:?}: expected {expected} rows in the object, got {held}",
                expected = written.len()
            );
            let read: Vec<_> = reader
                .get_row_iter(None)
                .unwrap_or_else(|error| panic!("case {case:?}: the rows read back: {error}"))
                .collect();
            assert_eq!(
                read.len(),
                written.len(),
                "case {case:?}: expected every row to read back, got {actual}",
                actual = read.len()
            );
        }
    }
}
