// SPDX-License-Identifier: CC0-1.0

//! What the KEYS of this service's request tag maps have to satisfy, and how a request that
//! carries one outside that set is refused.
//!
//! # The rule
//!
//! A tag key is held to the characters the model declares for it, and a request carrying one
//! outside them is refused with the modelled `ValidationException` (HTTP 400) before anything
//! is written — the refusal [`crate::state::tag_characters_exception`] words, which states the
//! characters a tag may carry and nothing from the request.
//!
//! # Why it is stated here rather than by the boundary's walk
//!
//! A map's KEY is the one constrained value the framework's constraint walk does not report:
//! that walk treats a key as a path SEGMENT rather than as a constrained leaf, and codegen
//! captures a map member's element constraints for its VALUES only
//! (`vendor/smithy-schema-server/src/constraints.rs`). So a key the model does not admit
//! reaches the handler, and without this rule the resource would be created carrying a tag
//! the real service refuses — after which every later call about that resource diverges too,
//! because a listing reports a resource the service never created.
//!
//! Nothing here re-implements the reading: the keys come from the shared collecting walk
//! ([`::service_common::validation::submitted_map_members`], which reads the BUILT input the
//! same way the validating walk does and owns every bound on what it visits), and the key is
//! held to the model's expression by the engine every other value of this tree is held to
//! one with ([`::service_common::unapplied_patterns::modelled_pattern_admits`]). The only
//! facts stated here are this model's own: which member carries a tag map, and the class its
//! key shape declares.
//!
//! # Who asks it
//!
//! Every operation of this service that takes one, because it is asked where this service
//! measures every request it refuses ahead of a handler
//! ([`super::refusal_for`]): `CreateProfile`, `CreateWorkload`, `CreateReviewTemplate`,
//! `ImportLens` and `TagResource` — the five whose input declares a `TagMap`
//! (`smithy_query(query="operation",
//! operation="CreateProfile,CreateWorkload,CreateReviewTemplate,ImportLens,TagResource")`) —
//! and any later one the model gives the same member.

use ::aws_smithy_schema::serde::SerializableStruct;
use ::aws_smithy_schema::Schema;
use ::service_common::unapplied_patterns::modelled_pattern_admits;
use ::service_common::validation::submitted_map_members;

/// The error SHAPE the layer that measures a request's TAGS names when it refuses one — the
/// shape every REST front door of this stack names
/// ([`::service_common::front_door::BAD_REQUEST_EXCEPTION`]), which this service's model
/// declares for no operation.
///
/// It is that LAYER's shape rather than one of this service's: the rule is the same for every
/// service it stands in front of, and the recorded refusal of this class names a shape the
/// model does not carry, exactly as that layer's missing-resource refusal does
/// ([`crate::state::TAGGING_NOT_FOUND_CODE`]). This service's own refusals keep naming the
/// `ValidationException` it declares.
pub(super) const TAG_REFUSAL_SHAPE: &str = ::service_common::front_door::BAD_REQUEST_EXCEPTION;

/// The characters a tag key may carry, as the model writes them
/// (`smithy_query(query="shape", shape="TagKey")` declares
/// `@pattern "^[\p{L}\p{N}\p{Z}_.:/=+@-]+$"` — the same class `Tag$key` declares for the
/// agent surface's tag STRUCTURES, whose keys the framework's walk does measure). The `+` is
/// what makes the empty key fail too, which is also that shape's `@length` minimum.
const TAG_KEY_PATTERN: &str = r"^[\p{L}\p{N}\p{Z}_.:/=+@-]+$";

/// How many member positions one request is walked over while its tag maps are read.
///
/// A constant, not a figure the request chooses. `TagMap` is `@length(min: 1, max: 50)`, so a
/// request carrying more entries than that is already refused by the walk before this rule is
/// asked; the ceiling sits well above that bound so every key of an admissible map is
/// reached, and past it the walk stops and a key it never reached is accepted exactly as it
/// was before this rule existed — the fail-safe direction.
const MAX_WALKED_POSITIONS: usize = 1_024;

/// The largest single value the reading keeps. Nothing here quotes a value — the refusal
/// carries no part of the request — so this is the modelled `@length` maximum of a tag value
/// (`smithy_query(query="shape", shape="TagValue")`) and no more.
const MAX_RENDERED_VALUE: usize = 256;

/// How this service refuses `input` when a tag map it carries holds a key outside the class
/// the model declares, or `None` when every key of every tag map is inside it — which is
/// every request this rule leaves to the handler.
///
/// `schema` is the operation's own input schema, so the maps read are the ones that
/// operation declares.
pub(super) fn unadmitted_tag_key_refusal(
    input: &dyn SerializableStruct,
    schema: &Schema,
) -> Option<super::WordedRefusal> {
    let carries_an_unadmitted_key = submitted_map_members(
        input,
        schema,
        // A tag map's values are strings, so no structure inside one is ever printed over
        // the members of a shape.
        &[],
        MAX_WALKED_POSITIONS,
        MAX_RENDERED_VALUE,
    )
    .iter()
    .filter(|map| carries_tags(&map.member))
    .flat_map(|map| map.keys.iter())
    .any(|key| !modelled_pattern_admits(TAG_KEY_PATTERN, key));
    carries_an_unadmitted_key.then(|| {
        super::WordedRefusal::named(TAG_REFUSAL_SHAPE, crate::state::tag_characters_exception())
    })
}

/// Whether the map at `member_path` is a TAG map of this model.
///
/// Every operation that takes one takes it in the member the model names
/// [`crate::state::TAGS_MEMBER`], and the walk spells a member path in lowerCamel
/// (`aws_smithy_schema_server::constraints::path::member`), which is the spelling compared
/// here. Only the LAST step is the member: no tag map of this model is declared on a nested
/// shape, and a map key may itself carry a `.`.
fn carries_tags(member_path: &str) -> bool {
    let member = member_path
        .rsplit_once('.')
        .map_or(member_path, |(_, last)| last);
    member == super::lower_camel(crate::state::TAGS_MEMBER)
}
