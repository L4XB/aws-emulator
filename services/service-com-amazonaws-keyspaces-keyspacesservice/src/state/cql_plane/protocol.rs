// SPDX-License-Identifier: CC0-1.0

//! The Cassandra NATIVE BINARY PROTOCOL this data plane speaks, version 4: its framing, the
//! primitives a frame body is written in, and the bodies this plane answers with.
//!
//! One frame is a nine-byte header — the protocol version, the flags, the stream the frame
//! belongs to, the opcode and the length of what follows — and then that many bytes of body.
//! A request carries the version as written and a response carries it with the direction bit
//! set, which is the one difference between the two directions
//! ([`REQUEST_VERSION`], [`RESPONSE_VERSION`]).
//!
//! Nothing here decides WHAT to answer: [`Reader`] takes a request body apart, [`Writer`] puts
//! a response body together, and the bodies of a RESULT and of an ERROR are built from the
//! values a statement produced (`super::rows`). The conversation itself is `super::session`.

use super::rows::{ColumnType, CqlValue};

/// The protocol version a REQUEST frame carries, which is the version this plane serves:
/// version 4 of the native protocol.
pub const REQUEST_VERSION: u8 = 0x04;

/// The same version with the direction bit set, which every RESPONSE frame carries.
pub const RESPONSE_VERSION: u8 = 0x84;

/// The CQL version this plane serves, as a `SUPPORTED` frame and `system.local` report it.
pub const CQL_VERSION: &str = "3.4.4";

/// The protocol versions a `SUPPORTED` frame reports, in the form the option carries them:
/// the version this plane SERVES, and nothing it would then refuse — a driver reads this
/// option to negotiate, so advertising a version the handshake rejects would send it to a
/// version that cannot connect.
pub const PROTOCOL_VERSIONS: [&str; 1] = ["4/v4"];

/// The most bytes one frame body may carry before the connection is dropped: the protocol
/// caps a body at 256 MiB, and this plane answers no statement that large, so a frame claiming
/// more is a client this plane stops reading rather than one it allocates for.
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

/// The opcodes of the frames this plane reads and writes.
pub mod opcode {
    pub const ERROR: u8 = 0x00;
    pub const STARTUP: u8 = 0x01;
    pub const READY: u8 = 0x02;
    pub const AUTHENTICATE: u8 = 0x03;
    pub const OPTIONS: u8 = 0x05;
    pub const SUPPORTED: u8 = 0x06;
    pub const QUERY: u8 = 0x07;
    pub const RESULT: u8 = 0x08;
    pub const PREPARE: u8 = 0x09;
    pub const EXECUTE: u8 = 0x0A;
    pub const REGISTER: u8 = 0x0B;
    pub const BATCH: u8 = 0x0D;
    pub const AUTH_RESPONSE: u8 = 0x0F;
    pub const AUTH_SUCCESS: u8 = 0x10;
}

/// The error codes an `ERROR` frame carries, as the protocol numbers them.
pub mod error_code {
    /// Something unexpected happened on the server side.
    pub const SERVER_ERROR: i32 = 0x0000;
    /// A frame the protocol does not allow here.
    pub const PROTOCOL_ERROR: i32 = 0x000A;
    /// The credentials the connection presented are not ones this service issued.
    pub const BAD_CREDENTIALS: i32 = 0x0100;
    /// The coordinator is out of capacity for this request.
    pub const OVERLOADED: i32 = 0x1001;
    /// The statement does not parse.
    pub const SYNTAX_ERROR: i32 = 0x2000;
    /// The statement is not allowed to the authenticated user.
    pub const UNAUTHORIZED: i32 = 0x2100;
    /// The statement parses but is not a valid query — the code a statement naming a table
    /// the keyspace does not have is refused with.
    pub const INVALID: i32 = 0x2200;
    /// The prepared statement the EXECUTE names is not one this node holds.
    pub const UNPREPARED: i32 = 0x2500;
}

