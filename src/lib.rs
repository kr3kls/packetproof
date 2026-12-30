#![allow(dead_code)]

#[cfg(crux)]
extern crate crucible;

#[path = "../../ferrite/digimodes/uaprs/src/kiss.rs"]
mod kiss;

#[cfg(crux)]
mod kiss_proofs;

#[path = "../../ferrite/digimodes/uaprs/src/ax25.rs"]
mod ax25;

#[cfg(crux)]
mod ax25_proofs;

#[path = "../../ferrite/digimodes/uafsk/src/hdlc.rs"]
mod hdlc;

#[cfg(crux)]
mod hdlc_proofs;

#[path = "../../ferrite/digimodes/upocsag/src/bch.rs"]
mod bch;

#[cfg(crux)]
mod bch_proofs;

#[path = "../../ferrite/digimodes/ufx25/src/gf.rs"]
mod gf;

#[cfg(crux)]
mod gf_proofs;

#[path = "../../ferrite/digimodes/ufx25/src/rs.rs"]
mod rs;

#[cfg(any(crux, test))]
mod rs_proofs;

#[path = "../../ferrite/digimodes/uaprs/src/parse.rs"]
mod parse;

#[cfg(crux)]
mod uaprs_proofs;
