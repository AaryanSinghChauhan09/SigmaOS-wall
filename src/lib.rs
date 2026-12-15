// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-wall core library — faithful port of util-linux wall(1):
//! utmp USER_PROCESS scanning, the makemsg banner/message builder,
//! fputs_careful control-character escaping with 79-column wrapping,
//! group membership filtering, and the ttymsg write/fork engine.

use std::ffi::{CStr, CString};
use std::io::{self, Read};

// libc crate does not export these glibc entry points on this target;
// declare them directly (same signatures as glibc).
extern "C" {
    fn mbtowc(pwc: *mut libc::wchar_t, s: *const libc::c_char, n: usize) -> isize;
    fn iswprint(wc: libc::wchar_t) -> libc::c_int;
    fn wcwidth(wc: libc::wchar_t) -> libc::c_int;
    fn strtoimax(
        nptr: *const libc::c_char,
        endptr: *mut *mut libc::c_char,
        base: libc::c_int,
    ) -> i64;
    fn strtoumax(
        nptr: *const libc::c_char,
        endptr: *mut *mut libc::c_char,
        base: libc::c_int,
    ) -> u64;
}

pub const TERM_WIDTH: usize = 79;
pub const WRITE_TIME_OUT: u32 = 300;
pub const UTMP_FILE: &str = "/var/run/utmp";

// ---- utmp ----

pub const USER_PROCESS: i16 = 7;

#[derive(Debug, Clone)]
pub struct UtEntry {
    pub ut_type: i16,
    pub line: String,
    pub user: String,
}

fn cstr_at(rec: &[u8], off: usize, len: usize) -> String {
    let end = rec[off..off + len]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(len);
    String::from_utf8_lossy(&rec[off..off + end]).into_owned()
}

fn i16le(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

/// getutxent-style scan of UTMP_FILE with wall's inline filters:
/// ut_user nonempty, ut_type == USER_PROCESS, ut_line nonempty and not
/// starting with ':'.
pub fn wall_targets(path: &str) -> Vec<UtEntry> {
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    const REC: usize = 384;
    let mut out = Vec::new();
    for rec in data.chunks(REC) {
        if rec.len() < REC {
            break;
        }
        let user = cstr_at(rec, 44, 32);
        let line = cstr_at(rec, 8, 32);
        let ut_type = i16le(rec, 0);
        if user.is_empty() || ut_type != USER_PROCESS {
            continue;
        }
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        out.push(UtEntry {
            ut_type,
            line,
            user,
        });
    }
    out
}

// ---- carefulputc ----

/// fputs_careful(s, fp, '^', true, 79): emit `s` with control characters
/// rendered safely, wrapping/padding lines to TERM_WIDTH with CRLF.
/// Processes raw bytes and stops at the first NUL (strlen semantics).
pub fn fputs_careful(out: &mut Vec<u8>, s: &[u8], soft_width: usize) {
    // strlen(s): everything after the first NUL is invisible to C.
    let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let bytes = &s[..end];
    let mut col: i64 = 0;
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        // col adjustments that precede the wrap check
        if c == b'\t' {
            col += (7 - (col % 8)) - 1;
        } else if c == b'\r' {
            col = -1;
        } else if c == 0x07 {
            col -= 1;
        }

        if (soft_width != 0 && col >= soft_width as i64) || c == b'\n' {
            if soft_width != 0 {
                let pad = soft_width as i64 - col;
                for _ in 0..pad.max(0) {
                    out.push(b' ');
                }
                col = 0;
            }
            out.extend_from_slice(b"\r\n");
            if c == b'\n' {
                i += 1;
                continue;
            }
        }

        unsafe {
            // isprint is only meaningful for single-byte chars; for
            // c >= 0x80 the C result is 0 under both char signednesses.
            if (c < 0x80 && libc::isprint(c as libc::c_int) != 0)
                || c == 0x07
                || c == b'\t'
                || c == b'\r'
            {
                out.push(c);
                col += 1;
            } else if c < 0x80 {
                // C0 control: caret notation ^X (ctrl='^', c^0x40)
                out.push(b'^');
                out.push(c ^ 0x40);
                col += 2;
            } else {
                // non-ASCII: mbtowc + iswprint + wcwidth path
                let mut w: libc::wchar_t = 0;
                let clen = mbtowc(
                    &mut w,
                    bytes[i..].as_ptr() as *const libc::c_char,
                    bytes.len() - i,
                );
                let mut emitted = false;
                if clen > 0 {
                    if iswprint(w) != 0 {
                        out.extend_from_slice(&bytes[i..i + clen as usize]);
                        col += wcwidth(w) as i64;
                        i += clen as usize - 1;
                        emitted = true;
                    }
                } else if clen == -1 {
                    // EILSEQ: reset the mbstate like mbtowc(NULL,NULL,0)
                    mbtowc(std::ptr::null_mut(), std::ptr::null(), 0);
                }
                // clen == -2 (incomplete) also lands here as nonprint
                if !emitted {
                    out.push(b'\\');
                    out.extend_from_slice(format!("{:3o}", c).as_bytes());
                    col += 1 + 3;
                }
            }
        }
        i += 1;
    }
}

