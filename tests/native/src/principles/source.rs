use crate::lint::blank;

#[derive(Debug)]
pub struct Module {
    pub open: usize,
    pub first: usize,
    pub close: usize,
}

#[derive(Debug)]
pub struct Function {
    pub name: String,
    pub module: usize,
}

#[derive(Debug)]
pub struct Import {
    pub start: usize,
    pub end: usize,
    pub module: usize,
}

#[derive(Debug, Eq, PartialEq)]
pub struct Serves {
    pub start: usize,
    pub end: usize,
    pub principle: String,
    pub tests: Vec<String>,
}

#[derive(Debug)]
pub struct Layout {
    pub modules: Vec<Module>,
    pub functions: Vec<Function>,
    pub serves: Vec<Serves>,
    pub imports: Vec<Import>,
    pub problems: Vec<String>,
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    start: usize,
}

impl Token<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }

    fn is(&self, text: &str) -> bool {
        self.text == text
    }

    fn is_word(&self) -> bool {
        self.text
            .starts_with(|c: char| c.is_alphabetic() || c == '_')
    }
}

fn tokens(clean: &str) -> Vec<Token<'_>> {
    let mut found = Vec::new();
    let mut chars = clean.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut end = start + c.len_utf8();
        if c.is_alphanumeric() || c == '_' {
            while let Some((index, next)) = chars.peek().copied() {
                if !(next.is_alphanumeric() || next == '_') {
                    break;
                }
                end = index + next.len_utf8();
                chars.next();
            }
        }
        found.push(Token {
            text: &clean[start..end],
            start,
        });
    }
    found
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].bytes().filter(|byte| *byte == b'\n').count() + 1
}

#[derive(Clone, Copy)]
enum Frame {
    Module(usize),
    Other,
}

pub fn scan(text: &str) -> Layout {
    let clean = blank(text);
    let tokens = tokens(&clean);
    let mut layout = Layout {
        modules: vec![Module {
            open: 0,
            first: text.len(),
            close: text.len(),
        }],
        functions: Vec::new(),
        serves: Vec::new(),
        imports: Vec::new(),
        problems: Vec::new(),
    };
    let mut frames: Vec<Frame> = Vec::new();
    for (at, token) in tokens.iter().enumerate() {
        let before = |back: usize| at.checked_sub(back).map(|index| tokens[index]);
        let after = |ahead: usize| tokens.get(at + ahead).copied();
        let at_module_level = match frames.last() {
            None => Some(0),
            Some(Frame::Module(index)) => Some(*index),
            Some(Frame::Other) => None,
        };
        if token.is("{") {
            let named = before(2)
                .filter(|keyword| keyword.is("mod"))
                .and(before(1))
                .filter(Token::is_word);
            frames.push(match named {
                Some(_) => {
                    layout.modules.push(Module {
                        open: token.end(),
                        first: token.end(),
                        close: text.len(),
                    });
                    Frame::Module(layout.modules.len() - 1)
                }
                None => Frame::Other,
            });
        } else if token.is("}") {
            if let Some(Frame::Module(index)) = frames.pop() {
                layout.modules[index].close = token.start;
            }
        } else if token.is("fn")
            && let (Some(module), Some(name)) = (at_module_level, after(1).filter(Token::is_word))
        {
            layout.functions.push(Function {
                name: name.text.to_owned(),
                module,
            });
        } else if token.is("use")
            && let Some(tail) = tokens.get(at..at + 6)
            && ["use", "voyager_principles", ":", ":", "serves", ";"]
                .iter()
                .zip(tail)
                .all(|(want, got)| got.is(want))
        {
            layout.imports.push(Import {
                start: token.start,
                end: tail[5].end(),
                module: at_module_level.unwrap_or(0),
            });
        } else if token.is("serves")
            && after(1).is_some_and(|bang| bang.is("!"))
            && after(2).is_some_and(|open| open.is("("))
            && before(1).is_none_or(|prior| !prior.is("$"))
        {
            let mut depth = 0;
            let close = tokens[at + 2..].iter().position(|token| {
                depth += i32::from(token.is("(")) - i32::from(token.is(")"));
                depth == 0
            });
            let Some(close) = close.map(|offset| at + 2 + offset) else {
                layout.problems.push(format!(
                    "serves! on line {} never closes",
                    line_of(text, token.start)
                ));
                continue;
            };
            let end = tokens
                .get(close + 1)
                .filter(|semicolon| semicolon.is(";"))
                .map_or(tokens[close].end(), Token::end);
            match arguments(&tokens[at + 3..close]) {
                Some((principle, tests)) => layout.serves.push(Serves {
                    start: token.start,
                    end,
                    principle,
                    tests,
                }),
                None => layout.problems.push(format!(
                    "serves! on line {} is not serves!(Principle::Name, test, ...)",
                    line_of(text, token.start)
                )),
            }
        }
    }
    for module in &mut layout.modules {
        let mut index = tokens.partition_point(|token| token.start < module.open);
        while let Some(after) = inner_attribute(&tokens, index) {
            index = after;
        }
        module.first = tokens
            .get(index)
            .map_or(module.close, |token| token.start.min(module.close));
    }
    layout
}

