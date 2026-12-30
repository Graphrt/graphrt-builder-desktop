//! Opening graphrt again after an update was installed ("Restart to update").
//!
//! On Windows, on macOS (through LaunchServices) and on Linux outside an AppImage this is
//! Tauri's own restart ([`tauri::AppHandle::request_restart`]), the same call
//! `tauri-plugin-process` made before.
//!
//! In a Linux AppImage Tauri's restart starts `$APPIMAGE` with this process's whole
//! environment, which still holds what the old bundle's `AppRun` added for itself
//! (`LD_LIBRARY_PATH` into the old bundle, …). The new AppImage's start script begins with
//! `#! /usr/bin/env bash`, and on Ubuntu 26.04 `/usr/bin/env` then loads the old bundle's
//! libsystemd and stops at once (``version `LIBSYSTEMD_254' not found``): the window
//! closes and nothing opens. So here the new copy gets:
//! - the computer's own environment ([`crate::child_env`], the rules the file manager,
//!   Node.js and the AI tools on this computer get when graphrt starts them), without the
//!   `GDK_BACKEND` graphrt set for itself ([`crate::linux_display`]), so X11 and Wayland
//!   sessions get what they had;
//! - the same command line arguments, in the folder this copy was started from
//!   ([`starting_folder`]), not in the old bundle;
//! - none of this copy's open files: the AppImage runtime leaves the keep-alive pipe of the
//!   old bundle's mount open, and a new copy holding it would keep the old bundle mounted
//!   (with the replaced file's disk space) until it quits;
//! - [`PREVIOUS_COPY_VAR`] with this process's id: the new copy waits until this one has
//!   quit before it registers as the single instance ([`wait_for_previous_copy`]), so it
//!   does not hand its window over to the copy that is closing.
//!
//! This copy watches the new one for [`START_CHECK`] before it quits. A new copy that
//! ended in that time did not start (a healthy one is still waiting for this one), and
//! the command returns an error: the update stays installed and the window says to open
//! graphrt again. What fails later than that cannot be known before quitting.

use std::ffi::OsString;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::child_env::EnvFix;

/// Environment variable naming the copy that started this one after an update (its
/// process id). Read and removed by [`wait_for_previous_copy`] at the start of `main`.
pub const PREVIOUS_COPY_VAR: &str = "GRAPHRT_RELAUNCHED_FROM_PID";

/// How long the old copy watches the new one before it quits.
pub const START_CHECK: Duration = Duration::from_secs(3);
const START_CHECK_POLL: Duration = Duration::from_millis(50);

/// How long a new copy waits for the old one to quit. After that it starts anyway.
const PREVIOUS_COPY_WAIT: Duration = Duration::from_secs(30);
#[cfg(target_os = "linux")]
const PREVIOUS_COPY_POLL: Duration = Duration::from_millis(100);

/// How the running app opens again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelaunchWay {
    /// Tauri's restart (Windows, macOS, Linux outside an AppImage).
    Tauri,
    /// Start this AppImage file (Linux) with the computer's own environment.
    AppImage(PathBuf),
}

/// How to open the app again, from the `APPIMAGE` path Tauri found at start-up (`None`
/// outside an AppImage). Only Linux starts AppImages.
pub fn relaunch_way(appimage: Option<OsString>) -> RelaunchWay {
    match appimage {
        Some(path) if cfg!(target_os = "linux") && !path.is_empty() => RelaunchWay::AppImage(PathBuf::from(path)),
        _ => RelaunchWay::Tauri,
    }
}

/// The command that starts the new AppImage: `arguments` are this copy's own (without
/// the program), `folder` the folder it starts in ([`starting_folder`]), `fixes` turn this
/// process's environment into the computer's own ([`crate::child_env::host_env_fixes`]),
/// `gdk_backend_set_here` says graphrt set `GDK_BACKEND` itself, `own_pid` is this process.
pub fn appimage_command(
    appimage: &std::path::Path,
    arguments: &[OsString],
    folder: &std::path::Path,
    fixes: &[EnvFix],
    gdk_backend_set_here: bool,
    own_pid: u32,
) -> Command {
    let mut command = Command::new(appimage);
    command.args(arguments);
    command.current_dir(folder);
    graphrt_core::child_env::apply_env_fixes(&mut command, fixes);
    if gdk_backend_set_here {
        command.env_remove("GDK_BACKEND");
    }
    command.env(PREVIOUS_COPY_VAR, own_pid.to_string());
    // Its own process group: a signal meant for the closing copy (e.g. from the terminal
    // it was started in) does not reach the new one.
    command.stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(target_os = "linux")]
    close_inherited_files(&mut command);
    command
}

