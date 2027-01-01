Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.srcdest-check-enforcement-gates-appliance-forwarded-traffic ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.srcdest-check-enforcement-gates-appliance-forwarded-traffic|_payload_json#6|AssertionError|assert lines, (
Issue-Key: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic|_json_line#5|AssertionError|assert lines, (
Issue-Key: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted|_json_line#6|AssertionError|assert lines, (
Issue-Commit: a49cdab94fc41177458b6e53730040285f53d8d6

# A server a guest binds to ONE address of its machine is reported listening on every address, and two peering probes never get an answer out of Run Command at all

> _Re-filed from `20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md` (its Cause 2), whose third trace (`droute`) is served. The signatures below are the ones the replay reports NOW._

## Operation
RunInstances

## Description
Cause A — the ADDRESS a listener was bound to is not a fact the machine reports. An appliance in a guest binds its secondary (virtual) address and nothing else, so a connection to the machine's OWN primary address must not be answered by it — that separation is the whole attribution of a forwarding check. AWS: a listener given one address of the machine listens on that address alone, and the machine's own report of its sockets names it (`ss -ltn` writes `192.0.2.10:8080`); a listener given none binds every address (`0.0.0.0`).

Emulator: every server of a guest is recorded without an address and reported on `0.0.0.0`. `service_common::static_web_servers::served_module` reads `--bind`/`-b` and DISCARDS its value ("the interface it binds is not a fact this emulator holds"), the stream listener's own reading (`guest_services::listened_port`) takes the port out of the operands and ignores an address operand, `GuestServer` carries no address, and `guest_sockets::listening_sockets` writes `EVERY_ADDRESS` for every row. The fix is the address carried from the invocation through the server record into the socket report AND into what answers a request: a request to another address of the same machine is not this server's.

Cause B — two probes never get an invocation's answer back: the check's own `SendCommand` call does not return inside its wait, so the guest's lines are never read (`Check timed out after 60.0s`). Whatever the script costs, a run is performed with the instance store's guard held (`state::guest_commands`), so a long one blocks every other caller of that store — which is where to look first.

## Evidence
Cause A — `AssertionError: the appliance must be bound to 192.0.2.10:8080 and nothing else; 'ss -ltn' inside the guest reported '0.0.0.0:8080'. Binding the wildcard address would make the control probe to the forwarder's own address succeed and destroy the attribution` (the addresses and the port are per-run values; the requirement is that the bound address is the one reported).

Cause B — `Check timed out after 60.0s`, the call being `sent = _call_with_retry(lambda: ssm.send_command(...))`.

## Steps to Reproduce
Cause A: RunInstances, configure a secondary address in the guest (`ip addr add`), start a server bound to it (`python3 -m http.server --bind <address> 8080`, or `nc -l <address> 8080`), then read `ss -ltn` in the guest: AWS names that address; the emulator names `0.0.0.0`. Then connect to the machine's primary address on that port: AWS answers nothing there.

Cause B: RunInstances two instances either side of a VPC peering, then SendCommand a probe that connects across it and prints one JSON line, and read the invocation back.
