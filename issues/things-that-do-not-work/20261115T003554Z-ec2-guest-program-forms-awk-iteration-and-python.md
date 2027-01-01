Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ltver-launch-template-aliases-resolve-to-the-version-each-guest-executes ec2.vpc-name-resolution-dhcp-black-hole-nameserver-fails-guest-lookups-while-default-resolves ec2.dsnapinc-changed-blocks-across-unrelated-lineages-rejected-same-lineage-lists-guest-block ec2.dsnapinc-one-changed-block-in-guest-makes-the-second-snapshot-incremental-and-the-restore-carries-it
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ltver-launch-template-aliases-resolve-to-the-version-each-guest-executes|_run_guest#11|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.vpc-name-resolution-dhcp-black-hole-nameserver-fails-guest-lookups-while-default-resolves|_probe#2|AssertionError|assert inv["ResponseCode"] == 0, (
Issue-Key: ec2.dsnapinc-changed-blocks-across-unrelated-lineages-rejected-same-lineage-lists-guest-block|_run_guest#29|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.dsnapinc-one-changed-block-in-guest-makes-the-second-snapshot-incremental-and-the-restore-carries-it|_run_guest#31|AssertionError|assert inv["Status"] == "Success", (
Issue-Commit: a49cdab94fc41177458b6e53730040285f53d8d6

# Two forms a guest's own program is written in are not performed: an `awk` program that iterates, and a python program the guest's interpreter raises inside

> _Re-filed from `20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md` (its Cause 1), whose other halves are served. The signatures below are the ones the replay reports NOW, after the removal of a hierarchy was fixed; the original report's `rc=127 stdout=''` wording is its earlier state._

## Operation
RunInstances

## Description
Cause A — an `awk` program that ITERATES runs nothing. A guest writing a known pattern onto a volume does it the way every shell script does, with one `awk` invocation that repeats a line: `awk -v m=<marker> 'BEGIN{for(i=0;i<20973;i++) print m}'`. AWS performs it and the script goes on; the emulator answers the status a shell answers for a program it could not run, with `sh: awk -v m=… BEGIN{for(i=0;i<20973;i++) print m}: this command form is not performed` on standard error.

Why: `services/common/src/posix_shell_awk.rs::allowed_statement` refuses every iteration form of the language (`while`, `do … while`, `for`, `for (… in …)`), and that module's header states the reason: with no iteration and no function of its own, a program cannot repeat work its input does not bound, so one run's cost follows from the program's text and its input. Serving this needs a BOUND for an iteration rather than its absence — an iteration whose count follows from the program's own text, inside a stated ceiling, with the bytes it writes still bounded — since the implementation the module drives has no step hook to interrupt a run with. Note that a marker repeated 20973 times is more bytes than `MAX_OUTPUT_BYTES` admits today, so the ceilings have to be read together with the form.

Cause B — a python program run in the guest RAISES inside the interpreter. Reading the instance's own user data, and resolving a name against the VPC's nameserver, are written as python programs; the guest answers Status `Failed` with `rc=1` and a traceback whose frame is `node_guest_python.py", line 156, in _ran / exec(compile(source, name, "exec"), namespace)` and then `File "<stdin>", line …`, so the program itself raised rather than the invocation failing to start. What the program asked the interpreter for is what has to be found and served.

## Evidence
Cause A — `AssertionError: writing known bytes to both volumes: the guest script was 'Failed' ('Failed'); rc=127 stdout='' stderr='sh: awk -v m=dsnapinc-<id>-a0 BEGIN{for(i=0;i<20973;i++) print m}: this command form is not performed'`.

Cause B — `AssertionError: latest: reading user data inside i-…: the guest script was 'Failed' ('Failed'); rc=1 stdout='' stderr='Traceback (most recent call last): File "node_guest_python.py", line 156, in _ran …'` and `AssertionError: the probe script failed on i-… (status='Failed' rc=1): stderr='Traceback (most recent call last): … File "<stdin>", line …'`.

## Steps to Reproduce
Cause A: RunInstances, wait for `running`, then run `awk -v m=x 'BEGIN{for(i=0;i<1000;i++) print m}'` in the guest: AWS writes 1000 lines and exits 0.

Cause B: run the check's own python probe in the guest (reading `/latest/user-data` from the metadata service, and resolving a name), and read the traceback the interpreter reports.
