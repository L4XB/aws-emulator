// SPDX-License-Identifier: CC0-1.0

//! What the CONTAINERS of an Amazon ECS task a job definition describes must amount to: a
//! task that can report an outcome at all.
//!
//! `TaskContainerProperties$essential` is "if the essential parameter of a container is
//! marked as `true`, and that container fails or stops for any reason, all other containers
//! that are part of the task are stopped … If this parameter is omitted, a container is
//! assumed to be essential. All jobs must have at least one essential container." So a task
//! whose containers are ALL non-essential describes work whose end nothing reports, and the
//! registration is refused before any revision is stored.

use super::*;

/// What AWS Batch answers a job definition whose Amazon ECS task declares no essential
/// container.
///
/// Recorded for `RegisterJobDefinition` carrying an `ecsProperties` task whose containers
/// are each `essential: false`; the sentence states the rule and carries nothing of the
/// request, and closes with no period.
pub const ESSENTIAL_CONTAINER_REQUIRED: &str = "At least one container must be set as essential";

/// Whether this task declares an essential container: one that says so, or one that says
/// nothing — "if this parameter is omitted, a container is assumed to be essential".
///
/// A task with NO containers declares none either; the member is `@required` on
/// `EcsTaskProperties`, so a request can only carry it empty.
pub fn task_has_essential_container(task: &EcsTaskProperties) -> bool {
    task.containers
        .iter()
        .any(|container| container.essential.unwrap_or(true))
}

/// The detail a registration whose Amazon ECS task properties declare no essential container
/// is refused with, and `None` when every task the definition carries declares one.
///
/// Every place a definition can carry an `ecsProperties` is held to the rule: the
/// definition's own member and the one each `nodeRangeProperties` entry carries, since the
/// rule is the task's, not the member's.
pub fn missing_essential_container_detail(
    ecs_properties: Option<&EcsProperties>,
    node_properties: Option<&NodeProperties>,
) -> Option<&'static str> {
    let ranges = node_properties
        .map(|properties| properties.node_range_properties.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|range| range.ecs_properties.as_ref());
    ecs_properties
        .into_iter()
        .chain(ranges)
        .flat_map(|properties| properties.task_properties.iter())
        .any(|task| !task_has_essential_container(task))
        .then_some(ESSENTIAL_CONTAINER_REQUIRED)
}

#[cfg(test)]
mod tests {
    use crate::ops::types::{NodeRangeProperty, TaskContainerProperties};

    use super::*;

    /// One container of a task, stating `essential` as `declared` says.
    fn container(declared: Option<bool>) -> TaskContainerProperties {
        TaskContainerProperties {
            image: "busybox".to_string(),
            essential: declared,
            name: Some("main".to_string()),
            ..TaskContainerProperties::default()
        }
    }

    /// An `ecsProperties` holding ONE task whose containers state `declared`.
    fn properties(declared: &[Option<bool>]) -> EcsProperties {
        EcsProperties {
            task_properties: vec![EcsTaskProperties {
                containers: declared.iter().copied().map(container).collect(),
                ..EcsTaskProperties::default()
            }],
        }
    }

    /// RULE: a task declares an essential container when at least one of its containers says
    /// so or says nothing, and a definition carrying a task that declares none is refused —
    /// wherever in the definition that task arrived.
    #[test]
    fn a_task_must_declare_one_essential_container() {
        // (case, what each container states, whether the task declares an essential one)
        let rows: &[(&str, &[Option<bool>], bool)] = &[
            ("one container, essential", &[Some(true)], true),
            ("one container, omitted", &[None], true),
            ("one container, non-essential", &[Some(false)], false),
            (
                "three containers, the first essential",
                &[Some(true), Some(false), Some(false)],
                true,
            ),
            (
                "three containers, the last essential",
                &[Some(false), Some(false), Some(true)],
                true,
            ),
            (
                "three containers, one omitting the member",
                &[Some(false), None, Some(false)],
                true,
            ),
            (
                "three containers, all non-essential",
                &[Some(false), Some(false), Some(false)],
                false,
            ),
            ("no containers at all", &[], false),
        ];

        for (case, declared, has_essential) in rows {
            let properties = properties(declared);
            let expected = (!has_essential).then_some(ESSENTIAL_CONTAINER_REQUIRED);

            let on_the_definition = missing_essential_container_detail(Some(&properties), None);
            assert_eq!(
                on_the_definition, expected,
                "case {case} (ecsProperties): expected {expected:?}, got {on_the_definition:?}"
            );

            let node_properties = NodeProperties {
                num_nodes: 1,
                main_node: 0,
                node_range_properties: vec![NodeRangeProperty {
                    target_nodes: "0:0".to_string(),
                    ecs_properties: Some(properties.clone()),
                    ..NodeRangeProperty::default()
                }],
            };
            let on_a_node_range =
                missing_essential_container_detail(None, Some(&node_properties));
            assert_eq!(
                on_a_node_range, expected,
                "case {case} (a node range's ecsProperties): expected {expected:?}, got \
                 {on_a_node_range:?}"
            );
        }

        // A definition carrying no Amazon ECS task at all states nothing this rule judges.
        let neither = missing_essential_container_detail(None, None);
        assert_eq!(
            neither, None,
            "case no ecsProperties at all: expected no refusal, got {neither:?}"
        );
    }
}
