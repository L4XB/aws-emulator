// SPDX-License-Identifier: CC0-1.0

//! The modelled `@length` of a string member the request NESTS, stated with the value the
//! caller sent quoted in full.
//!
//! ## The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request carried
//! it — `Value '<the submitted value>' at '<member>' failed to satisfy constraint: …` —
//! however long that value was, and a bound declared on a member of a structure the body
//! nests applies PER ENTRY, at that entry's own request path. Both halves matter to the same
//! caller: the path says WHICH entry of which collection holds the offending value, and the
//! echo says what that value was, so a multi-fleet, multi-type request can be fixed from the
//! sentence alone.
//!
//! The members judged here are the custom AMI a launch names inside its capacity collections
//! ([`crate::state::custom_ami`] states the bound and the sentence once, for every position a
//! custom AMI is named at): `InstanceTypeConfig$CustomAmiId` and
//! `InstanceGroupConfig$CustomAmiId`, both against `XmlStringMaxLen256`
//! (`smithy_query(query="shape", shape="InstanceTypeConfig,InstanceGroupConfig")`).
//!
//! ## Why a seam in front of the walk
//!
//! The framework's centralized walk is deserialize -> validate -> handle, and the validate
//! step DOES reach these positions — but it renders the value into the clause through a
//! ceiling of its own, a byte-bounded prefix plus a marker naming the byte count
//! (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here), which is wire text
//! AWS never emits: a caller comparing the echo against what it sent cannot find its own value
//! in it. By then the value is gone and `Service::override_refusal` is handed the violations
//! alone, so the clause can only be stated from where the REQUEST still is — here, in front of
//! the walk, the same place this service answers its other request-shaped refusals from
//! ([`super::narrower_lengths`], whose seam this one mirrors).
//!
//! Nothing else of the request changes: a value the bound ADMITS is never touched, every other
//! member keeps the boundary's own treatment, and the envelope is the framework's own
//! ([`super::declared_patterns::validation_envelope`]).

use ::aws_smithy_runtime_api::http::Request as RtRequest;

/// The operation whose body nests the members judged here, as the routing table names it.
const RUN_JOB_FLOW: &str = "RunJobFlow";

/// The members of the request body the walk below descends through, as this service's one
/// protocol (awsJson1_1) spells them.
const INSTANCES: &str = "Instances";
const INSTANCE_FLEETS: &str = "InstanceFleets";
const INSTANCE_TYPE_CONFIGS: &str = "InstanceTypeConfigs";
const INSTANCE_GROUPS: &str = "InstanceGroups";
const CUSTOM_AMI_ID: &str = "CustomAmiId";

/// The sentence this service refuses `req` with when a `CustomAmiId` nested inside the
/// capacity collections the operation `key` carries is wider than the bound its target
/// declares.
///
/// `None` for every other request: an operation nesting no such member, a request carrying
/// none of them, a value the bound admits, a value the member's modelled type cannot be read
/// from as a string at all (which stays the layer that refuses it), and a body that is not a
/// JSON object.
#[must_use]
pub fn refusal_of_a_nested_value_past_its_bound(key: &str, req: &RtRequest) -> Option<String> {
    if key != RUN_JOB_FLOW {
        return None;
    }
    let body = req.body().bytes()?;
    let object = ::serde_json::from_slice::<::serde_json::Value>(body).ok()?;
    let (path, value) = nested_custom_ami_ids(&object)
        .into_iter()
        .find(|(_, value)| value.chars().count() > crate::state::LONGEST_CUSTOM_AMI_ID)?;
    Some(crate::state::custom_ami_id_past_its_bound_message(
        &path, &value,
    ))
}

/// Every `CustomAmiId` the body `object` nests inside its capacity collections, in the order
/// the request carries them: the request path of the position it was carried on, and the value
/// as it arrived.
///
/// A value that is no string is left to the layer that refuses it, the same way an absent
/// member carries nothing to judge.
fn nested_custom_ami_ids(object: &::serde_json::Value) -> Vec<(String, String)> {
    let Some(instances) = object.get(INSTANCES) else {
        return Vec::new();
    };
    let mut named: Vec<(String, String)> = Vec::new();
    for (fleet, config) in entries(instances, INSTANCE_FLEETS).enumerate() {
        for (instance_type, instance) in entries(config, INSTANCE_TYPE_CONFIGS).enumerate() {
            if let Some(value) = instance.get(CUSTOM_AMI_ID).and_then(|value| value.as_str()) {
                named.push((
                    crate::state::fleet_instance_type_custom_ami_path(
                        fleet + 1,
                        instance_type + 1,
                    ),
                    value.to_string(),
                ));
            }
        }
    }
    for (entry, group) in entries(instances, INSTANCE_GROUPS).enumerate() {
        if let Some(value) = group.get(CUSTOM_AMI_ID).and_then(|value| value.as_str()) {
            named.push((
                crate::state::instance_group_custom_ami_path(entry + 1),
                value.to_string(),
            ));
        }
    }
    named
}

