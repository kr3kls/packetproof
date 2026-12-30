use crate::parse::{self, Error, Format, MessageKind, Packet, Timestamp};
use crucible::{crucible_assert, crucible_assume, Symbolic};

fn is_valid_table(t: u8) -> bool {
    matches!(t, b'/' | b'\\' | b'A'..=b'Z' | b'0'..=b'9')
}

fn is_valid_code(c: u8) -> bool {
    (b'!'..=b'~').contains(&c)
}

fn assert_timestamp_valid(ts: Timestamp) {
    match ts {
        Timestamp::DayHourMin { day, hour, min, .. } => {
            crucible_assert!(day <= 31 && hour < 24 && min < 60);
        }
        Timestamp::HourMinSec { hour, min, sec } => {
            crucible_assert!(hour < 24 && min < 60 && sec < 60);
        }
        Timestamp::MonthDayHourMin { .. } => {}
    }
}

/// Empty/short inputs, trailing CR/LF stripping, and `!` fallback scan.
#[crux::test]
fn verify_uaprs_framing_and_short() {
    crucible_assert!(parse::parse(b"APRS", b"") == Err(Error::Short));

    // Trailing CR/LF stripping on a 4-byte symbolic buffer (bounded to <= 4 iterations)
    let mut short = [0u8; 4];
    for b in &mut short {
        *b = Symbolic::symbolic("s");
    }
    let _ = parse::parse(b"APRS", &short);

    // Fallback `!` scan inside an unknown type byte (with concrete valid uncompressed pos)
    let mut fb = *b"X!4903.50N/07201.75W-";
    fb[0] = Symbolic::symbolic("pfx");
    crucible_assume!(!matches!(
        fb[0],
        b'!' | b'='
            | b'/'
            | b'@'
            | b'`'
            | b'\''
            | 0x1C
            | 0x1D
            | b':'
            | b';'
            | b')'
            | b'>'
            | b'_'
            | b'<'
            | b'T'
            | b'}'
            | b'$'
    ));
    match parse::parse(b"APRS", &fb) {
        Ok(Packet::Position { pos, messaging, .. }) => {
            crucible_assert!(!messaging);
            crucible_assert!(pos.format == Format::Uncompressed);
        }
        _ => crucible_assert!(false),
    }
}

/// Uncompressed position reports (`!`, `=`) and timestamped headers (`/`, `@`).
#[crux::test]
fn verify_uaprs_uncompressed_pos() {
    // 20-byte uncompressed report (no tail): fully symbolic position + symbol bytes.
    let mut buf = [0u8; 20];
    let msg: bool = Symbolic::symbolic("msg");
    buf[0] = if msg { b'=' } else { b'!' };
    for b in &mut buf[1..] {
        *b = Symbolic::symbolic("b");
    }
    crucible_assume!(buf[1].is_ascii_digit() || buf[1] == b' ');
    crucible_assume!(buf[19] != b'\r' && buf[19] != b'\n');

    if let Ok(Packet::Position {
        pos,
        messaging,
        timestamp,
        mic_e,
        ..
    }) = parse::parse(b"APRS", &buf)
    {
        crucible_assert!(pos.format == Format::Uncompressed);
        crucible_assert!(messaging == msg);
        crucible_assert!(timestamp.is_none() && mic_e.is_none());
        crucible_assert!(pos.lat.abs() <= 90_000_000 && pos.lon.abs() <= 180_000_000);
        crucible_assert!(pos.ambiguity <= 4);
        crucible_assert!(is_valid_table(pos.table) && is_valid_code(pos.code));
    }

    // 27-byte timestamped report: fully symbolic 7-byte timestamp + concrete valid position.
    let mut tbuf = *b"/000000z4903.50N/07201.75W-";
    let tmsg: bool = Symbolic::symbolic("tmsg");
    tbuf[0] = if tmsg { b'@' } else { b'/' };
    for b in &mut tbuf[1..8] {
        *b = Symbolic::symbolic("ts");
    }

    if let Ok(Packet::Position {
        messaging,
        timestamp,
        ..
    }) = parse::parse(b"APRS", &tbuf)
    {
        crucible_assert!(messaging == tmsg);
        assert_timestamp_valid(timestamp.unwrap());
    }
}

