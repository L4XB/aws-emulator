Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: deadline.queue-refuses-a-storage-profile-missing-its-required-location-rejected
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline.queue-refuses-a-storage-profile-missing-its-required-location-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded and returned {result!r}")
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 628f580af112176c746d560fd54656a0f591a123

# deadline UpdateQueue accepts an allowed storage profile that lacks a file system location the queue requires

> _Note: this issue was identified against the code base at commit `628f580af112176c746d560fd54656a0f591a123`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateQueue

## Description
This issue has 1 cause and it must be closed before submitting.

Cause 1 of 1: UpdateQueue adds a storage profile to a queue's allowed list without checking that the profile defines every file system location the queue requires.

AWS: Smithy: UpdateQueue (PATCH /2023-10-12/farms/{farmId}/queues/{queueId}) takes allowedStorageProfileIdsToAdd (target AllowedStorageProfileIds, @length max 20, @uniqueItems, members @pattern ^sp-[0-9a-f]{32}$) and models ValidationException (errorKind client, httpError 400) whose required members are message and reason (ValidationExceptionReason: UNKNOWN_OPERATION | CANNOT_PARSE | FIELD_VALIDATION_FAILED | OTHER). A queue created with requiredFileSystemLocationNames (CreateQueue) / amended with requiredFileSystemLocationNamesToAdd may only allow storage profiles whose fileSystemLocations define every one of those names. Recorded behavior: the add is refused with HTTP 400, error code ValidationException and the message whose FIXED text is "Storage profile id: " ... " does not have required file system location." with ONE variable part — the offending storage profile id taken from allowedStorageProfileIdsToAdd in the request (the check masks it as <sp>); the queue is left exactly as it was. The same UpdateQueue call is accepted (200) once UpdateStorageProfile adds the required location to that profile, so the refusal is a precondition on the profile's locations, not on the id.

Emulator: the call succeeds. UpdateQueue(farmId=<farm>, queueId=<queue>, allowedStorageProfileIdsToAdd=[<profile lacking the required location>]) answers HTTP 200 with an empty JSON body (content-length 2, '{}'), no ValidationException, and the profile is recorded as allowed on the queue. The replay reports: "expected a refusal, but the call succeeded and returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}}". The preceding positive control in the same check (allowing a profile that DOES define the required location, then ListStorageProfilesForQueue) passes, so the queue's requiredFileSystemLocationNames are stored but never consulted when profiles are allowed.

Why: a client that models queue/storage-profile compatibility relies on this refusal to catch a misconfigured storage profile at configuration time. Against the emulator the association is accepted, so the client's ValidationException handling (re-reading the profile, calling UpdateStorageProfile to add the location, surfacing a configuration error) is never exercised, and the queue's allowed list — read back through ListStorageProfilesForQueue, GetQueue.allowedStorageProfileIds and GetStorageProfileForQueue — contains a profile that AWS would never have put there. Jobs planned against that profile would be schedulable in the emulator and rejected on AWS.

Fix: the UpdateQueue handler's validation — before mutating the queue's allowed-storage-profile state, resolve each id in allowedStorageProfileIdsToAdd and verify its fileSystemLocations cover every name in the queue's requiredFileSystemLocationNames; on failure serialize ValidationException (400, x-amzn-errortype, required message and reason) and leave the queue's state untouched, so the subsequent reads still show only the previously allowed profiles.

Related but not covering this: the open issue 20261213T052602Z-deadline-queue-membership-and-storage-profile-checks-accept.md carries GetStorageProfileForQueue's wrong error class for a profile that is not in the queue's allowed list (its cause 3) and AssociateMemberToQueue; it does not carry UpdateQueue's required-file-system-location precondition, and the replay reports this check with no owning issue.

Traces: behavioral check deadline.queue-refuses-a-storage-profile-missing-its-required-location-rejected.

## Evidence
Check deadline.queue-refuses-a-storage-profile-missing-its-required-location-rejected, at the UpdateQueue refusal step (check line 148):

Expected (AWS): ClientError with Error.Code == "ValidationException", HTTP 400, Error.Message == "Storage profile id: <sp> does not have required file system location." where <sp> is the storage profile id passed in allowedStorageProfileIdsToAdd (fixed text: "Storage profile id: " and " does not have required file system location."); the queue unchanged afterwards (ListStorageProfilesForQueue and GetQueue.allowedStorageProfileIds still show only the previously allowed profile).

Actual (emulator): HTTP 200 with body {} — AssertionError: expected a refusal, but the call succeeded and returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/json', 'content-length': '2', ...}, 'RetryAttempts': 0}}. No error code, no message, and the lacking profile is added to the queue's allowed list.

Setup that distinguishes the case: farm holds two LINUX storage profiles — one with fileSystemLocations [{name: "Assets", path: /mnt/assets, type: SHARED}], one with only [{name: "Scratch", path: /var/scratch, type: LOCAL}] — and the queue is created with requiredFileSystemLocationNames=["Assets"]. Allowing the first profile succeeds on both AWS and the emulator; allowing the second must be refused and is not.

## Steps to Reproduce
1. CreateFarm.
2. CreateStorageProfile(farmId, osFamily=LINUX, fileSystemLocations=[{name: "Assets", path: "/mnt/assets", type: "SHARED"}]) -> ready profile.
3. CreateStorageProfile(farmId, osFamily=LINUX, fileSystemLocations=[{name: "Scratch", path: "/var/scratch", type: "LOCAL"}]) -> lacking profile.
4. CreateQueue(farmId, requiredFileSystemLocationNames=["Assets"]).
5. UpdateQueue(farmId, queueId, allowedStorageProfileIdsToAdd=[ready]) — succeeds; ListStorageProfilesForQueue returns {ready}.
6. UpdateQueue(farmId, queueId, allowedStorageProfileIdsToAdd=[lacking]) — OBSERVE HTTP 200 with {} instead of HTTP 400 ValidationException "Storage profile id: <lacking> does not have required file system location."; ListStorageProfilesForQueue and GetQueue.allowedStorageProfileIds now include <lacking>.
7. Re-replay behavioral check deadline.queue-refuses-a-storage-profile-missing-its-required-location-rejected to confirm the fix (it continues on to assert GetStorageProfileForQueue's refusal for the not-allowed profile, then that UpdateStorageProfile adding the "Assets" location makes the identical UpdateQueue succeed).
