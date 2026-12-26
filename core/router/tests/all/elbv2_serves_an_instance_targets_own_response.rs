// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the instance-target data-plane differential, whose every leg is
//! pinned by the crates that own them.
//!
//! The suite that stood here launched an instance with user data that starts a server, registered
//! it as an `instance` target of an Application Load Balancer (and, in one row, of a Network Load
//! Balancer), and read what the client handed the published address gets back — the TARGET's own
//! status and bytes, and the load balancer's own `502` for a guest whose program started no server
//! at all. Each of its legs is asserted, with more rows than it carried:
//!
//! * the FORWARD to an `instance` target and the answer it produces — the target's own status,
//!   media type and bytes for the root document, for another document of the same root and for a
//!   path the root holds nothing at (the TARGET's own `404`), however the registration names the
//!   target (its instance id, its private address), plus the load balancer's own `502` for an
//!   instance running no server and for a port its server does not listen on — by
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/alb_instance_target.rs`,
//!   which mounts Amazon EC2 beside Elastic Load Balancing v2 on one engine, drives both services
//!   through their own APIs, and takes its last case over a REAL connection DIALLED to the address
//!   the load balancer published;
//! * WHICH user-data program forms leave a server listening at all — the distribution's package
//!   started through the init system, the same for the other packaged server, and the
//!   interpreter's own HTTP server module on the port and directory it names — by
//!   `services/service-com-amazonaws-ec2-amazonec2/tests/all/instance_guest_web_server.rs`, which
//!   is the crate that owns what a guest runs;
//! * the VERDICT a registration whose port nothing answers on settles at, which this suite read
//!   beside its last row, by that same load-balancing crate's
//!   `tests/all/unhealthy_verdict_takes_its_run_of_checks.rs` and
//!   `tests/all/instance_target_health_check_port.rs`;
//! * the BODY of the `502` itself — the load balancer's own error page, which is what tells a
//!   client the load balancer rather than the target answered — by that crate's
//!   `tests/all/own_error_page.rs`;
//! * a published address serving a launched INSTANCE over the assembled router, which is the
//!   composition this suite stood for, by [`crate::asg_published_alb_address_serves_its_launched_instance`]
//!   and [`crate::asg_registered_target_health_verdicts`], and the published address of a Network
//!   Load Balancer by that crate's `tests/all/published_address_by_family_and_scheme.rs`.
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A suite whose
//! every leg is pinned in a crate that links the services that leg needs is where that reach is
//! bought without losing coverage, which is the trade the sibling husks of this directory record.
//! It asserts nothing, on purpose.
