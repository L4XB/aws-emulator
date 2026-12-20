Issue-Source: trace-sweep-divergence
Issue-Trace: fsx-snapmirror-relationship-describe-scoping-and-absent-ids
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: fsx-snapmirror-relationship-describe-scoping-and-absent-ids fsx-svm-peer-describe-paths
Issue-Shape-Id: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Key: fsx|DescribeSnapmirrorRelationships|4xx->4xx|$.Message
Issue-Key: fsx|DescribeStorageVirtualMachinePeers|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: 78ffba4a40343319a24c4d210bbd1bd096de0a07

# fsx: malformed ONTAP resource ids in Describe list inputs are not pattern-validated, so the 400 carries no validation-error Message

> _Note: this issue was identified against the code base at commit `78ffba4a40343319a24c4d210bbd1bd096de0a07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSnapmirrorRelationships

## Description
Two net-new causes, one shared fault: the emulator does not apply the modeled member @pattern constraint to the id lists of the FSx ONTAP Describe operations. When a member of the list is malformed, AWS rejects the request up front with the standard AWS input-validation error whose Message is the "N validation error detected: ..." sentence naming the offending input member and the regular expression it must satisfy. The emulator instead answers HTTP 400 with NO Message member at all (the replayed response's $.Message is absent/None), i.e. it falls through to some other 400 path that carries no description of what was wrong.

The required message is a template, not a literal: its FIXED text is "<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: <pattern>]". Its VARIABLE parts come from the request and the model: <n> is the number of failing inputs, <member> is the lowerCamelCase wire name of the input member that failed, and <pattern> is that member's modeled regular expression. Nothing in the message comes from a per-run value.

Cause 1 of 2: DescribeSnapmirrorRelationships with a malformed SnapmirrorRelationshipIds member (fixture fsx-snapmirror-relationship-describe-scoping-and-absent-ids, step task#5).
  AWS:      Smithy: DescribeSnapmirrorRelationships input member SnapmirrorRelationshipIds targets list SnapmirrorRelationshipIds (@length 0..50) whose member targets SnapmirrorRelationshipId with @pattern ^(snapmirror-[0-9a-f]{17})$; the op binds BadRequest (client, httpError 400). Recorded response: HTTP 400 with Message "1 validation error detected: Value at 'snapmirrorRelationshipIds' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: ^(snapmirror-[0-9a-f]{17})$]".
  Emulator: HTTP 400 with no Message member at all (replay reports $.Message missing, got None).
  Why:      A client cannot tell why its request was refused: SDK error objects surface an empty message, retry/branching logic that distinguishes a malformed-input rejection from a not-found or throttling rejection has nothing to key on, and user-facing tooling reports a blank error. It also means a genuinely malformed id may be accepted on some paths rather than rejected, since the constraint is never evaluated.
  Fix:      Input validation for DescribeSnapmirrorRelationships — the generated/handwritten request validator for the id-list member, which must evaluate the member @pattern before the handler runs and emit the standard validation error.
  Traces:   fsx-snapmirror-relationship-describe-scoping-and-absent-ids#task#5.

Cause 2 of 2: DescribeStorageVirtualMachinePeers with a malformed StorageVirtualMachinePeerIds member (fixture fsx-svm-peer-describe-paths, step task#5).
  AWS:      Smithy: DescribeStorageVirtualMachinePeers input member StorageVirtualMachinePeerIds targets list StorageVirtualMachinePeerIds (@length 0..50) whose member targets StorageVirtualMachinePeerId with @pattern ^(svmpeer-[0-9a-f]{17})$; the op binds BadRequest (client, httpError 400). Recorded response: HTTP 400 with Message "1 validation error detected: Value at 'storageVirtualMachinePeerIds' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: ^(svmpeer-[0-9a-f]{17})$]".
  Emulator: HTTP 400 with no Message member at all (replay reports $.Message missing, got None).
  Why:      Same as Cause 1.
  Fix:      Input validation for DescribeStorageVirtualMachinePeers — same id-list member validator path.
  Traces:   fsx-svm-peer-describe-paths#task#5.

Note that the sibling not-found message divergences on these same FSx ONTAP fixtures are filed separately as the fsx ONTAP peer/policy not-found message bundle; this issue is only about the absent validation error. No open issue covers either cause, and the replay marked neither cluster as stub-blocked or owned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200). Both clusters are verdict=mismatch with expected_status 400 == actual_status 400 and the sole diverging key $.Message, reported as missing:

1. fsx|DescribeSnapmirrorRelationships (fsx-snapmirror-relationship-describe-scoping-and-absent-ids#task#5): $.Message missing — expected "1 validation error detected: Value at 'snapmirrorRelationshipIds' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: ^(snapmirror-[0-9a-f]{17})$]", got None.
2. fsx|DescribeStorageVirtualMachinePeers (fsx-svm-peer-describe-paths#task#5): $.Message missing — expected "1 validation error detected: Value at 'storageVirtualMachinePeerIds' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: ^(svmpeer-[0-9a-f]{17})$]", got None.

Model grounding (services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/smithy-model/com-amazonaws-fsx-awssimbaapiservice-v20180301.json): list SnapmirrorRelationshipIds member -> SnapmirrorRelationshipId @pattern ^(snapmirror-[0-9a-f]{17})$; list StorageVirtualMachinePeerIds member -> StorageVirtualMachinePeerId @pattern ^(svmpeer-[0-9a-f]{17})$. Both operations bind BadRequest (client, httpError 400) whose Message targets ErrorMessage @length 1..256, so a 400 with a populated validation Message is representable on the modeled wire shape; the emulator simply omits it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture fsx-snapmirror-relationship-describe-scoping-and-absent-ids, step task#5 — DescribeSnapmirrorRelationships with a SnapmirrorRelationshipIds entry that violates ^(snapmirror-[0-9a-f]{17})$. Observe HTTP 400 and that the body has no Message member.
3. Cause 2: replay fixture fsx-svm-peer-describe-paths, step task#5 — DescribeStorageVirtualMachinePeers with a StorageVirtualMachinePeerIds entry that violates ^(svmpeer-[0-9a-f]{17})$. Observe HTTP 400 and that the body has no Message member.
4. Both must instead return the standard validation error Message, "<n> validation error detected: Value at '<wire member name>' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy regular expression pattern: <modeled pattern>]", with <wire member name> = snapmirrorRelationshipIds / storageVirtualMachinePeerIds and <modeled pattern> taken from the model, before this issue is closed.
