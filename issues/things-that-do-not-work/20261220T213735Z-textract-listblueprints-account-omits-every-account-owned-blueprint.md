Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: textract.list-blueprints-includes-created-then-omits-deleted textract.create-blueprint-duplicate-name-rejected
Issue-Shape-Id: com.amazonaws.textract#Textract
Issue-Key: textract.list-blueprints-includes-created-then-omits-deleted|_poll#8|AssertionError|raise AssertionError(f"{what} did not hold before the deadline; last read {value!r}")
Issue-Key: textract.create-blueprint-duplicate-name-rejected|run#16|AssertionError|assert holders == [original], f"blueprints listed under the name: {holders!r}"
Issue-Finder-Service: com.amazonaws.textract#Textract
Issue-Trace-Services: com.amazonaws.textract#Textract
Issue-Commit: 18683c6d1e95dcc0f79374fdafb1191366b3e043

# Textract ListBlueprints(ACCOUNT) omits every account-owned blueprint that has never had a version cut, so a just-created blueprint is never listed

> _Note: this issue was identified against the code base at commit `18683c6d1e95dcc0f79374fdafb1191366b3e043`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListBlueprints

## Description
Cause 1 of 1: ListBlueprints gates membership of account-owned blueprints on the existence of an immutable blueprint version, so a blueprint created by CreateBlueprint is absent from ListBlueprints(ResourceOwner="ACCOUNT") until CreateBlueprintVersion is called on it. Failing checks: textract.create-blueprint-duplicate-name-rejected, textract.list-blueprints-includes-created-then-omits-deleted.

AWS: Smithy: ListBlueprints — "Lists the blueprints that are available to the caller, with optional filtering by project and resource owner"; ListBlueprintsRequest$ResourceOwner (enum ACCOUNT | SERVICE) — "A filter that limits the results to blueprints owned by your account or to blueprints provided by Amazon Textract"; output Blueprints (BlueprintSummaryList, required) whose BlueprintSummary carries required BlueprintArn and CreationTime, optional BlueprintName, BlueprintVersion (pattern ^[0-9]*$, i.e. it may legitimately be absent) and ResourceOwner. Nothing in the model conditions a blueprint's presence in the listing on a version having been cut — BlueprintVersion is an OPTIONAL summary member precisely because an unversioned blueprint is still a listed blueprint. Recorded behavior: after CreateBlueprint returns an ARN in this account and Region, and GetBlueprint on that ARN resolves the stored schema, ListBlueprints(ResourceOwner="ACCOUNT") paged to exhaustion contains exactly one summary whose BlueprintArn is that ARN, with BlueprintName equal to the requested name and CreationTime equal to GetBlueprint's CreationTime; after DeleteBlueprint it contains none.

Emulator: ListBlueprints(ACCOUNT) returns an empty Blueprints list for a freshly created blueprint, and keeps returning an empty list for the whole polling window (both checks poll to their deadline: "the new blueprint listed once under ACCOUNT did not hold before the deadline; last read []" and "blueprints listed under the name: []"). The HTTP status is 200 and no error is raised — the blueprint is simply never reported. The gate is explicit in the state layer: a blueprint record is admitted into the listing only when `resource_owner() == SERVICE` or `!versions.is_empty()`, so a never-versioned account-owned blueprint is filtered out of every page whatever the request's filters say, even though GetBlueprint on the same ARN resolves it.

Why: a client that creates a blueprint and then discovers or reconciles its blueprints through ListBlueprints — the normal way to find a blueprint by name, to detect a name already in use, or to confirm a delete — sees an account that owns no blueprints at all. Create/list and create/delete/list round-trips never converge, duplicate-name detection by listing is impossible, and the listing contradicts GetBlueprint for the same ARN.

Fix: the blueprint listing membership predicate in this service's state (the `is_listed` gate consulted by `listed_blueprints`, which `ListBlueprints`' handler calls): an account-owned blueprint must be listed from the moment CreateBlueprint stores it until DeleteBlueprint removes it, independently of whether any version has been cut; BlueprintVersion in the summary stays absent while there is no version instead of suppressing the row.

Traces: services/service-com-amazonaws-textract-textract/src/state/intelligence.rs:605-607 (`is_listed`) and :1342-1368 (`listed_blueprints`, the `admitted` closure), reached from services/service-com-amazonaws-textract-textract/src/ops/list_blueprints.rs:235-241. Failing checks: textract.list-blueprints-includes-created-then-omits-deleted (poll of ListBlueprints(ACCOUNT) for the created ARN never sees it), textract.create-blueprint-duplicate-name-rejected (the duplicate-name refusal and the preserved schema are both correct; the check fails only because the surviving original is not listed under its name).

## Evidence
Check textract.list-blueprints-includes-created-then-omits-deleted:
  CreateBlueprint(BlueprintName=<unique>, Schema=<BoardingPass schema>) -> 200, BlueprintArn matching ^arn:aws[a-z-]*:textract:<region>:<account>:blueprint/[a-zA-Z0-9-]{12,36}$
  GetBlueprint(BlueprintArn=<arn>) -> 200 with the stored schema and CreationTime
  expected: ListBlueprints(ResourceOwner="ACCOUNT"), paged to exhaustion, holds exactly one summary with BlueprintArn == <arn>, BlueprintName == <name>, CreationTime == GetBlueprint's CreationTime
  actual:   AssertionError: the new blueprint listed once under ACCOUNT did not hold before the deadline; last read [] (empty Blueprints across every page, for the full ~120 s poll)

Check textract.create-blueprint-duplicate-name-rejected:
  CreateBlueprint(name, {Zone}) -> 200 <arn1>
  CreateBlueprint(same name, {Zone, Plate}) -> ConflictException "A blueprint with the same name already exists." (matches AWS)
  GetBlueprint(<arn1>) -> schema still {Zone} (matches AWS)
  expected: the ARNs ListBlueprints(ResourceOwner="ACCOUNT") reports under that BlueprintName == [<arn1>]
  actual:   AssertionError: blueprints listed under the name: []

In both cases the only difference from AWS is membership: neither blueprint had CreateBlueprintVersion called on it, and the emulator's listing admits an account-owned blueprint only once a version exists.

## Steps to Reproduce
1. Boot the emulator and point a Textract client at it.
2. CreateBlueprint(BlueprintName="sim2real-bplist-1", Schema=<any valid blueprint schema JSON>) and note the returned BlueprintArn.
3. GetBlueprint(BlueprintArn=<arn>) — it resolves, returning the stored Schema and CreationTime.
4. ListBlueprints(ResourceOwner="ACCOUNT"), following NextToken to exhaustion. Observed: no summary with BlueprintArn == <arn> (the list is empty). Expected on AWS: exactly one such summary, with BlueprintName == "sim2real-bplist-1" and CreationTime == the CreationTime GetBlueprint reports.
5. Call CreateBlueprintVersion on that ARN and repeat step 4 — the blueprint now appears, confirming the version gate is what suppresses it.
6. DeleteBlueprint(BlueprintArn=<arn>) and repeat step 4 — it must then be absent.
