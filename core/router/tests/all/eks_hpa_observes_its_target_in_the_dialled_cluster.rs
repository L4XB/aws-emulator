// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty.
//!
//! The rule this suite drove — a `HorizontalPodAutoscaler` reports the replicas its target
//! RUNS rather than the count its spec asks for — is pinned in the owning crate's own suite,
//! `services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/kubernetes_autoscalers.rs`,
//! and the assembled-emulator prefix it needs (a cluster whose node group's instances register
//! as its Ready nodes, with an add-on settling `ACTIVE` and its workload converging on them) is
//! pinned by `eks_addon_configuration_runs_in_the_dialled_cluster.rs` beside it.
//!
//! This test binary links every service crate and every suite of this directory and stands at
//! its link ceiling, so no further suite is added to it here.