/// Marks every file this process has open above stdin, stdout and stderr close-on-exec in
/// the child only (between fork and exec), so the new copy gets none of them: not the old
/// bundle's keep-alive pipe and mount folder, which the AppImage runtime hands down without
/// close-on-exec. Rust's own error pipe is close-on-exec already, so a failed start is still
/// reported. A kernel without `close_range` (before 5.11) leaves them open, as before.
#[cfg(target_os = "linux")]
fn close_inherited_files(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: the closure runs in the forked child before exec and only makes one raw
    // system call, which is async-signal-safe; it touches no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            let first: libc::c_uint = 3;
            let _ = libc::syscall(libc::SYS_close_range, first, libc::c_uint::MAX, libc::CLOSE_RANGE_CLOEXEC);
            Ok(())
        });
    }
}

/// The folder the new copy starts in: the one this copy was started from (`OWD`, which the
/// AppImage runtime sets), else the home folder, else `/`. Not this process's own working
/// folder: the old bundle's `AppRun` moved into the bundle, which goes away after this copy
/// quits (and a process still in it would keep the old bundle from being unmounted).
pub fn starting_folder(owd: Option<OsString>, home: Option<OsString>) -> PathBuf {
    [owd, home]
        .into_iter()
        .flatten()
        .map(PathBuf::from)
        .find(|folder| folder.is_absolute() && folder.is_dir())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// What [`watch_start`] saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartCheck {
    /// Still running at the end of the check.
    Running,
    /// Ended during the check: it did not start.
    Ended(ExitStatus),
}

/// Watches `child` for `how_long` and tells whether it ended in that time.
pub fn watch_start(child: &mut Child, how_long: Duration, poll: Duration) -> std::io::Result<StartCheck> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(StartCheck::Ended(status));
        }
        if started.elapsed() >= how_long {
            return Ok(StartCheck::Running);
        }
        std::thread::sleep(poll);
    }
}

/// Why the new copy could not be started. The update itself is installed.
#[derive(Debug, thiserror::Error)]
pub enum RelaunchError {
    #[error("could not start {}: {error}", path.display())]
    Spawn { path: PathBuf, error: std::io::Error },
    #[error("the new version ended right after it started ({status})")]
    Ended { status: ExitStatus },
}

/// Starts the AppImage at `appimage` for this process and checks it started (see the
/// module docs). On success the caller quits this copy.
pub fn start_appimage(appimage: &std::path::Path, arguments: &[OsString]) -> Result<(), RelaunchError> {
    let folder = starting_folder(std::env::var_os("OWD"), std::env::var_os("HOME"));
    let mut command = appimage_command(
        appimage,
        arguments,
        &folder,
        crate::child_env::host_env_fixes(),
        gdk_backend_set_by_graphrt(),
        std::process::id(),
    );
    let mut child = command.spawn().map_err(|error| RelaunchError::Spawn { path: appimage.to_path_buf(), error })?;
    match watch_start(&mut child, START_CHECK, START_CHECK_POLL) {
        Ok(StartCheck::Running) => Ok(()),
        Ok(StartCheck::Ended(status)) => Err(RelaunchError::Ended { status }),
        // Nothing more can be known: quitting is what Tauri's restart does too.
        Err(error) => {
            log::warn!("could not watch the new version start, quitting anyway: {error}");
            Ok(())
        }
    }
}

/// Whether graphrt set `GDK_BACKEND` itself at start-up (only on Linux, see [`crate::linux_display`]).
fn gdk_backend_set_by_graphrt() -> bool {
    #[cfg(target_os = "linux")]
    let set_here = crate::linux_display::gdk_backend_set_by_graphrt();
    #[cfg(not(target_os = "linux"))]
    let set_here = false;
    set_here
}

