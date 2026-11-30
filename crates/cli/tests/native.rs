use std::path::PathBuf;
use std::process::Command;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("rapira26_native_{name}_{}", std::process::id()));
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

#[cfg(not(feature = "ffi"))]
#[test]
fn direct_ffi_requires_the_optional_feature() {
    let directory = TestDirectory::new("feature_disabled");
    let source = directory.0.join("program.rap");
    for program in [
        "си_тип(\"int\")",
        "подкл_си(\"libm.so.6\", \"sin\", (), пусто)",
    ] {
        std::fs::write(&source, format!("проверка := {program}\n")).unwrap();
        let output = cli().arg(&source).output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--features ffi"));
    }
}

#[test]
fn native_binding_survives_bytefile_round_trip() {
    let directory = TestDirectory::new("round_trip");
    let source = directory.0.join("program.rap");
    let bytefile = directory.0.join("program.rbc");
    std::fs::write(
        &source,
        "ф := подкл_си(\"libm\", \"hypot\")\nвывод: ф(3, 4)\n",
    )
    .unwrap();
    let compiled = cli()
        .args(["--дамп", "rbc-bin", "--вывод"])
        .arg(&bytefile)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(compiled.stdout.is_empty());
    let decoded = cli()
        .args(["--дамп", "rbc-text"])
        .arg(&bytefile)
        .output()
        .unwrap();
    assert!(
        decoded.status.success(),
        "{}",
        String::from_utf8_lossy(&decoded.stderr)
    );
    assert!(String::from_utf8_lossy(&decoded.stdout).contains("CALL Native 2"));

    // The bytefile resolves symbolic names again in a fresh VM process.
    let executed = cli().arg(&bytefile).output().unwrap();
    assert!(
        executed.status.success(),
        "{}",
        String::from_utf8_lossy(&executed.stderr)
    );
    assert_eq!(executed.stdout, b"5.0\n");
}

#[test]
fn native_errors_are_reported_without_panicking() {
    let directory = TestDirectory::new("errors");
    let source = directory.0.join("program.rap");
    for (program, expected) in [
        ("подкл_си()", "ожидает два аргумента"),
        ("подкл_си(\"libm\")", "ожидает два аргумента"),
        ("подкл_си(\"libm\", \"sin\", 0)", "ожидает два аргумента"),
        ("подкл_си(1, \"sin\")", "должно быть текстом"),
        ("подкл_си(\"libm\", нет)", "должно быть текстом"),
        (
            "подкл_си(\"нет_модуля\", \"sin\")",
            "Не найден нативный модуль",
        ),
        ("подкл_си(\"libm\", \"нет_функции\")", "Не найдена функция"),
        (
            "подкл_си(\"libm\", \"hypot\")(\"текст\", 4)",
            "Ожидалось число",
        ),
        ("подкл_си(\"libm\", \"hypot\")(3, да)", "Ожидалось число"),
        ("подкл_си(\"libm\", \"hypot\")(3)", "Callable expects"),
    ] {
        std::fs::write(&source, format!("проверка := {program}\n")).unwrap();
        let output = cli().arg(&source).output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{program}");
        assert!(error.contains(expected), "{program}: {error}");
        assert!(!error.contains("panicked"), "{program}: {error}");
    }
}

#[test]
fn native_calls_can_discard_results_and_repeat() {
    let directory = TestDirectory::new("repeat");
    let source = directory.0.join("program.rap");
    std::fs::write(
        &source,
        r#"
подкл_си("libm", "sin")
ф := подкл_си("libm", "hypot")
повтор 1000 цикл
    ф(3.0, 4.0)
вывод: ф(8, 15)
"#,
    )
    .unwrap();
    let output = cli().arg(&source).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"17.0\n");
}
