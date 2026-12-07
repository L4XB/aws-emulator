// SPDX-License-Identifier: CC0-1.0

//! The SIZE a `@length` refusal reports as the amount the request actually sent.
//!
//! A [`Violation`](::aws_smithy_schema_server::constraints::Violation) carries the
//! offending value only as the framework RENDERS it for a message — a collection as a count
//! of its items, a string as the string itself, and a string the renderer considers too long
//! to echo as a bounded prefix with the rest summarised. A size read back off that rendering
//! is therefore the size of the RENDERING, not of the value: it is right for a short string
//! and wrong for every value the renderer abbreviated, and it is unavailable altogether for a
//! `@sensitive` member, whose value a refusal never echoes.
//!
//! So the size is measured where it is a fact: on the value the request supplied. This walk
//! measures every length-bearing value of one input — a string in CHARACTERS (what `@length`
//! counts on a string), a blob in bytes, a list in elements and a map in entries — and keys
//! each by the dotted member path the framework's own constraint walk reports a violation of
//! that value under, so a refusal of a member can state the amount that member carried.
//!
//! The path SPELLING is not restated here: each segment comes from
//! [`::aws_smithy_schema_server::constraints::path`], the one place that owns how a member,
//! a list element and a map entry are named, which both the deserializer and the constraint
//! walk already name their paths through.
//!
//! One measurement is one entry per length-bearing value of the input the codec has ALREADY
//! built, so it grows only with a request the framework has already read and accepted, and it
//! is dropped with the answer to that request.

use std::collections::HashMap;

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::path;
use ::aws_smithy_types::{BigDecimal, BigInteger, DateTime, Document};

/// The amount the request sent at each length-bearing member of one input, keyed by the
/// dotted member path a violation of that member names it by.
#[derive(Debug, Default)]
pub struct SuppliedSizes {
    sizes: HashMap<String, usize>,
}

impl SuppliedSizes {
    /// Measure every length-bearing value `input` carries, driving it the way a codec does.
    pub fn of(input: &dyn SerializableStruct, schema: &Schema) -> Self {
        let mut walk = Walk::default();
        // The root input is a struct, and a serializer that cannot fail has nothing to
        // report: the walk only measures.
        let _ = walk.write_struct(schema, input);
        Self { sizes: walk.sizes }
    }

    /// The amount the request sent at `path`, or `None` when it sent no value there — an
    /// absent member, or a value this walk does not measure a length of.
    pub fn at(&self, path: &str) -> Option<usize> {
        self.sizes.get(path).copied()
    }
}

/// Where the walk currently is, so a value written inside a collection knows the segment it
/// is named by.
///
/// A struct frame is a SHIELD: the members of a struct written as a list element or a map
/// value report under their own names, so they are not elements of the collection that holds
/// the struct.
#[derive(Debug)]
enum Frame {
    /// A list: each element is named by its 1-based position.
    List { index: usize },
    /// A map: entries arrive as a key write followed by the value write, so the key is
    /// captured and names the value, and the keys counted are what the map holds.
    Map {
        expecting_key: bool,
        key: String,
        entries: usize,
    },
    /// Inside a struct's members.
    Struct,
}

/// The measuring walk: a [`ShapeSerializer`] that records sizes instead of producing output.
#[derive(Debug, Default)]
struct Walk {
    sizes: HashMap<String, usize>,
    /// Dotted path segments from the root to the value being written.
    path: Vec<String>,
    /// Open collection/struct frames, innermost last.
    frames: Vec<Frame>,
}

impl Walk {
    /// Record `size` at the path the walk currently stands on.
    fn record(&mut self, size: usize) {
        self.sizes.insert(path::join(&self.path), size);
    }

    /// The segment a child written directly inside the innermost collection is named by, or
    /// `None` when the write is not a collection's child (so it takes its member name).
    ///
    /// `terminal` is true when the child itself is the value being measured, and false when
    /// the walk is stepping INTO it to reach a value inside — which is the one thing that
    /// changes how a map entry is named, exactly as it does for a violation's path.
    fn child_segment(&mut self, terminal: bool) -> Option<String> {
        match self.frames.last_mut()? {
            Frame::List { index } => {
                *index += 1;
                Some(path::element(*index))
            }
            Frame::Map { key, .. } => {
                let key = key.clone();
                Some(if terminal {
                    key
                } else {
                    path::entry(&key)
                })
            }
            Frame::Struct => None,
        }
    }

