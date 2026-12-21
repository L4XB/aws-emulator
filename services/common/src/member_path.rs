// SPDX-License-Identifier: CC0-1.0

//! The member path a boundary refusal NAMES: the model's own traversal from an operation's
//! input to the offending member.
//!
//! THE RULE: the path a refusal states is that traversal spelled out — one segment per
//! structure AND per union member name, and a collection step for each element the
//! traversal passed through — so every segment of it is a member the request's shape
//! really has, and a client can map the path back onto its own payload.
//!
//! WHY THIS MODULE EXISTS: the two layers that build a path do not build it alike. The
//! validating walk descends into a value it already read and names every member it
//! passes, union members included. An ABSENT required member, though, is found while the
//! request is being READ, and the path is assembled as that failure travels back out, each
//! enclosing member prepending itself — and a union prepends nothing, because the read of
//! a union's one variant is not entered through a member of its own
//! (`vendor/smithy-macros`, read-only from here). A required member absent under a union
//! variant is therefore reported at a path that descends from a union straight into what
//! the variant targets: a path the request's shape does not have.
//!
//! What this module does about it is READ the reported path back against the model: every
//! segment of it is matched against the shape graph from an operation's input inwards, and
//! a union crossed without a segment of its own contributes the variant that makes the
//! REST of the path resolve. A path that already resolves is returned unchanged, and so is
//! one that the model reads more than one way — the model is what decides, never the
//! request. A path that crosses no union is therefore never rewritten: it is always a
//! reading of itself.
//!
//! Nothing here is keyed to a service, an operation, a member or a submitted value: the
//! rule is stated against whichever model a caller builds [`ModelledPaths`] from, so it
//! holds for every refusal of every operation of it, at whatever depth and through whatever
//! shapes the traversal ran. It lives here rather than in one service crate because every
//! service whose model nests a `@required` member under a union states the same rule.
//!
//! The traversal is also what a refusal has to read a MEMBER's own declaration off — the
//! `@range` bounds a clause states as the model declares them, for one — so the same reading
//! answers [`ModelledPaths::declared_trait`]: the trait node the model declares at the member
//! a reported path names, on the member itself or on the shape it targets. One traversal, one
//! parse of the shape map, and one rule about an ambiguous path for both answers.

use aws_smithy_schema_server::constraints::path;
use serde_json::{Map, Value};

/// How many union variants one reading may cross without a segment of its own. A path
/// crosses one per union between the input and the offending member; the budget only stops
/// a self-referential union from being descended forever.
const MAX_VARIANTS_CROSSED: usize = 8;

/// How many readings of one path are collected before it is left alone. A path the model
/// reads two ways is already ambiguous, so nothing past the second decides anything.
const MAX_READINGS: usize = 4;

/// One reading of a reported member path: the traversal the model admits for it, and the
/// MEMBER NODE that traversal ends at (`None` only for a reading that ends where it started,
/// which no reported path does).
#[derive(Debug)]
struct Reading<'graph> {
    /// The path as the model traverses it, which is what [`ModelledPaths::modelled`] answers.
    path: String,
    /// The member the path ends at, as the model declares it — the node a member's own
    /// traits are read off.
    member: Option<&'graph Value>,
}

/// One Smithy model's shape graph, as the paths of its operations' inputs are read against
/// it.
///
/// Built once per service from the model text (a compile-time constant, so the answer
/// cannot change while the process runs) and asked per refusal.
#[derive(Debug, Clone, Default)]
pub struct ModelledPaths {
    /// Every shape of the model, by shape id.
    shapes: Map<String, Value>,
    /// The shapes this model's operations read a request INTO — where every member path of
    /// a refusal starts. Which operation was called is not known at every refusal seam, so a
    /// path is read against all of them and only a reading they AGREE on is used.
    inputs: Vec<String>,
}

