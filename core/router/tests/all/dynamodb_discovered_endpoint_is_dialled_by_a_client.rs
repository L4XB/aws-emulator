// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its in-process
//! sibling pins, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held, as one leg of [`crate::cfn_deployed_pipeline_on_a_started_emulator`]: a client
//! that feeds the authority `DescribeEndpoints` announces straight back into its endpoint resolver
//! and re-targets every later request at it keeps reaching this emulator, over the same state —
//! the control-plane listing, the control-plane read of one table, a data-plane write, the
//! data-plane read of what that write stored, and discovery itself announcing the same authority
//! again.
//!
//! Who holds the rule: the owning crate's
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/endpoint_discovery.rs`
//! pins the VALUE — one endpoint, the `host[:port]` this emulator publishes, never a name in a
//! zone AWS publishes its own endpoints in, unmoved by the endpoint a request arrives on or the
//! Region it addresses — as this file's own note said. That the announced authority is one this
//! process ACCEPTS a connection on is what every other started-binary suite of this directory
//! relies on in order to make any call at all, and what the merge gate's own boot-and-serve check
//! exercises on every submit.
//!
//! What is knowingly given up: the dialling of that value by a re-targeted client in one run.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, and the gate
//! refuses every fix until it is smaller. A second driving of a rule a sibling already pins is
//! where that reach is bought most cheaply, which is why this directory already keeps husks of
//! exactly that kind. It asserts nothing, on purpose, and is to be removed by any change that can
//! delete a path.
