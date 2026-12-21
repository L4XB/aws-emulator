Issue-Source: trace-sweep-divergence
Issue-Trace: elasticache-modify-user-id-and-access-string-pattern-edge
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elasticache-modify-user-id-and-access-string-pattern-edge elasticache-test-failover-letter-in-node-group-id-looked-up
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache|ModifyUser|2xx->2xx|$.ModifyUserResponse.ModifyUserResult.AccessString
Issue-Key: elasticache|TestFailover|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: elasticache|TestFailover|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 39f670ffd7a7d5f0e814e82ef18effc9e9292957

# ElastiCache ModifyUser echoes a rewritten AccessString and TestFailover raises the wrong fault class

> _Note: this issue was identified against the code base at commit `39f670ffd7a7d5f0e814e82ef18effc9e9292957`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyUser

## Description
This bundle carries 2 net-new causes that share ONE root fault: an ElastiCache operation handler decides its own result from first principles instead of reproducing AWS's post-validation semantics — one rewrites a value the caller supplied before echoing it back, the other picks its own fault class and message for a condition AWS classes differently. Both are decided inside the handler, after request validation.

NOTE ON RELATED OPEN ISSUES: the open issue 20261217T083454Z-elasticache-user-user-group-and-failover-handler-semantics.md describes the same two handlers (its Cause 1 is ModifyUser/DescribeUsers AccessString at step task#8, its Cause 4 is this very TestFailover condition), but its replay pointer does NOT cover either step replayed here: its Issue-Trace/Issue-Step bind only elasticache-modify-user-id-and-access-string-pattern-edge#task#8, and its Issue-Trace-Ids list bare fixture ids with no step half, so the replay reports both clusters below as unowned. They are therefore filed here with their own fixture#step bindings so a fixer actually re-replays them.

Cause 1 of 2: ModifyUser's own response reports an AccessString that is not the one the request set — the user-state term is dropped.
  AWS: ModifyUser's output is the User shape, whose AccessString member reports the user's effective access permissions string after the modification (Smithy: ModifyUser input member AccessString, target AccessString, pattern \S, documented 'Access permissions string used for this user.'; AppendAccessString is the separate appending path; output_shape User, member AccessString: String). An access string is an ordered sequence of terms that includes the user's enabled/disabled state term ('on' / 'off') alongside its key, channel and command rules, and AWS echoes the effective string with every term the request established, in the order it establishes them. The response string must therefore round-trip what the caller set, not a subset of it.
  Emulator: $.ModifyUserResponse.ModifyUserResult.AccessString drops the leading user-state term and returns only the remaining rules — the handler is re-serialising the access string from a partial internal model that has no slot for the on/off state rather than reporting the string it was given. Status 200 on both sides, so the defect is in the body only.
  Why: a client that sets an access string to disable a user and then relies on the echoed AccessString (or on the same value read back later) sees a string that no longer says the user is disabled, so it believes the account is still enabled, or it diffs desired-vs-actual state and loops re-applying a change that it is told never took effect. Combined with the append-vs-replace defect in the related issue, the effective ACL the emulator reports for a user cannot be trusted at all.
  Fix: ModifyUser's handler and the user state it writes — store and echo the full access string as supplied (or, if it is normalised, normalise it to a form that preserves every term including the on/off state), so the output User.AccessString round-trips the request.
  Traces: elasticache-modify-user-id-and-access-string-pattern-edge#task#7.

Cause 2 of 2: TestFailover on a node group with no replica raises TestFailoverNotAvailableFault with an automatic-failover message instead of InvalidParameterCombination.
  AWS: HTTP 400 with Error.Code `InvalidParameterCombination` (Smithy: TestFailover errors include InvalidParameterCombinationException, errorKind client, httpError 400, awsQueryError code `InvalidParameterCombination` / httpResponseCode 400 — AWS treats 'this shard has nothing to fail over to' as a bad combination of ReplicationGroupId and NodeGroupId, not as failover testing being unavailable). Message template, with the fixed text exactly as AWS words it: `Node group <nodeGroupId> needs a replica in order to test failover` — `<nodeGroupId>` is the NodeGroupId from the request (the only variable part; the rest of the sentence is fixed).
  Emulator: HTTP 400 with Error.Code `TestFailoverNotAvailableFault` and message `Replication group <replicationGroupId> has automatic failover disabled, so there is no automatic failover to test.` — a different modeled fault (TestFailoverNotAvailableFault is in the operation's error set, but it is not what AWS raises for this condition) whose message is keyed on the replication group's automatic-failover setting and interpolates the replication group id, where AWS's message names the node group and its missing replica.
  Why: the two faults call for different remediations — InvalidParameterCombination tells the client to add a replica to that shard (or pass a different NodeGroupId), while TestFailoverNotAvailableFault tells it failover testing is not available for the group at all. A client that branches on Error.Code takes the wrong remediation and never adds the replica, and the message names the wrong resource and the wrong reason, so a test or operator matching AWS's wording does not match.
  Fix: TestFailover's handler — decide this case on the target node group's replica count rather than on the replication group's AutomaticFailover setting, and raise InvalidParameterCombinationException with AWS's message text.
  Traces: elasticache-test-failover-letter-in-node-group-id-looked-up#task#7.

## Evidence
Two net-new mismatch clusters from trace set simparity-wire-aws-v1 (both with an empty owned_by and an empty stub_path, i.e. neither is covered by an open issue's replay key and neither is blocked by an unimplemented operation):

Cause 1 — elasticache-modify-user-id-and-access-string-pattern-edge#task#7, operation ModifyUser, status 200 -> 200 (expected -> actual):
  $.ModifyUserResponse.ModifyUserResult.AccessString: value_mismatch (expected 'off -@all', got '-@all')
  The emulator's value is the expected string with its leading user-state term removed. 'off -@all' is this run's requested access string filling the template; the requirement is that every term of the supplied access string, including the on/off state term, survives into the echoed value — not that any particular string appears.

Cause 2 — elasticache-test-failover-letter-in-node-group-id-looked-up#task#7, operation TestFailover, status 400 -> 400 (expected -> actual):
  $.ErrorResponse.Error.Code: value_mismatch (expected 'InvalidParameterCombination', got 'TestFailoverNotAvailableFault')
  $.ErrorResponse.Error.Message: value_mismatch (expected 'Node group 0001 needs a replica in order to test failover', got 'Replication group sim2real-probe-ectr-a87ec398 has automatic failover disabled, so there is no automatic failover to test.')
  In the expected message, 'Node group ' and ' needs a replica in order to test failover' are the fixed text and '0001' is the NodeGroupId taken from the request; the generated replication-group id 'sim2real-probe-ectr-a87ec398' in the emulator's message is a per-run value and is not itself a requirement.

Smithy evidence (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json):
  ModifyUser: input {UserId required, AccessString (pattern \S), AppendAccessString (pattern \S), ...}; output_shape User with member AccessString: String; AccessString documented 'Access permissions string used for this user.'
  TestFailover: input {ReplicationGroupId required, NodeGroupId required (length 1-4, pattern ^\d+$)}; errors include InvalidParameterCombinationException -> awsQueryError code 'InvalidParameterCombination', httpResponseCode 400, and TestFailoverNotAvailableFault -> code 'TestFailoverNotAvailableFault', httpResponseCode 400.

## Steps to Reproduce
1. Clone the repo, boot the emulator from this checkout and replay trace set simparity-wire-aws-v1 (replay_wire_corpus). Overall score was 92.8% with 42 mismatched steps; these two clusters report owned_by: [] and stub_path: "".
2. Cause 1: fixture elasticache-modify-user-id-and-access-string-pattern-edge, step task#7 — create a user, then call ModifyUser with an AccessString whose first term is the user-state term (e.g. a string of the form '<state> <rules>') and read $.ModifyUserResponse.ModifyUserResult.AccessString from the 200 response. The emulator returns the rules only, with the state term dropped; AWS echoes the full string.
3. Cause 2: fixture elasticache-test-failover-letter-in-node-group-id-looked-up, step task#7 — create a replication group whose node group has no replica and call TestFailover with that ReplicationGroupId and the node group's NodeGroupId. Expect HTTP 400, Error.Code 'InvalidParameterCombination' and Error.Message 'Node group <NodeGroupId> needs a replica in order to test failover'; the emulator returns Error.Code 'TestFailoverNotAvailableFault' with an automatic-failover-disabled message naming the replication group.
4. Re-replay both fixture steps after the fix; both must report verdict pass.
