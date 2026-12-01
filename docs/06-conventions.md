# Conventions

## Naming

- Device codename: `cat-s22flip` in packaging/filenames, `cat,s22flip` in DT
  `compatible`.
- Board DT: `kernel/qm215-cat-s22flip.dts` (matching `lk2nd`'s FIXME).
- Scripts: short imperative English verb (`dump-partitions.sh`,
  `build-kernel.sh`, `mk-lk2nd-v2.sh`).

## Commits

- Imperative English subject, ≤ 72 characters, area prefix (`docs:`, `kernel:`,
  `lk2nd:`, `pmos:`, `scripts:`, `phaseN:`).
- Body explains *why* and cites the relevant plan phase when applicable.
- One logical change per commit.
- Git author and committer: `crisazas <114834266+crisazas@users.noreply.github.com>`.

## Sources

- Every technical claim carries `[source: …]` with command, path, or URL and
  date (`YYYY-MM-DD`).
- Unverified items stay marked **to be measured** and are not used for
  decisions.

## Ignored Files

`out/`, `dumps/`, `*.img`, `*.img.gz`, `*.dtb`, `*.log`, toolchains, and any
regenerable binary over 1 MB are never committed.

## Language

All repository files, documentation, comments, scripts, and commit messages are
written in English.
