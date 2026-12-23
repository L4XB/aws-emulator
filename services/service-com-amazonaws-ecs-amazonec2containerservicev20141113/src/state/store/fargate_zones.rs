// SPDX-License-Identifier: CC0-1.0

//! Spread new Fargate service placements. This does not migrate existing tasks.

use super::*;

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Resolve a task-local subnet before minting the ENI. The service and
    /// deployment retain the original list. Count pending placements too,
    /// including those already made in this scheduling pass.
    pub(super) fn spread_fargate_task(
        &self,
        service: &ServiceRecord,
        network: &mut NetworkConfiguration,
    ) {
        let Some(vpc) = network.awsvpc_configuration.as_mut() else {
            return;
        };
        if vpc.subnets.len() < 2 {
            return;
        }
        let zones = vpc
            .subnets
            .iter()
            .map(|subnet| {
                self.subnet_placements
                    .get(subnet.as_str())
                    .map(|p| p.availability_zone.as_str())
            })
            .collect::<Option<Vec<_>>>();
        // Preserve the existing fallback while subnet metadata is incomplete.
        let Some(zones) = zones else { return };
        let tasks = self.service_tasks(service);
        let occupied = tasks
            .iter()
            .filter(|t| {
                t.cluster_arn == service.cluster_arn
                    && t.desired_status == STATUS_RUNNING
                    && t.last_status != STATUS_STOPPED
            })
            .filter_map(|t| t.availability_zone.as_deref());
        if let Some(index) = least_loaded(&zones, occupied) {
            vpc.subnets.swap(0, index);
        }
    }
}

/// One bucket per zone, even when multiple configured subnets share a
/// zone. Input order breaks ties deterministically.
fn least_loaded<'a>(zones: &[&str], occupied: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut counts = std::collections::HashMap::<&str, usize>::new();
    for zone in occupied {
        *counts.entry(zone).or_default() += 1;
    }
    zones
        .iter()
        .enumerate()
        .min_by_key(|(_, zone)| counts.get(**zone).copied().unwrap_or_default())
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::least_loaded;

    #[test]
    fn spread_by_zone_then_break_ties_in_configuration_order() {
        let zones = ["b", "b", "a"];
        assert_eq!(least_loaded(&zones, [].into_iter()), Some(0));
        assert_eq!(least_loaded(&zones, ["b"].into_iter()), Some(2));
        assert_eq!(least_loaded(&zones, ["b", "a"].into_iter()), Some(0));
        assert_eq!(
            least_loaded(&zones, ["b", "b", "a", "other"].into_iter()),
            Some(2)
        );
        assert_eq!(least_loaded(&["a", "a"], ["a"].into_iter()), Some(0));
        assert_eq!(least_loaded(&[], ["a"].into_iter()), None);
    }
}
