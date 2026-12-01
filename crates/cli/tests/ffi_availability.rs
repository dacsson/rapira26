use std::path::PathBuf;
use std::process::Command;
use vm_core::{
    bytecode::{Builtin, Instruction},
    bytefile::Bytefile,
};

struct TestDirectory(PathBuf);
impl TestDirectory {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("rapira_ffi_{name}_{}", std::process::id()));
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
fn ffi_can_be_disabled_explicitly() {
    let directory = TestDirectory::new("feature_disabled");
    let source = directory.0.join("program.rap");
    for program in [
        "си_тип(\"int\")",
        "подкл_си(\"libm.so.6\", \"sin\", (), пусто)",
    ] {
        std::fs::write(&source, format!("проверка := {program}\n")).unwrap();
        let output = cli().arg(&source).output().unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("Поддержка C отключена"));
    }
}

#[test]
fn binding_requires_four_arguments() {
    let directory = TestDirectory::new("binding_arity");
    let source = directory.0.join("program.rap");
    for expression in [
        "подкл_си()",
        "подкл_си(\"libm\")",
        "подкл_си(\"libm\", \"hypot\")",
        "подкл_си(\"libm\", \"sin\", ())",
        "подкл_си(\"libm\", \"sin\", (), пусто, пусто)",
    ] {
        std::fs::write(&source, format!("проверка := {expression}\n")).unwrap();
        let output = cli().arg(&source).output().unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{expression}");
        assert!(error.contains("подкл_си ожидает 4 аргумента"), "{error}");
        assert!(!error.contains("panicked"), "{error}");
    }
}

#[test]
fn saved_two_argument_bindings_report_the_new_arity() {
    let directory = TestDirectory::new("old_bytecode");
    let path = directory.0.join("program.rbc");
    // Construct old bytecode directly the compiler now rejects this (comptime check)
    let mut bytefile = Bytefile::new();
    bytefile.add_string("main".into());
    let library = bytefile.add_string("libm".into());
    let symbol = bytefile.add_string("hypot".into());
    bytefile.add_public_symbol("main", 0).unwrap();
    bytefile
        .add_instructions(&[
            Instruction::BEGIN { args: 0, locals: 0 },
            Instruction::STRING {
                index: library as i32,
            },
            Instruction::STRING {
                index: symbol as i32,
            },
            Instruction::CALLBUILTIN {
                name: Builtin::Native,
                n: 2,
            },
            Instruction::END,
        ])
        .unwrap();
    std::fs::write(&path, bytefile.encode()).unwrap();
    let output = cli().arg(&path).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("подкл_си ожидает четыре аргумента"));
}
