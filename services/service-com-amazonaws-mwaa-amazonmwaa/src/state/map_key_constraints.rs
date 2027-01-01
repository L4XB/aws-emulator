// SPDX-License-Identifier: CC0-1.0

//! What the KEYS of this model's MAP members have to satisfy.
//!
//! A map's key is the one constrained leaf of an input no walk ahead of a handler reports:
//! that walk reads a key as a path SEGMENT rather than as a value of its own
//! (`aws_smithy_schema_server::constraints::path`), and codegen attaches a collection member's
//! element constraints for its VALUES only, so neither the violations nor the member schema
//! can answer for a key. The declared set is therefore read off the MODEL and stated here, in
//! the form the tree's shared layer takes it in
//! (`::service_common::submitted_collections::StatedMapKeys`), which performs the check and
//! words the clause before any handler runs ([`crate::service::submitted_collections`]).
//!
//! The sets are stated per MEMBER PATH rather than per operation: a member an operation does
//! not declare a map of is never read for one, so this names the map members of the whole
//! model once and every operation that carries one is held to the same set.

use ::service_common::submitted_collections::StatedMapKeys;

/// `ConfigKey`, the key shape of `AirflowConfigurationOptions`: `@length(1, 64)` and the
/// expression below.
const CONFIG_KEY_MIN: i64 = 1;
/// See [`CONFIG_KEY_MIN`].
const CONFIG_KEY_MAX: i64 = 64;
/// See [`CONFIG_KEY_MIN`].
const CONFIG_KEY_PATTERN: &str = r"^[a-z]+([a-z0-9._]*[a-z0-9_]+)?$";

/// `TagKey`, the key shape of `TagMap`: `@length(1, 128)` and the expression below.
const TAG_KEY_MIN: i64 = 1;
/// See [`TAG_KEY_MIN`].
const TAG_KEY_MAX: i64 = 128;
/// See [`TAG_KEY_MIN`].
const TAG_KEY_PATTERN: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// `TeamNameString`, the key shape of `TeamMap`: `@length(3, 50)` and the expression below.
const TEAM_NAME_MIN: i64 = 3;
/// See [`TEAM_NAME_MIN`].
const TEAM_NAME_MAX: i64 = 50;
/// See [`TEAM_NAME_MIN`].
const TEAM_NAME_PATTERN: &str = r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$";

/// Every map member of this model, by the member path a clause about its keys is stated at
/// (lowerCamel, as a violation spells one), with the set the model declares for that member's
/// key shape.
///
/// Source: this service's Smithy model —
/// `smithy_query(query="shape", shape="ConfigKey,TagKey,TeamNameString,AirflowConfigurationOptions,TagMap,TeamMap,UpdateTeamsInput", model_path="services/service-com-amazonaws-mwaa-amazonmwaa/smithy-model/com-amazonaws-mwaa-amazonmwaa.json")`
/// reports the three key shapes' `@length` bounds and `@pattern`s, and the three map shapes
/// each member targets.
pub const MAP_KEYS: &[StatedMapKeys] = &[
    // `AirflowConfigurationOptions`, on a create and on an update.
    StatedMapKeys {
        member: "airflowConfigurationOptions",
        min_length: CONFIG_KEY_MIN,
        max_length: CONFIG_KEY_MAX,
        pattern: Some(CONFIG_KEY_PATTERN),
    },
    // `Tags`, on the create that seeds the map and on the tagging write — which measures them
    // in its HANDLER, once the ARN it is addressed by has resolved
    // ([`map_key_refusal`], [`crate::ops::tag_resource`]).
    StatedMapKeys {
        member: "tags",
        min_length: TAG_KEY_MIN,
        max_length: TAG_KEY_MAX,
        pattern: Some(TAG_KEY_PATTERN),
    },
    // `Teams`, the team map a create configures Apache Airflow multi-team support with.
    StatedMapKeys {
        member: "teams",
        min_length: TEAM_NAME_MIN,
        max_length: TEAM_NAME_MAX,
        pattern: Some(TEAM_NAME_PATTERN),
    },
    // ...and the same map on an UPDATE, which carries it as the teams the patch ADDS, inside
    // the structure that carries the pair of changes.
    StatedMapKeys {
        member: "teams.addOrUpdate",
        min_length: TEAM_NAME_MIN,
        max_length: TEAM_NAME_MAX,
        pattern: Some(TEAM_NAME_PATTERN),
    },
];

