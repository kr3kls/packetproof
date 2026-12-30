use crate::rs::{Rs, Uncorrectable};
#[cfg(crux)]
use crucible::{crucible_assert, Symbolic};
#[cfg(not(crux))]
use std::assert as crucible_assert;

// Native enumeration exhausts the GF(256) unit vectors at each shortened
// layout. The encoder recurrence and syndrome evaluation are linear over
// GF(256), so zero syndromes extend to linear combinations by inspection
// of rs.rs and the separate GF proofs. Crux quantifies over stale check
// bytes at the two endpoint vectors, reusing the clean reference for decode.
fn shortened(k: usize, r: usize) {
    let rs = Rs::new(r);
    crucible_assert!(rs.check() == r);
    // Native enumeration covers every basis index. Limit MIR heap use
    // to the two ends of the data region per rate in the symbolic run.
    #[cfg(crux)]
    let indices = [0, k - 1];
    #[cfg(not(crux))]
    let indices = 0..k;
    for i in indices {
        let mut storage = [0u8; 128];
        let block = &mut storage[..k + r];
        block[i] = 1;
        let mut data = [0u8; 64];
        data[i] = 1;
        // Arbitrary stale check bytes must not affect the codeword.
        #[cfg(crux)]
        {
            let scratch: [u8; 64] = Symbolic::symbolic("scratch");
            block[k..].copy_from_slice(&scratch[..r]);
        }
        rs.encode(block, k);
        #[cfg(crux)]
        {
            let mut reference = [0u8; 128];
            reference[i] = 1;
            rs.encode(&mut reference[..k + r], k);
            crucible_assert!(block[..] == reference[..k + r]);
            block.copy_from_slice(&reference[..k + r]);
        }
        crucible_assert!(block[..k] == data[..k]);
        let mut clean = [0u8; 128];
        clean[..k + r].copy_from_slice(block);
        crucible_assert!(rs.decode(block, k) == Ok(0));
        crucible_assert!(block[..] == clean[..k + r]);
    }
}

#[cfg_attr(crux, crux::test)]
#[cfg_attr(not(crux), test)]
fn verify_rs16_shortened() {
    shortened(32, 16);
}

#[cfg_attr(crux, crux::test)]
#[cfg_attr(not(crux), test)]
fn verify_rs32_shortened() {
    shortened(32, 32);
}

#[cfg_attr(crux, crux::test)]
#[cfg_attr(not(crux), test)]
fn verify_rs64_shortened() {
    shortened(64, 64);
}

/// Vary one magnitude over single bits in Crux and all nonzero bytes natively, spanning
/// both data and check boundaries (`0`, `k-1`, `k`, `n-1`), and sound handling at `t + 1 = 9`.
#[cfg_attr(crux, crux::test)]
#[cfg_attr(not(crux), test)]
fn verify_rs16_error_boundaries() {
    let rs = Rs::new(16);
    let mut block = [0u8; 48];
    for i in 0..32 {
        block[i] = (i as u8).wrapping_mul(29).wrapping_add(5);
    }
    rs.encode(&mut block, 32);
    let clean = block;

    // 8 errors spanning data start/end and check start/end
    #[cfg(crux)]
    let magnitudes = (0..8).map(|bit| 1u8 << bit);
    #[cfg(not(crux))]
    let magnitudes = 1..=u8::MAX;
    for magnitude in magnitudes {
        block = clean;
        let pos8 = [0usize, 1, 15, 31, 32, 33, 40, 47];
        for (idx, &p) in pos8.iter().enumerate() {
            block[p] ^= if idx == 0 { magnitude } else { (idx as u8) + 1 };
        }
        crucible_assert!(rs.decode(&mut block, 32) == Ok(8));
        crucible_assert!(block == clean);

        block = clean;
        // 9 errors (> t): must either reject or land on a valid codeword with <= 8 fixes
        let ninth = magnitude;
        let pos9 = [0usize, 1, 2, 15, 31, 32, 33, 40, 47];
        for (idx, &p) in pos9.iter().enumerate() {
            block[p] ^= if idx == 8 { ninth } else { (idx as u8) + 1 };
        }
        let received = block;
        match rs.decode(&mut block, 32) {
            Err(Uncorrectable) => {}
            Ok(c) => {
                let mut distance = 0;
                for i in 0..block.len() {
                    if block[i] != received[i] {
                        distance += 1;
                    }
                }
                crucible_assert!(distance == c as usize && c <= 8);
                crucible_assert!(rs.decode(&mut block, 32) == Ok(0));
            }
        }
    }
}
