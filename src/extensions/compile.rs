//! TypeScript to JavaScript.

use std::path::Path;
use std::thread;

use oxc::allocator::Allocator;
use oxc::codegen::{Codegen, CodegenOptions};
use oxc::diagnostics::OxcDiagnostic;
use oxc::parser::Parser;
use oxc::semantic::SemanticBuilder;
use oxc::span::SourceType;
use oxc::transformer::{TransformOptions, Transformer};

use crate::util::{Error, Result};

/// How deep brackets may be in each other, which is far more than code that
/// someone wrote has.
const MAX_DEPTH: usize = 5000;

/// The compiler goes into what's in each other without looking at how much of
/// its stack is left. This is what one more character may take of it.
const STACK_PER_BYTE: usize = 2 << 10;
const MIN_STACK: usize = 8 << 20;
/// Older TVs have too few addresses for more.
const MAX_STACK: usize = if cfg!(target_pointer_width = "32") {
    256 << 20
} else {
    1 << 30
};

pub fn to_javascript(typescript: &str) -> Result<String> {
    if depth(typescript) > MAX_DEPTH {
        let why = "The extension's code has too many brackets in each other.";
        return Err(Error::new(why));
    }
    let needed = typescript.len().saturating_mul(STACK_PER_BYTE);
    thread::scope(|scope| {
        let thread = thread::Builder::new().stack_size(needed.clamp(MIN_STACK, MAX_STACK));
        let done = thread.spawn_scoped(scope, || compile(typescript))?.join();
        done.unwrap_or_else(|_| Err(Error::new("The extension's code can't be read.")))
    })
}

/// How many brackets are open at most, those of texts among them.
fn depth(code: &str) -> usize {
    let mut deepest = 0;
    code.bytes().fold(0_usize, |depth, byte| {
        let depth = match byte {
            b'(' | b'[' | b'{' => depth + 1,
            b')' | b']' | b'}' => depth.saturating_sub(1),
            _ => depth,
        };
        deepest = deepest.max(depth);
        depth
    });
    deepest
}

fn compile(typescript: &str) -> Result<String> {
    let arena = Allocator::default();
    // A script: what's declared at its top is for everyone.
    let kind = SourceType::ts().with_script(true);
    let mut parsed = Parser::new(&arena, typescript, kind).parse();
    // It's no matter whether the types make sense: they're left out.
    let is_mistake = |e: &&OxcDiagnostic| e.code.scope.as_deref() != Some("TS");
    if let Some(e) = parsed.diagnostics.iter().find(is_mistake) {
        return Err(Error(format!("The extension's code has a mistake: {e}")));
    }
    let scoping = SemanticBuilder::new()
        .with_enum_eval(true)
        .build(&parsed.program)
        .semantic
        .into_scoping();
    let options = TransformOptions::default();
    let transformed = Transformer::new(&arena, Path::new("extension.ts"), &options)
        .build_with_scoping(scoping, &mut parsed.program);
    if let Some(e) = transformed.diagnostics.first() {
        return Err(Error(format!("The extension's code has a mistake: {e}")));
    }
    // Spaces before each line would be most of what's deep.
    let looks = CodegenOptions {
        indent_width: 0,
        ..CodegenOptions::default()
    };
    let code = Codegen::new()
        .with_options(looks)
        .build(&parsed.program)
        .code;
    // What's left where it named the files of the types.
    let rest = code.trim_end().strip_suffix("export {};");
    Ok(rest.map_or(code.clone(), str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_the_types() {
        let code = r#"/// <reference path="./types.d.ts" />
            import { Thing } from "./types"
            enum Way { There = "there", Back = "back" }
            interface Thing { a?: number }
            class Provider {
                private api: string = "x"
                constructor(readonly way: Way = Way.Back) {}
                async search(opts: SearchOptions): Promise<Thing[]> {
                    return [{ a: opts!.a as number }] satisfies Thing[]
                }
            }"#;
        let plain = to_javascript(code).unwrap();
        for gone in [
            "interface",
            "Promise<",
            "private",
            "readonly",
            "satisfies",
            " as number",
            "import",
            "export",
        ] {
            assert!(!plain.contains(gone), "{gone} in {plain}");
        }
        assert!(plain.contains("this.way = way"));
        assert!(plain.contains("class Provider"));
    }

    #[test]
    fn stands_what_goes_too_deep() {
        for (open, close) in [("(", ")"), ("[", "]"), ("{", "}")] {
            let code = |depth| format!("{}1{}", open.repeat(depth), close.repeat(depth));
            let refused = to_javascript(&code(20_000)).unwrap_err();
            assert!(refused.0.contains("brackets"), "{refused}");
            assert!(to_javascript(&code(MAX_DEPTH)).is_ok());
        }
        // Nor does what needs none of them, or hides them, end the app.
        for hidden in ["!", "a=>", "(/*)*/"] {
            let _ = to_javascript(&format!("{}a", hidden.repeat(20_000)));
        }
    }

    #[test]
    fn tells_of_mistakes() {
        assert!(to_javascript("class {").is_err());
        assert!(to_javascript("function a(b?: number, c: string) {}").is_ok());
    }
}
