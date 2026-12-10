// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `DescribeChannelModeratedByAppInstanceUser`: ONE channel read by
//! the moderation an app instance identity holds on it.
//!
//! RULE under test: the read reports the channel the request addresses as `ListChannels`
//! summarises it — exactly the row `ListChannelsModeratedByAppInstanceUser` reports for
//! that channel — exactly while this service holds a moderator record of the named
//! identity on it, and refuses with the modelled 403 when the caller may not read the
//! channel or the identity moderates none of it.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the
//! wire in, restJson1 response out — and every answer is computed from the one persisted
//! channel store: what `CreateChannel`, `CreateChannelModerator`, `DeleteChannelModerator`
//! and `CreateChannelBan` wrote is what this read reports.
//!
//! Each table spans what the rule generalises over: both `ChannelMode` values, both
//! `ChannelPrivacy` values, both identity kinds an app instance owns (`AppInstanceUser` and
//! `AppInstanceBot`), the two ways moderation is held (a channel's creator, its first
//! moderator, and an identity promoted afterwards), every way such a read can be refused,
//! and every way an ARN-typed member can fail to name the kind it addresses.

use serde_json::Value;

use crate::channel_membership::{
    APP_INSTANCE, BANNED, BOT, CREATOR, Emulator, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER, Reply,
};
use crate::channel_messaging::encode;
// `CreateChannelModerator` and `DeleteChannelModerator` are driven through the sibling
// suite's readers, so the two suites that read moderation write it the same way.
use crate::moderated_channels_for_app_instance_user::{demote, promote};

/// The `Message` an `x-amz-chime-bearer` that names no app instance identity is refused
/// with.
const INVALID_BEARER: &str =
    "An invalid app instance user ARN was supplied for the x-amz-chime-bearer HTTP header.";
/// The `Message` a value whose resource path names a CHANNEL is refused with where the
/// member it arrived in needs an identity — and the one a `ChannelArn` member that names
/// anything else is refused with.
const INVALID_CHANNEL_ARN: &str = "An invalid Channel ARN was supplied for the input parameter.";
/// The `Message` a value that names no resource in this service's app-instance scope at all
/// is refused with.
const INVALID_ARN: &str = "An invalid ARN was supplied for the input parameter.";
/// The `Message` a value inside that scope that names the wrong kind is refused with.
const INVALID_APP_INSTANCE_USER_ARN: &str =
    "An invalid app instance user ARN was supplied for the input parameter.";

/// Call `DescribeChannelModeratedByAppInstanceUser`, which is bound to `GET
/// /channels/{ChannelArn}?scope=app-instance-user-moderated-channel` with the identity in
/// the query string (`smithy_query(query="operation",
/// operation="DescribeChannelModeratedByAppInstanceUser")`).
async fn describe(emulator: &Emulator, bearer: &str, channel: &str, user: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels/{}?scope=app-instance-user-moderated-channel&app-instance-user-arn={}",
                encode(channel),
                encode(user)
            ),
            None,
        )
        .await
}

/// The listing of every channel one identity moderates, driven through the sibling suite's
/// reader so the read of ONE channel is asserted against the same request a client makes
/// there ([`crate::moderated_channels_for_app_instance_user::list`]).
async fn list(emulator: &Emulator, bearer: &str, user: &str) -> Reply {
    crate::moderated_channels_for_app_instance_user::list(emulator, bearer, Some(user), None, None)
        .await
}

/// The row the listing reports for `channel`, so the read of one channel is asserted
/// against the listing of every channel the identity moderates.
fn listed_row(reply: &Reply, channel: &str) -> Option<Value> {
    reply.body["Channels"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|row| row["ChannelSummary"]["ChannelArn"].as_str() == Some(channel))
        })
        .cloned()
}

