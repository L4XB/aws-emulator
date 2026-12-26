// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the rule it read is pinned, over a wider set of inputs,
//! by the suite that replaced it.
//!
//! What it held: a replication group's delete releasing every elastic network interface its
//! nodes held, so the cache subnet group, the subnets, the security group and the VPC those
//! interfaces sat in all delete afterwards — over three rows (a primary alone, a primary with a
//! replica, a keyspace partitioned over two shards).
//!
//! `ec2_elasticache_torn_down_cache_estate_releases_its_network.rs` beside it reads that same
//! rule over a superset of those inputs and of those reads: its rows span the same three
//! replication-group shapes (and one with its traffic encrypted), a STANDALONE cluster taken
//! away by `DeleteCacheCluster`, and a cache subnet group that never held a node; it asserts one
//! interface per cache node while the cache is there — found through Amazon EC2's own interface
//! inventory, as this suite did — the occupied subnet refused `DependencyViolation` with its own
//! sentence while the cache occupies it, no interface left once the cache is gone, and then every
//! subnet, the internet gateway, the route table, the security group and the VPC deleting on the
//! FIRST pass, with the VPC's owner no longer reporting it.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside the
//! link budget the x86-64 release is measured against: a narrower reading of a rule another suite
//! already reads in full is code that binary pays for and nothing in it buys.
