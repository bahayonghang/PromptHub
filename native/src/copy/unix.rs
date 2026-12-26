use std::{
    io::{self, Write},
    process::Command,
    time::{Duration, Instant},
};

#[cfg(any(target_os = "linux", test))]
fn linux_command(wayland: bool, x11: bool) -> io::Result<Command> {
    if wayland {
        let mut command = Command::new("/usr/bin/wl-copy");
        command.args(["--type", "text/plain;charset=utf-8"]);
        Ok(command)
    } else if x11 {
        let mut command = Command::new("/usr/bin/xclip");
        command.args(["-selection", "clipboard", "-in"]);
        Ok(command)
    } else {
        Err(io::ErrorKind::NotConnected.into())
    }
}

#[cfg(unix)]
pub struct Writer {
    child: std::process::Child,
    text: String,
    reaped: bool,
}

#[cfg(unix)]
impl Writer {
    pub fn stage(text: String) -> io::Result<Self> {
        #[cfg(target_os = "linux")]
        let command = {
            let set = |key| std::env::var_os(key).is_some_and(|value| !value.is_empty());
            linux_command(set("WAYLAND_DISPLAY"), set("DISPLAY"))?
        };
        #[cfg(target_os = "macos")]
        let command = {
            let mut command = Command::new("/usr/bin/pbcopy");
            command.env("LC_ALL", "en_US.UTF-8");
            command
        };
        Self::start(command, text)
    }

    fn start(mut command: Command, text: String) -> io::Result<Self> {
        use std::{os::unix::process::CommandExt, process::Stdio};

        // Open the child and pipe outside the key lock. Neither the text nor
        // EOF may reach the child until Session::commit has admitted the copy.
        let child = command
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let writer = Self {
            child,
            text,
            reaped: false,
        };
        let pipe = writer.child.stdin.as_ref().expect("piped clipboard input");
        // SAFETY: the writer exclusively owns the freshly created pipe end.
        // Blocking write_all would let a stalled display bypass the deadline.
        use std::os::fd::AsRawFd;
        if unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) } == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(writer)
    }

    pub fn transfer(mut self, timeout: Duration) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        let pipe = self.child.stdin.as_mut().expect("piped clipboard input");
        send(pipe, self.text.as_bytes(), deadline)?;
        drop(self.child.stdin.take());

        // wl-copy and xclip leave a selection owner behind on success. Wait
        // for the original process, not for the lifetime of the selection.
        loop {
            if let Some(status) = self.child.try_wait()? {
                self.reaped = true;
                return if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other("clipboard write rejected"))
                };
            }
            std::thread::sleep(remaining(deadline)?.min(Duration::from_millis(2)));
        }
    }
}

#[cfg(unix)]
impl Drop for Writer {
    fn drop(&mut self) {
        if !self.reaped {
            // Kill before closing stdin: EOF could publish an empty or partial
            // copy. Include any selection owner forked just before a timeout.
            // SAFETY: process_group(0) made this unreaped child its group leader.
            unsafe { libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or_else(|| io::ErrorKind::TimedOut.into())
}

fn send(pipe: &mut impl Write, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        let left = remaining(deadline)?;
        match pipe.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(left.min(Duration::from_millis(1)));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_uses_the_active_selection_without_falling_back_to_a_different_display() {
        let wayland = linux_command(true, true).unwrap();
        assert_eq!(wayland.get_program(), "/usr/bin/wl-copy");
        assert_eq!(
            wayland.get_args().collect::<Vec<_>>(),
            ["--type", "text/plain;charset=utf-8"]
        );
        let x11 = linux_command(false, true).unwrap();
        assert_eq!(x11.get_program(), "/usr/bin/xclip");
        assert_eq!(
            x11.get_args().collect::<Vec<_>>(),
            ["-selection", "clipboard", "-in"]
        );
        assert!(linux_command(false, false).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn cancelled_staging_reaps_the_reader_without_sending_a_copy() {
        let mut sleeper = Command::new("/bin/sleep");
        sleeper.arg("10");
        let staged = Writer::start(sleeper, "private".into()).unwrap();
        let pid = staged.child.id() as libc::pid_t;
        drop(staged);

        // SAFETY: query only this test's child, without waiting or using a status pointer.
        let result = unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
        assert_eq!(result, -1);
        assert_eq!(
            io::Error::last_os_error().raw_os_error(),
            Some(libc::ECHILD)
        );
    }

    #[cfg(unix)]
    #[test]
    fn denial_and_a_stalled_pipe_never_report_success() {
        let denied = Writer::start(Command::new("/usr/bin/false"), "test".into()).unwrap();
        assert!(denied.transfer(Duration::from_secs(1)).is_err());

        let mut sleeper = Command::new("/bin/sleep");
        sleeper.arg("10");
        let stalled = Writer::start(sleeper, "x".repeat(4 * 1024 * 1024)).unwrap();
        let start = Instant::now();
        assert_eq!(
            stalled
                .transfer(Duration::from_millis(25))
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn copy_requires_every_utf8_byte_before_the_deadline() {
        let body = "café\n第二行\n".as_bytes();
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut short = [0; 5];
        assert!(send(&mut &mut short[..], body, deadline).is_err());
        let mut bytes = Vec::new();
        assert_eq!(
            send(&mut bytes, body, Instant::now()).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
        assert!(bytes.is_empty());
        send(&mut bytes, body, deadline).unwrap();
        assert_eq!(bytes, body);
    }
}