/// Position tail: `extensions` (`CSE/SPD`, `PHG`, `PHGR`, `RNG`), `/A=`, `!DAO!`, and `Comment` cuts/trimming.
#[crux::test]
fn uaprs_verify_tail_extensions_comment() {
    let mut buf = *b"!4903.50N/07201.75W-          ";
    for b in &mut buf[20..30] {
        *b = Symbolic::symbolic("t");
    }
    crucible_assume!(buf[29] != b'\r' && buf[29] != b'\n');

    match parse::parse(b"APRS", &buf) {
        Ok(Packet::Position { pos, comment, .. }) => {
            crucible_assert!(pos.lat.abs() <= 90_000_000 && pos.lon.abs() <= 180_000_000);
            if let Some(c) = pos.course {
                crucible_assert!((1..=360).contains(&c));
            }
            crucible_assert!(comment.len() <= comment.raw().len());
            crucible_assert!(comment.is_empty() == (comment.len() == 0));
        }
        _ => crucible_assert!(false),
    }
}

/// Compressed position: symbolic symbol/overlay validation, base-91 rejection, and concrete csT/`pow_q16` extremes.
#[crux::test]
fn verify_uaprs_compressed_and_cst() {
    // Symbolic table (`a..=j` overlay mapping) and symbol code; concrete valid base-91 coords avoid 64-bit sdiv.
    let mut sym_pkt = *b"!/5L!!5L!!-   ";
    sym_pkt[1] = Symbolic::symbolic("tbl");
    sym_pkt[10] = Symbolic::symbolic("code");
    crucible_assume!(!sym_pkt[1].is_ascii_digit() && sym_pkt[1] != b' ');

    if let Ok(Packet::Position { pos, .. }) = parse::parse(b"APRS", &sym_pkt) {
        crucible_assert!(pos.format == Format::Compressed);
        crucible_assert!(is_valid_table(pos.table) && is_valid_code(pos.code));
        crucible_assert!(
            pos.course.is_none()
                && pos.speed.is_none()
                && pos.altitude.is_none()
                && pos.range.is_none()
        );
    }

    // Out-of-range base-91 byte must return Error::Position
    let bad: u8 = Symbolic::symbolic("bad_b91");
    crucible_assume!(bad < 33 || bad > 123);
    let mut bad_pkt = *b"!/5L!!5L!!-   ";
    bad_pkt[2] = bad;
    crucible_assert!(parse::parse(b"APRS", &bad_pkt) == Err(Error::Position));

    // Concrete coordinate corners: `!!!!` (+90, -180) accepted; `{{{{` (-90.02, +180.04) rejected
    match parse::parse(b"APRS", b"!/!!!!!!!!-   ") {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.lat == 90_000_000 && pos.lon == -180_000_000);
        }
        _ => crucible_assert!(false),
    }
    crucible_assert!(parse::parse(b"APRS", b"!/{{{{{{{{-   ") == Err(Error::Position));

    // Concrete `pow_q16` csT boundaries: min speed, max course/speed, max range, max GGA altitude
    let mut pkt = *b"!/5L!!5L!!-   ";
    pkt[11] = 33;
    pkt[12] = 33;
    pkt[13] = 33;
    match parse::parse(b"APRS", &pkt) {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.course.is_none() && pos.speed == Some(0));
        }
        _ => crucible_assert!(false),
    }

    pkt[11] = 33 + 89;
    pkt[12] = 33 + 90;
    pkt[13] = 33;
    match parse::parse(b"APRS", &pkt) {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.course == Some(356) && pos.speed == Some(1018));
        }
        _ => crucible_assert!(false),
    }

    pkt[11] = 33 + 90;
    pkt[12] = 33 + 90;
    pkt[13] = 33;
    match parse::parse(b"APRS", &pkt) {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.range == Some(2038));
        }
        _ => crucible_assert!(false),
    }

    pkt[11] = 33 + 90;
    pkt[12] = 33 + 90;
    pkt[13] = 33 + 0x10;
    match parse::parse(b"APRS", &pkt) {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.altitude.is_some() && pos.altitude.unwrap() > 15_000_000);
        }
        _ => crucible_assert!(false),
    }
}

