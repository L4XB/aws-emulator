// SPDX-License-Identifier: CC0-1.0

//! What the KEYS of this model's MAP members have to satisfy — the one modelled constraint
//! class the validating walk in front of a handler never reports.
//!
//! The framework's walk reads a map's key as a path SEGMENT rather than as a constrained leaf,
//! and codegen attaches a collection member's element constraints for its VALUES only, so
//! neither the violations nor the member schema can answer for a key: a key outside the bounds
//! its key shape declares would otherwise reach a handler unrefused and be written to the
//! store. The declared set is therefore read off this service's MODEL and stated here as data
//! ([`MAP_KEYS`]), and applied in the same layer every other constraint refusal of this
//! service is stated in ([`super::InModelledEnvelope`]) — so a clause about a key is counted
//! in the SAME envelope as every clause the walk itself found, which is how one request's
//! violations are counted together, and the refusal is answered before any handler looks a
//! resource up.
//!
//! The sets are stated per MEMBER PATH rather than per operation: a member an operation does
//! not declare a map at is never read for one ([`refused_keys`] asks the operation's own input
//! schema), so this names the map members of the whole model once and every operation carrying
//! one is held to the same set.
//!
//! Nothing of the WORDING is this module's. The clause, its bracketed requirement list and the
//! sentence for each requirement are the shared ones
//! (`service_common::validation_message::map_key_clause_quoting`, over the framework's own
//! requirement sentences), the expression is rendered the one way this service renders one
//! ([`super::published_pattern`]), and the envelope that counts the clauses is the framework's
//! ([`super::stated_with`]). The clause states NO value: a map has no scalar rendering this
//! service would quote, and two of these maps are marked `@sensitive` by the model.

use ::aws_smithy_schema::Schema;
use ::service_common::submitted_collections::{submitted_map_keys_at, StatedMapKeys};
use ::service_common::validation_message::{declares_map_member, map_key_clause_quoting};
use aws_smithy_runtime_api::http::Request as RtRequest;

/// `TagKey`, the key shape of `TagsMap`: `@length(1, 128)` and no `@pattern` at all.
const TAG_KEY_MIN: i64 = 1;
/// See [`TAG_KEY_MIN`].
const TAG_KEY_MAX: i64 = 128;

/// `AttributeName`, the key shape of `MetaData`: a `@length` with no declared minimum — so the
/// smallest length a Smithy `@length` can bound — a maximum of 128, and the expression below.
const ATTRIBUTE_NAME_MIN: i64 = 0;
/// See [`ATTRIBUTE_NAME_MIN`].
const ATTRIBUTE_NAME_MAX: i64 = 128;
/// See [`ATTRIBUTE_NAME_MIN`]. As the MODEL writes it, which for this shape is unanchored.
const ATTRIBUTE_NAME_PATTERN: &str = r"[a-zA-Z0-9_.,@/:#-]+";

/// `CustomProtocolDetailKey`, the key shape of `CustomProtocolDetail`: `@length(1, 256)` and
/// the expression below.
const CUSTOM_PROTOCOL_DETAIL_KEY_MIN: i64 = 1;
/// See [`CUSTOM_PROTOCOL_DETAIL_KEY_MIN`].
const CUSTOM_PROTOCOL_DETAIL_KEY_MAX: i64 = 256;
/// See [`CUSTOM_PROTOCOL_DETAIL_KEY_MIN`].
const CUSTOM_PROTOCOL_DETAIL_KEY_PATTERN: &str = r"^[a-zA-Z0-9 _.-]+$";

/// Every MAP member an operation of this model declares on its input, by the member path a
/// clause about its keys is stated at (lowerCamel, as a violation spells one), with the set
/// the model declares for that member's KEY shape.
///
/// Source: this service's Smithy model —
/// `smithy_query(query="shape",shape="CustomProtocolDetail,TagsMap,MetaData",
/// model_path="services/service-com-amazonaws-iotmanagedintegrations-iotmanagedintegrations/smithy-model/com-amazonaws-iotmanagedintegrations-iotmanagedintegrations.json")`
/// reports each map's key target with that shape's `@length` bounds and `@pattern`.
pub(super) const MAP_KEYS: &[StatedMapKeys] = &[
    // `CustomProtocolDetail`, the protocol details a device discovery of a custom type
    // carries.
    StatedMapKeys {
        member: "customProtocolDetail",
        min_length: CUSTOM_PROTOCOL_DETAIL_KEY_MIN,
        max_length: CUSTOM_PROTOCOL_DETAIL_KEY_MAX,
        pattern: Some(CUSTOM_PROTOCOL_DETAIL_KEY_PATTERN),
    },
    // `MetaData`, the attributes a managed thing is created and updated with.
    StatedMapKeys {
        member: "metaData",
        min_length: ATTRIBUTE_NAME_MIN,
        max_length: ATTRIBUTE_NAME_MAX,
        pattern: Some(ATTRIBUTE_NAME_PATTERN),
    },
    // `TagsMap`, which every create of this service that takes tags carries, as does the
    // tagging surface.
    StatedMapKeys {
        member: "tags",
        min_length: TAG_KEY_MIN,
        max_length: TAG_KEY_MAX,
        pattern: None,
    },
];

