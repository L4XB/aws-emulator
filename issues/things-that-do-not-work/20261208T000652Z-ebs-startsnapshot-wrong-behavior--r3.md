Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Commit: 357167b06545c43e56946cf3f62bdbaaf8f8fdca

# StartSnapshot never authorizes the ParentSnapshotId it reads, against the crate's own "one decision per snapshot the request addresses" rule

_Filed: 2026-12-08T00:06:52Z_
_Operation: StartSnapshot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `357167b06545c43e56946cf3f62bdbaaf8f8fdca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartSnapshot` takes its IAM decision against exactly one resource — `snapshot_collection_arn(&region)` (`arn:aws:ec2:<region>::snapshot/*`) — on the premise, stated in both the handler and the authorization module, that the operation "addresses no existing snapshot at all".

That premise is false whenever the request carries `ParentSnapshotId`. In that case the handler goes on to RESOLVE that existing snapshot out of the store, clone its entire block map into the new snapshot, and take its whole encryption state (`parent.blocks.clone()`, `parent.encryption()`). The parent is therefore a stored resource the call READS, yet its ARN is never built and never handed to `authorize`, so no statement about it is ever evaluated.

The crate states the opposite rule in two places and implements it in the sibling operation that names two snapshots: `ListChangedBlocks` builds one ARN per snapshot the request names and refuses on the first one no statement allows. `StartSnapshot` is the only operation of this service that reads a snapshot it did not authorize.

Consequences, both of which follow directly from the quoted code:
- An explicit `Deny` of `ebs:StartSnapshot` on one specific snapshot ARN does not stop a caller from starting a new snapshot FROM that snapshot and reading every block of it through the child, because the parent ARN is never part of the decision. The same `Deny` does stop `ListChangedBlocks` from reading it, so the two paths disagree about the same grant.
- Conversely, a policy that scopes `ebs:StartSnapshot` to particular snapshot ARNs can never permit any `StartSnapshot`, because the only resource evaluated is the collection ARN.

The fix is the resource list passed to `authorize` in `start_snapshot.rs`: a request carrying `ParentSnapshotId` addresses that snapshot as well as the collection, exactly as `ListChangedBlocks` addresses both of its snapshots.

## Evidence

The rule, stated in this crate's own authorization module — services/service-com-amazonaws-ebs-ebs/src/service/authorization.rs:54-58:
```
//! refusal tells an unauthorized caller nothing about what the emulator holds. A request
//! that names SEVERAL snapshots is decided once per snapshot and refused on the first one
//! no statement allows, since a grant has to cover the resource it is read for;
//! `StartSnapshot` addresses no existing snapshot at all — the snapshot it creates has no
//! id until it succeeds — so it is judged against every snapshot of the Region
```
and restated at authorization.rs:159-162:
```
    // One decision per snapshot the request addresses: a grant has to cover the resource it
    // is read for, so the first snapshot no statement allows is the one the request is
    // refused ON, and the refusal names it.
    for resource in resources {
```

The sibling that implements it — services/service-com-amazonaws-ebs-ebs/src/ops/list_changed_blocks.rs:185-193:
```
        // allow this comparison is refused without being told anything about them. BOTH
        // snapshots the request names are judged, since a grant has to cover the resource
        // it is read for ([`crate::service::authorization`]).
        let region = crate::state::kms_reference::request_region(ctx);
        let addressed: Vec<String> = ::std::iter::once(input.second_snapshot_id.as_str())
            .chain(input.first_snapshot_id.as_deref())
            .map(|snapshot_id| crate::service::authorization::snapshot_arn(&region, snapshot_id))
            .collect();
        crate::service::authorization::authorize(&*self.engine, ctx, Self::NAME, &addressed)
```

The side that breaks it — services/service-com-amazonaws-ebs-ebs/src/ops/start_snapshot.rs:241-253:
```
        // judging the request, so a caller whose identity-based policies do not allow the
        // create is refused without a snapshot being minted. The snapshot this call creates
        // has no id until it succeeds, so what IAM evaluates is every snapshot of the
        // Region ([`crate::service::authorization::snapshot_collection_arn`]).
        let region = request_region(ctx);
        crate::service::authorization::authorize(
            &*self.engine,
            ctx,
            Self::NAME,
            &[crate::service::authorization::snapshot_collection_arn(
                &region,
            )],
        )
        .map_err(StartSnapshotErrorModeled::AccessDeniedException)?;
```
and the same handler reading the unauthorized parent afterwards — start_snapshot.rs:347-381:
```
        let (parent_blocks, parent_encryption) = match input.parent_snapshot_id.as_deref() {
            Some(parent_id) => {
                ...
                let parent = store
                    .stored_snapshot("parentSnapshotId", parent_id)
                    .map_err(unresolved_snapshot)?;
                ...
                (Some(parent.blocks.clone()), Some(parent.encryption()))
```
So `ParentSnapshotId` is "an existing snapshot" the request names and the handler reads, contradicting "`StartSnapshot` addresses no existing snapshot at all".

Supporting model text — `smithy_query(query="doc", shape="com.amazonaws.ebs#StartSnapshotRequest", member="ParentSnapshotId")`: "If you specify an encrypted parent snapshot, you must have permission to use the KMS key that was used to encrypt the parent snapshot." — i.e. naming a parent is a permission-bearing reference to an existing snapshot, not an id-free create.

Test coverage: services/service-com-amazonaws-ebs-ebs/tests/all/identity_authorization.rs:208-213 models the resource per operation as
```
    fn resource(self, snapshot_id: &str) -> String {
        match self {
            Self::StartSnapshot => snapshot_arn("*"),
            _ => snapshot_arn(snapshot_id),
        }
    }
```
and its `Op::StartSnapshot` call body (identity_authorization.rs:222-233) sends only `{"VolumeSize": 1}` — no row in the suite ever sends a `ParentSnapshotId`, so the gap is unpinned by any test and no test states a reason for it.

## Steps to Reproduce

1. Mount the EBS, IAM and STS services on one engine (as core/router does).
2. Start, fill and complete a snapshot so it is `completed` and usable as a parent; call it <parent>. (POST /snapshots {"VolumeSize":1}; PUT /snapshots/<parent>/blocks/0 with a 524288-byte payload, x-amz-Data-Length: 524288 and the matching x-amz-Checksum; POST /snapshots/completion/<parent> with x-amz-ChangedBlocksCount: 1.)
3. Create an IAM user with an inline identity policy that allows `ebs:*` on `arn:aws:ec2:us-east-1::snapshot/*` AND explicitly denies `ebs:StartSnapshot` on `arn:aws:ec2:us-east-1::snapshot/<parent>`, and create a long-term access key for it.
4. Signed with that user's key, call GET /snapshots/<parent>/changedblocks?firstSnapshotId=<parent> — refused 403 AccessDeniedException, because ListChangedBlocks builds an ARN for every snapshot the request names.
5. Signed with the same key, call POST /snapshots {"VolumeSize":1,"ParentSnapshotId":"<parent>"} — answered 201. The explicit Deny on <parent> is never evaluated, because the only resource authorize() was given is `arn:aws:ec2:us-east-1::snapshot/*`.
6. Complete the child and GET /snapshots/<child>/blocks, then GET each listed block: the parent's block bytes are served through the child, so the caller read a snapshot a Deny statement covered.
7. Conversely, replace the policy with an Allow of `ebs:StartSnapshot` scoped only to `arn:aws:ec2:us-east-1::snapshot/<parent>`: every POST /snapshots is refused 403, since the collection ARN is the only resource judged.