/// The kinds of RESULT body, as the protocol numbers them.
pub mod result_kind {
    pub const VOID: i32 = 0x0001;
    pub const ROWS: i32 = 0x0002;
    pub const SET_KEYSPACE: i32 = 0x0003;
    pub const PREPARED: i32 = 0x0004;
}

/// The query-parameter flags a QUERY or EXECUTE body may carry.
pub mod query_flag {
    pub const VALUES: u8 = 0x01;
    pub const PAGE_SIZE: u8 = 0x04;
    pub const WITH_PAGING_STATE: u8 = 0x08;
    pub const WITH_SERIAL_CONSISTENCY: u8 = 0x10;
    pub const WITH_DEFAULT_TIMESTAMP: u8 = 0x20;
    pub const WITH_NAMES_FOR_VALUES: u8 = 0x40;
}

/// One frame as it arrived.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The version byte as written, direction bit included.
    pub version: u8,
    /// The frame's flags: compression, tracing, a custom payload, warnings.
    pub flags: u8,
    /// The stream the frame belongs to, which the answer carries back.
    pub stream: i16,
    pub opcode: u8,
    pub body: Vec<u8>,
}

/// Read one frame, or `None` when the client closed the connection between frames.
pub async fn read_frame<R>(reader: &mut R) -> ::std::io::Result<Option<Frame>>
where
    R: ::tokio::io::AsyncRead + Unpin,
{
    use ::tokio::io::AsyncReadExt as _;
    let mut header = [0_u8; 9];
    match reader.read_exact(&mut header).await {
        Ok(_) => {}
        Err(error)
            if matches!(
                error.kind(),
                ::std::io::ErrorKind::UnexpectedEof | ::std::io::ErrorKind::ConnectionReset
            ) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    }
    let length = i32::from_be_bytes([header[5], header[6], header[7], header[8]]);
    let length = usize::try_from(length).map_err(|_| {
        ::std::io::Error::new(::std::io::ErrorKind::InvalidData, "a negative body length")
    })?;
    if length > MAX_BODY_BYTES {
        return Err(::std::io::Error::new(
            ::std::io::ErrorKind::InvalidData,
            "a body longer than this plane reads",
        ));
    }
    let mut body = vec![0_u8; length];
    reader.read_exact(&mut body).await?;
    Ok(Some(Frame {
        version: header[0],
        flags: header[1],
        stream: i16::from_be_bytes([header[2], header[3]]),
        opcode: header[4],
        body,
    }))
}

/// One response frame, header and body, ready to be written.
#[must_use]
pub fn response(stream: i16, opcode: u8, body: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(9 + body.len());
    frame.push(RESPONSE_VERSION);
    frame.push(0);
    frame.extend_from_slice(&stream.to_be_bytes());
    frame.push(opcode);
    let length = i32::try_from(body.len()).unwrap_or(i32::MAX);
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(body);
    frame
}

