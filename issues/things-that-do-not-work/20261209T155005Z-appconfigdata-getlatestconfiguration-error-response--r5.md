Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: e32572fc4a46917ba2620d5908d74e4c68676185

# A poll's authorization resource is read from the presented token's entry without the store's own token verdict, so the same expired token is answered 403 or 400 depending on whether its entry has been swept

_Filed: 2026-12-09T15:50:05Z_
_Operation: GetLatestConfiguration | Class: error-response_

> _Note: this issue was identified against the code base at commit `e32572fc4a46917ba2620d5908d74e4c68676185`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The identity-authorization gate at the top of `GetLatestConfiguration::handle` picks the resource the decision is taken against by reading the raw session map (`store.session(&token)`), which hands back an entry whatever that token is worth — including an entry whose token has EXPIRED. Every other decision about a presented token goes through `ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`, which the crate documents as the one place that verdict is decided precisely so the answer cannot depend on the store's housekeeping.

Because the gate bypasses it, the resource — and therefore the ANSWER — flips with housekeeping that unrelated traffic performs:

* while the expired entry is still held, `addressed = Some(ARN(configuration A))`, and a caller whose identity policy allows `appconfig:GetLatestConfiguration` only on another configuration B is refused `403 AccessDeniedException` naming A;
* once any other caller mints or rotates a session, `store_session` -> `reclaim_sessions` drops every entry past its expiry, so the same token now resolves to no entry, `addressed` is `None`, the decision falls to the `ANY_RESOURCE` leg, `identity_may_allow_action` sees the B-scoped `Allow` of the action and permits the call — and the handler goes on to answer `400 BadRequestException` with `Details.InvalidParameters.ConfigurationToken.Problem = "Expired"`.

Same token, same caller, same policies: two different statuses and two different error shapes, decided by whether some other client happened to call in between. That is exactly the dependency the store's own doc forbids ("a token whose entry is reclaimed between two of them is answered exactly as it was by the first"), and it is the same root cause for an entry the store gives up at its `MAX_SESSIONS` cap. The fix is to choose the resource from the store's own verdict about the token rather than from the raw map, so the gate cannot disagree with `lookup_token` about what the token resolves to.

## Evidence

CODE — the gate reads the raw map, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/get_latest_configuration.rs:325-344:
```
        // A poll's own input names only the token, so the configuration the action is
        // judged against is the one the session that token resolves to is over — the
        // identifiers it was started with — and a token resolving to no session at all
        // addresses no configuration this service can name, so the decision is taken on
        // the action alone, against every resource: ...
        let addressed = {
            let store = state.lock();
            store.session(&token).map(|session| {
                crate::state::identity_authorization::configuration_addressed(
                    ctx.parts(),
                    &session.application_identifier,
                    &session.environment_identifier,
                    &session.configuration_profile_identifier,
                )
            })
        };
```

CODE — `session()` applies no expiry rule at all, src/state.rs:642-645:
```
    /// The session `token` resolves to, if any.
    pub fn session(&self, token: &str) -> Option<&Session> {
        self.sessions.get(token)
    }
```
while the verdict the rest of the handler uses is src/state.rs:664-671:
```
    pub fn lookup_token(&self, token: &str, now: SystemTime) -> TokenLookup<'_> {
        match self.sessions.get(token) {
            Some(session) if now < session.expires_at => TokenLookup::Usable(session),
            ...
            Some(_) => TokenLookup::Expired,
```

REPO SELF-CONTRADICTION — the invariant the bypass breaks, src/state.rs:650-656:
"A token is bounded by TIME and by nothing else, and WHICH verdict an unusable one earns is a property of the TOKEN rather than of what the store still happens to hold ... so every lookup that decides what to answer a presented token, under locks one call takes one at a time while the store keeps serving other callers, resolves it through this one function and they cannot disagree about it: a token whose entry is reclaimed between two of them is answered exactly as it was by the first."

CODE — the sweep that flips the resource is performed by ANY other caller, src/state.rs:631-632 (`store_session`, called by `start_session` and by every served poll's rotation) and src/state.rs:729-735:
```
        self.sessions.retain(|token, session| {
            let usable = now < session.expires_at;
            if !usable {
                reclaimed.push((token.clone(), session.expires_at));
            }
            usable
        });
```

CODE — why the two resources decide differently, src/state/identity_authorization.rs:194-196 and :233-235:
```
    let granted = iam::is_allowed(said, Decision::NotStated)
        || may_allow(&documents, &action, resource)
        || caller.identity_is_unbounded();
```
```
fn may_allow(documents: &[iam::PreparedDocument], action: &str) -> bool {
    resource == ANY_RESOURCE && iam::identity_may_allow_action(documents, action)
}
```
with services/common/src/iam_authorization.rs:632-637 (`is_allowed(NotStated, NotStated) == false`) and :658-668 (`identity_may_allow_action` is true for "a grant scoped to resources this request may not even be about").

TEST COVERAGE — the resource rule is pinned only for a LIVE token and for a token no session answers to, and only for a caller holding NO statements at all, so neither row can observe the flip: tests/all/identity_authorization.rs:768-776:
```
    // (case, the token presented, the resource the refusal must name)
    let rows: &[(&str, String, String)] = &[
        ("a token this service minted", live, deployed.arn()),
        (
            "a token no session answers to",
            "0".repeat(64),
            "*".to_string(),
        ),
    ];
```
(the caller is `assumed_role(&aws, "appconfig-token-denied", &[])`, tests/all/identity_authorization.rs:750). Nothing in tests/all/token_validation_and_lifetime.rs exercises an expired token under a resource-scoped grant.

## Steps to Reproduce

1. Boot the emulator with AppConfigData, the AppConfig control plane and IAM/STS over one shared engine (as tests/all/identity_authorization.rs::Emulator does) and deploy a hosted configuration into triple A = (application, environment, profile); note A's configuration ARN.
2. Create a second configuration profile B in the same application, and an assumed role whose identity policy is a single statement: Allow appconfig:GetLatestConfiguration on B's configuration ARN only.
3. With an authorized caller, call StartConfigurationSession over A and keep the InitialConfigurationToken T.
4. Move T's entry expiry into the past in the session store (as tests/all/token_validation_and_lifetime.rs does when it shifts a token's expiry instant) so T is an expired token whose entry is still held.
5. Call GetLatestConfiguration?configuration_token=T under the B-scoped role. Observed: 403 AccessDeniedException naming A's ARN, because get_latest_configuration.rs:336 read the expired entry and judged the action against ARN(A).
6. Have any other caller run StartConfigurationSession (or any served poll) so state.rs:632 -> reclaim_sessions sweeps T's expired entry, then repeat the exact call from step 5 under the same role. Observed: 400 BadRequestException with Details.InvalidParameters.ConfigurationToken.Problem = "Expired", because `addressed` is now None and the ANY_RESOURCE leg accepts the B-scoped grant. Expected: one and the same answer for T in both steps — "WHICH verdict an unusable one earns is a property of the TOKEN rather than of what the store still happens to hold" (src/state.rs:650-652).
