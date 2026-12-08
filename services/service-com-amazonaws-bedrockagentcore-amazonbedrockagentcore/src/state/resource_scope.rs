// SPDX-License-Identifier: CC0-1.0

//! WHERE a resource an ARN-spelled identifier names lives, against where this endpoint is.
//!
//! `MemoryId` admits either the bare id or the
//! `arn:<partition>:bedrock-agentcore:<region>:<account>:memory/<id>` spelling (source:
//! smithy_query query="operation" operation="CreateEvent"), and an ARN states the REGION and
//! the PARTITION of the resource it names. A request is answered by one regional endpoint, so
//! an identifier naming a resource of another Region — or of another partition — addresses
//! nothing this endpoint serves: it is refused rather than resolved against the local
//! resource of the same name.
//!
//! RECORDED: the same memory ARN rewritten to a foreign Region, and to a foreign partition,
//! is refused `ValidationException` with the two sentences below; the bare-id spelling states
//! neither, so it names a resource of this endpoint and is never refused here.
//!
//! The rule is the IDENTIFIER's, not one operation's, so every call of this plane that takes
//! a `memoryId` asks this before it resolves anything.

use ::service_common::arn;

/// The ARN partition of a Region label: the partition every Region of that family belongs
/// to.
///
/// AWS partitions its Regions by label prefix — the China Regions are `cn-`, the GovCloud
/// Regions `us-gov-`, the two ISO families `us-iso-` and `us-isob-` — and every other label
/// belongs to the commercial partition. That is the same mapping `MemoryId`'s own pattern
/// admits in its partition alternative (`aws|aws-cn|aws-us-gov`).
#[must_use]
pub fn partition_of_region(region: &str) -> &'static str {
    const PARTITION_PREFIXES: [(&str, &str); 4] = [
        ("cn-", "aws-cn"),
        ("us-gov-", "aws-us-gov"),
        ("us-isob-", "aws-iso-b"),
        ("us-iso-", "aws-iso"),
    ];
    PARTITION_PREFIXES
        .into_iter()
        .find_map(|(prefix, partition)| region.starts_with(prefix).then_some(partition))
        .unwrap_or(DEFAULT_ARN_PARTITION)
}

/// The partition of every Region that belongs to no other one: the commercial partition.
pub const DEFAULT_ARN_PARTITION: &str = "aws";

/// How AWS refuses a request whose resource ARN names another Region than the endpoint it
/// was sent to: both Regions, the resource's first.
///
/// Fixed text around the two values, which are the Region the ARN states and the Region this
/// endpoint serves — not the identifier itself, because what the caller has to change is
/// where it addressed the call or which resource it named.
#[must_use]
pub fn cross_region_refusal(resource_region: &str, endpoint_region: &str) -> String {
    format!(
        "Cross-region calls are not supported. Resource region '{resource_region}' does not \
         match the target service region '{endpoint_region}'."
    )
}

/// How AWS refuses a request whose resource ARN names another partition, read exactly as
/// [`cross_region_refusal`] is.
#[must_use]
pub fn cross_partition_refusal(resource_partition: &str, endpoint_partition: &str) -> String {
    format!(
        "Cross-partition calls are not supported. Resource partition '{resource_partition}' \
         does not match the target service partition '{endpoint_partition}'."
    )
}

/// The refusal an identifier earns when it is ARN-spelled and names a resource outside the
/// endpoint `endpoint_region` serves, and `None` for one this endpoint can serve.
///
/// A bare identifier names no Region and no partition, so it is this endpoint's by
/// construction. An ARN-spelled one is read by this tree's one ARN parse
/// ([`::service_common::arn::parse`]); a value that is no well-formed ARN names no foreign
/// resource either — whether it names anything at all is the resolution's own question, and
/// the identifier's own `@pattern` is applied at the request boundary.
///
/// The PARTITION is answered first: a resource in another partition is in another Region
/// too, and AWS names the partition in that case rather than the Region.
#[must_use]
pub fn arn_outside_endpoint_refusal(identifier: &str, endpoint_region: &str) -> Option<String> {
    let parsed = arn::parse(identifier)?;
    let endpoint_partition = partition_of_region(endpoint_region);
    if parsed.partition != endpoint_partition {
        return Some(cross_partition_refusal(parsed.partition, endpoint_partition));
    }
    (parsed.region != endpoint_region)
        .then(|| cross_region_refusal(parsed.region, endpoint_region))
}

