//! Read-only SD/MMC identification, with explicit provenance and completeness.

use crate::platform::{CardInfo, DiskInfo};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CidSource {
    LinuxSysfs,
    WindowsSdPnp,
    Manual,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CidError {
    UnsupportedPlatform,
    UnsupportedBus,
    DeviceChanged,
    NoVolume,
    UnsupportedDriver,
    ProtocolMismatch,
    InvalidProtocolResponse,
    RawUnavailable,
    KernelCidUnavailable,
    AccessDenied,
    InvalidResponse,
    Io(Option<i32>),
}

#[derive(Clone, Debug)]
pub enum CidRead {
    Full {
        raw: [u8; 16],
        card: CardInfo,
        source: CidSource,
    },
    Partial {
        card: CardInfo,
        source: CidSource,
        reason: CidError,
        /// Some Linux hosts expose 16 bytes but strip the last octet of the R2 response.
        /// Never present these bytes, or Windows PnP IDs, as a complete register.
        raw: Option<[u8; 16]>,
    },
}

/// Query the selected disk. This blocks during OS I/O; no write, lock, reset,
/// dismount or state-changing card command is sent.
pub fn read(disk: &DiskInfo) -> Result<CidRead, CidError> {
    if !matches!(disk.bus.as_str(), "SD" | "SDcombo" | "MMC") {
        return Err(CidError::UnsupportedBus);
    }
    #[cfg(any(windows, target_os = "linux"))]
    return crate::platform::read_native_cid(disk);
    #[cfg(not(any(windows, target_os = "linux")))]
    Err(CidError::UnsupportedPlatform)
}

/// Display the bytes in register order, most significant byte first.
pub fn hex(raw: &[u8; 16]) -> String {
    use std::fmt::Write;
    let mut repr = String::with_capacity(32);
    for byte in raw {
        let _ = write!(repr, "{byte:02X}");
    }
    repr
}

pub(crate) fn parse_sysfs_hex(text: &str) -> Result<[u8; 16], CidError> {
    let text = text.trim_ascii();
    if text.len() != 32 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CidError::InvalidResponse);
    }
    let mut raw = [0; 16];
    for (i, byte) in raw.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).map_err(|_| CidError::InvalidResponse)?;
    }
    if raw.iter().all(|&b| b == 0) || raw.iter().all(|&b| b == 0xff) {
        return Err(CidError::InvalidResponse);
    }
    Ok(raw)
}

pub(crate) fn decode_sd(raw: &[u8; 16]) -> CardInfo {
    // SD Physical Layer Simplified Specification §5.2: MID [127:120], OID
    // [119:104], PNM [103:64], PSN [55:24], MDT [19:8]. Byte 15 is CRC/end.
    let mid = u32::from(raw[0]);
    let oem = if raw[1..3].iter().all(|c| c.is_ascii_graphic()) {
        String::from_utf8_lossy(&raw[1..3]).into_owned()
    } else {
        format!("0x{:02X}{:02X}", raw[1], raw[2])
    };
    let name = raw[3..8].iter().map(|&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '\u{fffd}' }).collect::<String>().trim().to_owned();
    let serial = u32::from_be_bytes(raw[9..13].try_into().unwrap());
    let mdt = u16::from_be_bytes([raw[13] & 15, raw[14]]);
    let month = mdt & 15;
    CardInfo {
        kind: "SD".into(),
        mid,
        maker: crate::ids::card_maker(true, mid).unwrap_or_default().into(),
        oem,
        name,
        date: if (1..=12).contains(&month) { format!("{month:02}/{}", 2000 + (mdt >> 4)) } else { String::new() },
        serial: format!("0x{serial:08x}"),
    }
}

