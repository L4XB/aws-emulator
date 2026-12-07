Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Commit: d8b9de3b9d36a173d46e3a429f225918ffee165a

# Workspace-registry presence/remove/miss rule is decided inside the DeleteSlackWorkspaceConfiguration handler instead of the state module that claims to own it

_Filed: 2026-12-07T21:13:58Z_
_Operation: DeleteSlackWorkspaceConfiguration | Class: maintainability_

> _Note: this issue was identified against the code base at commit `d8b9de3b9d36a173d46e3a429f225918ffee165a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states that the Slack workspace registry's presence rule lives in exactly one place, `ComAmazonawsSupportappSupportappState::workspace_is_registered`, and that every decision turning on it reads it from there. For the sibling map (`slack_channel_configurations`) the crate goes further: the state module owns the remove-and-miss rule in `remove_channel_configuration`, which both performs the removal and composes the not-found message, and `DeleteSlackChannelConfiguration` only lifts that answer into its own error enum.

`DeleteSlackWorkspaceConfiguration` does neither. It reaches into the public `slack_workspace_configurations` map itself, decides registry presence with its own `remove(&input.team_id).is_none()` expression, composes the not-found message in the handler, and then hand-writes the cascade over the channel map with a `retain` closure that rebuilds the `(teamId, channelId)` key shape inline. So the one registry rule exists twice in this crate's own code: once as `workspace_is_registered` (plus `unregistered_workspace_conflict`, which the create path uses) and once as the delete handler's own expression. The copies can drift: any change to how the registry decides that it holds a `teamId` — a normalised key like the IAM crate's `name_key`, a derived/expiry-style recomputation, or a different wording of the miss — is picked up by the create and register paths that go through the accessor and silently missed by the delete path, which is also the one reader the crate's own "ONE registry-presence rule" suite does not exercise (its module doc scopes itself to "both readers", i.e. create and register).

Fix shape: give the registry the same state-module accessor the channel map already has (a `remove_workspace_configuration` that removes, reports the miss through `slack_workspace_configuration_not_found`, and owns the channel cascade), and have the handler lift its answer. Every response body, status and existing test stays byte-identical.

## Evidence

The crate's stated ownership of the rule — services/service-com-amazonaws-supportapp-supportapp/src/state.rs:356-369:

    /// Whether this account's Slack workspace registry holds the workspace `team_id`
    /// identifies.
    ///
    /// The registry-presence rule itself, owned where the registry is owned: a workspace
    /// is registered to this account exactly when
    /// [`Self::slack_workspace_configurations`] holds its `teamId`. Both decisions that
    /// turn on it read it from here — the channel-configuration create's
    /// [`Self::unregistered_workspace_conflict`] and
    /// `RegisterSlackWorkspaceForOrganization`'s member-account conflict and quota
    /// accounting — so the handlers cannot come to disagree about whether a workspace
    /// is registered.
    pub fn workspace_is_registered(&self, team_id: &str) -> bool {
        self.slack_workspace_configurations.contains_key(team_id)
    }

The sibling map's rule IS owned by the state module — src/state.rs:419-434:

    /// Take the Slack channel configuration the pair `(team_id, channel_id)` names out of
    /// this account's store, or report the miss exactly as [`Self::channel_configuration`]
    /// reports it.
    ///
    /// The same rule as the read above, for the operation that REMOVES what it looked up:
    /// one map touch, so a delete cannot find a configuration a read would miss, and a
    /// pair the account holds nothing for draws the one miss message.
    pub fn remove_channel_configuration(

and src/ops/delete_slack_channel_configuration.rs:214 only lifts it:

        if let Err(message) = store.remove_channel_configuration(&input.team_id, &input.channel_id)

The second copy — src/ops/delete_slack_workspace_configuration.rs:198-223:

        if store
            .slack_workspace_configurations
            .remove(&input.team_id)
            .is_none()
        {
            return Err(
                DeleteSlackWorkspaceConfigurationErrorModeled::ResourceNotFoundException(
                    ResourceNotFoundException {
                        message: Some(crate::state::slack_workspace_configuration_not_found(
                            &input.team_id,
                        )),
                    },
                )
                .into(),
            );
        }
        ...
        store
            .slack_channel_configurations
            .retain(|(team_id, _), _| team_id != &input.team_id);

And the suite that pins the "one" rule scopes itself to the other two readers — tests/all/workspace_registry_presence.rs:3-19: "The ONE registry-presence rule both readers of the Slack workspace registry decide by. ... every decision that turns on it reads that one fact — `CreateSlackChannelConfiguration`'s documented conflict ... and `RegisterSlackWorkspaceForOrganization`'s member-account conflict". The delete path's behaviour is instead covered by tests/all/delete_slack_workspace_configuration.rs (`deleting_a_registered_workspace_takes_it_and_its_channels_out_of_the_account`:157, `deleting_a_workspace_the_account_never_registered_is_not_found`:299, `deleting_a_workspace_frees_a_slot_in_the_documented_quota`:360) and tests/all/slack_workspace_configurations.rs — all of which must keep passing unchanged, since the fix is a pure move of the same two map touches and the same message into the state module.

## Steps to Reproduce

1. Read services/service-com-amazonaws-supportapp-supportapp/src/state.rs:356-369 and note the claim that the registry-presence rule is owned there and that every decision turning on it reads it from there.
2. Read src/state.rs:394-446 and note that for the sibling `slack_channel_configurations` map the state module owns the lookup, the removal and the miss message (`channel_configuration`, `remove_channel_configuration`, `store_channel_configuration`), with a doc stating a handler 'lifts that message into its own operation's modelled error and adds nothing of its own'.
3. Read src/ops/delete_slack_channel_configuration.rs:214 and see the handler call `store.remove_channel_configuration(..)`.
4. Read src/ops/delete_slack_workspace_configuration.rs:198-223 and see the workspace delete decide registry presence with its own `slack_workspace_configurations.remove(..).is_none()`, compose the miss in the handler, and hand-roll the channel cascade key shape in a `retain` closure — none of it going through a state-module accessor.
5. Read tests/all/workspace_registry_presence.rs:3-19 and confirm the 'ONE registry-presence rule' suite covers only the create and register readers, so a future change to the registry's keying or miss wording made in the state module would leave the delete path untested and divergent.
