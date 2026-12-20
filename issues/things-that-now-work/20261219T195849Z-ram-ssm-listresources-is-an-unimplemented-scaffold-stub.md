Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ram__ssm.parameterized-permission-renders-placeholders-only-from-supplied-values ram__ssm.share-missing-a-declared-template-value-rejected
Issue-Key: ram__ssm|ListResources|NotImplemented
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ram#AmazonResourceSharing com.amazonaws.ssm#AmazonSSM
Issue-Commit: a95d0c8548c840074eaa33bd4bd161e7c0849e29

# ram__ssm: ListResources is an unimplemented scaffold stub, so no resource share can be read back

> _Note: this issue was identified against the code base at commit `a95d0c8548c840074eaa33bd4bd161e7c0849e29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResources

## Description
Cause 1 of 1: RAM ListResources is scaffolded but not implemented, so every read of what a resource share actually shares fails.

AWS: Smithy: ListResources is bound to POST /listresources with success code 200; its input takes the required resourceOwner (enum ResourceOwner) plus principal, resourceType, resourceArns, resourceShareArns, resourceRegionScope, nextToken and maxResults (@range 1..500), and it is @paginated on nextToken/maxResults. Its output is resources — a ResourceList — plus nextToken. The only errors it models are InvalidNextTokenException, InvalidParameterException, InvalidResourceTypeException, MalformedArnException, UnknownResourceException (all 400) and ServerInternalException / ServiceUnavailableException (500/503); NotImplemented is not among them. Recorded behavior: ListResources(resourceOwner='SELF', resourceShareArns=[<share>]) eventually lists each shared resource with its arn and its type (here the SSM parameter's ARN with type 'ssm:Parameter').
Emulator: every call answers the non-modeled error NotImplemented with the message "operation ListResources is scaffolded but not implemented in this emulator" — the handler is a scaffold stub, so the operation has no behavior at all.
Why: ListResources is the only way a client discovers which resources a share contains. A consumer of a share cannot enumerate what it was given, pagination over shared resources is impossible, and because the error is not in the operation's modeled error set, SDK callers get an unmodeled failure their generated error handling cannot classify. It also blocks every downstream assertion in the two checks below: whether a parameterized managed permission's supplied template values are reported on the share, and whether a share refused for a missing template value really left nothing behind.
Fix: implement the ListResources handler in the RAM service crate (and its projection of share membership onto ResourceList entries: arn, type, resourceShareArn, status, resourceRegionScope and the creation/update timestamps), replacing the scaffold stub.

Related but NOT covering this: open issues 20261216T231525Z-backup-ram-listresources-is-an-unimplemented-scaffold-stub.md and 20261216T231525Z-ec2-ram-listresources-is-an-unimplemented-scaffold-stub.md report the same stub reached through the backup__ram and ec2__ram checks; the replay reports the two ram__ssm checks below as owned by neither, and open issue 20261216T215252Z-ram-ssm-2-net-new-divergences-createpermission-drops.md lists these same two check ids but for the earlier CreatePermission/CreateResourceShare causes, which these runs now get past before hitting the stub.

Traces: ram__ssm.parameterized-permission-renders-placeholders-only-from-supplied-values, ram__ssm.share-missing-a-declared-template-value-rejected.

## Evidence
Both checks fail identically:

botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListResources operation: operation ListResources is scaffolded but not implemented in this emulator

- ram__ssm.parameterized-permission-renders-placeholders-only-from-supplied-values: raised from the poll `ram.list_resources(resourceOwner='SELF', resourceShareArns=[share_arn])['resources']`, which must eventually list exactly [(<ssm parameter arn>, 'ssm:Parameter')].
- ram__ssm.share-missing-a-declared-template-value-rejected: raised from the same call after the all-values share is created; it must list exactly [<ssm parameter arn>].

Expected per the model: HTTP 200 with a resources list (and an optional nextToken). Actual: an error code the operation does not model.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay simparity-behavioral-aws-v1.
2. ssm.put_parameter(Name='/<name>', Value='shared-config', Type='String', Tier='Advanced') and read its ARN with ssm.get_parameter.
3. ram.create_permission(resourceType='ssm:Parameter', policyTemplate=<policy>, permissionTemplateParameters=[...]) then ram.create_resource_share(resourceArns=[<parameter arn>], permissionArns=[<permission arn>], permissionTemplateParameters=[...]).
4. ram.list_resources(resourceOwner='SELF', resourceShareArns=[<share arn>]) — must return 200 with resources listing the parameter ARN and type 'ssm:Parameter'; the emulator returns NotImplemented.
5. Re-replay both check ids in trace_ids.
