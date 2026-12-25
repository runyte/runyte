// SPDX-License-Identifier: MPL-2.0

//! Ownership and resource limits for a bounded helper process on Windows.
//!
//! A job object is the Windows counterpart of the process group and
//! `setrlimit` pair the desktop helpers use on Unix: closing or terminating
//! the job ends every process in it, and its limits apply to each of them.
//! The job forbids breakaway, so a helper cannot start a process outside it.
//!
//! An owner assigns its child after the child has started, so a helper that
//! takes its input from its arguments could begin work before the owner's
//! limits apply. Such a helper calls [`restrict_current_process`] first, as a
//! Unix helper calls `setrlimit`; the owner's job then adds tree cleanup.

use std::{
    io,
    mem::{size_of_val, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    process::Child,
    ptr,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_LIMIT_PROCESS_TIME, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// What each process in a helper's job may use. `None` leaves a resource
/// unlimited.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Limits {
    /// Committed memory, in bytes.
    pub memory: Option<u64>,
    /// User-mode processor time, in seconds.
    pub cpu_seconds: Option<u64>,
}

/// A job that ends its processes when it is terminated or dropped.
#[derive(Debug)]
pub struct HelperJob(OwnedHandle);

impl HelperJob {
    pub fn new(limits: Limits) -> io::Result<Self> {
        Self::with_flags(limits, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
    }

    fn with_flags(limits: Limits, lifetime: u32) -> io::Result<Self> {
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // A successful creation transfers one handle to this owner.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        let mut information: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        let mut flags = lifetime | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        if let Some(memory) = limits.memory {
            flags |= JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            information.ProcessMemoryLimit = usize::try_from(memory).unwrap_or(usize::MAX);
        }
        if let Some(seconds) = limits.cpu_seconds {
            flags |= JOB_OBJECT_LIMIT_PROCESS_TIME;
            // The limit counts 100-nanosecond ticks.
            information.BasicLimitInformation.PerProcessUserTimeLimit =
                i64::try_from(seconds.saturating_mul(10_000_000)).unwrap_or(i64::MAX);
        }
        information.BasicLimitInformation.LimitFlags = flags;
        if unsafe {
            SetInformationJobObject(
                job.0.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&information as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&information) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Place a started child, and everything it starts afterwards, in the job.
    pub fn assign(&self, child: &Child) -> io::Result<()> {
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// End every process in the job. Ending an empty job succeeds.
    pub fn terminate(&self) -> io::Result<()> {
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// How many processes in the job are still running.
    pub fn active_processes(&self) -> io::Result<u32> {
        let mut information: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        if unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut information as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                size_of_val(&information) as u32,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(information.ActiveProcesses)
    }
}

/// Limit this process, and everything it starts, for the rest of its life.
///
/// The job is nested inside any job an owner assigns, so both sets of limits
/// hold. Its handle is deliberately never closed: the limits must outlive
/// every scope of the caller.
pub fn restrict_current_process(limits: Limits) -> io::Result<()> {
    let job = HelperJob::with_flags(limits, 0)?;
    if unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), GetCurrentProcess()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    std::mem::forget(job);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    fn wait_for(job: &HelperJob, processes: impl Fn(u32) -> bool) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let active = job.active_processes().unwrap();
            if processes(active) || Instant::now() > deadline {
                return active;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn system_program(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
            .join("System32")
            .join(name)
    }

    /// A command interpreter that starts a second, long-lived process.
    fn parent_with_a_descendant() -> Child {
        Command::new(system_program("cmd.exe"))
            .args(["/d", "/c"])
            .arg(system_program("ping.exe"))
            .args(["-n", "120", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn terminating_the_job_ends_the_child_and_its_descendant() {
        let job = HelperJob::new(Limits::default()).unwrap();
        let mut child = parent_with_a_descendant();
        job.assign(&child).unwrap();
        assert_eq!(wait_for(&job, |active| active >= 2), 2);
        job.terminate().unwrap();
        assert_eq!(wait_for(&job, |active| active == 0), 0);
        assert!(!child.wait().unwrap().success());
        // An empty job still accepts termination.
        job.terminate().unwrap();
    }

    #[test]
    fn dropping_the_job_ends_its_processes() {
        let job = HelperJob::new(Limits {
            memory: Some(1 << 30),
            cpu_seconds: Some(15),
        })
        .unwrap();
        let mut child = parent_with_a_descendant();
        job.assign(&child).unwrap();
        assert_eq!(wait_for(&job, |active| active >= 2), 2);
        let dropped = Instant::now();
        drop(job);
        // Closing the job reports no particular exit code. The descendant
        // would otherwise run for two minutes, so a prompt exit is the proof.
        child.wait().unwrap();
        assert!(dropped.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_process_past_its_processor_limit_is_ended() {
        let job = HelperJob::new(Limits {
            memory: None,
            cpu_seconds: Some(1),
        })
        .unwrap();
        // An endless loop in the command interpreter spends only user time.
        let mut child = Command::new(system_program("cmd.exe"))
            .args(["/d", "/c", "for /l %i in () do @rem"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        job.assign(&child).unwrap();
        assert_eq!(wait_for(&job, |active| active == 0), 0);
        assert!(!child.wait().unwrap().success());
    }
}
