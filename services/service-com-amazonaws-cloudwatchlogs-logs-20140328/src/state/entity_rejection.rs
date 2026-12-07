// SPDX-License-Identifier: CC0-1.0

//! Why the ENTITY a `PutLogEvents` request carried was rejected, when it was.
//!
//! "The entity associated with the log events in a `PutLogEvents` call" is telemetry
//! metadata about what produced the events, not part of them: the events of a request whose
//! entity cannot be read are still ingested, and the response says why the entity was not —
//! `PutLogEventsResponse$rejectedEntityInfo`, "information about why the entity is rejected
//! when calling PutLogEvents. Only returned when the entity is rejected." So an entity this
//! module rejects costs the batch nothing, and an entity it admits adds no member to the
//! response at all.
//!
//! What makes an entity readable is the contract of its own two maps:
//!
//! * `Entity$keyAttributes`, "the attributes of the entity which identify the specific
//!   entity […] There are five allowed attributes (key names): `Type`, `ResourceType`,
//!   `Identifier`, `Name`, and `Environment`" — so the `Type` says which kind of object the
//!   rest identifies, the attributes that kind is identified by have to be there, an
//!   attribute that states ANOTHER kind's identity does not belong beside it, and a key name
//!   outside those five is not an attribute of an entity at all;
//! * `Entity$attributes`, "additional attributes of the entity that are not used to specify
//!   the identity of the entity", which identify nothing: which names may be filled in there
//!   is published outside this model (the guide that member links to), so a name that guide
//!   does not publish is not an attribute of an entity either, and a name it publishes a set
//!   of values for states one of those values and nothing else ([`ATTRIBUTE_CATALOGUE`]).
//!
//! The SIZE of the whole entity is read before any of it ([`MAX_ENTITY_BYTES`]): an entity
//! that spends more than that on its two maps together is too large to read, whatever it
//! carries. Then the REQUIRED fields of the identity map, its extra key names after them, and
//! the additional attributes beside it last ([`error_type`]), so an entity that identifies
//! nothing is reported for what it is missing rather than for what it carries besides.
//!
//! Every value the rejection can carry is one of the modelled
//! [`EntityRejectionErrorType`](crate::ops::types::ENTITY_REJECTION_ERROR_TYPE_VALUES)
//! values, each naming the part of the entity that could not be read — which is the whole
//! diagnostic a caller gets, since the call still answers 200.
//!
//! The two maps are also held to the bounds the model gives them — `keyAttributes` 2..4
//! entries, `attributes` 0..10, each key and value bounded — but those are modelled
//! constraints of the REQUEST, so the framework's own validation refuses a request that
//! breaks one before this module is reached: the rejections stated here are the ones left for
//! the service to take.

use std::collections::HashMap;

use crate::ops::types::{Entity, RejectedEntityInfo};

/// The `keyAttributes` key that says which kind of object the entity is: "There are five
/// allowed attributes (key names): `Type`, `ResourceType`, `Identifier`, `Name`, and
/// `Environment`" (`Entity$keyAttributes`), of which this one is the entity's type.
const TYPE_ATTRIBUTE: &str = "Type";

/// The `keyAttributes` key naming the type of the AWS resource a `Resource` entity is.
const RESOURCE_TYPE_ATTRIBUTE: &str = "ResourceType";

/// The `keyAttributes` key naming the identifier of the AWS resource a `Resource` entity is.
const IDENTIFIER_ATTRIBUTE: &str = "Identifier";

/// The `keyAttributes` key naming a `Service` entity.
const NAME_ATTRIBUTE: &str = "Name";

/// The `keyAttributes` key naming the environment an entity runs in.
const ENVIRONMENT_ATTRIBUTE: &str = "Environment";

/// The entity types that identify an object by its NAME: a service of the account, a service
/// it calls, and the AWS-managed form of one. The CloudWatch entity `Type` catalogue is one
/// across the services that take an entity; its values are the ones the sibling Application
/// Signals model documents for the same `Type` attribute
/// (`smithy_query(query="doc",shape="KeyAttributes")` there).
const NAMED_ENTITY_TYPES: [&str; 3] = ["Service", "RemoteService", "AWS::Service"];