/// Mic-E destination decoding & invariants (3 symbolic dest bytes covering all
/// character classes, std/custom conflict, `i >= 3` rejection, N/S, W/E, and blanking).
#[crux::test]
fn verify_uaprs_mic_e_dest() {
    let mut dest = *b"T2SP0W";
    dest[0] = Symbolic::symbolic("d0");
    dest[3] = Symbolic::symbolic("d3");
    dest[5] = Symbolic::symbolic("d5");
    let buf = *b"`(2!l!!>/";

    if let Ok(Packet::Position {
        pos,
        messaging,
        mic_e,
        ..
    }) = parse::parse(&dest, &buf)
    {
        crucible_assert!(pos.format == Format::MicE && messaging);
        crucible_assert!(pos.lat.abs() <= 90_000_000 && pos.lon.abs() <= 180_000_000);
        crucible_assert!(pos.ambiguity <= 4);
        crucible_assert!(is_valid_table(pos.table) && is_valid_code(pos.code));
        let st = mic_e.unwrap();
        crucible_assert!(st.bits < 8);
    }
}

/// `mic_e_device` index bounds, `mic_e_name` boundaries, and Mic-E altitude extremes.
#[crux::test]
fn verify_uaprs_mic_e_device_and_alt() {
    // 2-byte comment avoids triggering the 2-byte suffix `find` scan twice on 3-byte inputs;
    // still exercises `>` / `]` legacy 1-byte codes and fallback paths.
    let mut cmt = [0u8; 2];
    for b in &mut cmt {
        *b = Symbolic::symbolic("c");
    }
    let (stripped, dev) = parse::mic_e_device(&cmt);
    crucible_assert!(stripped.len() <= cmt.len());
    if let Some(i) = dev {
        crucible_assert!(i < 32);
    }

    crucible_assert!(parse::mic_e_name(0).is_some());
    crucible_assert!(parse::mic_e_name(31).is_some());
    crucible_assert!(parse::mic_e_name(32).is_none());

    match parse::parse(b"T2SP0W", b"`(2!l!!>/!!!}") {
        Ok(Packet::Position { pos, .. }) => crucible_assert!(pos.altitude == Some(-32_808)),
        _ => crucible_assert!(false),
    }
    match parse::parse(b"T2SP0W", b"`(2!l!!>/{{{}") {
        Ok(Packet::Position { pos, .. }) => crucible_assert!(pos.altitude.unwrap() > 2_400_000),
        _ => crucible_assert!(false),
    }
}

/// Messages (`:`), status (`>`), capabilities (`<`), telemetry (`T#`), and third-party (`}`).
#[crux::test]
fn verify_uaprs_message_and_control() {
    // Message with concrete length 20 (non-CRLF tail)
    let mut mbuf = [0u8; 20];
    mbuf[0] = b':';
    for b in &mut mbuf[1..] {
        *b = Symbolic::symbolic("m");
    }
    crucible_assume!(mbuf[19] != b'\r' && mbuf[19] != b'\n');

    if let Ok(Packet::Message(m)) = parse::parse(b"APRS", &mbuf) {
        crucible_assert!(!m.addressee.is_empty() && m.addressee.len() <= 9);
        crucible_assert!(*m.addressee.last().unwrap() != b' ');
        if matches!(m.kind, MessageKind::Ack | MessageKind::Rej) {
            crucible_assert!(m.text.is_empty());
            let id = m.id.unwrap();
            crucible_assert!(!id.is_empty() && id.len() <= 5);
        }
    }

    // Status (`>`) with symbolic timestamp prefix
    let mut sbuf = [0u8; 10];
    sbuf[0] = b'>';
    for b in &mut sbuf[1..] {
        *b = Symbolic::symbolic("s");
    }
    crucible_assume!(sbuf[9] != b'\r' && sbuf[9] != b'\n');
    if let Ok(Packet::Status { timestamp, .. }) = parse::parse(b"APRS", &sbuf) {
        if let Some(ts) = timestamp {
            assert_timestamp_valid(ts);
        }
    }

    // Capabilities (`<`), Telemetry (`T#`), ThirdParty (`}`) on concrete length 12
    let mut cbuf = [0u8; 12];
    let sel: u8 = Symbolic::symbolic("csel");
    crucible_assume!(sel < 3);
    cbuf[0] = match sel {
        0 => b'<',
        1 => b'T',
        _ => b'}',
    };
    for b in &mut cbuf[1..] {
        *b = Symbolic::symbolic("c");
    }
    crucible_assume!(cbuf[11] != b'\r' && cbuf[11] != b'\n');
    let _ = parse::parse(b"APRS", &cbuf);
}

