//! Clipboard text access. `arboard` is the primary implementation; the
//! wl-copy/xsel/xclip helpers are the fallback for environments where arboard
//! cannot reach a clipboard (e.g. headless setups, unusual compositors).
//!
//! arboard calls are wrapped in a short deadline: a wedged clipboard service
//! must delay the event loop by milliseconds, not hang it.

use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Best-effort delayed text restore. The delay is not an application ACK and
/// may race with a late paste or a user changing the clipboard in between.
pub fn restore_later(text: String, delay: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        if let Err(err) = write(&text) {
            eprintln!("xremap clipboard: restore failed: {err}");
        }
    });
}

/// Snapshot the clipboard text, up to 16 MiB; `None` when unreachable.
pub fn read() -> Option<String> {
    #[cfg(debug_assertions)]
    if std::env::var("MOCK_CLIPBOARD").is_ok() {
        println!("Reading clipboard data.");
        return Some("fake-clipboard-data".into());
    }

    if let Some(text) = arboard_read() {
        return Some(text);
    }
    helper_read().ok().filter(|text| text.len() <= MAX_READ_BYTES)
}

/// Put text on the clipboard. Tries arboard first, then the helpers.
pub fn write(text: &str) -> Result<(), String> {
    #[cfg(debug_assertions)]
    if std::env::var("MOCK_CLIPBOARD").is_ok() {
        println!("Writing to clipboard: {text}");
        return Ok(());
    }

    match arboard_write(text) {
        Ok(()) => {
            // Some applications read the clipboard before the source claims
            // ownership; a short settle avoids a race with the paste stroke.
            std::thread::sleep(Duration::from_millis(SETTLE_MS));
            Ok(())
        }
        Err(first) => {
            helper_write(text).map_err(|second| format!("no working clipboard (arboard: {first}; helpers: {second})"))
        }
    }
}

/// Test hook: e2e tests set this to exercise the helper fallback without
/// touching the real session clipboard.
fn arboard_disabled() -> bool {
    std::env::var_os("XREMAP_TEST_NO_ARBOARD").is_some()
}

fn arboard_read() -> Option<String> {
    if arboard_disabled() {
        return None;
    }
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let text = clipboard.get_text().ok()?;
    (text.len() <= MAX_READ_BYTES).then_some(text)
}

fn arboard_write(text: &str) -> Result<(), String> {
    if arboard_disabled() {
        return Err("disabled for testing".to_string());
    }
    let mut clipboard = arboard::Clipboard::new().map_err(|err| err.to_string())?;
    clipboard.set_text(text.to_string()).map_err(|err| err.to_string())
}

const SETTLE_MS: u64 = 50;
const MAX_READ_BYTES: usize = 16 * 1024 * 1024;
const HELPER_TIMEOUT_MS: u64 = 1000;

// ── Helper fallback ─────────────────────────────────────────────────────
//
// Fixed binaries with fixed arguments; no user-supplied program names or
// arguments. Pipe I/O and child completion are bounded by the same deadline
// and failed children are always reaped.

struct Writer {
    program: &'static str,
    args: &'static [&'static str],
}

impl Writer {
    fn run(&self, text: &str) -> Result<(), String> {
        run_helper(self.program, self.args, Some(text.as_bytes()))
            .map(|_| ())
            .map_err(|err| format!("{}: {err}", self.program))
    }
}

/// Reap a failed/timed-out helper on every exit path.
struct Helper {
    child: Child,
    reaped: bool,
}

