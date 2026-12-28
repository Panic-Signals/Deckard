use super::*;

#[test]
fn instrument_rack_does_not_fall_back_to_reaktor_fx() {
    let fx = Entry::from_line("VST3\tNative Instruments\tReaktor 6 FX\t0\tReaktor 6.vst3\t5653544E52366A7265616B746F722036").unwrap();
    let error = crate::nks::native_preset_file(Path::new("Instrument.NKSR"), None, false, &[fx])
        .expect("instrument Racks reach the shared resolver")
        .unwrap_err();
    assert!(error.contains("Reaktor 6 VST3 is required"), "{error}");
}

fn frame(active: u32, records: &[(u32, u32, u32)], snapshot: &[u8]) -> Vec<u8> {
    let mut state = seed("C:/Sounds/test.ens", "test").unwrap();
    state.truncate(state.len() - 4);
    let mut payload = b"\x01FP5R\x0d\0\0\0BEER\x0e\0\0\0".to_vec();
    for field in [active, 11, 751, records.len() as u32] {
        payload.extend(field.to_le_bytes());
    }
    for &(id, bank, program) in records {
        payload.extend([0xde, 0xad, 0xbe, 0xef]);
        for field in [id, bank, program, 1] {
            payload.extend(field.to_le_bytes());
        }
    }
    payload.extend((snapshot.len() as u32).to_le_bytes());
    payload.extend(snapshot);
    payload.extend(b"tail");
    state.extend((payload.len() as u32).to_le_bytes());
    state.extend(payload);
    state
}

#[test]
fn recall_updates_only_the_active_instrument() {
    let monark = frame(5, &[(0, 0, 0), (5, 2, 0)], b"previous snapshot");
    assert_eq!(recall(&monark, 0, 97).unwrap(), frame(5, &[(0, 0, 0), (5, 0, 97)], b""));
    let prism = frame(0, &[(0, 8, 20), (15892, 0, 0)], b"");
    assert_eq!(recall(&prism, 1, 3).unwrap(), frame(0, &[(0, 1, 3), (15892, 0, 0)], b""));
    let three = frame(2, &[(4, 9, 8), (0, 7, 6), (2, 5, 4)], b"prior");
    assert_eq!(recall(&three, 3, 0).unwrap(), frame(2, &[(4, 9, 8), (0, 7, 6), (2, 3, 0)], b""));
}

#[test]
fn rejects_missing_or_ambiguous_active_instrument() {
    assert!(recall(&frame(5, &[(0, 0, 0), (3, 2, 0)], b""), 0, 97).is_err());
    assert!(recall(&frame(5, &[(5, 0, 0), (5, 2, 0)], b""), 0, 97).is_err());
}

#[test]
fn rejects_malformed_records_and_snapshot_lengths() {
    let original = frame(5, &[(0, 0, 0), (5, 2, 0)], b"prior");
    let beer = original.windows(4).position(|w| w == b"BEER").unwrap();
    for offset in [20, 24, 44, 64] {
        let mut invalid = original.clone();
        invalid[beer + offset..beer + offset + 4].fill(0xff);
        assert!(recall(&invalid, 0, 97).is_err(), "accepted invalid field at {offset}");
    }
}
