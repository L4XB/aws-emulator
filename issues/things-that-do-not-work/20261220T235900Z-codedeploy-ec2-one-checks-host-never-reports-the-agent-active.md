Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codedeploy.file-from-another-deployment-group-blocks-install-rejected
Issue-Shape-Id: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Key: codedeploy.file-from-another-deployment-group-blocks-install-rejected|_until#20|AssertionError|raise AssertionError(f"timed out waiting for {what}; last value {value!r}")
Issue-Related: 20261217T000136Z-codedeploy-framework-validation-replaces-invalidtagexception-inline-revisions-echo.md
Issue-Finder-Service: com.amazonaws.codedeploy#CodeDeploy_20141006
Issue-Trace-Services: com.amazonaws.codedeploy#CodeDeploy_20141006 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM

# codedeploy ec2: one behavioral check's EC2 host never reports the codedeploy-agent unit active, and the user-data form its guest runs could not be identified (1 cause)

> _Note: this is cause 7 of the bundle
> `20261217T000136Z-codedeploy-framework-validation-replaces-invalidtagexception-inline-revisions-echo.md`,
> whose other six causes were fixed and whose report moved to `things-that-now-work`. This one
> is carried over here, unresolved, so the defect stays recorded rather than disappearing with
> that report._

## Operation
RunInstances (the guest), read through ssm:SendCommand / codedeploy:CreateDeployment

## Description
Cause 1 of 1 — the behavioral check
`codedeploy.file-from-another-deployment-group-blocks-install-rejected` never gets past its
host-readiness gate: it polls `systemctl is-active codedeploy-agent` on the EC2 host it
launched and reads `inactive` until its budget (240 s+) expires, so the deployment the check is
actually about — an Install blocked by a file another deployment group's deployment put on the
host — is never created.

AWS: an instance whose user data installs and enables the `codedeploy-agent` unit reaches
`systemctl is-active codedeploy-agent` = `active` within a few minutes, which is what lets the
instance join a deployment.

Emulator: that unit stays `inactive` on this check's host. The guest of an instance DOES run
its user data (the EC2 store materialises the launch and the first boot before a Run Command
executes, `services/service-com-amazonaws-ssm-amazonssm/src/state/guest_execution.rs`), and
every documented way of installing the agent that could be enumerated reaches `active` — so
whatever that check's user data does, it is a form the guest's programs do not resolve, and the
replay harness does not disclose the recording's user data.

What was implemented while this cause was being chased, each on its own documented rule, and
each proven by a suite — none of it changed this check's outcome:

* `systemctl --quiet` suppresses the control program's own output
  (`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_services.rs`);
* cloud-init's `packages` module installs the packages a `#cloud-config` document names, before
  its `runcmd` commands run (`.../src/state/guest_user_data.rs`);
* the published CodeDeploy agent installer is fetched by the AWS CLI's object copy as well as
  by the downloader its procedure names, which is the `s3://aws-codedeploy-<region>/latest/install`
  spelling (`.../src/state/guest_aws_cli/objects.rs`);
* POSIX's bare `exec` with redirections moves the SESSION's own streams instead of being a form
  the shell performs nothing of — the first line of countless user-data scripts, which under
  `set -e` otherwise ends the whole bootstrap
  (`services/common/src/posix_shell_session.rs`).

Hypotheses left untested, in the order they are worth trying: the user data installs the agent
under a package name or artifact spelling the guest's catalog does not hold
(`services/service-com-amazonaws-ec2-amazonec2/src/state/guest_agents.rs` is that catalog); it
runs a command the guest provides no program for and the script ends there under `set -e`; or
it arrives in a user-data form whose program the guest reads as empty
(`.../src/state/guest_user_data.rs`). The console output of the launched instance
(`ec2:GetConsoleOutput`, which carries what the boot program wrote) is the cheapest way to see
which, for anyone who can run the check's own client.

Why it matters: a client cannot bring an EC2 host to the state CodeDeploy requires of a
deployment target in that check, so everything the check is about — `fileExistsBehavior` over a
file another deployment group installed — stays unobservable.

## Evidence
Replaying the bundle's units after its other six causes were fixed:
`codedeploy.file-from-another-deployment-group-blocks-install-rejected` fails with
"AssertionError: timed out waiting for the CodeDeploy agent to be active; last value
'inactive'". The sibling check of the same family
(`codedeploy.appspec-without-files-removes-files-the-previous-deployment-installed`) reaches
`active` on its own host both before and after those changes, so the readiness channel itself
(RunInstances -> the guest's boot -> ssm:SendCommand -> `systemctl is-active`) works.

## Steps to Reproduce
1. Boot the emulator and point an AWS SDK/CLI client (codedeploy, ec2, ssm, iam, s3) at it.
2. Launch one EC2 instance with an SSM-capable instance profile and the check's own user data,
   wait for `ssm:DescribeInstanceInformation` to report it, then poll
   `ssm:SendCommand(DocumentName='AWS-RunShellScript', Parameters={commands:['systemctl
   is-active codedeploy-agent']})` + `ssm:GetCommandInvocation`.
3. Expect `active`; observe `inactive`.
4. Read `ec2:GetConsoleOutput` for that instance to see which line of the user data the guest
   did not perform, and fix that form in the guest's own programs.
5. Re-replay `codedeploy.file-from-another-deployment-group-blocks-install-rejected`.
