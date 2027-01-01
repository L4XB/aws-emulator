// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! dependencies mount — EventBridge, Lambda and Amazon SQS, which it registered itself
//! rather than taking from the assembled router — so it now lives there, in
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/lambda_target_runs_the_handler.rs`,
//! with every row and every assertion it carried: a rule's Lambda target handover leaves a
//! QUEUED asynchronous invocation on the function, and Lambda itself drains that queue, so
//! no entry stays `Queued` once its attempt is due. The wait for the created function to
//! settle is a poll loop there rather than the fixed sleep it was here.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the merge
//! gate measures: a suite whose services one crate already mounts costs that budget nothing
//! when it runs there. `automod` declares it as an empty module, which runs no test.
