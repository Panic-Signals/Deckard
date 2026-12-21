# Maschine+ (M+) CPU latency / C-state notes for Deckard

## Context (what was inspected)
- Images checked:
  - `ni-maschine-plus-developer-congatec-sda-MAS_STA_BOARD_v1-2.4.0.wic`
  - `deckard-0.12.0-plus.1-maschine-plus.wic` (same partition/kernel layout)
- Kernel: `5.15.189-rt87-yocto-preempt-rt` (Yocto, PREEMPT_RT, Intel Atom / Congatec)
- Boot/root layout (GPT):
  - p1: FAT boot partition (offset `4096*512`) contains `EFI/BOOT/maschine.env`
  - p2: ext4 rootfs (offset `86016*512`) contains `/boot/bzImage-*`, `/boot/config-*`
- Kernel config findings (`/boot/config-5.15.189-rt87-yocto-preempt-rt`):
  - `CONFIG_PM=y`
  - `CONFIG_CPU_IDLE=y`
  - `CONFIG_INTEL_IDLE=y`
  - `CONFIG_ACPI_PROCESSOR_IDLE=y`
  - **No PM QoS / cpu_dma_latency interface found** (no QOS symbols in config; no `cpu_dma_latency`/`pm_qos` strings in `bzImage`; no rootfs references)
- Conclusion: this NI kernel does **not** expose `/dev/cpu_dma_latency`, so Deckard's current toggle (PM QoS fd to `/dev/cpu_dma_latency`) will be unavailable / fail on this image as-is.

## Deckard's current Linux implementation (desktop)
- Enable: open `/dev/cpu_dma_latency`, write native-endian `int32 0` (0 µs), keep fd open.
- Disable/exit: close fd (kernel restores default C-states).
- Setting persisted as `low_latency_cpu_dma` in settings; applied on startup.
- Needs write access to `/dev/cpu_dma_latency` (udev rule: `uaccess` + `audio`, mode `0660`).

---

## Option A (preferred for current Deckard feature): enable PM QoS in NI kernel
Makes `/dev/cpu_dma_latency` exist so Deckard works unchanged.

1. Use NI Maschine+ kernel source + Yocto BSP for `5.15.189-rt87-yocto-preempt-rt`.
2. Enable PM QoS / cpu_dma_latency support in kernel config (PM QoS power interface that provides the cpu_dma_latency misc device), rebuild kernel (`bzImage`) + modules.
3. Deploy rebuilt kernel/boot artifacts to the device/image boot layout.
4. Ensure userspace permission for `/dev/cpu_dma_latency` (udev rule or equivalent):
   - `DEVPATH=="/devices/virtual/misc/cpu_dma_latency", GROUP="audio", MODE="0660", TAG+="uaccess"`
5. Verify on device:

```sh
ls -l /dev/cpu_dma_latency
# Deckard toggle ON:
sudo od -An -td4 /dev/cpu_dma_latency   # expect 0
# Deckard toggle OFF / exited:
sudo od -An -td4 /dev/cpu_dma_latency   # returns to default
```

Pros: no Deckard code change needed.
Cons: requires NI kernel rebuild/BSP work.

---

## Option B (works on current kernel, no rebuild): cpuidle / intel_idle

This kernel already exposes cpuidle sysfs (`intel_idle` enabled).

### Observed cpuidle states (same on tested system)
- state0 `POLL`  latency 0 µs
- state1 `C1E`   latency 2 µs
- state2 `C6`    latency 195 µs
- state3 `C8`    latency 260 µs
- state4 `C10`   latency 660 µs

Check on device:
```sh
grep . /sys/devices/system/cpu/cpu0/cpuidle/state*/{name,desc,latency,disable}
```

### B1. Runtime sysfs (can be scripted / service / potential Deckard fallback backend)

Block deep states only (roughly like `max_cstate=1`; allows POLL+C1E, blocks C6/C8/C10):
```sh
for s in 2 3 4; do
  for cpu in /sys/devices/system/cpu/cpu*/cpuidle/state$s/disable; do
    echo 1 | sudo tee "$cpu" >/dev/null
  done
done
```

Closest to `cpu_dma_latency=0` (also blocks C1E; leaves only POLL):
```sh
for s in 1 2 3 4; do
  for cpu in /sys/devices/system/cpu/cpu*/cpuidle/state$s/disable; do
    echo 1 | sudo tee "$cpu" >/dev/null
  done
done
```

Re-enable:
```sh
for s in 1 2 3 4; do
  for cpu in /sys/devices/system/cpu/cpu*/cpuidle/state$s/disable; do
    echo 0 | sudo tee "$cpu" >/dev/null
  done
done
```

### B2. Persistent boot-time via NI Maschine+ boot env (system-wide)

Boot env file is on **p1 FAT boot partition**:
- `EFI/BOOT/maschine.env` (contains `extra_boot_flags=`)

Mount p1 from WIC/image:
```sh
cd /media/chrissy/22EC0D1EEC0CEDBB/tmp
IMG=deckard-0.12.0-plus.1-maschine-plus.wic

sudo mkdir -p /mnt/mplus-boot
sudo mount -o loop,offset=$((4096*512)) "$IMG" /mnt/mplus-boot

sudo cp /mnt/mplus-boot/EFI/BOOT/maschine.env /mnt/mplus-boot/EFI/BOOT/maschine.env.bak
sudo nano /mnt/mplus-boot/EFI/BOOT/maschine.env
# change:
#   extra_boot_flags=
# to for example:
#   extra_boot_flags="intel_idle.max_cstate=1"

sync
sudo umount /mnt/mplus-boot
```

Example result:
```sh
default_boot_attempts=3
bootchooser_a_priority=20
bootchooser_r_priority=10
extra_boot_flags="intel_idle.max_cstate=1"
NI_TARGET_BOARD="MAS_STA_BOARD_v1"
MASCHINE_CONSOLE="console=ttyS1,115200"
MASCHINE_IMAGE="ni-maschine-plus-developer"
ENABLE_CPU_CORE_ISOLATION="0"
NI_STORAGE_DEVICE="sda"
```

Notes:
- `intel_idle.max_cstate=1` is **not identical** to `cpu_dma_latency=0`.
  - `max_cstate=1` allows `POLL` + `C1E` (2 µs), blocks C6/C8/C10.
  - `cpu_dma_latency=0` would allow only `POLL` (0 µs) and block `C1E` too.
- `max_cstate=0` generally disables intel_idle (different effect, not "only POLL").
- Validate best setting by measuring xruns/latency on real Maschine+ workload.

Pros: no kernel rebuild.
Cons: system-wide/persistent (not per-app/lifetime like Deckard toggle); coarser than PM QoS.

---

## Recommendation
- **Best match for current Deckard feature:** Option A (enable PM QoS `/dev/cpu_dma_latency` in NI kernel).
- **If kernel rebuild is not possible now:** use Option B2 as image-level stopgap, and/or add a Deckard fallback backend for Option B1 (cpuidle sysfs disable/restore) when `/dev/cpu_dma_latency` is unavailable.