/// The clauses the KEYS of `req`'s maps earn against the sets [`MAP_KEYS`] states, for the
/// operation whose input is `input_schema` — empty for a request whose every key is admitted,
/// and empty for an operation that declares no map member at all.
///
/// ONE clause per offending map member, whichever of its keys broke whichever constraint: the
/// clause names the member and the whole set a key of it has to satisfy, so a map with two bad
/// keys is one violation rather than one per key, and a caller is told the same requirement
/// however many keys it sent.
///
/// Both halves of the reading are bounded by the MODEL rather than by the request: the body is
/// read once per key-constrained map member the operation's own input declares (at most two,
/// and only for an operation that declares one), each read parses the one member it is about
/// and skips every other without building it
/// (`service_common::submitted_collections::submitted_map_keys_at`), and the keys a read
/// returns are already inside the walk's own bound on what a body may carry.
///
/// `quote_pattern` renders the `@pattern` the clause quotes the way this service renders one
/// everywhere else; the CHECK uses the model's expression as written
/// (`StatedMapKeys::admits`), so nothing here changes which keys this service accepts.
// Never inlined: every wrapped operation of this service reaches this walk, so one compiled
// copy serves them all rather than one copy per operation in the wrapper's future.
#[inline(never)]
pub(super) fn refused_keys(
    input_schema: &'static Schema,
    req: &RtRequest,
    quote_pattern: impl Fn(&str) -> String,
) -> Vec<String> {
    let body = req.body().bytes().unwrap_or_default();
    if body.is_empty() {
        return Vec::new();
    }
    MAP_KEYS
        .iter()
        .filter(|keys| declares_map_member(&[input_schema], keys.member))
        .filter_map(|keys| {
            let submitted = submitted_map_keys_at(body, &[keys.member])?;
            if submitted.iter().all(|key| keys.admits(key)) {
                return None;
            }
            Some(map_key_clause_quoting(
                keys.member,
                None,
                keys.min_length,
                keys.max_length,
                keys.pattern.map(&quote_pattern).as_deref(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key is inside its member's stated set exactly where the key shape the MODEL
    /// declares for that member admits the value — the bounds and the expression are that
    /// shape's, and a shape that declares no expression admits every character.
    ///
    /// The rows differ along which member the key belongs to, which bound is tested (one short
    /// of the minimum, the minimum, the maximum, one past it) and which part of the expression
    /// a rejected key breaks. The CHECK is the shared layer's own
    /// (`service_common::submitted_collections::StatedMapKeys::admits`, the one that really
    /// runs in front of every operation), so what this pins is that the SET is the model's;
    /// the refusal it produces is asserted end to end in
    /// `tests/all/map_entry_constraint_clauses.rs`.
    #[test]
    fn a_key_is_inside_its_members_stated_set_exactly_where_the_model_admits_it() {
        let longest_detail_key = "k".repeat(CUSTOM_PROTOCOL_DETAIL_KEY_MAX as usize);
        let overlong_detail_key = "k".repeat(CUSTOM_PROTOCOL_DETAIL_KEY_MAX as usize + 1);
        let longest_tag_key = "t".repeat(TAG_KEY_MAX as usize);
        let overlong_tag_key = "t".repeat(TAG_KEY_MAX as usize + 1);
        let longest_attribute = "a".repeat(ATTRIBUTE_NAME_MAX as usize);
        let overlong_attribute = "a".repeat(ATTRIBUTE_NAME_MAX as usize + 1);
        let rows: &[(&str, &str, &str, bool)] = &[
            // `CustomProtocolDetailKey`: letters, digits, space, underscore, dot, hyphen.
            ("the documented key", "customProtocolDetail", "Name", true),
            ("a space and a dot", "customProtocolDetail", "zwave home.1", true),
            ("one character, the minimum", "customProtocolDetail", "n", true),
            ("the maximum length", "customProtocolDetail", &longest_detail_key, true),
            ("past the maximum length", "customProtocolDetail", &overlong_detail_key, false),
            ("the empty key", "customProtocolDetail", "", false),
            ("a colon, outside the class", "customProtocolDetail", "Name:1", false),
            ("a brace, outside the class", "customProtocolDetail", "{Name}", false),
            // `AttributeName`: no declared minimum, so the empty key is admitted by the
            // bounds; the expression is a SEARCH, as a Smithy `@pattern` states.
            ("an attribute name", "metaData", "ParentControllerId", true),
            ("the punctuation the class admits", "metaData", "a.b,c@d/e:f#g-h", true),
            ("the maximum length", "metaData", &longest_attribute, true),
            ("past the maximum length", "metaData", &overlong_attribute, false),
            ("no admitted character at all", "metaData", "!!", false),
            // `TagKey`: bounds alone, so every character is admitted.
            ("a tag key", "tags", "env", true),
            ("a tag key outside no class", "tags", "a b:c/d=e+f-g@h.i_j", true),
            ("the maximum length", "tags", &longest_tag_key, true),
            ("past the maximum length", "tags", &overlong_tag_key, false),
            ("the empty tag key", "tags", "", false),
        ];
        for (case, member, key, admitted) in rows {
            let stated = MAP_KEYS
                .iter()
                .find(|keys| keys.member == *member)
                .unwrap_or_else(|| panic!("case {case:?}: {member:?} must state a key set"));
            let inside = stated.admits(key);
            assert_eq!(
                inside, *admitted,
                "case {case:?}: expected {key:?} inside {member:?}'s set = {admitted}, got \
                 {inside}"
            );
        }
    }
}