#[cfg(any(windows, test))]
pub(crate) fn sd_hardware_id(id: &str) -> Option<CardInfo> {
    // Microsoft, SD Device IDs: an SD memory function's hardware IDs expose
    // MID, OID and PNM, but cannot provide the register, PSN or MDT.
    let mut fields = id.split('&');
    let mid = fields.next()?.strip_prefix(r"SD\VID_")?;
    let oem = fields.next()?.strip_prefix("OID_")?;
    let name = fields.next()?.strip_prefix("PID_")?;
    let is_hex = |s: &str, width| s.len() == width && s.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_hex(mid, 2) || !is_hex(oem, 4) || name.len() > 5
        || !name.bytes().all(|b| (b.is_ascii_graphic() || b == b' ') && b != b'\\')
    {
        return None;
    }
    if let Some(rev) = fields.next() {
        let (a, b) = rev.strip_prefix("REV_")?.split_once('.')?;
        let rev_digit = |s: &str| s.len() == 1 && s.bytes().all(|b| b.is_ascii_digit());
        if !rev_digit(a) || !rev_digit(b) || fields.next().is_some() {
            return None;
        }
    }
    let mid = u32::from_str_radix(mid, 16).ok()?;
    let oem_num = u16::from_str_radix(oem, 16).ok()?;
    let letters = oem_num.to_be_bytes();
    Some(CardInfo {
        kind: "SD".into(),
        mid,
        maker: crate::ids::card_maker(true, mid).unwrap_or_default().into(),
        oem: if letters.iter().all(u8::is_ascii_graphic) { String::from_utf8_lossy(&letters).into_owned() } else { format!("0x{oem_num:04X}") },
        name: name.into(),
        ..CardInfo::default()
    })
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn sysfs_result(raw: [u8; 16], card: CardInfo) -> CidRead {
    validated_result(raw, card, CidSource::LinuxSysfs)
}

/// Decode a register supplied by the user. This does not bind it to a device.
pub fn read_manual_sd(text: &str) -> Result<CidRead, CidError> {
    let hex: String = text.bytes().filter(|b| !b.is_ascii_whitespace()).map(char::from).collect();
    let raw = parse_sysfs_hex(&hex)?;
    Ok(validated_result(raw, decode_sd(&raw), CidSource::Manual))
}

fn validated_result(raw: [u8; 16], card: CardInfo, source: CidSource) -> CidRead {
    // CRC7 polynomial x^7 + x^3 + 1, applied to register bits 127:8.
    let mut crc = 0u8;
    for &byte in &raw[..15] {
        for bit in (0..8).rev() {
            let feedback = ((crc >> 6) ^ (byte >> bit)) & 1;
            crc = ((crc << 1) & 0x7f) ^ if feedback == 1 { 0x09 } else { 0 };
        }
    }
    if raw[15] == (crc << 1) | 1 {
        CidRead::Full { raw, card, source }
    } else {
        CidRead::Partial { card, source, reason: CidError::InvalidResponse, raw: Some(raw) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manually_imported_cid_checks_checksum_and_retains_provenance() {
        let good = read_manual_sd("1b 53 4d 45 44 34 51 54 62 12 34 ab cd 01 2b 0b").unwrap();
        assert!(matches!(good, CidRead::Full { source: CidSource::Manual, card, .. } if card.name == "ED4QT"));
        let bad = read_manual_sd("1b534d4544345154621234abcd012b0a").unwrap();
        assert!(matches!(bad, CidRead::Partial { source: CidSource::Manual, reason: CidError::InvalidResponse, .. }));
        assert!(read_manual_sd("CID: 12345xyz").is_err());
    }

    #[test]
    fn windows_sd_hardware_id_yields_only_documented_fields() {
        let card = sd_hardware_id(r"SD\VID_03&OID_5344&PID_SU08G&REV_8.0").unwrap();
        assert_eq!((card.kind.as_str(), card.mid, card.oem.as_str(), card.name.as_str()), ("SD", 3, "SD", "SU08G"));
        assert!(card.serial.is_empty() && card.date.is_empty());
        assert!(sd_hardware_id(r"SD\VID_03&OID_5344&PID_SU08G").is_some());
        let unnamed = sd_hardware_id(r"SD\VID_03&OID_5344&PID_").unwrap();
        assert_eq!(unnamed.mid, 3);
        assert!(unnamed.name.is_empty());
        for bad in [r"USB\VID_03&OID_5344&PID_SU08G", r"SD\VID_03&OID_5344&PID_SU08G\1234", r"SD\VID_03&OID_5344&PID_SU08G&UNKNOWN_01", r"SD\CLASS_STORAGE", r"SD\VID_03&OID_5344&PID_X&FN_0", r"SD\VID_03&OID_5344&PID_žć"] {
            assert!(sd_hardware_id(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn full_requires_verified_end_and_crc_bits() {
        let raw = parse_sysfs_hex("1b534d4544345154621234abcd012b0b").unwrap();
        let mut tail_missing = raw;
        tail_missing[15] = 0;
        let mut crc_wrong = raw;
        crc_wrong[15] ^= 0x80;
        assert!(matches!(sysfs_result(raw, decode_sd(&raw)), CidRead::Full { raw: r, .. } if r == raw));
        for bad in [tail_missing, crc_wrong] {
            assert!(matches!(sysfs_result(bad, decode_sd(&bad)), CidRead::Partial { raw: Some(r), reason: CidError::InvalidResponse, .. } if r == bad));
        }
        for bad in ["1b534d4544345154621234abcd012b0", "hb534d4544345154621234abcd012b0b", "00000000000000000000000000000000", "ffffffffffffffffffffffffffffffff"] {
            assert_eq!(parse_sysfs_hex(bad), Err(CidError::InvalidResponse));
        }
    }

    #[test]
    fn sd_register_decodes_spec_fields_without_reversing_byte_order() {
        let raw = parse_sysfs_hex("1b534d4544345154621234abcd012b00\n").unwrap();
        let card = decode_sd(&raw);
        assert_eq!(hex(&raw), "1B534D4544345154621234ABCD012B00");
        assert_eq!((card.kind.as_str(), card.mid, card.oem.as_str()), ("SD", 0x1b, "SM"));
        assert_eq!((card.name.as_str(), card.date.as_str(), card.serial.as_str()), ("ED4QT", "11/2018", "0x1234abcd"));
    }
}
