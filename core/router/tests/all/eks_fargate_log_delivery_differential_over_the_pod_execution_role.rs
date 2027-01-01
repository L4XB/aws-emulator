// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a SECOND driving of the Fargate log-delivery rule its sibling
//! carries over a wider table.
//!
//! What it held: the differential that proves a Fargate pod's log delivery is decided over the
//! documents in force on the profile's Pod execution role — one role, one cluster, one profile,
//! each row run twice, once while nothing granted the log router's CloudWatch Logs calls (no
//! stream and no event in the destination group) and once after those actions were put on the
//! SAME role (every line of the next pod delivered, the earlier pod's lines still undelivered,
//! because the grant is not retroactive), over the `restartPolicy` the pod is admitted under,
//! the status its program exits with and how many of its containers write.
//!
//! Where that rule is asserted now: [`crate::eks_fargate_pod_logs_reach_cloudwatch_logs`], which
//! drives the same four-service wiring — Amazon EKS placing the pod on its profile's capacity and
//! running its containers, CloudWatch Logs holding the group, the streams and the events, IAM
//! holding the documents in force on the Pod execution role, and Amazon EC2 holding the private
//! subnets the profile runs in — over a wider table: how the stream is named, who provisions the
//! destination group, whether the output's `Match` takes the pod's records, how many containers
//! write, and the Pod execution role the delivery is made as, INCLUDING the role whose grant was
//! withheld and then given. The configuration half — what the `aws-logging` ConfigMap of the
//! `aws-observability` namespace names, and which `[OUTPUT]` section takes which records — stays
//! pinned by the owning crate's own
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/fargate_log_router_configuration.rs`,
//! and the pod's own run on that capacity by `kubernetes_fargate_pod_run.rs` beside it; that a
//! grant in force on a role is what decides a call made as it is IAM's own rule, pinned by IAM's
//! crate.
//!
//! Why it holds no item rather than keeping its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule a sibling already carries over a wider
//! table is where that reach is bought most cheaply, which is the same trade the hundreds of
//! husks beside this file record. It asserts nothing, on purpose.
//!
//! The file stays because `automod` declares one module per `.rs` file beside it and the tooling
//! that emptied this one cannot remove a file; the next change to touch this directory should
//! delete it.
