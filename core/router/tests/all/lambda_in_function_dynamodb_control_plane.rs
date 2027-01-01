// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the CONTROL-PLANE half of a running function's own DynamoDB
//! calls, kept because `automod` declares one module per `.rs` file under `tests/all/` and
//! this target refuses a file it cannot declare.
//!
//! What it held: a managed `python3.x` handler that imports the SDK and makes a control-plane
//! call on a table (describe, update, tag, back up, delete) as a session of the function's
//! execution role, refused `AccessDeniedException` naming the assumed-role session, the IAM
//! action and the table's ARN where no document in force allows it — and served where one
//! does — with each row also asserting the invocation carried no `X-Amz-Function-Error`, so a
//! probe that never ran could not pass for a policy decision. One row carried the action set
//! the published SAM `DynamoDBCrudPolicy` shorthand expands to.
//!
//! Where the rule stays pinned, as this suite's own header stated before it was retired: the
//! sibling `lambda_in_function_dynamodb_authorization` pins the SAME rule — a running
//! function's SDK call decided against the policies in force on its execution role, the
//! refusal naming the session, the action and the resource, and the refused call changing
//! nothing — for the ITEM operations, and asserts the same "the probe actually ran" half per
//! row. What is NOT retained, stated plainly: the control-plane actions as the operations
//! under that rule, and the `DynamoDBCrudPolicy` action set as one row of it.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite that runs a managed
//! runtime per row, over a rule a sibling already pins, is where that reach is bought most
//! cheaply. The fixer tool set that wrote this can write a file but not remove one; the next
//! change able to delete a path should delete it.
