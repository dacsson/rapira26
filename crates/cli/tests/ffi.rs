#![cfg(all(feature = "ffi", target_os = "linux"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let directory = std::env::temp_dir().join(format!("rapira_ffi_{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let library = directory.join("fixture.so");
        let compilation = Command::new("cc")
            .args(["-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ffi.c"))
            .arg("-o")
            .arg(&library)
            .output()
            .unwrap();
        success(&compilation);
        Self(directory)
    }
    fn library(&self) -> PathBuf {
        self.0.join("fixture.so")
    }
    fn run(&self, name: &str, source: &str) -> Output {
        let file = self.0.join(format!("{name}.rap"));
        let program = format!("библиотека := \"{}\"\n{source}\n", self.library().display());
        std::fs::write(&file, program).unwrap();
        Command::new(env!("CARGO_BIN_EXE_рапик"))
            .arg("--путь-стд")
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std"))
            .arg(file)
            .output()
            .unwrap()
    }
}
fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(Fixture::new)
}
fn success(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn shared_c_type_descriptors_work_in_arrays_and_foreign_calls() {
    let output = fixture().run(
        "shared_types",
        r#"
подкл "си_типы" (пуст_си, лог_си, цел_си, беззнак_си, вещ_си, двойной_си,
    цел32_си, беззнак32_си, цел64_си, беззнак64_си, байт_си, размер_си, указ_си, строка_си)
целые := (цел_си, беззнак_си, цел32_си, беззнак32_си, цел64_си, беззнак64_си, байт_си, размер_си)
для номер от 0 до #целые - 1 цикл
    вывод: си_элемент(си_массив(целые[номер], (7,)), 0) == 7
плав := подкл_си(библиотека, "ffi_float", (вещ_си,), вещ_си)
двойн := подкл_си(библиотека, "ffi_double", (двойной_си,), двойной_си)
отриц := подкл_си(библиотека, "ffi_not", (лог_си,), лог_си)
длина := подкл_си(библиотека, "ffi_utf8", (строка_си,), размер_си)
изменить := подкл_си(библиотека, "ffi_mutate", (указ_си,), пуст_си)
вывод: плав(1) == 1.5
вывод: двойн(1) == 1.25
вывод: отриц(нет)
вывод: длина("Привет!") == 13
массив := си_массив(цел_си, (0,))
вывод: изменить(массив) == пусто
вывод: си_элемент(массив, 0) == 42
"#,
    );
    success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "да\n".repeat(14));
}

#[test]
fn null_pointers_decode_as_empty_and_buffer_helpers_reject_them() {
    let output = fixture().run(
        "null_pointers",
        r#"
подкл "си_типы" (СиРезультат, цел_си, двойной_си, байт_си, указ_си, размер_си, строка_си,
    си_копировать_указатель, си_текст_указателя, си_текст_указателя_до_нуля)

функ пустой_адрес(результат)
    выбор результат
        при СиОшибка(сообщение): возврат сообщение == "Пустой адрес"
    возврат нет

функ пустой_текст(результат)
    выбор результат
        при СиУспех(значение): возврат значение == ""
    возврат нет

эхо := подкл_си(библиотека, "ffi_identity", (указ_си,), указ_си)
прямой := эхо(пусто)
найти := подкл_си("libc.so.6", "strchr", (строка_си, цел_си), указ_си)
не_найден := найти("abc", 90)

пара := си_структура("Pair", (("x", цел_си), ("y", двойной_си)))
влож := си_структура("Nested", (("tag", байт_си), ("pair", пара), ("pointer", указ_си)))
знач := си_значение(влож, (0, си_значение(пара, (1, 2.0)), пусто))
поле := си_поле(знач, "pointer")
изменить := подкл_си(библиотека, "ffi_nested", (влож,), влож)
возвращённый := изменить(знач)
поле_результата := си_поле(возвращённый, "pointer")

исходный := си_массив(цел_си, (42,))
указатели := си_массив(указ_си, (пусто, исходный))
элемент := си_элемент(указатели, 0)
живой := си_элемент(указатели, 1)
исходный = пусто
указатели = пусто
сумма := подкл_си(библиотека, "ffi_sum", (указ_си, размер_си), цел_си)
вывод: сумма(живой, 1) == 42

пустые := (прямой, не_найден, поле, поле_результата, элемент)
для индекс от 0 до #пустые - 1 цикл
    адрес := пустые[индекс]
    вывод: тип_пуст(адрес)
    вывод: пустой_адрес(си_копировать_указатель(адрес, 1))
    вывод: пустой_адрес(си_текст_указателя(адрес, 1))
    вывод: пустой_адрес(си_текст_указателя_до_нуля(адрес, 1))
    вывод: пустой_текст(си_текст_указателя(адрес, 0))
    вывод: тип_пуст(эхо(адрес))
"#,
    );
    success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "да\n".repeat(31));
}

