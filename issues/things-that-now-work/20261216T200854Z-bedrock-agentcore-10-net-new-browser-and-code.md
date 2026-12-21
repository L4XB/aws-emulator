Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.browser-session-binary-certificate-secret-rejected bedrock-agentcore.browser-session-certificate-secret-unreadable-by-caller-rejected bedrock-agentcore.browser-session-eleven-certificates-rejected bedrock-agentcore.code-interpreter-session-eleven-certificates-rejected bedrock-agentcore.browser-session-eleventh-certificate-rejected bedrock-agentcore.browser-session-combines-tool-and-session-certificates bedrock-agentcore.browser-session-extension-missing-object-rejected bedrock-agentcore.browser-session-extension-non-zip-content-type-rejected bedrock-agentcore.invoke-browser-empty-action-rejected bedrock-agentcore.invoke-browser-action-with-two-members-rejected bedrock-agentcore.invoke-browser-action-union-member-count-rejected bedrock-agentcore.invoke-browser-mouse-move-outside-session-viewport-rejected bedrock-agentcore.invoke-browser-mouse-drag-end-outside-session-viewport-rejected bedrock-agentcore.code-interpreter-list-files-scopes-to-directory-path bedrock-agentcore.code-interpreter-unlisted-tool-name-rejected-and-runs-nothing bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.browser-session-binary-certificate-secret-rejected|run#14|AssertionError|raise AssertionError("a certificate held as a binary secret value started a session")
Issue-Key: bedrock-agentcore.browser-session-certificate-secret-unreadable-by-caller-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected a refusal, but a session started: {answer.get('sessionId')!r}")
Issue-Key: bedrock-agentcore.browser-session-eleven-certificates-rejected|run#16|AssertionError|raise AssertionError("a session request carrying eleven certificates was accepted")
Issue-Key: bedrock-agentcore.code-interpreter-session-eleven-certificates-rejected|run#16|AssertionError|raise AssertionError("a session request carrying eleven certificates was accepted")
Issue-Key: bedrock-agentcore.browser-session-eleventh-certificate-rejected|_refused#13|AttributeError|raise AssertionError(f"expected a refusal, but a session started: {answer.get('sessionId')!r}")
Issue-Key: bedrock-agentcore.browser-session-combines-tool-and-session-certificates|run#16|AssertionError|assert session.get("certificates") == [tool_cert, session_cert], (
Issue-Key: bedrock-agentcore.browser-session-extension-missing-object-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected StartBrowserSession to be refused, it answered {answer!r}")
Issue-Key: bedrock-agentcore.browser-session-extension-non-zip-content-type-rejected|_error_of#14|AssertionError|raise AssertionError(f"expected StartBrowserSession to be refused, it answered {answer!r}")
Issue-Key: bedrock-agentcore.invoke-browser-empty-action-rejected|run#6|AssertionError|assert (code, message) == ("ValidationException", _EXPECTED_MESSAGE), (
Issue-Key: bedrock-agentcore.invoke-browser-action-with-two-members-rejected|run#9|AssertionError|assert (code, message) == ("ValidationException", _EXPECTED_MESSAGE), (
Issue-Key: bedrock-agentcore.invoke-browser-action-union-member-count-rejected|run#9|AssertionError|assert empty == ("ValidationException", _NO_MEMBER), (
Issue-Key: bedrock-agentcore.invoke-browser-mouse-move-outside-session-viewport-rejected|run#10|AssertionError|assert got == want, f"a move one past the bound to ({x}, {y}) was answered {got!r}"
Issue-Key: bedrock-agentcore.invoke-browser-mouse-drag-end-outside-session-viewport-rejected|run#10|AssertionError|assert got == ("ValidationException", f"Coordinates (endX={_WIDTH - 1}, endY=300) must be "
Issue-Key: bedrock-agentcore.code-interpreter-list-files-scopes-to-directory-path|run#9|AssertionError|assert top["entries"] == {"inner": "Directory", "top.txt": "File"}, (
Issue-Key: bedrock-agentcore.code-interpreter-unlisted-tool-name-rejected-and-runs-nothing|run#17|AssertionError|assert token in str(read["content"]), (
Issue-Key: bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected|run#14|AssertionError|assert not failed, f"writeFiles refused the {_TEN_MIB}-byte file: {text[:500]!r}"
Issue-Key: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries|run#7|AssertionError|assert not failed, f"importing pandas, numpy and matplotlib failed: {text[:800]!r}"
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore: 10 net-new browser and code-interpreter causes — certificates and extensions are accepted unvalidated and read back as strings, the BrowserAction union refusal is emulator-worded, viewport bounds are unenforced, and the code-interpreter workspace is wrong (listFiles scope, empty readFiles, 8 MiB cap, missing libraries)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBrowserSession

