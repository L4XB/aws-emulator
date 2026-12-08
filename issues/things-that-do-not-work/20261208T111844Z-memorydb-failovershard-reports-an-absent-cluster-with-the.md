Issue-Source: trace-sweep-divergence
Issue-Trace: memorydb-cluster-and-snapshot-not-found-envelopes
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: memorydb-cluster-and-snapshot-not-found-envelopes
Issue-Shape-Id: com.amazonaws.memorydb#AmazonMemoryDB
Issue-Key: memorydb|FailoverShard|4xx->4xx|$.message
Issue-Commit: 09b1e69b1c68029f8bee911b59f8589ae74ce0e4

# memorydb FailoverShard reports an absent cluster with the update operation's wording

> _Note: this issue was identified against the code base at commit `09b1e69b1c68029f8bee911b59f8589ae74ce0e4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
FailoverShard

## Description
Cause 1 of 1: FailoverShard against a ClusterName the store holds no cluster for answers the right fault and status but the wrong error message — it reuses the cluster-UPDATE sentence instead of the sentence this operation words.

AWS: FailoverShard models ClusterNotFoundFault (Smithy: FailoverShard errors include ClusterNotFoundFault, awsQueryError code ClusterNotFound; shape doc "The specified cluster does not exist."). The recorded response for a FailoverShard naming an absent cluster is HTTP 400 with that fault and the message "Cluster <ClusterName> does not exist." Fixed text of this message is "Cluster " ... " does not exist." (with the trailing full stop); the only variable part is the cluster name taken verbatim from the request's ClusterName member. The Smithy model does not state message text, so the wording itself is recorded behavior only — but it is recorded as naming the requested cluster, which the emulator's sentence never does.

Emulator: the handler returns the same fault and status 400 but with the wholly fixed string "Cluster not found.", which carries no cluster name at all. Replay reports $.message value_mismatch: expected 'Cluster sim2real-probe-mdbcx-9dd25b16 does not exist.', got 'Cluster not found.' (the probe name there is just the fixture's generated cluster name filling the template — the requirement is that the request's ClusterName is echoed, not that literal value).

Why: MemoryDB words this refusal per operation, and the emulator collapses two of those wordings into one. A client that surfaces or parses the fault message — logs, user-facing errors, or test assertions that check the named cluster appears in the refusal — gets a message that identifies no resource, so it cannot tell which of several concurrent failover attempts referred to a cluster that is gone. Tooling that matches on the recorded sentence fails to recognise the condition at all.

Fix: belongs in the FailoverShard handler's cluster-lookup refusal (its error construction), which must build this operation's own sentence from the request's ClusterName rather than reusing the shared fixed update-path constant. The service's state module already keeps a separate sentence per operation for this condition (the delete's "Specified cluster does not exist", the update's "Cluster not found.", the describe's "Cluster <name> not found.", the referenced-cluster form "Cluster not found: <name>"); FailoverShard needs its own, naming the cluster, alongside them instead of borrowing the update's.

Traces: memorydb-cluster-and-snapshot-not-found-envelopes#task#4 (FailoverShard on a non-existent cluster; status matches at 400, only $.message diverges).

## Evidence
Fixture memorydb-cluster-and-snapshot-not-found-envelopes, step task#4, operation FailoverShard, verdict mismatch.
Expected: HTTP 400, ClusterNotFoundFault, message "Cluster <ClusterName> does not exist." (recording: 'Cluster sim2real-probe-mdbcx-9dd25b16 does not exist.').
Actual:   HTTP 400, ClusterNotFoundFault, message 'Cluster not found.'
Replay detail: $.message: value_mismatch (expected 'Cluster sim2real-probe-mdbcx-9dd25b16 does not exist.', got 'Cluster not found.'); divergence_key service=memorydb|FailoverShard|status=400->400|keys=$.message.
Source of the wrong text: services/service-com-amazonaws-memorydb-amazonmemorydb/src/ops/failover_shard.rs line 187 uses crate::state::CLUSTER_NOT_FOUND_MESSAGE, declared at services/service-com-amazonaws-memorydb-amazonmemorydb/src/state.rs line 3466 as the cluster-UPDATE sentence "Cluster not found." (its own doc comment notes the service words this condition per operation).

## Steps to Reproduce
1. Boot the emulator and point a MemoryDB client at it.
2. Call FailoverShard with a ClusterName that no cluster in the store uses (any unique name) and any ShardName, e.g. ClusterName="does-not-exist-1", ShardName="0001".
3. Observe HTTP 400 with ClusterNotFoundFault and message "Cluster not found.".
4. AWS answers the same fault/status with "Cluster does-not-exist-1 does not exist." — the requested cluster name embedded in the sentence.
5. Equivalently: replay fixture memorydb-cluster-and-snapshot-not-found-envelopes and inspect step task#4.
