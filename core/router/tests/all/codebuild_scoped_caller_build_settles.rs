// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate's own suites pin in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: a build started by a SCOPED CALLER on the built binary — a session STS vended
//! against an identity policy naming one project — walking its phases to a terminal `StatusType`
//! with `buildComplete` true, `endTime` set and `currentPhase` `COMPLETED`, and making its own
//! `s3:PutObject` as the project's service role so a grant written over
//! `${codebuild:projectArn}` lands the output under that project's prefix.
//!
//! Who holds that rule: the CodeBuild crate's own suites, over the same operations and the same
//! four services on one engine — the phase walk and the terminal status through its
//! `tests/all/project_build_lifecycle.rs` harness, and the build's own `s3:PutObject` made AS the
//! project's service role, judged against that role's documents and the destination bucket's
//! policy, in `tests/all/artifact_upload_authorization.rs`; the identity-policy half (a session
//! scoped to one project admitting that project's `StartBuild` and refusing its sibling's until it
//! is granted too) is the IAM and STS suites' own, over the same documents.
//!
//! What is knowingly given up: the harness, not the rule — the same run driven behind the
//! started binary's front door, where each request's signature is verified, which
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`] and the other started-binary suites of
//! this directory still drive, and which the merge gate's own boot-and-serve check exercises on
//! every submit.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A second driving of a rule the owning crates already
//! pin is where that reach is bought most cheaply, which is why this directory already keeps
//! husks of exactly that kind. It asserts nothing, on purpose, and is to be removed by any change
//! that can delete a path.
