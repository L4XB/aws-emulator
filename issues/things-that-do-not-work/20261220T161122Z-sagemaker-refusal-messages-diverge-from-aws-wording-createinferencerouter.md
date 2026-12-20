Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-inference-router-create-describe-list-delete
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-inference-router-create-describe-list-delete sagemaker-list-cluster-nodes-unknown-cluster-refusals
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateInferenceRouter|4xx->4xx|$.Message
Issue-Key: sagemaker|ListClusterNodes|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 63113602e205db05153c7e3490cab655ef981980

# SageMaker refusal messages diverge from AWS wording (CreateInferenceRouter, ListClusterNodes)

> _Note: this issue was identified against the code base at commit `63113602e205db05153c7e3490cab655ef981980`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateInferenceRouter

## Description
Two net-new causes. Both answer the right HTTP status and the right error CODE, and diverge only in the message SENTENCE, which for both of these error classes is fixed text AWS words one way.

Cause 1 of 2 — CreateInferenceRouter's name-already-in-use refusal is worded by the emulator and quotes the resolved ARN instead of the requested name.
AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) declares CreateInferenceRouter with errors ConflictException, ResourceAlreadyExists and ResourceLimitExceeded (all errorKind client, HTTP 400, httpErrorDefaulted); ResourceAlreadyExists is documented "The resource that you are trying to create already exists. Use a different resource name, or delete the existing resource before retrying." InferenceRouterName is @required, @length 1..63, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$ and documented "The name must be unique within your account in the current Amazon Web Services Region. The name is case sensitive." The model does not state the message text, so for the wording this is recorded behavior only: the recording shows AWS answering 400 with error code ResourceAlreadyExists and the message "An inference router named <InferenceRouterName> already exists." The FIXED text is "An inference router named " ... " already exists."; the single variable part is the InferenceRouterName taken from the request (never an ARN, never a minted id).
Emulator: status 400 and code ResourceAlreadyExists are correct, but the message is 'Cannot create already existing inference router "<routerArn>".' — a different sentence, built around the ARN the handler resolved from the name rather than around the name the request carried, and ending in a quoted ARN plus a period.
Why: a second create of a name the account already holds is the one conflict a caller distinguishes by message, because ResourceAlreadyExists is the same code for every already-exists condition of this service. A client that matches AWS's sentence (a substring/prefix test on "An inference router named", or a parse that lifts the conflicting NAME out of the message to report or retry under another name) matches nothing against the emulator, and a parse that does fire gets an ARN where a name is expected.
Fix: the refusal wording in the create handler — the inline format! in the name-collision arm of ops/create_inference_router.rs; it belongs in a state wording helper beside this service's other inference-router sentences so one place states it. Only the message string changes; the code and status already match.
Traces: sagemaker-inference-router-create-describe-list-delete#task#4.

Cause 2 of 2 — ListClusterNodes' cluster-not-found refusal for an ARN-addressed cluster carries a 'ClusterNotExistsException: ' class token AWS does not put in this operation's message.
AWS: Smithy declares ListClusterNodes with exactly one modeled error, ResourceNotFound (errorKind client, HTTP 400, httpErrorDefaulted), and ClusterName targeting ClusterNameOrArn (@required, @length 0..256, @pattern ^((arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:cluster/[a-z0-9]{12})|([a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}))$), so the same member takes a name or a cluster ARN. The model states no message text, so this is recorded behavior only: the recording shows AWS answering a well-formed cluster ARN the account holds no cluster for with 400, code ResourceNotFound and the message "Specified cluster not found" — the whole message is fixed text, interpolating nothing from the request, and carrying NO class token.
Emulator: status 400 and code ResourceNotFound are correct, but the message is "ClusterNotExistsException: Specified cluster not found" — the fixed sentence with a leading error-class token prepended.
Why: a client that keys on the recorded sentence (an equality test, or a split on ': ' to classify) reads the emulator's message as a different, class-prefixed failure, so an unknown cluster on the node inventory is graded as an unclassified or differently-classified not-found. This is the mirror image of the already-open 20261215T045742Z-sagemaker-the-hyperpod-cluster-not-found-refusal-for.md, which records AWS DOING prefix this sentence for the ARN-addressed cluster READERS (AttachClusterNodeVolume, DescribeCluster): that issue does not cover this step, and a fix that satisfies it by prefixing the shared ARN branch for everyone is exactly what produces this divergence.
Fix: the scope of the class prefix in this service's cluster wording — crate::state::cluster_not_found's ARN branch (which returns arn_cluster_not_found()) is reached by the node inventory too, so the prefix must be scoped to the operations whose recordings carry it instead of applied in the shared ARN branch; ListClusterNodes must answer the bare condition sentence. The by-name branch ("Cluster with name <identifier> not found") and the node-not-found constant are unaffected.
Traces: sagemaker-list-cluster-nodes-unknown-cluster-refusals#task#2.