/// Objects (`;`) and items (`)`): symbolic names, flags, and timestamps with concrete valid position.
#[crux::test]
fn verify_uaprs_object_and_item() {
    // Object: `;` + 9-byte symbolic name + symbolic flag + 7-byte symbolic ts + concrete valid pos
    let mut obuf = *b";         *000000z4903.50N/07201.75W-";
    for b in &mut obuf[1..18] {
        *b = Symbolic::symbolic("o");
    }
    if let Ok(Packet::Object {
        name,
        timestamp,
        pos,
        ..
    }) = parse::parse(b"APRS", &obuf)
    {
        crucible_assert!(name.len() <= 9);
        assert_timestamp_valid(timestamp);
        crucible_assert!(pos.lat.abs() <= 90_000_000 && pos.lon.abs() <= 180_000_000);
    }

    // Item: concrete name lengths 3..=9 with symbolic name bytes and live/killed flag
    let pos_bytes = b"4903.50N/07201.75W-";
    for name_len in 3..=9usize {
        let mut ibuf = [0u8; 30];
        ibuf[0] = b')';
        for i in 0..name_len {
            let c: u8 = Symbolic::symbolic("in");
            crucible_assume!(c != b'!' && c != b'_');
            ibuf[1 + i] = c;
        }
        let live_flag: bool = Symbolic::symbolic("live");
        ibuf[1 + name_len] = if live_flag { b'!' } else { b'_' };
        ibuf[2 + name_len..2 + name_len + 19].copy_from_slice(pos_bytes);

        match parse::parse(b"APRS", &ibuf[..2 + name_len + 19]) {
            Ok(Packet::Item { name, live, .. }) => {
                crucible_assert!(name.len() == name_len && live == live_flag);
            }
            _ => crucible_assert!(false),
        }
    }

    // Short item name (< 3 chars) must be rejected
    crucible_assert!(parse::parse(b"APRS", b")AB!4903.50N/07201.75W-") == Err(Error::Object));
}

