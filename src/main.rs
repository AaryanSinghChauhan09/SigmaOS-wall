// SPDX-License-Identifier: GPL-3.0-or-later
//! CLI for the SigmaOS `wall` port — faithful to util-linux wall(1):
//! getopt_long("nt:g:Vh") with permutation, -g group filter, -n nobanner
//! (root only), -t timeout, file-vs-message operand detection, and the
//! util-linux help/version/diagnostic texts.

use sigmaos_wall::*;
use std::ffi::{CString, OsString};
use std::process::ExitCode;

struct LongOpt {
    name: &'static str,
    val: i32,
}

const N_OPT: i32 = 'n' as i32;
const T_OPT: i32 = 't' as i32;
const G_OPT: i32 = 'g' as i32;
const HELP_OPT: i32 = 1001;
const VERSION_OPT: i32 = 1002;
const LONGOPTS: &[LongOpt] = &[
    LongOpt {
        name: "nobanner",
        val: N_OPT,
    },
    LongOpt {
        name: "timeout",
        val: T_OPT,
    },
    LongOpt {
        name: "group",
        val: G_OPT,
    },
    LongOpt {
        name: "version",
        val: VERSION_OPT,
    },
    LongOpt {
        name: "help",
        val: HELP_OPT,
    },
];

#[derive(Default)]
struct Opts {
    print_banner: bool,
    timeout: u32,
    group_gid: Option<u32>,
}