/// A request body being taken apart, in the primitives the protocol writes it in.
///
/// Every read is bounds-checked and answers `None` past the end, so a truncated or malformed
/// body is a frame this plane refuses rather than one it panics on.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    #[must_use]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// Whether every byte of the body has been read.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    pub fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|slice| slice[0])
    }

    /// A `[short]`: an unsigned two-byte integer.
    pub fn short(&mut self) -> Option<u16> {
        let slice = self.take(2)?;
        Some(u16::from_be_bytes([slice[0], slice[1]]))
    }

    /// An `[int]`: a signed four-byte integer.
    pub fn int(&mut self) -> Option<i32> {
        let slice = self.take(4)?;
        Some(i32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    /// A `[long]`: a signed eight-byte integer.
    pub fn long(&mut self) -> Option<i64> {
        let slice = self.take(8)?;
        Some(i64::from_be_bytes([
            slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
        ]))
    }

    /// A `[string]`: a short length and that many bytes of UTF-8.
    pub fn string(&mut self) -> Option<String> {
        let length = usize::from(self.short()?);
        let slice = self.take(length)?;
        Some(String::from_utf8_lossy(slice).to_string())
    }

    /// A `[long string]`: an int length and that many bytes of UTF-8, which is what a
    /// statement travels in.
    pub fn long_string(&mut self) -> Option<String> {
        let length = usize::try_from(self.int()?).ok()?;
        let slice = self.take(length)?;
        Some(String::from_utf8_lossy(slice).to_string())
    }

    /// A `[bytes]`: an int length and that many bytes, where a negative length is a null
    /// value.
    pub fn bytes(&mut self) -> Option<Option<Vec<u8>>> {
        let length = self.int()?;
        if length < 0 {
            return Some(None);
        }
        let length = usize::try_from(length).ok()?;
        Some(Some(self.take(length)?.to_vec()))
    }

    /// A `[short bytes]`: a short length and that many bytes, which is what a prepared
    /// statement's id travels in.
    pub fn short_bytes(&mut self) -> Option<Vec<u8>> {
        let length = usize::from(self.short()?);
        Some(self.take(length)?.to_vec())
    }

    /// A `[string map]`: the options a STARTUP carries.
    pub fn string_map(&mut self) -> Option<Vec<(String, String)>> {
        let count = self.short()?;
        // Grown as the entries are READ rather than reserved from the count the frame
        // claimed, so a frame naming more entries than it carries reserves nothing for them.
        let mut entries = Vec::new();
        for _ in 0..count {
            entries.push((self.string()?, self.string()?));
        }
        Some(entries)
    }

    /// A `[string list]`: the event types a REGISTER carries.
    pub fn string_list(&mut self) -> Option<Vec<String>> {
        let count = self.short()?;
        let mut values = Vec::new();
        for _ in 0..count {
            values.push(self.string()?);
        }
        Some(values)
    }
}

/// A response body being put together, in the same primitives.
#[derive(Debug, Default)]
pub struct Writer {
    body: Vec<u8>,
}

impl Writer {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        self.body
    }

    pub fn byte(&mut self, value: u8) {
        self.body.push(value);
    }

    pub fn short(&mut self, value: u16) {
        self.body.extend_from_slice(&value.to_be_bytes());
    }

    pub fn int(&mut self, value: i32) {
        self.body.extend_from_slice(&value.to_be_bytes());
    }

    pub fn string(&mut self, value: &str) {
        let length = u16::try_from(value.len()).unwrap_or(u16::MAX);
        self.short(length);
        self.body
            .extend_from_slice(&value.as_bytes()[..usize::from(length)]);
    }

    /// A `[bytes]` carrying `value`, or a null value for `None`.
    pub fn bytes(&mut self, value: Option<&[u8]>) {
        match value {
            Some(value) => {
                self.int(i32::try_from(value.len()).unwrap_or(i32::MAX));
                self.body.extend_from_slice(value);
            }
            None => self.int(-1),
        }
    }

    pub fn short_bytes(&mut self, value: &[u8]) {
        self.short(u16::try_from(value.len()).unwrap_or(u16::MAX));
        self.body.extend_from_slice(value);
    }

    /// A `[string multimap]`: the options a SUPPORTED frame answers with.
    pub fn string_multimap(&mut self, entries: &[(&str, Vec<String>)]) {
        self.short(u16::try_from(entries.len()).unwrap_or(u16::MAX));
        for (key, values) in entries {
            self.string(key);
            self.short(u16::try_from(values.len()).unwrap_or(u16::MAX));
            for value in values {
                self.string(value);
            }
        }
    }

    /// An `[option]` naming a CQL type, which is what a row's metadata carries per column.
    pub fn type_option(&mut self, declared: &ColumnType) {
        match declared {
            ColumnType::Other(name) => {
                // The protocol's custom type: the id 0, then the class the type is named by.
                self.short(0x0000);
                self.string(name);
            }
            ColumnType::Ascii => self.short(0x0001),
            ColumnType::BigInt | ColumnType::Counter => self.short(0x0002),
            ColumnType::Blob => self.short(0x0003),
            ColumnType::Boolean => self.short(0x0004),
            ColumnType::Decimal => self.short(0x0006),
            ColumnType::Double => self.short(0x0007),
            ColumnType::Float => self.short(0x0008),
            ColumnType::Int => self.short(0x0009),
            ColumnType::Timestamp => self.short(0x000B),
            ColumnType::Uuid => self.short(0x000C),
            ColumnType::Text => self.short(0x000D),
            ColumnType::Varint => self.short(0x000E),
            ColumnType::TimeUuid => self.short(0x000F),
            ColumnType::Inet => self.short(0x0010),
            ColumnType::Date => self.short(0x0011),
            ColumnType::Time => self.short(0x0012),
            ColumnType::SmallInt => self.short(0x0013),
            ColumnType::TinyInt => self.short(0x0014),
            ColumnType::List(element) => {
                self.short(0x0020);
                self.type_option(element);
            }
            ColumnType::Map(key, value) => {
                self.short(0x0021);
                self.type_option(key);
                self.type_option(value);
            }
            ColumnType::Set(element) => {
                self.short(0x0022);
                self.type_option(element);
            }
        }
    }

    /// One value as the column's type represents it on the wire, length-prefixed, with a null
    /// value written as the protocol's null.
    pub fn value(&mut self, value: &CqlValue, declared: &ColumnType) {
        match encode_value(value, declared) {
            Some(encoded) => self.bytes(Some(&encoded)),
            None => self.bytes(None),
        }
    }
}

