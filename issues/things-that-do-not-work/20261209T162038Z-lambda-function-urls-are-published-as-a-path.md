Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-function-url-config-lifecycle
Issue-Step: task#8
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-function-url-config-lifecycle update-function-url-config-auth-type-case-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|CreateFunctionUrlConfig|2xx->2xx|$.FunctionUrl
Issue-Key: lambda|GetFunctionUrlConfig|2xx->2xx|$.FunctionUrl
Issue-Key: lambda|UpdateFunctionUrlConfig|2xx->2xx|$.FunctionUrl
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# Lambda function URLs are published as a path-style loopback address, not AWS's function-URL form

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFunctionUrlConfig

## Description
One net-new root cause, observed on three operations.

Cause 1 of 1: the FunctionUrl member does not have the shape AWS returns.
AWS: FunctionUrl is a required https URL of the form https://<url-id>.lambda-url.<region>.on.aws/ - the first host label is the per-config url id, the next two labels are 'lambda-url' and the region, and the path is '/'. The model even constrains it to 40-100 characters (Smithy: CreateFunctionUrlConfig output FunctionUrl required, length min 40 max 100; the same member is returned by GetFunctionUrlConfig and UpdateFunctionUrlConfig).
Emulator: publishes a path-style URL whose host is the emulator's shared listener and whose path carries the id ('/_aws/lambda-url/<32-hex id>/'), so the host has no url-id, no 'lambda-url' label and no region label at all. The fixture asserts the URL's shape, not a particular host or port, and the shape check fails.
Why: a client that parses the url id or the region out of the published URL, or that relies on the host being per-resource (Host header, cookie domain, SNI, CORS origin), gets a value it cannot parse. The requirement here is the address FORM, not the concrete host or port, which legitimately differ per environment - the emulator can mint a per-resource host of the documented shape and still serve it on its own listener.
Fix: the function-URL address construction shared by the CreateFunctionUrlConfig, GetFunctionUrlConfig and UpdateFunctionUrlConfig handlers.
Traces: lambda-function-url-config-lifecycle#task#8 (CreateFunctionUrlConfig), update-function-url-config-auth-type-case-rejected#task#6 (GetFunctionUrlConfig), update-function-url-config-auth-type-case-rejected#task#7 (UpdateFunctionUrlConfig)

The open behavioral issue 20261209T095639Z-lambda-control-plane-10-net-new-causes-capacity.md describes the same address defect as its Cause 10, grounded in behavioral check ids; it carries no replay key for these three wire steps, so they are filed here.

## Evidence
$.FunctionUrl: the recorded AWS value is shape-asserted (https://<url-id>.lambda-url.<region>.on.aws/); the emulator returned 'https://127.0.0.1:41255/_aws/lambda-url/6ba0f93a248e4dde98754552cfaaaca7/' from CreateFunctionUrlConfig (status 201) and 'https://127.0.0.1:44517/_aws/lambda-url/94a9e6b518e34f9aa1894a66ad743ea7/' from GetFunctionUrlConfig and UpdateFunctionUrlConfig (status 200). The host and port themselves are environment-specific; the divergence is that the URL has no <url-id>.lambda-url.<region> host labels and carries the id in the path.

## Steps to Reproduce
1. CreateFunctionUrlConfig on a function with AuthType='NONE' and parse the returned FunctionUrl: the host must be '<url-id>.lambda-url.<region>.<domain>' and the path '/'.
2. GetFunctionUrlConfig and UpdateFunctionUrlConfig for the same config and parse FunctionUrl the same way.