/// Positionless weather (`_`), Ultimeter (`$ULTW`), and NMEA (`$GP`/`$GN` + `dest_symbol`).
#[crux::test]
fn uaprs_verify_weather_ultimeter_and_nmea() {
    // Positionless weather: `_` + 8-byte ts + 6-byte weather tail (bounds `weather_fields` loop)
    let mut wbuf = [0u8; 15];
    wbuf[0] = b'_';
    for b in &mut wbuf[1..] {
        *b = Symbolic::symbolic("w");
    }
    crucible_assume!(wbuf[14] != b'\r' && wbuf[14] != b'\n');
    if let Ok(Packet::Weather { weather, .. }) = parse::parse(b"APRS", &wbuf) {
        if let Some(h) = weather.humidity {
            crucible_assert!(h <= 100);
        }
    }

    // Ultimeter: concrete f(0)/f(12) avoid 64-bit `/ 10_000_000`; dir/temp/pressure/humidity/rain stay symbolic
    let mut ubuf = *b"$ULTW000A00000000000000000000000000000000000000000000000A";
    for idx in [1, 2, 4, 8, 11] {
        let off = 5 + 4 * idx;
        for b in &mut ubuf[off..off + 4] {
            *b = Symbolic::symbolic("u");
        }
    }
    if let Ok(Packet::Weather { weather, .. }) = parse::parse(b"APRS", &ubuf) {
        if let Some(d) = weather.wind_dir {
            crucible_assert!(d < 360);
        }
        if let Some(h) = weather.humidity {
            crucible_assert!(h <= 100);
        }
    }
    // Concrete extreme wind speeds for `mph` (0, max i16, negative i16, absent)
    crucible_assert!(parse::parse(
        b"APRS",
        b"$ULTW7FFF----02BC----2710------------01F4------------0000"
    )
    .is_ok());
    crucible_assert!(parse::parse(
        b"APRS",
        b"$ULTWFFFF----FFCE----2710------------01F4------------8000"
    )
    .is_ok());

    // NMEA: symbolic uppercase/digit destination (`dest_symbol`) + concrete valid `$GPRMC`
    let mut dest = [0u8; 6];
    for b in &mut dest {
        let c: u8 = Symbolic::symbolic("nd");
        crucible_assume!(c.is_ascii_uppercase() || c.is_ascii_digit());
        *b = c;
    }
    match parse::parse(&dest, b"$GPRMC,0,A,4807.038,N,01131.000,E,022.4,0") {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.format == Format::Nmea);
            crucible_assert!(pos.lat.abs() <= 90_000_000 && pos.lon.abs() <= 180_000_000);
            crucible_assert!(pos.course == Some(360));
            crucible_assert!(is_valid_table(pos.table) && is_valid_code(pos.code));
        }
        _ => crucible_assert!(false),
    }

    // NMEA rejection paths: invalid fix (`V`), GGA quality 0, GLL `V`, bad checksum
    crucible_assert!(
        parse::parse(b"GPS", b"$GPRMC,0,V,4807.038,N,01131.000,E,0,0") == Err(Error::Nmea)
    );
    crucible_assert!(
        parse::parse(b"GPS", b"$GPGGA,0,4807.038,N,01131.000,E,0,08,0.9,545.4,M")
            == Err(Error::Nmea)
    );
    crucible_assert!(
        parse::parse(b"GPS", b"$GPGLL,4807.038,N,01131.000,E,0,V") == Err(Error::Nmea)
    );
    crucible_assert!(
        parse::parse(b"GPS", b"$GPRMC,0,A,4807.038,N,01131.000,E,0,0*FF") == Err(Error::Nmea)
    );
}

// =========================================================================
// Decoder contracts

/// Arbitrary uncompressed position fields followed by a DAO extension.
#[crux::test]
fn verify_uaprs_dao_bounds() {
    let mut buf: [u8; 25] = Symbolic::symbolic("position");
    buf[0] = b'!';
    crucible_assume!(buf[1].is_ascii_digit());
    buf[20] = b'!';
    buf[24] = b'!';
    if let Ok(Packet::Position { pos, .. }) = parse::parse(b"APRS", &buf) {
        crucible_assert!((-90_000_000..=90_000_000).contains(&pos.lat));
        crucible_assert!((-180_000_000..=180_000_000).contains(&pos.lon));
    }
}

/// All message bodies through 9 bytes, including acknowledgments and reply tags.
#[crux::test]
fn verify_uaprs_message_id_invariants() {
    let mut buf: [u8; 20] = Symbolic::symbolic("message");
    buf[0] = b':';
    buf[10] = b':';
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len >= 11 && len <= buf.len());
    if let Ok(Packet::Message(m)) = parse::parse(b"APRS", &buf[..len]) {
        if let Some(id) = m.id {
            crucible_assert!(!id.is_empty() && id.len() <= 5);
        }
    }
}

/// Both Mic-E identifiers, symbolic standard-message latitude and payload.
#[crux::test]
fn verify_uaprs_mic_e_speed_bound() {
    let dest: [u8; 6] = Symbolic::symbolic("destination");
    // Vary all six latitude digits within the same flag pattern.
    for (i, &byte) in dest.iter().enumerate() {
        let base = if i == 1 || i == 4 { b'0' } else { b'P' };
        crucible_assume!(byte >= base && byte <= base + 9);
    }
    let mut buf: [u8; 9] = Symbolic::symbolic("mic_e");
    buf[0] = if bool::symbolic("current") {
        b'`'
    } else {
        b'\''
    };
    if let Ok(Packet::Position { pos, .. }) = parse::parse(&dest, &buf) {
        if let Some(speed) = pos.speed {
            crucible_assert!(speed < 800);
        }
    }
}