fn prog() -> String {
    std::env::args()
        .next()
        .and_then(|a| {
            std::path::Path::new(&a)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| "wall".to_string())
}

fn usage() -> ! {
    print!(
        "\nUsage:\n {0} [options] [<file> | <message>]\n\n\
Write a message to all users.\n\n\
Options:\n \
 -g, --group <group>     only send message to group\n \
 -n, --nobanner          do not print banner, works only for root\n \
 -t, --timeout <timeout> write timeout in seconds\n\n \
 -h, --help              display this help\n \
 -V, --version           display version\n\n\
For more details see wall(1).\n",
        prog()
    );
    std::process::exit(0);
}

fn opt_error(msg: &str) -> ! {
    // glibc getopt prints argv[0] verbatim; errtryhelp uses the short name.
    let argv0 = std::env::args()
        .next()
        .unwrap_or_else(|| "wall".to_string());
    eprintln!("{argv0}: {msg}");
    eprintln!("Try '{} --help' for more information.", prog());
    std::process::exit(1);
}

/// getopt_long("nt:g:Vh") with permutation; -t/-g take arguments.
fn parse_args(args: &[OsString], o: &mut Opts) -> Vec<OsString> {
    let mut operands: Vec<OsString> = Vec::new();
    let mut i = 0;
    let mut end_opts = false;
    while i < args.len() {
        let arg = args[i].to_string_lossy().into_owned();
        if end_opts || !arg.starts_with('-') || arg == "-" {
            operands.push(args[i].clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            end_opts = true;
            i += 1;
            continue;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, has_eq) = match long.split_once('=') {
                Some((n, _)) => (n, true),
                None => (long, false),
            };
            let matches: Vec<&LongOpt> = LONGOPTS
                .iter()
                .filter(|lo| lo.name.starts_with(name))
                .collect();
            let lo = if matches.len() == 1 {
                matches[0]
            } else if matches.is_empty() {
                opt_error(&format!("unrecognized option '--{long}'"));
            } else if let Some(exact) = matches.iter().find(|lo| lo.name == name) {
                exact
            } else {
                let list = matches
                    .iter()
                    .map(|lo| format!("'--{}'", lo.name))
                    .collect::<Vec<_>>()
                    .join(" ");
                opt_error(&format!(
                    "option '--{long}' is ambiguous; possibilities: {list}"
                ));
            };
            let optarg: Option<String> = if has_eq {
                Some(long[name.len() + 1..].to_string())
            } else {
                None
            };
            match lo.val {
                N_OPT => {
                    if optarg.is_some() {
                        opt_error(&format!("option '--{}' doesn't allow an argument", lo.name));
                    }
                    unsafe {
                        if libc::geteuid() == 0 {
                            o.print_banner = false;
                        } else {
                            eprintln!("{}: --nobanner is available only for root", prog());
                        }
                    }
                }
                T_OPT | G_OPT => {
                    let val = match optarg {
                        Some(v) => Some(v),
                        None => {
                            // required argument: consume next argv
                            i += 1;
                            if i >= args.len() {
                                opt_error(&format!("option '--{}' requires an argument", lo.name));
                            }
                            Some(args[i].to_string_lossy().into_owned())
                        }
                    };
                    let v = val.unwrap();
                    if lo.val == T_OPT {
                        let t = strtou32_or_err(&v, "invalid timeout argument");
                        if t < 1 {
                            eprintln!("wall: invalid timeout argument: {}", v);
                            std::process::exit(1);
                        }
                        o.timeout = t;
                    } else {
                        o.group_gid = Some(get_group_gid(&v));
                    }
                }
                HELP_OPT => usage(),
                VERSION_OPT => {
                    println!("wall (sigmaos) 0.1.0");
                    std::process::exit(0);
                }
                _ => unreachable!(),
            }
            i += 1;
            continue;
        }
        // short option cluster; t and g take arguments (rest of cluster
        // or next argv).
        let cluster: Vec<char> = arg[1..].chars().collect();
        let mut j = 0;
        while j < cluster.len() {
            let c = cluster[j];
            match c {
                'n' => {
                    unsafe {
                        if libc::geteuid() == 0 {
                            o.print_banner = false;
                        } else {
                            eprintln!("{}: --nobanner is available only for root", prog());
                        }
                    }
                    j += 1;
                }
                'V' => {
                    println!("wall (sigmaos) 0.1.0");
                    std::process::exit(0);
                }
                'h' => usage(),
                't' | 'g' => {
                    let rest: String = cluster[j + 1..].iter().collect();
                    let v = if !rest.is_empty() {
                        rest
                    } else {
                        i += 1;
                        if i >= args.len() {
                            opt_error(&format!("option requires an argument -- '{}'", c));
                        }
                        args[i].to_string_lossy().into_owned()
                    };
                    if c == 't' {
                        let t = strtou32_or_err(&v, "invalid timeout argument");
                        if t < 1 {
                            eprintln!("wall: invalid timeout argument: {}", v);
                            std::process::exit(1);
                        }
                        o.timeout = t;
                    } else {
                        o.group_gid = Some(get_group_gid(&v));
                    }
                    j = cluster.len();
                }
                _ => opt_error(&format!("invalid option -- '{c}'")),
            }
        }
        i += 1;
    }
    operands
}

fn main() -> ExitCode {
    unsafe {
        let empty = std::ffi::CString::new("").unwrap();
        libc::setlocale(libc::LC_ALL, empty.as_ptr());
    }

    let mut o = Opts {
        print_banner: true,
        timeout: WRITE_TIME_OUT,
        group_gid: None,
    };
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let operands = parse_args(&args, &mut o);

    // argc == 1 && access(F_OK) == 0 -> file; argc >= 1 otherwise ->
    // message words; argc == 0 -> stdin.
    let (fname, mvec): (Option<String>, Option<Vec<String>>) = if operands.len() == 1 {
        let p = operands[0].to_string_lossy().into_owned();
        let exists =
            unsafe { libc::access(CString::new(p.as_str()).unwrap().as_ptr(), libc::F_OK) == 0 };
        if exists {
            (Some(p), None)
        } else {
            (
                None,
                Some(
                    operands
                        .iter()
                        .map(|a| a.to_string_lossy().into_owned())
                        .collect(),
                ),
            )
        }
    } else if !operands.is_empty() {
        (
            None,
            Some(
                operands
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect(),
            ),
        )
    } else {
        (None, None)
    };

    let mbuf = makemsg(fname.as_deref(), mvec.as_deref(), o.print_banner);

    for e in wall_targets(UTMP_FILE) {
        if let Some(g) = o.group_gid {
            if !is_gr_member(&e.user, g) {
                continue;
            }
        }
        if let Some(err) = ttymsg(&mbuf, &e.line, o.timeout) {
            eprintln!("{}: {}", prog(), err);
        }
    }

    ExitCode::SUCCESS
}
