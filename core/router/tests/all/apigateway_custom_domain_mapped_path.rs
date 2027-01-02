// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every axis it drove is pinned by the crate that owns
//! custom domain names, over tables at least as wide, in a test target that links that crate
//! rather than every service crate of the workspace.
//!
//! It asked what a request addressed to a REST api's custom domain name is served by, over the
//! endpoint type of the record (regional and edge-optimized), the spelling of the host (the
//! domain name, the address the record published, and each carried in the reserved data-plane
//! path namespace), the base path the mapping answers under (a named one and `(none)`) and the
//! credential the request carried (one the account published, and none at all). Where each of
//! those now reads:
//!
//! * WHICH host addresses a record — the name itself, the name with a port, the `host:port` a
//!   regional record publishes, the distribution name an edge-optimized one publishes, and each
//!   carried in the reserved path namespace — is the table
//!   `a_record_is_addressed_by_its_name_or_by_the_address_it_published` in
//!   `services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke/custom_domain_arrival/tests.rs`,
//!   which spans that axis in full, edge-optimized records included;
//! * the SERVING of a mapped path end to end on the address the record published, across the
//!   api's own endpoint, the record's name and the reserved path namespace, under both base-path
//!   spellings and across five credentials (the key this emulator published, a wrong secret, a
//!   signature over another path, a mis-scoped scope, and none at all), is that crate's
//!   `tests/all/custom_domain_arrival.rs`;
//! * an `AWS_IAM` method reached on a custom domain name — served for a request carrying a
//!   credential and refused `403` for one carrying none — is that crate's
//!   `tests/all/custom_domain_mapped_iam_method.rs`;
//! * the certificate the record presents, brought in through Certificate Manager and ISSUED
//!   against a challenge published through Route 53's own `ChangeResourceRecordSets`, is that
//!   crate's `tests/all/regional_custom_domain_front_door.rs` and
//!   `tests/all/issued_certificate_fronts_a_mutual_tls_domain.rs`, which dial the published
//!   address with a real TLS client;
//! * what a record PUBLISHES for a caller's own DNS record to target, and what a Route 53 alias
//!   pointed at it resolves to, is pinned by that crate's
//!   `tests/all/regional_endpoint_host_publication.rs` and
//!   `tests/all/regional_endpoint_hosted_zone.rs` beside Route 53's own
//!   `tests/all/alias_address_answers.rs` and `tests/all/alias_served_plane_address_family.rs`,
//!   as the sibling [`crate::apigateway_custom_domain_dns_alias`] records.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every router suite of the workspace, and its compiled code has to stay
//! inside the size ceiling the x86-64 release links under: a binary that does not link blocks
//! every release, and a second driving of rules the owning crate already pins is where that
//! reach is bought most cheaply. `automod` declares one module per `.rs` file under
//! `tests/all/`, so the path is kept and declares an empty module, which runs no test; the next
//! change able to delete a path should delete it.
