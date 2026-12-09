// SPDX-License-Identifier: CC0-1.0

//! The `Value` shape, written out rather than expanded from the model for the one
//! thing its `interpretedValue` needs that the generated codec cannot express.
//!
//! `Value$interpretedValue` is "the value that Amazon Lex V2 determines for the
//! slot, given the user input. The actual value depends on the setting of the
//! value selection strategy for the bot. You can choose to use the value entered
//! by the user, or you can have Amazon Lex V2 choose the first value in the
//! `resolvedValues` list"
//! (`smithy_query(query="doc", shape="Value", member="interpretedValue")`), and
//! the model marks it `@required`. A value this service DETERMINES always carries
//! it — the single reading of what was said, or the first of the candidates it
//! answers in `resolvedValues` (`crate::state::built_in_slot_types`) — but a value
//! a CALLER writes into a session (`PutSession`, a dialog code hook's reply) may
//! arrive without it, and such a value is read and held as it stands rather than
//! refused on a member nothing downstream of it needs. The macro refuses a
//! `@required` member declared `Option<T>`, so a shape that can hold that value at
//! all is written out here.
//!
//! Everything else mirrors what `#[smithy_macros::smithy(shape = "…#Value")]`
//! emits: one member schema per modelled member (index = position in the model's
//! member list) with that member's constraint traits — `originalValue` and
//! `interpretedValue` both target `NonEmptyString` (len 1..) — the shape's own
//! `SCHEMA`, and the `SerializableStruct` / `DeserializableStruct` pair the codecs
//! drive. The one member a reader may now find absent is read as the `None` it is,
//! so the shape round-trips through its own wire form.
//!
//! Because the member list and the member indices below are written out, they are
//! the one thing here a model refresh does not carry: if
//! `com.amazonaws.lexruntimev2#Value` ever gains or reorders a member in
//! `smithy-model/com-amazonaws-lexruntimev2-awsdeepsenseruntimeserviceapi2-0.json`,
//! this module is where it has to be added, or that member never reaches the wire.

/// This service's Smithy namespace, which every shape id below sits in.
const NAMESPACE: &str = "com.amazonaws.lexruntimev2";

/// `originalValue` is the model's first member of `Value`.
const MEMBER_INDEX_ORIGINAL_VALUE: usize = 0;
/// See [`MEMBER_INDEX_ORIGINAL_VALUE`].
const MEMBER_INDEX_INTERPRETED_VALUE: usize = 1;
/// See [`MEMBER_INDEX_ORIGINAL_VALUE`].
const MEMBER_INDEX_RESOLVED_VALUES: usize = 2;

/// `Value$originalValue` and `Value$interpretedValue` both target
/// `NonEmptyString` (len 1..), the one constraint this shape's members carry.
static M_NON_EMPTY_TRAITS: std::sync::LazyLock<::aws_smithy_schema::TraitMap> =
    std::sync::LazyLock::new(|| {
        let mut traits = ::aws_smithy_schema::TraitMap::new();
        traits.insert(Box::new(
            ::aws_smithy_schema_server::constraints::LengthTrait::new(Some(1), None),
        ));
        traits
    });

/// "Information about the value provided for a slot and Amazon Lex V2's
/// interpretation" (`com.amazonaws.lexruntimev2#Value`).
#[derive(Debug, Clone, Default)]
pub struct Value {
    pub original_value: Option<String>,
    /// The value Amazon Lex V2 DETERMINED for the slot: the single reading of what
    /// was said, or the first of the candidates in `resolved_values`. `None` is a
    /// value a CALLER wrote without it (see this module's own documentation).
    pub interpreted_value: Option<String>,
    pub resolved_values: Option<Vec<String>>,
}