impl ModelledPaths {
    /// The shape graph `model_json` declares.
    ///
    /// A model that cannot be read leaves every path alone, which keeps the framework's own
    /// spelling — the fail-safe direction, since that spelling is what a refusal states
    /// without this seam at all.
    #[must_use]
    pub fn from_model(model_json: &str) -> Self {
        let model: Value = serde_json::from_str(model_json).unwrap_or(Value::Null);
        let Some(shapes) = model.get("shapes").and_then(Value::as_object) else {
            return Self::default();
        };
        let mut inputs: Vec<String> = shapes
            .values()
            .filter(|shape| shape.get("type").and_then(Value::as_str) == Some("operation"))
            .filter_map(|operation| target_of(operation.get("input")))
            .map(str::to_string)
            .collect();
        inputs.sort();
        inputs.dedup();
        Self {
            shapes: shapes.clone(),
            inputs,
        }
    }

    /// `reported` as the model traverses it: the one reading of it the shape graph admits,
    /// or `reported` itself when the graph admits none or several.
    #[must_use]
    pub fn modelled(&self, reported: &str) -> String {
        // One reading per distinct traversal, so a single entry IS the one reading the graph
        // admits.
        match self.readings(reported).as_slice() {
            [only] => only.path.clone(),
            _ => reported.to_string(),
        }
    }

    /// The trait `trait_id` names, as the model declares it at the member `reported` names:
    /// the one on that member, else the one on the shape it targets.
    ///
    /// `None` when the graph places no such member, places several whose declarations
    /// disagree, or places one that declares the trait nowhere — the same rule
    /// [`Self::modelled`] follows, so a path the model reads two ways decides nothing here
    /// either.
    #[must_use]
    pub fn declared_trait(&self, reported: &str, trait_id: &str) -> Option<&Value> {
        let readings = self.readings(reported);
        let mut declared = readings
            .iter()
            .map(|reading| reading.member.and_then(|member| self.at(member, trait_id)));
        let first = declared.next()?;
        if declared.any(|other| other != first) {
            return None;
        }
        first
    }

    /// The trait `trait_id` names on `member` itself, else on the shape `member` targets.
    ///
    /// Both live as long as the graph the member was placed in, which is what lets a reading
    /// hand its member node back.
    fn at<'graph>(&'graph self, member: &'graph Value, trait_id: &str) -> Option<&'graph Value> {
        if let Some(declared) = traits_of(Some(member)).and_then(|traits| traits.get(trait_id)) {
            return Some(declared);
        }
        let shape = self.shapes.get(target_of(Some(member))?)?;
        traits_of(Some(shape))?.get(trait_id)
    }

