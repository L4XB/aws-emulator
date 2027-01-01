Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dvolgrow-capacity-added-by-modify-volume-is-unusable-until-resize2fs ec2.dvolgrow-root-volume-grows-online-and-only-growpart-reaches-the-live-root-filesystem ec2.dvolgrow-shrink-rejected-leaves-the-guest-block-device-and-its-bytes-untouched ec2.ec2-attach-volume-to-a-device-name-already-in-use-rejected ec2.multiattach-detaching-one-guest-leaves-the-other-attachment-live-and-its-bytes-intact
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dvolgrow-capacity-added-by-modify-volume-is-unusable-until-resize2fs|_run_guest#26|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.dvolgrow-root-volume-grows-online-and-only-growpart-reaches-the-live-root-filesystem|_run_guest#33|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.dvolgrow-shrink-rejected-leaves-the-guest-block-device-and-its-bytes-untouched|_run_guest#26|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.ec2-attach-volume-to-a-device-name-already-in-use-rejected|_guest_disk_sizes#19|AssertionError|assert rep and rep.get("sizes"), f"{what}: the guest reported no disks at all; stdout {out!r}"
Issue-Key: ec2.multiattach-detaching-one-guest-leaves-the-other-attachment-live-and-its-bytes-intact|_guest#26|AssertionError|assert result["Status"] == "Success" and result["ResponseCode"] == 0, (
Issue-Commit: a49cdab94fc41177458b6e53730040285f53d8d6

# An EBS volume whose AttachVolume reports `attached` is not a block device the guest can see, measure or write

> _Re-filed from `20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md` (its Cause 6), whose other causes are served or re-filed separately._

## Operation
AttachVolume

## Description
AWS: once AttachVolume reports Attachment State `attached` for a volume in the instance's own Availability Zone, the guest sees a block device of that volume's size at (or symlinked from) the device name the request asked for; the bytes written through it survive a detach and a re-attach, a growth by ModifyVolume is visible as a larger device (and only a filesystem grow reaches the live filesystem), a refused shrink leaves the device and its bytes exactly as they were, and a multi-attach volume keeps the surviving attachment's data when one guest detaches.

Emulator: the guest's own inventory reports no such device. The probes report `NO-DEVICE-OF-<n>-BYTES`, `NO-DATA-DEVICE`, `NO-ROOT-SOURCE`, `MA-NODEV` and an empty `SIM2REAL-DISKS sizes=`; the sizes and the device names in those messages are per-run values, and the requirement is that an attached volume is a device of the guest at all. The control plane claims a running machine (the console shows a boot log naming the root volume) while the guest surface behind it is absent.

What has to exist: the component that MATERIALISES an attachment as a guest block device — the device node under the name the attachment names, its size taken from the volume the control plane holds, the bytes it carries owned by that volume rather than by the boot, and the guest inventory (`lsblk`, `/sys/block`, `blockdev`) reading that one record. Every symptom above follows from it; patching one probe's answer does not.

Note: these checks reach the inventory through a program written with an `awk` iteration, which is refused for its own reason — see `20261115T003554Z-ec2-guest-program-forms-awk-iteration-and-python.md`. Both are needed before a unit here can pass.

## Evidence
`AssertionError: … the guest script was 'Failed' ('Failed'); rc=1 stdout='NO-DEVICE-OF-1073741824-BYTES'` / `'NO-DATA-DEVICE'` / `'NO-ROOT-SOURCE'`; `AssertionError: the guest command … ended Status 'Failed' ResponseCode 1; stdout='MA-NODEV'`; `AssertionError: the guest's disks before any attachment: the guest reported no disks at all; stdout 'SIM2REAL-DISKS sizes='`.

## Steps to Reproduce
CreateVolume (e.g. 1 GiB) in the instance's AZ, AttachVolume at `/dev/sdf`, wait for Attachment State `attached`, then list the block devices in the guest (`lsblk -b`): AWS shows a device of 1073741824 bytes; the emulator shows none. Repeat for a ModifyVolume growth, a refused shrink, a snapshot/restore round trip, an already-in-use device name, and a multi-attach io2 volume shared by two instances.