/// GP/GN RMC sentences with arbitrary coordinate digits, hemispheres,
/// and zero or one checksum byte after the delimiter.
#[crux::test]
fn verify_uaprs_nmea_truncated_checksum() {
    let mut buf = *b"$GPRMC,0,A,4807.0,N,01131.0,E,0,0*0";
    buf[2] = if bool::symbolic("gps") { b'P' } else { b'N' };
    for byte in &mut buf[11..29] {
        if byte.is_ascii_digit() {
            *byte = Symbolic::symbolic("digit");
            crucible_assume!(byte.is_ascii_digit());
        }
    }
    buf[18] = if bool::symbolic("south") { b'S' } else { b'N' };
    buf[28] = if bool::symbolic("west") { b'W' } else { b'E' };
    buf[34] = Symbolic::symbolic("checksum");
    let extra = bool::symbolic("one_byte") as usize;
    crucible_assert!(parse::parse(b"GPS", &buf[..34 + extra]) == Err(Error::Nmea));
}

/// A decoder rejecting every message would satisfy a success-only ID bound.
/// Require acceptance and exact field recovery across both control kinds.
#[crux::test]
fn verify_uaprs_ack_and_rej_grammar() {
    let mut buf: [u8; 19] = Symbolic::symbolic("control");
    buf[0] = b':';
    buf[10] = b':';
    crucible_assume!(buf[9] != b' ');
    let ack = bool::symbolic("ack");
    if ack {
        buf[11..14].copy_from_slice(b"ack");
    } else {
        buf[11..14].copy_from_slice(b"rej");
    }
    let len: usize = Symbolic::symbolic("id_len");
    crucible_assume!(len >= 1 && len <= 5);
    for byte in &buf[14..14 + len] {
        crucible_assume!(byte.is_ascii_alphanumeric());
    }
    match parse::parse(b"APRS", &buf[..14 + len]) {
        Ok(Packet::Message(m)) => {
            let kind = if ack {
                MessageKind::Ack
            } else {
                MessageKind::Rej
            };
            crucible_assert!(m.kind == kind);
            crucible_assert!(m.addressee == &buf[1..10]);
            crucible_assert!(m.id == Some(&buf[14..14 + len]));
            crucible_assert!(m.text.is_empty() && m.reply_ack.is_none());
        }
        _ => crucible_assert!(false, "valid control message rejected"),
    }
}

/// All valid base-91 csT triples at a fixed valid compressed position.
/// Check dispatch, mutual exclusion and bounds independently of pow_q16.
#[crux::test]
fn verify_uaprs_compressed_extension_contract() {
    let mut packet = *b"!/5L!!5L!!-!!!";
    let triple: [u8; 3] = Symbolic::symbolic("csT");
    for &byte in &triple {
        crucible_assume!((33..=123).contains(&byte));
    }
    packet[11..].copy_from_slice(&triple);
    let c = triple[0] - 33;
    let altitude = ((triple[2] - 33) >> 3) & 3 == 2;
    match parse::parse(b"APRS", &packet) {
        Ok(Packet::Position { pos, .. }) => {
            crucible_assert!(pos.altitude.is_some() == altitude);
            crucible_assert!(pos.range.is_some() == (!altitude && c == 90));
            crucible_assert!(pos.speed.is_some() == (!altitude && c < 90));
            if !altitude && c > 0 && c < 90 {
                crucible_assert!(pos.course == Some(4 * c as u16));
            } else {
                crucible_assert!(pos.course.is_none());
            }
            if let Some(speed) = pos.speed {
                crucible_assert!(speed <= 1018);
            }
            if let Some(range) = pos.range {
                crucible_assert!((2..=2038).contains(&range));
            }
        }
        _ => crucible_assert!(false, "valid compressed position rejected"),
    }
}
