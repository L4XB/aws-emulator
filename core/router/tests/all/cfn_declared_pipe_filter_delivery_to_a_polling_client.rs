// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving that put TWO rules together, each of which a named
//! sibling already carries, retired so this crate's one integration-test target stays inside the
//! link budget the x86-64 release is measured against: the merge gate refuses every fix while
//! that budget is exceeded, and a suite's compiled code is what exceeds it.
//!
//! What it held: a CloudFormation-declared `AWS::Pipes::Pipe` whose `SourceParameters.
//! FilterCriteria` admits exactly the records its pattern matches, collected the way a client
//! collects them — a `ReceiveMessage` long poll with each message deleted as it is read.
//!
//! Where each half is read now, in this crate: `cloudformation_deployed_pipe_filter_lambda_target`
//! spans the clause forms a declared pattern takes, and
//! `cfn_declared_pipe_delivery_whatever_the_template_states` spans the template's own language —
//! the YAML body with short-form intrinsics and a block-scalar handler — for a declaration with no
//! `FilterCriteria`; `cfn_generated_name_pipe_filter_delivery` spans the names a FILTERED
//! declaration states. What this file added was the two together (a `FilterCriteria` declared in a
//! YAML body, read by a long-polling consumer), a COMBINATION of axes those suites each pin on
//! their own.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
