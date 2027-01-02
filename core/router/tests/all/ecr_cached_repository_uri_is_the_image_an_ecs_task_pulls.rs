// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the walk it drove is driven, over a wider table, by the
//! crate that runs the container.
//!
//! It read that `Repository$repositoryUri` is an address a client reaches the registry holding
//! the repository at, that the two readings of one value (which registry holds it, and where to
//! dial) hold however the repository came to exist, and that a reference composed on the value
//! — including one under the `ecrRepositoryPrefix` of a pull through cache rule — is one an
//! Amazon ECS task really pulls. Every service it mounted (Amazon ECS, Amazon ECR and IAM, over
//! one engine) is reachable from the Amazon ECS crate's own test binary, and that crate's
//! `tests/all/cached_image_task_runs_while_its_program_waits.rs` already drives the same three
//! services through the same walk — the rule created, the address Amazon ECR published for the
//! cache repository, the reference composed on it and on the registry host AWS publishes, the
//! pull that mints the cache repository, and what the task then reports — over more spellings,
//! more upstream repositories and tags, and both orders of creating the cache repository. The
//! multi-Region and multi-partition half of the published address is read where that address is
//! composed, by
//! `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/tests/all/repository_registry_uri.rs`
//! and its `published_registry_address.rs` beside it, each of which crosses the holding Region
//! with the endpoint a reader arrived on and then pulls at the value.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second driving of
//! a rule those suites already pin is that budget spent twice. The next change to touch it
//! should delete it.
