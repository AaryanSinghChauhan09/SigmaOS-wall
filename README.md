# SigmaOS-wall

`wall(1)`-compatible message broadcast — write a message to all logged-in
users' terminals.

- **Category:** Base / POSIX tools
- **Language:** Rust

## CLI

```
wall [options] [<file> | <message>]

Options:
 -g, --group <group>      only send message to group
 -n, --nobanner           do not print banner, works only for root
 -t, --timeout <timeout>  write timeout in seconds
 -h, --help               display this help
 -V, --version            display version
```

Message text comes from `<file>` or the inline `<message>` argument;
without either, wall reads stdin.

## Build & Test

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

Part of the SigmaOS multi-repository component ecosystem.

## What's next

- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-mesg](https://github.com/AaryanSinghChauhan09/SigmaOS-mesg) — terminal write-access control
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers
