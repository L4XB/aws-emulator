// SPDX-License-Identifier: CC0-1.0

//! VPC origin routing is local to the embedded engine and cannot dial an unregistered address.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::service::vpc_origin_tls as transport;

#[test]
fn opting_in_changes_only_the_selected_engine() {
    let a = engine::InMemoryEngine::new();
    let b = engine::InMemoryEngine::new();
    assert!(!transport::enabled(&a));
    transport::enable(&a);
    assert!(transport::enabled(&a));
    assert!(!transport::enabled(&b));
    assert!(transport::drain(&a).is_empty());
}

#[test]
fn an_unregistered_address_cannot_be_opened() {
    let engine = engine::InMemoryEngine::new();
    let result=transport::register(&engine,transport::Listener{
        arn:"arn:aws:elasticloadbalancing:us-east-1:000000000000:loadbalancer/app/catalog/0000000000000000",
        authority:"127.0.0.1:7777",
        port:443,
        dns_name:"catalog.example.test",
        root_pem:"",
        leaf_pem:"",
    });
    assert_eq!(result, Err("unregistered"));
    assert!(!transport::enabled(&engine));
}
