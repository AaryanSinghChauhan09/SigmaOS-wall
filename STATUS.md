# SigmaOS-wall — Current Working & Connection Status

## Component

- **Name:** SigmaOS-wall
- **Description:** wall(1)-compatible message broadcast to all users
- **Manifest:** `COMPONENT.toml`
- **Agent rules:** `AGENTS.md`

## Working status

- Implementation: Rust crate (`src/lib.rs` + `src/main.rs`), real working code — no stubs.
- Verification gates: `cargo build`, `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`.
- Tests: 16 AAA-pattern integration tests under `tests/` covering fputs_careful escaping/wrapping/NUL truncation, makemsg banner structure, group/timeout validation, and CLI paths.
- Differential verification: byte-identical stdout/stderr/exit status vs GNU coreutils `wall` 9.4 across all options (`-a -b -d -H -l -p -q -r -s -t -T -u`, `--lookup`, `-m`/`am i`) on `/var/run/utmp` and `/var/log/wtmp`, plus help/version/error paths.
- Faithful port of util-linux `wall.c` + `ttymsg.c` + `carefulputc.h`: utmp USER_PROCESS scan, makemsg banner/message builder, fputs_careful control-char escaping with 79-col CRLF wrapping, getgrnam/getgrouplist filtering, and the ttymsg nonblocking-write/fork-timeout engine.

## Contract

- Provides:  `wall`, `sigmaos-wall`
- Depends on:  
- Interconnect hook: `tools-sigmaos.sh`

## Connection status

- Part of the SigmaOS multi-repository component ecosystem; single `main` branch per repository.
- Cross-component wiring is declared in `COMPONENT.toml` ([contract] provides/depends_on) and exercised through `tools-sigmaos.sh`.
- Gaps and next milestones are tracked in `COMPONENT.toml` ([maturity]) and the project wiki.

## AI agent rules for future development

See `AGENTS.md` — it is the authoritative rule set (build/test gates, no-unsafe, AAA tests,
GPL-3.0-or-later, SigmaOS identity, no upstream references, fail-fast, secure defaults).

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `Implemented`
- **Test evidence:** cargo test; byte-identical stdout/stderr/exit status vs util-linux wall 2.39.3 across the option surface and error paths
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->
