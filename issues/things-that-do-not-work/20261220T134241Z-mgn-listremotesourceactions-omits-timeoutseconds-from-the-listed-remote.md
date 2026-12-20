Issue-Source: trace-sweep-divergence
Issue-Trace: mgn-remote-source-action-paging
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mgn-remote-source-action-paging
Issue-Shape-Id: com.amazonaws.mgn#ApplicationMigrationService
Issue-Key: mgn|ListRemoteSourceActions|2xx->2xx|$.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-abfdba25d6c67d0e0"].timeoutSeconds
Issue-Finder-Service: com.amazonaws.mgn#ApplicationMigrationService
Issue-Trace-Services: com.amazonaws.mgn#ApplicationMigrationService
Issue-Commit: 25e9c61b3bdbc6f9762a0d2e9999d2cc4831e449

# mgn ListRemoteSourceActions omits timeoutSeconds from the listed remote source action

> _Note: this issue was identified against the code base at commit `25e9c61b3bdbc6f9762a0d2e9999d2cc4831e449`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRemoteSourceActions

## Description
One net-new cause in mgn's remote-source-action read path, reported by the replay as unowned.

Cause 1 of 1: ListRemoteSourceActions returns a listed remote source action with no timeoutSeconds member (fixture mgn-remote-source-action-paging, step task#5).
AWS: Smithy: ListRemoteSourceActions (POST /ListRemoteSourceActions, http code 200) returns output member `items` targeting RemoteSourceActionsList, whose element shape com.amazonaws.mgn#RemoteSourceAction carries member `timeoutSeconds` -> RemoteSourceActionTimeoutSeconds, an integer with @range min 60 max 5400, documented as "The maximum time, in seconds, that the script can run on each source server." Recorded behavior: an action created with an explicit timeoutSeconds is listed with that same value on its item; the status is 200 and every other member of the item matches.
Emulator: answers 200, but the item selected by its arn has no timeoutSeconds member at all (the replay reports `$.items[arn="..."].timeoutSeconds: missing`). The arn and the timeout number in the recording are that run's values; the requirement is that whatever timeoutSeconds the create supplied is reported back on the listed item.
Why: a client cannot read remote-source-action configuration back from the listing. Paging actions to reconcile or re-apply configuration makes every action look as if it has no run timeout, and a client that round-trips a listed item into an update silently drops the configured timeout (or fails the @range 60..5400 constraint by sending nothing).
Fix: the remote-source-action read path - whichever of the CreateRemoteSourceAction state write that persists timeoutSeconds or the ListRemoteSourceActions item serializer drops it. Both the create response and the listing must carry the stored value.
Traces: mgn-remote-source-action-paging#task#5.

Related open issue: 20261217T044818Z-mgn-createremotesourceaction-skips-ssm-parameter-validation-then-refuses.md describes the same class of defect as its Cause 6, but its recorded replay key names a different, per-run generated remote-source-action arn (rsa-1dac7e35dc1368c50), so the step replayed here (arn rsa-abfdba25d6c67d0e0) is NOT covered by that issue's key and the replay reports it unowned. A fixer closing that issue should re-replay this fixture step too.

## Evidence
ListRemoteSourceActions, fixture mgn-remote-source-action-paging, step task#5 (cluster size 1): expected status 200, got 200 - the status and all other asserted members match. Sole divergence: $.items[arn="arn:aws:mgn:us-west-2:000000000000:remote-source-action/rsa-abfdba25d6c67d0e0"].timeoutSeconds: missing (expected 1800, got None).
Model grounding: com.amazonaws.mgn#RemoteSourceAction.timeoutSeconds -> RemoteSourceActionTimeoutSeconds (integer, @range 60..5400); ListRemoteSourceActionsResponse.items -> RemoteSourceActionsList of RemoteSourceAction.
The arn and the value 1800 are this recording's values, not the requirement; the requirement is that the timeoutSeconds supplied on the create is echoed on every read of that action.

## Steps to Reproduce
1. Replay fixture mgn-remote-source-action-paging. Step task#3 creates a remote source action with timeoutSeconds set (1800 in the recording) via POST /CreateRemoteSourceAction.
2. Step task#5 issues POST /ListRemoteSourceActions.
3. Inspect the returned items entry whose arn is the created action's arn: the emulator's item carries no timeoutSeconds member, while the recorded AWS response reports the timeout that was supplied at create time.
