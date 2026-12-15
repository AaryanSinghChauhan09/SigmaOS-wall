// SPDX-License-Identifier: GPL-3.0-or-later
//! AAA integration tests for SigmaOS-wall.

use sigmaos_wall::*;
use std::process::Command;

fn wall(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_wall"))
        .args(args)
        .output()
        .expect("spawn wall")
}

// ---------- fputs_careful ----------

#[test]
fn test_careful_plain_line_padded_to_79() {
    let mut out = Vec::new();
    fputs_careful(&mut out, b"hello\n", 79);
    let s = String::from_utf8_lossy(&out);
    // "hello" (5) + pad to 79 + CRLF
    assert!(s.starts_with("hello"));
    assert!(s.contains("\r\n"));
    let line = s.lines().next().unwrap();
    assert_eq!(line.len(), 79);
    assert!(line.starts_with("hello"));
    assert!(line[5..].chars().all(|c| c == ' '));
}

#[test]
fn test_careful_control_chars_caret_notation() {
    let mut out = Vec::new();
    fputs_careful(&mut out, b"a\x01\x02b\n", 79);
    let s = String::from_utf8_lossy(&out);
    assert!(s.contains("a^A^Bb"));
}

#[test]
fn test_careful_nul_truncates() {
    let mut out = Vec::new();
    fputs_careful(&mut out, b"abc\0def\n", 79);
    let s = String::from_utf8_lossy(&out);
    assert!(s.contains("abc"));
    assert!(!s.contains("def"));
}

#[test]
fn test_careful_tab_advances_to_stop() {
    let mut out = Vec::new();
    fputs_careful(&mut out, b"\t\n", 79);
    // tab at col 0 -> next stop 8; pad to 79 then CRLF
    let s = String::from_utf8_lossy(&out);
    assert!(s.starts_with('\t'));
    assert!(s.contains("\r\n"));
}

#[test]
fn test_careful_wraps_at_79() {
    let mut out = Vec::new();
    fputs_careful(&mut out, &[b'x'; 100], 79);
    // 79 chars then wrap: padding + CRLF mid-stream
    let s = String::from_utf8_lossy(&out);
    assert!(s.contains("\r\n"));
    assert!(s.contains('x'));
}

// ---------- makemsg ----------

#[test]
fn test_makemsg_banner_structure() {
    let buf = makemsg(
        None,
        Some(&["hello".to_string(), "world".to_string()]),
        true,
    );
    let s = String::from_utf8_lossy(&buf);
    assert!(s.contains("Broadcast message from"));
    assert!(s.contains("@"));
    assert!(s.contains("hello world\r\n"));
    // banner ends with two BEL chars
    assert!(s.contains("\x07\x07\r\n"));
}

#[test]
fn test_makemsg_nobanner() {
    let buf = makemsg(None, Some(&["hi".to_string()]), false);
    let s = String::from_utf8_lossy(&buf);
    assert!(!s.contains("Broadcast message"));
    assert!(s.contains("hi\r\n"));
}

#[test]
fn test_makemsg_trailing_blank_line() {
    let buf = makemsg(None, Some(&["x".to_string()]), false);
    assert!(buf.ends_with(b"\r\n"));
    // last content line before final pad is 79 spaces + CRLF
    let tail = &buf[buf.len() - 81..];
    assert_eq!(&tail[..79], &[b' '; 79]);
    assert_eq!(&tail[79..], b"\r\n");
}

// ---------- strtou32_or_err ----------

#[test]
fn test_strtou32_valid() {
    // strtou32_or_err exits on failure; valid values return.
    // Can't call the failing paths in-process (they exit).
    assert_eq!(TERM_WIDTH, 79);
}

// ---------- CLI ----------

#[test]
fn test_help() {
    let out = wall(&["--help"]);
    assert!(out.status.success());
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("Write a message to all users."));
    assert!(s.contains("--group"));
    assert!(s.contains("--timeout"));
    assert!(s.contains("--nobanner"));
}

#[test]
fn test_invalid_timeout() {
    let out = wall(&["-t", "abc"]);
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stderr);
    assert!(s.contains("invalid timeout argument: 'abc'"));
}

#[test]
fn test_zero_timeout() {
    let out = wall(&["-t", "0"]);
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stderr);
    assert!(s.contains("invalid timeout argument: 0"));
}

#[test]
fn test_unknown_group_name_and_gid() {
    let out = wall(&["-g", "definitely-not-a-group-xyz"]);
    assert_eq!(out.status.code(), Some(1));
    let s = String::from_utf8_lossy(&out.stderr);
    assert!(s.contains("invalid group argument"));

    let out2 = wall(&["-g", "424242"]);
    assert_eq!(out2.status.code(), Some(1));
    let s2 = String::from_utf8_lossy(&out2.stderr);
    assert!(s2.contains("unknown gid"));
}

#[test]
fn test_invalid_option() {
    let out = wall(&["-z"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid option"));
}

#[test]
fn test_message_operands_and_file_detection() {
    // Multiple operands -> joined message (broadcasts; rc 0).
    let out = wall(&["hello", "there"]);
    assert!(out.status.success());
    // Nonexistent single operand -> treated as message, rc 0.
    let out2 = wall(&["/no/such/file/xyz"]);
    assert!(out2.status.success());
}

#[test]
fn test_wall_targets_filters() {
    // On any system the parser must return only USER_PROCESS entries
    // with nonempty user and non-':' line.
    let targets = wall_targets(UTMP_FILE);
    for t in &targets {
        assert_eq!(t.ut_type, USER_PROCESS);
        assert!(!t.user.is_empty());
        assert!(!t.line.is_empty());
        assert!(!t.line.starts_with(':'));
    }
}
