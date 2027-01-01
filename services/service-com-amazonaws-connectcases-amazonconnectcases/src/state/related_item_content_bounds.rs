// SPDX-License-Identifier: CC0-1.0

//! Where a RELATED-ITEM write reaches the bound on a field value's text.
//!
//! A related item's `content` is a union, and one member of it — a `Custom` content —
//! carries field values of its own, written against the same domain field schema a case's
//! values are written against. Those values are therefore held to the same bound
//! ([`super::field_value_text`]), and this is where the content union is walked to find
//! them: a related-item write asks this module, and the bound itself stays in one place for
//! every path that writes a field value.

use super::*;

use crate::ops::types::FieldValue;

/// The modelled 400 a related-item write answers for a value its `content` writes against a
/// field whose text is longer than the service accepts, or `None` when it writes none.
///
/// Only a `Custom` content writes field values: the other contents of the union carry no
/// `FieldValue` at all, and an `Sla` configuration's `targetFieldValues` are the values the
/// tracked field is to REACH rather than values written onto the case, which the model
/// bounds at the union member they ride in.
pub fn related_item_content_value_refusal(
    content: &RelatedItemInputContent,
) -> Option<ValidationException> {
    let RelatedItemInputContent::Custom(custom) = content else {
        return None;
    };
    written_field_value_refusal(custom.fields.iter().map(|field: &FieldValue| &field.value))
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ops::types::{CommentContent, CustomInputContent};

    /// A custom content writing one string value of `length` characters.
    fn custom(length: usize) -> RelatedItemInputContent {
        RelatedItemInputContent::Custom(CustomInputContent {
            fields: vec![FieldValue {
                id: Some("a-field".to_string()),
                value: FieldValueUnion::stringValue("v".repeat(length)),
                name: None,
            }],
        })
    }

    /// RULE: a value a related item writes against a field is held to the bound the service
    /// accepts for the text of a written field value, and a content that writes no field
    /// value carries nothing to measure.
    #[test]
    fn the_text_a_related_item_writes_is_held_to_that_bound() {
        let rows: Vec<(&str, RelatedItemInputContent, bool)> = vec![
            (
                "one character under the bound",
                custom(MAX_FIELD_VALUE_TEXT_CHARS - 1),
                true,
            ),
            ("exactly at the bound", custom(MAX_FIELD_VALUE_TEXT_CHARS), true),
            (
                "one character over the bound",
                custom(MAX_FIELD_VALUE_TEXT_CHARS + 1),
                false,
            ),
            ("far over the bound", custom(4_000), false),
            (
                "a comment, which writes no field value",
                RelatedItemInputContent::Comment(CommentContent {
                    body: "b".repeat(4_000),
                    content_type: "Text/Plain".to_string(),
                }),
                true,
            ),
        ];
        for (case, content, admitted) in rows {
            let found = related_item_content_value_refusal(&content);
            assert_eq!(
                found.is_none(),
                admitted,
                "case {case:?}: expected admitted={admitted}, got {:?}",
                found.map(|refusal| refusal.message)
            );
        }
    }
}
