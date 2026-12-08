// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `UpdateChannelReadMarker`: the instant an identity last marked a
//! channel as read.
//!
//! RULE under test: the write records the instant of the call on the CALLING identity's own
//! membership of the addressed channel, so
//! `DescribeChannelMembershipForAppInstanceUser` and
//! `ListChannelMembershipsForAppInstanceUser` report it as that membership's
//! `ReadMarkerTimestamp` and no other membership's; a caller that holds no membership of the
//! channel — one that never joined it, one whose membership was removed, one banned out of
//! it, and one addressing a channel this store never minted — is refused with the modelled
//! 403 and nothing is written.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — and every answer is computed from the one persisted channel
//! store: what `CreateChannel`, `CreateChannelMembership` and this write left there is what
//! the membership views report.
//!
//! The tables span what the rule generalises over: both `ChannelMode` values, both
//! `ChannelPrivacy` values, both `ChannelMembershipType` values, both identity kinds an app
//! instance owns (`AppInstanceUser` and `AppInstanceBot`), an ELASTIC channel beside one
//! with no `ElasticChannelConfiguration`, and every way the write can be refused.

use serde_json::{json, Value};

use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, BOT, CREATOR, MEMBER, OUTSIDER};
use crate::channel_messaging::encode;

/// The `Message` every authorization refusal of this service carries.
const INSUFFICIENT_ACCESS: &str = "You do not have sufficient access to perform this action.";
/// The `Message` a caller BANNED from the channel it addresses is refused with.
const BANNED: &str = "App instance user is banned from Channel.";
/// The `Message` an `x-amz-chime-bearer` that names no app instance identity is refused
/// with.
const INVALID_BEARER: &str =
    "An invalid app instance user ARN was supplied for the x-amz-chime-bearer HTTP header.";
/// The `Message` a `ChannelArn` member that names anything but a channel is refused with.
const INVALID_CHANNEL_ARN: &str = "An invalid Channel ARN was supplied for the input parameter.";

/// Call `UpdateChannelReadMarker`, which is bound to `PUT
/// /channels/{ChannelArn}/readMarker` and carries no body
/// (`smithy_query(query="operation", operation="UpdateChannelReadMarker")`).
async fn mark_read(emulator: &Emulator, bearer: &str, channel: &str) -> Reply {
    emulator
        .call(
            bearer,
            "PUT",
            &format!("/channels/{}/readMarker", encode(channel)),
            None,
        )
        .await
}

/// Call `DescribeChannelMembershipForAppInstanceUser`, one of the two readers of the
/// membership view the marker is reported in.
async fn describe(emulator: &Emulator, bearer: &str, channel: &str, user: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels/{}?scope=app-instance-user-membership&app-instance-user-arn={}",
                encode(channel),
                encode(user)
            ),
            None,
        )
        .await
}

/// Call `ListChannelMembershipsForAppInstanceUser`, the other reader of that view: it
/// reports the SAME row for every channel the identity is a part of.
async fn list(emulator: &Emulator, bearer: &str, user: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels?scope=app-instance-user-memberships&app-instance-user-arn={}",
                encode(user)
            ),
            None,
        )
        .await
}

/// The `ReadMarkerTimestamp` the channel-scoped read reports for `user`'s membership of
/// `channel`, and `None` when the row carries none.
async fn reported_marker(
    emulator: &Emulator,
    case: &str,
    bearer: &str,
    channel: &str,
    user: &str,
) -> Option<f64> {
    let reply = describe(emulator, bearer, channel, user).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the membership read must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMembership"]["AppInstanceUserMembershipSummary"]["ReadMarkerTimestamp"]
        .as_f64()
}

/// Add `member` to `channel` as the channel's creator — its first moderator, the one role
/// that may add a member of either membership type.
async fn join(emulator: &Emulator, case: &str, channel: &str, member: &str, kind: &str) {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/memberships", encode(channel)),
            Some(&json!({ "MemberArn": member, "Type": kind })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case:?}: CreateChannelMembership must answer 201, got {} {:?}",
        reply.status, reply.body
    );
}