/// The entity types that identify an object by its RESOURCE TYPE AND IDENTIFIER. See
/// [`NAMED_ENTITY_TYPES`] for where the catalogue comes from.
const RESOURCE_ENTITY_TYPES: [&str; 2] = ["Resource", "AWS::Resource"];

/// The error type for an entity whose `keyAttributes` carry a key name that is not one of the
/// five the member admits, or one of the five that states ANOTHER entity type's identity than
/// the one the entity declared.
const INVALID_KEY_ATTRIBUTES: &str = "InvalidKeyAttributes";

/// The error type for an entity whose `Type` is not one of the entity types
/// ([`NAMED_ENTITY_TYPES`], [`RESOURCE_ENTITY_TYPES`]).
const INVALID_TYPE_VALUE: &str = "InvalidTypeValue";

/// The error type for an entity that leaves out an attribute its own type is identified by.
const MISSING_REQUIRED_FIELDS: &str = "MissingRequiredFields";

/// The error type for an entity whose `attributes` carry a name the attribute catalogue does
/// not publish, or state under a published name a value outside the set published for it
/// ([`ATTRIBUTE_CATALOGUE`]).
const INVALID_ATTRIBUTES: &str = "InvalidAttributes";

/// The error type for an entity that is too large to be read at all
/// ([`MAX_ENTITY_BYTES`]).
const ENTITY_SIZE_TOO_LARGE: &str = "EntitySizeTooLarge";

/// How many bytes ONE entity's two maps may spend on their keys and values together.
///
/// RECORDED: an entity carrying one 512-character value beside a complete identity is answered
/// `EntitySizeTooLarge` — for a `keyAttributes` value and for an `attributes` value alike —
/// while the same entity with small values is read. So the budget the entity has for its
/// identity and its additional attributes TOGETHER is the width of ONE value, not one per
/// entry: an entity that spends a whole value's worth of it and then names anything else is
/// past the size one can be read at, however many entries it has. The number is that width,
/// which is also the widest single value either map admits (`EntityKeyAttributesValue` and
/// `EntityAttributesValue` are each `@length(max: 512)`) — the bound the recorded boundary sits
/// exactly on.
const MAX_ENTITY_BYTES: usize = 512;

/// The `attributes` names the entity catalogue PUBLISHES, each with the set of values
/// published for it — empty for a name whose value is free text.
///
/// `Entity$attributes` links its names to "How to add related information to telemetry" in the
/// CloudWatch User Guide
/// (`smithy_query(query="doc",shape="Entity",member="attributes")`), whose table of attributes
/// is this list: the platform an entity runs on and where the name of a service entity came
/// from are the two the table gives a value set for, and the Kubernetes, EC2, host and
/// telemetry coordinates beside them each carry free text.
///
/// The name set is CLOSED, which is RECORDED rather than inferred: a one-character name the
/// table does not carry is answered `InvalidAttributes` while the table's own names are read,
/// and only a closed set answers that — a name read as a producer's own would carry whatever
/// text it liked and be read. So a name the table does not publish is no attribute of an entity
/// at all ([`states_unreadable_attribute`]).
const ATTRIBUTE_CATALOGUE: [(&str, &[&str]); 16] = [
    ("AWS.Application", &[]),
    ("AWS.Application.ARN", &[]),
    (
        "AWS.ServiceNameSource",
        &[
            "Instrumentation",
            "UserConfiguration",
            "ClientIamRole",
            "K8sWorkload",
            "RdsDbInstance",
            "CloudFormationStack",
        ],
    ),
    ("EC2.AutoScalingGroup", &[]),
    ("EC2.InstanceId", &[]),
    ("EKS.Cluster", &[]),
    ("Host", &[]),
    ("K8s.Cluster", &[]),
    ("K8s.Namespace", &[]),
    ("K8s.Node", &[]),
    ("K8s.Pod", &[]),
    ("K8s.Workload", &[]),
    (
        "PlatformType",
        &[
            "AWS::EC2",
            "AWS::ECS",
            "AWS::EKS",
            "AWS::Lambda",
            "K8s",
            "Generic",
        ],
    ),
    ("Telemetry.Agent", &[]),
    ("Telemetry.SDK", &[]),
    ("Telemetry.Source", &[]),
];

