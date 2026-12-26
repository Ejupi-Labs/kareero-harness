    let mut exchanges = 0;
    for (stage, expected, mark) in [
        ("save", 0, "saved criteria HTTP stage save: 0 requests"),
        (
            "reopen_and_confirm",
            1,
            "saved criteria HTTP stage reopen_and_confirm: 1 request",
        ),
        ("remove", 0, "saved criteria HTTP stage remove: 0 requests"),
        (
            "reopen_removed",
            0,
            "saved criteria HTTP stage reopen_removed: 0 requests",
        ),
    ] {
        let completed = root.path().join("completed");
        let observed = root.path().join("http-observed");
        assert!(!completed.exists() && !observed.exists());
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                &format!("{module}::visit_goal_in_a_separate_process"),
            ])
            .env(STAGE, stage)
            .env(OWNER, &owner)
            .current_dir(root.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success()
                && stdout.contains("running 1 test")
                && stdout.contains("1 passed; 0 failed"),
            "saved criteria HTTP child failed in stage {stage}"
        );
        assert!(fs::read_to_string(&completed).unwrap() == stage);
        assert!(fs::read_to_string(&observed).unwrap() == format!("{stage}:{expected}"));
        fs::remove_file(completed).unwrap();
        fs::remove_file(observed).unwrap();
        exchanges += expected;
        println!("{mark}");
    }
    assert_eq!(exchanges, 1);
    println!("saved criteria HTTP complete: 1 request");
