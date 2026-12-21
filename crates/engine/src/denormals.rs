//! Denormals off on the audio threads. A reverb's or delay's tail decays through numbers
//! too small to be normal (below about 1e-38, far under hearing), and on x86 each
//! operation on one takes about a hundred times as long: on the Maschine+'s Atom a
//! fading tail made blocks late. With flush-to-zero (results) and denormals-are-zero
//! (operands) those numbers are zero instead, as audio hosts commonly set them.
//! Apple silicon and other ARM cores handle denormals at full speed: left as they are.

/// MXCSR's flush-to-zero (bit 15) and denormals-are-zero (bit 6).
#[cfg(target_arch = "x86_64")]
const FTZ_DAZ: u32 = 0x8040;

/// Flush-to-zero and denormals-are-zero for the calling thread, for the rest of its life
/// (on x86-64; elsewhere nothing). It doesn't allocate, so the audio thread can call it.
pub fn flush_to_zero() {
    #[cfg(target_arch = "x86_64")]
    {
        let mut csr = 0u32;
        // SAFETY: stmxcsr/ldmxcsr read and write the calling thread's SSE control
        // register through a valid local; setting FTZ and DAZ keeps every other bit.
        unsafe {
            std::arch::asm!("stmxcsr [{}]", in(reg) &mut csr, options(nostack, preserves_flags));
            csr |= FTZ_DAZ;
            std::arch::asm!("ldmxcsr [{}]", in(reg) &csr, options(nostack, preserves_flags, readonly));
        }
    }
}

#[cfg(test)]
#[path = "denormals_tests.rs"]
mod tests;
