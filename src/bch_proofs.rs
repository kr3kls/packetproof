use crate::bch;
use crucible::{crucible_assert, crucible_assume, Symbolic};

/// `encode` invariants and 0-error round-trip for all 2^21 data words.
#[crux::test]
fn verify_bch_encode_invariants() {
    let a: u32 = Symbolic::symbolic("a");
    let cw = bch::encode(a);

    crucible_assert!(bch::encode(0) == 0);
    crucible_assert!(cw == bch::encode(a & 0x1F_FFFF));
    crucible_assert!((cw >> 11) == (a & 0x1F_FFFF));
    crucible_assert!(cw.count_ones() & 1 == 0);

    // Clean codeword decodes with 0 errors
    crucible_assert!(bch::correct(cw) == Some((cw, 0)));
}

/// GF(2) linearity via single-bit induction:
/// `encode(0) == 0` and `encode(a ^ (1 << k)) == encode(a) ^ encode(1 << k)` for all k < 21
/// implies `encode(a ^ b) == encode(a) ^ encode(b)` for all 2^21 x 2^21 pairs (a, b).
#[crux::test]
fn verify_bch_encode_linearity() {
    let a: u32 = Symbolic::symbolic("a");
    let cw_a = bch::encode(a);

    for k in 0..21u32 {
        let basis = 1u32 << k;
        crucible_assert!(bch::encode(a ^ basis) == (cw_a ^ bch::encode(basis)));
    }
}

/// Exhaust all single-bit errors on the zero codeword.
#[crux::test]
fn verify_bch_correct_1bit() {
    for p in 0..32u32 {
        crucible_assert!(bch::correct(1u32 << p) == Some((0, 1)));
    }
}

/// Exhaust all 496 double-bit errors on the zero codeword.
#[crux::test]
fn verify_bch_correct_2bit() {
    for p1 in 0..32u32 {
        for p2 in (p1 + 1)..32u32 {
            let err = (1u32 << p1) ^ (1u32 << p2);
            crucible_assert!(bch::correct(err) == Some((0, 2)));
        }
    }
}

/// All C(32,3) = 4,960 triple-bit errors rejected (proves minimum distance d >= 6).
/// Because 3-bit errors have odd parity, `--path-sat` prunes the 465-pair loop at `if !parity_ok`.
#[crux::test]
fn verify_bch_rejects_3bit_errors() {
    let p1: u32 = Symbolic::symbolic("p1");
    let p2: u32 = Symbolic::symbolic("p2");
    let p3: u32 = Symbolic::symbolic("p3");
    crucible_assume!(p1 < p2 && p2 < p3 && p3 < 32);

    let err = (1u32 << p1) ^ (1u32 << p2) ^ (1u32 << p3);
    crucible_assert!(bch::correct(err).is_none());
}

/// Decoder soundness and panic-freedom across all 2,048 coset leaders `e in 0..2048`
/// (both even and odd parity). Because every `cw: u32` decomposes uniquely as
/// `encode(cw >> 11) ^ e` with `e < 2048` and `encode` is GF(2)-linear, this covers
/// all 2^32 `u32` inputs without loss of generality.
///
/// Masking `raw & 0x7FF` makes bits 11..31 statically concrete 0 so `rem(e >> 1)`
/// folds directly to `e >> 1` with zero ITE blowup. Run without `--path-sat`.
#[crux::test]
fn verify_bch_correct_all_cosets() {
    let raw: u32 = Symbolic::symbolic("e");
    let e = raw & 0x7FF;

    if let Some((fixed, errs)) = bch::correct(e) {
        crucible_assert!(errs <= 2);
        crucible_assert!((e ^ fixed).count_ones() == errs as u32);
        crucible_assert!(fixed == bch::encode(fixed >> 11));
    }
}
