//! A plug-in's `bundleEntry` (macOS) or `ModuleEntry` (Linux) that throws a C++ exception fails the load, rather than
//! ending the process in `std::terminate` (src/entry_guard.cpp).

use super::platform::{call_entry, deckard_entry_that_throws};

#[test]
fn an_entry_that_throws_fails_the_load() {
    let err = unsafe { call_entry(deckard_entry_that_throws, std::ptr::null()) }.unwrap_err();
    assert!(err.contains("threw"), "{err}");
}

#[test]
fn an_entry_that_returns_is_called() {
    unsafe extern "C" fn yes(_: *const std::ffi::c_void) -> bool {
        true
    }
    unsafe extern "C" fn no(_: *const std::ffi::c_void) -> bool {
        false
    }
    assert_eq!(unsafe { call_entry(yes, std::ptr::null()) }, Ok(()));
    assert!(unsafe { call_entry(no, std::ptr::null()) }.is_err());
}