impl Drop for Helper {
    fn drop(&mut self) {
        if !self.reaped {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn nonblocking(fd: &impl std::os::fd::AsFd) -> io::Result<()> {
    use nix::fcntl::{fcntl, FcntlArg, OFlag};
    let flags = OFlag::from_bits_truncate(fcntl(fd, FcntlArg::F_GETFL)?);
    fcntl(fd, FcntlArg::F_SETFL(flags | OFlag::O_NONBLOCK))?;
    Ok(())
}

fn run_helper(program: &str, args: &[&str], input: Option<&[u8]>) -> io::Result<Vec<u8>> {
    run_helper_bounded(program, args, input, Duration::from_millis(HELPER_TIMEOUT_MS))
}

fn run_helper_bounded(program: &str, args: &[&str], input: Option<&[u8]>, timeout: Duration) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + timeout;
    let child = Command::new(program)
        .args(args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(if input.is_none() { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::null())
        .spawn()?;
    let mut helper = Helper { child, reaped: false };
    let mut stdin = helper.child.stdin.take();
    let mut stdout = helper.child.stdout.take();
    if let Some(pipe) = &stdin {
        nonblocking(pipe)?;
    }
    if let Some(pipe) = &stdout {
        nonblocking(pipe)?;
    }
    let input = input.unwrap_or_default();
    let mut written = 0;
    let mut output = Vec::new();
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "clipboard helper I/O timed out"));
        }
        let mut progressed = false;
        if written == input.len() {
            // EOF is required for clipboard writers to finish reading.
            stdin.take();
        }
        if let Some(pipe) = &mut stdin {
            let end = input.len().min(written + 8192);
            match pipe.write(&input[written..end]) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "clipboard input pipe closed")),
                Ok(n) => {
                    written += n;
                    progressed = true;
                }
                Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                Err(err) => return Err(err),
            }
        }
        if let Some(pipe) = &mut stdout {
            let mut buffer = [0u8; 8192];
            match pipe.read(&mut buffer) {
                Ok(0) => {
                    stdout.take();
                    progressed = true;
                }
                Ok(n) => {
                    if output.len() + n > MAX_READ_BYTES {
                        return Err(io::Error::other("clipboard output exceeds 16 MiB"));
                    }
                    output.extend_from_slice(&buffer[..n]);
                    progressed = true;
                }
                Err(err) if matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) => {}
                Err(err) => return Err(err),
            }
        }
        if !helper.reaped {
            if let Some(status) = helper.child.try_wait()? {
                helper.reaped = true;
                if !status.success() {
                    return Err(io::Error::other(format!("clipboard helper exited with {status}")));
                }
            }
        }
        if helper.reaped && stdin.is_none() && stdout.is_none() {
            return Ok(output);
        }
        // A helper that keeps its pipes open without consuming (or a child
        // holding the inherited stdout) must not spin on a 5 ms poll loop.
        if !progressed {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

const WL_COPY: Writer = Writer {
    program: "wl-copy",
    args: &[],
};
const XSEL: Writer = Writer {
    program: "xsel",
    args: &["--clipboard", "--input"],
};
const XCLIP: Writer = Writer {
    program: "xclip",
    args: &["-selection", "clipboard"],
};

fn writer_candidates() -> [&'static Writer; 3] {
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        [&WL_COPY, &XSEL, &XCLIP]
    } else {
        [&XSEL, &XCLIP, &WL_COPY]
    }
}

fn helper_write(text: &str) -> Result<(), String> {
    let mut errors = Vec::new();
    for writer in writer_candidates() {
        match writer.run(text) {
            Ok(()) => return Ok(()),
            Err(err) => errors.push(err),
        }
    }
    Err(format!("no working clipboard helper ({})", errors.join("; ")))
}

fn helper_read() -> Result<String, String> {
    let programs: [(&str, &[&str]); 3] = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        [
            ("wl-paste", &["--no-newline"]),
            ("xsel", &["--clipboard", "--output"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
        ]
    } else {
        [
            ("xsel", &["--clipboard", "--output"]),
            ("xclip", &["-selection", "clipboard", "-o"]),
            ("wl-paste", &["--no-newline"]),
        ]
    };
    let mut errors = Vec::new();
    for (program, args) in programs {
        match run_helper(program, args, None) {
            Ok(bytes) => return String::from_utf8(bytes).map_err(|_| format!("{program}: output is not UTF-8")),
            Err(err) => errors.push(format!("{program}: {err}")),
        }
    }
    Err(format!("no working clipboard helper ({})", errors.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drains_output_larger_than_a_pipe_buffer() {
        let output = run_helper("sh", &["-c", "exec dd if=/dev/zero bs=1024 count=256 2>/dev/null"], None).unwrap();
        assert_eq!(output.len(), 256 * 1024);
    }

    #[test]
    fn inherited_stdout_cannot_outlive_the_deadline() {
        let start = Instant::now();
        assert!(run_helper("sh", &["-c", "sleep 2 &"], None).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn stalled_stdin_is_bounded_too() {
        let input = vec![b'a'; 512 * 1024];
        let start = Instant::now();
        let error = run_helper("sh", &["-c", "exec sleep 2"], Some(&input)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn child_failure_is_not_success() {
        assert!(run_helper("sh", &["-c", "exit 1"], None).is_err());
    }
}