impl Value {
    /// `Value$originalValue`.
    pub const M_ORIGINAL_VALUE: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.lexruntimev2#Value$originalValue",
                NAMESPACE,
                "originalValue",
            ),
            ::aws_smithy_schema::ShapeType::String,
            "originalValue",
            MEMBER_INDEX_ORIGINAL_VALUE,
        )
        .with_traits(&M_NON_EMPTY_TRAITS);

    /// `Value$interpretedValue`.
    pub const M_INTERPRETED_VALUE: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.lexruntimev2#Value$interpretedValue",
                NAMESPACE,
                "interpretedValue",
            ),
            ::aws_smithy_schema::ShapeType::String,
            "interpretedValue",
            MEMBER_INDEX_INTERPRETED_VALUE,
        )
        .with_traits(&M_NON_EMPTY_TRAITS);

    /// `Value$resolvedValues`, the `StringList`.
    pub const M_RESOLVED_VALUES: ::aws_smithy_schema::Schema =
        ::aws_smithy_schema::Schema::new_member(
            ::aws_smithy_schema::ShapeId::from_static(
                "com.amazonaws.lexruntimev2#Value$resolvedValues",
                NAMESPACE,
                "resolvedValues",
            ),
            ::aws_smithy_schema::ShapeType::List,
            "resolvedValues",
            MEMBER_INDEX_RESOLVED_VALUES,
        );

    /// The shape's own schema, members in the order the model declares them.
    pub const SCHEMA: ::aws_smithy_schema::Schema = ::aws_smithy_schema::Schema::new_struct(
        ::aws_smithy_schema::ShapeId::from_static(
            "com.amazonaws.lexruntimev2#Value",
            NAMESPACE,
            "Value",
        ),
        ::aws_smithy_schema::ShapeType::Structure,
        &[
            &Self::M_ORIGINAL_VALUE,
            &Self::M_INTERPRETED_VALUE,
            &Self::M_RESOLVED_VALUES,
        ],
    );
}

impl ::aws_smithy_schema::serde::SerializableStruct for Value {
    fn serialize_members(
        &self,
        serializer: &mut dyn ::aws_smithy_schema::serde::ShapeSerializer,
    ) -> ::std::result::Result<(), ::aws_smithy_schema::serde::SerdeError> {
        if let Some(original_value) = self.original_value.as_ref() {
            serializer.write_string(&Self::M_ORIGINAL_VALUE, original_value.as_str())?;
        }
        // The member a value carries wherever this service determined one; a
        // caller's own value is written back as it was sent.
        if let Some(interpreted_value) = self.interpreted_value.as_ref() {
            serializer.write_string(&Self::M_INTERPRETED_VALUE, interpreted_value.as_str())?;
        }
        if let Some(resolved_values) = self.resolved_values.as_ref() {
            serializer.write_list(&Self::M_RESOLVED_VALUES, &|elements| {
                for resolved in resolved_values.iter() {
                    elements.write_string(&Self::M_RESOLVED_VALUES, resolved.as_str())?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }
}

impl ::aws_smithy_schema_server::DeserializableStruct for Value {
    fn deserialize(
        deserializer: &mut dyn ::aws_smithy_schema::serde::ShapeDeserializer,
    ) -> ::std::result::Result<Self, ::aws_smithy_schema::serde::SerdeError> {
        let mut original_value: Option<String> = None;
        let mut interpreted_value: Option<String> = None;
        let mut resolved_values: Option<Vec<String>> = None;

        deserializer.read_struct(&Self::SCHEMA, &mut |member, reader| {
            match member.member_index() {
                Some(MEMBER_INDEX_ORIGINAL_VALUE) => {
                    original_value = Some(reader.read_string(member).map_err(|e| {
                        ::aws_smithy_schema_server::within_member(e, "originalValue")
                    })?);
                }
                Some(MEMBER_INDEX_INTERPRETED_VALUE) => {
                    interpreted_value = Some(reader.read_string(member).map_err(|e| {
                        ::aws_smithy_schema_server::within_member(e, "interpretedValue")
                    })?);
                }
                Some(MEMBER_INDEX_RESOLVED_VALUES) => {
                    let mut read: Vec<String> = Vec::new();
                    reader
                        .read_list(member, &mut |element| {
                            read.push(element.read_string(member)?);
                            Ok(())
                        })
                        .map_err(|e| {
                            ::aws_smithy_schema_server::within_member(e, "resolvedValues")
                        })?;
                    resolved_values = Some(read);
                }
                _ => {}
            }
            Ok(())
        })?;

        Ok(Self {
            original_value,
            interpreted_value,
            resolved_values,
        })
    }
}