/// Create a channel as [`CREATOR`], with `elastic` as its `ElasticChannelConfiguration` when
/// the case names one, and answer its ARN.
async fn channel(
    emulator: &Emulator,
    case: &str,
    token: &str,
    mode: &str,
    privacy: &str,
    elastic: Option<Value>,
) -> String {
    let mut body = json!({
        "AppInstanceArn": APP_INSTANCE,
        "Name": case,
        "Mode": mode,
        "Privacy": privacy,
        "ClientRequestToken": token,
    });
    if let Some(elastic) = elastic {
        body["ElasticChannelConfiguration"] = elastic;
    }
    let created = emulator.call(CREATOR, "POST", "/channels", Some(&body)).await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateChannel must answer 201, got {} {:?}",
        created.status, created.body
    );
    created.body["ChannelArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateChannel must return a ChannelArn"))
        .to_string()
}

/// One `ElasticChannelConfiguration`, inside the bounds the model admits
/// (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`:
/// `MaximumSubChannels` min 2, `TargetMembershipsPerSubChannel` min 2,
/// `MinimumMembershipPercentage` range 1..40).
fn elastic_configuration() -> Value {
    json!({
        "MaximumSubChannels": 2,
        "TargetMembershipsPerSubChannel": 2,
        "MinimumMembershipPercentage": 40,
    })
}

/// RULE: the write records the instant of the call on the CALLING identity's own membership
/// of the addressed channel, both readers of the membership view report it, a later write
/// moves it, and no other identity's membership of the same channel gains one.
///
/// The rows span both `ChannelMode` values, both `ChannelPrivacy` values, both
/// `ChannelMembershipType` values, both identity kinds an app instance owns, and an ELASTIC
/// channel beside one with no `ElasticChannelConfiguration`.
#[tokio::test]
async fn the_write_records_the_callers_own_marker_and_both_readers_report_it() {
    let cases = [
        (
            "unrestricted public, DEFAULT membership, an AppInstanceUser",
            "UNRESTRICTED",
            "PUBLIC",
            "DEFAULT",
            MEMBER,
            None,
        ),
        (
            "unrestricted private, HIDDEN membership, an AppInstanceUser",
            "UNRESTRICTED",
            "PRIVATE",
            "HIDDEN",
            MEMBER,
            None,
        ),
        (
            "restricted public, HIDDEN membership, an AppInstanceBot",
            "RESTRICTED",
            "PUBLIC",
            "HIDDEN",
            BOT,
            None,
        ),
        (
            "restricted private, DEFAULT membership, an AppInstanceBot",
            "RESTRICTED",
            "PRIVATE",
            "DEFAULT",
            BOT,
            None,
        ),
        (
            "an elastic channel, whose memberships live in sub-channels",
            "UNRESTRICTED",
            "PUBLIC",
            "DEFAULT",
            MEMBER,
            Some(elastic_configuration()),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, mode, privacy, kind, member, elastic)) in cases.into_iter().enumerate() {
        let channel = channel(
            &emulator,
            case,
            &format!("marker-{index}"),
            mode,
            privacy,
            elastic,
        )
        .await;
        join(&emulator, case, &channel, member, kind).await;

        // Nothing has marked the channel read yet, so the membership carries no marker: the
        // assertions below would agree trivially without this.
        assert_eq!(
            reported_marker(&emulator, case, member, &channel, member).await,
            None,
            "case {case:?}: a membership nothing marked as read must report no \
             ReadMarkerTimestamp"
        );

        let marked = mark_read(&emulator, member, &channel).await;
        assert_eq!(
            marked.status, 200,
            "case {case:?}: the write must answer 200, got {} {:?}",
            marked.status, marked.body
        );
        assert_eq!(
            marked.body["ChannelArn"].as_str(),
            Some(channel.as_str()),
            "case {case:?}: the write must answer with the channel it marked, got {:?}",
            marked.body
        );

        let first = reported_marker(&emulator, case, member, &channel, member).await;
        let first = first.unwrap_or_else(|| {
            panic!("case {case:?}: the marked membership must report a ReadMarkerTimestamp")
        });

        // The listing of every channel the identity is a part of reports the SAME row, so
        // one projection answers both readers.
        let listing = list(&emulator, member, member).await;
        assert_eq!(
            listing.status, 200,
            "case {case:?}: the listing must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        let listed = listing.body["ChannelMemberships"]
            .as_array()
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row["ChannelSummary"]["ChannelArn"].as_str() == Some(&channel))
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the listing must report the marked channel, got {:?}",
                    listing.body
                )
            });
        assert_eq!(
            listed["AppInstanceUserMembershipSummary"]["ReadMarkerTimestamp"].as_f64(),
            Some(first),
            "case {case:?}: the read and the listing must report the same \
             ReadMarkerTimestamp ({first}), got {:?}",
            listed
        );

        // The marker is the CALLER's own: the creator's membership of the same channel still
        // carries none, so nothing channel-wide was written.
        assert_eq!(
            reported_marker(&emulator, case, CREATOR, &channel, CREATOR).await,
            None,
            "case {case:?}: another identity's membership of the marked channel must report \
             no ReadMarkerTimestamp"
        );

        // Marking the channel read again MOVES the marker to the later instant rather than
        // adding a second one: the two calls can land in the same millisecond, so the
        // requirement is that it never goes backwards.
        let again = mark_read(&emulator, member, &channel).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: marking the channel read again must answer 200, got {} {:?}",
            again.status, again.body
        );
        let second = reported_marker(&emulator, case, member, &channel, member)
            .await
            .unwrap_or_else(|| {
                panic!("case {case:?}: the membership must still report a ReadMarkerTimestamp")
            });
        assert!(
            second >= first,
            "case {case:?}: marking the channel read again must not move the marker back \
             from {first}, got {second}"
        );
    }
}

