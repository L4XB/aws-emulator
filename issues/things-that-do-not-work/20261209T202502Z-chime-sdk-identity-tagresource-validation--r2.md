Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: 34fd9755901ebf45336af7db1c7c683c2f814003

# A chime app-instance ARN whose path runs DEEPER than an identity (…/user/<id>/<extra>) is tagged instead of refused as a resource this service does not hold

_Filed: 2026-12-09T20:25:02Z_
_Operation: TagResource | Class: validation_

> _Note: this issue was identified against the code base at commit `34fd9755901ebf45336af7db1c7c683c2f814003`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::taggable` decides whether a tagging call may address an ARN by asking `names_identity_resource(arn)` whether the ARN names a resource THIS service mints, and only then consulting its own store. `names_identity_resource` first gates on the resource TYPE (`app-instance`), and then accepts only three path shapes under it: `[_]`, `[_, user|bot]` and `[_, user|bot, _]`. A resource path of FOUR or more segments under the same type — `app-instance/<instance-id>/user/<user-id>/<extra>`, `…/bot/<bot-id>/<extra>` — matches none of them, so the function answers `false`.

`false` is not "absent" here. `taggable` turns it into `None` for the shared predicate, and `None` is that predicate's encoding for "the ARN names ANOTHER member's resource", which it then takes at its word (`own_resource_exists.unwrap_or(true)`). The ARN is therefore ADMITTED: `tagging_arn_refusal` finds no own-store refusal and no withdrawal, `TagResource` stores the pairs and answers 204, `ListTagsForResource` answers 200 with those tags, and `UntagResource` is admitted on the same ARN through the same predicate.

No member of this family mints a resource at that depth, so no sibling store can ever resolve it either, and no delete anywhere can ever withdraw the ARN — the entry is permanent and also consumes one of the shared directory's `MAX_TAGGED_RESOURCES` slots, whose eviction drops the OLDEST tagged resource (which can be a live one).

This is NOT the empty-id hole already fixed under the same (operation, class) key (`20261204T011352Z-chime-sdk-identity-tagresource-validation`): that fix added the `[_]`, `[_, user|bot]` and `[_, user|bot, _]` arms so an id-less or empty-id path answers `true`. A path DEEPER than an identity still answers `false` and is still admitted, which is a different input class the fix did not reach and which the crate's tagging suite does not cover (its table spans "the DEPTH of the path (the app instance, each of its two identity children)" and stops there).

The decision lives once, in `state::taggable` / `names_identity_resource`, so all three tagging handlers inherit it; `TagResource` is named because it is the call that persists the tags.

## Evidence

The crate's own stated rule for this exact question — `services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/tests/all/resource_tagging.rs:759`:

    /// RULE: WHOSE store resolves a tagging call's `ResourceARN` is settled by the resource TYPE
    /// its resource path names, never by the id that path carries — so every spelling of one of
    /// this service's own types is resolved HERE, and one this store holds no resource under is
    /// refused with the `NotFound` code and writes nothing, while an ARN of a resource type this
    /// service does not mint stays another member's and is served.

and `src/state.rs:915` restates it on the function itself:

    /// The question is about the resource TYPE the ARN names, never about the id it carries:
    /// which store can resolve an ARN is settled by whose resource type it spells, so EVERY
    /// spelling of this service's own types is this store's to resolve

and `src/state.rs:684`, on `taggable`, states what `None` is reserved for:

    /// service mints ([`names_identity_resource`]) is one it still holds. An id this store
    /// holds no record under is no resource, whether the ARN carries an id nothing was
    /// minted under or no id at all, so the answer is this store's either way; `None` —
    /// "another member's resource, which this store cannot check" — is reserved for an ARN
    /// of a resource type this service does not mint.

The code that breaks it — `src/state.rs:936`, where a 4+-segment path under this service's OWN `app-instance` type falls out of every arm and so answers `false`:

    let tokens: Vec<&str> = under_type.split('/').collect();
    matches!(
        tokens.as_slice(),
        // The app instance itself, …
        [_]
            // … and either of its two identity children, with its id segment or without
            // it. A child under any other segment belongs to a sibling member, and a path
            // deeper than an identity names no resource of this service.
            | [_, USER_SEGMENT | BOT_SEGMENT]
            | [_, USER_SEGMENT | BOT_SEGMENT, _]
    )

`false` becomes `None` — `src/state.rs:689`:

    pub fn taggable(&self, arn: &str) -> bool {
        ::service_common::chime_tags::addresses_taggable_resource(
            arn,
            names_identity_resource(arn).then(|| self.resource_exists(arn)),
        )
    }

and `None` is taken at its word — `services/common/src/chime_tags.rs:345`:

    pub fn addresses_taggable_resource(resource_arn: &str, own_resource_exists: Option<bool>) -> bool {
        crate::arn::is_resource_arn_of(resource_arn, CHIME_ARN_NAMESPACE)
            && own_resource_exists.unwrap_or(true)
    }

so nothing refuses it — `src/state/tagging_arn.rs:254`:

    let unresolved = (!store.taggable(resource_arn)).then(|| store.unresolved_arn(resource_arn));

and `src/ops/tag_resource.rs:196` finds `None` and falls through to the write at `src/ops/tag_resource.rs:224`:

    let outcome = tags.tag(&input.resource_arn, pairs);

No sibling owns that depth either, so the ARN belongs to nobody — `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:909`:

    pub fn names_messaging_resource(arn: &str) -> bool {
        …
        match tokens.as_slice() {
            // The child with its id segment, and the child type with no id segment at all.
            [_, child] | [_, child, _] => matches!(*child, CHANNEL_SEGMENT | CHANNEL_FLOW_SEGMENT),
            _ => false,
        }
    }

and its header at `:892` confirms the only children in this space: "The app instance itself and its identity children (`…/user/<id>`, `…/bot/<id>`) are the Chime SDK Identity service's".

The model admits the value: `ResourceARN` is `ChimeArn`, `pattern ^arn:[a-z0-9-\.]{1,63}:…:[^/].{0,1023}$` (OPERATIONS.md:202), which only forbids a resource field STARTING with `/`, so a deeper path reaches the handler rather than failing boundary validation.

Test coverage: `tests/all/resource_tagging.rs::a_tagging_arn_is_resolved_by_its_resource_type_whatever_id_it_carries` (`tests/all/resource_tagging.rs:773`) is the suite that pins this rule; its table header at `:766` says it spans "the DEPTH of the path (the app instance, each of its two identity children)" and its rows stop at `{instance}/user/absent` — there is no row one segment deeper, which is why the hole is unpinned.

## Steps to Reproduce

1. Start the emulator with this service mounted and create an AppInstance (POST /app-instances) so a live instance ARN I exists, e.g. arn:aws:chime:us-west-2:000000000000:app-instance/<uuid>.
2. Call TagResource with an ARN one segment deeper than an identity: POST /tags?operation=tag-resource with body {"ResourceARN": "<I>/user/alice/extra", "Tags": [{"Key":"k","Value":"v"}]}.
3. Observe 204 and no refusal, where tests/all/resource_tagging.rs:759 states the resolution is settled by the resource TYPE (app-instance, which this service mints) and an ARN this store holds no resource under is refused 400 with Code NotFound — as <I>/user/alice (one segment shallower, naming no user) correctly is.
4. Call GET /tags?arn=<url-encoded <I>/user/alice/extra> and observe 200 with the stored tag: tags persisted under an ARN no member of the family can ever hold a resource under, and which no delete can withdraw.
5. Repeat with "<I>/bot/greeter/extra" and with POST /tags?operation=untag-resource; each is admitted instead of refused.
6. Delete the AppInstance I (DELETE /app-instances/<I>) and call GET /tags?arn=<url-encoded <I>/user/alice/extra> again: the cascade in src/ops/delete_app_instance.rs filters tags.withdrawn_at_or_under(...) by names_identity_resource, which is false for this ARN, so the tags survive the deletion of the instance they were written under.