/// One value's wire representation for a column of `declared` type, or `None` for a value the
/// column holds none of — which the protocol writes as a null.
#[must_use]
pub fn encode_value(value: &CqlValue, declared: &ColumnType) -> Option<Vec<u8>> {
    match (value, declared) {
        (CqlValue::Null, _) => None,
        (CqlValue::Text(text), _) => Some(text.as_bytes().to_vec()),
        (CqlValue::Integer(number), ColumnType::Int) => {
            Some(saturating_i32(*number).to_be_bytes().to_vec())
        }
        (CqlValue::Integer(number), ColumnType::SmallInt) => {
            Some(saturating_i16(*number).to_be_bytes().to_vec())
        }
        (CqlValue::Integer(number), ColumnType::TinyInt) => {
            Some(saturating_i8(*number).to_be_bytes().to_vec())
        }
        (CqlValue::Integer(number), ColumnType::Varint) => Some(varint_bytes(*number)),
        (CqlValue::Integer(number), _) => Some(saturating_i64(*number).to_be_bytes().to_vec()),
        (CqlValue::Real(number), ColumnType::Float) => {
            Some((*number as f32).to_be_bytes().to_vec())
        }
        (CqlValue::Real(number), _) => Some(number.to_be_bytes().to_vec()),
        (CqlValue::Decimal { unscaled, scale }, _) => {
            let mut encoded = scale.to_be_bytes().to_vec();
            encoded.extend_from_slice(&varint_bytes(*unscaled));
            Some(encoded)
        }
        (CqlValue::Bool(flag), _) => Some(vec![u8::from(*flag)]),
        (CqlValue::Blob(bytes), _) => Some(bytes.clone()),
        (CqlValue::Uuid(bytes), _) => Some(bytes.to_vec()),
        (CqlValue::Instant(count), ColumnType::Date) => {
            // A `date` travels as an unsigned count of days with the epoch at the middle of
            // the range, which is what the protocol fixes for the type.
            let shifted = count.wrapping_add(i64::from(i32::MAX) + 1);
            Some((shifted as u32).to_be_bytes().to_vec())
        }
        (CqlValue::Instant(count), _) => Some(count.to_be_bytes().to_vec()),
        (CqlValue::Address(address), _) => Some(match address {
            ::std::net::IpAddr::V4(address) => address.octets().to_vec(),
            ::std::net::IpAddr::V6(address) => address.octets().to_vec(),
        }),
        (CqlValue::Elements(elements), declared) => {
            let element_type = match declared {
                ColumnType::List(element) | ColumnType::Set(element) => element.as_ref(),
                _ => &ColumnType::Text,
            };
            let mut writer = Writer::new();
            writer.int(i32::try_from(elements.len()).unwrap_or(i32::MAX));
            for element in elements {
                writer.value(element, element_type);
            }
            Some(writer.finish())
        }
        (CqlValue::Entries(entries), declared) => {
            let (key_type, value_type) = match declared {
                ColumnType::Map(key, value) => (key.as_ref(), value.as_ref()),
                _ => (&ColumnType::Text, &ColumnType::Text),
            };
            let mut writer = Writer::new();
            writer.int(i32::try_from(entries.len()).unwrap_or(i32::MAX));
            for (key, value) in entries {
                writer.value(key, key_type);
                writer.value(value, value_type);
            }
            Some(writer.finish())
        }
    }
}

