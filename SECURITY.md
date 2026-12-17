# Security policy

## Reporting a vulnerability

> Maintainer contact: **TBD** (to be recorded here and in ADR-011's follow-up
> once the public repository exists). Until then, report privately to the
> project owner — do not open a public issue with exploit details.

## Security model (handbook §24–§27, AGENTS.md §12)

- All imported files and remote messages are **untrusted input**.
- Document processing runs isolated: no network, no general filesystem
  access, bounded memory/time (final model in ADR-008, Milestone 1+).
- No private keys in plaintext. No secrets in this repository, ever.
- Reading history and private library contents are never exposed to the network.
- Established cryptographic libraries only; never implement primitives.
- `#![forbid(unsafe_code)]` workspace-wide unless an ADR says otherwise.

## Supported status

Pre-release foundation (Milestone 0). No released versions exist yet, so no
security backports are available; fixes land on the current development branch.
