use super::*;

fn write_then_return(stream: *mut IBStream, result: tresult) -> tresult {
    let mut bytes = [1u8, 2];
    let mut written = 0;
    let status = unsafe { ((*(*stream).vtbl).write)(stream, bytes.as_mut_ptr().cast(), 2, &mut written) };
    assert_eq!(status, kResultOk);
    assert_eq!(written, 2);
    result
}

#[test]
fn checked_component_read_rejects_partial_writes_on_failure() {
    let faulted = AtomicBool::new(false);
    for result in [kResultFalse, kInternalError] {
        let read = read_component_state("test", &faulted, true, |stream| write_then_return(stream, result));
        assert!(read.is_err(), "getState returned {result} after writing partial bytes: {read:?}");
        assert!(!faulted.load(Ordering::Relaxed), "a VST3 return code does not quarantine the instance");
    }
}

#[test]
fn component_read_keeps_successful_and_legacy_state() {
    let faulted = AtomicBool::new(false);
    assert_eq!(read_component_state("test", &faulted, true, |stream| write_then_return(stream, kResultOk)), Ok(vec![1, 2]));
    assert_eq!(read_component_state("test", &faulted, false, |stream| write_then_return(stream, kResultFalse)), Ok(vec![1, 2]));
}