    /// Every reading of `reported` this shape graph admits, bounded by [`MAX_READINGS`].
    fn readings(&self, reported: &str) -> Vec<Reading<'_>> {
        let segments: Vec<&str> = reported.split('.').collect();
        let mut readings: Vec<Reading<'_>> = Vec::new();
        for input in &self.inputs {
            self.read(
                input,
                &segments,
                &mut Vec::new(),
                None,
                MAX_VARIANTS_CROSSED,
                &mut readings,
            );
        }
        readings
    }

    /// Read `segments` against the shape `shape_id` names, collecting into `readings` the
    /// full path of every traversal that consumes all of them. `walked` is the traversal so
    /// far, `entered` the member node it came through, and `variants` the budget of
    /// [`MAX_VARIANTS_CROSSED`].
    fn read<'graph>(
        &'graph self,
        shape_id: &str,
        segments: &[&str],
        walked: &mut Vec<String>,
        entered: Option<&'graph Value>,
        variants: usize,
        readings: &mut Vec<Reading<'graph>>,
    ) {
        if readings.len() >= MAX_READINGS {
            return;
        }
        // Every segment placed: this traversal is one reading of the reported path. A path
        // ends at the offending member itself, whatever kind of shape that member targets —
        // which is why this is answered BEFORE the shape is looked up: a member targeting a
        // PRELUDE shape (`smithy.api#String`, every scalar the model does not declare of its
        // own) names a shape no model's own `shapes` map holds, and a reading that ends at
        // one is as complete as any other.
        if segments.is_empty() {
            let path = path::join(walked);
            if !readings.iter().any(|reading| reading.path == path) {
                readings.push(Reading {
                    path,
                    member: entered,
                });
            }
            return;
        }
        let Some(shape) = self.shapes.get(shape_id) else {
            return;
        };
        match shape.get("type").and_then(Value::as_str) {
            Some(kind @ ("structure" | "union")) => {
                let Some(members) = shape.get("members").and_then(Value::as_object) else {
                    return;
                };
                for (name, member) in members {
                    let Some(target) = target_of(Some(member)) else {
                        continue;
                    };
                    let named = path::member(name);
                    // The member the next segment names.
                    if named == segments[0] {
                        walked.push(named.clone());
                        self.read(
                            target,
                            &segments[1..],
                            walked,
                            Some(member),
                            variants,
                            readings,
                        );
                        walked.pop();
                    }
                    // A union crossed with no segment of its own: this variant is the
                    // segment the read dropped, so it is placed without consuming one.
                    if kind == "union" && variants > 0 {
                        walked.push(named);
                        self.read(target, segments, walked, Some(member), variants - 1, readings);
                        walked.pop();
                    }
                }
            }
            // A collection step: the element's 1-based position, or the entry's key,
            // followed by the step into the collection — spelled by the framework rather
            // than restated here, so the two cannot drift.
            Some("list" | "set") => {
                let Some(position) = segments.first().and_then(|first| first.parse::<usize>().ok())
                else {
                    return;
                };
                self.read_collection(
                    shape.get("member"),
                    &path::element(position),
                    segments,
                    walked,
                    variants,
                    readings,
                );
            }
            Some("map") => {
                let Some(first) = segments.first() else {
                    return;
                };
                self.read_collection(
                    shape.get("value"),
                    &path::entry(first),
                    segments,
                    walked,
                    variants,
                    readings,
                );
            }
            // A leaf with segments still to place names nothing: this traversal is no
            // reading of the reported path.
            _ => {}
        }
    }

    /// Read `segments` on from a collection whose step into its element or value is `step`,
    /// a two-segment spelling the framework owns.
    fn read_collection<'graph>(
        &'graph self,
        element: Option<&'graph Value>,
        step: &str,
        segments: &[&str],
        walked: &mut Vec<String>,
        variants: usize,
        readings: &mut Vec<Reading<'graph>>,
    ) {
        let (Some(element), Some(target), [first, second, rest @ ..]) =
            (element, target_of(element), segments)
        else {
            return;
        };
        if step != path::join(&[(*first).to_string(), (*second).to_string()]) {
            return;
        }
        walked.push((*first).to_string());
        walked.push((*second).to_string());
        self.read(target, rest, walked, Some(element), variants, readings);
        walked.pop();
        walked.pop();
    }
}

/// The trait map a shape or a member node declares.
fn traits_of(node: Option<&Value>) -> Option<&Map<String, Value>> {
    node?.get("traits")?.as_object()
}

