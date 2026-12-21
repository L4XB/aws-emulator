Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.browser-session-binary-certificate-secret-rejected bedrock-agentcore.browser-session-certificate-secret-unreadable-by-caller-rejected bedrock-agentcore.browser-session-eleventh-certificate-rejected bedrock-agentcore.browser-session-extension-non-zip-content-type-rejected bedrock-agentcore.invoke-browser-mouse-move-outside-session-viewport-rejected bedrock-agentcore.invoke-browser-mouse-drag-end-outside-session-viewport-rejected bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected bedrock-agentcore.process-payment-ignores-unmodelled-connector-id-member
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.browser-session-binary-certificate-secret-rejected|run#17|AssertionError|assert graded == ("ValidationException",
Issue-Key: bedrock-agentcore.browser-session-certificate-secret-unreadable-by-caller-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but a session started: {answer.get('sessionId')!r}")
Issue-Key: bedrock-agentcore.browser-session-eleventh-certificate-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: bedrock-agentcore.browser-session-extension-non-zip-content-type-rejected|run#17|AssertionError|assert message.startswith(
Issue-Key: bedrock-agentcore.invoke-browser-mouse-move-outside-session-viewport-rejected|run#10|AssertionError|assert got == want, f"a move one past the bound to ({x}, {y}) was answered {got!r}"
Issue-Key: bedrock-agentcore.invoke-browser-mouse-drag-end-outside-session-viewport-rejected|run#10|AssertionError|assert got == ("ValidationException", f"Coordinates (endX={_WIDTH - 1}, endY=300) must be "
Issue-Key: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries|run#7|AssertionError|assert not failed, f"importing pandas, numpy and matplotlib failed: {text[:800]!r}"
Issue-Key: bedrock-agentcore|InvokeCodeInterpreter|413
Issue-Key: bedrock-agentcore.process-payment-ignores-unmodelled-connector-id-member|run#22|AssertionError|assert control_answer == expected, f"the modelled body answered {control_answer!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 039e20fddbafd376dd0581af48db95dce0f801b7

# bedrock-agentcore: 8 net-new browser/code-interpreter/payments causes — certificate and viewport refusals missing or misworded, code-interpreter sandbox and body cap wrong, ProcessPayment misclassified

