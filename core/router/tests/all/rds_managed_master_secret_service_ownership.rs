// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a third driving of rules the OWNING crates pin over wider
//! tables.
//!
//! What it held: that the Secrets Manager secret Amazon RDS manages for a resource's master
//! user password is reported as the OWNING SERVICE's (`DescribeSecretResponse$OwningService`),
//! that a caller's own `PutSecretValue` or `DeleteSecret` on it is refused with
//! `InvalidRequestException` and changes nothing, and that a secret a CALLER created is owned
//! by nobody and takes both of those calls.
//!
//! Each of those rules stays asserted, over tables wider than the rows that stood here, by the
//! crates that own the two halves — every one of them mounting Secrets Manager and KMS beside
//! the RDS service over ONE engine, exactly as the assembled router mounts them, so the hop RDS
//! makes to mint the secret is dispatched through that same router there too:
//!
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/managed_secret_service_ownership.rs`
//!   — the reserved name, the `OwningService` id and the AWS-applied tag naming the resource,
//!   over the kinds of resource, the engines, and whether the create or a later modify turned
//!   management on, with a caller's own secret as the other side of the rule;
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/managed_secret_direct_write_refusal.rs`
//!   — the refusal of a caller's `PutSecretValue` and `DeleteSecret`, that the credentials are
//!   unchanged afterwards, and that RDS's own rotation and its turning management off still
//!   take effect, over the kinds of resource, the engines and the key the secret is encrypted
//!   under;
//! * `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/managed_secret_listing_reports_its_owner.rs`
//!   — the LISTING's own projection of that fact: the entry of the managed secret names the
//!   service that created it, beside the entry of a secret the caller created, which names
//!   none;
//! * `services/service-com-amazonaws-secretsmanager-secretsmanager/tests/all/secret_service_owned_writes.rs`
//!   — every operation that changes an owned secret refused and the secret left as it was,
//!   beside the same call on a secret the account owns, over the owning services and the
//!   operations.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release, so a third copy of rules the
//! owning crates already pin is what goes first. The fixer tool set that wrote this can write a
//! file but not remove one; `automod` declares it as an empty module, which runs no test, and
//! the next change able to delete a path should delete it.