    /// After a map entry's value is written, the next write is the following entry's key.
    fn end_child(&mut self) {
        if let Some(Frame::Map { expecting_key, .. }) = self.frames.last_mut() {
            *expecting_key = true;
        }
    }

    /// The segment a struct member is named by: its name in the casing a path states it in.
    fn member_segment(schema: &Schema) -> Option<String> {
        schema.member_name().map(path::member)
    }

    /// Run `body` at the path of a value written against `schema`, whether that value is a
    /// child of a collection (named by the collection) or a struct member (named by itself).
    fn at_value<R>(&mut self, schema: &Schema, terminal: bool, body: impl FnOnce(&mut Self) -> R) -> R {
        match self.child_segment(terminal) {
            Some(segment) => {
                self.path.push(segment);
                let out = body(self);
                self.path.pop();
                self.end_child();
                out
            }
            None => match Self::member_segment(schema) {
                Some(segment) => {
                    self.path.push(segment);
                    let out = body(self);
                    self.path.pop();
                    out
                }
                None => body(self),
            },
        }
    }

    /// One leaf: measured when it has a length `@length` would count, and in every case the
    /// collection it sits in is advanced past it.
    fn leaf(&mut self, schema: &Schema, size: Option<usize>) {
        self.at_value(schema, true, |this| {
            if let Some(size) = size {
                this.record(size);
            }
        });
    }
}

impl ShapeSerializer for Walk {
    fn write_struct(
        &mut self,
        schema: &Schema,
        value: &dyn SerializableStruct,
    ) -> Result<(), SerdeError> {
        self.at_value(schema, false, |this| {
            this.frames.push(Frame::Struct);
            let out = value.serialize_members(this);
            this.frames.pop();
            out
        })
    }

    fn write_list(
        &mut self,
        schema: &Schema,
        write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at_value(schema, false, |this| {
            this.frames.push(Frame::List { index: 0 });
            let out = write_elements(this);
            // What `@length` counts on a list: how many elements it holds.
            if let Some(Frame::List { index }) = this.frames.pop() {
                this.record(index);
            }
            out
        })
    }

    fn write_map(
        &mut self,
        schema: &Schema,
        write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at_value(schema, false, |this| {
            this.frames.push(Frame::Map {
                expecting_key: true,
                key: String::new(),
                entries: 0,
            });
            let out = write_entries(this);
            // What `@length` counts on a map: how many entries it holds.
            if let Some(Frame::Map { entries, .. }) = this.frames.pop() {
                this.record(entries);
            }
            out
        })
    }

