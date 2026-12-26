// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the six Amazon GameLift Servers game-hosting ESTATE types a CloudFormation template
//! may declare — the alias, the custom location, the fleet, the game session queue, the
//! matchmaking rule set and the matchmaking configuration — over the two services whose
//! agreement the rule needs on one engine: that a declaration is deployed by CALLING the service
//! that owns the type, that the stack publishes the identity and the ARN that service answered,
//! that deleting the stack takes the resource away there, and that a declaration the type's
//! schema, CloudFormation's pre-create existence check or the owning service itself refuses rolls
//! the stack back with that refusal rather than with a template-format error.
//!
//! It now lives in the crate that OWNS those resources, at
//! `services/service-com-amazonaws-gamelift-gamelift/tests/all/cloudformation_declared_estate.rs`,
//! where that crate's `tests/all/main.rs` picks it up with nothing to declare. Its rows, its rule
//! and its assertions moved with it unchanged; CloudFormation is mounted on the one engine there
//! as a `[dev-dependency]`, the way that crate already mounts Amazon EC2 Auto Scaling, Amazon EC2,
//! Amazon S3, the token service, Amazon SNS and Amazon SQS beside GameLift, and the XML element
//! readers it needs are that crate's own `tests/all/aws_query_wire.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory at once, and the x86-64
//! release refuses to link a binary whose compiled code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A suite that needs no started
//! binary, and whose services a service crate can mount itself, is what moves out of this target
//! first. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a file should delete it.
