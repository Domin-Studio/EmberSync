//! Read memory module part numbers from SMBIOS (type 17) via `GetSystemFirmwareTable('RSMB')`.
//! Needs no driver or elevation — used to detect RGB RAM before offering the PawnIO setup.

/// (manufacturer, part number) for each populated memory slot.
#[cfg(windows)]
pub fn memory_modules() -> Vec<(String, String)> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemFirmwareTable(provider: u32, id: u32, buf: *mut u8, size: u32) -> u32;
    }
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if size == 0 || size > 1 << 20 {
        return Vec::new();
    }
    let mut buf = vec![0u8; size as usize];
    if unsafe { GetSystemFirmwareTable(RSMB, 0, buf.as_mut_ptr(), size) } != size {
        return Vec::new();
    }
    // RawSMBIOSData header: 4 bytes of version info + u32 length.
    if buf.len() < 8 {
        return Vec::new();
    }
    parse_type17(&buf[8..])
}

#[cfg(not(windows))]
pub fn memory_modules() -> Vec<(String, String)> {
    Vec::new()
}

/// Parse SMBIOS structures and return (manufacturer, part number) of type-17 devices.
pub fn parse_type17(table: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= table.len() {
        let ty = table[i];
        let len = table[i + 1] as usize;
        if len < 4 || i + len > table.len() {
            break;
        }
        let formatted = &table[i..i + len];
        // Strings follow the formatted area, each NUL-terminated, set ends with an extra NUL.
        let mut j = i + len;
        let mut strings = Vec::new();
        while j < table.len() {
            let start = j;
            while j < table.len() && table[j] != 0 {
                j += 1;
            }
            if j == start {
                j += 1;
                break;
            }
            strings.push(String::from_utf8_lossy(&table[start..j]).trim().to_string());
            j += 1;
        }
        if strings.is_empty() {
            j += 1; // structures without strings end with two NULs
        }
        let s = |idx: u8| -> String {
            (idx as usize)
                .checked_sub(1)
                .and_then(|k| strings.get(k))
                .cloned()
                .unwrap_or_default()
        };
        if ty == 17 && len > 0x1A {
            let size = u16::from_le_bytes([formatted[0x0C], formatted[0x0D]]);
            if size != 0 && size != 0xFFFF {
                out.push((s(formatted[0x17]), s(formatted[0x1A])));
            }
        }
        if ty == 127 {
            break;
        }
        i = j;
    }
    out
}

/// Crucial Ballistix **RGB** part numbers end in a colour letter followed by `L`
/// (e.g. `BL8G32C16U4WL`, `BL2K8G36C16U4BL`); the non-RGB versions omit the `L`.
pub fn is_crucial_ballistix_rgb(part: &str) -> bool {
    let p = part.trim().to_ascii_uppercase();
    p.starts_with("BL") && (p.ends_with("BL") || p.ends_with("WL") || p.ends_with("RL")) && p.len() >= 10
}

/// RGB RAM that EmberSync can drive (once PawnIO is set up).
pub fn supported_rgb_ram() -> Vec<String> {
    memory_modules()
        .into_iter()
        .map(|(_, p)| p)
        .filter(|p| is_crucial_ballistix_rgb(p.split('.').next().unwrap_or("")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn type17(part: &str, size: u16) -> Vec<u8> {
        let mut f = vec![0u8; 0x28];
        f[0] = 17;
        f[1] = 0x28;
        f[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
        f[0x17] = 1; // manufacturer = string 1
        f[0x1A] = 2; // part number = string 2
        f.extend_from_slice(b"Crucial Technology\0");
        f.extend_from_slice(part.as_bytes());
        f.extend_from_slice(b"\0\0");
        f
    }

    #[test]
    fn parses_type17_and_skips_empty_slots() {
        let mut t = type17("BL8G32C16U4WL.8FE", 8192);
        t.extend(type17("", 0)); // empty slot
        t.extend([127, 4, 0, 0, 0, 0]);
        let m = parse_type17(&t);
        assert_eq!(
            m,
            vec![("Crucial Technology".to_string(), "BL8G32C16U4WL.8FE".to_string())]
        );
    }

    #[test]
    fn ballistix_rgb_detection() {
        assert!(is_crucial_ballistix_rgb("BL8G32C16U4WL"));
        assert!(is_crucial_ballistix_rgb("BL2K8G36C16U4BL"));
        assert!(!is_crucial_ballistix_rgb("BL8G32C16U4W"), "non-RGB");
        assert!(!is_crucial_ballistix_rgb("CMK16GX4M2B3200C16"));
        assert!(
            !is_crucial_ballistix_rgb("BL8G32C16U4WL.8FE"),
            "suffixed part numbers are normalised by the caller"
        );
    }

    #[test]
    fn garbage_does_not_panic() {
        assert!(parse_type17(&[17, 200, 1, 2]).is_empty());
        assert!(parse_type17(&[]).is_empty());
    }
}