/// The shapes a member path above can name a member of beside an operation's own input: the
/// structure an update carries its team CHANGES in, which is what declares the `AddOrUpdate`
/// map the last entry of [`MAP_KEYS`] is about.
pub const DECLARING_SHAPES: &[&::aws_smithy_schema::Schema] =
    &[crate::ops::types::UPDATE_TEAMS_INPUT_SCHEMA];

/// The set [`MAP_KEYS`] states for the member `member`, or `None` for a member it states none
/// for.
fn stated_keys(member: &str) -> Option<&'static StatedMapKeys> {
    MAP_KEYS.iter().find(|keys| keys.member == member)
}

/// Why a write carrying `keys` at the map member `member` is refused, or `None` when every one
/// of them is inside the set the model declares for that member's key shape.
///
/// The WHOLE message, worded by the tree's shared clause and envelope over the expression this
/// service advertises — the same sentence the layer in front of the operations whose map keys
/// are measured from the request body states ([`crate::service::submitted_collections`]), so
/// one key set cannot be reported two ways. It is stated from a HANDLER for the tagging write,
/// whose environment is resolved before anything its map holds is measured.
#[must_use]
pub fn map_key_refusal<'k>(
    member: &str,
    keys: impl IntoIterator<Item = &'k str>,
) -> Option<String> {
    let stated = stated_keys(member)?;
    let outside = keys.into_iter().any(|key| !stated.admits(key));
    outside.then(|| {
        ::service_common::validation_message::map_key_refusal_quoting(
            stated.member,
            None,
            stated.min_length,
            stated.max_length,
            stated
                .pattern
                .map(crate::service::advertised_pattern)
                .as_deref(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a key is inside its member's stated set exactly where the key shape the MODEL
    /// declares for it admits the value — the bounds and the expression are that shape's.
    ///
    /// The rows differ along which member the key belongs to, which bound is tested (one short
    /// of the minimum, the minimum, the maximum, one past it) and which part of the expression
    /// a rejected key breaks. The CHECK is the shared layer's own
    /// (`::service_common::submitted_collections::StatedMapKeys::admits`, the one that runs in
    /// front of every operation), so what this pins is that the SET is the model's; the
    /// refusal it produces is asserted end to end in `tests/all/collection_value_clause.rs`.
    #[test]
    fn a_key_is_inside_its_members_stated_set_exactly_where_the_model_admits_it() {
        let longest_option = "a".repeat(CONFIG_KEY_MAX as usize);
        let overlong_option = "a".repeat(CONFIG_KEY_MAX as usize + 1);
        let longest_team = "t".repeat(TEAM_NAME_MAX as usize);
        let overlong_team = "t".repeat(TEAM_NAME_MAX as usize + 1);
        let rows: &[(&str, &str, &str, bool)] = &[
            // `ConfigKey`: lowercase, starting with a letter, never ending in a dot.
            (
                "a configuration option",
                "airflowConfigurationOptions",
                "core.dags_folder",
                true,
            ),
            (
                "one letter, the minimum",
                "airflowConfigurationOptions",
                "a",
                true,
            ),
            (
                "the maximum length",
                "airflowConfigurationOptions",
                &longest_option,
                true,
            ),
            (
                "past the maximum length",
                "airflowConfigurationOptions",
                &overlong_option,
                false,
            ),
            ("the empty key", "airflowConfigurationOptions", "", false),
            (
                "an upper-case letter",
                "airflowConfigurationOptions",
                "Core.dags",
                false,
            ),
            ("a leading digit", "airflowConfigurationOptions", "1core", false),
            ("a trailing dot", "airflowConfigurationOptions", "core.", false),
            // `TagKey`: a Unicode letter, number, separator or the punctuation listed.
            ("a tag key", "tags", "sim2real", true),
            ("a tag key with separators", "tags", "a b:c/d=e+f-g@h.i_j", true),
            ("a non-ASCII tag key", "tags", "cl\u{e9}", true),
            ("the empty tag key", "tags", "", false),
            ("a tag key outside the class", "tags", "key!", false),
            // `TeamNameString`: three characters at least, alphanumeric to start.
            ("a team name", "teams", "analytics-crew", true),
            ("three characters, the minimum", "teams", "abc", true),
            ("the maximum length", "teams", &longest_team, true),
            ("past the maximum length", "teams", &overlong_team, false),
            ("two characters", "teams", "ab", false),
            ("a leading hyphen", "teams", "-crew", false),
            ("a space", "teams", "data crew", false),
            // The same set, at the member an update carries the map at.
            ("an added team", "teams.addOrUpdate", "analytics-crew", true),
            ("an added two-character team", "teams.addOrUpdate", "ab", false),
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
