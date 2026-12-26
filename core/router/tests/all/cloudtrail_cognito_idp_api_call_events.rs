// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one serving service's driving of a channel rule its siblings
//! pin, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! It drove the `AWS API Call via CloudTrail` fan-out for Amazon Cognito user-pool calls: a
//! trail of the Region logging management events, the account's default bus carrying each
//! served control-plane call as `source` `aws.cognito-idp` with the CloudTrail record as
//! `detail`, and an EventBridge rule handing the matching envelopes to its Amazon SQS target.
//! Both halves of what it drove are read without this target:
//!
//! * the CHANNEL itself — that every served management call is published onto the default bus
//!   of the Region its record is filed in, with the envelope fields a pattern may pin and the
//!   `requestParameters` clauses that reach into the record — is
//!   [`crate::cloudtrail_api_call_events_by_region`] (a GLOBAL service and a REGIONAL one, two
//!   Regions, the read/write classes a selector admits),
//!   [`crate::cloudtrail_dynamodb_api_call_events`],
//!   [`crate::cloudtrail_multi_region_trail_api_call_events`] and
//!   [`crate::cloudtrail_management_event_rule_state`] (which rules each class of event
//!   reaches, by the rule's own `State`);
//! * what a Cognito user-pool call's own record CARRIES — which operations are recorded, under
//!   which `eventName` and read/write kind, and which members their records never carry — is
//!   `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/tests/all/management_event_recording.rs`,
//!   whose test target links that crate alone, and the records of that service are still read
//!   back over the assembled router by the sibling
//!   [`crate::cloudtrail_cognito_idp_unsigned_sign_in_audit`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. One more serving service's
//! driving of a rule other suites already span is where that reach is bought most cheaply,
//! which is why this directory already keeps husks of exactly that kind. It asserts nothing, on
//! purpose, and is to be removed by any change that can delete a path.