    fn write_boolean(&mut self, schema: &Schema, _value: bool) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_byte(&mut self, schema: &Schema, _value: i8) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_short(&mut self, schema: &Schema, _value: i16) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_integer(&mut self, schema: &Schema, _value: i32) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_long(&mut self, schema: &Schema, _value: i64) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_float(&mut self, schema: &Schema, _value: f32) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_double(&mut self, schema: &Schema, _value: f64) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_big_integer(&mut self, schema: &Schema, _value: &BigInteger) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_big_decimal(&mut self, schema: &Schema, _value: &BigDecimal) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
        // A map's entry key arrives as a string written against the map member's schema,
        // before that entry's value: it names the value rather than being one.
        if let Some(Frame::Map {
            expecting_key,
            key,
            entries,
        }) = self.frames.last_mut()
        {
            if *expecting_key {
                *key = value.to_string();
                *expecting_key = false;
                *entries += 1;
                return Ok(());
            }
        }
        // What `@length` counts on a string: its characters, whatever they encode to.
        self.leaf(schema, Some(value.chars().count()));
        Ok(())
    }

    fn write_blob(&mut self, schema: &Schema, value: &[u8]) -> Result<(), SerdeError> {
        // What `@length` counts on a blob: its bytes.
        self.leaf(schema, Some(value.len()));
        Ok(())
    }

    fn write_timestamp(&mut self, schema: &Schema, _value: &DateTime) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_document(&mut self, schema: &Schema, _value: &Document) -> Result<(), SerdeError> {
        self.leaf(schema, None);
        Ok(())
    }

    fn write_null(&mut self, _schema: &Schema) -> Result<(), SerdeError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        DeleteMessageInput, SendEventInput, TagResourceInput, DELETE_MESSAGE_INPUT_SCHEMA,
        SEND_EVENT_INPUT_SCHEMA, TAG_RESOURCE_INPUT_SCHEMA,
    };

    /// A string member is measured in CHARACTERS, however many bytes those characters take,
    /// and at the path a violation of that member names it by.
    #[test]
    fn a_string_member_is_measured_in_characters() {
        // Rows differ in how wide the characters are, so the byte count and the character
        // count come apart: one-byte, two-byte and four-byte characters.
        for (case, reason, expected) in [
            ("ascii", "r".repeat(300), 300),
            ("two-byte characters", "é".repeat(260), 260),
            ("four-byte characters", "😀".repeat(100), 100),
            ("mixed widths", format!("{}{}", "r".repeat(250), "é".repeat(20)), 270),
        ] {
            let input = DeleteMessageInput {
                room_identifier: "arn:aws:ivschat:us-west-2:000000000000:room/abc".to_string(),
                id: "aaaaaaaaaaaa".to_string(),
                reason: Some(reason.clone()),
            };
            let measured = SuppliedSizes::of(&input, DELETE_MESSAGE_INPUT_SCHEMA);
            assert_eq!(
                measured.at("reason"),
                Some(expected),
                "case {case:?}: expected the character count of a {} byte value, got {:?}",
                reason.len(),
                measured.at("reason")
            );
        }
    }

    /// A map member is measured in entries, at the map's own path, and each entry's value at
    /// the path that names the entry's key.
    #[test]
    fn a_map_member_is_measured_in_entries_and_its_values_in_characters() {
        let attributes: std::collections::HashMap<String, String> = [
            ("one".to_string(), "é".repeat(5)),
            ("two".to_string(), "r".repeat(7)),
        ]
        .into_iter()
        .collect();
        let input = SendEventInput {
            room_identifier: "arn:aws:ivschat:us-west-2:000000000000:room/abc".to_string(),
            event_name: "event".to_string(),
            attributes: Some(attributes),
        };
        let measured = SuppliedSizes::of(&input, SEND_EVENT_INPUT_SCHEMA);
        assert_eq!(
            measured.at("attributes"),
            Some(2),
            "expected the entry count of the map, got {:?}",
            measured.at("attributes")
        );
        for (case, key, expected) in [("multi-byte value", "one", 5), ("ascii value", "two", 7)] {
            assert_eq!(
                measured.at(key),
                None,
                "case {case:?}: an entry's value is not measured at the bare key"
            );
            assert_eq!(
                measured.at(&format!("attributes.{key}")),
                Some(expected),
                "case {case:?}: expected the entry's own character count, got {:?}",
                measured.at(&format!("attributes.{key}"))
            );
        }
    }

    /// A member the request did not send has no measured size at all, so a refusal of it
    /// reports nothing measured rather than a size of zero.
    #[test]
    fn an_absent_member_is_not_measured() {
        let arn = "arn:aws:ivschat:us-west-2:000000000000:room/abc";
        let input = TagResourceInput {
            resource_arn: arn.to_string(),
            tags: std::collections::HashMap::new(),
        };
        let measured = SuppliedSizes::of(&input, TAG_RESOURCE_INPUT_SCHEMA);
        assert_eq!(
            measured.at("resourceArn"),
            Some(arn.chars().count()),
            "the member the request sent is measured, got {:?}",
            measured.at("resourceArn")
        );
        assert_eq!(
            measured.at("reason"),
            None,
            "a member this input does not even declare is not measured"
        );
    }
}
