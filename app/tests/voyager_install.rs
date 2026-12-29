#[cfg(target_os = "linux")]
mod linux {
    use std::{
        fs,
        os::unix::fs::symlink,
        path::{Path, PathBuf},
        process::{Command, Output},
    };

    const COMMAND: &str = env!("CARGO_BIN_EXE_voyager");

    fn run(program: &Path, home: &Path, arguments: &[&str]) -> Output {
        Command::new(program)
            .args(arguments)
            .env("HOME", home)
            .env_remove("HC_SESSION")
            .env_remove("HC_TERMINAL_ID")
            .output()
            .unwrap()
    }

    fn scratch(name: &str) -> PathBuf {
        let beside_test = std::env::current_exe()
            .unwrap()
            .with_file_name(format!("voyager-install-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&beside_test);
        fs::create_dir_all(&beside_test).unwrap();
        beside_test
    }

    #[test]
    fn the_version_flag_names_the_release() {
        let output = run(
            Path::new(COMMAND),
            Path::new("/nonexistent"),
            &["--version"],
        );
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("voyager {}\n", env!("CARGO_PKG_VERSION"))
        );
    }

    #[test]
    fn the_skill_flag_opens_with_the_full_path_for_an_agent_that_cannot_find_voyager() {
        let output = Command::new(COMMAND)
            .arg("--skill")
            .env_clear()
            .env("HOME", "/nonexistent")
            .output()
            .unwrap();
        assert!(output.status.success());
        let said = String::from_utf8_lossy(&output.stdout);
        let full = fs::canonicalize(COMMAND).unwrap();
        let opening = format!(
            "This command is at {}, and `voyager` is on PATH in most programs. An agent you start that can't find it needs this full path from you.\n\n",
            full.display()
        );
        assert!(said.starts_with(&opening), "{said}");
    }

    #[test]
    fn uninstall_run_from_the_command_link_removes_the_install_and_leaves_the_profile() {
        let home = scratch("uninstall");
        let data = home.join(".local/share");
        let root = data.join("voyagershell");
        let profile = data.join("voyagershell-profile");
        let build = root.join("builds/0.1.0");
        fs::create_dir_all(&build).unwrap();
        fs::hard_link(COMMAND, build.join("voyager")).unwrap();
        fs::write(build.join("voyager-shell"), "shell").unwrap();
        symlink("builds/0.1.0", root.join("current")).unwrap();
        fs::write(
            root.join("start.json"),
            format!(
                r#"{{"profile": "{}", "session": "voyager-daily"}}"#,
                profile.display()
            ),
        )
        .unwrap();
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("layout.json"), "yours").unwrap();
        fs::create_dir_all(home.join(".local/bin")).unwrap();
        let link = home.join(".local/bin/voyager");
        symlink(root.join("current/voyager"), &link).unwrap();
        fs::create_dir_all(data.join("applications")).unwrap();
        fs::write(
            data.join("applications/voyagershell.desktop"),
            format!("[Desktop Entry]\nExec={} start\n", link.display()),
        )
        .unwrap();

        let output = run(&link, &home, &["uninstall"]);
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(said.starts_with("Removed:\n"), "{said}");
        assert!(said.contains(&format!("  {}\n", build.display())), "{said}");
        assert!(
            said.ends_with(&format!(
                "Left alone: your profile at {}, your Core sessions and Herdr Core itself.\n",
                profile.display()
            )),
            "{said}"
        );
        assert!(!root.exists());
        assert!(link.symlink_metadata().is_err());
        assert!(!data.join("applications/voyagershell.desktop").exists());
        assert!(profile.join("layout.json").exists());
        fs::remove_dir_all(&home).unwrap();
    }
}
