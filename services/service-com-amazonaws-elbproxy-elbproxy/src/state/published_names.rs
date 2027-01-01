// SPDX-License-Identifier: CC0-1.0

//! The reading this file held — a NAME minted per proxy, recorded in the register every resolver
//! of this emulator asks ([`::service_common::published_resource_names`]) so that the name a
//! proxy published resolved to the address this process is served at — is withdrawn.
//!
//! A proxy publishes no name of its own any more: `dnsName` carries the host this emulator is
//! REACHED at (`super::published_dns_name`), which every resolver already answers, because a
//! resolver answers the single label RFC 6761 reserves for the loopback interface rather than
//! labels prepended to it — so a client OUTSIDE this process reached nothing at all by the
//! minted name, whatever this emulator's own register answered for it. There is therefore no
//! per-proxy name left for a register to answer, and nothing is recorded in it.

// Intentionally empty: the module is kept so the reading above is recorded where the minting it
// accompanied lives.
