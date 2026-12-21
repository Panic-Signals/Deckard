# Linux CPU DMA latency (deep C-state) toggle

## What it does

On Linux, `/dev/cpu_dma_latency` is a PM QoS interface that lets a userspace process
request a maximum CPU wake-up latency (in microseconds). While a process holds the file
descriptor open with a `0` value written to it, the kernel is asked not to enter deep
CPU C-states that would add wake-up latency.

Deckard's **CPU latency** setting uses this to reduce audio dropouts/xruns caused by
CPU power-saving transitions while Deckard is running.

- **Enabled:** Deckard opens `/dev/cpu_dma_latency`, writes `0` (`int32`, native endian),
  and keeps the file descriptor open for as long as the setting is enabled.
- **Disabled / Deckard exits:** the file descriptor is closed and the kernel returns to
  its normal power-saving behavior automatically (no value needs to be written back).

This increases power draw while enabled.

## How to enable

1. Open **Preferences > General**.
2. In the **CPU latency** row, enable **Disable CPU deep sleep (0µs DMA latency)**.

If Deckard cannot write `/dev/cpu_dma_latency`, the toggle is disabled and shows a
permission hint.

The setting is saved in Deckard settings (`low_latency_cpu_dma`) and reapplied on startup.

## Permissions / setup

The setting requires write access to `/dev/cpu_dma_latency`.

### Packaged install (`.deb` / `.rpm`)

Deckard installs this udev rule:

```text
/usr/lib/udev/rules.d/99-deckard-dma-latency.rules
```

Rule contents:

```udev
DEVPATH=="/devices/virtual/misc/cpu_dma_latency", GROUP="audio", MODE="0660", TAG+="uaccess"
```

The package post-install reloads udev rules and triggers the `cpu_dma_latency` misc
device so the permission can apply immediately.

### Manual / tarball install

Copy the rule and reload udev:

```sh
sudo cp 99-deckard-dma-latency.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=misc --sysname-match=cpu_dma_latency
```

You may need to log out/in (or replug/restart the session) depending on `uaccess`
behavior on your system. Adding the user to the `audio` group is also a valid fallback.

## Verify

Check the device and permission:

```sh
ls -l /dev/cpu_dma_latency
```

While Deckard is running with the toggle enabled:

```sh
sudo lsof /dev/cpu_dma_latency
sudo od -An -td4 /dev/cpu_dma_latency   # expected: 0
```

After disabling the toggle or closing Deckard:

```sh
sudo od -An -td4 /dev/cpu_dma_latency   # returns to the kernel default
```

## Notes

- This is Linux-specific and depends on the kernel exposing `/dev/cpu_dma_latency` (PM QoS).
- If the interface is missing or not writable, Deckard leaves the setting off and reports
  the error instead of crashing.
- For Maschine+ / embedded NI kernel notes, see `mplus-cstates.md`.