// ---- strtou32_or_err ----

/// Result classification for str2unum_or_err: ERANGE gets the errno
/// suffix via err(), everything else is a plain errx().
enum Range {
    /// errno == ERANGE
    Yes,
    /// any other failure
    No,
}

/// ul_strtou64 semantics: strtoimax probe (negative -> ERANGE), then
/// strtoumax; rejects empty, trailing junk, and overflow.
fn ul_strtou64(s: &str) -> Result<u64, Range> {
    if s.is_empty() {
        return Err(Range::No);
    }
    let c = match CString::new(s) {
        Ok(c) => c,
        Err(_) => return Err(Range::No),
    };
    unsafe {
        let mut end: *mut libc::c_char = std::ptr::null_mut();
        *libc::__errno_location() = 0;
        let tmp = strtoimax(c.as_ptr(), &mut end, 10);
        if tmp < 0 {
            return Err(Range::Yes); // ul_strtou64 sets errno = ERANGE
        }
        *libc::__errno_location() = 0;
        let v = strtoumax(c.as_ptr(), &mut end, 10);
        let e = *libc::__errno_location();
        if e != 0 {
            return Err(if e == libc::ERANGE {
                Range::Yes
            } else {
                Range::No
            });
        }
        if std::ptr::eq(end, c.as_ptr()) || *end != 0 {
            return Err(Range::No); // EINVAL -> errx (no errno suffix)
        }
        Ok(v)
    }
}

fn str_err_exit(errmesg: &str, arg: &str, range: Range) -> ! {
    match range {
        Range::Yes => {
            let msg = unsafe {
                let p = libc::strerror(libc::ERANGE);
                CStr::from_ptr(p).to_string_lossy().into_owned()
            };
            eprintln!("wall: {}: '{}': {}", errmesg, arg, msg)
        }
        Range::No => eprintln!("wall: {}: '{}'", errmesg, arg),
    }
    std::process::exit(1);
}

/// strtou32_or_err(arg, errmesg): parse or die with the util-linux
/// diagnostic (STRTOXX_EXIT_CODE = EXIT_FAILURE).
pub fn strtou32_or_err(arg: &str, errmesg: &str) -> u32 {
    match ul_strtou64(arg) {
        Ok(v) if v <= u32::MAX as u64 => v as u32,
        Ok(_) => str_err_exit(errmesg, arg, Range::Yes),
        Err(r) => str_err_exit(errmesg, arg, r),
    }
}

// ---- passwd / misc ----

/// xgethostname: gethostname(2).
pub fn xgethostname() -> String {
    unsafe {
        let mut buf = [0i8; 256];
        if libc::gethostname(buf.as_mut_ptr(), buf.len() - 1) == 0 {
            return CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned();
        }
    }
    "localhost".to_string()
}

/// xgetlogin: getpwuid(getuid())->pw_name, else None.
pub fn xgetlogin() -> Option<String> {
    unsafe {
        let pw = libc::getpwuid(libc::getuid());
        if pw.is_null() {
            return None;
        }
        let p = &*pw;
        if p.pw_name.is_null() {
            return None;
        }
        Some(CStr::from_ptr(p.pw_name).to_string_lossy().into_owned())
    }
}