#[test]
fn scalar_struct_and_pointer_calls() {
    let output = fixture().run(
        "values",
        r#"
цел := си_тип("int")
вещ := си_тип("double")
пуст := си_тип("void")
указ := си_тип("pointer")
размер := си_тип("size_t")
байт := си_тип("uint8_t")
пара := си_структура("Pair", (("x", цел), ("y", вещ)))
та_же := си_структура("Pair", (("x", цел), ("y", вещ)))
создать := подкл_си(библиотека, "ffi_pair", (цел, вещ), пара)
сложить := подкл_си(библиотека, "ffi_pair_sum", (та_же,), вещ)
знач := создать(3, 4.5)
вывод: си_поле(знач, "x"), " ", си_поле(знач, "y"), " ", сложить(знач)
влож := си_структура("Nested", (("tag", байт), ("pair", пара), ("pointer", указ)))
изменить := подкл_си(библиотека, "ffi_nested", (влож,), влож)
знач = изменить(си_значение(влож, (7, знач, пусто)))
внутри := си_поле(знач, "pair")
знач = пусто
вывод: си_поле(внутри, "x"), " ", си_поле(внутри, "y")
сумма := подкл_си(библиотека, "ffi_sum", (указ, размер), цел)
тожд := подкл_си(библиотека, "ffi_identity", (указ,), указ)
массив := си_массив(цел, (1, 2, 3))
адрес := тожд(массив)
массив = пусто
вывод: сумма(адрес, 3)
массив = си_массив(цел, (1,))
мут := подкл_си(библиотека, "ffi_mutate", (указ,), пуст)
мут(массив)
вывод: си_элемент(массив, 0)
вывод: сумма(си_массив(цел, ()), 0)
стр := си_тип("cstring")
проверить := подкл_си(библиотека, "ffi_russian", (стр,), цел)
вывод: проверить("Привет!")
лог := си_тип("bool")
отриц := подкл_си(библиотека, "ffi_not", (лог,), лог)
вывод: отриц(нет), " ", отриц(да)
вернуть := подкл_си(библиотека, "ffi_byte", (байт,), байт)
вывод: вернуть(255)
отриц_цел := подкл_си(библиотека, "ffi_negative", (), цел)
вывод: отриц_цел()
плав := си_тип("float")
приб := подкл_си(библиотека, "ffi_float", (плав,), плав)
вывод: приб(1)
"#,
    );
    success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "3 4.5 7.5\n4 4.5\n6\n42\n0\n1\nда нет\n255\n-42\n1.5\n"
    );
}

#[test]
fn errors_are_checked_before_entering_c() {
    let prefix = r#"
цел := си_тип("int")
байт := си_тип("uint8_t")
пуст := си_тип("void")
вещ := си_тип("double")
пара := си_структура("Pair", (("x", цел), ("y", вещ)))
"#;
    let cases = [
        ("си_тип(\"???\")", "Неизвестный тип"),
        ("си_структура(\"Pair\", ((\"x\", цел),))", "Противоречивое"),
        (
            "си_структура(\"Bad\", ((\"x\", цел), (\"x\", цел)))",
            "повторное",
        ),
        ("си_структура(\"Bad\", ((\"x\", пуст),))", "недопустимы"),
        ("си_значение(пара, (1,))", "числом полей"),
        ("си_массив(байт, (256,))", "вне диапазона"),
        ("си_массив(байт, (-1,))", "вне диапазона"),
        ("си_элемент(си_массив(цел, ()), 0)", "границей"),
        ("си_элемент(си_массив(цел, (1,)), -1)", "Отрицательный"),
        ("си_поле(си_значение(пара, (1, 2)), \"z\")", "Нет поля"),
        (
            "подкл_си(\"/no/such/library.so\", \"x\", (), пуст)",
            "загрузить",
        ),
        (
            "подкл_си(библиотека, \"missing\", (), пуст)",
            "Не найден символ",
        ),
        (
            "подкл_си(библиотека, \"ffi_add\", (пуст,), цел)",
            "void допустим",
        ),
        (
            "подкл_си(библиотека, \"ffi_add\", (), си_тип(\"cstring\"))",
            "cstring допустим",
        ),
        (
            "подкл_си(библиотека, \"ffi_add\", (цел, цел), цел)(да, 1)",
            "целое",
        ),
        (
            "подкл_си(библиотека, \"ffi_pair_sum\", (пара,), вещ)((1, 2))",
            "объект C",
        ),
        (
            "подкл_си(библиотека, \"ffi_wide\", (), си_тип(\"int64_t\"))()",
            "не помещается",
        ),
        (
            "подкл_си(библиотека, \"ffi_unsigned\", (), си_тип(\"uint64_t\"))()",
            "не помещается",
        ),
    ];
    for (index, (expression, expected)) in cases.into_iter().enumerate() {
        let output = fixture().run(
            &format!("error_{index}"),
            &format!("{prefix}\nрезультат := {expression}"),
        );
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{expression}");
        assert!(error.contains(expected), "{expression}: {error}");
        assert!(!error.contains("panicked"), "{error}");
    }
}

#[test]
fn signatures_and_types_round_trip_through_rbc() {
    let fixture = fixture();
    let path = fixture.0.join("saved.rap");
    let bytefile = fixture.0.join("saved.rbc");
    std::fs::write(
        &path,
        format!(
            r#"
цел := си_тип("int")
ф := подкл_си("{}", "ffi_add", (цел, цел), цел)
вывод: ф(20, 22)
"#,
            fixture.library().display()
        ),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_рапик"))
        .args(["--дамп", "rbc-bin", "--вывод"])
        .arg(&bytefile)
        .arg(&path)
        .output()
        .unwrap();
    success(&output);
    let output = Command::new(env!("CARGO_BIN_EXE_рапик"))
        .arg(bytefile)
        .output()
        .unwrap();
    success(&output);
    assert_eq!(output.stdout, b"42\n");
}
