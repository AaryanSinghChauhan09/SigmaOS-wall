# SigmaOS-wall

`SigmaOS-wall` is a byte-faithful Rust port of the `wall(1)` command from
util-linux: it writes a message to all logged-in users' terminals.

## What it does

`wall [options] [<file> | <message>]` broadcasts a banner plus message
to every `USER_PROCESS` utmp entry's tty via `/dev/<line>`.

Supported surface:

- **utmp scan** — glibc `struct utmp` 384-byte records filtered to
  `USER_PROCESS` with nonempty `ut_user` and `ut_line` not starting
  with `:` (the XDM `:0` quirk).
- **makemsg** — `\r` + 79-space + CRLF banner frame, `Broadcast message
  from user@host (tty) (date):` line with `\a\a` trailer, argv-joined or
  stdin/file body via `fputs_careful`, trailing blank line.
- **fputs_careful** — control chars as `^X`, non-ASCII via
  `mbtowc`/`iswprint`/`wcwidth` or `\ooo` octal escapes, tab/CR/BEL
  column accounting, 79-column wrap with space padding + CRLF, NUL
  truncation (strlen semantics).
- **Group filter** — `-g/--group` via `getgrnam`/`getgrgid` +
  `getgrouplist` membership.
- **Timeout** — `-t/--timeout` seconds for the ttymsg forked writer;
  `strtou32_or_err` diagnostics including the ERANGE errno suffix.
- **Nobanner** — `-n/--nobanner` honored only for root, otherwise a
  warning and the banner stays.
- **ttymsg** — `O_WRONLY|O_NONBLOCK` open (EBUSY/EACCES/ENOENT silent),
  partial-write loop, `EWOULDBLOCK` forks a child that blocks with an
  `alarm(tmout)` deadline; ENODEV/EIO silent.
- **Options** — `-g -n -t -V -h` plus long forms; getopt_long with
  unique-prefix abbreviation and permutation.

## Build & test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## See Also

- [SigmaOS-mesg](https://github.com/AaryanSinghChauhan09/SigmaOS-mesg) —
  sibling terminal write-access tool
- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet
  connector and registry
