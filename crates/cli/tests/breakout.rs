use std::path::Path;
use std::process::Command;

fn run_example(filename: &str, compile_only: bool) -> std::process::Output {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut command = Command::new(env!("CARGO_BIN_EXE_рапик"));
    command.current_dir(root).args(["--путь-стд", "std"]);
    if compile_only {
        command.args(["--дамп", "rbc-ir"]);
    }
    command.arg(format!("examples/breakout/{filename}"));
    command.output().unwrap()
}

#[test]
fn breakout_rules_work_without_graphics_or_ffi() {
    let output = run_example("проверки.рап", false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let checks: Vec<_> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let names = [
        "initial state",
        "clamped frame time",
        "launch",
        "side wall",
        "top wall",
        "paddle bounce",
        "brick hit",
        "no duplicate score",
        "lost life",
        "game over",
        "victory freezes play",
        "fresh restart",
        "left paddle limit",
        "right paddle limit",
        "last brick wins",
        "victory keeps score and position",
    ];
    assert_eq!(checks.len(), names.len());
    for (name, result) in names.iter().zip(checks.iter()) {
        assert_eq!(result, "да", "{name}");
    }
}

#[test]
fn breakout_game_compiles_without_opening_a_window() {
    let output = run_example("запуск.рап", true);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("CALL Native 4"));
}