/// A `varint`'s wire form: the shortest two's-complement big-endian byte string that still
/// names the value.
fn varint_bytes(value: i128) -> Vec<u8> {
    let mut bytes = value.to_be_bytes().to_vec();
    while bytes.len() > 1 {
        let leading = bytes[0];
        let next_is_negative = bytes[1] & 0x80 != 0;
        let redundant =
            (leading == 0x00 && !next_is_negative) || (leading == 0xFF && next_is_negative);
        if !redundant {
            break;
        }
        bytes.remove(0);
    }
    bytes
}

fn saturating_i64(value: i128) -> i64 {
    i64::try_from(value).unwrap_or(if value.is_negative() {
        i64::MIN
    } else {
        i64::MAX
    })
}

fn saturating_i32(value: i128) -> i32 {
    i32::try_from(value).unwrap_or(if value.is_negative() {
        i32::MIN
    } else {
        i32::MAX
    })
}

fn saturating_i16(value: i128) -> i16 {
    i16::try_from(value).unwrap_or(if value.is_negative() {
        i16::MIN
    } else {
        i16::MAX
    })
}

fn saturating_i8(value: i128) -> i8 {
    i8::try_from(value).unwrap_or(if value.is_negative() {
        i8::MIN
    } else {
        i8::MAX
    })
}

/// One column of a result's metadata: where the column lives and the type its values travel
/// in.
#[derive(Debug, Clone)]
pub struct ColumnSpec {
    pub keyspace: String,
    pub table: String,
    pub name: String,
    pub declared: ColumnType,
}

/// A result set: the columns a reader asked for, and the rows in the order they are served in.
#[derive(Debug, Clone, Default)]
pub struct ResultSet {
    pub columns: Vec<ColumnSpec>,
    pub rows: Vec<Vec<CqlValue>>,
}

/// The body of a `RESULT` frame of kind `Rows`.
#[must_use]
pub fn rows_body(result: &ResultSet) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.int(result_kind::ROWS);
    // No global table spec and no paging state: every column names its own keyspace and
    // table, which is correct whatever the statement selected.
    writer.int(0);
    writer.int(i32::try_from(result.columns.len()).unwrap_or(i32::MAX));
    for column in &result.columns {
        writer.string(&column.keyspace);
        writer.string(&column.table);
        writer.string(&column.name);
        writer.type_option(&column.declared);
    }
    writer.int(i32::try_from(result.rows.len()).unwrap_or(i32::MAX));
    for row in &result.rows {
        for (at, value) in row.iter().enumerate() {
            let declared = result
                .columns
                .get(at)
                .map_or(&ColumnType::Text, |column| &column.declared);
            writer.value(value, declared);
        }
    }
    writer.finish()
}

/// The body of a `RESULT` frame of kind `Void`, which is what a write that applied answers.
#[must_use]
pub fn void_body() -> Vec<u8> {
    let mut writer = Writer::new();
    writer.int(result_kind::VOID);
    writer.finish()
}

/// The body of a `RESULT` frame of kind `SetKeyspace`, which answers a `USE`.
#[must_use]
pub fn set_keyspace_body(keyspace: &str) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.int(result_kind::SET_KEYSPACE);
    writer.string(keyspace);
    writer.finish()
}