/// Why `entity` was rejected, or `None` for a request that carried no entity or carried one
/// this service can read — in which case the response reports no `rejectedEntityInfo` at all
/// (see the module docs).
#[must_use]
pub fn rejection(entity: Option<&Entity>) -> Option<RejectedEntityInfo> {
    let entity = entity?;
    error_type(entity).map(|error_type| RejectedEntityInfo {
        error_type: error_type.to_string(),
    })
}

/// The [`EntityRejectionErrorType`](crate::ops::types::ENTITY_REJECTION_ERROR_TYPE_VALUES)
/// value naming what cannot be read in `entity`.
///
/// The SIZE of the whole entity comes first: one past the budget is too large to read whatever
/// it carries, so nothing of its content is read for it ([`MAX_ENTITY_BYTES`]).
///
/// Then the REQUIRED fields — the `Type` that says which kind of object the entity is, and the
/// attributes that type is identified by — because they are what the entity has to carry to
/// identify anything at all; only an entity that does identify something is then held to what
/// its identity map carries BESIDES that identity: a key name outside the five the member
/// admits, and one of the five that states another type's identity. So an entity that
/// identifies nothing is reported for what it is missing rather than for what it carries
/// beyond it. The ADDITIONAL attributes come last, because they identify nothing at all
/// ([`states_unreadable_attribute`]).
fn error_type(entity: &Entity) -> Option<&'static str> {
    if entity_bytes(entity) > MAX_ENTITY_BYTES {
        return Some(ENTITY_SIZE_TOO_LARGE);
    }
    let key_attributes = entity.key_attributes.as_ref()?;
    let Some(entity_type) = key_attributes
        .get(TYPE_ATTRIBUTE)
        .filter(|entity_type| !entity_type.trim().is_empty())
    else {
        // The `Type` is what the rest of the key attributes are read under, so an entity
        // without one identifies nothing.
        return Some(MISSING_REQUIRED_FIELDS);
    };
    let identified_by: &[&str] = if NAMED_ENTITY_TYPES.contains(&entity_type.as_str()) {
        &[NAME_ATTRIBUTE]
    } else if RESOURCE_ENTITY_TYPES.contains(&entity_type.as_str()) {
        &[RESOURCE_TYPE_ATTRIBUTE, IDENTIFIER_ATTRIBUTE]
    } else {
        // An entity type outside the catalogue identifies nothing either, and which
        // attributes it would be identified BY is unknown, so it is reported for the type.
        return Some(INVALID_TYPE_VALUE);
    };
    if identified_by
        .iter()
        .any(|attribute| missing(key_attributes, attribute))
    {
        return Some(MISSING_REQUIRED_FIELDS);
    }
    // What the entity carries BESIDES a complete identity, which is one question and not two:
    // a key name outside the five the member admits is no attribute of an entity at all, and
    // one of the five that states ANOTHER type's identity does not fit the type this entity
    // declared — either way the identity map carries a key attribute that cannot be read
    // there. The environment an entity runs in fits every type, since it states no identity of
    // its own.
    if key_attributes.keys().any(|key| {
        ![TYPE_ATTRIBUTE, ENVIRONMENT_ATTRIBUTE].contains(&key.as_str())
            && !identified_by.contains(&key.as_str())
    }) {
        return Some(INVALID_KEY_ATTRIBUTES);
    }
    // The additional attributes identify nothing, so they are read last.
    states_unreadable_attribute(entity.attributes.as_ref()).then_some(INVALID_ATTRIBUTES)
}

/// How many bytes `entity` spends: the keys and the values of both its maps, which is
/// everything one carries ([`MAX_ENTITY_BYTES`]).
fn entity_bytes(entity: &Entity) -> usize {
    [entity.key_attributes.as_ref(), entity.attributes.as_ref()]
        .into_iter()
        .flatten()
        .flat_map(HashMap::iter)
        .map(|(name, value)| name.len().saturating_add(value.len()))
        .fold(0usize, usize::saturating_add)
}

