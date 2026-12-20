Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default
Issue-Key: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default|_invoke#8|Timeout|response = lam.invoke(FunctionName=name, Payload=json.dumps(event).encode())
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 66a367420264e2536343cc1f93cd411477bf75cb

# lambda__sts: a function whose layer vendors boto3 under python/ never completes publish-layer -> create-function -> invoke, so the check is killed at its budget with no response

> _Note: this issue was identified against the code base at commit `66a367420264e2536343cc1f93cd411477bf75cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PublishLayerVersion

## Description
One net-new root cause, grounded in the behavioral check lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default, which the emulator never answers: the check is killed at its budget ('Check timed out after 60.0s') with no served response to compare, so none of the behavior below is observable.

Cause 1 of 1: the publish-a-vendored-SDK-layer -> attach-it-to-a-function -> invoke sequence does not complete, so a layer-supplied boto3 never shadows the managed runtime's copy and the in-function GetCallerIdentity is never reached.

AWS: recorded behavior only, with the documented layer contract (https://docs.aws.amazon.com/lambda/latest/dg/packaging-layers.html). PublishLayerVersion accepts a Content.ZipFile whose entries live under python/ and CompatibleRuntimes ['python3.13']; a function created with Layers=[<that LayerVersionArn>] has the layer extracted at /opt, and /opt/python precedes the managed runtime's own site-packages on the interpreter's import path, so `import boto3` inside the handler resolves to /opt/python/boto3/__init__.py and `import botocore` to /opt/python/botocore/__init__.py — the layer's version of the SDK, not the runtime's. That layer-supplied boto3 then resolves the STS endpoint by default endpoint resolution and signs as the function's execution-role session, so sts:GetCallerIdentity answers Arn = arn:<partition>:sts::<account>:assumed-role/<execution-role-name>/<function-name>. The fixed parts are the /opt/python import paths and the assumed-role ARN template; the partition, account, role name and function name are values from the request and the emulator's state, and the SDK version is whatever the layer packaged.

Emulator: no response of any kind is observed for this scenario. The whole sequence (PublishLayerVersion with a multi-megabyte vendored-SDK zip, CreateRole/PutRolePolicy, CreateFunction with Layers, Invoke) does not return within the check's 60-second budget, so the harness kills the check: 'Check timed out after 60.0s'. Which call in the sequence stalls is not reported. Hypothesis: the large layer archive is the trigger — the neighbouring open issues below report the same build mishandling layer contents and oversize layer payloads — but neither the model nor the replay output states where the time goes, so the only grounded fact is that the sequence never completes.

Why: a client that ships its own pinned boto3/botocore in a layer — the standard way to run a newer SDK than the managed runtime bundles — gets no answer at all here: either the layer never publishes, the function never becomes active, or the invoke never returns. Code that depends on the layer's SDK taking precedence over the runtime's, and on that SDK reaching AWS as the function's role session, cannot run.

Fix: the PublishLayerVersion handler and its layer-content storage, plus the layer mount/import-path assembly on the invoke path in the Lambda execution environment — the sequence must complete and the function must see the layer's python/ tree ahead of the managed runtime's site-packages, with GetCallerIdentity from inside the function answering the execution-role assumed-role ARN.

Related but NOT covering this cause: 20261118T101500Z-lambda-a-layers-native-file-is-not-loaded-or-run-and-a-large.md (a layer's native shared object is not loaded, and a large mount entry is held truncated — a different observable, and it does not carry this check's replay key), 20261107T212447Z-lambda-6-net-new-causes-timeout-error-text-oversize.md (the oversize-PublishLayerVersion REFUSAL wording, where AWS rejects; here the layer is within limits and must be accepted) and 20261217T065200Z-lambda-python-runtime-and-sandbox-5-causes-subprocess.md (python sandbox causes, including layer content, but not this publish-and-shadow sequence).

Traces: lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default.

## Evidence
Behavioral check lambda__sts.lambda-layer-boto3-shadows-the-runtime-sdk-and-reaches-sts-by-default, verdict [mismatch]:

  Error: Check timed out after 60.0s

No emulator response was captured, so there is no status, error code or body to quote — the divergence is that the sequence produces none.

What the check does, in order:
1. lam.publish_layer_version(LayerName=<name>, Content={"ZipFile": <the runner's own boto3/botocore/s3transfer/jmespath/dateutil/urllib3/six packaged under python/, models trimmed to sts>}, CompatibleRuntimes=["python3.13"]).
2. iam.create_role + put_role_policy for the execution role.
3. lam.create_function(Runtime="python3.13", Handler="index.handler", Code={"ZipFile": <index.py>}, Layers=[<LayerVersionArn>]).
4. lam.invoke of that function; the handler returns boto3.__file__, botocore.__file__, boto3.__version__ and sts.get_caller_identity()['Arn'].

What it then asserts, none of which was reached:
- got['boto3_file'] == '/opt/python/boto3/__init__.py'
- got['botocore_file'] == '/opt/python/botocore/__init__.py'
- got['boto3_version'] == <the version the layer packaged>
- got['arn'] == 'arn:<partition>:sts::<account>:assumed-role/<role-name>/<function-name>'

The account, partition, role name, function name, layer name and SDK version differ in every run and are not part of the requirement; the /opt/python import paths and the assumed-role ARN template are.

## Steps to Reproduce
1. Build a zip whose entries are a full boto3 + botocore + s3transfer + jmespath + dateutil + urllib3 + six tree rooted under python/ (a few megabytes, i.e. a realistic vendored-SDK layer).
2. Call PublishLayerVersion(LayerName=<name>, Content={ZipFile: <that zip>}, CompatibleRuntimes=["python3.13"]) and time it.
3. Create an execution role with no inline grants beyond the default trust for lambda.amazonaws.com.
4. Call CreateFunction(Runtime="python3.13", Handler="index.handler", Code={ZipFile: <a handler that returns boto3.__file__, botocore.__file__, boto3.__version__ and boto3.client('sts', region_name=os.environ['AWS_REGION']).get_caller_identity()['Arn']>}, Layers=[<LayerVersionArn>]) and wait for the function to become Active.
5. Invoke the function and read the payload. Each of steps 2, 4 and 5 should return promptly; on this build the sequence does not complete within 60 seconds and no payload is produced. Time each call separately to see which one stalls.
6. When it does answer, check boto3.__file__ == '/opt/python/boto3/__init__.py' and botocore.__file__ == '/opt/python/botocore/__init__.py' (the layer's copy, ahead of the managed runtime's site-packages), that boto3.__version__ is the version the layer packaged, and that the Arn is arn:<partition>:sts::<account>:assumed-role/<role-name>/<function-name>. Do NOT compare the generated layer/function/role names or the SDK version string against any one recording.
