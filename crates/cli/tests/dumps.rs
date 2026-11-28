use std::path::PathBuf;
use std::process::{Command, Output};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rapira26_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_рапик"))
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn dumps_to_stdout_and_files_without_executing() {
    let directory = TestDirectory::new("dump_modes");
    let source = directory.0.join("program.rap");
    // Execution would produce a runtime error, so success also checks that dumping exits.
    std::fs::write(&source, "вывод: 42\nвывод: 1 / 0\n").unwrap();

    for mode in ["ast", "rbc-bin", "rbc-text", "rbc-ir"] {
        let output = cli().arg(&source).args(["--дамп", mode]).output().unwrap();
        assert_success(&output);
        assert!(!output.stdout.is_empty());

        if mode != "rbc-bin" {
            let text = std::str::from_utf8(&output.stdout).unwrap();
            let expected = match mode {
                "ast" => "Literal",
                "rbc-text" => "CONST 42",
                "rbc-ir" => "LABEL program::<init>",
                _ => unreachable!(),
            };
            assert!(text.contains(expected), "{mode}: {text}");
        }

        let destination = directory.0.join(mode);
        let saved = cli()
            .arg(&source)
            .args(["--дамп", mode, "--вывод"])
            .arg(&destination)
            .output()
            .unwrap();
        assert_success(&saved);
        assert!(saved.stdout.is_empty());
        assert_eq!(std::fs::read(destination).unwrap(), output.stdout);
    }
}

#[test]
fn binary_dump_round_trips_and_can_be_disassembled() {
    let directory = TestDirectory::new("dump_round_trip");
    let source = directory.0.join("program.рап");
    let bytefile = directory.0.join("program.rbc");
    std::fs::write(&source, "вывод: 42\n").unwrap();
    let compiled = cli()
        .arg(&source)
        .args(["--дамп", "rbc-bin"])
        .output()
        .unwrap();
    assert_success(&compiled);
    std::fs::write(&bytefile, &compiled.stdout).unwrap();

    let executed = cli().arg(&bytefile).output().unwrap();
    assert_success(&executed);
    assert_eq!(executed.stdout, b"42\n");

    let copied = cli()
        .arg(&bytefile)
        .args(["--дамп", "rbc-bin"])
        .output()
        .unwrap();
    assert_success(&copied);
    assert_eq!(copied.stdout, compiled.stdout);

    let decoded = cli()
        .arg(&bytefile)
        .args(["--дамп", "rbc-text"])
        .output()
        .unwrap();
    assert_success(&decoded);
    assert!(String::from_utf8_lossy(&decoded.stdout).contains("CONST 42"));

    for mode in ["ast", "rbc-ir"] {
        let rejected = cli()
            .arg(&bytefile)
            .args(["--дамп", mode])
            .output()
            .unwrap();
        assert!(!rejected.status.success());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("нужен исходный файл"));
    }
}

#[test]
fn rejects_invalid_arguments_and_output_paths() {
    let directory = TestDirectory::new("dump_errors");
    let source = directory.0.join("program.rap");
    std::fs::write(&source, "вывод: 42\n").unwrap();

    assert!(!cli().output().unwrap().status.success());
    for arguments in [
        vec!["--вывод", "unused"],
        vec!["--дамп", "unknown"],
        vec!["--дамп", "ast", "--дамп-код"],
    ] {
        assert!(
            !cli()
                .arg(&source)
                .args(arguments)
                .output()
                .unwrap()
                .status
                .success()
        );
    }

    let failed_write = cli()
        .arg(&source)
        .args(["--дамп", "ast", "--вывод"])
        .arg(&directory.0)
        .output()
        .unwrap();
    assert!(!failed_write.status.success());
    assert!(String::from_utf8_lossy(&failed_write.stderr).contains("Не удалось записать"));

    let bytefile = directory.0.join("invalid.rbc");
    std::fs::write(&bytefile, b"invalid").unwrap();
    assert!(!cli().arg(&bytefile).output().unwrap().status.success());
    assert!(
        !cli()
            .args([&bytefile, &source])
            .output()
            .unwrap()
            .status
            .success()
    );

    // A valid container with an invalid opcode reaches the interpreter's Result path.
    let mut invalid_code = vm_core::bytefile::Bytefile::new();
    invalid_code.add_string("main".to_string());
    invalid_code.add_public_symbol("main", 0).unwrap();
    invalid_code.code_section = vec![0xff];
    std::fs::write(&bytefile, invalid_code.encode()).unwrap();
    let interpreter_error = cli().arg(&bytefile).output().unwrap();
    assert!(!interpreter_error.status.success());
    assert!(String::from_utf8_lossy(&interpreter_error.stderr).contains("Invalid opcode"));
}