/// Whether `attributes` carries an entry that cannot be read as an additional attribute of an
/// entity: a name the catalogue does not publish, or a value outside the set published for the
/// name it is stated under ([`ATTRIBUTE_CATALOGUE`]).
fn states_unreadable_attribute(attributes: Option<&HashMap<String, String>>) -> bool {
    let Some(attributes) = attributes else {
        return false;
    };
    attributes.iter().any(|(name, value)| {
        ATTRIBUTE_CATALOGUE
            .iter()
            .find(|(attribute, _)| *attribute == name.as_str())
            .is_none_or(|(_, published)| {
                !published.is_empty() && !published.contains(&value.as_str())
            })
    })
}

/// Whether `attributes` states nothing under `attribute`: an attribute present with no text
/// names nothing, so it is as absent as one that was left out.
fn missing(attributes: &HashMap<String, String>, attribute: &str) -> bool {
    attributes
        .get(attribute)
        .is_none_or(|value| value.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One entity, from its key attributes alone.
    fn entity(key_attributes: &[(&str, &str)]) -> Entity {
        Entity {
            key_attributes: Some(
                key_attributes
                    .iter()
                    .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                    .collect(),
            ),
            attributes: None,
        }
    }

    /// One row of the table below: the case, the entity's key attributes, and the error type
    /// the rejection carries (`None` for an entity that is read).
    type Row = (&'static str, &'static [(&'static str, &'static str)], Option<&'static str>);

    /// The entries of one map of an entity, as a row below writes them.
    type Attributes = Vec<(String, String)>;

    /// RULE: an entity is read by its `Type` and the attributes that type is identified by,
    /// and the rejection names the part that could not be read — the key names first, then
    /// the type, then the attributes it is identified by.
    #[test]
    fn an_entity_is_rejected_for_the_part_that_cannot_be_read() {
        let rows: &[Row] = &[
            (
                "a service entity",
                &[("Type", "Service"), ("Name", "orders"), ("Environment", "prod")],
                None,
            ),
            (
                "a resource entity",
                &[
                    ("Type", "Resource"),
                    ("ResourceType", "AWS::EC2::Instance"),
                    ("Identifier", "i-0123456789abcdef0"),
                ],
                None,
            ),
            (
                "an AWS-managed service entity",
                &[("Type", "AWS::Service"), ("Name", "orders")],
                None,
            ),
            (
                "a type outside the catalogue",
                &[("Type", "Widget"), ("Name", "orders")],
                Some(INVALID_TYPE_VALUE),
            ),
            (
                "a type whose case does not match the catalogue",
                &[("Type", "service"), ("Name", "orders")],
                Some(INVALID_TYPE_VALUE),
            ),
            (
                "a type carrying no text",
                &[("Type", ""), ("Name", "orders")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a key name outside the five allowed, beside a complete identity",
                &[("Type", "Service"), ("Name", "orders"), ("Owner", "team-a")],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
            (
                "a key name outside the five allowed, with no identity at all",
                &[("Type", "Service"), ("Owner", "team-a")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "no type at all",
                &[("Name", "orders"), ("Environment", "prod")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a service entity with no name",
                &[("Type", "Service"), ("Environment", "prod")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a resource entity with no identifier",
                &[("Type", "Resource"), ("ResourceType", "AWS::EC2::Instance")],
                Some(MISSING_REQUIRED_FIELDS),
            ),
            (
                "a resource entity whose identifier carries no text",
                &[
                    ("Type", "Resource"),
                    ("ResourceType", "AWS::EC2::Instance"),
                    ("Identifier", "  "),
                ],
                Some(MISSING_REQUIRED_FIELDS),
            ),
        ];
        for (case, key_attributes, expected) in rows {
            let rejected = rejection(Some(&entity(key_attributes)));
            let actual = rejected.as_ref().map(|info| info.error_type.as_str());
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
            if let Some(error_type) = actual {
                assert!(
                    crate::ops::types::ENTITY_REJECTION_ERROR_TYPE_VALUES.contains(&error_type),
                    "case {case:?}: {error_type:?} is not a modelled rejection error type"
                );
            }
        }
        // A request that carried no entity has nothing to reject.
        assert!(
            rejection(None).is_none(),
            "case \"no entity at all\": expected no rejection"
        );
    }

    /// RULE: beside a complete identity, the identity map is held to the five names it may
    /// carry and to the ones that state the TYPE it declared.
    #[test]
    fn the_identity_map_is_held_to_the_names_it_may_carry() {
        let identity = [
            ("Type".to_string(), "Service".to_string()),
            ("Name".to_string(), "orders".to_string()),
        ];
        let with_attributes = |attributes: Vec<(String, String)>| Entity {
            key_attributes: Some(identity.iter().cloned().collect()),
            attributes: Some(attributes.into_iter().collect()),
        };
        // (case, the attributes beside the identity, the rejection)
        let rows: Vec<(&str, Attributes, Option<&str>)> = vec![
            (
                "an attribute of the telemetry guide's own table",
                vec![(
                    "AWS.ServiceNameSource".to_string(),
                    "UserConfiguration".to_string(),
                )],
                None,
            ),
            (
                "two published attributes",
                vec![
                    ("Host".to_string(), "i-0".to_string()),
                    ("PlatformType".to_string(), "AWS::EC2".to_string()),
                ],
                None,
            ),
            ("no attributes at all", Vec::new(), None),
        ];
        for (case, attributes, expected) in rows {
            let rejected = rejection(Some(&with_attributes(attributes)));
            let actual = rejected.as_ref().map(|info| info.error_type.as_str());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
        }

        // The identity map carries its own five names, and only the ones that state the type
        // it declared.
        let key_attributes = |entries: Vec<(String, String)>| Entity {
            key_attributes: Some(entries.into_iter().collect()),
            attributes: None,
        };
        for (case, entries, expected) in [
            (
                "as many key attributes as the map admits",
                vec![
                    ("Type".to_string(), "Resource".to_string()),
                    ("ResourceType".to_string(), "AWS::EC2::Instance".to_string()),
                    ("Identifier".to_string(), "i-0".to_string()),
                    ("Environment".to_string(), "prod".to_string()),
                ],
                None,
            ),
            (
                "an attribute of the OTHER map among the key attributes",
                vec![
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                    ("Host".to_string(), "i-0".to_string()),
                ],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
            (
                "a resource entity's identifier beside a service entity's name",
                vec![
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                    ("Identifier".to_string(), "i-0".to_string()),
                ],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
            (
                "a service entity's name beside a resource entity's identity",
                vec![
                    ("Type".to_string(), "Resource".to_string()),
                    ("ResourceType".to_string(), "AWS::EC2::Instance".to_string()),
                    ("Identifier".to_string(), "i-0".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                ],
                Some(INVALID_KEY_ATTRIBUTES),
            ),
        ] {
            let rejected = rejection(Some(&key_attributes(entries)));
            let actual = rejected.as_ref().map(|info| info.error_type.as_str());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an additional attribute states a name the catalogue publishes, and — where that
    /// name publishes a set of values — one of those values; anything else cannot be read as
    /// an attribute of an entity.
    ///
    /// Every published value of every catalogued name is admitted, every catalogued name is
    /// also given a value outside its set — including one that belongs to ANOTHER catalogued
    /// name, so a value is read under the name it is stated for rather than against the
    /// catalogue as a whole — and a name the catalogue does not publish is refused whatever
    /// it carries.
    #[test]
    fn an_additional_attribute_is_held_to_the_catalogue_published_for_it() {
        let with_attributes = |attributes: Attributes| Entity {
            key_attributes: Some(
                [
                    ("Type".to_string(), "Service".to_string()),
                    ("Name".to_string(), "orders".to_string()),
                ]
                .into_iter()
                .collect(),
            ),
            attributes: Some(attributes.into_iter().collect()),
        };
        let one = |name: &str, value: &str| -> Attributes {
            vec![(name.to_string(), value.to_string())]
        };
        let rejection_of = |attributes: Attributes| -> Option<String> {
            rejection(Some(&with_attributes(attributes))).map(|info| info.error_type)
        };
        for (name, published) in ATTRIBUTE_CATALOGUE {
            // A name whose values are published states one of them; a name whose value is
            // free text takes whatever text it is given.
            let admitted: Vec<&str> = if published.is_empty() {
                vec!["i-0123456789abcdef0", "a name a producer chose"]
            } else {
                published.to_vec()
            };
            for value in admitted {
                let case = format!("{name}={value:?}, a value the name admits");
                let actual = rejection_of(one(name, value));
                assert_eq!(
                    actual, None,
                    "case {case:?}: expected no rejection, got {actual:?}"
                );
            }
            if published.is_empty() {
                continue;
            }
            // A value of ANOTHER catalogued name's set, and one no name publishes.
            let unpublished: Vec<&str> = ATTRIBUTE_CATALOGUE
                .iter()
                .filter(|(other, _)| *other != name)
                .flat_map(|(_, values)| values.iter().copied())
                .chain(["", "  ", "not-a-published-value", "aws::ec2"])
                .filter(|value| !published.contains(value))
                .collect();
            for value in unpublished {
                let case = format!("{name}={value:?}, not a published value");
                let actual = rejection_of(one(name, value));
                assert_eq!(
                    actual.as_deref(),
                    Some(INVALID_ATTRIBUTES),
                    "case {case:?}: expected the rejection {INVALID_ATTRIBUTES:?}, got {actual:?}"
                );
            }
        }
        // A name the catalogue does not publish is no attribute of an entity, however short
        // or long it is and whatever it carries.
        for name in ["a", "Producer.OwnAttribute", &"n".repeat(256)] {
            let case = format!("{name:?}, a name the catalogue does not publish");
            let actual = rejection_of(one(name, "a value"));
            assert_eq!(
                actual.as_deref(),
                Some(INVALID_ATTRIBUTES),
                "case {case:?}: expected the rejection {INVALID_ATTRIBUTES:?}, got {actual:?}"
            );
        }
    }

    /// RULE: an entity whose two maps spend more than the budget on their keys and values
    /// together is too large to read, whatever it carries.
    ///
    /// The budget is walked from under it to past it on both maps: the identity map's own
    /// value, and the additional attributes beside a complete identity.
    #[test]
    fn an_entity_past_the_size_budget_is_too_large() {
        let service = |name: &str| -> Entity {
            Entity {
                key_attributes: Some(
                    [
                        ("Type".to_string(), "Service".to_string()),
                        ("Name".to_string(), name.to_string()),
                    ]
                    .into_iter()
                    .collect(),
                ),
                attributes: None,
            }
        };
        // "Type" + "Service" + "Name" is what every row below spends beside its own value.
        let spent = "Type".len() + "Service".len() + "Name".len();
        for (case, name_length, expected) in [
            ("a name inside the budget", MAX_ENTITY_BYTES - spent, None),
            (
                "a name one byte past the budget",
                MAX_ENTITY_BYTES - spent + 1,
                Some(ENTITY_SIZE_TOO_LARGE),
            ),
            (
                "a name as wide as the map admits",
                512,
                Some(ENTITY_SIZE_TOO_LARGE),
            ),
        ] {
            let entity = service(&"n".repeat(name_length));
            let actual = rejection(Some(&entity)).map(|info| info.error_type);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected the rejection {expected:?}, got {actual:?}"
            );
        }
        // The additional attributes are spent out of the same budget as the identity.
        let mut wide = service("orders");
        wide.attributes = Some(
            [("Host".to_string(), "h".repeat(512))]
                .into_iter()
                .collect(),
        );
        let actual = rejection(Some(&wide)).map(|info| info.error_type);
        assert_eq!(
            actual.as_deref(),
            Some(ENTITY_SIZE_TOO_LARGE),
            "case \"an attribute as wide as the map admits\": expected the rejection \
             {ENTITY_SIZE_TOO_LARGE:?}, got {actual:?}"
        );
    }
}
