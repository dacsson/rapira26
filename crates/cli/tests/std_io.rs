#![cfg(all(feature = "ffi", target_os = "linux"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!("rapira_std_io_{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        Self(directory)
    }

    fn cli(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_рапик"));
        command
            .current_dir(&self.0)
            .arg("--путь-стд")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std"));
        command
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn read_utf8_files_and_report_errors_from_source_and_saved_bytecode() {
    let directory = TestDirectory::new();
    for (name, bytes) in [
        ("empty.txt", vec![]),
        ("привет мир.txt", "Привет\n世界🙂\r\n".as_bytes().to_vec()),
        ("block.txt", vec![b'a'; 4096]),
        (
            "boundaries.txt",
            format!("{}€{}🙂\n", "a".repeat(4095), "b".repeat(4093)).into_bytes(),
        ),
        ("nul.txt", b"A\0B".to_vec()),
        ("invalid.txt", vec![0xff]),
        ("incomplete.txt", vec![0xe2, 0x82]),
    ] {
        std::fs::write(directory.0.join(name), bytes).unwrap();
    }
    std::fs::create_dir(directory.0.join("folder")).unwrap();
    let source = directory.0.join("read.рап");
    std::fs::write(&source, PROGRAM).unwrap();

    let output = directory.cli().arg(&source).output().unwrap();
    success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "да\n".repeat(14));

    let bytecode = directory.0.join("read.rbc");
    success(
        &directory
            .cli()
            .args(["--дамп", "rbc-bin", "--вывод"])
            .arg(&bytecode)
            .arg(&source)
            .output()
            .unwrap(),
    );
    let output = directory.cli().arg(bytecode).output().unwrap();
    success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "да\n".repeat(14));
}

const PROGRAM: &str = r#"
подкл "вв" (читать_текст)
подкл "результат" (Результат)

функ совпадает(путь, ожидаемое)
    выбор читать_текст(путь)
        при Ок(текст): возврат тип_текст(текст) и текст == ожидаемое
        при Ошибка(сбщ): вывод: "Неожиданная ошибка: ", сбщ
    возврат нет

функ ошибка(путь)
    выбор читать_текст(путь)
        при Ошибка(сбщ): возврат тип_текст(сбщ) и #сбщ > 0
    возврат нет

возврат_каретки := " "
возврат_каретки[0] = 13
вывод: совпадает("empty.txt", "")
вывод: совпадает("привет мир.txt", "Привет" + пс + "世界🙂" + возврат_каретки + пс)
вывод: совпадает("block.txt", "a" * 4096)
вывод: совпадает("boundaries.txt", "a" * 4095 + "€" + "b" * 4093 + "🙂" + пс)
с_нулём := "A B"
с_нулём[1] = 0
вывод: совпадает("nul.txt", с_нулём)
вывод: ошибка("invalid.txt")
вывод: ошибка("incomplete.txt")
вывод: ошибка("missing.txt")
вывод: ошибка("folder")
вывод: ошибка(42)
вывод: ошибка(пусто)
вывод: ошибка("")
нулевой_путь := "ab"
нулевой_путь[1] = 0
вывод: ошибка(нулевой_путь)
повторные := да
для индекс от 0 до 31 цикл
    если не совпадает("empty.txt", "") то повторные = нет
    если не ошибка("invalid.txt") то повторные = нет
    если не ошибка("folder") то повторные = нет
вывод: повторные
"#;