## Evidence
Cause 1 — fixture sagemaker-inference-router-create-describe-list-delete, step task#4, CreateInferenceRouter re-creating a name the account already holds:
  Expected (recorded AWS): HTTP 400, error ResourceAlreadyExists, Message = "An inference router named <InferenceRouterName> already exists."
     fixed text: "An inference router named " + " already exists."; variable part: the request's InferenceRouterName.
     (recorded instance: 'An inference router named sim2real-probe-sagemaker-ir-5f819786 already exists.')
  Actual (emulator): HTTP 400, error ResourceAlreadyExists, Message = 'Cannot create already existing inference router "<routerArn>".'
     (recorded instance: 'Cannot create already existing inference router "arn:aws:sagemaker:us-west-2:000000000000:inference-router/sim2real-probe-sagemaker-ir-5f819786".')
  Replay cluster: service=sagemaker|CreateInferenceRouter|status=400->400|keys=$.Message — "$.Message: value_mismatch".
  In the checkout: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/create_inference_router.rs:244-256 (the store.inference_routers.contains_key arm formats the message inline at lines 250-252).

Cause 2 — fixture sagemaker-list-cluster-nodes-unknown-cluster-refusals, step task#2, ListClusterNodes against a well-formed cluster ARN the account holds no cluster for:
  Expected (recorded AWS): HTTP 400, error ResourceNotFound, Message = "Specified cluster not found" (entirely fixed text, no class token, nothing interpolated).
  Actual (emulator): HTTP 400, error ResourceNotFound, Message = "ClusterNotExistsException: Specified cluster not found".
  Replay cluster: service=sagemaker|ListClusterNodes|status=400->400|keys=$.Message — "$.Message: value_mismatch (expected 'Specified cluster not found', got 'ClusterNotExistsException: Specified cluster not found')".
  In the checkout: services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_cluster_nodes.rs:232-237 raises ResourceNotFound with store.cluster_not_found(&input.cluster_name); services/service-com-amazonaws-sagemaker-sagemaker/src/state.rs:4448-4453 routes an ARN-form identifier to arn_cluster_not_found(), built from state.rs:4408 CLUSTER_NOT_FOUND = "Specified cluster not found" and state.rs:4416 CLUSTER_NOT_EXISTS_CLASS = "ClusterNotExistsException"; the by-name arm returns "Cluster with name {identifier} not found" and is not involved.

Related open issues that do NOT cover either cause: 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md (filed when CreateInferenceRouter answered NotImplemented — it now serves, and the already-exists wording is net-new), 20261210T034307Z-sagemaker-create-time-refusal-messages-use-emulator-wording.md (other create-time messages, not this one), and 20261215T045742Z-sagemaker-the-hyperpod-cluster-not-found-refusal-for.md (the ARN-addressed cluster READERS, which AWS does prefix).

## Steps to Reproduce
Cause 1 (CreateInferenceRouter):
1. Boot the emulator and point a botocore sagemaker client at it.
2. name = 'probe-router-1'; targets = [{'Name': 't1', 'Destinations': [{'ResourceArn': '<any endpoint arn>'}]}]
3. sagemaker.create_inference_router(InferenceRouterName=name, RoutingTargets=targets) — succeeds.
4. Call it again with the SAME name.
5. Observe ClientError: Code 'ResourceAlreadyExists' (correct), Message 'Cannot create already existing inference router "arn:aws:sagemaker:<region>:<acct>:inference-router/probe-router-1".'. AWS answers 'An inference router named probe-router-1 already exists.'
6. Re-replay sagemaker-inference-router-create-describe-list-delete (step task#4) to confirm a fix.

Cause 2 (ListClusterNodes):
1. Build an ARN for a HyperPod cluster that was never created, matching the modeled ARN form: arn = f"arn:aws:sagemaker:{region}:{account}:cluster/{'a1b2c3d4e5f6'}".
2. sagemaker.list_cluster_nodes(ClusterName=arn).
3. Observe ClientError: Code 'ResourceNotFound' (correct), Message 'ClusterNotExistsException: Specified cluster not found'. AWS answers the bare 'Specified cluster not found' for this operation.
4. For contrast, sagemaker.describe_cluster(ClusterName=arn) is the arm whose recording DOES carry the 'ClusterNotExistsException: ' prefix (see 20261215T045742Z), so the prefix must be scoped rather than removed outright.
5. Re-replay sagemaker-list-cluster-nodes-unknown-cluster-refusals (step task#2) to confirm a fix.