/// The body of a `RESULT` frame of kind `Prepared`: the id the client executes the statement
/// by, and the VARIABLES it has to bind to it — one per `?` the statement carries, each named
/// and typed as the column it was written for, which is what a client checks its arguments
/// against before it executes.
///
/// The result metadata is left empty, so the rows of an EXECUTE travel with their own metadata
/// rather than with metadata the client was promised in advance.
#[must_use]
pub fn prepared_body(id: &[u8], variables: &[ColumnSpec]) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.int(result_kind::PREPARED);
    writer.short_bytes(id);
    // The bound-variable metadata: no global table spec, the variables themselves, and no
    // partition-key index among them (the count the version 4 metadata carries).
    writer.int(0);
    writer.int(i32::try_from(variables.len()).unwrap_or(i32::MAX));
    writer.int(0);
    for variable in variables {
        writer.string(&variable.keyspace);
        writer.string(&variable.table);
        writer.string(&variable.name);
        writer.type_option(&variable.declared);
    }
    // The result metadata: no column, so a result carries its own.
    writer.int(0);
    writer.int(0);
    writer.finish()
}

/// The value `bytes` carries for a column of `declared` type — the reading of a value a client
/// BOUND to a prepared statement, which arrives in the type's own wire representation rather
/// than as a literal.
///
/// `None` for bytes that are not a value of that type at all, which is a value the statement
/// cannot be run with.
#[must_use]
pub fn decode_value(bytes: &[u8], declared: &ColumnType) -> Option<CqlValue> {
    match declared {
        ColumnType::Ascii | ColumnType::Text | ColumnType::Other(_) => {
            Some(CqlValue::Text(String::from_utf8_lossy(bytes).to_string()))
        }
        ColumnType::Int => Some(CqlValue::Integer(i128::from(i32::from_be_bytes(
            bytes.try_into().ok()?,
        )))),
        ColumnType::BigInt | ColumnType::Counter => Some(CqlValue::Integer(i128::from(
            i64::from_be_bytes(bytes.try_into().ok()?),
        ))),
        ColumnType::SmallInt => Some(CqlValue::Integer(i128::from(i16::from_be_bytes(
            bytes.try_into().ok()?,
        )))),
        ColumnType::TinyInt => Some(CqlValue::Integer(i128::from(i8::from_be_bytes(
            bytes.try_into().ok()?,
        )))),
        ColumnType::Varint => Some(CqlValue::Integer(decode_varint(bytes)?)),
        ColumnType::Boolean => Some(CqlValue::Bool(bytes.first().is_some_and(|byte| *byte != 0))),
        ColumnType::Double => Some(CqlValue::Real(f64::from_be_bytes(bytes.try_into().ok()?))),
        ColumnType::Float => Some(CqlValue::Real(f64::from(f32::from_be_bytes(
            bytes.try_into().ok()?,
        )))),
        ColumnType::Decimal => {
            let (scale, unscaled) = bytes.split_at_checked(4)?;
            Some(CqlValue::Decimal {
                unscaled: decode_varint(unscaled)?,
                scale: i32::from_be_bytes(scale.try_into().ok()?),
            })
        }
        ColumnType::Blob => Some(CqlValue::Blob(bytes.to_vec())),
        ColumnType::Uuid | ColumnType::TimeUuid => {
            Some(CqlValue::Uuid(bytes.try_into().ok()?))
        }
        ColumnType::Timestamp | ColumnType::Time => Some(CqlValue::Instant(i64::from_be_bytes(
            bytes.try_into().ok()?,
        ))),
        ColumnType::Date => {
            let shifted = u32::from_be_bytes(bytes.try_into().ok()?);
            Some(CqlValue::Instant(
                i64::from(shifted).wrapping_sub(i64::from(i32::MAX) + 1),
            ))
        }
        ColumnType::Inet => match bytes.len() {
            4 => {
                let octets: [u8; 4] = bytes.try_into().ok()?;
                Some(CqlValue::Address(::std::net::IpAddr::from(octets)))
            }
            16 => {
                let octets: [u8; 16] = bytes.try_into().ok()?;
                Some(CqlValue::Address(::std::net::IpAddr::from(octets)))
            }
            _ => None,
        },
        ColumnType::List(element) | ColumnType::Set(element) => {
            let mut reader = Reader::new(bytes);
            let count = reader.int()?;
            let mut elements = Vec::new();
            for _ in 0..count.max(0) {
                let held = reader.bytes()?;
                elements.push(match held {
                    Some(held) => decode_value(&held, element)?,
                    None => CqlValue::Null,
                });
            }
            Some(CqlValue::Elements(elements))
        }
        ColumnType::Map(key_type, value_type) => {
            let mut reader = Reader::new(bytes);
            let count = reader.int()?;
            let mut entries = Vec::new();
            for _ in 0..count.max(0) {
                let key = reader.bytes()?;
                let value = reader.bytes()?;
                entries.push((
                    match key {
                        Some(key) => decode_value(&key, key_type)?,
                        None => CqlValue::Null,
                    },
                    match value {
                        Some(value) => decode_value(&value, value_type)?,
                        None => CqlValue::Null,
                    },
                ));
            }
            Some(CqlValue::Entries(entries))
        }
    }
}