/// When this copy was started by an older one after an update ([`PREVIOUS_COPY_VAR`]),
/// waits until that one has quit (at most [`PREVIOUS_COPY_WAIT`]), so this copy becomes the
/// single instance instead of handing its window to the copy that is closing. Removes the
/// variable, so programs graphrt starts do not see it.
///
/// Call first in `main`, while the process is still single-threaded.
pub fn wait_for_previous_copy() {
    let Some(value) = std::env::var_os(PREVIOUS_COPY_VAR) else {
        return;
    };
    // SAFETY (soundness, not an `unsafe` block): `remove_var` races with environment
    // reads in other threads; this runs in `main` before any other thread exists (see
    // `linux_display::apply_appimage_wayland_workaround`, this crate is edition 2021).
    std::env::remove_var(PREVIOUS_COPY_VAR);
    let Some(pid) = previous_pid(&value, std::process::id()) else {
        return;
    };
    if !wait_until_gone(pid, PREVIOUS_COPY_WAIT) {
        // No logger exists yet this early.
        eprintln!(
            "graphrt: the copy that started this one (process {pid}) is still running after {} s; starting anyway",
            PREVIOUS_COPY_WAIT.as_secs()
        );
    }
}

/// The process id in [`PREVIOUS_COPY_VAR`], or `None` when it is not one (or is this process).
pub fn previous_pid(value: &std::ffi::OsStr, own_pid: u32) -> Option<u32> {
    value.to_str()?.trim().parse::<u32>().ok().filter(|pid| *pid > 1 && *pid != own_pid)
}

/// Waits until process `pid` has ended (at most `how_long`); true when it did.
#[cfg(target_os = "linux")]
pub fn wait_until_gone(pid: u32, how_long: Duration) -> bool {
    let started = Instant::now();
    while is_running(pid) {
        if started.elapsed() >= how_long {
            return false;
        }
        std::thread::sleep(PREVIOUS_COPY_POLL);
    }
    true
}

/// Only Linux starts a new copy this way; elsewhere there is nothing to wait for.
#[cfg(not(target_os = "linux"))]
pub fn wait_until_gone(_pid: u32, _how_long: Duration) -> bool {
    true
}

/// Whether process `pid` still runs. A process that ended but was not collected by its
/// parent yet (a zombie) has closed its D-Bus connection, so it counts as gone.
#[cfg(target_os = "linux")]
pub fn is_running(pid: u32) -> bool {
    match std::fs::read_to_string(Path::new("/proc").join(pid.to_string()).join("stat")) {
        Ok(stat) => !matches!(process_state(&stat), Some('Z' | 'X' | 'x')),
        Err(_) => false,
    }
}

