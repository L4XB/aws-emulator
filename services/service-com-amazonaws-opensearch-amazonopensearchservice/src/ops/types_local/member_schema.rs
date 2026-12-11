// SPDX-License-Identifier: CC0-1.0

//! Writing ONE member of an answer, looked up on the generated schema.
//!
//! Every hand-written record in this directory writes its members against the member
//! schema the generated `*_SCHEMA` static already carries, looked up by the member name
//! the model gives it — so no wire name, no shape id and no member order lives in this
//! crate a second time, and a model refresh keeps being the one place they come from.
//!
//! The helpers split in two: a member the record reports only when it HOLDS a value
//! (`write_*`), which is what the derive does for an optional member, and a member this
//! service reports WHATEVER the record holds (`write_*_or_null`) — the value where
//! there is one, an explicit null where there is none. The second kind is the whole
//! reason these records are written by hand: `#[smithy_macros::smithy(shape = ...)]`
//! writes an optional member only where it holds a value, so "present and null" cannot
//! be expressed through the derive.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::Schema;

/// The member named `name` of `shape`, read off the generated schema so no module here
/// holds a second copy of a wire name.
///
/// `shape_name` names the shape in the failure, which is reachable only if a model
/// refresh dropped a member one of these answers reports through.
pub fn member(
    shape: &'static Schema,
    shape_name: &str,
    name: &str,
) -> Result<&'static Schema, SerdeError> {
    shape
        .members()
        .iter()
        .copied()
        .find(|member| member.member_name() == Some(name))
        .ok_or_else(|| SerdeError::custom(format!("{shape_name} declares no member '{name}'")))
}

/// Write a string member where the record holds a value for it.
pub fn write_text(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<String>,
) -> Result<(), SerdeError> {
    if let Some(value) = held {
        s.write_string(member, value.as_str())?;
    }
    Ok(())
}

/// The same for a timestamp member.
pub fn write_instant(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<::aws_smithy_types::DateTime>,
) -> Result<(), SerdeError> {
    if let Some(value) = held {
        s.write_timestamp(member, value)?;
    }
    Ok(())
}

/// The same for a boolean member.
pub fn write_flag(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: Option<bool>,
) -> Result<(), SerdeError> {
    if let Some(value) = held {
        s.write_boolean(member, value)?;
    }
    Ok(())
}

/// The same for a member targeting a structure.
pub fn write_record<T: SerializableStruct>(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<T>,
) -> Result<(), SerdeError> {
    if let Some(value) = held {
        s.write_struct(member, value)?;
    }
    Ok(())
}

/// The same for a member targeting a list of strings.
pub fn write_texts(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<Vec<String>>,
) -> Result<(), SerdeError> {
    if let Some(values) = held {
        write_text_list(s, member, values)?;
    }
    Ok(())
}

/// A member targeting a list of strings, written WHATEVER the record holds: the list
/// where there is one, an explicit null where there is none.
pub fn write_texts_or_null(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<Vec<String>>,
) -> Result<(), SerdeError> {
    match held {
        Some(values) => write_text_list(s, member, values),
        None => s.write_null(member),
    }
}

/// A string member written WHATEVER the record holds, on the same terms.
pub fn write_text_or_null(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<String>,
) -> Result<(), SerdeError> {
    match held {
        Some(value) => s.write_string(member, value.as_str()),
        None => s.write_null(member),
    }
}

/// A member targeting a structure, written WHATEVER the record holds, on the same
/// terms.
pub fn write_record_or_null<T: SerializableStruct>(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    held: &Option<T>,
) -> Result<(), SerdeError> {
    match held {
        Some(value) => s.write_struct(member, value),
        None => s.write_null(member),
    }
}

/// The elements of a list of strings, written as the derive writes them: against the
/// list member's own schema.
fn write_text_list(
    s: &mut dyn ShapeSerializer,
    member: &Schema,
    values: &[String],
) -> Result<(), SerdeError> {
    s.write_list(member, &|elements| {
        for value in values {
            elements.write_string(member, value.as_str())?;
        }
        Ok(())
    })
}
