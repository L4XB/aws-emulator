// SPDX-License-Identifier: CC0-1.0

//! The WINDOW a bounded member declares, and the sentence a clause states one with.
//!
//! Two of this endpoint's backends state a `@range` or `@length` violation as the whole
//! interval the model declares — both bounds, as one inclusive window — rather than as the
//! single bound the value fell outside ([`super::pointer_form`], [`super::policy_form`]). A
//! violation carries only the bound that failed ([`ViolationKind::MaxValue`] holds the maximum
//! alone), so the window has to be read off the MODEL, and this module owns that reading and
//! the two sentences: one constraint cannot then be worded two ways, and a third family
//! stating the form needs no third copy of either.
//!
//! WHICH shapes a window is read from stays with each form: it hands [`Catalog::of`] the
//! generated schemas of the shapes ITS family's inputs reach, each said to be reported where
//! the framework's walk reports it ([`At`]).
//!
//! ENUMERATED rather than walked, which is why a form passes a list at all: codegen attaches a
//! member's own constraint traits to its member schema, but a member schema carries no link to
//! the schema of the shape it TARGETS (only a collection member's element traits travel with
//! it), so the closure of an input shape cannot be reached at runtime from that shape alone.

use std::collections::{HashMap, HashSet};

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::constraints::{self, LengthTrait, RangeTrait, ViolationKind};

use super::constraint_trait;

/// The `@range` and `@length` windows the model declares at one member.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Windows {
    pub(super) range: Option<RangeTrait>,
    pub(super) length: Option<LengthTrait>,
}

/// Where the framework's walk reports the bounded members of one shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum At {
    /// A member of an operation's own INPUT shape: the walk reports it under its own name,
    /// wherever a listed input declares it.
    Member,
    /// A member of a shape reached under ONE known path of an input (`description` for the
    /// wrapper a description update travels in): the walk reports it under
    /// `<path>.<member>`, and under that path alone — a member NAME two nested shapes
    /// declare with different bounds is then still told apart, where the name on its own
    /// could not be.
    Nested(&'static str),
}

/// Every bounded member of the shapes one family's inputs reach, under the path the
/// framework's walk reports a violation at it under.
///
/// Built once per family off the generated schemas, so a bound that changes in the model
/// changes here with it rather than being restated. A member a listed shape does not declare
/// is simply absent, and a clause for it states the single bound that failed — a smaller
/// statement than the whole window, never a wrong one.
#[derive(Debug, Default)]
pub(super) struct Catalog {
    /// Keyed by the whole path a [`At::Nested`] member is reported under.
    by_path: HashMap<String, Windows>,
    /// Keyed by the member's own name, for the [`At::Member`] shapes.
    by_member: HashMap<String, Windows>,
}

