//! The bounded process runner: fast and slow exits, both pipe drains, output
//! overflow, and deadlines.
//!
//! These tests start processes, so they run in their own test binary: a
//! fork in the library's unit-test binary can briefly hold a sibling test's
//! file lock open.

use std::process::Command;
use std::time::{Duration, Instant};

use memoria_infrastructure::bounded_process::{BoundedOutput, run_until};

fn shell(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(script);
    command
}

fn run(script: &str, budget_ms: u64, stdout_limit: u64) -> BoundedOutput {
    let deadline = Instant::now() + Duration::from_millis(budget_ms);
    run_until(shell(script), deadline, stdout_limit).unwrap()
}

#[test]
fn a_fast_child_and_a_slow_child_both_finish_normally() {
    let fast = run("printf done", 10_000, 1024);
    assert_eq!(fast.exit_code, Some(0));
    assert_eq!(fast.stdout, b"done");
    assert!(!fast.timed_out && !fast.output_truncated);
    // A child that outlives several backoff steps is still collected with
    // its exit code and output, not as a timeout.
    let slow = run("sleep 0.3; printf late; exit 7", 10_000, 1024);
    assert_eq!(slow.exit_code, Some(7));
    assert_eq!(slow.stdout, b"late");
    assert!(!slow.timed_out && !slow.output_truncated);
}

#[test]
fn both_pipes_are_drained_while_the_child_runs() {
    // Each stream is far larger than a pipe buffer. An undrained stderr
    // would block the child before it writes stdout.
    let output = run(
        "head -c 1000000 /dev/zero >&2; head -c 1000000 /dev/zero; printf x >&2",
        10_000,
        2_000_000,
    );
    assert_eq!(output.exit_code, Some(0));
    assert_eq!(output.stdout.len(), 1_000_000);
    assert!(!output.timed_out && !output.output_truncated);
}

#[test]
fn an_output_overflow_is_truncation_not_a_timeout() {
    let output = run("head -c 1000000 /dev/zero; sleep 10", 10_000, 1_000);
    assert!(output.output_truncated, "the overflow was reported");
    assert!(!output.timed_out, "an overflow is not a timeout");
    assert!(output.stdout.len() <= 1_000);
}

#[test]
fn an_expired_deadline_is_a_timeout_not_truncation() {
    let output = run("sleep 10", 100, 1_000);
    assert!(output.timed_out);
    assert!(!output.output_truncated);
    assert_eq!(output.exit_code, None);
}
