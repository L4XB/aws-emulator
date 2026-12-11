Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.deploy-cloudformation-dashboard-widgets-render
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.deploy-cloudformation-dashboard-widgets-render|run#19|AssertionError|assert len(image_bytes) > 100, f"widget image is implausibly small/empty: {len(image_bytes)} bytes"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 452fa99ea45ece474da47cb642b9ded43b8c1f5e

# cloudwatch GetMetricWidgetImage serves a fixed 77-byte placeholder blob that is neither a rendered graph nor sized to the widget

> _Note: this issue was identified against the code base at commit `452fa99ea45ece474da47cb642b9ded43b8c1f5e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricWidgetImage

## Description
1 cause.

Cause 1 of 1: GetMetricWidgetImage returns a degenerate constant blob instead of a PNG rendered from the supplied MetricWidget.
Failing check id: cloudwatch.deploy-cloudformation-dashboard-widgets-render

AWS: Smithy (cloudwatch, GetMetricWidgetImage): input MetricWidget (required, the widget JSON), optional OutputFormat; output member MetricWidgetImage is a blob and the operation is documented as retrieving "a snapshot graph of one or more Amazon CloudWatch metrics as a bitmap image" that "can include all CloudWatch metric graph features, including metric math and horizontal and vertical annotations", with a payload budget of "Up to 100 KB uncompressed payload". The widget JSON's width/height keys select the image geometry, so the returned bitmap is a function of the widget document: a PNG (magic \x89PNG\r\n\x1a\n) whose IHDR width/height are the width/height requested in the widget, and two widgets differing only in width/height render to different byte strings. There are no modeled errors on this operation, so a well-formed widget is answered with a real image. Hypothesis is not needed here — the model states the output is the rendered bitmap of the given widget.

Emulator: for a valid metric widget ({"metrics":[["AWS/EC2","CPUUtilization"]],"period":300,"stat":"Average","region":<region>,"title":...,"view":"timeSeries","width":6,"height":6}) the call succeeds (HTTP 200, no error code) but MetricWidgetImage is only 77 bytes — far too small to be a rendered graph of any size. The replay stops at `AssertionError: widget image is implausibly small/empty: 77 bytes`, before the two further requirements it would also fail on if the blob is a constant stub: the PNG signature check, and that the SAME widget requested at width 400 / height 200 renders a PNG whose IHDR reads (400, 200) and whose bytes differ from the first render. The byte count does not vary with the widget, i.e. the response is a fixed placeholder rather than a render of the request.

Why: a client that embeds the returned bytes as an image (wiki page, report, dashboard snapshot, alarm-notification attachment) gets a blob that either is not a valid PNG or carries none of the requested geometry or data, so every snapshot looks identical regardless of metric, period, stat, annotations or size. Anything that sizes layout from the IHDR, or that diffs successive snapshots to detect change, reads wrong values. Because the operation returns 200 with a body, no client can detect the degradation from the response envelope.

Fix: the cloudwatch GetMetricWidgetImage handler and the widget-image renderer behind it — the image must be produced from the parsed MetricWidget document (geometry from its width/height, series from the metric/metric-math queries resolved out of metric state) and serialized as a PNG, instead of returning a constant blob. Previously filed and fixed GetMetricWidgetImage issues cover its refusal paths and messages (20261105T062419Z-cloudwatch-4-net-new-root-causes-in-getmetricwidgetimage.md, 20261115T163456Z-cloudwatch-dataset-kms-refusals-answer-the-wrong-error.md); this is the success path's payload and is not covered by them — the call is not refused, so this is not a reopen of any of them.

Traces: cloudwatch.deploy-cloudformation-dashboard-widgets-render (the dashboard body round-trips correctly; the failure is only in the rendered image).

## Evidence
Check cloudwatch.deploy-cloudformation-dashboard-widgets-render, verdict mismatch.

Request: GetMetricWidgetImage with MetricWidget = the widget `properties` object read back from GetDashboard for a CloudFormation-deployed AWS::CloudWatch::Dashboard: {"metrics": [["AWS/EC2", "CPUUtilization"]], "period": 300, "stat": "Average", "region": <region>, "title": <title>, "view": "timeSeries", "width": 6, "height": 6}.

Expected (AWS): HTTP 200 with MetricWidgetImage = a rendered PNG; len(bytes) well above 100 and up to ~100 KB; bytes[:8] == b'\x89PNG\r\n\x1a\n'; and for the same widget with width=400, height=200, struct.unpack('>II', png[16:24]) == (400, 200) and those bytes != the first render.

Actual (emulator): HTTP 200, MetricWidgetImage is 77 bytes.
Replay output:
  File "check_cloudwatch_deploy_cloudformation_dashboard_widgets_render.py", line 87, in run
    assert len(image_bytes) > 100, f"widget image is implausibly small/empty: {len(image_bytes)} bytes"
  AssertionError: widget image is implausibly small/empty: 77 bytes

The 77-byte length is the recorded value for this run's widget; the requirement is not a byte count but that the image be a PNG rendered from the submitted widget, whose IHDR geometry follows the widget's width/height and whose bytes change when the widget changes.

## Steps to Reproduce
1. CreateStack with a template containing a single AWS::CloudWatch::Dashboard whose DashboardBody is {"widgets":[{"type":"metric","x":0,"y":0,"width":6,"height":6,"properties":{"metrics":[["AWS/EC2","CPUUtilization"]],"period":300,"stat":"Average","region":"<region>","title":"Sim2Real Test Widget","view":"timeSeries","width":6,"height":6}}]} and wait for CREATE_COMPLETE.
2. cloudwatch GetDashboard(DashboardName=<name>) and take widgets[0].properties (it round-trips correctly today).
3. cloudwatch GetMetricWidgetImage(MetricWidget=json.dumps(properties)) and read MetricWidgetImage.
   Observed: 77 bytes. Expected: a PNG of plausible size whose first 8 bytes are the PNG signature.
4. Call GetMetricWidgetImage again with {**properties, "width": 400, "height": 200}.
   Expected: a PNG whose IHDR (bytes 16..24, big-endian u32 pair) is (400, 200) and whose bytes differ from step 3's render.
5. Replay check cloudwatch.deploy-cloudformation-dashboard-widgets-render to confirm.