/// RULE: the marker lives on the MEMBERSHIP, so a membership the channel no longer holds
/// takes its marker with it and one created afterwards starts unmarked.
///
/// The rows span the two ways a membership leaves a channel: its member is REMOVED, and its
/// member is BANNED out of it (the ban is then deleted, so the member can rejoin).
#[tokio::test]
async fn a_membership_created_after_the_marked_one_starts_unmarked() {
    let emulator = Emulator::new();
    for (index, (case, ban_out)) in [
        ("the member is removed from the channel", false),
        ("the member is banned out of the channel", true),
    ]
    .into_iter()
    .enumerate()
    {
        let channel = channel(
            &emulator,
            case,
            &format!("marker-regained-{index}"),
            "UNRESTRICTED",
            "PUBLIC",
            None,
        )
        .await;
        join(&emulator, case, &channel, MEMBER, "DEFAULT").await;
        let marked = mark_read(&emulator, MEMBER, &channel).await;
        assert_eq!(
            marked.status, 200,
            "case {case:?}: the write must answer 200, got {} {:?}",
            marked.status, marked.body
        );
        assert!(
            reported_marker(&emulator, case, MEMBER, &channel, MEMBER)
                .await
                .is_some(),
            "case {case:?}: the marked membership must report a ReadMarkerTimestamp"
        );

        if ban_out {
            let banned = emulator
                .call(
                    CREATOR,
                    "POST",
                    &format!("/channels/{}/bans", encode(&channel)),
                    Some(&json!({ "MemberArn": MEMBER })),
                )
                .await;
            assert_eq!(
                banned.status, 201,
                "case {case:?}: CreateChannelBan must answer 201, got {} {:?}",
                banned.status, banned.body
            );
            let unbanned = emulator
                .call(
                    CREATOR,
                    "DELETE",
                    &format!(
                        "/channels/{}/bans/{}",
                        encode(&channel),
                        encode(MEMBER)
                    ),
                    None,
                )
                .await;
            assert_eq!(
                unbanned.status, 204,
                "case {case:?}: DeleteChannelBan must answer 204, got {} {:?}",
                unbanned.status, unbanned.body
            );
        } else {
            let removed = emulator
                .call(
                    CREATOR,
                    "DELETE",
                    &format!(
                        "/channels/{}/memberships/{}",
                        encode(&channel),
                        encode(MEMBER)
                    ),
                    None,
                )
                .await;
            assert_eq!(
                removed.status, 204,
                "case {case:?}: DeleteChannelMembership must answer 204, got {} {:?}",
                removed.status, removed.body
            );
        }

        join(&emulator, case, &channel, MEMBER, "DEFAULT").await;
        assert_eq!(
            reported_marker(&emulator, case, MEMBER, &channel, MEMBER).await,
            None,
            "case {case:?}: a membership created after the marked one was dropped must report \
             no ReadMarkerTimestamp"
        );
    }
}

