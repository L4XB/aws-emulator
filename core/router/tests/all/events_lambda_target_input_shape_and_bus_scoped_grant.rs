// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! dependencies mount — EventBridge and Lambda, which it registered itself rather than taking
//! from the assembled router — so it now lives there, in
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/lambda_target_input_shape_and_bus_scoped_grant.rs`,
//! with every row and every assertion it carried: what a function target is handed (the whole
//! envelope, the target's constant `Input`, or the part `InputPath` names, and what a target
//! upsert changes), which rule ARN a grant scoped by `aws:SourceArn` admits (the bus segment
//! every bus but `default` carries), and what an `exists` term on a member nested in `detail`
//! decides.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the merge
//! gate measures: a suite whose services one crate already mounts costs that budget nothing
//! when it runs there. `automod` declares it as an empty module, which runs no test.
