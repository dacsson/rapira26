// Force-link raperr so its `#[no_mangle] runtime_error_description` (a C symbol
// the runtime archive references via RAP_fatal_error) is present at link time.
// TODO: fix
extern crate raperr;

use std::env;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::{collections::HashSet, collections::VecDeque};

use clap::{Parser, ValueEnum};
use compiler_core::codegen::CodegenTargetName;
use compiler_core::codegen::bcgen::BcGen;
use compiler_core::module::{build_dependency_graph, dump_dependency_graph};
use compiler_core::pretty::pretty_parse_error;
use vm_core::bytefile::Bytefile;
use vm_core::decoder::Decoder;
use vm_interp::interpreter::Interpreter;

#[derive(ValueEnum, Clone, Copy, PartialEq, Eq)]
enum DumpTarget {
    /// Синтаксическое дерево
    #[value(name = "ast")]
    Ast,
    /// Бинарный байткод RBC
    #[value(name = "rbc-bin")]
    RbcBin,
    /// Декодированный байткод RBC
    #[value(name = "rbc-text")]
    RbcText,
    /// Инструкции до кодирования, с символическими метками
    #[value(name = "rbc-ir")]
    RbcIr,
}

#[derive(Parser)]
#[command(name = "рапик", about = "Компилятор языка рапира26")]
struct Cli {
    /// Исходные файлы (.рап/.rap)
    #[arg(required = true)]
    файлы: Vec<PathBuf>,

    /// Аргументы программы после -- (доступны через АРГИ())
    #[arg(last = true, value_name = "АРГУМЕНТ")]
    аргументы: Vec<String>,

    /// Вывести выбранное представление программы и выйти
    #[arg(long, value_enum)]
    дамп: Option<DumpTarget>,

    /// Сохранить вывод в файл
    #[arg(long, value_name = "ФАЙЛ", requires = "дамп")]
    вывод: Option<PathBuf>,

    /// Устаревший вариант --дамп ast
    #[arg(long, hide = true, conflicts_with_all = ["дамп", "дамп_код", "сохранить_байткод"])]
    дамп_аст: bool,

    /// Устаревший вариант --дамп rbc-text
    #[arg(long, hide = true, conflicts_with_all = ["дамп", "сохранить_байткод"])]
    дамп_код: bool,

    /// Устаревший вариант --дамп rbc-bin --вывод ФАЙЛ
    #[arg(long, hide = true, value_name = "ФАЙЛ", conflicts_with_all = ["дамп", "вывод"])]
    сохранить_байткод: Option<PathBuf>,

    /// Скомпилировать и запустить программу
    #[arg(long)]
    запуск: bool,

    /// Вывести отладочную информацию о проходах оптимизации
    #[arg(long)]
    дамп_опт_дебаг: bool,

    /// Выбор бэкенда для генерации кода
    #[arg(long, value_enum, default_value_t = CodegenTargetName::RBC)]
    бэкенд: CodegenTargetName,

    /// Дамп графа зависимостей модулей
    #[arg(long)]
    дамп_граф_модулей: bool,

    /// Дополнительный каталог поиска модулей (можно указать несколько раз)
    #[arg(
        long = "путь-модулей",
        visible_alias = "module-path",
        value_name = "КАТАЛОГ"
    )]
    пути_модулей: Vec<PathBuf>,

    /// Каталог стандартной библиотеки (иначе RAPIRA_STD или каталог установки)
    #[arg(long = "путь-стд", visible_alias = "stdlib", value_name = "КАТАЛОГ")]
    путь_стд: Option<PathBuf>,
}

fn write_output(content: &[u8], path: Option<&Path>) -> io::Result<()> {
    if let Some(path) = path {
        std::fs::write(path, content)
    } else {
        io::stdout().lock().write_all(content)
    }
}