> _Note: this issue was identified against the code base at commit `039e20fddbafd376dd0581af48db95dce0f801b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBrowserSession

## Description
Eight net-new root causes on the bedrock-agentcore data plane, all grounded in failing behavioral checks. They split into browser-session certificate/extension validation (causes 1-4), the InvokeBrowser viewport gate (cause 5), the code-interpreter sandbox and its request-body cap (causes 6-7) and the ProcessPayment error classification (cause 8). The open issue 20261219T205745Z-bedrock-agentcore-s3-sourced-browser-assets-are-refused.md covers only the S3 SIZE and ACCESS-DENIED messages for browser assets; none of the causes below is covered by it.

Cause 1 of 8: a certificate secret that holds only SecretBinary is reported as malformed PEM instead of as a secret holding no certificate.
AWS: StartBrowserSession reads each certificates[].location.secretsManager.secretArn with GetSecretValue and consumes the secret's STRING value. A secret created with only a binary value has no string value, so the service treats it as a secret that carries no certificate and refuses with the modeled ValidationException (Smithy: StartBrowserSession errors include ValidationException, httpError 400) and the message "Failed to set up certificate. Validate your certificate config: Certificate secret not found in Secrets Manager: <secretArn>". Fixed text: "Failed to set up certificate. Validate your certificate config: Certificate secret not found in Secrets Manager: "; the only variable part is the secret ARN named by the request.
Emulator: ValidationException with "Failed to set up certificate. Validate your certificate config: Certificate content is not valid PEM/X.509 format: <secretArn>. Check your certificate format in Secrets Manager." — it reports a format failure on content it never had, and appends a sentence AWS does not send for this class.
Why: a client that distinguishes "the secret has no certificate value" (fix the secret) from "the certificate bytes are malformed" (fix the PEM) is sent to the wrong remedy.
Fix: the StartBrowserSession handler's certificate-resolution path — the branch that decides between "no string value" and "unparsable PEM".
Traces: bedrock-agentcore.browser-session-binary-certificate-secret-rejected.

Cause 2 of 8: a certificate secret the CALLER may not read starts a session instead of being refused.
AWS: the certificate secret is fetched with the caller's credentials. When the caller's identity-based policy does not allow secretsmanager:GetSecretValue on that secret, StartBrowserSession is refused with ValidationException and a message that WRAPS Secrets Manager's own denial: "Failed to set up certificate. Validate your certificate config: Unexpected error fetching certificate: <secretArn> [AccessDeniedException]. Check your certificate config in Secrets Manager and provide a valid certificate. Reason: User: <caller-arn> is not authorized to perform: secretsmanager:GetSecretValue on resource: <secretArn> because no identity-based policy allows the secretsmanager:GetSecretValue action", followed by the " (Service: SecretsManager, ...)" envelope whose request id and attempt count are per-run. Fixed text: the "Failed to set up certificate. ... Unexpected error fetching certificate: ", " [AccessDeniedException]. Check your certificate config in Secrets Manager and provide a valid certificate. Reason: " frame plus Secrets Manager's standard not-authorized sentence; variable parts: the secret ARN from the request and the assumed-role ARN of the caller. No session is left under the refused name, and once the policy is widened the identical request starts a READY session reporting that certificate.
Emulator: the request is ACCEPTED — a session id is returned and the session becomes READY — so the caller's authorization to read the certificate secret is never evaluated.
Why: the emulator grants a browser session a certificate its caller has no permission to read. Any test of least-privilege certificate access passes here and fails on AWS, and the modeled refusal class is unreachable.
Fix: the StartBrowserSession handler's certificate-resolution path must perform the GetSecretValue as the caller and surface the authorization failure, instead of resolving the secret with service-side access.
Traces: bedrock-agentcore.browser-session-certificate-secret-unreadable-by-caller-rejected.

Cause 3 of 8: the over-limit certificate-count refusal is punctuated differently from AWS.
AWS: ten certificates are accepted on one session; the eleventh is refused with ValidationException and the message "Number of certificates (<N>) exceeds the maximum allowed (10), You can add a maximum of 10 certificates." — the two clauses are joined by a COMMA. Fixed text: "Number of certificates (", ") exceeds the maximum allowed (", "), You can add a maximum of ", " certificates."; variable parts: the count sent by the request and the per-session maximum (10). (Smithy models certificates @length max 200, so the 10-per-session cap is recorded behavior only.)
Emulator: ValidationException with "Number of certificates (11) exceeds the maximum allowed (10). You can add a maximum of 10 certificates." — a period where AWS writes a comma.
Why: a client matching the refusal text exactly does not recognise the quota refusal.
Fix: the StartBrowserSession handler's certificate-count validation message.
Traces: bedrock-agentcore.browser-session-eleventh-certificate-rejected.

Cause 4 of 8: a browser extension object stored with a non-zip Content-Type is refused with the emulator's own sentence.
AWS: when an extensions[].location.s3 object's Content-Type is not application/zip, StartBrowserSession is refused with ValidationException and the message "File must have application/zip content type for bucket: <bucket>, key: <key>. Found: <content-type>". Fixed text: "File must have application/zip content type for bucket: ", ", key: ", ". Found: "; variable parts: the bucket and key from the request and the Content-Type actually stored on the object. Re-storing the same bytes as application/zip then starts a READY session.
Emulator: ValidationException with "S3 object is not a zip archive - bucket: <bucket>, key: <key>" — it names neither the required content type nor the one it found.
Why: the operator is not told what the object's Content-Type is nor what it must be, so the refusal is not actionable; it is also indistinguishable from other generic "not a zip" conditions.
Fix: the StartBrowserSession handler's extension content-type validation (its refusal message). Related to, but not covered by, 20261219T205745Z-bedrock-agentcore-s3-sourced-browser-assets-are-refused.md, which addresses the size and access-denied messages only.
Traces: bedrock-agentcore.browser-session-extension-non-zip-content-type-rejected.

Cause 5 of 8: InvokeBrowser mouse actions are not held to the session's viewport.
AWS: mouseMove and mouseDrag coordinates must lie STRICTLY inside the session's viewPort — the usable range is 1 to width-2 by 1 to height-2. A coordinate one step outside (0, width-1, or the height equivalents) is refused with the modeled ValidationException (Smithy: InvokeBrowser errors include ValidationException, httpError 400) and the message "Coordinates (x=<x>, y=<y>) must be strictly within viewport bounds (1 to <width-2>, 1 to <height-2>)" for mouseMove, and the same sentence with the offending end named as "(endX=<x>, endY=<y>)" or "(startX=<x>, startY=<y>)" for mouseDrag. Fixed text: "Coordinates (", ") must be strictly within viewport bounds (1 to ", ", 1 to ", ")"; variable parts: the member names of the offending coordinate pair, the coordinates sent, and the bounds derived from the session's viewPort. In-bound actions before and after a refusal still answer {"status": "SUCCESS"}.
Emulator: every out-of-bounds action is accepted and answered {"status": "SUCCESS"} — a mouseMove to (0, 1) on a 1024x768 session and a mouseDrag ending at (799, 300) on an 800x600 session both succeed.
Why: a client that relies on AWS refusing coordinates outside the viewport silently drives the browser out of frame here, and the modeled refusal never appears.
Fix: validation in the InvokeBrowser handler — bound every mouse action's coordinates against the session's stored viewPort before dispatching it.
Traces: bedrock-agentcore.invoke-browser-mouse-move-outside-session-viewport-rejected, bedrock-agentcore.invoke-browser-mouse-drag-end-outside-session-viewport-rejected.

Cause 6 of 8: the code-interpreter Python sandbox has no preinstalled data libraries.
AWS: the aws.codeinterpreter.v1 sandbox ships pandas, numpy and matplotlib preinstalled, so an executeCode call that imports them and prints their versions succeeds with isError false. Recorded behavior only (Smithy models InvokeCodeInterpreter's stream but not the sandbox's contents).
Emulator: the same code fails inside the sandbox — the stream carries isError with "Traceback (most recent call last): File \"code_interpreter_kernel.py\", line 374, in execute ... ModuleNotFoundError: No module named 'pandas'".
Why: any agent that does data work in the code interpreter — the primary use of the tool — fails here while succeeding on AWS.
Fix: the code-interpreter sandbox image/environment the InvokeCodeInterpreter handler executes code in (its preinstalled package set).
Traces: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries.

Cause 7 of 8: InvokeCodeInterpreter refuses a request body AWS accepts, and its 413 carries no error message.
AWS: the InvokeCodeInterpreter request body limit is 100,000,000 bytes INCLUSIVE — a body of exactly 100000000 bytes is accepted and the file it writes is stored whole, while a body of 100000001 bytes is refused before any tool runs, with HTTP status 413, error code "413" and the message "HTTP content length exceeded 100000000 bytes." Fixed text: "HTTP content length exceeded 100000000 bytes."; the limit is the only value in it.
Emulator: the check never reaches its over-limit step — an InvokeCodeInterpreter writeFiles call inside the accepted range is refused with HTTP 413 and an EMPTY message ("An error occurred (413) when calling the InvokeCodeInterpreter operation:" with nothing after the colon). So the cap is applied to bodies AWS accepts, and the refusal carries none of AWS's text.
Why: a client writing large files through the code interpreter is refused work AWS performs, and when it is refused it gets no message naming the limit it crossed.
Fix: the InvokeCodeInterpreter handler's request-body size gate — make the bound inclusive of 100000000 bytes and emit AWS's 413 body (code "413", message "HTTP content length exceeded 100000000 bytes.").
Traces: bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected.

Cause 8 of 8: ProcessPayment reports an unknown payment instrument as ResourceNotFoundException instead of ValidationException.
AWS: ProcessPayment naming a paymentInstrumentId that exists for no instrument of the given user and payment manager is refused with ValidationException, HTTP 400 (Smithy: ProcessPayment errors include ValidationException httpError 400 AND ResourceNotFoundException httpError 404 — AWS chooses the former here), message "Payment instrument not found: <paymentInstrumentId> for the given user and manager." Fixed text: "Payment instrument not found: ", " for the given user and manager."; the variable part is the instrument id from the request.
Emulator: the identical request is refused with ResourceNotFoundException (HTTP 404 per the model) carrying that same message text.
Why: the error code and HTTP status are part of the contract — a client branching on ValidationException vs ResourceNotFoundException (retry/report vs treat the resource as absent) takes the wrong branch, and a 404 is cached and handled differently from a 400 by intermediaries.
Fix: the ProcessPayment handler's payment-instrument lookup — classify the miss as ValidationException, not ResourceNotFoundException.
Traces: bedrock-agentcore.process-payment-ignores-unmodelled-connector-id-member.

## Evidence
Cause 1 — expected ('ValidationException', 'Failed to set up certificate. Validate your certificate config: Certificate secret not found in Secrets Manager: <secret-arn>'); actual ('ValidationException', 'Failed to set up certificate. Validate your certificate config: Certificate content is not valid PEM/X.509 format: <secret-arn>. Check your certificate format in Secrets Manager.'). AssertionError: "a binary-valued certificate secret was answered (...)".

Cause 2 — expected a ValidationException naming Secrets Manager's AccessDeniedException for secretsmanager:GetSecretValue; actual: a session started. AssertionError: "expected a refusal, but a session started: '<session-id>'".

Cause 3 — expected ('ValidationException', 'Number of certificates (11) exceeds the maximum allowed (10), You can add a maximum of 10 certificates.'); actual ('ValidationException', 'Number of certificates (11) exceeds the maximum allowed (10). You can add a maximum of 10 certificates.'). AssertionError: "eleven certificates answered (...)". Difference: ',' vs '.' joining the clauses.

Cause 4 — expected ('ValidationException', 'File must have application/zip content type for bucket: <bucket>, key: <key>. Found: application/octet-stream'); actual ('ValidationException', 'S3 object is not a zip archive - bucket: <bucket>, key: <key>'). AssertionError: "an octet-stream extension object was answered (...)".

Cause 5 — mouseMove to (0, 1) on a 1024x768 session: expected ('ValidationException', 'Coordinates (x=0, y=1) must be strictly within viewport bounds (1 to 1022, 1 to 766)'); actual {'status': 'SUCCESS'}. mouseDrag ending at (799, 300) on an 800x600 session: expected ('ValidationException', 'Coordinates (endX=799, endY=300) must be strictly within viewport bounds (1 to 798, 1 to 598)'); actual {'status': 'SUCCESS'}. In both checks the in-bound control actions did succeed, so the session itself was live.

Cause 6 — expected an executeCode run importing pandas/numpy/matplotlib to report isError false with two version strings; actual isError with "ModuleNotFoundError: No module named 'pandas'" raised from code_interpreter_kernel.py line 374.

Cause 7 — expected: a 100000000-byte body accepted and stored, then a 100000001-byte body refused as ('413', 'HTTP content length exceeded 100000000 bytes.', 413). Actual: botocore.exceptions.ClientError: An error occurred (413) when calling the InvokeCodeInterpreter operation: <empty message> — raised uncaught from a writeFiles call inside the accepted range, so the check never reached its over-limit assertion.

Cause 8 — expected ('ValidationException', 'Payment instrument not found: <instrument-id> for the given user and manager.'); actual ('ResourceNotFoundException', 'Payment instrument not found: <instrument-id> for the given user and manager.'). AssertionError: "the modelled body answered ('ResourceNotFoundException', ...)". The same misclassification also breaks bedrock-agentcore__iam.process-payment-explicit-deny-in-management-policy-overrides-allow (filed separately under that service heading).

## Steps to Reproduce
1. Cause 1: CreateSecret with only SecretBinary holding PEM bytes, then StartBrowserSession(browserIdentifier="aws.browser.v1", certificates=[{location:{secretsManager:{secretArn:<that arn>}}}]); read the error code and message. A sibling secret created with SecretString starts a READY session.
2. Cause 2: create two certificate secrets, grant the calling role secretsmanager:GetSecretValue on only one, assume that role and StartBrowserSession naming the other; the call must be refused and no session may appear in ListBrowserSessions. Widen the policy and repeat: the identical call then starts a READY session reporting that certificate.
3. Cause 3: create 11 secrets each holding a distinct PEM CA certificate; StartBrowserSession with the first 10 (accepted, all 10 reported back), then with all 11; compare the refusal message byte for byte.
4. Cause 4: PutObject an extension zip with ContentType="application/octet-stream", StartBrowserSession with extensions=[{location:{s3:{bucket,prefix}}}]; read the message. Re-PutObject the same bytes with ContentType="application/zip" and repeat: a READY session starts.
5. Cause 5: StartBrowserSession with viewPort={width:1024,height:768}; InvokeBrowser action={"mouseMove":{x:1,y:1}} and {x:1022,y:766} (both succeed), then (0,1), (1023,1), (1,0) and (1,767). Repeat with action={"mouseDrag":...} on a 800x600 session, moving each end one step past an edge.
6. Cause 6: StartCodeInterpreterSession on aws.codeinterpreter.v1, then InvokeCodeInterpreter name="executeCode" running `import pandas, numpy, matplotlib` and printing their versions; read isError and the stream text.
7. Cause 7: in a code-interpreter session, InvokeCodeInterpreter name="writeFiles" with content sized so the serialized request body is exactly 100000000 bytes (must be accepted and the file readable back), then 100000001 bytes (must be refused 413 with the quoted message, leaving the sandbox unchanged).
8. Cause 8: CreatePaymentManager and CreatePaymentSession, then ProcessPayment with a syntactically valid paymentInstrumentId that was never created; read the error code and HTTP status.