fn inner_attribute(tokens: &[Token<'_>], at: usize) -> Option<usize> {
    let [hash, bang, open, ..] = tokens.get(at..)? else {
        return None;
    };
    if !(hash.is("#") && bang.is("!") && open.is("[")) {
        return None;
    }
    let mut depth = 0;
    let close = tokens[at + 2..].iter().position(|token| {
        depth += i32::from(token.is("[")) - i32::from(token.is("]"));
        depth == 0
    })?;
    Some(at + 2 + close + 1)
}

fn arguments(inside: &[Token<'_>]) -> Option<(String, Vec<String>)> {
    let [principle, first, second, name, rest @ ..] = inside else {
        return None;
    };
    if !(principle.is("Principle") && first.is(":") && second.is(":") && name.is_word()) {
        return None;
    }
    let mut tests = Vec::new();
    let mut words = rest.iter().peekable();
    while let Some(comma) = words.next() {
        if !comma.is(",") {
            return None;
        }
        let Some(mut test) = words.next_if(|word| word.is_word()) else {
            if words.peek().is_none() && !tests.is_empty() {
                break;
            }
            return None;
        };
        while words.next_if(|word| word.is(":")).is_some() {
            words.next_if(|word| word.is(":"))?;
            test = words.next_if(|word| word.is_word())?;
        }
        tests.push(test.text.to_owned());
    }
    (!tests.is_empty()).then(|| (name.text.to_owned(), tests))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls(text: &str) -> Vec<(String, Vec<String>)> {
        scan(text)
            .serves
            .into_iter()
            .map(|call| (call.principle, call.tests))
            .collect()
    }

    #[test]
    fn a_call_names_its_principle_and_each_test() {
        let text = "serves!(Principle::WorkIsNeverLost, one, two,);\nserves!(\n    Principle::ContextIsExplicit,\n    inner::three\n);\n";
        assert_eq!(
            calls(text),
            [
                ("WorkIsNeverLost".into(), vec!["one".into(), "two".into()]),
                ("ContextIsExplicit".into(), vec!["three".into()]),
            ]
        );
        let layout = scan(text);
        assert_eq!(
            &text[layout.serves[0].start..layout.serves[0].end],
            "serves!(Principle::WorkIsNeverLost, one, two,);"
        );
        assert!(layout.problems.is_empty(), "{:?}", layout.problems);
    }

    #[test]
    fn a_call_inside_a_string_a_comment_or_a_macro_definition_is_no_call() {
        let text = r##"
// serves!(Principle::WorkIsNeverLost, in_a_comment);
/* serves!(Principle::WorkIsNeverLost, in_a_block); */
const A: &str = "serves!(Principle::WorkIsNeverLost, in_a_string);";
const B: &str = r#"serves!(Principle::WorkIsNeverLost, in_a_raw_string);"#;
macro_rules! serves {
    (Principle::$principle:ident, $($test:path),+) => {};
}
"##;
        let layout = scan(text);
        assert!(layout.serves.is_empty(), "{:?}", layout.serves);
        assert!(layout.problems.is_empty(), "{:?}", layout.problems);
    }

    #[test]
    fn a_malformed_call_is_a_problem_with_its_line() {
        for call in [
            "serves!(Principle::WorkIsNeverLost);",
            "serves!(WorkIsNeverLost, one);",
            "serves!(Principle::WorkIsNeverLost one);",
            "serves!(Principle::WorkIsNeverLost, , one);",
            "serves!(Principle::WorkIsNeverLost, one::);",
        ] {
            let layout = scan(&format!("fn a() {{}}\n{call}\n"));
            assert!(layout.serves.is_empty(), "{call}");
            assert_eq!(
                layout.problems,
                ["serves! on line 2 is not serves!(Principle::Name, test, ...)"],
                "{call}"
            );
        }
    }

    #[test]
    fn a_fn_belongs_to_the_module_that_holds_it_and_only_when_it_stands_in_one() {
        let text = "fn root() {}\nmod tests {\n    fn inner() {}\n    mod deeper {\n        fn deep() {}\n    }\n    impl Thing {\n        fn method(&self) {}\n    }\n    fn outer() {\n        fn local() {}\n    }\n}\nlet pointer: fn(u8) = root;\n";
        let layout = scan(text);
        let held: Vec<(&str, usize)> = layout
            .functions
            .iter()
            .map(|function| (function.name.as_str(), function.module))
            .collect();
        assert_eq!(held, [("root", 0), ("inner", 1), ("deep", 2), ("outer", 1)]);
    }

    #[test]
    fn an_import_is_found_with_the_module_that_holds_it() {
        let text = "use voyager_principles::serves;\nmod tests {\n    use voyager_principles::serves;\n    use voyager_principles::Principle;\n}\n";
        let layout = scan(text);
        let held: Vec<usize> = layout.imports.iter().map(|import| import.module).collect();
        assert_eq!(held, [0, 1]);
    }

    #[test]
    fn a_module_opens_at_its_first_item_after_inner_attributes() {
        let text = "//! Outer.\n#![allow(dead_code)]\n#![cfg_attr(test, allow(unused))]\nuse std::fs;\nmod tests {\n    #![allow(unused)]\n    use super::*;\n}\n";
        let layout = scan(text);
        assert_eq!(&text[layout.modules[0].first..][..8], "use std:");
        assert_eq!(&text[layout.modules[1].first..][..10], "use super:");
    }

    #[test]
    fn lifetimes_and_chars_do_not_hide_what_follows() {
        let text = "fn a<'x>(c: &'x str) -> char { '{' }\nfn b() {}\nmod m {\n    fn c() { let q = '\"'; }\n    fn d() {}\n}\n";
        let layout = scan(text);
        let names: Vec<&str> = layout.functions.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "c", "d"]);
        assert_eq!(layout.modules.len(), 2);
    }
}
