---
trigger: always_on
---

### Clean-Room Development & Licensing Policy
1. **Zero Proprietary Code:** Never reproduce, copy, or adapt proprietary source code, SDK headers, decompiled binaries, or copyrighted documentation from Native Instruments or any other vendor.
2. **Clean-Room Implementation:** All USB HID report structures, LED control byte sequences, and display frame protocols for the Maschine Mikro MK3 must be derived solely from independent USB capture analysis, protocol documentation, or open-source specifications (such as existing work in Deckard).
3. **Original Rust Code Only:** Write all driver logic, decoders, and tests from scratch using idiomatic Rust and standard library crates (`hidraw`, `tokio`, etc.).