/// The integer a `varint`'s two's-complement big-endian bytes name.
fn decode_varint(bytes: &[u8]) -> Option<i128> {
    if bytes.is_empty() || bytes.len() > 16 {
        return None;
    }
    let negative = bytes[0] & 0x80 != 0;
    let mut filled = [if negative { 0xFF } else { 0x00 }; 16];
    filled[16 - bytes.len()..].copy_from_slice(bytes);
    Some(i128::from_be_bytes(filled))
}

/// The body of an `ERROR` frame: the code and the message, plus what the code's own shape adds
/// — an `Unprepared` error names the id that is unknown.
#[must_use]
pub fn error_body(code: i32, message: &str, unprepared: Option<&[u8]>) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.int(code);
    writer.string(message);
    if let Some(id) = unprepared {
        writer.short_bytes(id);
    }
    writer.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value travels in the representation its column's type fixes, and a value the
    /// column holds none of travels as the protocol's null.
    #[test]
    fn a_value_is_encoded_as_its_columns_type() {
        let rows: &[(&str, CqlValue, ColumnType, Option<Vec<u8>>)] = &[
            (
                "text",
                CqlValue::Text("ab".to_string()),
                ColumnType::Text,
                Some(vec![0x61, 0x62]),
            ),
            (
                "int",
                CqlValue::Integer(5),
                ColumnType::Int,
                Some(vec![0, 0, 0, 5]),
            ),
            (
                "bigint",
                CqlValue::Integer(-1),
                ColumnType::BigInt,
                Some(vec![0xFF; 8]),
            ),
            (
                "smallint",
                CqlValue::Integer(258),
                ColumnType::SmallInt,
                Some(vec![1, 2]),
            ),
            (
                "varint",
                CqlValue::Integer(300),
                ColumnType::Varint,
                Some(vec![1, 44]),
            ),
            (
                "boolean",
                CqlValue::Bool(true),
                ColumnType::Boolean,
                Some(vec![1]),
            ),
            (
                "blob",
                CqlValue::Blob(vec![9, 9]),
                ColumnType::Blob,
                Some(vec![9, 9]),
            ),
            (
                "timestamp",
                CqlValue::Instant(1_000),
                ColumnType::Timestamp,
                Some(vec![0, 0, 0, 0, 0, 0, 3, 232]),
            ),
            ("a column with no value", CqlValue::Null, ColumnType::Text, None),
        ];
        for (case, value, declared, expected) in rows {
            let encoded = encode_value(value, declared);
            assert_eq!(
                encoded.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {encoded:?}"
            );
        }
    }

    /// RULE: a response frame carries the protocol version with the direction bit set, the
    /// stream of the request it answers, and the length of its own body.
    #[test]
    fn a_response_frame_answers_on_the_requests_stream() {
        let frame = response(42, opcode::READY, &[]);
        assert_eq!(
            frame,
            vec![RESPONSE_VERSION, 0, 0, 42, opcode::READY, 0, 0, 0, 0],
            "case \"an empty READY\": expected the nine-byte header alone, got {frame:?}"
        );
    }
}