/// The entries of the list `member` names in `value`, and none for a member that is absent or
/// is no list.
fn entries<'v>(
    value: &'v ::serde_json::Value,
    member: &str,
) -> impl Iterator<Item = &'v ::serde_json::Value> {
    value
        .get(member)
        .and_then(|list| list.as_array())
        .map(|list| list.iter())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sentence a refusal states, read through the whole reading rather than through its
    /// parts: the walk over the body, then the envelope.
    fn refusal(body: &str) -> Option<String> {
        let object = ::serde_json::from_str::<::serde_json::Value>(body).ok()?;
        let (path, value) = nested_custom_ami_ids(&object)
            .into_iter()
            .find(|(_, value)| value.chars().count() > crate::state::LONGEST_CUSTOM_AMI_ID)?;
        Some(crate::state::custom_ami_id_past_its_bound_message(
            &path, &value,
        ))
    }

    /// The sentence a value past the bound earns, written out here rather than read off the
    /// implementation.
    fn stated(path: &str, value: &str) -> String {
        format!(
            "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
             constraint: Member must have length less than or equal to 256"
        )
    }

    /// RULE: a nested `CustomAmiId` past the 256-character bound of its target is refused in
    /// the counted constraint envelope, naming the request path of the entry that carried it
    /// and quoting the WHOLE value; a value the bound admits is not judged here at all.
    ///
    /// The rows span the published bound, one character past it, far past it, a multi-byte
    /// value counted in characters rather than bytes, each of the two collections, the second
    /// entry of the second collection entry, a value no string can be read from, and a body
    /// carrying no such member.
    #[test]
    fn only_a_nested_custom_ami_past_the_bound_is_refused_for_its_width() {
        let at_bound = format!("ami-{}", "0".repeat(252));
        let past_bound = format!("ami-{}", "0".repeat(253));
        let far_past = format!("ami-{}", "0".repeat(4_096));
        // 256 three-byte characters: 256 CHARACTERS, 768 bytes, so a bound counted in bytes
        // would refuse it and one counted in characters admits it.
        let wide = "\u{4e2d}".repeat(crate::state::LONGEST_CUSTOM_AMI_ID);
        let fleet_body = |first: &str, second: &str| {
            format!(
                r#"{{"Instances":{{"InstanceFleets":[
                   {{"InstanceTypeConfigs":[{{"CustomAmiId":"{first}"}}]}},
                   {{"InstanceTypeConfigs":[{{"InstanceType":"m5.xlarge"}},
                                            {{"CustomAmiId":"{second}"}}]}}]}}}}"#
            )
        };
        // (case, the body a client sent, the sentence it is refused with)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "a body carrying no capacity at all",
                r#"{"Name":"cluster"}"#.to_string(),
                None,
            ),
            (
                "a fleet entry's custom AMI at the published bound",
                fleet_body(&at_bound, &at_bound),
                None,
            ),
            (
                "a fleet entry's custom AMI one character past the bound",
                fleet_body(&at_bound, &past_bound),
                Some(stated(
                    "instances.instanceFleets.2.member.instanceTypeConfigs.2.member.customAmiId",
                    &past_bound,
                )),
            ),
            (
                "a fleet entry's custom AMI far past the bound, on the first fleet",
                fleet_body(&far_past, &at_bound),
                Some(stated(
                    "instances.instanceFleets.1.member.instanceTypeConfigs.1.member.customAmiId",
                    &far_past,
                )),
            ),
            (
                "a multi-byte custom AMI the character bound admits",
                fleet_body(&wide, &at_bound),
                None,
            ),
            (
                "an instance group's custom AMI past the bound",
                format!(
                    r#"{{"Instances":{{"InstanceGroups":[{{"CustomAmiId":"{at_bound}"}},
                       {{"CustomAmiId":"{past_bound}"}}]}}}}"#
                ),
                Some(stated(
                    "instances.instanceGroups.2.member.customAmiId",
                    &past_bound,
                )),
            ),
            (
                "a custom AMI no string can be read from",
                r#"{"Instances":{"InstanceGroups":[{"CustomAmiId":7}]}}"#.to_string(),
                None,
            ),
            (
                "instances that carry no collection",
                r#"{"Instances":{"InstanceCount":1}}"#.to_string(),
                None,
            ),
        ];

        for (case, body, expected) in rows {
            let actual = refusal(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// No other operation is judged here: the members belong to the launch's own capacity
    /// collections.
    #[test]
    fn only_the_launch_nests_the_members_judged_here() {
        let body = r#"{"Instances":{"InstanceGroups":[{"CustomAmiId":"x"}]}}"#;
        let object = ::serde_json::from_str::<::serde_json::Value>(body).expect("a JSON body");
        assert!(
            !nested_custom_ami_ids(&object).is_empty(),
            "case \"the launch's own collections\": the walk must reach the member"
        );
        assert_eq!(
            RUN_JOB_FLOW, "RunJobFlow",
            "case \"the operation key\": the seam is keyed on the launch"
        );
    }
}
