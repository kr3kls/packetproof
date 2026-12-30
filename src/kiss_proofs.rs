use crate::kiss;
use crucible::{crucible_assert, crucible_assume, Symbolic};

/// Panic-freedom and bounds safety on arbitrary over-the-air / serial byte streams.
#[crux::test]
fn verify_kiss_decoder_no_panic() {
    const N: usize = 8;
    const STREAM_LEN: usize = 12;

    let bytes: [u8; STREAM_LEN] = Symbolic::symbolic("bytes");
    let mut dec = kiss::Decoder::<N>::new();

    for &b in &bytes {
        if let Some(r) = dec.push(b) {
            crucible_assert!(r.data.len() < N);
            crucible_assert!(r.port <= 15);
            crucible_assert!(r.command <= 15);
        }
    }
}

/// Functional correctness: encode -> decode round-trip for any port and frame up to N-1 bytes.
#[crux::test]
fn verify_kiss_roundtrip() {
    const N: usize = 8;
    const MAX_PAYLOAD: usize = N - 1;

    let port: u8 = Symbolic::symbolic("port");
    let raw: [u8; MAX_PAYLOAD] = Symbolic::symbolic("raw");
    let len: usize = Symbolic::symbolic("len");
    crucible_assume!(len <= MAX_PAYLOAD);

    let frame = &raw[..len];
    let mut dec = kiss::Decoder::<N>::new();

    let mut got_frame = false;
    let mut out_port = 0u8;
    let mut out_cmd = 0u8;
    let mut out_len = 0usize;
    let mut out_data = [0u8; MAX_PAYLOAD];

    kiss::encode(port, frame, |b| {
        if let Some(r) = dec.push(b) {
            crucible_assert!(!got_frame, "encode must emit exactly one KISS frame");
            got_frame = true;
            out_port = r.port;
            out_cmd = r.command;
            out_len = r.data.len();
            out_data[..out_len].copy_from_slice(r.data);
        }
    });

    crucible_assert!(got_frame, "decoder must emit a frame after encode finishes");
    crucible_assert!(out_port == (port & 0x0F));
    crucible_assert!(out_cmd == 0);
    crucible_assert!(out_len == len);
    for i in 0..len {
        crucible_assert!(out_data[i] == frame[i]);
    }
}

/// Half-duplex TX safety invariant: when `busy == true`, `may_send` must never return true.
#[crux::test]
fn verify_access_never_transmits_when_busy() {
    let params = kiss::Params {
        tx_delay: Symbolic::symbolic("tx_delay"),
        persistence: Symbolic::symbolic("persistence"),
        slot_time: Symbolic::symbolic("slot_time"),
        tx_tail: Symbolic::symbolic("tx_tail"),
        full_duplex: Symbolic::symbolic("full_duplex"),
    };

    let mut access = kiss::Access::default();
    let t1: u32 = Symbolic::symbolic("t1");
    let busy1: bool = Symbolic::symbolic("busy1");
    let rand1: u8 = Symbolic::symbolic("rand1");
    let _ = access.may_send(&params, t1, busy1, rand1);

    let t2: u32 = Symbolic::symbolic("t2");
    let rand2: u8 = Symbolic::symbolic("rand2");
    let allowed = access.may_send(&params, t2, true, rand2);
    crucible_assert!(
        !allowed,
        "half-duplex radio must never transmit on a busy channel"
    );
}

/// Arithmetic safety of `Params::flags(baud)` across standard packet baud rates.
#[crux::test]
fn verify_params_flags_bounds() {
    let params = kiss::Params {
        tx_delay: Symbolic::symbolic("tx_delay"),
        persistence: Symbolic::symbolic("persistence"),
        slot_time: Symbolic::symbolic("slot_time"),
        tx_tail: Symbolic::symbolic("tx_tail"),
        full_duplex: Symbolic::symbolic("full_duplex"),
    };

    for baud in [300u32, 1200, 2400, 4800, 9600, 19_200] {
        let (preamble, postamble) = params.flags(baud);
        crucible_assert!(preamble >= 1);
        crucible_assert!(postamble >= 1);

        // Verify the `as u16` cast never silently truncates for any tx_delay / tx_tail (0..=255)
        let expected_pre = ((params.tx_delay as u32 * baud).div_ceil(800)).max(1);
        let expected_post = ((params.tx_tail as u32 * baud).div_ceil(800)).max(1);
        crucible_assert!(preamble as u32 == expected_pre);
        crucible_assert!(postamble as u32 == expected_post);
    }
}
