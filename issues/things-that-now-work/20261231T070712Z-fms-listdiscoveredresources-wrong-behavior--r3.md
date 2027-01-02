Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: f71388ceef4c1429a2f7fd1482620b1f51a9df30

# API Gateway stages are discovered under a URI stamped with the REQUEST's Region, not the Region the REST API records, so one stage is discoverable in every Region

_Filed: 2026-12-31T07:07:12Z_
_Operation: ListDiscoveredResources | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f71388ceef4c1429a2f7fd1482620b1f51a9df30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::api_gateway_stages` builds each stage's discovery URI by stamping the Region the FMS request was signed for onto a path it composes itself, instead of reading the Region the owning service recorded for the REST API. Two consequences follow, and both contradict rules this crate states about its own inventory:

1. The URI reported is an ARN API Gateway never issued. The API Gateway crate records `RestApiEntry::region` ("The Region this API was created in") and states that "Every ARN this service builds for the API, and for the stages under it, names this Region"; its `stage_arn(region, rest_api_id, stage_name)` is the helper that builds it. FMS ignores both and substitutes the caller's Region.

2. Because the Region in the URI is the request's own, `in_region(&held.uri, region)` — the filter `discovered_resources` applies to every held resource — is trivially satisfied for an API Gateway stage. A stage created in us-east-1 is therefore reported by `ListDiscoveredResources` in eu-west-1 (and in every other Region), under `arn:aws:apigateway:eu-west-1::/restapis/<id>/stages/<name>`.

The sibling readers in the SAME function table do the opposite: `load_balancers_v2` and `firewalls` report the owning record's stored, Region-bearing ARN; `load_balancers_classic` narrows by `store.load_balancers_in(region)`; `ec2_resources` narrows VPCs and instances by the Region EC2 recorded and prefers `SubnetArn`/`SecurityGroupArn` where the record keeps one. `ec2_resources`' own comment states the rule the API Gateway arm breaks — the filter is allowed to do nothing only for types "whose own record keeps none" (no ARN and no Region-keyed store), and `RestApiEntry` keeps a Region.

The fabricated URI also propagates into stored state: `resource_set_item_failure_reason` classifies an item's Region against the resource SET's Region, and `in_region`'s own doc says the check is "what keeps the inventory and `BatchAssociateResource` in agreement". Since the inventory hands out a URI naming the caller's Region, `BatchAssociateResource` accepts a Region-A stage into a Region-B resource set, and `ListResourceSetResources` then reports that fabricated ARN as a member.

## Evidence

services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:4841-4844 (the URI is built from the request's Region):
```
            api.stages.keys().map(move |stage| HeldResource {
                uri: apigateway::service_arn(
                    region,
                    &format!("/restapis/{api_id}/stages/{stage}"),
                ),
```
(`region` here is the FMS request Region, threaded from `list_discovered_resources.rs:327-332`: `crate::state::discovered_resources(&*self.engine, &region, account, &input.resource_type)`.)

The owning crate records the Region and states the invariant FMS breaks — services/service-com-amazonaws-apigateway-backplanecontrolservice/src/state.rs:259-267:
```
    /// The Region this API was created in — the Region of the request that created it
    /// ([`request_region`]), recorded once rather than re-derived per read.
    ///
    /// Every ARN this service builds for the API, and for the stages under it, names this
    /// Region, so the ARN is the same string whichever endpoint a later caller addressed
    /// the emulator by. ... the stage ARN another service bound the stage by was built
    /// from the Region of the create.
    pub region: String,
```
and exposes the builder FMS does not call — apigateway state.rs:4047: `pub fn stage_arn(region: &str, rest_api_id: &str, stage_name: &str) -> String`.

THIS crate's own rule, stated in the same function table — fms state.rs:4620-4628:
```
    // The ARN of a resource whose own record keeps none. EC2's network interface
    // and address stores are NOT Region-keyed and those records carry no ARN, so
    // such a resource is reported in whichever Region asks ... and so [`in_region`]
    // does no filtering for those two types. The Region filter bites for the types
    // whose record DOES keep an ARN (`SubnetArn`, `SecurityGroupArn`) ...
```
and fms state.rs:4601-4605: "the stored ARN is preferred where the record carries one ... so the Region a resource is discoverable in is the one the service that created it recorded."

The siblings that follow it — fms state.rs:4734-4735 + 4751: "Each record keeps the ARN its create minted, which carries the Region it was created in" / `uri: record.arn.clone()`; fms state.rs:4852-4853 + 4869 (`firewalls`): same doc, `uri: record.firewall_arn.clone()`; fms state.rs:4776 (`load_balancers_classic`): `store.load_balancers_in(region)`.

The filter that is thereby disabled — fms state.rs:4547-4558:
```
/// Whether `uri` names a resource of `region`: an ARN whose Region field is
/// `region`, or one that carries no Region at all ...
/// The check is what keeps the inventory and `BatchAssociateResource` in agreement:
/// a resource set holds the resources of the administrator's Region, so a resource
/// reported as discoverable in a Region is one that Region's resource sets can
/// actually take.
fn in_region(uri: &str, region: &str) -> bool {
    parse_arn(uri).is_some_and(|arn| arn_in_region(&arn, region))
}
```
applied at fms state.rs:4918 inside `discovered_resources`, whose doc (4905-4909) promises "a pure READ of the stores of the services that own the resources ... never an invented resource".

Test coverage: tests/all/discovered_resources.rs and tests/all/associable_discovered_resources.rs exercise the inventory; tests/all/resource_set_batch_basis/region_scope.rs pins the Region basis for the batch operations. None of them covers an API Gateway stage created in a Region other than the one the discovery request names.

## Steps to Reproduce

1. Boot the emulator with both the FMS and API Gateway services mounted, and associate an FMS administrator (AssociateAdminAccount) so the discovery gate passes.
2. Sign an API Gateway CreateRestApi + CreateStage for Region us-east-1, so the stored RestApiEntry.region is "us-east-1" and apigateway::stage_arn builds arn:aws:apigateway:us-east-1::/restapis/<id>/stages/<name>.
3. Call fms ListDiscoveredResources signed for eu-west-1 with ResourceType "AWS::ApiGateway::Stage" and MemberAccountIds naming the emulator account.
4. Observe the stage is reported, with Uri "arn:aws:apigateway:eu-west-1::/restapis/<id>/stages/<name>" — a Region the stage was not created in and an ARN API Gateway never issued. Repeat for any other Region and the same stage is reported again.
5. Create a resource set in eu-west-1 (PutResourceSet with ResourceTypeList ["AWS::ApiGateway::Stage"]) and call BatchAssociateResource with that reported Uri: it is accepted as a member, and ListResourceSetResources reports the fabricated eu-west-1 ARN as a resource of the set.
6. Contrast with a Network Firewall firewall or an ELBv2 load balancer created in us-east-1: ListDiscoveredResources in eu-west-1 does not report it, because its URI is the owning record's stored ARN and in_region filters it out.