/// RULE: a caller with no membership of the addressed channel has no marker of its own to
/// move, so the write is refused with the modelled 403 and nothing is written; a member of
/// the request that cannot name the kind it addresses is refused on the input before any
/// channel is resolved.
///
/// The rows span every way the write can be refused: an identity that never joined the
/// channel, an identity whose membership was removed, a caller BANNED from the channel, a
/// PRIVATE channel the caller is not in, a channel ARN this store never minted, a
/// `ChannelArn` that names an identity rather than a channel, and an `x-amz-chime-bearer`
/// that names no identity at all.
#[tokio::test]
async fn a_caller_with_no_membership_of_the_channel_is_refused() {
    let emulator = Emulator::new();

    // A channel the caller may read but never joined.
    let public = channel(
        &emulator,
        "a public channel",
        "marker-refusal-public",
        "UNRESTRICTED",
        "PUBLIC",
        None,
    )
    .await;

    // A channel whose member was REMOVED from it.
    let removed = channel(
        &emulator,
        "a channel a member left",
        "marker-refusal-removed",
        "UNRESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    join(&emulator, "the member about to leave", &removed, MEMBER, "DEFAULT").await;
    let left = emulator
        .call(
            CREATOR,
            "DELETE",
            &format!(
                "/channels/{}/memberships/{}",
                encode(&removed),
                encode(MEMBER)
            ),
            None,
        )
        .await;
    assert_eq!(
        left.status, 204,
        "DeleteChannelMembership must answer 204, got {} {:?}",
        left.status, left.body
    );

    // A channel its member is BANNED from.
    let banned_out = channel(
        &emulator,
        "a channel with a banned member",
        "marker-refusal-ban",
        "UNRESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    join(&emulator, "the member about to be banned", &banned_out, MEMBER, "DEFAULT").await;
    let ban = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/bans", encode(&banned_out)),
            Some(&json!({ "MemberArn": MEMBER })),
        )
        .await;
    assert_eq!(
        ban.status, 201,
        "CreateChannelBan must answer 201, got {} {:?}",
        ban.status, ban.body
    );

    // A PRIVATE channel, which only its own members and moderators can even read.
    let private = channel(
        &emulator,
        "a private channel",
        "marker-refusal-private",
        "UNRESTRICTED",
        "PRIVATE",
        None,
    )
    .await;

    // A channel ARN of the right shape that this store never minted.
    let unminted = format!("{APP_INSTANCE}/channel/never-created");

    for (case, bearer, addressed, status, code, message) in [
        (
            "an identity that never joined the channel",
            OUTSIDER,
            public.clone(),
            403,
            "ForbiddenException",
            INSUFFICIENT_ACCESS,
        ),
        (
            "an identity whose membership was removed",
            MEMBER,
            removed.clone(),
            403,
            "ForbiddenException",
            INSUFFICIENT_ACCESS,
        ),
        (
            "a caller banned from the channel",
            MEMBER,
            banned_out.clone(),
            403,
            "ForbiddenException",
            BANNED,
        ),
        (
            "a private channel the caller is not in",
            OUTSIDER,
            private.clone(),
            403,
            "ForbiddenException",
            INSUFFICIENT_ACCESS,
        ),
        (
            "a channel ARN this store never minted",
            CREATOR,
            unminted.clone(),
            403,
            "ForbiddenException",
            INSUFFICIENT_ACCESS,
        ),
        (
            "a ChannelArn that names an identity rather than a channel",
            CREATOR,
            MEMBER.to_string(),
            400,
            "BadRequestException",
            INVALID_CHANNEL_ARN,
        ),
        (
            "a bearer that names a channel rather than an identity",
            &public,
            public.clone(),
            401,
            "UnauthorizedClientException",
            INVALID_BEARER,
        ),
    ] {
        let reply = mark_read(&emulator, bearer, &addressed).await;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected HTTP {status}, got {} {:?}",
            reply.status, reply.body
        );
        assert!(
            reply.error_code().ends_with(code),
            "case {case:?}: expected the modelled {code}, got {:?}",
            reply.error_code()
        );
        assert_eq!(
            reply.error_message(),
            message,
            "case {case:?}: wrong Message, got {:?}",
            reply.body
        );
    }

    // No refusal wrote a marker: the membership the removed member regains, and the
    // creator's own membership of the channel the outsider addressed, both still report
    // none.
    assert_eq!(
        reported_marker(
            &emulator,
            "the creator of the channel an outsider addressed",
            CREATOR,
            &public,
            CREATOR
        )
        .await,
        None,
        "a refused write must leave the channel's memberships unmarked"
    );
    join(&emulator, "the member rejoining", &removed, MEMBER, "DEFAULT").await;
    assert_eq!(
        reported_marker(
            &emulator,
            "the member whose refused write addressed its old membership",
            MEMBER,
            &removed,
            MEMBER
        )
        .await,
        None,
        "a refused write must leave the rejoined membership unmarked"
    );
}
