// SPDX-License-Identifier: CC0-1.0

//! WHICH Regions a meeting may be created in — the closed list the model states on
//! `MediaRegion`, applied here once for the two operations that create a meeting.
//!
//! `CreateMeetingRequest$MediaRegion` and `CreateMeetingWithAttendeesRequest$MediaRegion`
//! both document the Regions a meeting is available in, by name and exhaustively
//! ("Available values: …", plus the two Amazon Web Services GovCloud (US) ones —
//! `smithy_query(query="doc",shape="CreateMeetingRequest",member="MediaRegion")`). The
//! `MediaRegion` SHAPE carries neither an enum nor a `@pattern` (it is `string, length
//! 2..64`, `smithy_query(query="shape",shape="MediaRegion")`), so the boundary validator
//! admits any 2..64 byte string and this module is what applies the documented list —
//! exactly as [`super::external_identifier_refusal`] applies the documented rules of the
//! caller-supplied external identifiers of the same request.
//!
//! The list is read as ONE set, whichever Region the endpoint the call was signed for is
//! in: the documentation names the GovCloud values as the ones available there, not as a
//! value the Region of the call makes admissible or not, and the Region of the endpoint is
//! what a meeting's ARN names rather than what scopes its media (see
//! [`super::meeting_arn`]).

use super::*;

/// The input member of both creates the documented list is stated on.
pub const MEDIA_REGION_MEMBER: &str = "MediaRegion";

/// The Regions a meeting may be created in, in the order and spelling the model's own
/// documentation lists them: the "Available values" of
/// `CreateMeetingRequest$MediaRegion`, then the Amazon Web Services GovCloud (US) values
/// of the sentence after it
/// (`smithy_query(query="doc",shape="CreateMeetingRequest",member="MediaRegion")`, which
/// `CreateMeetingWithAttendeesRequest$MediaRegion` repeats word for word).
///
/// The list is CLOSED: a Region it does not name is not one this service places media in,
/// however well-formed the value looks.
pub const AVAILABLE_MEDIA_REGIONS: &[&str] = &[
    "af-south-1",
    "ap-northeast-1",
    "ap-northeast-2",
    "ap-south-1",
    "ap-southeast-1",
    "ap-southeast-2",
    "ca-central-1",
    "eu-central-1",
    "eu-north-1",
    "eu-south-1",
    "eu-west-1",
    "eu-west-2",
    "eu-west-3",
    "sa-east-1",
    "us-east-1",
    "us-east-2",
    "us-west-1",
    "us-west-2",
    "us-gov-east-1",
    "us-gov-west-1",
];

/// Whether `value` is one of the Regions [`AVAILABLE_MEDIA_REGIONS`] names.
///
/// Compared exactly: a Region name is lower case as the documentation writes it and as
/// every AWS Region is spelled, and — unlike the reserved prefix of the external
/// identifiers, whose documentation says "Case insensitive." — nothing documents another
/// casing of a Region name as naming that Region.
pub fn is_available_media_region(value: &str) -> bool {
    AVAILABLE_MEDIA_REGIONS.contains(&value)
}

/// How a request naming a Region outside the documented list in `member` is refused.
///
/// The sentence is FIXED text for this error class apart from the INPUT MEMBER it names —
/// which tells the caller which member it supplied was the offending one — and the
/// documented values, listed as the documentation lists them, which tell it what is
/// available. No value of the request is in it, which is how the two refusals of the
/// sibling member beside it are worded as well.
pub fn media_region_problem(member: &str) -> String {
    format!(
        "Validation error for {member}, value must be one of '{}'.",
        AVAILABLE_MEDIA_REGIONS.join(", ")
    )
}

/// `None` when `value` names a Region a meeting may be created in, or the modelled
/// refusal when it is outside the documented list.
///
/// One function for both creates, so neither can place a meeting's media in a Region the
/// other refuses.
pub fn media_region_refusal(member: &str, value: &str) -> Option<BadRequestException> {
    (!is_available_media_region(value)).then(|| bad_request(media_region_problem(member)))
}
