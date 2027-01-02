// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its in-process
//! sibling states and SPANS, kept because `automod` declares one module per `.rs` file under
//! `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held, as one leg of [`crate::cfn_deployed_pipeline_on_a_started_emulator`]: a bucket
//! whose notification configuration carries an `EventBridgeConfiguration` publishing every object
//! creation onto the default bus as `source` `aws.s3` / `detail-type` `Object Created`, naming the
//! API that created the object in `detail.reason` (`PutObject` for a `PUT`, `POST Object` for a
//! browser form `POST`), so a rule whose pattern pins one reason receives that path's creations
//! alone.
//!
//! Who holds that rule: [`crate::s3_form_post_upload_routes_by_event_bridge_reason`], which states
//! and spans it on a router assembled inside the test process, over both creation paths and both
//! ways a client addresses a bucket root — as this file's own note said.
//!
//! What is knowingly given up: the harness, and two observables of it — the form `POST` carrying
//! no `Authorization` header at all, which the started binary's own front door attributes to a
//! service, and what the withheld queue REPORTS it holds once the delivered envelope has arrived.
//! The front door's attribution of an unsigned request is still driven by the started-binary
//! suites of this directory and by the merge gate's own boot-and-serve check on every submit.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A second driving of a rule a sibling already spans is
//! where that reach is bought most cheaply, which is why this directory already keeps husks of
//! exactly that kind. It asserts nothing, on purpose, and is to be removed by any change that can
//! delete a path.
