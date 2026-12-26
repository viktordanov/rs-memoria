//! Child processes that are bounded in time and output.
//!
//! Reading an old version of a file from Git has a deadline and a size
//! limit. [`run_until`] gives the child its own session, so its process
//! group holds every descendant it starts, drains its pipes, and ends and
//! reaps the whole group on the deadline or on an output overflow.

use std::io::Read as _;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use memoria_application::ports::AdapterError;

/// How long cleanup waits for a terminated child and its drain threads.
const CLEANUP_BUDGET: Duration = Duration::from_millis(250);

/// Waits between exit checks of a child that is still running.
///
/// The first wait is short, so a child that exits within a millisecond is
/// collected without a fixed delay. Each later wait doubles up to a ceiling,
/// so a slow child still costs few wakeups.
struct Backoff(Duration);

impl Backoff {
    const FIRST: Duration = Duration::from_micros(50);
    const CEILING: Duration = Duration::from_millis(5);

    fn new() -> Backoff {
        Backoff(Backoff::FIRST)
    }

    fn pause(&mut self) {
        std::thread::sleep(self.0);
        self.0 = (self.0 * 2).min(Backoff::CEILING);
    }
}

/// One finished command.
#[derive(Debug)]
pub struct BoundedOutput {
    /// `None` when the command was stopped.
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub timed_out: bool,
    /// The command wrote more than the caller allowed, and was stopped.
    pub output_truncated: bool,
}

/// Terminate one process group by the identifier of its leader.
fn kill_group(pid: u32) {
    #[cfg(unix)]
    if let Some(pid) = rustix::process::Pid::from_raw(pid as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

/// Terminate the child and every descendant in its process group, then reap.
///
/// The child was started in its own session, so its process group holds
/// every descendant it spawned. Signalling the group is what stops a Git
/// child that still holds the inherited pipes open.
pub(crate) fn terminate_group(child: &mut Child) {
    kill_group(child.id());
    terminate_child(child);
}

/// Terminate only the child, then reap it within the cleanup budget. For a
/// child that stays in its parent's process group, so whoever ends that
/// group also ends the child.
pub(crate) fn terminate_child(child: &mut Child) {
    let _ = child.kill();
    // Reap within a bound. A process stuck in uninterruptible sleep must not
    // hold the caller past its own deadline.
    let until = Instant::now() + CLEANUP_BUDGET;
    let mut backoff = Backoff::new();
    loop {
        match child.try_wait() {
            Ok(Some(_)) | Err(_) => break,
            Ok(None) => {
                if Instant::now() >= until {
                    break;
                }
                backoff.pause();
            }
        }
    }
}

/// Start `command` as the leader of a new session, so its whole process
/// group can be terminated together. Standard input is the caller's choice.
pub(crate) fn spawn_in_session(command: &mut Command) -> std::io::Result<Child> {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt as _;
        // A failed setsid is not fatal: the caller still kills the child.
        command.pre_exec(|| {
            let _ = rustix::process::setsid();
            Ok(())
        });
    }
    command.spawn()
}

/// Run one command in its own session, until `deadline` or until it writes
/// more than `stdout_limit` bytes.
pub fn run_until(
    mut command: Command,
    deadline: Instant,
    stdout_limit: u64,
) -> Result<BoundedOutput, AdapterError> {
    let program = command.get_program().to_string_lossy().to_string();
    command.stdin(Stdio::null());
    // A new session, so the deadline can terminate descendants as a group.
    let mut child = spawn_in_session(&mut command)
        .map_err(|err| AdapterError::new("spawn", Some(program), err.to_string()))?;

    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    // Drain both pipes concurrently: a full stderr pipe would otherwise
    // block the child before it finishes writing stdout.
    let overflowed = Arc::new(AtomicBool::new(false));
    let (sender, receiver) = mpsc::channel();
    let limit = stdout_limit as usize;
    let overflow_flag = Arc::clone(&overflowed);
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut truncated = false;
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if buffer.len() + read > limit {
                        let remaining = limit.saturating_sub(buffer.len());
                        buffer.extend_from_slice(&chunk[..remaining]);
                        truncated = true;
                        overflow_flag.store(true, Ordering::SeqCst);
                        break;
                    }
                    buffer.extend_from_slice(&chunk[..read]);
                }
            }
        }
        let _ = sender.send((buffer, truncated));
    });
    // Nobody reads the diagnostic text of these commands, so it is discarded.
    std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while matches!(stderr.read(&mut chunk), Ok(read) if read > 0) {}
    });

    let mut timed_out = false;
    let mut backoff = Backoff::new();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                let expired = Instant::now() >= deadline;
                let overflow = overflowed.load(Ordering::SeqCst);
                if expired || overflow {
                    // An overflow stops the child but is not a timeout: the
                    // drain thread reports it as `output_truncated`.
                    timed_out = expired;
                    terminate_group(&mut child);
                    break None;
                }
                backoff.pause();
            }
            Err(err) => {
                terminate_group(&mut child);
                return Err(AdapterError::new("wait", None, err.to_string()));
            }
        }
    };
    // The leader has exited, but a descendant can still hold the pipe. The
    // wait is bounded by the cleanup budget and by the time that remains, so
    // such a descendant cannot extend this call.
    let drain_budget = CLEANUP_BUDGET.min(deadline.saturating_duration_since(Instant::now()));
    let (buffer, output_truncated) = match receiver.recv_timeout(drain_budget) {
        Ok(result) => result,
        Err(_) => {
            timed_out = true;
            terminate_group(&mut child);
            receiver
                .recv_timeout(CLEANUP_BUDGET)
                .unwrap_or((Vec::new(), false))
        }
    };
    // Nothing this command started may outlive it. The leader is gone, so
    // this signal reaches only descendants that are still running.
    terminate_group(&mut child);
    // The drain threads are detached on purpose. Joining them could wait
    // on a descendant that inherited the pipe.
    Ok(BoundedOutput {
        exit_code: status.and_then(|s| s.code()),
        stdout: buffer,
        timed_out,
        output_truncated,
    })
}
