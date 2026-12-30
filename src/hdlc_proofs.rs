use crate::hdlc::{self, Deframer, Framer, MIN_FRAME};
use crucible::{crucible_assert, crucible_assume, Symbolic};

/// Exact address-list acceptance through 11 complete address slots.
#[crux::test]
fn verify_hdlc_ax25_addresses_ok() {
    let raw: [u8; 77] = Symbolic::symbolic("raw");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= raw.len());

    // The first extension bit ends the list. Payload bytes are unconstrained.
    let mut valid = true;
    let mut expected = false;
    for (i, &byte) in raw[..70].iter().enumerate() {
        if i % 7 == 6 {
            if byte & 1 != 0 {
                expected = valid && i >= 13 && i < len;
                break;
            }
        } else {
            let c = byte >> 1;
            valid &= byte & 1 == 0 && (c == b' ' || c.is_ascii_uppercase() || c.is_ascii_digit());
        }
    }
    crucible_assert!(hdlc::ax25_addresses_ok(&raw[..len]) == expected);
}

/// `Deframer::push_soft` panic-freedom on the first 16 arbitrary bits.
/// Using k = 1 exercises `soft()` with symbolic confidences while avoiding
/// Crux-MIR's `MirAggregate` merge bug on symbolic-indexed tuple writes (`self.low[j]`).
#[crux::test]
fn verify_hdlc_deframer_bitstream_no_panic() {
    const BITS: usize = 16;
    let bits: [u8; BITS] = Symbolic::symbolic("bits");
    let confs: [u16; BITS] = Symbolic::symbolic("confs");

    let mut d = Deframer::new();
    d.set_repair(1);

    for i in 0..BITS {
        let bit = bits[i] & 1;
        // Even without flags, 16 bits cannot contain a minimum frame.
        crucible_assert!(d.push_soft(bit, confs[i] as u32).is_none());
    }
    crucible_assert!(d.take_bad().is_none());
}

/// `Framer` -> `Deframer` round-trip with symbolic tail bytes.
#[crux::test]
fn verify_hdlc_framer_deframer_roundtrip() {
    let mut frame = [0x41u8; 15];
    frame[13] = Symbolic::symbolic("b13");
    frame[14] = Symbolic::symbolic("b14");

    let expected_fcs = udsp::crc::crc16_x25(&frame);
    let mut dec = Deframer::new();

    let mut got_frame = false;
    let mut out_fcs = 0u16;
    let mut out_data = [0u8; 15];

    for bit in Framer::new(&frame, 1, 1) {
        crucible_assert!(bit <= 1);
        if let Some((decoded, fcs)) = dec.push_fcs(bit) {
            crucible_assert!(!got_frame, "framer must emit exactly one frame");
            got_frame = true;
            out_fcs = fcs;
            crucible_assert!(decoded.len() == frame.len());
            out_data.copy_from_slice(decoded);
        }
    }

    crucible_assert!(got_frame, "deframer must decode the framed packet");
    crucible_assert!(!dec.repaired());
    crucible_assert!(out_fcs == expected_fcs);
    for i in 0..frame.len() {
        crucible_assert!(out_data[i] == frame[i]);
    }
}

/// Corrupted frame handling (`take_bad` once-only semantics) and HDLC abort (7+ ones).
#[crux::test]
fn verify_hdlc_bad_fcs_and_abort() {
    let mut frame = [0x42u8; 15];
    // Keep stuffing fixed around the corruption, vary the payload and FCS.
    frame[14] = Symbolic::symbolic("tail");
    let mut dec = Deframer::new();

    // Flip one data bit inside the frame (after the 8-bit opening flag) with repair off
    let mut idx = 0usize;
    let mut got_frame = false;
    for bit in Framer::new(&frame, 1, 1) {
        let b = if idx == 12 { bit ^ 1 } else { bit };
        idx += 1;
        if dec.push_fcs(b).is_some() {
            got_frame = true;
        }
    }
    crucible_assert!(
        !got_frame,
        "corrupted frame must be rejected when repair is off"
    );

    // take_bad() returns the 17-byte frame (including FCS) once, then None
    let bad_len = dec.take_bad().map(|b| b.len());
    crucible_assert!(bad_len == Some(MIN_FRAME));
    crucible_assert!(dec.take_bad().is_none());

    // Abort sequence (7 ones) mid-frame must drop the frame cleanly
    let mut dec2 = Deframer::new();
    for bit in Framer::new(&frame, 1, 0).take(40) {
        crucible_assert!(dec2.push_fcs(bit).is_none());
    }
    let extra: u8 = Symbolic::symbolic("extra_ones");
    for _ in 0..7 + extra as usize {
        crucible_assert!(dec2.push_fcs(1).is_none());
    }
    crucible_assert!(dec2.push_fcs(0).is_none());
    crucible_assert!(dec2.take_bad().is_none());
}

/// `Deframer::repair` soundness: a single NRZI tone error (two adjacent flipped data bits)
/// with the lowest confidence is repaired back to the exact original AX.25 frame.
#[crux::test]
fn verify_hdlc_repair_single_symbol() {
    // Valid 15-byte AX.25 UI frame: dest "AAAAAA", src "BBBBBB", control 0x03.
    let mut frame = [0u8; 15];
    frame[0..6].copy_from_slice(&[b'A' << 1; 6]);
    frame[6] = 0x60;
    frame[7..13].copy_from_slice(&[b'B' << 1; 6]);
    frame[13] = 0x61; // last address
    frame[14] = 0x03;

    let low_conf: u16 = Symbolic::symbolic("low_conf");
    let high_conf: u16 = Symbolic::symbolic("high_conf");
    crucible_assume!(low_conf < high_conf && high_conf < u16::MAX);

    let mut dec = Deframer::new();
    dec.set_repair(1);

    // Flip two adjacent data bits (indices 112 and 113 in the payload, i.e., byte 14 bits 0..2).
    // With 1 opening flag (8 bits) and no stuffed zeros before byte 14, those are stream bits 120 and 121.
    let mut stream_idx = 0usize;
    let mut got_frame = false;
    let mut out_data = [0u8; 15];

    for bit in Framer::new(&frame, 1, 1) {
        let corrupted = if stream_idx == 120 || stream_idx == 121 {
            bit ^ 1
        } else {
            bit
        };
        let conf = if stream_idx == 120 {
            low_conf as u32
        } else {
            high_conf as u32
        };
        stream_idx += 1;

        if let Some((decoded, _fcs)) = dec.push_soft(corrupted, conf) {
            got_frame = true;
            crucible_assert!(decoded.len() == frame.len());
            out_data.copy_from_slice(decoded);
        }
    }

    crucible_assert!(got_frame, "single-symbol NRZI flip should be repaired");
    crucible_assert!(dec.repaired());
    for i in 0..frame.len() {
        crucible_assert!(out_data[i] == frame[i]);
    }
}
