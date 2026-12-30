// SPDX-License-Identifier: CC0-1.0

//! A subnet mapping can name an allocation even when EC2 cannot supply a public address.

use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::{
    ops::types::SubnetMapping, state::availability_zone_records,
};
use std::collections::HashMap;

fn addresses(
    ids: &[Option<&str>],
    public: &[(&str, &str)],
) -> Vec<(String, Option<String>, Option<String>)> {
    let mappings: Vec<_> = ids
        .iter()
        .enumerate()
        .map(|(i, id)| SubnetMapping {
            subnet_id: Some(format!("subnet-{i}")),
            allocation_id: id.map(str::to_owned),
            ..Default::default()
        })
        .collect();
    let inventory: HashMap<_, _> = public
        .iter()
        .map(|(id, ip)| (id.to_string(), ip.to_string()))
        .collect();
    availability_zone_records(&[], &mappings, "us-east-1", None, &inventory)
        .iter()
        .map(|zone| {
            let item = zone.to_shape();
            let list = item.load_balancer_addresses.unwrap();
            assert!(list.len() <= 1);
            let address = list.into_iter().next().unwrap_or_default();
            (
                zone.subnet_id.clone(),
                address.allocation_id,
                address.ip_address,
            )
        })
        .collect()
}

#[test]
fn joins_by_id_instead_of_position() {
    let rows = addresses(
        &[Some("b"), Some("a")],
        &[("a", "192.0.2.1"), ("b", "192.0.2.2")],
    );
    assert_eq!(
        rows,
        vec![
            (
                "subnet-0".into(),
                Some("b".into()),
                Some("192.0.2.2".into())
            ),
            (
                "subnet-1".into(),
                Some("a".into()),
                Some("192.0.2.1".into())
            ),
        ]
    );
}

#[test]
fn never_fills_an_unbound_zone_from_an_unrelated_allocation() {
    let rows = addresses(&[None, Some("a")], &[("b", "192.0.2.2")]);
    assert_eq!(rows[0], ("subnet-0".into(), None, None));
    assert_eq!(rows[1], ("subnet-1".into(), Some("a".into()), None));
}

#[test]
fn replacement_mapping_has_no_stale_address() {
    let inventory = &[("a", "192.0.2.1"), ("b", "192.0.2.2")];
    let before = addresses(&[Some("a")], inventory);
    let after = addresses(&[Some("b")], inventory);
    assert_eq!(before[0].2.as_deref(), Some("192.0.2.1"));
    assert_eq!(after[0].2.as_deref(), Some("192.0.2.2"));
}
