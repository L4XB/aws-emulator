Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mediapackagev2#mediapackagev2
Issue-Commit: b333f98629958f8d4f3e3187857a09b9320392cd

# The anonymous policy evaluator matches a wildcard Action case-sensitively but an exact Action case-insensitively, so adding a trailing `*` to a statement narrows it to nothing

_Filed: 2026-12-11T00:47:58Z_
_Operation: PutOriginEndpointPolicy | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b333f98629958f8d4f3e3187857a09b9320392cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::action_name_matches` is the one place this crate decides whether a stored resource-policy statement's `Action` covers the action an egress request needs. It has two branches, and they disagree with each other about case:

* the EXACT branch folds case (`name.eq_ignore_ascii_case(action)`), so `"Action": "mediapackagev2:getobject"` covers the action the egress plane asks about, `mediapackagev2:GetObject`;
* the WILDCARD branch does not (`action.starts_with(prefix)`), so `"Action": "mediapackagev2:getobject*"` — the SAME name with a trailing `*`, which can only widen what a statement reaches — covers nothing.

Both directions of the resulting behaviour are wrong, and the second is a security failure:

1. An `Allow` whose action is spelled in any case other than the crate's own `mediapackagev2:GetObject` / `mediapackagev2:GetHeadObject` constants is honoured when written in full and silently ignored when written with a trailing `*`, so the endpoint answers 403 for a grant the operator stored.
2. `action_name_matches` is also what the DENY pass consults, through `statement_excludes_action`. There, a name that does not match makes the statement EXCLUDE the request — so the `Deny` is dropped and an accompanying `Allow` still grants. A `Deny` on `"mediapackagev2:getobject"` therefore refuses the fetch, while the strictly broader `Deny` on `"mediapackagev2:getobject*"` is discarded and the content is served. Adding a wildcard to a Deny turns it off.

The same evaluator already treats the other glob-bearing dimension differently again: `Resource` patterns go through `arn_pattern_matches`, a full `*`/`?` glob whose own doc states the wildcards "IAM resource patterns take", while `Action` gets only a trailing `*` plus an exact compare. So one statement's `Action` and `Resource` are read by two different matchers in one pass.

No test pins the wildcard branch's casing: the suite only ever uses exactly-cased names plus `mediapackagev2:*` and `*`, whose prefixes happen to match case-sensitively too.

## Evidence

The two branches of one function disagree — `services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:2731-2738`:

```
/// Whether one declared action name covers `action`, honouring the `*` wildcard IAM
/// allows both on its own and as a trailing one (`service:*`).
fn action_name_matches(name: &str, action: &str) -> bool {
    match name.strip_suffix('*') {
        Some(prefix) => action.starts_with(prefix),
        None => name.eq_ignore_ascii_case(action),
    }
}
```

The DENY pass reads the same function, and a non-match there DROPS the Deny — `services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:2595-2601`:

```
/// Whether the statement's `Action` names actions and none of them is `action`.
fn statement_excludes_action(statement: &::serde_json::Value, action: &str) -> bool {
    statement
        .get("Action")
        .and_then(declared_names)
        .is_some_and(|names| !names.iter().any(|name| action_name_matches(name, action)))
}
```

...and `state.rs:2554-2561` is where that verdict discards the Deny:

```
    // The DENY pass: an explicit `Deny` the caller stored applies to this request unless a
    // member this evaluator CAN judge rules the request out of it.
    if statements.iter().any(|statement| {
        has_effect(statement, "Deny")
            && !statement_excludes_anonymous_request(statement, action, resource)
    }) {
        return false;
    }
```

The actions compared against are mixed-case constants of this crate — `services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/service.rs:977-988`:

```
const EGRESS_GET_ACTION: &str = "mediapackagev2:GetObject";
...
const EGRESS_HEAD_ACTION: &str = "mediapackagev2:GetHeadObject";
...
const INGEST_PUT_ACTION: &str = "mediapackagev2:PutObject";
```

The sibling dimension of the SAME pass gets a full glob matcher the Action path does not use — `services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state.rs:2688-2693`:

```
/// Whether an IAM resource pattern matches `value`.
///
/// IAM resource patterns take two wildcards: `*` for any run of characters (including
/// none) and `?` for exactly one. The match is anchored at both ends, and `*` backtracks,
/// so a pattern with several of them matches the way IAM's does.
fn arn_pattern_matches(pattern: &str, value: &str) -> bool {
```

Test coverage of the evaluator — `services/service-com-amazonaws-mediapackagev2-mediapackagev2/src/state/tests.rs:345-388` (`an_anonymous_grant_needs_an_effect_an_action_a_principal_and_a_reachable_resource`) — exercises only `"mediapackagev2:GetObject"`, `["mediapackagev2:*"]` and `"*"` against `let action = "mediapackagev2:GetObject";` (tests.rs:349), so nothing there pins the wildcard branch's casing and a fix leaves those assertions unchanged.

## Steps to Reproduce

1. CreateChannelGroup `g`, CreateChannel `c` (InputType HLS), CreateOriginEndpoint `e` publishing one HLS manifest, and note the manifest `Url` the create reports.
2. PutOriginEndpointPolicy on `g/c/e` with `{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:getobject"}]}` (all lower case, no wildcard). GET the manifest URL anonymously: the fetch is authorized, because `action_name_matches` takes the `eq_ignore_ascii_case` branch (state.rs:2736).
3. PutOriginEndpointPolicy again with the SAME statement plus a trailing wildcard: `"Action":"mediapackagev2:getobject*"`. GET the manifest URL anonymously: the fetch is now refused 403, although the only edit widened the action pattern — `action.starts_with("mediapackagev2:getobject")` is false for `mediapackagev2:GetObject` (state.rs:2735).
4. Now the security direction. PutOriginEndpointPolicy with `{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:GetObject"},{"Effect":"Deny","Principal":"*","Action":"mediapackagev2:getobject"}]}`. GET the manifest URL: refused, because the Deny matches case-insensitively.
5. Change only that Deny's action to the broader `"mediapackagev2:getobject*"` and PutOriginEndpointPolicy again. GET the manifest URL: now SERVED — `statement_excludes_action` (state.rs:2596) reports the request as outside the Deny, so `policy_allows_anonymous` discards the Deny and the Allow grants. A Deny made broader stopped denying.
