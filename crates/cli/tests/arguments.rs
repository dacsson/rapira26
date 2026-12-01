use std::path::PathBuf;
use std::process::{Command, Output};

struct Program(PathBuf);

impl Program {
    fn new(name: &str, source: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("rapira_args_{name}_{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("program.рап");
        std::fs::write(&path, source).unwrap();
        Self(path)
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_рапик"))
            .arg(&self.0)
            .arg("--")
            .args(arguments)
            .output()
            .unwrap()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        std::fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}

fn output(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn arguments_after_separator_are_program_text_values() {
    let program = Program::new(
        "text",
        "вывод: #АРГИ()\nдля индекс от 0 до #АРГИ() - 1 цикл\n  вывод: АРГИ()[индекс]\n",
    );
    assert_eq!(output(program.run(&[])), "0\n");
    assert_eq!(
        output(program.run(&["Привет", "two words", "--дамп", "", "--"])),
        "5\nПривет\ntwo words\n--дамп\n\n--\n"
    );
    let without_separator = Command::new(env!("CARGO_BIN_EXE_рапик"))
        .arg(&program.0)
        .arg("--program-option")
        .output()
        .unwrap();
    assert!(!without_separator.status.success());
}

#[test]
fn arguments_are_available_during_module_initialization_and_in_functions() {
    let program = Program::new(
        "modules",
        "подкл \"helper\" (прочитать)\nвывод: АРГИ()[0]\nвывод: прочитать()\n",
    );
    std::fs::write(
        program.0.parent().unwrap().join("helper.рап"),
        "вывод: АРГИ()[0]\nфунк прочитать()\n  возврат АРГИ()[0]\n",
    )
    .unwrap();
    assert_eq!(output(program.run(&["модуль"])), "модуль\nмодуль\nмодуль\n");
}

#[test]
fn saved_bytecode_uses_execution_arguments_instead_of_compilation_arguments() {
    let program = Program::new("rbc", "вывод: #АРГИ()\nвывод: АРГИ()[0]\n");
    let bytefile = program.0.with_extension("rbc");
    output(
        Command::new(env!("CARGO_BIN_EXE_рапик"))
            .args(["--дамп", "rbc-bin", "--вывод"])
            .arg(&bytefile)
            .arg(&program.0)
            .args(["--", "compilation-only"])
            .output()
            .unwrap(),
    );
    assert_eq!(
        output(
            Command::new(env!("CARGO_BIN_EXE_рапик"))
                .arg(&bytefile)
                .args(["--", "выполнение"])
                .output()
                .unwrap()
        ),
        "1\nвыполнение\n"
    );
    let dump = output(
        Command::new(env!("CARGO_BIN_EXE_рапик"))
            .args(["--дамп", "rbc-text"])
            .arg(&bytefile)
            .output()
            .unwrap(),
    );
    assert!(dump.contains("CALL Arguments"), "{dump}");
}

#[test]
fn arguments_builtin_returns_a_shared_tuple() {
    let program = Program::new(
        "shared",
        "копия := АРГИ()\nкопия[0] = \"изменён\"\nвывод: АРГИ()[0]\n",
    );
    assert_eq!(output(program.run(&["исходный"])), "изменён\n");
}

#[test]
fn arguments_name_is_an_ordinary_identifier() {
    let program = Program::new(
        "identifier",
        "АРГИ := 42\nвывод: АРГИ\nфунк прочитать(АРГИ)\n  возврат АРГИ\nвывод: прочитать(7)\n",
    );
    assert_eq!(output(program.run(&[])), "42\n7\n");
}

#[test]
fn arguments_builtin_rejects_parameters() {
    let program = Program::new("arity", "");
    for source in [
        "вывод: АРГИ(1)\n",
        "АРГИ(1)\n",
        "вывод: АРГИ(1, 2)\n",
        "функ прочитать()\n  возврат АРГИ(1)\n",
        "если нет то вывод: АРГИ(1)\n",
        "вывод: #АРГИ(1)\n",
        "вывод: (АРГИ)(1)\n",
    ] {
        std::fs::write(&program.0, source).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_рапик"))
            .args(["--дамп", "rbc-ir"])
            .arg(&program.0)
            .output()
            .unwrap();
        assert!(!result.status.success());
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(!error.contains("panicked"), "{error}");
        assert!(error.contains("АРГИ ожидает 0 аргументов"), "{error}");
        assert!(error.contains("program.рап:"), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn non_unicode_arguments_are_rejected() {
    use std::os::unix::ffi::OsStringExt;
    let program = Program::new("encoding", "вывод: АРГИ()\n");
    let result = Command::new(env!("CARGO_BIN_EXE_рапик"))
        .arg(&program.0)
        .arg("--")
        .arg(std::ffi::OsString::from_vec(vec![0xff]))
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!String::from_utf8_lossy(&result.stderr).contains("panicked"));
}
