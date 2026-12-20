Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.inference-router-serves-own-endpoint-and-leaves-it-on-delete
Issue-Key: sagemaker-inference-router-runtime|InvokeInferenceRouter|ServiceUnavailableException
Issue-Finder-Service: com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker com.amazonaws.sagemakerinferencerouterruntime#SageMakerInferenceRouterRuntime com.amazonaws.sagemakerruntime#AmazonSageMakerRuntime
Issue-Commit: ffddfbcc0a4a5d380b93e9daa3401b6e810af242

# sagemaker: InvokeInferenceRouter never reaches its InService destination endpoint — answers 503 ServiceUnavailableException "Destination <arn> didn't respond to the request." instead of the container's 200 response

> _Note: this issue was identified against the code base at commit `ffddfbcc0a4a5d380b93e9daa3401b6e810af242`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InvokeInferenceRouter

## Description
Cause 1 of 1: the inference-router data plane does not forward an invocation to the routing target's destination endpoint, so every InvokeInferenceRouter against a healthy, self-owned endpoint is refused.

AWS: Smithy (SageMaker Inference Router Runtime, restJson1): InvokeInferenceRouter POST /inference-routers/{InferenceRouterName}/invocations, success code 200, output members Body (@httpPayload), ContentType (Content-Type), InvokedRoutedResourceArn (X-Amzn-SageMaker-Invoked-Routed-Resource-Arn), RoutingReason (X-Amzn-SageMaker-Invoked-Routing-Reason), InvokedProductionVariant (X-Amzn-Invoked-Production-Variant). Doc: "Sends a real-time inference request to an inference router. In the request, you name the routing target...". When the router's only routing target holds one destination whose RoutingStatus DescribeInferenceRouter reports as Routable, and that destination is an endpoint in EndpointStatus InService in the caller's own account, AWS runs the request through the hosted container and answers 200: Body is whatever the container's output_fn produced, InvokedRoutedResourceArn is the destination endpoint ARN that served it, and InvokedProductionVariant is the variant name (here AllTraffic). The modeled refusals for a destination that cannot serve are ModelNotReadyException (429, retryable/throttling) when the container is not yet accepting traffic and ModelError (424) when the container itself errored; InternalDependencyException is 530. ServiceUnavailableException is the service-common 503 server error — it states the service itself is temporarily unavailable, not that a Routable destination is unreachable, and AWS does not use it for a healthy InService destination.

Emulator: the control plane accepts the whole setup — CreateEndpoint returns a well-formed ARN, DescribeEndpoint reaches InService, CreateInferenceRouter returns a well-formed inference-router ARN, and DescribeInferenceRouter reports Status InService with the single routing target and RoutingStatus Routable — and then the data plane refuses the invocation. InvokeInferenceRouter answers HTTP 503 with error code ServiceUnavailableException and message "Destination <destination-resource-arn> didn't respond to the request." Because 503 is retryable, botocore exhausts its retries and the call surfaces as "(reached max retries: 3)". Message anatomy: the fixed text is "Destination " ... " didn't respond to the request."; the only variable part is the destination ARN, taken from the routing target's Destinations[].ResourceArn (recorded as arn:aws:sagemaker:<region>:<account>:endpoint/<endpoint-name>). Both the status/code and the wording are emulator-invented — AWS has no such message for this condition.

Why: a client that stands a router in front of its own endpoint gets a hard 503 for every inference after the control plane told it the router is InService and the destination is Routable. The promised data plane is unusable: SDK retry logic burns its full budget and then throws, so router-fronted inference, routed-resource attribution (InvokedRoutedResourceArn) and variant attribution (InvokedProductionVariant) cannot be exercised at all, and the downstream contract that DeleteInferenceRouter leaves its destination endpoint InService and directly invocable is never reached. Callers also cannot distinguish a genuine service outage from a router that simply never wires through.

Fix: the InvokeInferenceRouter handler in the sagemaker-inference-router-runtime data plane — resolve the named RoutingTargetName to its Destinations, pick a destination whose RoutingStatus is Routable, dispatch the request body/ContentType/Accept to that endpoint's hosted container exactly as InvokeEndpoint does, and serialize the container's reply as the 200 response with Content-Type, X-Amzn-SageMaker-Invoked-Routed-Resource-Arn set to the destination ARN and X-Amzn-Invoked-Production-Variant set to the serving variant. Reserve ServiceUnavailableException for a genuinely unavailable service and use the modeled ModelNotReadyException / ModelError for a destination that cannot serve. Related open issues touch the control plane only and do not cover this invoke path: 20261216T194000Z-sagemaker-lineage-and-algorithm-lookups-mis-answer-createinferencerouter.md and 20261220T161122Z-sagemaker-refusal-messages-diverge-from-aws-wording-createinferencerouter.md.

Traces: sagemaker.inference-router-serves-own-endpoint-and-leaves-it-on-delete.

## Evidence
Expected (AWS): HTTP 200 from InvokeInferenceRouter; Body is the container's result (for the check's model, json.dumps({"scaled": [7, 14, 35]}) for input {"values": [1, 2, 5]}); X-Amzn-SageMaker-Invoked-Routed-Resource-Arn equals the destination endpoint ARN returned by CreateEndpoint; X-Amzn-Invoked-Production-Variant equals AllTraffic.

Actual (emulator): HTTP 503, Error.Code = ServiceUnavailableException, Error.Message = "Destination arn:aws:sagemaker:us-west-2:000000000000:endpoint/sim2real-behav-smir-ep-04734024f89b didn't respond to the request." (the ARN is the per-run destination value filling the template; the fixed text is "Destination … didn't respond to the request."). botocore surfaces it as:
  botocore.errorfactory.ServiceUnavailableException: An error occurred (ServiceUnavailableException) when calling the InvokeInferenceRouter operation (reached max retries: 3): Destination <endpoint-arn> didn't respond to the request.

All preconditions were satisfied by the emulator itself before the refusal: DescribeEndpoint == InService, DescribeInferenceRouter Status == InService with RoutingTargets[0].RoutingPreference == LocalRegionFirst and Destinations[0].RoutingStatus == Routable naming exactly that endpoint ARN.

## Steps to Reproduce
1. Create an S3 bucket and upload a framework model tarball containing code/inference.py (model_fn/input_fn/predict_fn/output_fn that scales each input value by a factor only the loaded model holds).
2. Create an IAM execution role SageMaker can assume with read on the artifact and log write.
3. CreateModel with a pytorch-inference framework container and that ModelDataUrl; CreateEndpointConfig with one variant AllTraffic; CreateEndpoint; poll DescribeEndpoint until EndpointStatus == InService.
4. CreateInferenceRouter with a single RoutingTarget named "scorer" whose Destinations is [{ResourceArn: <endpoint ARN>}]; poll DescribeInferenceRouter until Status == InService and confirm Destinations[0].RoutingStatus == "Routable".
5. Call InvokeInferenceRouter(InferenceRouterName=<router>, RoutingTargetName="scorer", Body=json.dumps({"values": [1, 2, 5]}), ContentType="application/json", Accept="application/json") on the sagemaker-inference-router-runtime client.
6. Observe HTTP 503 ServiceUnavailableException "Destination <endpoint-arn> didn't respond to the request." repeated until the SDK retry budget is exhausted, instead of a 200 carrying the container's result and the invoked-resource/variant headers.
