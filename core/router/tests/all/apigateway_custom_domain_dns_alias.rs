// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every half of the rule it drove is pinned by the crate
//! that owns it, in a test target that links that crate rather than every service crate of the
//! workspace.
//!
//! It asked what a Route 53 `A` ALIAS record set pointed at a REGIONAL custom domain name
//! resolves to, over how deep the aliased name sits under its zone and the `securityPolicy` the
//! record carries. Where each half now reads:
//!
//! * that `DomainName$regionalDomainName` is the `host:port` of the socket this emulator serves
//!   the record on, with the NAME API Gateway's own form gives that endpoint kept beside it for
//!   a caller's own DNS record to target, is
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/regional_endpoint_host_publication.rs`
//!   and `tests/all/regional_custom_domain_front_door.rs`, which dials that very address with a
//!   real TLS client, beside the unit table
//!   `a_record_is_addressed_by_its_name_or_by_the_address_it_published`
//!   (`src/service/invoke/custom_domain_arrival/tests.rs`); the hosted zone an alias to it has to
//!   name is that crate's `tests/all/regional_endpoint_hosted_zone.rs`;
//! * that an alias whose target names a `host:port` an emulated plane is served at is answered
//!   with that ADDRESS — in each address family, with and without a port, in either case and
//!   with or without the trailing dot, for each queried type, and through an alias chain — is
//!   `services/service-com-amazonaws-route53-awsdnsv20130401/tests/all/alias_address_answers.rs`
//!   and its sibling `tests/all/alias_served_plane_address_family.rs`, whose rows name a REST
//!   custom domain's `regionalDomainName` as the very case they generalise;
//! * that a request arriving at that front door for a host no statement of the record answers is
//!   refused `403` is that API Gateway crate's
//!   `tests/all/custom_domain_refusal_body_terminator.rs`, which reads the refused status, body
//!   and exception class off the published address byte for byte.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a binary that does not link blocks
//! every release, and a second driving of rules the owning crates already pin is where that
//! reach is bought most cheaply. `automod` declares one module per `.rs` file under
//! `tests/all/`, so the path is kept and declares an empty module, which runs no test; the next
//! change able to delete a path should delete it.
