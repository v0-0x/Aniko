//! TypeScript to JavaScript.

use std::path::Path;

use oxc::allocator::Allocator;
use oxc::codegen::Codegen;
use oxc::diagnostics::OxcDiagnostic;
use oxc::parser::Parser;
use oxc::semantic::SemanticBuilder;
use oxc::span::SourceType;
use oxc::transformer::{TransformOptions, Transformer};

use crate::util::{Error, Result};

pub fn to_javascript(typescript: &str) -> Result<String> {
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
    let code = Codegen::new().build(&parsed.program).code;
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
    fn tells_of_mistakes() {
        assert!(to_javascript("class {").is_err());
        assert!(to_javascript("function a(b?: number, c: string) {}").is_ok());
    }
}