## Description
Ten independent root causes in the browser-tool and code-interpreter data planes.

Cause 1 of 10: certificate secrets are not validated before the session starts.
AWS: recorded behavior only — StartBrowserSession resolves each certificates[].location.secretsManager.secretArn and refuses the start when the secret holds a binary value (no string certificate) or when the caller cannot read it; no session is created.
Emulator: the session starts in both cases and returns a sessionId.
Why: a caller believes a TLS certificate was loaded into the browser session when nothing readable exists, and the unreadable-secret authorization boundary disappears.
Fix: StartBrowserSession's certificate resolution/validation.
Traces: bedrock-agentcore.browser-session-binary-certificate-secret-rejected, bedrock-agentcore.browser-session-certificate-secret-unreadable-by-caller-rejected.

Cause 2 of 10: the service cap of 10 certificates per session is not enforced, and GetBrowserSession reads certificates back as plain strings.
AWS: recorded behavior only (the Smithy `certificates` list is @length(min 1, max 200), so this cap is a service rule above the model): an 11-entry request draws ValidationException whose message starts "Number of certificates (11) exceeds the maximum allowed (10)" and ends "You can add a maximum of 10 certificates." — fixed text with the submitted count and the limit; a 10-entry session is READY and GetBrowserSession lists all ten as structures carrying location.secretsManager.secretArn in request order.
Emulator: an 11-certificate StartBrowserSession (browser and code-interpreter alike) is accepted and starts a session; GetBrowserSession's certificate entries are strings, so reading c["location"] raises AttributeError: 'str' object has no attribute 'get'.
Why: a client exceeds the quota silently, and any client reading back the session's certificates gets a shape that does not match the modelled structure.
Fix: StartBrowserSession / StartCodeInterpreterSession certificate-count validation and the GetBrowserSession certificates serializer.
Traces: bedrock-agentcore.browser-session-eleven-certificates-rejected, bedrock-agentcore.code-interpreter-session-eleven-certificates-rejected, bedrock-agentcore.browser-session-eleventh-certificate-rejected.

Cause 3 of 10: tool-level and session-level certificates are not combined on the session.
AWS: recorded behavior only — a session started against a browser tool that already carries certificates reports the tool's certificates first and then the request's.
Emulator: the session reports only 1 certificate and not in tool-first order.
Why: a client reading the session's trust material sees part of it, so requests the browser should trust fail.
Fix: the session-creation merge of tool-level and request-level certificates.
Traces: bedrock-agentcore.browser-session-combines-tool-and-session-certificates.

Cause 4 of 10: browser extensions are accepted without validating the referenced S3 object.
AWS: recorded behavior only — StartBrowserSession refuses when the extension object is absent from the bucket and when its content type is not a zip; no session is created.
Emulator: HTTP 200 with a sessionId and stream endpoints in both cases.
Why: the session appears to carry an extension that could never be loaded; a client never sees the refusal AWS gives.
Fix: StartBrowserSession's extension-object validation.
Traces: bedrock-agentcore.browser-session-extension-missing-object-rejected, bedrock-agentcore.browser-session-extension-non-zip-content-type-rejected.

Cause 5 of 10: the BrowserAction union refusal message is the emulator's own sentence.
AWS: Smithy — BrowserAction is a union documented "Exactly one member must be set per request."; AWS answers ValidationException with the single message "No valid action member set in BrowserAction union. Ensure exactly one action (e.g. mouseClick, keyShortcut) is specified with correct casing." for an empty action, for more than one member, and for a mis-cased member — the whole sentence is fixed text.
Emulator: ValidationException "union 'BrowserAction' had no member set" / "union 'BrowserAction' had more than one member set".
Why: a client matching on AWS's message (or showing it to a user) gets wording AWS never emits, and loses the casing hint that distinguishes the common mistake.
Fix: InvokeBrowser's union-arity validation message.
Traces: bedrock-agentcore.invoke-browser-empty-action-rejected, bedrock-agentcore.invoke-browser-action-with-two-members-rejected, bedrock-agentcore.invoke-browser-action-union-member-count-rejected.

Cause 6 of 10: pointer coordinates outside the session's viewport are executed instead of refused.
AWS: recorded behavior only — a mouseMove or mouseDrag whose coordinate is one past the session viewport bound is refused; the pointer does not move.
Emulator: the action answers {'status': 'SUCCESS'}.
Why: an agent that walks off the viewport gets success here and a refusal in production, so its retry/clamp logic is never exercised.
Fix: InvokeBrowser's coordinate validation against the session viewPort.
Traces: bedrock-agentcore.invoke-browser-mouse-move-outside-session-viewport-rejected, bedrock-agentcore.invoke-browser-mouse-drag-end-outside-session-viewport-rejected.