/// ttyname(STDOUT_FILENO) with "/dev/" stripped, else "somewhere".
pub fn where_string() -> String {
    unsafe {
        let p = libc::ttyname(libc::STDOUT_FILENO);
        if p.is_null() {
            return "somewhere".to_string();
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        if let Some(rest) = s.strip_prefix("/dev/") {
            rest.to_string()
        } else {
            s
        }
    }
}

/// ctime_r + strip trailing newline: "Www Mmm dd hh:mm:ss yyyy".
pub fn ctime_now() -> String {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut buf = [0i8; 64];
        if libc::ctime_r(&t, buf.as_mut_ptr()).is_null() {
            return String::new();
        }
        CStr::from_ptr(buf.as_ptr())
            .to_string_lossy()
            .trim_end_matches('\n')
            .to_string()
    }
}

/// get_group_gid: getgrnam first, else numeric gid via strtou32_or_err,
/// then getgrgid existence check.
pub fn get_group_gid(group: &str) -> u32 {
    unsafe {
        if let Ok(c) = CString::new(group) {
            let gr = libc::getgrnam(c.as_ptr());
            if !gr.is_null() {
                return (*gr).gr_gid;
            }
        }
    }
    let gid = strtou32_or_err(group, "invalid group argument");
    unsafe {
        if libc::getgrgid(gid).is_null() {
            eprintln!("wall: {}: unknown gid", group);
            std::process::exit(1);
        }
    }
    gid
}

/// is_gr_member(login, requested_gid): pw gid match or getgrouplist scan
/// (including the C loop's inclusive upper-index quirk).
pub fn is_gr_member(login: &str, requested: u32) -> bool {
    unsafe {
        let Ok(c) = CString::new(login) else {
            return false;
        };
        let pw = libc::getpwnam(c.as_ptr());
        if pw.is_null() {
            return false;
        }
        let p = &*pw;
        if p.pw_gid == requested {
            return true;
        }
        let ngroups_max = libc::sysconf(libc::_SC_NGROUPS_MAX) + 1;
        let mut groups = vec![0 as libc::gid_t; ngroups_max.max(1) as usize];
        let mut n: libc::c_int = ngroups_max as libc::c_int;
        let rc = libc::getgrouplist(c.as_ptr(), p.pw_gid, groups.as_mut_ptr(), &mut n);
        if rc < 0 {
            eprintln!("wall: getgrouplist found more groups than sysconf allows");
            std::process::exit(1);
        }
        // C: for (; ngroups >= 0; --ngroups) groups[ngroups]
        let mut i = n;
        while i >= 0 {
            if groups[i as usize] == requested {
                return true;
            }
            i -= 1;
        }
        false
    }
}

// ---- makemsg ----

/// Read the message body: file (with the non-root suid/sgid guard),
/// argv vector, or stdin — mirroring makemsg's three branches.
fn read_message(fname: Option<&str>, mvec: Option<&[String]>) -> Vec<u8> {
    if let Some(args) = mvec {
        let mut out = Vec::new();
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out.push(b' ');
            }
            out.extend_from_slice(a.as_bytes());
        }
        out.extend_from_slice(b"\r\n");
        return out;
    }

    let mut input = Vec::new();
    if let Some(path) = fname {
        // suid/sgid guard: non-root with differing real/effective ids may
        // not read arbitrary files through wall.
        unsafe {
            let uid = libc::getuid();
            if uid != 0 && (uid != libc::geteuid() || libc::getgid() != libc::getegid()) {
                eprintln!("wall: will not read {} - use stdin.", path);
                std::process::exit(1);
            }
        }
        match std::fs::read(path) {
            Ok(d) => input = d,
            Err(e) => {
                eprintln!("wall: cannot open {}: {}", path, e);
                std::process::exit(1);
            }
        }
    } else {
        let _ = io::stdin().lock().read_to_end(&mut input);
    }

    // getline loop: fputs_careful per line including the '\n'.
    let mut out = Vec::new();
    let mut start = 0usize;
    for (i, &b) in input.iter().enumerate() {
        if b == b'\n' {
            fputs_careful(&mut out, &input[start..=i], TERM_WIDTH);
            start = i + 1;
        }
    }
    if start < input.len() {
        fputs_careful(&mut out, &input[start..], TERM_WIDTH);
    }
    out
}

