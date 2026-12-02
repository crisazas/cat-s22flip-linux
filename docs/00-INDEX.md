# Documentation Index

Port documentation. Recommended reading order for newcomers:

| # | Document | What it covers |
|---|---|---|
| 01 | [01-device.md](01-device.md) | Hardware specs, stock info, and what needs measuring |
| 02 | [02-partitions-and-boot.md](02-partitions-and-boot.md) | Boot chain, partition map, and what can break |
| 03 | [03-upstream-status.md](03-upstream-status.md) | What already exists in Linux, `lk2nd`, pmOS, and what is missing |
| 04 | [04-environment.md](04-environment.md) | Toolchain and how to reproduce builds |
| 05 | [05-risks.md](05-risks.md) | Failure modes and recovery paths |
| 06 | [06-conventions.md](06-conventions.md) | Naming, commits, sources, language, and ignored files |
| 07 | [07-decisions.md](07-decisions.md) | Append-only decision log with dates and rationale |
| 08 | [08-glossary.md](08-glossary.md) | Acronyms used in the port |
| 09 | [09-logbook.md](09-logbook.md) | Session-by-session engineering log |
| 10 | [10-phase0-reading.md](10-phase0-reading.md) | Phase 0: upstream reading and gap list |
| 11 | [11-phase1-measured.md](11-phase1-measured.md) | Phase 1: on-device measurements and dumps |
| 12 | [12-phase2-lk2nd.md](12-phase2-lk2nd.md) | Phase 2: `lk2nd` Android boot header v2 bringup |
| 13 | [13-phase3-mainline-boot.md](13-phase3-mainline-boot.md) | Phase 3: mainline Linux `arm64` boot & USB console |

Outside `docs/`: [`../README.md`](../README.md), [`../PLAN.md`](../PLAN.md) (phases and exit criteria), and [`../CREDITS.md`](../CREDITS.md).

## Sourcing Convention

Every technical claim carries `[source: …]` with command, path, or URL and date.
Unverified items are marked **to be measured** and must not be used for
decisions.