Cause 7 of 10: code-interpreter listFiles returns the whole tree instead of the named directory's direct children.
AWS: recorded behavior only — listFiles of a path returns only that path's direct children.
Emulator: listFiles of the tree root returned {'inner': None, 'top.txt': None} — nested content is flattened in and the two direct children are not what is reported.
Why: an agent enumerating a directory sees entries from other levels, so its traversal logic is wrong.
Fix: the listFiles tool in the code-interpreter session handler.
Traces: bedrock-agentcore.code-interpreter-list-files-scopes-to-directory-path.

Cause 8 of 10: readFiles returns an empty body for a file executeCode wrote.
AWS: recorded behavior only — readFiles of a file just written by executeCode returns its text in the resource content.
Emulator: the content is [{'type': 'resource', 'resource': {... 'text': ''}}] — empty text.
Why: an agent that writes a file and reads it back gets nothing, so every write-then-read workflow silently loses data.
Fix: the code-interpreter session's file store shared between executeCode and readFiles.
Traces: bedrock-agentcore.code-interpreter-unlisted-tool-name-rejected-and-runs-nothing.

Cause 9 of 10: writeFiles refuses a large file with an emulator-invented workspace quota.
AWS: recorded behavior only — a writeFiles body past the service's size limit is refused with the service's own message; a 10 MiB file is within what the recording writes.
Emulator: "Error executing tool writeFiles: the session workspace holds at most 8388608 bytes, so none of the 1 files this call names was written" — an 8 MiB workspace cap AWS does not impose, worded by the emulator.
Why: writes that succeed on AWS fail here, and the failure text is unrecognisable to a client.
Fix: the writeFiles size handling in the code-interpreter session.
Traces: bedrock-agentcore.code-interpreter-write-files-body-over-hundred-million-bytes-rejected.

Cause 10 of 10: the code-interpreter Python runtime does not have the preinstalled data libraries.
AWS: recorded behavior only — `import pandas, numpy, matplotlib` succeeds in a code-interpreter session.
Emulator: executeCode raises ModuleNotFoundError: No module named 'pandas'.
Why: the main published use of the tool (data analysis) cannot run at all.
Fix: the code-interpreter kernel image/environment.
Traces: bedrock-agentcore.code-interpreter-python-imports-preinstalled-data-libraries.

## Evidence
Cause 1 — "a certificate held as a binary secret value started a session"; "expected a refusal, but a session started: '1a2805844220000000000000002'".
Cause 2 — "a session request carrying eleven certificates was accepted" (expected ValidationException starting "Number of certificates (11) exceeds the maximum allowed (10)" and ending "You can add a maximum of 10 certificates."); and AttributeError: 'str' object has no attribute 'get' while reading GetBrowserSession certificates.
Cause 3 — "the session reports 1 certificate(s); tool first: False".
Cause 4 — "expected StartBrowserSession to be refused, it answered {'HTTPStatusCode': 200, 'sessionId': ..., 'streams': {...}}" (missing object and non-zip content type).
Cause 5 — got ('ValidationException', "union 'BrowserAction' had no member set") / ("... had more than one member set"); expected ('ValidationException', 'No valid action member set in BrowserAction union. Ensure exactly one action (e.g. mouseClick, keyShortcut) is specified with correct casing.').
Cause 6 — "a move one past the bound to (0, 1) was answered {'status': 'SUCCESS'}"; "a drag ending one past the right edge was answered {'status': 'SUCCESS'}".
Cause 7 — "listFiles of the tree root returned {'inner': None, 'top.txt': None}; expected only its two direct children".
Cause 8 — "readFiles of the file executeCode wrote did not return its text; content [{'type': 'resource', 'resource': {..., 'text': ''}}]".
Cause 9 — "writeFiles refused the 10485760-byte file: 'Error executing tool writeFiles: the session workspace holds at most 8388608 bytes, so none of the 1 files this call names was written'".
Cause 10 — "importing pandas, numpy and matplotlib failed: ModuleNotFoundError: No module named 'pandas'".

## Steps to Reproduce
1. StartBrowserSession with a certificate whose Secrets Manager secret holds a binary value, and with one the caller cannot read (cause 1).
2. StartBrowserSession with 10 then 11 certificates; GetBrowserSession the 10-certificate session and read certificates[].location (cause 2).
3. Start a session against a browser tool that already carries certificates and read the session's certificate list (cause 3).
4. StartBrowserSession with an extension pointing at an absent S3 object, and at an object whose content type is not zip (cause 4).
5. InvokeBrowser with an empty action, with two members, and with a mis-cased member (cause 5).
6. InvokeBrowser mouseMove/mouseDrag one pixel past the session viewPort (cause 6).
7. In a code-interpreter session: build a nested tree and call listFiles on the root (7); executeCode writing a file then readFiles it (8); writeFiles a 10 MiB body (9); executeCode 'import pandas, numpy, matplotlib' (10).