/// The refusal the `memoryId` a request addresses earns at the endpoint the request
/// reached, and `None` for an identifier that endpoint serves.
///
/// The endpoint's Region is the one the request was signed for
/// ([`super::request_region`]), which is the Region this emulator answers as; the partition
/// follows from it ([`partition_of_region`]). Every call of the memory plane asks this of
/// its own `memoryId`, so no two of them take a different set of spellings.
#[must_use]
pub fn memory_id_outside_endpoint(
    parts: &::http::request::Parts,
    memory_id: &str,
) -> Option<String> {
    arn_outside_endpoint_refusal(memory_id, &super::request_region(parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a Region belongs to the partition its label's family names.
    #[test]
    fn a_region_belongs_to_the_partition_of_its_family() {
        // (case, the Region label, the partition it belongs to)
        let rows = [
            ("a commercial Region", "us-east-1", "aws"),
            ("another commercial Region", "eu-central-1", "aws"),
            ("a China Region", "cn-north-1", "aws-cn"),
            ("a GovCloud Region", "us-gov-west-1", "aws-us-gov"),
            ("an ISO Region", "us-iso-east-1", "aws-iso"),
            ("an ISO-B Region", "us-isob-east-1", "aws-iso-b"),
            ("a label of no family", "ap-southeast-4", "aws"),
        ];
        for (case, region, expected) in rows {
            let partition = partition_of_region(region);
            assert_eq!(
                partition, expected,
                "case {case:?}: expected {region} in {expected}, got {partition}"
            );
        }
    }

    /// RULE: an ARN-spelled identifier is served only by the endpoint of its own Region and
    /// partition; a bare identifier is served by whichever endpoint it was sent to.
    #[test]
    fn only_an_arn_of_this_endpoints_region_and_partition_is_served() {
        const ENDPOINT: &str = "us-east-1";
        let local = "arn:aws:bedrock-agentcore:us-east-1:123456789012:memory/demo-memory-0123456789";
        let other_region =
            "arn:aws:bedrock-agentcore:eu-west-2:123456789012:memory/demo-memory-0123456789";
        let other_partition =
            "arn:aws-us-gov:bedrock-agentcore:us-gov-west-1:123456789012:memory/demo-memory-0123456789";

        // (case, the identifier, the refusal it earns at an `us-east-1` endpoint)
        let rows: [(&str, &str, Option<String>); 5] = [
            ("the bare id", "demo-memory-0123456789", None),
            ("an ARN of this endpoint's own Region", local, None),
            (
                "an ARN of another Region",
                other_region,
                Some(cross_region_refusal("eu-west-2", ENDPOINT)),
            ),
            (
                "an ARN of another partition",
                other_partition,
                Some(cross_partition_refusal("aws-us-gov", "aws")),
            ),
            (
                "a value that is no ARN at all",
                "not-an-arn:memory/demo-memory-0123456789",
                None,
            ),
        ];
        for (case, identifier, expected) in rows {
            let refusal = arn_outside_endpoint_refusal(identifier, ENDPOINT);
            assert_eq!(
                refusal, expected,
                "case {case:?}: expected {expected:?}, got {refusal:?}"
            );
        }
    }

    /// RULE: the endpoint side of each sentence is the endpoint's own Region and partition,
    /// so the same ARN is refused differently depending on where it was sent.
    #[test]
    fn the_sentence_names_the_endpoint_the_call_reached() {
        let identifier =
            "arn:aws:bedrock-agentcore:us-east-1:123456789012:memory/demo-memory-0123456789";
        let at_other_region = arn_outside_endpoint_refusal(identifier, "eu-west-2");
        assert_eq!(
            at_other_region,
            Some(cross_region_refusal("us-east-1", "eu-west-2")),
            "expected the eu-west-2 endpoint to name itself, got {at_other_region:?}"
        );
        let at_other_partition = arn_outside_endpoint_refusal(identifier, "us-gov-west-1");
        assert_eq!(
            at_other_partition,
            Some(cross_partition_refusal("aws", "aws-us-gov")),
            "expected the GovCloud endpoint to name its partition, got {at_other_partition:?}"
        );
    }
}
