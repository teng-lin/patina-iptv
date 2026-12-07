//! Fresh-process checks must never leave a stuck child behind.
// The memory harness spawns children but no cipher workers of its own.
#![allow(dead_code)]
use std::fs::{self, File};
use std::{
    io,
    process::{Command, Output},
    time::{Duration, Instant},
};

pub fn child(test: &str, marker: &str, timeout: Duration) -> io::Result<Output> {
    // A verbose failure must not fill a pipe while the parent waits for exit.
    let captured = tempfile::tempdir()?;
    let stdout = captured.path().join("stdout");
    let stderr = captured.path().join("stderr");
    let mut child = Command::new(std::env::current_exe()?)
        .args(["--exact", test, "--include-ignored", "--nocapture"])
        .env(marker, "1")
        .stdout(File::create(&stdout)?)
        .stderr(File::create(&stderr)?)
        .spawn()?;
    let deadline = Instant::now() + timeout;
    let output = |status| -> io::Result<Output> {
        Ok(Output {
            status,
            stdout: fs::read(&stdout)?,
            stderr: fs::read(&stderr)?,
        })
    };
    loop {
        let status = match child.try_wait() {
            Ok(status) => status,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        if let Some(status) = status {
            let output = output(status)?;
            if !String::from_utf8_lossy(&output.stdout).contains("running 1 test") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "child selector {test:?} must execute exactly one test ({}):\n{}\n{}",
                        output.status,
                        String::from_utf8_lossy(&output.stdout),
                        String::from_utf8_lossy(&output.stderr)
                    ),
                ));
            }
            return Ok(output);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let output = output(child.wait()?)?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "test child {test:?} timed out and was reaped:\n{}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Joins every cipher worker of a child before it exits. Leaving
/// `thread::scope` only waits for each closure to return; the OS thread then
/// runs its thread-local destructors, OpenSSL's per-thread cleanup among
/// them. If that overlaps `OPENSSL_cleanup` at exit (registered with
/// `atexit`), both free the thread's handler list: a double free. `join`
/// waits for the thread to terminate, destructors included.
pub fn join_terminated<T>(workers: Vec<std::thread::ScopedJoinHandle<'_, T>>) {
    for worker in workers {
        if let Err(panic) = worker.join() {
            std::panic::resume_unwind(panic);
        }
    }
}