fn run_interpreter_bytes(
    content: Vec<u8>,
    dump: Option<DumpTarget>,
    output_path: Option<&Path>,
    arguments: &[String],
) -> Result<(), Box<dyn std::error::Error>> {
    if dump == Some(DumpTarget::RbcBin) {
        return Ok(write_output(&content, output_path)?);
    }
    let bytefile = Bytefile::parse(content)?;
    match dump {
        Some(DumpTarget::RbcText) => {
            return Ok(write_output(
                format!("{bytefile}\n").as_bytes(),
                output_path,
            )?);
        }
        Some(DumpTarget::Ast | DumpTarget::RbcIr) => {
            return Err("Для дампа AST или IR нужен исходный файл (.рап/.rap)".into());
        }
        None | Some(DumpTarget::RbcBin) => {}
    }
    let decoder = Decoder::new(bytefile);
    let mut interp = Interpreter::with_arguments(decoder, arguments)?;
    interp.run()?;

    Ok(())
}

#[derive(Debug)]
struct ModuleResolver {
    module_paths: Vec<PathBuf>,
    std_path: Option<PathBuf>,
}

impl ModuleResolver {
    fn from_cli(cli: &Cli) -> Self {
        let mut module_paths = cli.пути_модулей.clone();
        if let Some(paths) = env::var_os("RAPIRA_PATH") {
            module_paths.extend(env::split_paths(&paths));
        }

        let std_path = cli
            .путь_стд
            .clone()
            .or_else(|| env::var_os("RAPIRA_STD").map(PathBuf::from))
            .or_else(installed_std_path);

        Self {
            module_paths,
            std_path,
        }
    }

    fn resolve(&self, importer: &Path, module_name: &str) -> Option<PathBuf> {
        let local_path = importer.parent().unwrap_or_else(|| Path::new("."));
        let roots = std::iter::once(local_path)
            .chain(self.module_paths.iter().map(PathBuf::as_path))
            .chain(self.std_path.iter().map(PathBuf::as_path));

        roots
            .flat_map(|root| module_candidates(root, module_name))
            .find(|candidate| candidate.is_file())
    }
}

fn module_candidates(root: &Path, module_name: &str) -> Vec<PathBuf> {
    let requested = root.join(module_name);
    let candidates = if requested.extension().is_some() {
        vec![requested]
    } else {
        vec![
            requested.with_extension("rap"),
            requested.with_extension("рап"),
        ]
    };

    candidates
}

fn installed_std_path() -> Option<PathBuf> {
    let executable = env::current_exe().ok()?;
    let binary_dir = executable.parent()?;
    let prefix = binary_dir.parent()?;

    [
        binary_dir.join("std"),
        prefix.join("lib/rapira26/std"),
        prefix.join("share/rapira26/std"),
    ]
    .into_iter()
    .find(|path| path.is_dir())
}