impl Catalog {
    /// The catalog of `shapes`, each paired with where its members are reported.
    ///
    /// A key two listed shapes declare with DIFFERENT windows is left out: the path cannot
    /// tell them apart, and the single bound that failed is the smaller statement.
    pub(super) fn of(shapes: &[(At, &'static Schema)]) -> Self {
        let mut by_path = Declaring::default();
        let mut by_member = Declaring::default();
        for (at, schema) in shapes {
            for member in schema.members() {
                let (Some(name), Some(traits)) = (member.member_name(), member.traits()) else {
                    continue;
                };
                let windows = Windows {
                    range: constraint_trait::<RangeTrait>(traits, &RangeTrait::TRAIT_ID).copied(),
                    length: constraint_trait::<LengthTrait>(traits, &LengthTrait::TRAIT_ID)
                        .copied(),
                };
                if windows.range.is_none() && windows.length.is_none() {
                    continue;
                }
                let member = constraints::path::member(name);
                match at {
                    At::Member => by_member.declare(member, windows),
                    At::Nested(path) => by_path.declare(format!("{path}.{member}"), windows),
                }
            }
        }
        Self {
            by_path: by_path.unambiguous(),
            by_member: by_member.unambiguous(),
        }
    }

    /// The window the model declares at the member a violation at `path` is about: the whole
    /// path when a nested shape declares it there, and otherwise the member's own name.
    pub(super) fn at(&self, path: &str) -> Option<&Windows> {
        self.by_path
            .get(path)
            .or_else(|| self.by_member.get(leaf_of(path)))
    }
}

/// The member's own name at the end of a dotted violation path.
fn leaf_of(path: &str) -> &str {
    path.rsplit_once('.').map_or(path, |(_, leaf)| leaf)
}

/// Every bounded member of `shapes` this catalog states no window for, under the path the
/// walk reports it at.
///
/// The check each form pins over its own shape list: a window is reachable for every bounded
/// member of that family, rather than only for the ones a suite happens to name, exactly
/// while this answers empty. A model change that re-used a member name with other bounds
/// fails the form's test instead of silently degrading that member's clause to the one bound
/// that failed.
#[cfg(test)]
pub(super) fn unlisted(shapes: &[(At, &'static Schema)], catalog: &Catalog) -> Vec<String> {
    let mut unlisted = Vec::new();
    for (at, schema) in shapes {
        for member in schema.members() {
            let (Some(name), Some(traits)) = (member.member_name(), member.traits()) else {
                continue;
            };
            let bounded = constraint_trait::<RangeTrait>(traits, &RangeTrait::TRAIT_ID).is_some()
                || constraint_trait::<LengthTrait>(traits, &LengthTrait::TRAIT_ID).is_some();
            if !bounded {
                continue;
            }
            let member = constraints::path::member(name);
            let path = match at {
                At::Member => member,
                At::Nested(prefix) => format!("{prefix}.{member}"),
            };
            if catalog.at(&path).is_none() {
                unlisted.push(path);
            }
        }
    }
    unlisted
}

/// One key space while it is being built: what each key declares, and the keys that declare
/// more than one window.
#[derive(Debug, Default)]
struct Declaring {
    declared: HashMap<String, Windows>,
    ambiguous: HashSet<String>,
}

impl Declaring {
    /// Record that `key` declares `windows`.
    fn declare(&mut self, key: String, windows: Windows) {
        match self.declared.get(&key) {
            Some(already) if *already != windows => {
                self.ambiguous.insert(key);
            }
            _ => {
                self.declared.insert(key, windows);
            }
        }
    }

    /// The keys that declare exactly one window.
    fn unambiguous(mut self) -> HashMap<String, Windows> {
        self.declared.retain(|key, _| !self.ambiguous.contains(key));
        self.declared
    }
}

/// The requirement a window form states for one violation at a member whose windows are
/// `windows`, or `None` for a class [`super`] has no wording for.
///
/// A `@range` or `@length` violation states the WINDOW the model declares — both bounds, as
/// one inclusive interval — when the model declares both; everything else is the requirement
/// every other backend of this endpoint states, so one service does not word the same
/// constraint two ways.
pub(super) fn requirement(
    path: &str,
    windows: Option<&Windows>,
    kind: &ViolationKind,
) -> Option<String> {
    match kind {
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) => {
            value_requirement(path, windows.and_then(|windows| windows.range), kind)
        }
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => {
            length_requirement(windows.and_then(|windows| windows.length), kind)
        }
        other => super::requirement_of(other),
    }
}

/// A `@range` violation as a window form states it: the declared interval when the model
/// bounds the member on both sides, and otherwise the one bound it declares.
///
/// Both bounds of the interval are stated as the model DECLARES them (rule 12), read off the
/// model at `path` — a window read off a compiled schema carries no record of the decimal.
///
/// The one-sided sentences drop the counted clause's `have value` infix, in the same phrase
/// family as the two-sided one the recordings fix (`Member must be between …, inclusive`
/// carries no such infix either) — which is how the other services of this tree that render
/// these forms word them too. That is why this one does not delegate to
/// [`super::requirement_of`] the way [`length_requirement`] does: the counted form's `@length`
/// sentences already read the way these forms state them, and its `@range` sentences do not.
fn value_requirement(path: &str, range: Option<RangeTrait>, kind: &ViolationKind) -> Option<String> {
    if let Some(RangeTrait {
        min: Some(min),
        max: Some(max),
    }) = range
    {
        let declared = super::range_bounds::member_range(path);
        return Some(format!(
            "Member must be between {} and {}, inclusive",
            super::range_bounds::stated_min(declared.as_ref(), min),
            super::range_bounds::stated_max(declared.as_ref(), max)
        ));
    }
    match kind {
        ViolationKind::MinValue(min) => {
            Some(format!("Member must be greater than or equal to {min}"))
        }
        ViolationKind::MaxValue(max) => Some(format!("Member must be less than or equal to {max}")),
        _ => None,
    }
}

/// A `@length` violation as a window form states it, on the same rule as
/// [`value_requirement`]: the declared interval, or the one bound the model declares.
fn length_requirement(length: Option<LengthTrait>, kind: &ViolationKind) -> Option<String> {
    if let Some(LengthTrait {
        min: Some(min),
        max: Some(max),
    }) = length
    {
        return Some(format!(
            "Member must have length between {min} and {max}, inclusive"
        ));
    }
    super::requirement_of(kind)
}

#[cfg(test)]
mod tests {
    //! The catalog's own rules, over windows declared here rather than off a model: which
    //! key a shape's members are reached under, and what an ambiguous one does. Each form's
    //! own catalog is pinned in that form's module.

    use super::*;

    /// A window of `length`'s bounds.
    fn length(min: Option<i64>, max: Option<i64>) -> Windows {
        Windows {
            range: None,
            length: Some(LengthTrait::new(min, max)),
        }
    }

    /// A nested shape's members are reached under their whole path and not by name, so one
    /// member name two nested shapes declare with different bounds still states each
    /// shape's own window where the path says which it is.
    #[test]
    fn a_nested_member_is_reached_under_its_whole_path() {
        let mut declaring = Declaring::default();
        declaring.declare("description.optionalValue".to_string(), length(Some(1), Some(4096)));
        declaring.declare("url.optionalValue".to_string(), length(Some(1), Some(2048)));
        let catalog = Catalog {
            by_path: declaring.unambiguous(),
            by_member: HashMap::new(),
        };
        for (case, path, expected) in [
            (
                "the description wrapper",
                "description.optionalValue",
                Some("Member must have length between 1 and 4096, inclusive"),
            ),
            (
                "the url wrapper",
                "url.optionalValue",
                Some("Member must have length between 1 and 2048, inclusive"),
            ),
            (
                "the same member name under no listed path",
                "settings.optionalValue",
                Some("Member must have length less than or equal to 7"),
            ),
        ] {
            let actual = requirement(path, catalog.at(path), &ViolationKind::MaxLength(7));
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A key two listed shapes declare with DIFFERENT windows states the bound that failed
    /// instead, while one they declare alike keeps its window.
    #[test]
    fn an_ambiguous_key_states_the_bound_that_failed() {
        let mut declaring = Declaring::default();
        declaring.declare("name".to_string(), length(Some(1), Some(48)));
        declaring.declare("name".to_string(), length(Some(1), Some(64)));
        declaring.declare("token".to_string(), length(Some(33), Some(256)));
        declaring.declare("token".to_string(), length(Some(33), Some(256)));
        let catalog = Catalog {
            by_path: HashMap::new(),
            by_member: declaring.unambiguous(),
        };
        for (case, path, expected) in [
            (
                "a name two shapes bound differently",
                "name",
                "Member must have length less than or equal to 48",
            ),
            (
                "a token two shapes bound alike",
                "token",
                "Member must have length between 33 and 256, inclusive",
            ),
        ] {
            let actual = requirement(path, catalog.at(path), &ViolationKind::MaxLength(48));
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// Every class but the two bounded ones states the sentence every backend of this
    /// endpoint states: only a bounded member's window is a window form's own.
    #[test]
    fn every_other_class_states_the_shared_requirement() {
        let catalog = Catalog::default();
        for (case, kind) in [
            (
                "an absent required member",
                ViolationKind::MissingRequiredMember,
            ),
            (
                "a @pattern violation",
                ViolationKind::Pattern("[a-z]+".to_string()),
            ),
            ("a repeated element", ViolationKind::UniqueItems),
        ] {
            let actual = requirement("name", catalog.at("name"), &kind);
            let shared = super::super::requirement_of(&kind);
            assert_eq!(
                actual, shared,
                "case {case:?}: expected the shared requirement {shared:?}, got {actual:?}"
            );
        }
    }
}
