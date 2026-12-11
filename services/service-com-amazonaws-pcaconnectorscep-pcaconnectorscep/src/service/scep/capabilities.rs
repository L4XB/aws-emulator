// SPDX-License-Identifier: CC0-1.0

//! `GetCACaps`: which of SCEP's optional capabilities this plane implements.
//!
//! "The response for a GetCACaps message is a list of CA capabilities, in plain text,
//! separated by `<LF>` characters" (RFC 8894 section 3.5.2). A capability is advertised here
//! only where this plane really implements it, because a client reads the list to decide how
//! to send its next message: advertising one that is not served would make the client send a
//! message that is then refused.
//!
//! The three advertised ([`CAPABILITIES`]) are exactly what [`super::enrolment`] and
//! [`super::cert_rep`] do:
//!
//! * `AES` — "CA supports the AES128-CBC encryption algorithm": the answer's
//!   `pkcsPKIEnvelope` is encrypted under AES128-CBC, the algorithm this capability states,
//!   and an enrolment's is read under either AES-CBC algorithm;
//! * `POSTPKIOperation` — "PKIOPeration messages may be sent via HTTP POST", which is the
//!   form this plane reads a message in;
//! * `SHA-256` — "CA supports the SHA-256 hashing algorithm in signatures and message
//!   digests", which is what the `CertRep` is signed under.
//!
//! Every capability RFC 8894 section 3.5.2 defines and this plane does NOT implement is
//! absent: `GetNextCACert` (no next CA certificate is published), `Renewal` (no renewal
//! message is served), `SCEPStandard` (which stands for every mandatory section of that
//! document), `DES3`, `SHA-1`, `SHA-512` and `Update`. A client reads an absent capability as
//! the server not having it, which is what this plane is saying. `SHA-512` is absent for that
//! reason even though a device's own signature is READ under it ([`super::pki_message`]): what
//! a capability states is the algorithm the CA uses, and the CA signs under SHA-256. Reading a
//! message under more algorithms than are advertised costs a device nothing, so the rule binds
//! only what this plane WRITES: every algorithm an answer of this plane names is one of these
//! lines.

use ::aws_smithy_runtime_api::http::Response as RtResponse;

use super::{answered, TEXT_CONTENT_TYPE};

/// The capabilities this plane implements, one per line in the order RFC 8894 section 3.5.2
/// tabulates them. A client reads the lines as a set, so the order is only for a reader.
const CAPABILITIES: &[&str] = &["AES", "POSTPKIOperation", "SHA-256"];

/// Answer `GetCACaps`: the capability list, as plain text with one capability per line.
pub(super) fn get_ca_caps() -> RtResponse {
    let mut body = String::new();
    for capability in CAPABILITIES {
        body.push_str(capability);
        body.push('\n');
    }
    answered(TEXT_CONTENT_TYPE, body.into_bytes())
}
