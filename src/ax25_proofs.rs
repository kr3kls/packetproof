use crate::ax25::{Address, Frame, Tnc2, MAX_DIGIS};
use crucible::{crucible_assert, crucible_assume, Symbolic};

/// Address::from_field panic-freedom on short/arbitrary slices + wire round-trip.
#[crux::test]
fn verify_ax25_address_from_field() {
    let raw: [u8; 7] = Symbolic::symbolic("raw");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= 7);

    if let Some((addr, last)) = Address::from_field(&raw[..len]) {
        crucible_assert!(len == 7);
        crucible_assert!(!addr.call().is_empty() && addr.call().len() <= 6);
        crucible_assert!(addr.ssid <= 15);

        let reencoded = addr.to_field(last);
        let reparsed = Address::from_field(&reencoded);
        crucible_assert!(reparsed == Some((addr, last)));
    }
}

/// Address::from_text panic-freedom on arbitrary text up to 10 bytes ("AAAAAA-15*"),
/// plus emit -> from_text round-trip.
#[crux::test]
fn verify_ax25_address_from_text_and_emit() {
    const MAX_TEXT: usize = 10;
    let raw: [u8; MAX_TEXT] = Symbolic::symbolic("text");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= MAX_TEXT);

    if let Some(addr) = Address::from_text(&raw[..len]) {
        crucible_assert!(!addr.call().is_empty() && addr.call().len() <= 6);
        crucible_assert!(addr.ssid <= 15);

        let mut out = [0u8; 9];
        let mut n = 0usize;
        addr.emit(&mut |b| {
            crucible_assert!(n < out.len());
            out[n] = b;
            n += 1;
        });

        let reparsed = Address::from_text(&out[..n]);
        crucible_assert!(reparsed.is_some());
        if let Some(r) = reparsed {
            crucible_assert!(r.same(&addr));
            crucible_assert!(!r.repeated);
        }
    }
}

/// Frame::parse panic-freedom and structural invariants on arbitrary RF bytes.
/// 32 bytes covers dest (7) + src (7) + up to 2 digis (14) + ctrl/PID (2) + 2 info bytes.
#[crux::test]
fn verify_ax25_frame_parse_no_panic() {
    const MAX_BUF: usize = 32;
    let raw: [u8; MAX_BUF] = Symbolic::symbolic("frame_bytes");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= MAX_BUF);

    if let Some(f) = Frame::parse(&raw[..len]) {
        crucible_assert!(f.digis().len() <= MAX_DIGIS);
        crucible_assert!(f.len() == len);
        crucible_assert!(!f.dest.repeated);
        crucible_assert!(!f.src.repeated);
    }
}

/// Frame::write -> Frame::parse round-trip (and small-buffer safety).
#[crux::test]
fn verify_ax25_frame_write_parse_roundtrip() {
    let dest_raw: [u8; 7] = Symbolic::symbolic("dest");
    let src_raw: [u8; 7] = Symbolic::symbolic("src");
    let digi_raw: [u8; 7] = Symbolic::symbolic("digi");

    let (dest, _) = match Address::from_field(&dest_raw) {
        Some(v) => v,
        None => return,
    };
    let (src, _) = match Address::from_field(&src_raw) {
        Some(v) => v,
        None => return,
    };
    let (digi, _) = match Address::from_field(&digi_raw) {
        Some(v) => v,
        None => return,
    };

    let ndigis: usize = Symbolic::symbolic("ndigis");
    crucible_assume!(ndigis <= 1);
    let path_arr = [digi];
    let path = &path_arr[..ndigis];

    let info_buf: [u8; 4] = Symbolic::symbolic("info");
    let info_len: usize = Symbolic::symbolic("info_len");
    crucible_assume!(info_len <= 4);
    let info = &info_buf[..info_len];

    let frame = Frame::new(src, dest, path, info).unwrap();

    let mut out = [0u8; 27];
    let out_cap: usize = Symbolic::symbolic("out_cap");
    crucible_assume!(out_cap <= 27);

    match frame.write(&mut out[..out_cap]) {
        None => crucible_assert!(out_cap < frame.len()),
        Some(written) => {
            crucible_assert!(written == frame.len());
            let parsed = Frame::parse(&out[..written]);
            crucible_assert!(parsed.is_some());
            if let Some(p) = parsed {
                crucible_assert!(p.dest.same(&dest));
                crucible_assert!(p.src.same(&src));
                crucible_assert!(p.digis().len() == ndigis);
                if ndigis == 1 {
                    crucible_assert!(p.digis()[0] == digi);
                }
                crucible_assert!(p.info.len() == info.len());
                for i in 0..info.len() {
                    crucible_assert!(p.info[i] == info[i]);
                }
            }
        }
    }
}

