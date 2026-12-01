//! Builtin names and compile-time constraints

use vm_core::bytecode::Builtin;

pub(crate) const BUILTIN_FUNCS: [(&str, Builtin); 21] = [
    ("АРГИ", Builtin::Arguments),
    ("подкл_си", Builtin::Native),
    ("си_тип", Builtin::CType),
    ("си_структура", Builtin::CStruct),
    ("си_значение", Builtin::CValue),
    ("си_массив", Builtin::CArray),
    ("си_поле", Builtin::CField),
    ("си_элемент", Builtin::CElement),
    ("abs", Builtin::Abs),
    ("абс", Builtin::Abs),
    ("тип_корт", Builtin::Ttuple),
    ("тип_срез", Builtin::Tslice),
    ("корень", Builtin::Sqrt),
    ("sqrt", Builtin::Sqrt),
    ("целч", Builtin::Floor),
    ("окрч", Builtin::Round),
    ("тип_цел", Builtin::Tint),
    ("тип_пуст", Builtin::Tnull),
    ("тип_текст", Builtin::Ttext),
    ("тип_лог", Builtin::Tbool),
    ("тип_вещ", Builtin::Tfloat),
];

/// Known arity constraints checked before bytecode generation.
pub(crate) fn fixed_arity(name: &str) -> Option<usize> {
    let (_, builtin) = BUILTIN_FUNCS
        .iter()
        .find(|(candidate, _)| *candidate == name)?;
    match builtin {
        Builtin::Arguments => Some(0),
        Builtin::Native => Some(4),
        Builtin::CStruct
        | Builtin::CValue
        | Builtin::CArray
        | Builtin::CField
        | Builtin::CElement => Some(2),
        Builtin::CType
        | Builtin::Abs
        | Builtin::Sqrt
        | Builtin::Floor
        | Builtin::Round
        | Builtin::Ttuple
        | Builtin::Tslice
        | Builtin::Tint
        | Builtin::Tnull
        | Builtin::Ttext
        | Builtin::Tbool
        | Builtin::Tfloat => Some(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        lexer::Lexer,
        parser::{ParseError, Parser},
    };
    use std::path::PathBuf;

    #[test]
    fn builtin_calls_check_arity_in_expressions_and_statements() {
        for (name, expected) in [
            ("АРГИ", 0usize),
            ("подкл_си", 4),
            ("си_тип", 1),
            ("си_структура", 2),
            ("си_значение", 2),
            ("си_массив", 2),
            ("си_поле", 2),
            ("си_элемент", 2),
            ("abs", 1),
            ("абс", 1),
            ("корень", 1),
            ("sqrt", 1),
            ("целч", 1),
            ("окрч", 1),
            ("тип_корт", 1),
            ("тип_срез", 1),
            ("тип_цел", 1),
            ("тип_пуст", 1),
            ("тип_текст", 1),
            ("тип_лог", 1),
            ("тип_вещ", 1),
        ] {
            for prefix in ["вывод: ", ""] {
                for actual in [expected, expected + 1, expected.saturating_sub(1)] {
                    let arguments = vec!["0"; actual].join(", ");
                    let source = format!("{prefix}{name}({arguments})\n");
                    let result = Parser::new(Lexer::new(&source), PathBuf::new()).parse_program();
                    if actual == expected {
                        assert!(result.is_ok(), "{source}: {result:?}");
                    } else {
                        assert!(
                            matches!(result, Err(ParseError::BuiltinArity {
                            name: ref found_name, expected: found_expected, actual: found_actual,
                            position_start, position_end,
                        }) if found_name == name && found_expected == expected && found_actual == actual
                            && position_start < position_end && position_end <= source.len()),
                            "{source}: {result:?}"
                        );
                    }
                }
            }
        }
    }
}
