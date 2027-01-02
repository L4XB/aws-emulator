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
//! Who holds that rule now: API Gateway's own crate, which drives what a stage publishes for
//! each request it answered — one `Count`, one of each error counter with the published zero,
//! one `Latency` sample and, for a request an integration answered, one `IntegrationLatency`
//! sample, in that namespace under those two name-keyed dimension sets — and the per-method
//! `MethodSetting$metricsEnabled` opt-in, over the services it mounts itself; and CloudWatch's
//! own crate, which drives what its readers report of a published series and what an alarm over
//! one does. The sibling [`crate::apigateway_stage_request_metrics`], which held the same
//! publication in this target, is a husk beside this one for the same reason.
//!
//! What is knowingly given up, stated plainly rather than claimed away: the NEGATIVE half this
//! file drove — that a read keyed by the `{ApiId, Stage}` pair an HTTP API's series use, by the
//! id alone, or by either slot filled with the other's value holds nothing of a REST api's
//! traffic — and the observations taken over a method whose integration really RAN, whose
//! `IntegrationLatency` is therefore a measurement of a relayed call rather than of an answer
//! the gateway made itself.
//!
//! Why it is empty rather than deleted: this crate's one integration-test target links every
//! service crate of the workspace and every router suite, and the x86-64 release refuses to
//! link a binary whose code reaches further than the limit the merge gate measures — a binary
//! that does not link blocks every release, and the gate refuses every fix until that reach
//! comes down. A second driving of a rule the owning crate already pins over a wider table is
//! where the reach is bought most cheaply, which is why so many files beside this one are husks
//! too. It asserts nothing, on purpose, and is to be removed by any change that can delete a
//! path.
