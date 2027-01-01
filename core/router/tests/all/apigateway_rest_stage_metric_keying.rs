// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of a deployed REST stage's request
//! telemetry, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it held: a stage whose methods an `AWS_PROXY` Lambda integration answered, with every
//! request's `Count`, error counter (the class's 1 and the other class's published 0),
//! `Latency` and `IntegrationLatency` read back out of CloudWatch's own store under the
//! `AWS/ApiGateway` namespace keyed by `ApiName` and by `ApiName` with `Stage` — over the
//! status class the handler answered with, the depth of the path that matched the greedy proxy
//! resource and a different request count per row — beside reads keyed by every OTHER
//! dimension set, which hold no datapoint of a REST api's traffic.
//!
//! Who holds that rule now: [`crate::apigateway_stage_request_metrics`], which states the same
//! publication — one `Count`, one of each error counter with the published zero, one `Latency`
//! sample and one `IntegrationLatency` sample for a request an integration answered, in that
//! namespace under those two dimension sets — and drives it over the status class the stage
//! answered with (a success, a client error, a server error, and a refusal the api words
//! itself), how many requests each row drives, whether a deployed method served the request at
//! all, which stage of the api served it, whether that stage turns
//! `MethodSetting$metricsEnabled` on for the method, and a stage the api does not hold. Every
//! assertion there reads the outcome back through CloudWatch's own reader too, and its second
//! test drives the chain the series exist for: an alarm over one stage's `5XXError` crossing
//! into `ALARM` and recording that crossing.
//!
//! What is knowingly given up, stated plainly rather than claimed away: the NEGATIVE half this
//! file drove — that a read keyed by the `{ApiId, Stage}` pair an HTTP API's series use, by the
//! id alone, or by either slot filled with the other's value holds nothing of a REST api's
//! traffic — and the observations taken over a method whose integration really RAN, whose
//! `IntegrationLatency` is therefore a measurement of a relayed call rather than of an answer
//! the gateway made itself. The sibling states that sample as part of its rule and publishes the
//! same two name-keyed sets; what no longer runs is the reading that NO other set answers.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace and every router suite, and the x86-64 release refuses to
//! link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release, and the gate refuses every fix until that reach
//! comes down. A second driving of a rule a sibling already pins over a wider table is where
//! the reach is bought most cheaply, which is why so many files beside this one are husks too.
//! It asserts nothing, on purpose, and is to be removed by any change that can delete a path.
