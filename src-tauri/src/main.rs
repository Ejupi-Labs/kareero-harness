#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(target_os = "linux", test))]
fn needs_sandbox_handoff(
    force: Option<&std::ffi::OsStr>,
    disable: Option<&std::ffi::OsStr>,
) -> bool {
    force != Some(std::ffi::OsStr::new("1")) || disable.is_some()
}

#[cfg(target_os = "linux")]
fn sandbox_command(
    arg0: std::ffi::OsString,
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> std::process::Command {
    use std::os::unix::process::CommandExt;

    let mut command = std::process::Command::new("/proc/self/exe");
    command
        .arg0(arg0)
        .args(args)
        .env("WEBKIT_FORCE_SANDBOX", "1")
        .env_remove("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS");
    command
}

#[cfg(all(target_os = "linux", not(test)))]
fn ensure_webkit_sandbox() {
    use std::os::unix::process::CommandExt;

    const FORCE: &str = "WEBKIT_FORCE_SANDBOX";
    const DISABLE: &str = "WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS";
    if !needs_sandbox_handoff(
        std::env::var_os(FORCE).as_deref(),
        std::env::var_os(DISABLE).as_deref(),
    ) {
        return;
    }

    let mut args = std::env::args_os();
    let Some(arg0) = args.next() else {
        eprintln!("Kareero could not prepare Linux sandbox startup.");
        std::process::exit(1);
    };
    let _ = sandbox_command(arg0, args).exec();
    eprintln!("Kareero could not prepare Linux sandbox startup.");
    std::process::exit(1);
}

#[cfg(not(test))]
fn main() {
    #[cfg(kareero_letter_model)]
    if let Some(code) = kareero_lib::model_test_helper() {
        std::process::exit(i32::from(code));
    }
    #[cfg(target_os = "linux")]
    if let Some(code) = kareero_lib::mail_calibration::run_if_requested() {
        std::process::exit(i32::from(code));
    }
    #[cfg(windows)]
    {
        let mut arguments = std::env::args_os().skip(1);
        if arguments
            .next()
            .is_some_and(|argument| argument == campaign_launcher::WORKER_ARGUMENT)
        {
            let code = if arguments.next().is_some() {
                2
            } else {
                let entered = std::time::Instant::now();
                match kareero_lib::campaign::run_installed_sign_in_worker() {
                    Ok(()) => 0,
                    Err(stage) => stage.exit_code(entered.elapsed()),
                }
            };
            std::process::exit(code);
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(code) = kareero_lib::linux_package_diagnostic(
            std::env::args_os().skip(1),
            Some(kareero_lib::local_letter_counter_link_available),
        ) {
            std::process::exit(i32::from(code));
        }
        let mut arguments = std::env::args_os().skip(1);
        if arguments
            .next()
            .is_some_and(|argument| argument == "--check-local-letter-counter")
        {
            if arguments.next().is_some() {
                std::process::exit(2);
            }
            println!(
                "{}",
                if kareero_lib::local_letter_counter_link_available() {
                    "linked"
                } else {
                    "unavailable"
                }
            );
            return;
        }
        ensure_webkit_sandbox();
        #[cfg(feature = "cv-inspection-workspace")]
        if let Some(code) =
            kareero_lib::cv_workspace_request::before_today(std::env::args_os().skip(1))
        {
            std::process::exit(i32::from(code));
        }
        kareero_lib::mail_request_observer::start();
    }
    kareero_lib::run();
}

#[cfg(test)]
mod tests {
    use super::needs_sandbox_handoff;
    use std::ffi::OsStr;

    #[test]
    fn linux_sandbox_handoff_only_skips_the_exact_safe_environment() {
        let one = Some(OsStr::new("1"));
        assert!(!needs_sandbox_handoff(one, None));
        assert!(needs_sandbox_handoff(None, None));
        assert!(needs_sandbox_handoff(Some(OsStr::new("0")), None));
        assert!(needs_sandbox_handoff(one, Some(OsStr::new("0"))));
        assert!(needs_sandbox_handoff(one, Some(OsStr::new("1"))));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn sandbox_command_preserves_os_arguments_and_sets_only_required_overrides() {
        use std::{ffi::OsString, os::unix::ffi::OsStringExt};

        let value = OsString::from_vec(vec![b'a', 0xff, b'b']);
        let command = super::sandbox_command(OsString::from("original-argv0"), [value.clone()]);
        assert_eq!(command.get_program(), OsStr::new("/proc/self/exe"));
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![value.as_os_str()]
        );
        let env = command.get_envs().collect::<Vec<_>>();
        assert_eq!(env.len(), 2);
        assert!(env.contains(&(OsStr::new("WEBKIT_FORCE_SANDBOX"), Some(OsStr::new("1")))));
        assert!(env.contains(&(OsStr::new("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS"), None)));
    }
}