/// The state letter of a `/proc/<pid>/stat` line (after the name in parentheses, which
/// may hold spaces and parentheses itself).
pub fn process_state(stat: &str) -> Option<char> {
    let (_, after_name) = stat.rsplit_once(')')?;
    after_name.trim_start().chars().next()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    fn fixes_of_an_appimage() -> Vec<EnvFix> {
        let appdir = std::path::Path::new("/tmp/.mount_graphrOLD123");
        let vars = [
            ("LD_LIBRARY_PATH", "/tmp/.mount_graphrOLD123/usr/lib/:/tmp/.mount_graphrOLD123/usr/lib64/:"),
            ("PATH", "/tmp/.mount_graphrOLD123/usr/bin/:/usr/local/bin:/usr/bin"),
            ("XDG_DATA_DIRS", "/tmp/.mount_graphrOLD123/usr/share/:/usr/share:/usr/local/share"),
            ("GTK_PATH", "/tmp/.mount_graphrOLD123//usr/lib/gtk-3.0"),
            ("APPDIR", "/tmp/.mount_graphrOLD123"),
            ("APPIMAGE", "/home/me/Apps/graphrt.AppImage"),
            ("OWD", "/home/me"),
            ("HOME", "/home/me"),
            ("WAYLAND_DISPLAY", "wayland-0"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        graphrt_core::child_env::appimage_env_fixes(vars, appdir)
    }

    fn env_of(command: &Command) -> Vec<(String, Option<String>)> {
        command
            .get_envs()
            .map(|(name, value)| {
                (name.to_string_lossy().into_owned(), value.map(|value| value.to_string_lossy().into_owned()))
            })
            .collect()
    }

    /// Unix only: elsewhere `/tmp/...` is no absolute path and lists are not split on `:`.
    #[cfg(unix)]
    #[test]
    fn the_new_appimage_gets_the_computers_environment_and_the_same_arguments() {
        let arguments = [OsString::from("--minimized"), OsString::from("a b")];
        let command = appimage_command(
            std::path::Path::new("/home/me/Apps/graphrt.AppImage"),
            &arguments,
            std::path::Path::new("/home/me"),
            &fixes_of_an_appimage(),
            false,
            4242,
        );
        assert_eq!(command.get_program(), OsStr::new("/home/me/Apps/graphrt.AppImage"));
        assert_eq!(command.get_current_dir(), Some(std::path::Path::new("/home/me")));
        assert_eq!(command.get_args().collect::<Vec<_>>(), vec![OsStr::new("--minimized"), OsStr::new("a b")]);
        let env = env_of(&command);
        let value = |name: &str| env.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone());
        // What the old bundle added is gone; the rest of a list stays.
        assert_eq!(value("LD_LIBRARY_PATH"), Some(None));
        assert_eq!(value("GTK_PATH"), Some(None));
        assert_eq!(value("APPDIR"), Some(None));
        assert_eq!(value("PATH"), Some(Some("/usr/local/bin:/usr/bin".to_owned())));
        assert_eq!(value("XDG_DATA_DIRS"), Some(Some("/usr/share:/usr/local/share".to_owned())));
        // The AppImage runtime sets these again for the new copy.
        assert_eq!(value("APPIMAGE"), Some(None));
        assert_eq!(value("OWD"), Some(None));
        // The new copy waits for this one.
        assert_eq!(value(PREVIOUS_COPY_VAR), Some(Some("4242".to_owned())));
        // Untouched: inherited as they are (the display of an X11 or Wayland session).
        assert_eq!(value("HOME"), None);
        assert_eq!(value("WAYLAND_DISPLAY"), None);
        assert_eq!(value("DISPLAY"), None);
        // GDK_BACKEND stays as the person set it.
        assert_eq!(value("GDK_BACKEND"), None);
    }

    #[test]
    fn the_gdk_backend_graphrt_chose_for_itself_is_not_passed_on() {
        let command = appimage_command(
            std::path::Path::new("/a/graphrt.AppImage"),
            &[],
            std::path::Path::new("/"),
            &fixes_of_an_appimage(),
            true,
            7,
        );
        let env = env_of(&command);
        assert!(env.contains(&("GDK_BACKEND".to_owned(), None)));
        assert_eq!(command.get_args().count(), 0);
    }

    #[test]
    fn outside_an_appimage_tauri_restarts_the_app() {
        assert_eq!(relaunch_way(None), RelaunchWay::Tauri);
        assert_eq!(relaunch_way(Some(OsString::new())), RelaunchWay::Tauri);
        let in_appimage = relaunch_way(Some(OsString::from("/home/me/graphrt.AppImage")));
        if cfg!(target_os = "linux") {
            assert_eq!(in_appimage, RelaunchWay::AppImage(PathBuf::from("/home/me/graphrt.AppImage")));
        } else {
            assert_eq!(in_appimage, RelaunchWay::Tauri);
        }
    }

    #[test]
    fn outside_an_appimage_nothing_is_changed_in_the_environment() {
        // The test runner is no AppImage: no fixes, only the marker for the new copy.
        assert!(crate::child_env::host_env_fixes().is_empty());
        let command = appimage_command(
            std::path::Path::new("/a/graphrt"),
            &[],
            std::path::Path::new("/"),
            crate::child_env::host_env_fixes(),
            false,
            9,
        );
        assert_eq!(env_of(&command), vec![(PREVIOUS_COPY_VAR.to_owned(), Some("9".to_owned()))]);
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_that_ends_at_once_did_not_start() {
        let mut child = Command::new("/bin/sh").args(["-c", "exit 3"]).spawn().unwrap();
        let seen = watch_start(&mut child, Duration::from_secs(5), Duration::from_millis(10)).unwrap();
        match seen {
            StartCheck::Ended(status) => assert_eq!(status.code(), Some(3)),
            StartCheck::Running => panic!("the copy ended"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_still_running_after_the_check_started() {
        let mut child = Command::new("/bin/sh").args(["-c", "sleep 5"]).spawn().unwrap();
        let seen = watch_start(&mut child, Duration::from_millis(200), Duration::from_millis(10)).unwrap();
        assert_eq!(seen, StartCheck::Running);
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn the_new_copy_starts_where_this_one_was_started_never_in_the_old_bundle() {
        let started_in = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let folder = |owd: Option<&std::path::Path>, home: Option<&std::path::Path>| {
            starting_folder(owd.map(OsString::from), home.map(OsString::from))
        };
        assert_eq!(folder(Some(started_in.path()), Some(home.path())), started_in.path());
        // The folder it was started in is gone, or the runtime did not say: the home folder.
        assert_eq!(folder(Some(&started_in.path().join("gone")), Some(home.path())), home.path());
        assert_eq!(folder(None, Some(home.path())), home.path());
        assert_eq!(folder(Some(std::path::Path::new("relative")), None), std::path::Path::new("/"));
        assert_eq!(folder(None, None), std::path::Path::new("/"));
    }

    /// A file open in this process without close-on-exec (as the AppImage runtime hands down
    /// its keep-alive pipe) is not open in the new copy, and stays open here.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_new_copy_gets_none_of_this_copys_open_files() {
        let file = tempfile::tempfile().unwrap();
        // `dup` makes a descriptor without close-on-exec, like the runtime's pipe.
        use std::os::fd::AsRawFd;
        let inherited = unsafe { libc::dup(file.as_raw_fd()) };
        assert!(inherited > 2);
        let arguments = [OsString::from("-c"), OsString::from("ls /proc/self/fd")];
        let output =
            appimage_command(std::path::Path::new("/bin/sh"), &arguments, std::path::Path::new("/"), &[], false, 9)
                .output()
                .unwrap();
        let open: Vec<String> = String::from_utf8_lossy(&output.stdout).split_whitespace().map(str::to_owned).collect();
        assert!(open.contains(&"0".to_owned()) && open.contains(&"1".to_owned()), "{open:?}");
        assert!(!open.contains(&inherited.to_string()), "fd {inherited} reached the child: {open:?}");
        // Still open in this process.
        assert_ne!(unsafe { libc::fcntl(inherited, libc::F_GETFD) }, -1);
        unsafe { libc::close(inherited) };
    }

    #[test]
    fn the_previous_copy_is_a_real_other_process_id() {
        assert_eq!(previous_pid(OsStr::new("4242"), 10), Some(4242));
        assert_eq!(previous_pid(OsStr::new(" 4242\n"), 10), Some(4242));
        assert_eq!(previous_pid(OsStr::new("10"), 10), None);
        assert_eq!(previous_pid(OsStr::new("1"), 10), None);
        assert_eq!(previous_pid(OsStr::new("0"), 10), None);
        assert_eq!(previous_pid(OsStr::new("-5"), 10), None);
        assert_eq!(previous_pid(OsStr::new("graphrt"), 10), None);
    }

    #[test]
    fn reads_the_state_after_a_name_with_parentheses() {
        assert_eq!(process_state("4242 (graphrt) S 1 4242"), Some('S'));
        assert_eq!(process_state("4242 (a) b (c)) Z 1 4242"), Some('Z'));
        assert_eq!(process_state("garbage"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn waits_until_the_previous_copy_has_ended() {
        assert!(is_running(std::process::id()));
        // Never collected by this test until the end: it stays a zombie, which counts as gone.
        let mut child = Command::new("/bin/sh").args(["-c", "sleep 0.3"]).spawn().unwrap();
        assert!(is_running(child.id()));
        assert!(wait_until_gone(child.id(), Duration::from_secs(10)));
        assert!(!is_running(child.id()));
        child.wait().unwrap();
        assert!(!is_running(child.id()));

        let mut long = Command::new("/bin/sh").args(["-c", "sleep 5"]).spawn().unwrap();
        assert!(!wait_until_gone(long.id(), Duration::from_millis(250)));
        long.kill().unwrap();
        long.wait().unwrap();
    }
}