/// RULE: the read reports the addressed channel's own summary for every kind of channel and
/// every kind of identity that moderates it — and the row it reports is the one the listing
/// reports for that channel.
///
/// The rows span both `ChannelMode` values, both `ChannelPrivacy` values, both identity
/// kinds an app instance owns, and the two ways moderation is held: promoted afterwards, and
/// held from the channel's creation.
#[tokio::test]
async fn the_read_reports_the_channel_the_identity_moderates() {
    let cases = [
        (
            "unrestricted public, a promoted AppInstanceUser",
            "UNRESTRICTED",
            "PUBLIC",
            MEMBER,
            true,
        ),
        (
            "unrestricted private, a promoted AppInstanceBot",
            "UNRESTRICTED",
            "PRIVATE",
            BOT,
            true,
        ),
        (
            "restricted public, a promoted AppInstanceBot",
            "RESTRICTED",
            "PUBLIC",
            BOT,
            true,
        ),
        (
            "restricted private, the creator as first moderator",
            "RESTRICTED",
            "PRIVATE",
            CREATOR,
            false,
        ),
        (
            "unrestricted public, the creator as first moderator",
            "UNRESTRICTED",
            "PUBLIC",
            CREATOR,
            false,
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, mode, privacy, moderator, promoted)) in cases.into_iter().enumerate() {
        let channel = emulator
            .channel(case, &format!("moderated-read-{index}"), mode, privacy)
            .await;
        if promoted {
            promote(&emulator, case, &channel, moderator).await;
        }

        let reply = describe(&emulator, CREATOR, &channel, moderator).await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: the read must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        let row = &reply.body["Channel"];
        assert_eq!(
            row["ChannelSummary"]["ChannelArn"].as_str(),
            Some(channel.as_str()),
            "case {case:?}: wrong ChannelArn on the channel summary, body {:?}",
            reply.body
        );
        assert_eq!(
            row["ChannelSummary"]["Name"].as_str(),
            Some(case),
            "case {case:?}: wrong Name on the channel summary, body {:?}",
            reply.body
        );
        assert_eq!(
            row["ChannelSummary"]["Mode"].as_str(),
            Some(mode),
            "case {case:?}: wrong Mode on the channel summary, body {:?}",
            reply.body
        );
        assert_eq!(
            row["ChannelSummary"]["Privacy"].as_str(),
            Some(privacy),
            "case {case:?}: wrong Privacy on the channel summary, body {:?}",
            reply.body
        );
        // Nothing has sent a message to the channel, which is the only thing that gives its
        // summary a `LastMessageTimestamp`.
        assert!(
            row["ChannelSummary"]["LastMessageTimestamp"].is_null(),
            "case {case:?}: a channel nothing sent a message to must report no \
             LastMessageTimestamp, body {:?}",
            reply.body
        );

        // The listing of every channel the identity moderates reports the SAME row for this
        // channel: one projection answers both. The listing is asked AS the identity,
        // because reading another identity's moderated channels is reserved for an
        // administrator of its app instance — a rule stated on the listing and on no part
        // of this channel-scoped read.
        let listing = list(&emulator, moderator, moderator).await;
        assert_eq!(
            listing.status, 200,
            "case {case:?}: the listing must answer 200, got {} {:?}",
            listing.status, listing.body
        );
        assert_eq!(
            listed_row(&listing, &channel).as_ref(),
            Some(row),
            "case {case:?}: the read and the listing must report the same row, read {:?}, \
             listing {:?}",
            reply.body,
            listing.body
        );

        // The moderator reads its OWN moderation the same way, and the read changes nothing
        // a later reader sees: the same request answers the same way.
        let own = describe(&emulator, moderator, &channel, moderator).await;
        assert_eq!(
            own.status, 200,
            "case {case:?}: the identity must read its own moderation, got {} {:?}",
            own.status, own.body
        );
        let again = describe(&emulator, CREATOR, &channel, moderator).await;
        assert_eq!(
            again.body["Channel"], *row,
            "case {case:?}: a repeated read must report the same row, body {:?}",
            again.body
        );
    }
}

