<p align="center">
  <img src="./packetproof.svg" width="512" alt="PacketProof — radio tower between Hoare triple conditions P and Q">
</p>

Independent verification harnesses for [Ferrite](https://github.com/FerriteFW/ferrite) using [Crux-MIR](https://github.com/GaloisInc/crucible/tree/master/crux-mir). The harnesses exercise KISS framing, AX.25 and TNC2, HDLC, APRS parsing, BCH coding, Galois field arithmetic, and Reed–Solomon coding.

**Known failures in [Ferrite v0.9.20](https://github.com/FerriteFW/ferrite/tree/v0.9.20):** Crux-MIR found counterexamples in the KISS round-trip check and four uAPRS checks. See [verification results and limits](#security-and-verification-claims) before interpreting the native test results.

## Set up the workspace

From the directory where you want both checkouts:

```bash
git clone https://github.com/FerriteFW/ferrite.git
git -C ferrite checkout --detach a6859551e48272c637498dae2465b8a7daee040f
git clone https://github.com/kr3kls/packetproof.git
cd packetproof
cargo test --locked
```

Place both checkouts under the same parent directory. The crate imports Rust files directly from Ferrite, so each run checks the source in your local checkout.

```text
workspace/
├── ferrite/
│   └── digimodes/
└── packetproof/
```

Run commands from the repository root. The checkout directory can have any name. With Rust and Cargo installed, run the native tests with `cargo test`. The symbolic proofs require Bash and Docker with support for Linux amd64 containers. The runner mounts PacketProof read-write and Ferrite read-only. It uses the following Crux-MIR image:

```text
ghcr.io/galoisinc/crux-mir:0.13@sha256:5644c719a18de094cfb02cd82bbfca3439f4a6d72502e761a241b1013d460696
```

### Local setup and smoke test

1. Install Rust with Cargo, Bash and Docker. Start Docker Desktop or the Docker daemon. From the repository root, check the tools and compile the imported sources.

   ```bash
   rustc --version
   cargo --version
   bash --version
   docker info
   cargo test
   ```

2. Run one decoder harness. Docker pulls the pinned image automatically if needed. This checks that the container can start, read both checkouts, compile the harness and invoke the solver.

   ```bash
   bash run-proofs.sh -t verify_kiss_decoder_no_panic
   ```

   Look for one harness, zero disproved goals, `PASS` and a final `ALL VALID`. That result applies only to the selected decoder check.

3. Run the separate round-trip check. The local run described below found counterexamples, so expect a nonzero exit on the affected source.

   ```bash
   bash run-proofs.sh -t verify_kiss_roundtrip
   ```

### Troubleshooting

- **Missing Rust source file** — Check that `../ferrite/digimodes/uaprs/src/kiss.rs` exists and compare the other paths in [src/lib.rs](src/lib.rs) and the shim with your Ferrite checkout.
- **Docker connection or mount error** — Check that `docker info` succeeds and Docker can access both checkout directories.
- **Image or platform error** — Try `docker pull --platform linux/amd64 ghcr.io/galoisinc/crux-mir:0.13@sha256:5644c719a18de094cfb02cd82bbfca3439f4a6d72502e761a241b1013d460696`. On ARM hosts, check that Linux amd64 emulation is enabled.
- **NO TESTS or no matching group** — Check the function spelling in the proof module and use `-t` for a function name. Positional arguments search the group list.
- **FAIL with counterexamples** — Inspect the assertion locations in the Crux output and rerun the affected filter. A disproved goal means the solver found a violation of the harness contract.
- **OOM/KILL** — Check Docker’s memory limit and rerun one harness at a time.

## Run symbolic proofs

```bash
# Check one round-trip property
bash run-proofs.sh -t verify_kiss_roundtrip

# Run the KISS and HDLC groups
bash run-proofs.sh kiss_proofs hdlc_proofs

# Run the full suite
bash run-proofs.sh
```

Group arguments match substrings of the filters in `PROOF_GROUPS` in [run-proofs.sh](run-proofs.sh). Use `-t` to pass a harness filter directly. Run `bash run-proofs.sh --help` for solver and path satisfiability options.

The summary reports harness counts and proof goals for each filter. A passing run ends with `ALL VALID`. The script exits with a nonzero status if any group fails or matches zero tests.

## Find a harness

[src/lib.rs](src/lib.rs) pairs Ferrite modules with their proof modules in `src/*_proofs.rs`. For example, [the KISS harnesses](src/kiss_proofs.rs) check decoder behavior and frame round trips. The [udsp shim](udsp_shim/src/lib.rs) exposes Ferrite’s CRC implementation to the crate.

## Security and verification claims

### Results for Ferrite v0.9.20

These counterexamples were found in Ferrite source release [v0.9.20](https://github.com/FerriteFW/ferrite/tree/v0.9.20) (commit `a6859551e48272c637498dae2465b8a7daee040f`) using the Crux-MIR image pinned above. Rerun the checks before drawing conclusions about later releases.

All 13 native tests passed with the default features. Cargo includes the Reed–Solomon harnesses in test builds. The other proof modules require Crux.

| Symbolic check | Goals proved | Goals disproved |
| --- | ---: | ---: |
| KISS decoder panic freedom | 75/75 | 0 |
| KISS round trip | 38/49 | 11 |
| uAPRS (`verify_uaprs_`) | 4,920/4,925 | 5 |
| uAPRS tail extensions and comments | 3,120/3,120 | 0 |
| uAPRS weather, Ultimeter and NMEA | 1,490/1,490 | 0 |

**KISS.** The encoder writes the type byte directly, so port 12 emits the frame delimiter (0xC0) as its type byte. Investigate this case and the reported counterexamples before claiming round-trip correctness.

**uAPRS.** The five disproved goals came from four [harnesses](src/uaprs_proofs.rs): `verify_uaprs_dao_bounds`, `verify_uaprs_message_id_invariants`, `verify_uaprs_mic_e_speed_bound`, and `verify_uaprs_nmea_truncated_checksum`. Rerun all three uAPRS groups with `bash run-proofs.sh uaprs`. Each counterexample needs review against the harness assumptions and parser behavior.

Results for the rest of the symbolic suite remain unconfirmed here.

**What a passing proof establishes.** Crux checks the assertions for the inputs allowed by that harness, including its buffer sizes, assumptions, and initial state. For example, the [KISS checks](src/kiss_proofs.rs) cover decoder panic freedom over 12 input bytes and round trips for payloads up to seven bytes. A longer stream can reach decoder states outside that check.

| Area | Properties targeted by the harnesses |
| --- | --- |
| AX.25 and TNC2 | Parser and splitter panic freedom, address normalization, frame round trips and digipeater limits |
| HDLC | Bitstream handling, frame round trips, bad frame check sequences, aborts and single-symbol repair |
| APRS | Position, message, weather and telemetry-related parsing cases, including truncated NMEA checksums and acknowledgment grammar |
| BCH and Galois fields | Encoding invariants, error correction and rejection cases, field identities and multiplication against a polynomial specification |
| Reed–Solomon | Shortened codewords, clean decoding and selected error patterns with 16 check bytes |

The [Reed–Solomon tests](src/rs_proofs.rs) enumerate every data position using a unit vector for each tested shortened layout. The symbolic version checks the first and last positions with arbitrary initial check bytes. Extending the unit-vector result to all messages relies on a separate argument that the encoder and syndrome calculation are linear.

These checks address specific failure modes when processing untrusted radio data. A round trip can miss a defect shared by the encoder and decoder. CRC and error correction provide no sender authentication. The harnesses leave end-to-end receiver behavior, resource exhaustion and application handling of forged packets outside their scope.

## Remaining work

- Run the full suite and archive the summary with both Git commit IDs, local changes, enabled features, image digest and solver flags. Investigate failed or empty groups and rerun affected proofs after source changes.
- Extend framing checks to maximum-size frames, consecutive frames and recovery after malformed input. Check interoperability against independent protocol vectors.
- Cover interior Reed–Solomon positions symbolically or establish linearity explicitly. Expand error-pattern coverage across supported layouts.
- Exercise the complete receive path with malformed streams and measure memory and processing time under sustained input.

## License

### PacketProof

Required Notice: Copyright 2026 Craig Troop

PacketProof’s original code, documentation, and artwork are licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE.md). For commercial use outside the license’s permitted purposes, contact the PacketProof maintainers for permission.

### Ferrite source code

PacketProof compiles code from a separate [Ferrite checkout](https://github.com/FerriteFW/ferrite). Ferrite has its own [license](https://github.com/FerriteFW/ferrite/blob/main/LICENSE.md) under the same [PolyForm terms](https://polyformproject.org/licenses/noncommercial/1.0.0). Commercial permission for Ferrite must be obtained separately from its copyright holder.

The following notice applies only to the imported Ferrite code.

> Required Notice: Copyright 2026 Alex Harvey (https://ferritefw.dev)

### Crux-MIR verification tool

The proof runner invokes [Crux-MIR](https://github.com/GaloisInc/crucible/tree/master/crux-mir), distributed separately under the [BSD 3-Clause license](https://github.com/GaloisInc/crucible/blob/master/crux-mir/LICENSE).
