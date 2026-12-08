Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: f5b89e6a3bdf8f5312d0475641965fb6c1faa814

# CreateMonitor ignores the Region constraints its own localResources/remoteResources docs state, so it mints monitors the model forbids

_Filed: 2026-12-08T03:07:47Z_
_Operation: CreateMonitor | Class: validation_

> _Note: this issue was identified against the code base at commit `f5b89e6a3bdf8f5312d0475641965fb6c1faa814`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateMonitor`'s two resource-list members carry documented Region constraints in the Smithy model, and the handler enforces none of them: the only thing it checks about either list is its length.

The model states, for `localResources`: "Be aware that all local resources must belong to the current Region." and, for `remoteResources`, an explicit list of admissible combinations ("specific combinations of resources are allowed and others are not"), including "All remote resources that you specify must all belong to a single Region", "If you specify Amazon Web Services services as remote resources, any other remote resources that you specify must be in the current Region" and "When you specify a remote resource for another Region, you can only specify the `Region` resource type". These are decidable for the `AWS::Region` entry type, because the model also fixes what that entry's identifier is: "For a Region, this identifier is the Region name, for example, us-west-2."

`src/ops/create_monitor.rs` computes the request's Region at line 199 and then uses it for ONE thing only — minting `monitorArn` (lines 287-288). The resource lists are deduped (lines 262-265), length-checked against `MAX_MONITOR_RESOURCES` (lines 271-284) and stored verbatim (lines 296-299). No comparison against `region`, and no cross-entry check, exists anywhere in the handler or in the state helpers it calls (`state::deduped_resources`, src/state.rs:838-840). So a request signed for `us-west-2` that names `localResources=[{type:"AWS::Region", identifier:"eu-west-1"}]`, or `remoteResources=[{type:"AWS::AWSService", identifier:"S3"},{type:"AWS::Region", identifier:"us-east-1"}]`, is accepted with 200 and read back member-for-member, although `CreateMonitor` declares the `ValidationException` (HTTP 400) such a request is refused with.

This is not behaviour the crate never attempts: `UpdateScope` already implements exactly this rule for the other list of Region-bearing entries this service holds, using the same `state::request_region` helper this handler already calls — src/ops/update_scope.rs:220-226, "Network Flow Monitor generates metrics for the Region it runs in, so a target this request would ADD has to name the Region the request is made in."

The same gap sits on the growth path: `UpdateMonitor` gates its four lists only on length (src/ops/update_monitor.rs:207-212) and contradiction (lines 219-224), and `Monitor::apply_update` (src/state.rs:393-425) merges without looking at any Region, so a list that could not be created can still be grown there. One check over an entry list, called from both handlers, is what is missing.

## Evidence

Model, `CreateMonitorInput$localResources` (smithy_query query="doc" shape="CreateMonitorInput" member="localResources"): "Be aware that all local resources must belong to the current Region."

Model, `CreateMonitorInput$remoteResources` (same query, member="remoteResources"): "When you specify remote resources, be aware that specific combinations of resources are allowed and others are not, including the following constraints: ... All remote resources that you specify must all belong to a single Region. ... If you specify Amazon Web Services services as remote resources, any other remote resources that you specify must be in the current Region. ... When you specify a remote resource for another Region, you can only specify the Region resource type. You cannot specify a subnet, VPC, or Availability Zone in another Region."

Model, `MonitorRemoteResource` (smithy_query query="shape"): "For a Region, this identifier is the Region name, for example, us-west-2." — so the `AWS::Region` entry type makes the constraints above decidable from the request alone.

Handler, services/service-com-amazonaws-networkflowmonitor-networkflowmonitor/src/ops/create_monitor.rs:199: `let region = crate::state::request_region(ctx.parts());` — and its only other use, lines 287-288: `let monitor_arn = crate::state::resource_arn(&region, crate::state::MONITOR_RESOURCE, &monitor_name);`

The only check either list gets, src/ops/create_monitor.rs:269-284:
```
        // Neither resource list carries a `@length`, so the boundary validator caps
        // neither: a monitor this emulator cannot hold is refused here, with the
        // same ceiling `UpdateMonitor` enforces ...
        for (member, named) in [
            ("localResources", local_resources.len()),
            ("remoteResources", remote_resources.len()),
        ] {
            if named > crate::state::MAX_MONITOR_RESOURCES {
```
followed by the store, lines 296-299: `local_resources,` / `remote_resources,`.

The sibling rule the crate already implements for Region-bearing entries, src/ops/update_scope.rs:220-226:
```
        // Network Flow Monitor generates metrics for the Region it runs in, so a
        // target this request would ADD has to name the Region the request is made
        // in. ...
        if to_add.iter().any(|target| target.region != region) {
            return Err(UpdateScopeErrorModeled::ValidationException(cross_region_target()).into());
        }
```
with its message at src/ops/update_scope.rs:302-309 ("The target region must match the service region").

Test coverage: no test asserts any Region rule for monitor resources. Two rows incidentally accept the forbidden combinations while stating no reason for them — tests/all/scope_monitor_lifecycle.rs:386-398 builds `remoteResources: [{"type":"AWS::AWSService","identifier":"S3"},{"type":"AWS::Region","identifier":"us-east-1"}]` and line 436 asserts `created.status == 200`, while the request is signed for `REGION` = "us-west-2" (tests/all/harness.rs:30); tests/all/monitor_update.rs:135-148 creates a monitor whose `localResources` include `("AWS::Region", "eu-west-1")` to exercise set removal. Both rows are about list shape and set semantics, not about Regions, so neither pins the acceptance with a stated reason.

## Steps to Reproduce

1. Sign requests for us-west-2 and CreateScope so a scopeArn exists.
2. CreateMonitor(monitorName='local-elsewhere', scopeArn=<that scope>, localResources=[{type:'AWS::Region', identifier:'eu-west-1'}]) — answered 200 and GetMonitor reads the entry back, although the member's own documentation says "all local resources must belong to the current Region".
3. CreateMonitor(monitorName='remote-mixed', scopeArn=<that scope>, localResources=[{type:'AWS::EC2::VPC', identifier:'vpc-1'}], remoteResources=[{type:'AWS::AWSService', identifier:'S3'}, {type:'AWS::Region', identifier:'us-east-1'}]) — answered 200, although the member documents "If you specify Amazon Web Services services as remote resources, any other remote resources that you specify must be in the current Region".
4. CreateMonitor(..., remoteResources=[{type:'AWS::Region', identifier:'us-east-1'}, {type:'AWS::Region', identifier:'eu-central-1'}]) — answered 200, although "All remote resources that you specify must all belong to a single Region".
5. Growth path: CreateMonitor with an in-Region list, then UpdateMonitor(monitorName=..., localResourcesToAdd=[{type:'AWS::Region', identifier:'ap-south-1'}]) — answered 200 and stored, so the same forbidden state is reachable through the update even if only the create is fixed.
6. Contrast with the rule the crate already enforces for the other Region-bearing list: UpdateScope(scopeId=<that scope>, resourcesToAdd=[{region:'us-east-1', targetIdentifier:{targetId:{accountId:<account>}, targetType:'ACCOUNT'}}]) — refused 400 "The target region must match the service region".