/// RULE: the read follows the moderator records themselves — a channel is reported for an
/// identity from the moment `CreateChannelModerator` writes the record until
/// `DeleteChannelModerator` removes it, and for no identity in between.
///
/// The rows are the three states one identity passes through on one channel, each asserted
/// against the SAME request, so a hardcoded answer cannot pass any two of them.
#[tokio::test]
async fn the_read_follows_the_promotion_and_the_withdrawal() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel(
            "a channel whose moderation changes",
            "moderated-read-churn",
            "UNRESTRICTED",
            "PUBLIC",
        )
        .await;

    let before = describe(&emulator, CREATOR, &channel, MEMBER).await;
    assert_eq!(
        before.status, 403,
        "case {:?}: an identity that moderates nothing must be refused, got {} {:?}",
        "before the promotion", before.status, before.body
    );

    promote(&emulator, "the promotion", &channel, MEMBER).await;
    let during = describe(&emulator, CREATOR, &channel, MEMBER).await;
    assert_eq!(
        during.status, 200,
        "case {:?}: the promoted identity must be reported, got {} {:?}",
        "after the promotion", during.status, during.body
    );
    assert_eq!(
        during.body["Channel"]["ChannelSummary"]["ChannelArn"].as_str(),
        Some(channel.as_str()),
        "case {:?}: wrong ChannelArn, body {:?}",
        "after the promotion",
        during.body
    );

    demote(&emulator, "the withdrawal", &channel, MEMBER).await;
    let after = describe(&emulator, CREATOR, &channel, MEMBER).await;
    assert_eq!(
        after.status, 403,
        "case {:?}: the withdrawn identity must be refused again, got {} {:?}",
        "after the withdrawal", after.status, after.body
    );
    // The creator's own moderation, held from the channel's creation, survives another
    // identity's withdrawal.
    let creator = describe(&emulator, CREATOR, &channel, CREATOR).await;
    assert_eq!(
        creator.status, 200,
        "case {:?}: the creator's own moderation must survive, got {} {:?}",
        "the creator after the withdrawal", creator.status, creator.body
    );
}

/// RULE: moderation the addressed channel does not hold, and a channel the caller may not
/// read, are the modelled 403 — the read discloses nothing about either.
///
/// The rows span every way such a read fails: an identity that moderates no channel at all,
/// a MEMBER of the channel that was never promoted, an identity whose moderation was
/// withdrawn, a PRIVATE channel the caller is not in, a caller banned from the channel it
/// reads, and a channel ARN this store never minted.
#[tokio::test]
async fn moderation_the_channel_does_not_hold_and_a_channel_the_caller_cannot_read_are_refused() {
    let emulator = Emulator::new();

    // A channel the caller CAN read, with a plain member that was never promoted.
    let public = emulator
        .channel("a public channel", "mod-refusal-public", "UNRESTRICTED", "PUBLIC")
        .await;
    let joined = emulator.add_member(CREATOR, &public, MEMBER, "DEFAULT").await;
    assert_eq!(
        joined.status, 201,
        "CreateChannelMembership must answer 201, got {} {:?}",
        joined.status, joined.body
    );

    // Moderation the channel no longer holds because it was WITHDRAWN.
    let withdrawn = emulator
        .channel("a channel a moderator left", "mod-refusal-gone", "UNRESTRICTED", "PUBLIC")
        .await;
    promote(&emulator, "the moderator about to be withdrawn", &withdrawn, MEMBER).await;
    demote(&emulator, "the withdrawal", &withdrawn, MEMBER).await;

    // A PRIVATE channel, readable only by its own members and moderators.
    let private = emulator
        .channel("a private channel", "mod-refusal-private", "UNRESTRICTED", "PRIVATE")
        .await;
    promote(&emulator, "the moderator of the private channel", &private, MEMBER).await;

    // A channel whose moderator is then BANNED from it, so the caller banned from a channel
    // is refused for the ban rather than for the moderation.
    let banned_out = emulator
        .channel("a channel with a banned member", "mod-refusal-ban", "UNRESTRICTED", "PUBLIC")
        .await;
    let ban = emulator.ban(CREATOR, &banned_out, MEMBER).await;
    assert_eq!(
        ban.status, 201,
        "CreateChannelBan must answer 201, got {} {:?}",
        ban.status, ban.body
    );

    // A channel ARN of the right shape that this store never minted.
    let unminted = format!("{APP_INSTANCE}/channel/never-created");

    for (case, bearer, channel, user, message) in [
        (
            "an identity with no role on the channel",
            CREATOR,
            public.clone(),
            OUTSIDER,
            INSUFFICIENT_ACCESS,
        ),
        (
            "a member of the channel that was never promoted",
            CREATOR,
            public.clone(),
            MEMBER,
            INSUFFICIENT_ACCESS,
        ),
        (
            "moderation that was withdrawn",
            CREATOR,
            withdrawn.clone(),
            MEMBER,
            INSUFFICIENT_ACCESS,
        ),
        (
            "a private channel the caller is not in",
            OUTSIDER,
            private.clone(),
            MEMBER,
            INSUFFICIENT_ACCESS,
        ),
        (
            "a caller banned from the channel it reads",
            MEMBER,
            banned_out.clone(),
            CREATOR,
            BANNED,
        ),
        (
            "a channel ARN this store never minted",
            CREATOR,
            unminted.clone(),
            CREATOR,
            INSUFFICIENT_ACCESS,
        ),
    ] {
        let reply = describe(&emulator, bearer, &channel, user).await;
        assert_eq!(
            reply.status, 403,
            "case {case:?}: the read must answer 403, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "ForbiddenException",
            "case {case:?}: wrong error code, body {:?}",
            reply.body
        );
        assert_eq!(
            reply.error_message(),
            message,
            "case {case:?}: wrong refusal sentence, body {:?}",
            reply.body
        );
    }
}