/// Tnc2::split panic-freedom and non-empty field invariants on arbitrary lines.
#[crux::test]
fn verify_tnc2_split_no_panic() {
    const MAX_LINE: usize = 12;
    let raw: [u8; MAX_LINE] = Symbolic::symbolic("line");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= MAX_LINE);

    if let Some(t) = Tnc2::split(&raw[..len]) {
        crucible_assert!(!t.src.is_empty());
        crucible_assert!(!t.dest.is_empty());
        crucible_assert!(t.src.len() + t.dest.len() + t.path.len() + t.info.len() + 2 <= len);
    }
}

/// MAX_DIGIS (8) boundary: verify 8 digipeaters parse and round-trip cleanly,
/// a 9th digipeater is rejected without panicking, and truncations near the
/// boundary are safe.
#[crux::test]
fn verify_ax25_max_digis_boundary() {
    let base = Address::from_text(b"N0CALL").unwrap();

    // Frame::new must reject > MAX_DIGIS and accept == MAX_DIGIS
    let nine = [base; MAX_DIGIS + 1];
    crucible_assert!(Frame::new(base, base, &nine, b"hi").is_none());

    let eight = [base; MAX_DIGIS];
    let info: [u8; 2] = Symbolic::symbolic("info");
    let f = Frame::new(base, base, &eight, &info).unwrap();
    crucible_assert!(f.len() == 16 + 7 * MAX_DIGIS + 2);

    let mut wire = [0u8; 81];
    let written = f.write(&mut wire).unwrap();
    crucible_assert!(written == 74);

    let reparsed = Frame::parse(&wire[..written]).unwrap();
    crucible_assert!(reparsed.digis().len() == MAX_DIGIS);

    // Now test raw Frame::parse around the 8th/9th digipeater boundary:
    // keep dest, src, and digis 1..7 valid, and make the 8th digi's extension bit,
    // the 9th digi, and the slice length symbolic.
    let mut buf = [0u8; 81];
    for i in 0..9 {
        buf[i * 7..(i + 1) * 7].copy_from_slice(&base.to_field(false));
    }
    let digi8_last: bool = Symbolic::symbolic("digi8_last");
    buf[9 * 7..10 * 7].copy_from_slice(&base.to_field(digi8_last));
    // If digi8_last is false, place a 9th digi at slot 10 (bytes 70..77)
    buf[10 * 7..11 * 7].copy_from_slice(&base.to_field(true));
    buf[77] = 0x03;
    buf[78] = 0xF0;

    // If digi8_last is true, ctrl/PID sits at bytes 70..72
    if digi8_last {
        buf[70] = 0x03;
        buf[71] = 0xF0;
    }

    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len >= 68 && len <= 81);

    match Frame::parse(&buf[..len]) {
        Some(parsed) => {
            crucible_assert!(digi8_last, "9th digipeater must never be accepted");
            crucible_assert!(parsed.digis().len() == MAX_DIGIS);
            crucible_assert!(len >= 72);
        }
        None => {
            // Must only fail if digi8 wasn't last or the buffer was truncated before ctrl/PID
            crucible_assert!(!digi8_last || len < 72);
        }
    }
}

/// Frame::emit_tnc2 panic-freedom (including `<0xNN>` hex escaping of non-ASCII bytes)
/// and round-trip compatibility with Tnc2::split.
#[crux::test]
fn verify_ax25_emit_tnc2_and_split() {
    let src = Address::from_text(b"K1ABC-9").unwrap();
    let dest = Address::from_text(b"APRS").unwrap();
    let digi = Address::from_text(b"WIDE1-1*").unwrap();

    let ndigis: usize = Symbolic::symbolic("ndigis");
    crucible_assume!(ndigis <= 1);
    let path_arr = [digi];

    let info_buf: [u8; 4] = Symbolic::symbolic("info");
    let info_len: usize = Symbolic::symbolic("info_len");
    crucible_assume!(info_len <= 4);

    let frame = Frame::new(src, dest, &path_arr[..ndigis], &info_buf[..info_len]).unwrap();

    // Worst case: 7 + 1 + 4 + 1 + 8 + 1 + 4*6 = 46 bytes
    let mut out = [0u8; 64];
    let mut n = 0usize;
    frame.emit_tnc2(|b| {
        crucible_assert!(n < out.len());
        out[n] = b;
        n += 1;
    });

    let split = Tnc2::split(&out[..n]);
    crucible_assert!(split.is_some());
    if let Some(t) = split {
        crucible_assert!(Address::from_text(t.src) == Some(src));
        crucible_assert!(Address::from_text(t.dest) == Some(dest));
        if ndigis == 0 {
            crucible_assert!(t.path.is_empty());
        } else {
            crucible_assert!(t.path == b"WIDE1-1*");
        }
        let mut offset = 0;
        for &byte in frame.info {
            if byte.is_ascii_graphic() || byte == b' ' {
                crucible_assert!(t.info[offset] == byte);
                offset += 1;
            } else {
                let escape = &t.info[offset..offset + 6];
                crucible_assert!(&escape[..3] == b"<0x" && escape[5] == b'>');
                let mut value = 0u16;
                for &digit in &escape[3..5] {
                    let nibble = match digit {
                        b'0'..=b'9' => digit - b'0',
                        b'a'..=b'f' => digit - b'a' + 10,
                        _ => 255,
                    };
                    crucible_assert!(nibble < 16);
                    value = value * 16 + nibble as u16;
                }
                crucible_assert!(value == byte as u16);
                offset += 6;
            }
        }
        crucible_assert!(offset == t.info.len());
    }
}

