Issue-Severity: MEDIUM
Issue-Gap-Class: pagination
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 31cc380095c6dc1de1c9339c2658bca1a8d7be5a

# GetIdleRecommendations pages a live-inventory sequence by offset, which its siblings reject for that very reason

_Filed: 2026-12-11T01:30:36Z_
_Operation: GetIdleRecommendations | Class: pagination_

> _Note: this issue was identified against the code base at commit `31cc380095c6dc1de1c9339c2658bca1a8d7be5a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetIdleRecommendations` mints and resumes its `nextToken` as an OFFSET (a position in the selected sequence) via `crate::state::resume_offset` / `crate::state::offset_page`. The sequence it pages, however, is derived from the account's LIVE inventory in other services' stores (`crate::state::analysed_idle_resources` sweeps the EC2 instances, EBS volumes, ECS services and RDS databases the account currently holds), and it is additionally re-SORTED on every call by the `orderBy` savings dimension.

Every sibling reader of this crate that walks a live inventory resumes by naming the BOUNDARY resource instead (`decode_resource_page_token` + `boundary_page`), and the crate states the reason in so many words: a position shifts when the inventory changes between two pages, so the resumed page either skips an item the walk never reported or reports one twice. GetIdleRecommendations is exactly such a reader, yet it is the one that resumes by position.

Concretely: with `maxResults=2`, page 1 reports items 0..2 and hands out offset `2`. If one of those resources leaves the inventory (an instance is terminated) before page 2 is fetched, the sequence shifts up by one and offset `2` now names the resource that WOULD have been item 3 — the resource that was item 2 is silently dropped from the walk. If a resource is added before the offset (or a savings figure changes under `orderBy`), an already-reported recommendation is reported again. Both are state the caller loses or double-counts from a walk the service itself minted the token for.

The helpers to fix this already exist in the crate and are used by five sibling handlers; nothing new has to be designed.

## Evidence

The rule the crate states for a reader over a live inventory — services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/src/ops/get_rds_database_recommendations.rs:316-324:

    // WHERE a resumed walk starts: the DATABASE the token names, not a position in the
    // sequence. The selection below is re-derived from the account's live Amazon RDS
    // inventory on every call, so the positions of its members shift whenever that
    // inventory changes between two pages of one walk — and a position would then name a
    // different database, skipping one the walk never reported or reporting one twice.
    // Naming the boundary resource itself is what makes a page of this walk resume at
    // exactly the database it stopped before, which is how this service's other readers
    // over a live inventory — EC2 instances, EBS volumes, Lambda function versions, Amazon
    // ECS services — resume theirs ([`crate::state::decode_resource_page_token`]).

The same reasoning is restated in services/.../src/ops/get_enrollment_statuses_for_organization.rs:204-220 ("the positions of its rows shift whenever an account joins or leaves the organization ... while a selection that has shrunk past the position would leave the service refusing the very token it minted").

That GetIdleRecommendations' sequence IS a live-inventory sequence — services/.../src/state/idle_inventory.rs:382-384:

    /// The WHOLE idle resource analysis one regional endpoint holds for `account_id`: the resources
    /// of the account's live inventory the analysis finds idle, and the records this store was built
    /// with for the resource kinds Compute Optimizer reports only as idle resources.

and services/.../src/state.rs:74-76:

    // The resources of the account's LIVE inventory the idle analysis finds idle, read from the
    // same sweeps the rightsizing analysis of each resource type reads.
    mod idle_inventory;

But the handler resumes by POSITION — services/.../src/ops/get_idle_recommendations.rs:337-343:

        let Some(offset) =
            crate::state::resume_offset(input.next_token.as_deref(), &selection_fingerprint)
        else {
            return Err(invalid_parameter(
                crate::state::INVALID_NEXT_TOKEN_MESSAGE.to_string(),
            ));
        };

and services/.../src/ops/get_idle_recommendations.rs:500-506:

        let Some((page, next_token)) =
            crate::state::offset_page(answer, offset, page_size, selection_fingerprint)

where `offset_page` skips by position (services/.../src/state.rs:2615-2622): `if offset > 0 && offset >= selected.len() { return None; } ... .skip(offset)`.

The sequence is also re-sorted per call by the request's `orderBy` (services/.../src/ops/get_idle_recommendations.rs:467-477), so positions move with the savings figures as well as with the inventory.

Test coverage: tests/all/idle_recommendations.rs::a_page_token_resumes_only_the_endpoint_and_selection_that_minted_it (line 1139) and ::the paging walk at line 987 exercise tokens only against an inventory that does not change between pages, so neither pins the skipped/repeated item behaviour.

## Steps to Reproduce

1. Opt the account in (`UpdateEnrollmentStatus` status=Active) and let the analysis become due so `GetIdleRecommendations` reports several idle resources derived from the live EC2/EBS inventory.
2. Call `GetIdleRecommendations` with `maxResults=2` and no `nextToken`; note the two ARNs reported and the returned `nextToken` (it decodes to offset `2` — see `crate::state::encode_offset_page_token`).
3. Delete/terminate one of the two resources reported on page 1 from the owning service's inventory, so `analysed_idle_resources` now yields one fewer row ahead of the boundary.
4. Call `GetIdleRecommendations` again with `maxResults=2` and the `nextToken` from step 2.
5. Observe the page starts at the resource that was previously at index 3: the resource that was at index 2 is never reported by the walk. Repeat with a resource ADDED before the offset (or with `orderBy.dimension=SavingsValue` and a changed utilization) to see a resource reported on two consecutive pages.
6. Compare with `GetRDSDatabaseRecommendations` / `GetEC2InstanceRecommendations`, whose tokens name the boundary ARN and therefore resume at the correct resource after the same inventory change.
