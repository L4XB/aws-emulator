Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.lineage-run-event-links-input-dataset-upstream-of-output
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.lineage-run-event-links-input-dataset-upstream-of-output|run#22|AssertionError|assert upstream == want, f"walking upstream from the output reached {upstream!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: e61b14d96e5a8fc2c59815252fb3f145a67a5c33

# datazone: an OpenLineage run event wires the output dataset directly to the JOB node, so the per-run JobRunLineageNodeType hop is missing from the upstream walk

> _Note: this issue was identified against the code base at commit `e61b14d96e5a8fc2c59815252fb3f145a67a5c33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PostLineageEvent

## Description
One net-new cause in the DataZone lineage graph builder, reached from a different check than the ones already filed.

Related open issue: 20261209T131755Z-datazone-lineage-graph-wires-datasets-to-job-nodes.md describes the same family of defect in its Cause 2, but it carries replay keys only for datazone.lineage-complete-run-event-builds-dataset-graph-until-deleted and datazone.lineage-run-events-version-job-node-history; it does not carry this check's key, so this failing check is not covered by it and is filed here with its own replay key. A fixer closing that issue should re-replay this check id too. Also note 20261209T121748Z-datazone-lineage-events-and-graph-queries-use-the.md covers GetLineageEvent/QueryGraph projection concerns, not this edge.

Cause 1 of 1: the output dataset node's immediate upstream is the job node instead of the job-run node.

AWS: processing an OpenLineage COMPLETE run event through PostLineageEvent materialises three kinds of lineage node and wires them input dataset -> job RUN -> output dataset. The output dataset node (typeName "amazon.datazone.DatasetLineageNodeType", sourceIdentifier "<namespace>/<output name>") has exactly one entry in upstreamNodes, and GetLineageNode on that entry answers typeName "amazon.datazone.JobRunLineageNodeType" with sourceIdentifier "<job namespace>.<job name>/<run.runId>"; that run node's own single upstream is the input dataset node ("amazon.datazone.DatasetLineageNodeType", sourceIdentifier "<namespace>/<input name>"). The job node ("amazon.datazone.JobLineageNodeType", sourceIdentifier "<job namespace>.<job name>", no runId) is not on the dataset-to-dataset path. Smithy: GetLineageNode GET /v2/domains/{domainIdentifier}/lineage/nodes/{identifier}, 200, output members typeName (required), sourceIdentifier, upstreamNodes/downstreamNodes (LineageNodeReferenceList); PostLineageEvent POST /v2/domains/{domainIdentifier}/lineage/events with the OpenLineage document as the httpPayload blob. The node typeNames and the "<ns>.<job>/<runId>" source-identifier shape are recorded behavior (the model does not enumerate managed node types). Every value in those identifiers comes from the posted event — namespace, job name and run.runId — and is never a literal from one run.

Emulator: walking upstream from the output dataset reaches the JOB node — {"<ns>.nightly-copy": "amazon.datazone.JobLineageNodeType", "<ns>/orders_raw": "amazon.datazone.DatasetLineageNodeType"} — where AWS reaches the RUN node, {"<ns>.nightly-copy/<runId>": "amazon.datazone.JobRunLineageNodeType", "<ns>/orders_raw": "amazon.datazone.DatasetLineageNodeType"}. The run-scoped node is absent from the graph entirely on this path: the dataset was attached to the job, not to the run. HTTP status and error codes are not involved — every call in the check returned 200.

Why: a client doing impact analysis or rendering lineage cannot tell which RUN produced a given dataset version. All runs of a job collapse onto a single edge, so run-level provenance (which inputs a specific run read, when it ran, whether it succeeded) is unrecoverable, and a client walking upstream one hop from a dataset gets a job identifier where AWS gives it a run identifier — the two have different typeNames and different sourceIdentifier shapes, so parsing code built against AWS breaks.

Fix: the PostLineageEvent event-processing / graph-builder state that creates dataset, job and job-run nodes and their edges. The run node must be created keyed by (job, run.runId) with typeName amazon.datazone.JobRunLineageNodeType and sourceIdentifier "<job namespace>.<job name>/<runId>", the output dataset's upstreamNodes must point at that run node, and the run node's upstreamNodes must point at the input dataset nodes; the job node sits above the run, not between the datasets.

Traces: datazone.lineage-run-event-links-input-dataset-upstream-of-output.

## Evidence
Replay of simparity-behavioral-aws-v1 (datazone 60/75 passed; this is one of the failures).

[mismatch] datazone.lineage-run-event-links-input-dataset-upstream-of-output
check_datazone_lineage_run_event_links_input_dataset_upstream_of_output.py line 215:
AssertionError: walking upstream from the output reached {'<ns>.nightly-copy': 'amazon.datazone.JobLineageNodeType', '<ns>/orders_raw': 'amazon.datazone.DatasetLineageNodeType'}, expected {'<ns>.nightly-copy/<runId>': 'amazon.datazone.JobRunLineageNodeType', '<ns>/orders_raw': 'amazon.datazone.DatasetLineageNodeType'}
(the recorded run showed namespace 'sim2real-ns-b347695ef92e' and runId 'aec8ba45-12f6-4a3f-ae4e-f1fe3388f969'; both are per-run values generated by the check, the requirement is the identifier shape '<job namespace>.<job name>/<run.runId>' taken from the posted event.)

Everything before the upstream walk matched AWS: the output dataset node itself was created with typeName amazon.datazone.DatasetLineageNodeType, name 'orders_clean', sourceIdentifier '<ns>/orders_clean', an empty downstreamNodes, and the posted event reached processingStatus SUCCESS. Only the identity/type of the node it is attached to upstream diverges.

Model (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): PostLineageEvent POST /v2/domains/{domainIdentifier}/lineage/events -> 200 {id, domainId}; GetLineageNode GET /v2/domains/{domainIdentifier}/lineage/nodes/{identifier} -> 200 with required typeName, plus sourceIdentifier, upstreamNodes, downstreamNodes; ListLineageNodeHistory GET .../history -> nodes.

## Steps to Reproduce
1. CreateDomain with a DataZone-assumable execution role; wait until GetDomain reports status AVAILABLE.
2. GetLineageNode(domainIdentifier=<domain>, identifier="<ns>/orders_clean") -> expect ResourceNotFoundException "The given LineageNode doesn't exist. Try creating LineageNode before accessing it." (this part passed).
3. PostLineageEvent(domainIdentifier=<domain>, event=<OpenLineage document>) where the document is eventType=COMPLETE, job={namespace: "<ns>", name: "nightly-copy"}, run={runId: <uuid>}, inputs=[{namespace: "<ns>", name: "orders_raw"}], outputs=[{namespace: "<ns>", name: "orders_clean"}]. Poll GetLineageEvent until processingStatus is SUCCESS.
4. GetLineageNode(domainIdentifier=<domain>, identifier="<ns>/orders_clean") and follow each id in upstreamNodes (up to 3 hops), collecting (sourceIdentifier -> typeName).
   Observed: {"<ns>.nightly-copy": "amazon.datazone.JobLineageNodeType", "<ns>/orders_raw": "amazon.datazone.DatasetLineageNodeType"}.
   Expected: {"<ns>.nightly-copy/<runId>": "amazon.datazone.JobRunLineageNodeType", "<ns>/orders_raw": "amazon.datazone.DatasetLineageNodeType"} — i.e. the output dataset's single upstream is the run node, whose single upstream is the input dataset.
5. Replay the check id in trace_ids.
