// SPDX-License-Identifier: CC0-1.0

//! What a MULTI-NODE PARALLEL job's BODY declares: which node range applies to a node, and the
//! container that node runs.
//!
//! `NodeProperties$nodeRangeProperties` is "a list of node ranges and their properties that are
//! associated with a multi-node parallel job" and `NodeRangeProperty$container` is "the container
//! details for the node range", so what ONE node of such a job does is declared by the range
//! covering its index. The node JOBS those declarations are run as are [`super::node_jobs`]'.

use super::*;

use crate::ops::types::NodeRangeProperty;

/// How many `nodeRangeProperties` entries one body is read over.
///
/// This emulator's OWN bound on a caller-filled list the model bounds nowhere: every read of a
/// multi-node body walks the entries to find the one that applies to a node, so what one
/// registration may make every later read cost is capped here. Far above the handful of ranges a
/// multi-node job divides its nodes into.
const MAX_READ_NODE_RANGES: usize = 64;

/// The node range entry of `properties` whose properties apply to the node `index`: the LAST
/// entry whose `targetNodes` covers it (see below), and `None` when no entry covers it at all.
///
/// `NodeRangeProperty$targetNodes` is "the range of nodes, using node index values. A range of
/// `0:3` indicates nodes with index values of `0` through `3`. If the starting range value is
/// omitted (`:n`), then `0` is used to start the range. If the ending range value is omitted
/// (`n:`), then the highest possible node index is used to end the range … You can nest node
/// ranges (for example, `0:10` and `4:5`). In this case, the `4:5` range properties override the
/// `0:10` properties" — so a node index may be covered by several entries and the last one
/// covering it is the one whose properties apply.
fn node_range_for(properties: &NodeProperties, index: i32) -> Option<&NodeRangeProperty> {
    properties
        .node_range_properties
        .iter()
        .take(MAX_READ_NODE_RANGES)
        .rfind(|range| node_range_covers(&range.target_nodes, index, properties.num_nodes))
}

/// Whether the `targetNodes` expression `stated` covers the node `index` of a body with
/// `num_nodes` nodes, as that member documents the form: `a:b`, `:b` (from the first node) and
/// `a:` (to the highest node index), and a bare index for an expression naming one node.
fn node_range_covers(stated: &str, index: i32, num_nodes: i32) -> bool {
    let stated = stated.trim();
    let highest = num_nodes.saturating_sub(1).max(0);
    let bound = |value: &str, fallback: i32| -> Option<i32> {
        let value = value.trim();
        if value.is_empty() {
            return Some(fallback);
        }
        value.parse::<i32>().ok()
    };
    let (first, last) = match stated.split_once(':') {
        Some((from, to)) => (bound(from, 0), bound(to, highest)),
        None => (bound(stated, 0), bound(stated, highest)),
    };
    match (first, last) {
        (Some(first), Some(last)) => index >= first && index <= last,
        _ => false,
    }
}

/// The container the node `index` of a multi-node body RUNS, as a [`ContainerDetail`] — and
/// `None` for a node whose range declares no container of either kind.
///
/// The range that applies to that node ([`node_range_for`]) declares its work, through whichever
/// member it carries: its own `container` ("the container details for the node range"), else the
/// `ecsProperties` task it states, read the way every other job whose body is such a task is read
/// ([`super::task_run_container`]).
pub(super) fn node_container_for(
    properties: &NodeProperties,
    index: i32,
) -> Option<ContainerDetail> {
    let range = node_range_for(properties, index)?;
    if let Some(container) = range.container.as_ref() {
        return effective_container(Some(container), None);
    }
    range.ecs_properties.as_ref().and_then(task_run_container)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node range covering `target_nodes` whose container runs `command`.
    fn range(target_nodes: &str, command: &str) -> NodeRangeProperty {
        NodeRangeProperty {
            target_nodes: target_nodes.to_string(),
            container: Some(ContainerProperties {
                image: Some("public.ecr.aws/amazonlinux/amazonlinux:2023".to_string()),
                command: Some(vec![command.to_string()]),
                ..ContainerProperties::default()
            }),
            ..NodeRangeProperty::default()
        }
    }

    /// A body of `num_nodes` nodes whose main node is `main_node`, over `ranges`.
    fn properties(num_nodes: i32, main_node: i32, ranges: Vec<NodeRangeProperty>) -> NodeProperties {
        NodeProperties {
            num_nodes,
            main_node,
            node_range_properties: ranges,
        }
    }

    /// The command the node `index` would run, as one string.
    fn run_command(properties: &NodeProperties, index: i32) -> Option<String> {
        node_container_for(properties, index)
            .and_then(|container| container.command)
            .map(|command| command.join(" "))
    }

    /// RULE: the container a node runs is the one the node range that applies to ITS index
    /// declares, with a nested range overriding the wider one it sits inside.
    ///
    /// The rows differ along what the rule generalises over: how the range is written (`a:b`,
    /// `:b`, `a:`, a bare index), which node is read, how many ranges the body divides its nodes
    /// into and whether a nested range covers that node.
    #[test]
    fn each_nodes_range_declares_what_that_node_runs() {
        // (case, the body, the node read, the command its run must be performed from)
        let rows: Vec<(&str, NodeProperties, i32, Option<&str>)> = vec![
            (
                "one node, the whole range",
                properties(1, 0, vec![range("0:0", "main")]),
                0,
                Some("main"),
            ),
            (
                "one node, the range written as a bare index",
                properties(1, 0, vec![range("0", "main")]),
                0,
                Some("main"),
            ),
            (
                "four nodes, the main node's own range",
                properties(4, 0, vec![range("0:0", "main"), range("1:3", "worker")]),
                0,
                Some("main"),
            ),
            (
                "four nodes, a worker's range",
                properties(4, 0, vec![range("0:0", "main"), range("1:3", "worker")]),
                2,
                Some("worker"),
            ),
            (
                "an open start, which begins at the first node",
                properties(4, 0, vec![range(":1", "main"), range("2:3", "worker")]),
                1,
                Some("main"),
            ),
            (
                "an open end, which runs to the highest node index",
                properties(4, 3, vec![range("0:0", "worker"), range("1:", "main")]),
                3,
                Some("main"),
            ),
            (
                "a nested range overriding the wider one",
                properties(11, 4, vec![range("0:10", "worker"), range("4:5", "main")]),
                4,
                Some("main"),
            ),
            (
                "a node outside the nested range, which keeps the wider one",
                properties(11, 4, vec![range("0:10", "worker"), range("4:5", "main")]),
                6,
                Some("worker"),
            ),
            (
                "a node no range covers",
                properties(4, 3, vec![range("0:1", "worker")]),
                3,
                None,
            ),
            ("no ranges at all", properties(2, 0, Vec::new()), 0, None),
        ];

        for (case, body, index, expected) in rows {
            let performed = run_command(&body, index);
            assert_eq!(
                performed.as_deref(),
                expected,
                "case {case}: expected node {index}'s run to be performed from {expected:?}, got \
                 {performed:?}"
            );
        }
    }
}
