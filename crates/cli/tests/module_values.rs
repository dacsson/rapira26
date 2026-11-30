use std::process::{Command, Output};

fn assert_output(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "инициализация\n21\n21\n22\n22\n42\n1\n99\n"
    );
}

#[test]
fn imported_values_share_storage_and_initialize_once_after_bytefile_roundtrip() {
    let directory =
        std::env::temp_dir().join(format!("rapira_module_values_{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for (name, source) in [
        (
            "общие.рап",
            "значение := 21\nячейка := (1,)\nвывод: \"инициализация\"\n",
        ),
        (
            "левый.рап",
            "подкл \"общие\" (значение, ячейка)\nфунк увеличить()\n  значение = значение + 1\n  ячейка[0] = 42\nфунк локально(значение)\n  возврат значение + 1\n",
        ),
        (
            "правый.рап",
            "подкл \"общие\" (значение)\nсекрет := 99\nфунк прочитать()\n  возврат значение\nфунк частное()\n  возврат секрет\n",
        ),
        (
            "запуск.рап",
            "подкл \"общие\" (значение, ячейка)\nподкл \"левый\" (увеличить, локально)\nподкл \"правый\" (прочитать, частное)\nвывод: значение\nвывод: прочитать()\nувеличить()\nвывод: значение\nвывод: прочитать()\nвывод: ячейка[0]\nвывод: локально(0)\nвывод: частное()\n",
        ),
    ] {
        std::fs::write(directory.join(name), source).unwrap();
    }
    let binary = env!("CARGO_BIN_EXE_рапик");
    let source = directory.join("запуск.рап");
    assert_output(Command::new(binary).arg(&source).output().unwrap());
    let bytefile = directory.join("program.rbc");
    let compilation = Command::new(binary)
        .args(["--дамп", "rbc-bin", "--вывод"])
        .arg(&bytefile)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        compilation.status.success(),
        "{}",
        String::from_utf8_lossy(&compilation.stderr)
    );
    assert_output(Command::new(binary).arg(&bytefile).output().unwrap());
    std::fs::remove_dir_all(directory).unwrap();
}