fn main() {
    let cli = Cli::parse();
    env_logger::init();

    let dump = cli.дамп.or_else(|| {
        if cli.дамп_аст {
            Some(DumpTarget::Ast)
        } else if cli.дамп_код {
            Some(DumpTarget::RbcText)
        } else if cli.сохранить_байткод.is_some() {
            Some(DumpTarget::RbcBin)
        } else {
            None
        }
    });
    let output_path = cli.вывод.as_deref().or(cli.сохранить_байткод.as_deref());

    // Running a pre-compiled bytecode file
    if cli.файлы.first().is_some_and(|file| {
        file.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("rbc"))
    }) {
        if cli.сохранить_байткод.is_some() {
            eprintln!("Нельзя сохранять уже скомпилированный байткод");
            std::process::exit(2);
        }
        if cli.файлы.len() > 1 {
            eprintln!("Только один байтфайл можно запустить");
            std::process::exit(2);
        }

        let file = cli.файлы.first().unwrap();
        let bytes = std::fs::read(file).unwrap_or_else(|error| {
            eprintln!("Не удалось прочитать {:?}: {error}", file);
            std::process::exit(1);
        });

        run_interpreter_bytes(bytes, dump, output_path, &cli.аргументы).unwrap_or_else(|error| {
            eprintln!("Интерпретатор не справился: {error}");
            std::process::exit(1);
        });
        return;
    }

    let module_resolver = ModuleResolver::from_cli(&cli);

    let mut modules = Vec::new();
    let mut pending_files = VecDeque::from(cli.файлы.clone());
    let mut parsed_files = HashSet::new();
    let mut ast_dump = String::new();

    // 1. Parse all input files into modules and apply optimizations
    //    that can be performed in AST for each

    while let Some(file) = pending_files.pop_front() {
        #[cfg(target_os = "wasi")]
        let canonical_file = file.clone();

        #[cfg(not(target_os = "wasi"))]
        let canonical_file = file.canonicalize().unwrap_or_else(|error| {
            eprintln!("error resolving {:?}: {error}", file);
            std::process::exit(1);
        });
        if !parsed_files.insert(canonical_file.clone()) {
            continue;
        }

        let source = std::fs::read_to_string(&canonical_file).unwrap_or_else(|error| {
            eprintln!("error reading {:?}: {error}", file);
            std::process::exit(1);
        });

        let token_stream = compiler_core::lexer::Lexer::new(&source);
        let mut parser = compiler_core::parser::Parser::new(token_stream, canonical_file.clone());

        let program = match parser.parse_program() {
            Ok(program) => program,
            Err(error) => {
                eprintln!(
                    "{}",
                    pretty_parse_error(&source, file.to_str().unwrap(), error)
                );
                std::process::exit(1);
            }
        };

        if dump == Some(DumpTarget::Ast) {
            ast_dump.push_str(&format!("{program:#?}\n"));
            continue;
        }

        for imported_module in program.imported_module_names() {
            if let Some(imported_path) = module_resolver.resolve(&canonical_file, imported_module) {
                pending_files.push_back(imported_path);
            }
        }

        // Apply optimizations
        // run_optimizations(
        //     &mut program,
        //     &[&DeframePass],
        //     &OptimizationPassOpts {
        //         dump: cli.дамп_опт_дебаг,
        //     },
        // )
        // .unwrap_or_else(|error| {
        //     eprintln!("Оптимизация не справилась: {error}");
        //     std::process::exit(1);
        // });

        modules.push(program);
    }

    if dump == Some(DumpTarget::Ast) {
        write_output(ast_dump.as_bytes(), output_path).unwrap_or_else(|error| {
            eprintln!("Не удалось записать дамп: {error}");
            std::process::exit(1);
        });
        return;
    }

    // 2. Build dependency graph, topologically sort modules

    let (graph, modules) = build_dependency_graph(modules).unwrap_or_else(|e| {
        eprintln!("Ошибка в зависимостях: {e}");
        std::process::exit(1);
    });

    if cli.дамп_граф_модулей {
        dump_dependency_graph(&graph);
        std::process::exit(0);
    }

    // 3. Run codegen

    match cli.бэкенд {
        CodegenTargetName::C => {
            panic!("C backend is deprecated");
        }
        CodegenTargetName::RBC => {
            let (bytefiles, instructions) = BcGen::new().generate_with_ir(modules);
            if dump == Some(DumpTarget::RbcIr) {
                let mut text = String::new();
                for instruction in instructions {
                    text.push_str(&format!("{instruction}\n"));
                }
                write_output(text.as_bytes(), output_path).unwrap_or_else(|error| {
                    eprintln!("Не удалось записать дамп: {error}");
                    std::process::exit(1);
                });
                return;
            }
            let bytefile = bytefiles.into_values().next().unwrap_or_else(|| {
                eprintln!("Кодоген не создал байткод");
                std::process::exit(1);
            });

            run_interpreter_bytes(bytefile, dump, output_path, &cli.аргументы).unwrap_or_else(
                |error| {
                    eprintln!("Интерпретатор не справился: {error}");
                    std::process::exit(1);
                },
            );
        }
    }
}
