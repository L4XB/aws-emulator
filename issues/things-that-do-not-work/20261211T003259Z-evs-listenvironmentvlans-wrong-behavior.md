Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.evs#AmazonElasticVMwareService
Issue-Commit: 7a3d6e7109ffcbea71bc1b4bd465038141fca093

# A DELETING environment's VLANs are still listed with the subnetId the same deletion already removed from the account's EC2 store

_Filed: 2026-12-11T00:32:59Z_
_Operation: ListEnvironmentVlans | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7a3d6e7109ffcbea71bc1b4bd465038141fca093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`DeleteEnvironment` releases the environment's ten VLAN subnets from the account's own Amazon EC2 store on the call that ACCEPTS the deletion (the records are removed outright, not marked), while the VLAN records themselves stay in `DELETING` until the clock settles them one `TRANSITION_DELAY` later. `ListEnvironmentVlans` serves an environment in `DELETING` — `listed_environment` resolves every record that has not reached `DELETED` and refuses only a `CREATING` one — and `StoredVlan::to_wire` reports `subnetId` and `availabilityZone` unconditionally. So for the whole `DELETING` window the page answers ten `subnet-…` ids that `ec2:DescribeSubnets` can no longer find, and an `availabilityZone` read off a subnet that is gone.

That is exactly what this crate refuses to do for the sibling child record: `StoredHost::to_wire` deliberately stops reporting the resources a deleted host no longer holds so that "the record this service keeps for reporting only names no resource that is gone". The VLAN projection has no such gate, and the crate's own test that states the rule for VLANs only exercises the SETTLED case, so the window the accept-time release opens is unchecked.

## Evidence

The release happens on the ACCEPTING call, and the VLANs stay DELETING — `src/ops/delete_environment.rs:326-334`:
```
// "Environment deletion also deletes the associated Amazon EVS VLAN subnets":
// the subnets this service provisioned in the account's own Amazon EC2 store
// are removed from it here ... The deletion is what releases them, so this runs on the call that starts it —
// the VLAN records then report `DELETING` until the clock settles them, as the
// environment's own state does.
crate::state::ec2_resources::release_vlan_subnets(&*self.engine, &vlan_subnet_ids);
```
The release REMOVES the EC2 record — `src/state/ec2_resources.rs:1546`:
```
if is_evs_subnet && store.remove_subnet(subnet_id).is_some() {
```
The VLAN projection reports the subnet unconditionally — `src/state.rs:1700-1706`:
```
pub fn to_wire(&self) -> Vlan {
    Vlan {
        vlan_id: Some(self.vlan_id),
        cidr: Some(self.cidr.clone()),
        availability_zone: self.availability_zone.clone(),
        function_name: Some(self.function_name.clone()),
        subnet_id: Some(self.subnet_id.clone()),
```
The rule the sibling record follows — `src/state.rs:1376-1388` (`StoredHost::to_wire` doc):
```
/// The members that report what the host HOLDS are reported only while it still
/// holds it: `networkInterfaces` is "The elastic network interfaces that are
/// attached to the host" ... So the record this service keeps for reporting only ... names no resource
/// that is gone: no `eni-` id the account holds no interface for, and no address
/// another host may since have been given.
```
enforced at `src/state.rs:1403` and `:1413`: `ip_address: (!gone).then(|| self.ip_address.clone())`, `network_interfaces: self.ec2.as_ref().filter(|_| !gone)`.

A DELETING environment IS served by this list — `tests/all/environment_addressing_rule.rs:782-795`: "Not settled: the deletion is accepted but not yet due, so the record is DELETING — the state where the rule still resolves it", looping over rows that include `operation: "ListEnvironmentVlans"` (`:284`); and `src/state.rs:3797-3810` (`listed_environment`) + `:1867-1869` (`is_initializing` is `state == STATE_CREATING` only).

Test coverage stops at the settled case — `tests/all/deleted_environment_lists.rs:446-450`:
```
async fn no_list_reports_a_vlan_subnet_the_deletion_released() {
    // Why the page a deleted environment used to answer could not be right: the VLAN
    // subnets it reports are REAL subnets of the account's Amazon EC2 store, and the
    // deletion removes them from it. So once the environment is gone there is nothing
    // left for a page of `subnetId`s to name.
```
with `delete_and_settle(&router, "subnets", &environment).await;` (`:485`) — nothing reads the list while the record is DELETING. `tests/all/vlan_subnet_propagation.rs:597-601` confirms the EC2 removal is complete as soon as the delete returns: "after the delete the VPC holds only the service access subnet".

## Steps to Reproduce

1. CreateEnvironment in a VPC held by the account's EC2 store and wait for environmentState CREATED.
2. ListEnvironmentVlans: note the ten `subnetId` values, and confirm ec2 DescribeSubnets resolves each of them.
3. Call DeleteEnvironment (it answers 200 with environmentState DELETING and releases the subnets from EC2 on this call).
4. Immediately — within the TRANSITION_DELAY, before the deletion comes due — call ListEnvironmentVlans for the same environmentId.
5. Observe HTTP 200 with ten VLANs, each still reporting its `subnetId` (and `availabilityZone`), vlanState DELETING.
6. Call ec2 DescribeSubnets with one of those subnet ids: the account's EC2 store no longer holds it, so the page names a resource that is gone — the case `StoredHost::to_wire` guards against for a host's `networkInterfaces`/`ipAddress`.
