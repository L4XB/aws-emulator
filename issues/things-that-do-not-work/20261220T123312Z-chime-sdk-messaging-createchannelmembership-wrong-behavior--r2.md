Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: efb1430543c6beccd2195e0c9c2302f1547ae3f7

# Sub-channel balancing ignores MinimumMembershipPercentage, the member its own doc quotes as the balancing rule

_Filed: 2026-12-20T12:33:12Z_
_Operation: CreateChannelMembership | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `efb1430543c6beccd2195e0c9c2302f1547ae3f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

An elastic channel's `ElasticChannelConfiguration` carries three `@required` members. The crate's ONE sub-channel placement function, `ChannelRecord::assign_sub_channel` (reached from `CreateChannelMembership`, `BatchCreateChannelMembership` and `CreateChannel`'s seeded roster), reads only `target_memberships_per_sub_channel` and `maximum_sub_channels`. `minimum_membership_percentage` is never read anywhere in the crate — a repo-wide grep finds the identifier in exactly one place, the generated struct field declaration — so it has no effect on how members are distributed across sub-channels.

This is not merely an unimplemented extra: the doc comment directly above the placement code QUOTES the model sentence about that very member ("Ceil of the calculated value is used in balancing members among SubChannels of the elastic channel") as the rule the function implements, and then implements a rule that never computes any such value. The result is that two elastic channels configured with the same `MaximumSubChannels`/`TargetMembershipsPerSubChannel` but wildly different `MinimumMembershipPercentage` (the modelled range is 1..40) produce byte-identical sub-channel layouts and identical `ListSubChannels`/`DescribeChannelMembership` placements. The value is persisted and echoed back by `DescribeChannel`, so a caller is told the service honours a setting that changes nothing.

## Evidence

Smithy states the behaviour of the member itself:

    smithy_query(query="shape", shape="ElasticChannelConfiguration") ->
    "MinimumMembershipPercentage": { "required": true, "range": {"min": 1, "max": 40},
      "doc": "<p>The minimum allowed percentage of TargetMembershipsPerSubChannel users. Ceil of the calculated value is used in balancing members among SubChannels of the elastic channel.</p>" }

The crate's own doc on the placement function quotes that sentence as the rule it applies —
services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1810-1817:

    /// The rule the configuration states: a sub-channel holds at most
    /// `TargetMembershipsPerSubChannel` members ("The maximum number of members allowed in
    /// a SubChannel"), the members are BALANCED across the sub-channels the channel has
    /// ("Ceil of the calculated value is used in balancing members among SubChannels of
    /// the elastic channel"), and the channel has at most `MaximumSubChannels` of them
    /// (`smithy_query(query="shape", shape="ElasticChannelConfiguration")`). So the
    /// emptiest sub-channel still under the target takes the member — ties going to the
    /// one created first — and a new sub-channel is created only once every sub-channel the

...and the code under it never reads the member that sentence is about —
same file, lines 1847-1867:

        let target = usize::try_from(configuration.target_memberships_per_sub_channel).unwrap_or(0);
        let maximum = usize::try_from(configuration.maximum_sub_channels).unwrap_or(0);
        let emptiest = self
            .sub_channels
            .iter()
            .enumerate()
            .map(|(position, sub_channel_id)| (self.membership_count_in(sub_channel_id), position))
            .min();
        if let Some((count, position)) = emptiest {
            if count < target {
                return Ok(self.sub_channels.get(position).cloned());
            }
        }
        if self.sub_channels.len() >= maximum { ... }
        self.sub_channels.push(minted_sub_channel_id.clone());

The member exists only as a struct field — the single repo-wide occurrence is
services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/types/shared_types.rs:110:

        pub minimum_membership_percentage: i32,

Test coverage: tests/all/sub_channels.rs:202-247 pins the placement rule
("members of an elastic channel are placed across its sub channels") across four
`(MaximumSubChannels, TargetMembershipsPerSubChannel)` pairs — but every case hardcodes
`"MinimumMembershipPercentage": 40` (tests/all/sub_channels.rs:40), so no test varies the
member and nothing in the crate justifies ignoring it.

## Steps to Reproduce

1. CreateChannel with `ElasticChannelConfiguration` = {MaximumSubChannels: 4, TargetMembershipsPerSubChannel: 10, MinimumMembershipPercentage: 1}.
2. CreateChannelMembership for 12 distinct app-instance users, recording the `SubChannelId` each add reports.
3. Repeat both steps for a second channel identical except `MinimumMembershipPercentage: 40`.
4. ListSubChannels on both channels and compare the sub-channel count and each sub-channel's `MembershipCount`.
5. Observe the two layouts are identical: the balancing never computes `ceil(MinimumMembershipPercentage% * TargetMembershipsPerSubChannel)`, so the member the model says 'is used in balancing members among SubChannels' changes nothing.
