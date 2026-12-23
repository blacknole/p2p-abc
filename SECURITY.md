# Security policy

## Reporting a vulnerability

> Maintainer contact: the repository owner on GitHub (`blacknole/p2p-abc`).
> For sensitive reports, contact the owner privately instead of opening
> a public issue with exploit details.

## Security model (handbook §24–§27, AGENTS.md §12)

- All imported files and remote messages are **untrusted input**.
- Document processing runs isolated: no network, no general filesystem
  access, bounded memory/time (output and decompression caps enforced; syscall sandboxing is ADR-008 future work).
- No private keys in plaintext. No secrets in this repository, ever.
- Reading history is never exposed to the network. Library contents follow the free-distribution
  policy (ADR-012 addendum, owner decision 18/12/2026): held assets are announced and served
  to peers, and titles travel to tracker rendezvous nodes — treat anything imported on a
  networked node as publishable (handbook divergence recorded in that ADR).
- Established cryptographic libraries only; never implement primitives.
- `#![forbid(unsafe_code)]` workspace-wide unless an ADR says otherwise.

## Supported status

Pre-1.0 development (Milestones 1–8 cores merged; no stable release
yet), so no security backports are available; fixes land on the
current development branch.