/// RULE: an ARN-typed member whose value cannot name the KIND it addresses is refused on the
/// input — the identity and channel members with the modelled 400, the `x-amz-chime-bearer`
/// header with the modelled 401 — before anything about a channel is decided.
///
/// The rows span what such a value can name: a channel of this service, the app instance
/// itself, another resource of this family, and an ARN outside this service's app-instance
/// scope altogether.
#[tokio::test]
async fn an_arn_that_names_the_wrong_kind_is_refused_on_the_input() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel(
            "a channel to read moderation on",
            "mod-arn-kinds",
            "UNRESTRICTED",
            "PUBLIC",
        )
        .await;
    promote(&emulator, "the moderator read about", &channel, MEMBER).await;

    for (case, value, message) in [
        ("a channel of this service", channel.clone(), INVALID_CHANNEL_ARN),
        (
            "the app instance itself",
            APP_INSTANCE.to_string(),
            INVALID_APP_INSTANCE_USER_ARN,
        ),
        (
            "another resource of this family",
            "arn:aws:chime:us-east-1:111122223333:meeting/m-1".to_string(),
            INVALID_ARN,
        ),
        (
            "another vendor's resource",
            "arn:aws:s3:::a-bucket".to_string(),
            INVALID_ARN,
        ),
    ] {
        let as_user = describe(&emulator, CREATOR, &channel, &value).await;
        assert_eq!(
            as_user.status, 400,
            "case {case:?}: an AppInstanceUserArn naming that must answer 400, got {} {:?}",
            as_user.status, as_user.body
        );
        assert_eq!(
            as_user.error_code(),
            "BadRequestException",
            "case {case:?}: wrong error code, body {:?}",
            as_user.body
        );
        assert_eq!(
            as_user.error_message(),
            message,
            "case {case:?}: wrong refusal sentence, body {:?}",
            as_user.body
        );

        // The same value in the BEARER leaves the request with no caller at all, which is
        // the 401 rather than a decision about the member.
        let as_bearer = describe(&emulator, &value, &channel, MEMBER).await;
        assert_eq!(
            as_bearer.status, 401,
            "case {case:?}: a bearer naming that must answer 401, got {} {:?}",
            as_bearer.status, as_bearer.body
        );
        assert_eq!(
            as_bearer.error_code(),
            "UnauthorizedClientException",
            "case {case:?}: wrong error code for the bearer, body {:?}",
            as_bearer.body
        );
        assert_eq!(
            as_bearer.error_message(),
            INVALID_BEARER,
            "case {case:?}: wrong refusal sentence for the bearer, body {:?}",
            as_bearer.body
        );
    }

    // A `ChannelArn` member that names anything but a channel is refused for the kind it
    // had to name, whatever it does name.
    for (case, value) in [
        ("an app instance identity", MEMBER.to_string()),
        ("the app instance itself", APP_INSTANCE.to_string()),
        (
            "a channel flow of this service",
            format!("{APP_INSTANCE}/channel-flow/cf-1"),
        ),
        ("another vendor's resource", "arn:aws:s3:::a-bucket".to_string()),
    ] {
        let reply = describe(&emulator, CREATOR, &value, MEMBER).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: a ChannelArn naming that must answer 400, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "BadRequestException",
            "case {case:?}: wrong error code for the channel member, body {:?}",
            reply.body
        );
        assert_eq!(
            reply.error_message(),
            INVALID_CHANNEL_ARN,
            "case {case:?}: wrong refusal sentence for the channel member, body {:?}",
            reply.body
        );
    }
}
