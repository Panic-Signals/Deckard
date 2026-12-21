use super::dma_latency::DmaLatencyManager;
use std::fs::File;
use std::io::Read;

#[test]
fn writes_four_zero_bytes_and_manages_handle_lifecycle() {
    let temp_path = std::env::temp_dir().join(format!("deckard_test_cpu_dma_latency_{}", std::process::id()));
    let _ = std::fs::remove_file(&temp_path);
    File::create(&temp_path).unwrap();

    let mut manager = DmaLatencyManager::with_path(temp_path.clone());
    assert!(!manager.is_enabled());

    manager.set_enabled(true).unwrap();
    assert!(manager.is_enabled());

    let mut bytes = Vec::new();
    File::open(&temp_path).unwrap().read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, 0_i32.to_ne_bytes());

    // Idempotent enable keeps the lock held without rewriting.
    manager.set_enabled(true).unwrap();
    assert!(manager.is_enabled());

    manager.set_enabled(false).unwrap();
    assert!(!manager.is_enabled());

    let _ = std::fs::remove_file(&temp_path);
}

#[test]
fn enabling_missing_path_returns_error() {
    let temp_path = std::env::temp_dir().join(format!("deckard_test_cpu_dma_latency_missing_{}", std::process::id()));
    let _ = std::fs::remove_file(&temp_path);

    let mut manager = DmaLatencyManager::with_path(temp_path);
    let err = manager.set_enabled(true).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
    assert!(!manager.is_enabled());
}

#[test]
fn settings_round_trip_low_latency_cpu_dma() {
    let mut s = crate::settings::Settings::default();
    assert!(!s.low_latency_cpu_dma);
    s.low_latency_cpu_dma = true;
    let parsed = crate::settings::Settings::parse(&s.to_text());
    assert!(parsed.low_latency_cpu_dma);

    let parsed_default = crate::settings::Settings::parse("");
    assert!(!parsed_default.low_latency_cpu_dma);
}
