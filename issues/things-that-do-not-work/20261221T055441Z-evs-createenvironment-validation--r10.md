Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 1d9d03cee5bd50cb739089e342444d833cf4039b

# The ACTION-scoped placement-mechanism exclusion is gated on installs_vcf, while the OBJECT-scoped half of the same documented rule in the same handler is not

_Filed: 2026-12-21T05:54:41Z_
_Operation: CreateEnvironment | Class: validation_

> _Note: this issue was identified against the code base at commit `1d9d03cee5bd50cb739089e342444d833cf4039b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateEnvironment`'s own documentation states the placement-mechanism exclusion at the ACTION scope: using `dedicatedHostId` and `placementGroupId` together in one `CreateEnvironment` action "results in a ValidationException response". The handler implements that scope in `placement_mechanism_conflicts`, but evaluates it ONLY when `installs_vcf` is true. So a `vcfVersion: SELF_DEPLOYED` request whose `hosts` entries name `placementGroupId` on one entry and `dedicatedHostId` on another is answered HTTP 200 and the environment is created, even though the request used both parameters together in the same action.

The defect is an internal inconsistency inside this one handler, not a missing feature: the SAME doc note's narrower, object-scoped half (`host_failures`, "You cannot use dedicatedHostId and placementGroupId together in the same HostInfoForCreate object") is applied UNCONDITIONALLY at create_environment.rs:486 — including in SELF_DEPLOYED mode — and the fixed issue 20261119T062902Z-evs-createenvironment-validation--r6 drew that line explicitly, ruling the conflict check out of the `installs_vcf` gating because it "is the SHAPE's own rule ... and so holds whenever the object is present" while only the EC2 STORE RESOLUTION of the placement references was to be gated. The action-scoped check is a rule of exactly the same kind (it reads no store and resolves no reference — it only compares the two members across entries), yet it was gated with the store resolutions.

The consequence a caller sees is that one SELF_DEPLOYED request naming both mechanisms in ONE entry is refused HTTP 400, while the same two members split across two entries of the same request are accepted — two answers for one documented prohibition, decided by which entry carried which member.

## Evidence

SMITHY, the ACTION-scoped rule — `smithy_query(query="doc", shape="CreateEnvironmentHost")`/`CreateEnvironment` note: "You cannot use the <code>dedicatedHostId</code> and <code>placementGroupId</code> parameters together in the same <code>CreateEnvironment</code> action. This results in a <code>ValidationException</code> response."

THE HANDLER QUOTES THAT SENTENCE AND THEN GATES IT — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:517-535:
```
        // The one placement mechanism the ACTION uses: "You cannot use the
        // `dedicatedHostId` and `placementGroupId` parameters together in the same
        // `CreateEnvironment` action" (this operation's doc) scopes the exclusion
        // `host_failures` applies to one entry to the whole request, so an entry naming
        // the mechanism a previous entry did not is refused even though it names only
        // one. Asked, like the references resolved below, only where the hosts ARE
        // added: a mode that adds no host places none, so no placement mechanism is
        // used at all.
        let placement_conflicts = if installs_vcf {
            placement_mechanism_conflicts(input.hosts.as_deref().unwrap_or_default())
        } else {
            Vec::new()
        };
```

THE SIBLING HALF OF THE SAME NOTE, UNGATED, ELEVEN LINES EARLIER — src/ops/create_environment.rs:486:
```
        failures.extend(host_failures(input.hosts.as_deref().unwrap_or_default()));
```
and its definition, src/ops/create_environment.rs:1272-1279 (`host_failures`), which compares the same two members per entry and is called with no `installs_vcf` condition at all.

THE CRATE'S OWN READING OF WHICH SCOPE THE RULE HAS — src/state.rs (`placement_conflict_failure`), whose refusal sentence is REQUEST-scoped: "cannot use dedicatedHostId and placementGroupId together in the same request" — the one wording both the gated and the ungated check hand the caller.

WHAT THE GATED CHECK DOES NOT READ: `placement_mechanism_conflicts` (src/ops/create_environment.rs:1331-1347) takes only `&[HostInfoForCreate]` and consults `placement_mechanism(host)` — `host.placement_group_id.is_some()` / `host.dedicated_host_id.is_some()`. It touches no store and resolves no id, so it is not the kind of "fact derived from an inert member" the `installs_vcf` gate exists for (src/state.rs:2081-2084: "nothing the service derives may read a fact out of one of them").

TEST COVERAGE: tests/all/self_deployed_host_placement_inertness.rs:595-613 pins the current acceptance — the SELF_DEPLOYED row sends `hosts[1].placementGroupId = UNHELD_GROUP_SHORT` and `hosts[3].dedicatedHostId = UNHELD_HOST_LONG` and asserts HTTP 200 — but its stated reason is the INERT-MEMBER doctrine (file header, lines 5-23: "a `CreateEnvironment` member the chosen `vcfVersion` does not support is INERT: ... no uniqueness rule is applied to it; only the shape's own rule ... 'You cannot use `dedicatedHostId` and `placementGroupId` together in the same `HostInfoForCreate` object'"), i.e. the same file states that a placement-mechanism EXCLUSION survives the gate. tests/all/create_environment_validation.rs:226-230 pins the per-entry refusal; nothing pins the action-scoped check in SELF_DEPLOYED mode as deliberate.

## Steps to Reproduce

1. Mount the EVS and EC2 services on one engine, register a VPC with a service access subnet EVS accepts, and grant the account the Premium Support subscription.
2. Call CreateEnvironment with vcfVersion "VCF-5.2.1", termsAccepted true, ten non-overlapping initialVlans, and four hosts entries where entry 1 carries only "placementGroupId" and entry 3 carries only "dedicatedHostId" (both ids held by the account). Observe HTTP 400 ValidationException with a fieldList entry naming hosts[3].dedicatedHostId — the action-scoped rule applied.
3. Repeat the exact same request with vcfVersion "SELF_DEPLOYED". Observe HTTP 200 and a created environment: the request used dedicatedHostId and placementGroupId together in the same CreateEnvironment action, which the operation's own documentation says "results in a ValidationException response".
4. Now send a SELF_DEPLOYED request where ONE entry carries BOTH placementGroupId and dedicatedHostId. Observe HTTP 400 with a fieldList entry for that entry (create_environment.rs:486 / host_failures, ungated).
5. Compare steps 3 and 4: the same prohibition, on the same two members, in the same mode, answers 200 or 400 depending only on whether the members sat in one entry or two.
