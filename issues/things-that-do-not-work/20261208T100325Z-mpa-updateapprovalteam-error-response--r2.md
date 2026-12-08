Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Commit: d0fc1d74f0cf1e53375bca9972d94948453e3943

# The unsatisfiable M-of-N refusal is decided after the two store-state 409s, so a request that settles it on its own is classified by what the store holds

_Filed: 2026-12-08T10:03:25Z_
_Operation: UpdateApprovalTeam | Class: error-response_

> _Note: this issue was identified against the code base at commit `d0fc1d74f0cf1e53375bca9972d94948453e3943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE service-wide ordering rule for its write paths: a refusal settled by the request's own content is decided BEFORE any refusal that depends on what the store holds, and it names the M-of-N comparison as one of those request-content refusals. `CreateApprovalTeam` follows that rule (the comparison runs before the store is even locked).

`UpdateApprovalTeam` does not. Its `unsatisfiable_m_of_n` call sits AFTER two store-state `ConflictException` (409) checks — the team is `DELETING`, and the team already has a version awaiting its approvers' approval. When the request names BOTH `ApprovalStrategy` and `Approvers`, neither operand of the comparison comes from the store (`requested_approver_count` is `input.approvers.len()` and the strategy is the request's own `new_strategy`), so the request is refusable from its own content alone — exactly the case the handler's own preamble says the store-state refusals "never classify". Instead:

* against a team with an outstanding change, such a request is answered 409 `ConflictException` ("already has version '<id>' awaiting the team's approval");
* against a `DELETING` team, 409 `ConflictException` ("is being deleted and cannot be updated");
* against any other team, 400 `ValidationException` with the one M-of-N sentence (pinned by `approval_team_lifecycle.rs` "Path 3 — the update, with M and N both named by the request").

So one and the same doubly-bad request earns three different statuses/codes depending on a store fact it does not depend on, which is the precise outcome the crate's stated ordering rule exists to prevent (and which was already fixed once on `CreateApprovalTeam`: see the fixed issue "The malformed-ARN class is decided before the store for Policies but after the 409/402 store refusals for an approver's PrimaryIdentitySourceArn").

The handler's local comment justifies deciding the comparison with the store refusals because "this comparison reads the STORED team" — true only when one of the two members is ABSENT. It does not cover the case where the request names both and reads nothing from the store.

## Evidence

The service-wide rule, in this crate's own words — services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/create_approval_team.rs:69-77:

    //! The ORDER those refusals are decided in is itself a rule of this service: every one of
    //! them that is settled by the request's own content — the two ARN grammars, the repeated
    //! identity, the M-of-N comparison and both tag rules — is decided BEFORE the ones that
    //! depend on what the store holds (a replayed `ClientToken`, a `Name` a live team already
    //! holds, the store's team ceiling, an attachment the catalog cannot resolve), as
    //! `ListSessions`, `StartActiveApprovalTeamDeletion` and `CreateIdentitySource` decide
    //! theirs. So a request that breaks a request-only rule earns the same status, code and
    //! sentence whatever the store holds, and one and the same doubly-bad request is never
    //! classified by WHICH of its members carries the fault.

The same principle restated inside the handler that breaks it — src/ops/update_approval_team.rs:257-262:

    // Both refusals an `Approvers` list earns from its OWN CONTENT, decided here —
    // beside the ARN grammar above and before this store is reached — so a request the
    // service would refuse whatever the store holds is refused the same way whatever
    // it holds: the store-state refusals below (an ARN no team is stored under, a team
    // being deleted, a team already waiting on a change) never classify a request that
    // breaks a request-only rule.

The actual order in that handler. The two store-state 409s come first — src/ops/update_approval_team.rs:324-332:

        if status == crate::state::TeamStatus::Deleting {
            return Err(UpdateApprovalTeamErrorModeled::ConflictException(ConflictException {
                message: crate::state::bounded_message(format!(
                    "Approval team '{}' is being deleted and cannot be updated.",
                    input.arn
                )),

and src/ops/update_approval_team.rs:347-356:

        if let Some(version_id) = outstanding_update.filter(|_| changes_configuration) {
            return Err(UpdateApprovalTeamErrorModeled::ConflictException(ConflictException {
                message: crate::state::bounded_message(format!(
                    "Approval team '{}' already has version '{version_id}' awaiting the team's \
                     approval, so it cannot be updated again.",

only then the comparison — src/ops/update_approval_team.rs:384-391:

        if let Some(unsatisfiable) = crate::state::unsatisfiable_m_of_n(
            new_strategy.unwrap_or(current_strategy),
            requested_approver_count,
        ) {
            return Err(
                UpdateApprovalTeamErrorModeled::ValidationException(unsatisfiable).into()
            );

Both operands are the request's own when both members are present — src/ops/update_approval_team.rs:365-374:

        let requested_approver_count = input
            .approvers
            .as_ref()
            .map_or(existing_approvers.len(), Vec::len);

        let new_strategy = input.approval_strategy.as_ref().map(|strategy| match strategy {
            ApprovalStrategy::MofN(mof_n) => crate::state::StoredApprovalStrategy::MofN {
                min_approvals_required: mof_n.min_approvals_required,
            },
        });

The contrasting create path, which decides the identical rule before the lock — src/ops/create_approval_team.rs:319-336:

        // The strategy the team would be stored with, read off the request: a create
        // brings every approver with it, so M and N are both the request's own and the
        // comparison between them is settled without the store.
        ...
        if let Some(unsatisfiable) =
            crate::state::unsatisfiable_m_of_n(approval_strategy, input.approvers.len())

Test coverage: tests/all/approval_team_lifecycle.rs:1004-1022 exercises exactly the request-only combination and requires 400 —

        // Path 3 — the update, with M and N both named by the request.
        ...
        assert_eq!(
            status, 400,
            "case {label}: update naming its own approvers must refuse, got {body:?}"
        );

but no row in that test (nor in tests/all/update_while_a_version_is_outstanding.rs, whose second-change rows all carry a satisfiable strategy at line 414, nor in tests/all/refused_write_mints_nothing.rs) combines that request with a `DELETING` team or with a team that already has a version awaiting approval, so the ordering is unpinned.

## Steps to Reproduce

1. Create an approval team with 2 approvers and ApprovalStrategy MofN MinApprovalsRequired=1; poll GetApprovalTeam until Status is ACTIVE.
2. PATCH /approval-teams/{Arn} with {"Description":"a change"} — the change is recorded as a pending version and the team reports PENDING / UPDATE_PENDING_APPROVAL with a PendingUpdate.
3. Immediately PATCH /approval-teams/{Arn} with BOTH members named and M > N: {"ApprovalStrategy":{"MofN":{"MinApprovalsRequired":5}},"Approvers":[<one approver>]}.
4. Observe 409 ConflictException "Approval team '<arn>' already has version '<id>' awaiting the team's approval, so it cannot be updated again." — although M (5) and N (1) both come from this request and nothing in the store takes part in the comparison.
5. Repeat against a team whose deletion was started with StartActiveApprovalTeamDeletion (status DELETING): the same request earns 409 ConflictException "is being deleted and cannot be updated."
6. Send the same request to an ACTIVE team with no outstanding change: it earns 400 ValidationException "ApprovalStrategy.MofN.MinApprovalsRequired (5) must not exceed …" (approval_team_lifecycle.rs Path 3) — so one request settled by its own content is classified three different ways by store state.