/// The shape id a member or an operation's input node targets.
fn target_of(node: Option<&Value>) -> Option<&str> {
    node?.get("target").and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model whose one operation reaches a member under a union, a list and a second
    /// union, so the readings below are the shape graph's and not one service's.
    const NESTED: &str = r#"{
        "smithy": "2.0",
        "shapes": {
            "example#Put": {
                "type": "operation",
                "input": { "target": "example#PutRequest" }
            },
            "example#PutRequest": {
                "type": "structure",
                "members": {
                    "name": { "target": "smithy.api#String" },
                    "body": { "target": "example#Body" },
                    "plain": { "target": "example#Plain" },
                    "entries": { "target": "example#Entries" },
                    "labels": { "target": "example#Labels" }
                }
            },
            "example#Body": {
                "type": "union",
                "members": {
                    "first": { "target": "example#First" },
                    "second": { "target": "example#Second" }
                }
            },
            "example#First": {
                "type": "structure",
                "members": {
                    "label": { "target": "smithy.api#String" },
                    "nested": { "target": "example#Plain" },
                    "items": { "target": "example#Items" }
                }
            },
            "example#Second": {
                "type": "structure",
                "members": { "other": { "target": "smithy.api#String" } }
            },
            "example#Plain": {
                "type": "structure",
                "members": { "deep": { "target": "smithy.api#String" } }
            },
            "example#Items": {
                "type": "list",
                "member": { "target": "example#Leaf" }
            },
            "example#Leaf": {
                "type": "union",
                "members": { "only": { "target": "example#Plain" } }
            },
            "example#Entries": {
                "type": "list",
                "member": { "target": "example#Plain" }
            },
            "example#Labels": {
                "type": "map",
                "key": { "target": "smithy.api#String" },
                "value": { "target": "example#Plain" }
            }
        }
    }"#;

    /// RULE: a path that crossed a union is read back as the model traverses it — the
    /// variant's own member name among the segments — while a path that already names every
    /// member of its traversal is left exactly as it is.
    #[test]
    fn a_path_is_read_as_the_model_traverses_it() {
        let paths = ModelledPaths::from_model(NESTED);
        // (case, the path the read reports, the path the model traverses)
        let rows: [(&str, &str, &str); 10] = [
            ("a top-level member", "name", "name"),
            ("a member under one union variant", "body.label", "body.first.label"),
            (
                "a member under the other variant",
                "body.other",
                "body.second.other",
            ),
            (
                "a structure two levels under a variant",
                "body.nested.deep",
                "body.first.nested.deep",
            ),
            (
                "a member under a union, a list and a second union",
                "body.items.1.member.deep",
                "body.first.items.1.member.only.deep",
            ),
            (
                "another element of the same list",
                "body.items.7.member.deep",
                "body.first.items.7.member.only.deep",
            ),
            (
                "a path that already names its variant is unchanged",
                "body.first.label",
                "body.first.label",
            ),
            (
                "a path crossing no union: a nested structure member",
                "plain.deep",
                "plain.deep",
            ),
            (
                "a path crossing no union: a member of a list element",
                "entries.2.member.deep",
                "entries.2.member.deep",
            ),
            (
                "a member no shape of this model declares",
                "somethingElse.notAMember",
                "somethingElse.notAMember",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = paths.modelled(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a map entry's key is a step of the traversal too, and the key a client chose is
    /// carried through exactly as it was reported.
    #[test]
    fn a_map_entry_keeps_the_key_the_request_named() {
        let paths = ModelledPaths::from_model(NESTED);
        for (case, reported) in [
            ("a map entry's own member", "labels.chosen.member.deep"),
            ("a key carrying a dash", "labels.a-key.member.deep"),
        ] {
            let actual = paths.modelled(reported);
            assert_eq!(
                actual, reported,
                "case {case:?}: expected {reported:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the model decides, so a path it cannot read, or reads more than one way, is
    /// left exactly as reported rather than guessed at.
    #[test]
    fn a_path_the_model_cannot_place_is_left_alone() {
        // A union whose two variants both admit the same continuation: no reading of
        // `label` is the model's, so neither is chosen.
        const AMBIGUOUS: &str = r#"{
            "smithy": "2.0",
            "shapes": {
                "example#Put": {
                    "type": "operation",
                    "input": { "target": "example#PutRequest" }
                },
                "example#PutRequest": {
                    "type": "structure",
                    "members": { "body": { "target": "example#Body" } }
                },
                "example#Body": {
                    "type": "union",
                    "members": {
                        "first": { "target": "example#First" },
                        "second": { "target": "example#Second" }
                    }
                },
                "example#First": {
                    "type": "structure",
                    "members": { "label": { "target": "smithy.api#String" } }
                },
                "example#Second": {
                    "type": "structure",
                    "members": { "label": { "target": "smithy.api#String" } }
                }
            }
        }"#;
        let paths = ModelledPaths::from_model(AMBIGUOUS);
        let actual = paths.modelled("body.label");
        assert_eq!(
            actual, "body.label",
            "case \"two variants admit the same member\": expected the reported path, got \
             {actual:?}"
        );
        let placed = paths.modelled("body.first.label");
        assert_eq!(
            placed, "body.first.label",
            "case \"the variant already named\": expected the reported path, got {placed:?}"
        );
    }

    /// RULE: a model that cannot be read leaves every path alone, so the framework's own
    /// spelling stands rather than one mangled by accident.
    #[test]
    fn an_unreadable_model_leaves_every_path_alone() {
        for (case, model) in [
            ("not JSON at all", "{"),
            ("JSON carrying no shapes", r#"{"smithy":"2.0"}"#),
            ("an empty document", ""),
        ] {
            let paths = ModelledPaths::from_model(model);
            let actual = paths.modelled("body.items.1.member.deep");
            assert_eq!(
                actual, "body.items.1.member.deep",
                "case {case:?}: expected the reported path, got {actual:?}"
            );
        }
    }

    /// A model declaring one constraint trait on a member itself, one on the shape a member
    /// targets, and two union variants that bound the same member name differently.
    const BOUNDED: &str = r#"{
        "smithy": "2.0",
        "shapes": {
            "example#Put": {
                "type": "operation",
                "input": { "target": "example#PutRequest" }
            },
            "example#PutRequest": {
                "type": "structure",
                "members": {
                    "ratio": { "target": "example#Ratio" },
                    "count": {
                        "target": "smithy.api#Integer",
                        "traits": { "smithy.api#range": { "min": 1, "max": 100 } }
                    },
                    "plain": { "target": "smithy.api#String" },
                    "body": { "target": "example#Body" },
                    "entries": { "target": "example#Entries" }
                }
            },
            "example#Ratio": {
                "type": "float",
                "traits": { "smithy.api#range": { "min": 0.0, "max": 2.0 } }
            },
            "example#Other": {
                "type": "float",
                "traits": { "smithy.api#range": { "min": 0.0, "max": 1.0 } }
            },
            "example#Body": {
                "type": "union",
                "members": {
                    "first": { "target": "example#First" },
                    "second": { "target": "example#Second" }
                }
            },
            "example#First": {
                "type": "structure",
                "members": { "ratio": { "target": "example#Ratio" } }
            },
            "example#Second": {
                "type": "structure",
                "members": { "ratio": { "target": "example#Other" } }
            },
            "example#Entries": {
                "type": "list",
                "member": { "target": "example#Ratio" }
            }
        }
    }"#;

    /// RULE: the trait a refusal reads off a member is the one the MODEL declares at the
    /// member the reported path names — on the member itself, else on the shape it targets —
    /// and a path the graph reads two ways with different declarations declares nothing, the
    /// same rule [`ModelledPaths::modelled`] follows.
    #[test]
    fn a_declared_trait_is_read_off_the_member_the_path_names() {
        let paths = ModelledPaths::from_model(BOUNDED);
        // (case, the path the walk reports, the trait the model declares there)
        let rows: [(&str, &str, Option<&str>); 7] = [
            (
                "a member whose target shape declares it",
                "ratio",
                Some(r#"{"min":0.0,"max":2.0}"#),
            ),
            (
                "a member that declares it itself",
                "count",
                Some(r#"{"min":1,"max":100}"#),
            ),
            (
                "a member under a named union variant",
                "body.first.ratio",
                Some(r#"{"min":0.0,"max":2.0}"#),
            ),
            (
                "an element of a bounded list",
                "entries.2.member",
                Some(r#"{"min":0.0,"max":2.0}"#),
            ),
            (
                "a path two variants bound differently",
                "body.ratio",
                None,
            ),
            ("a member declaring no such trait", "plain", None),
            ("a member no shape of this model declares", "nothing", None),
        ];
        for (case, reported, expected) in rows {
            let actual = paths.declared_trait(reported, "smithy.api#range").cloned();
            let expected: Option<Value> = expected.map(|declared| {
                serde_json::from_str(declared).expect("the expected trait is JSON")
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
