//! Validate the actual executable emitted by Cargo without launching a window.
#[cfg(windows)]
#[test]
fn desktop_exe_uses_windows_gui_subsystem() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_bloatmark-studio")).unwrap();
    assert_eq!(&exe[0..2], b"MZ");
    let offset = u32::from_le_bytes(exe[0x3c..0x40].try_into().unwrap()) as usize;
    assert_eq!(&exe[offset..offset + 4], b"PE\0\0");
    // Both PE32 and PE32+ put Subsystem 68 bytes into the optional header.
    let subsystem = offset + 4 + 20 + 68;
    assert_eq!(
        u16::from_le_bytes(exe[subsystem..subsystem + 2].try_into().unwrap()),
        2
    );
}
