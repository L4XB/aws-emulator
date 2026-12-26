Issue-Source: trace-sweep-divergence
Issue-Trace: omics-workflow-version-lifecycle
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: omics-workflow-version-lifecycle
Issue-Shape-Id: com.amazonaws.omics#Omics
Issue-Key: omics|GetWorkflowVersion|2xx->2xx|$.statusMessage
Issue-Finder-Service: com.amazonaws.omics#Omics
Issue-Trace-Services: com.amazonaws.omics#Omics
Issue-Commit: e045dfb68981e9908b73cf0fe604d8810c408af5

# omics GetWorkflowVersion omits the unmapped-container-image warning from statusMessage

> _Note: this issue was identified against the code base at commit `e045dfb68981e9908b73cf0fe604d8810c408af5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflowVersion

## Description
Cause 1 of 1: a workflow version whose definition references a container image that has no entry in the version's container-registry-map is reported by GetWorkflowVersion without the diagnostic that explains it. The emulator emits only the parsed-definition outline and stops; AWS appends, after that outline, one warning line per unmapped image naming the image and the task that uses it.

AWS: Smithy (services/service-com-amazonaws-omics-omics/smithy-model/com-amazonaws-omics-omics.json) GetWorkflowVersion -> GetWorkflowVersionResponse$statusMessage, target WorkflowStatusMessage, documented as "The workflow version status message" and constrained only by @pattern ^[\p{L}||\p{M}||\p{Z}||\p{S}||\p{N}||\p{P}]+$ (HTTP GET /workflow/{workflowId}/version/{versionName}, success 200) — the model does not spell out the text, so the wording below is recorded behavior only, taken from the recorded 200 response of this step. AWS returns HTTP 200 with statusMessage = the definition outline (the main file name, then its workflow and task declarations, one per indented line) followed by, for each image the definition pulls that the version's containerRegistryMap does not map, the line: "The image '<image>' used in task '<task>' does not have a pull-through cache mapping provided in container-registry-map". Fixed text of that line: "The image '", "' used in task '", "' does not have a pull-through cache mapping provided in container-registry-map". Variable parts: <image> is the image reference as written in the workflow definition (in the recording a public-registry image reference) and <task> is the name of the task that declares it — both read out of the submitted definition, never literals of one run.

Emulator: the same step answers HTTP 200 but statusMessage carries only the outline and terminates after the last task line (replay detail: $.statusMessage value_mismatch — expected the outline plus "The image '...' used in task '...' does not have a pull-through cache mapping provided in container-registry-map", got the outline alone). Status, and every other output member of the response, match; only the diagnostic tail is absent.

Why: statusMessage is the only channel by which a client learns that a version it just created will not be able to pull one of its images. A client that creates a workflow version, polls GetWorkflowVersion and inspects statusMessage for container-registry-map complaints sees a clean message against this emulator, concludes the version's image wiring is complete, and discovers the missing mapping only when a run fails to pull. Tooling that gates promotion on the absence of that warning passes a version AWS flags.

Fix: the omics workflow-version status/definition-analysis component that composes WorkflowStatusMessage (services/service-com-amazonaws-omics-omics/src/ops/, the workflow-version handler and the state it reads the parsed definition and containerRegistryMap from). It already derives the definition outline; it must additionally diff the images the definition references against the version's containerRegistryMap image mappings and append one warning line per unmapped image, naming that image and the declaring task, so GetWorkflowVersion serves the complete message.

Related open issue 20261225T043740Z-ecr-omics-omics-refuses-every-containerregistrymap-built-from.md concerns the container-registry-map destination-URI validator on CreateWorkflow/CreateWorkflowVersion; it does not carry this step's replay key and does not cover the statusMessage content of GetWorkflowVersion.

Traces: omics-workflow-version-lifecycle#task#4 (GetWorkflowVersion, 200 -> 200, $.statusMessage).

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture omics-workflow-version-lifecycle, step task#4, operation GetWorkflowVersion, verdict mismatch, cluster size 1 (affected: omics-workflow-version-lifecycle#task#4).

Expected status 200, actual status 200 — the divergence is the response body member $.statusMessage.

Expected (AWS, from the recording):
  "main.wdl\n    workflow greet\n        call say\n    task say\n\nThe image 'public.ecr.aws/amazonlinux/amazonlinux:2023' used in task 'say' does not have a pull-through cache mapping provided in container-registry-map"

Actual (emulator):
  "main.wdl\n    workflow greet\n        call say\n    task say\n"

The requirement is the trailing warning line, whose fixed text is "The image '<image>' used in task '<task>' does not have a pull-through cache mapping provided in container-registry-map". The particular definition file name (main.wdl), workflow name (greet), task name (say) and image reference (public.ecr.aws/amazonlinux/amazonlinux:2023) in the recorded run are values taken from that run's submitted definition filling the template — they are not themselves requirements; the requirement is that the line is emitted, for each image the definition uses that the version's containerRegistryMap does not map, with the image and the declaring task name of the request's own definition substituted.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Omics CreateWorkflow, then CreateWorkflowVersion on it, supplying a WDL definition whose single task declares a runtime docker image drawn from a public registry, and supplying NO containerRegistryMap mapping for that image.
3. Call GetWorkflowVersion on that workflowId/versionName and read $.statusMessage.
   -> AWS: HTTP 200 and statusMessage = the definition outline (main file, workflow, call, task lines) followed by a blank line and "The image '<image from the definition>' used in task '<task name from the definition>' does not have a pull-through cache mapping provided in container-registry-map".
   -> Emulator: HTTP 200 and statusMessage = the definition outline only; the warning line is absent.
4. Re-replay fixture omics-workflow-version-lifecycle step task#4 to confirm the fix.