/// Build the full broadcast buffer: banner (unless disabled) + message +
/// trailing blank line, exactly like makemsg().
pub fn makemsg(fname: Option<&str>, mvec: Option<&[String]>, print_banner: bool) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();

    if print_banner {
        let hostname = xgethostname();
        let whom = match xgetlogin() {
            Some(w) => w,
            None => {
                eprintln!(
                    "wall: cannot get passwd uid: {}",
                    io::Error::last_os_error()
                );
                "<someone>".to_string()
            }
        };
        let where_ = where_string();
        let date = ctime_now();

        buf.push(b'\r');
        buf.extend(std::iter::repeat(b' ').take(TERM_WIDTH));
        buf.extend_from_slice(b"\r\n");

        let lbuf = format!(
            "Broadcast message from {}@{} ({}) ({}):",
            whom, hostname, where_, date
        );
        // %-79.79s\a\a\r\n — left-justify, truncate at 79 bytes
        let mut t = lbuf.as_bytes();
        if t.len() > TERM_WIDTH {
            t = &t[..TERM_WIDTH];
        }
        buf.extend_from_slice(t);
        if t.len() < TERM_WIDTH {
            buf.extend(std::iter::repeat(b' ').take(TERM_WIDTH - t.len()));
        }
        buf.extend_from_slice(b"\x07\x07\r\n");
    }

    buf.extend(std::iter::repeat(b' ').take(TERM_WIDTH));
    buf.extend_from_slice(b"\r\n");

    buf.extend_from_slice(&read_message(fname, mvec));

    buf.extend(std::iter::repeat(b' ').take(TERM_WIDTH));
    buf.extend_from_slice(b"\r\n");
    buf
}

// ---- ttymsg ----

/// ttymsg(iov, 1, line, tmout): write the buffer to /dev/<line>.
/// Returns Some(error-string) on unexpected error, None otherwise
/// (EBUSY/EACCES/ENOENT and the forked-writer path are silent).
pub fn ttymsg(buf: &[u8], line: &str, tmout: u32) -> Option<String> {
    let device = format!("/dev/{line}");

    let cdev = match CString::new(device.clone()) {
        Ok(c) => c,
        Err(_) => return Some("excessively long line arg".to_string()),
    };
    let fd = unsafe { libc::open(cdev.as_ptr(), libc::O_WRONLY | libc::O_NONBLOCK, 0) };
    if fd < 0 {
        let e = io::Error::last_os_error();
        return match e.raw_os_error() {
            Some(libc::EBUSY) | Some(libc::EACCES) | Some(libc::ENOENT) => None,
            _ => Some(format!("{device}: {e}")),
        };
    }

    ttymsg_write(fd, buf, tmout, &device)
}

fn ttymsg_write(fd: i32, buf: &[u8], tmout: u32, device: &str) -> Option<String> {
    let mut off = 0usize;
    let mut forked = false;
    loop {
        let n = unsafe {
            libc::write(
                fd,
                buf[off..].as_ptr() as *const libc::c_void,
                buf.len() - off,
            )
        };
        if n >= 0 {
            off += n as usize;
            if off >= buf.len() {
                unsafe { libc::close(fd) };
                if forked {
                    unsafe { libc::_exit(0) };
                }
                return None;
            }
            continue;
        }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EWOULDBLOCK) => {
                if forked {
                    unsafe {
                        libc::close(fd);
                        libc::_exit(1);
                    }
                }
                let cpid = unsafe { libc::fork() };
                if cpid < 0 {
                    let fe = io::Error::last_os_error();
                    unsafe { libc::close(fd) };
                    return Some(format!("fork: {fe}"));
                }
                if cpid > 0 {
                    // parent: close and return success immediately
                    unsafe { libc::close(fd) };
                    return None;
                }
                forked = true;
                unsafe {
                    libc::signal(libc::SIGALRM, libc::SIG_DFL);
                    libc::signal(libc::SIGTERM, libc::SIG_DFL);
                    let mut mask: libc::sigset_t = std::mem::zeroed();
                    libc::sigemptyset(&mut mask);
                    libc::sigprocmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut());
                    libc::alarm(tmout);
                    let flags = libc::fcntl(fd, libc::F_GETFL);
                    libc::fcntl(fd, libc::F_SETFL, flags & !libc::O_NONBLOCK);
                }
            }
            Some(libc::ENODEV) | Some(libc::EIO) => {
                unsafe { libc::close(fd) };
                if forked {
                    unsafe { libc::_exit(0) };
                }
                return None;
            }
            _ => {
                unsafe { libc::close(fd) };
                if forked {
                    unsafe { libc::_exit(1) };
                }
                return Some(format!("{device}: {e}"));
            }
        }
    }
}