// Recognize the grammar from the end, allowing two-digit SSIDs with a leading zero.
fn address_spec(input: &[u8]) -> Option<(&[u8], u8, bool)> {
    let body = input.strip_suffix(b"*").unwrap_or(input);
    let (call, ssid) = match body {
        [call @ .., b'-', digit @ b'0'..=b'9'] => (call, *digit - b'0'),
        [call @ .., b'-', b'0', digit @ b'0'..=b'9'] => (call, *digit - b'0'),
        [call @ .., b'-', b'1', digit @ b'0'..=b'5'] => (call, 10 + (*digit - b'0')),
        _ => (body, 0),
    };
    if !(1..=6).contains(&call.len()) {
        return None;
    }
    for &byte in call {
        if !matches!(byte, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9') {
            return None;
        }
    }
    Some((call, ssid, body.len() != input.len()))
}

/// Exact acceptance and decoding for all byte strings through length 11.
#[crux::test]
fn verify_ax25_address_text_grammar() {
    let raw: [u8; 11] = Symbolic::symbolic("text");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= raw.len());
    let input = &raw[..len];
    match (address_spec(input), Address::from_text(input)) {
        (None, None) => {}
        (Some((call, ssid, repeated)), Some(addr)) => {
            crucible_assert!(addr.ssid == ssid);
            crucible_assert!(addr.repeated == repeated);
            crucible_assert!(addr.call().len() == call.len());
            for (i, &byte) in call.iter().enumerate() {
                let upper = if byte >= b'a' { byte - 32 } else { byte };
                crucible_assert!(addr.call()[i] == upper);
            }
        }
        _ => crucible_assert!(false, "address acceptance disagrees with grammar"),
    }
}

/// Every accepted wire address must expose the same canonical callsign
/// as text parsing, preserving digits and folding ASCII letters to uppercase.
#[crux::test]
fn verify_ax25_wire_callsign_normalization() {
    let raw: [u8; 7] = Symbolic::symbolic("field");
    if let Some((addr, _)) = Address::from_field(&raw) {
        let call = addr.call();
        let mut len = 0;
        for &encoded in &raw[..6] {
            let byte = encoded >> 1;
            if byte == b' ' {
                break;
            }
            let expected = match byte {
                b'a'..=b'z' => byte - b'a' + b'A',
                _ => byte,
            };
            crucible_assert!(len < call.len());
            crucible_assert!(call[len] == expected);
            len += 1;
        }
        crucible_assert!(call.len() == len);
    }
}

/// Every address constructible from a wire field, including subsequent edits
/// to both public fields, must emit its callsign and canonical low-nibble SSID.
#[crux::test]
fn verify_ax25_emit_contract() {
    let field: [u8; 7] = Symbolic::symbolic("field");
    if let Some((mut addr, _)) = Address::from_field(&field) {
        addr.ssid = Symbolic::symbolic("ssid");
        addr.repeated = Symbolic::symbolic("repeated");

        let mut expected = [0u8; 9];
        let mut len = addr.call().len();
        expected[..len].copy_from_slice(addr.call());
        let ssid = addr.ssid & 15;
        if ssid != 0 {
            expected[len] = b'-';
            len += 1;
            if ssid >= 10 {
                expected[len] = b'1';
                len += 1;
            }
            expected[len] = b'0' + ssid % 10;
            len += 1;
        }

        let mut written = 0;
        addr.emit(&mut |byte| {
            crucible_assert!(written < len);
            crucible_assert!(byte == expected[written]);
            written += 1;
        });
        crucible_assert!(written == len);
    }
}
