# Security policy

## Reporting a vulnerability

For a suspected vulnerability in PacketProof’s verification harnesses, proof runner, or CI workflows, use [Report a vulnerability](https://github.com/kr3kls/packetproof/security/advisories/new) to send a private report to the maintainers.

If the private reporting form is unavailable, open a public issue asking for a private contact method. Keep the vulnerability details, triggering inputs, and logs private until you have coordinated disclosure with the affected maintainers.

## Findings in Ferrite

If a counterexample suggests a vulnerability in Ferrite’s radio code, check [FerriteFW’s security policy](https://github.com/FerriteFW/ferrite/security/policy) and report it privately to FerriteFW. If no reporting channel is listed, ask FerriteFW for a private contact method without disclosing the finding.

If you’re unsure whether the problem lies in a harness or in Ferrite, start with a private PacketProof report. A failed proof can also indicate an incorrect harness assumption.

## What to include

- The affected component, expected behavior, observed behavior, and potential impact.
- The PacketProof commit and, where relevant, the Ferrite release and commit.
- The smallest reproduction you can share privately. For symbolic checks, include the harness name, runner command, Crux-MIR image digest, and relevant counterexample.

Remove credentials and unrelated personal information from logs before sharing them.
