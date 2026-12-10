// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It stood the container CI/CD chain up out of the fixtures two suites beside it already keep
//! ([`crate::cicd_chain_rollout_settles_on_its_built_image`] for the build half and
//! [`crate::ecs_alb_serves_its_awsvpc_tasks_container`] for the load-balanced topology) and
//! waited on each documented state of it a second time. Both suites poll those same states to
//! their terminal values on the way to their own assertions, so the settling this file re-drove
//! is already what they depend on.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The probes of this
//! directory are where that reach is bought most cheaply. It asserts nothing, on purpose.
