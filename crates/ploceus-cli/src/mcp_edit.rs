//! The MCP `edit` tool: change a design by name (`crate::edit`) instead of rewriting its file,
//! then build it. Its result is what changed, then the same digest and picture `build` gives.
//! A refused edit changes nothing and says why (with a did-you-mean for a name not there).

use crate::edit::Op;
use crate::mcp::{Json, build, obj, s, text};
use std::path::Path;

pub fn tool() -> Json {
    let prop = |ty: &str, desc: &str| obj(vec![("type", s(ty)), ("description", s(desc))]);
    let ops = Json::Arr(crate::edit::OPS.iter().map(|o| s(o)).collect());
    let one = obj(vec![
        ("type", s("object")),
        (
            "properties",
            obj(vec![
                ("op", obj(vec![("type", s("string")), ("enum", ops)])),
                (
                    "target",
                    prop(
                        "string",
                        "what to change: a feature `part.feature` (or its bare name when one part has it), a param, let, part, component, sketch, loadcase or variant by name, `printer`, `assembly`, `motion`, `motion.<part>`, `check:<words in the check>` or `check:<n>` (also require:, hardware:, load:), or `line:<n>`. For set: also `part.feature.arg`, `printer.nozzle`, `variant.field`",
                    ),
                ),
                (
                    "text",
                    prop(
                        "string",
                        "replace: the new line (a feature's text after `name =` is enough); insert-after/insert-before/append: the new line(s); rename: the new name; set: the new value. Not for delete",
                    ),
                ),
            ]),
        ),
        ("required", Json::Arr(vec![s("op"), s("target")])),
    ]);
    obj(vec![
        ("name", s("edit")),
        (
            "description",
            s("Change a .weave design by name instead of rewriting it, then build it: replace, insert-after, insert-before, append (to a block), delete, rename (every reference follows) or set (a value). Edits apply in order, all or none; comments and layout elsewhere stay as written. Returns what changed, then the digest and picture as `build` does."),
        ),
        (
            "inputSchema",
            obj(vec![
                ("type", s("object")),
                (
                    "properties",
                    obj(vec![
                        ("file", prop("string", "the design file (default design.weave)")),
                        ("edits", obj(vec![("type", s("array")), ("items", one), ("description", s("the edits, applied in order"))])),
                    ]),
                ),
                ("required", Json::Arr(vec![s("edits")])),
            ]),
        ),
    ])
}

/// The edits in the arguments: `edits: [{op, target, text}]` (also `to`/`value` for the text),
/// or one edit given flat, or the array sent as a JSON string.
pub fn ops_of(args: &Json) -> Result<Vec<Op>, String> {
    let quoted = args.get("edits").and_then(Json::as_str).and_then(Json::parse);
    let list: Vec<&Json> = match quoted.as_ref().or(args.get("edits")) {
        Some(Json::Arr(items)) => items.iter().collect(),
        Some(o @ Json::Obj(_)) => vec![o],
        _ if args.get("op").is_some() => vec![args],
        _ => return Err("give `edits`: a list like [{\"op\": \"set\", \"target\": \"wall\", \"text\": \"2.4\"}]".into()),
    };
    if list.is_empty() {
        return Err("`edits` is empty".into());
    }
    list.iter()
        .map(|e| {
            let get = |k: &str| e.get(k).filter(|v| v.truthy()).map(Json::py_str);
            let op = get("op").ok_or("each edit needs an `op`")?;
            let target = get("target").or_else(|| get("name")).ok_or_else(|| format!("`{op}` needs a `target`"))?;
            let text = get("text").or_else(|| get("to")).or_else(|| get("value"));
            Op::new(&op, &target, text.as_deref())
        })
        .collect()
}

pub fn call(args: &Json, ploceus: &Path) -> Json {
    let file = args.get("file").filter(|f| f.truthy()).map_or("design.weave".to_string(), Json::py_str);
    let refused = |e: String| obj(vec![("content", Json::Arr(vec![text(&format!("not edited: {e}"))])), ("isError", Json::Bool(true))]);
    if !Path::new(&file).exists() {
        return refused(format!("no file {file}: write it first"));
    }
    let ops = match ops_of(args) {
        Ok(o) => o,
        Err(e) => return refused(e),
    };
    let said = match crate::edit_cmd::edit_file(&file, &ops, false) {
        Ok(s) => s,
        Err(e) => return refused(e),
    };
    let mut content = vec![text(said.trim_end())];
    let build_args = obj(vec![("file", s(&file))]);
    match build(&build_args, ploceus) {
        Ok(more) => content.extend(more),
        Err(e) => content.push(text(&format!("build failed: {e}"))),
    }
    obj(vec![("content", Json::Arr(content))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_from_arguments() {
        let a = Json::parse(r#"{"edits": [{"op": "set", "target": "wall", "text": "2.4"}, {"op": "rename", "target": "box.cavity", "to": "pocket"}, {"op": "delete", "target": "check:gap"}]}"#).unwrap();
        let ops = ops_of(&a).unwrap();
        assert_eq!(ops[0], Op::Set { target: "wall".into(), value: "2.4".into() });
        assert_eq!(ops[1], Op::Rename { target: "box.cavity".into(), to: "pocket".into() });
        assert_eq!(ops[2], Op::Delete { target: "check:gap".into() });
        // One edit flat, and the list as a string.
        let b = Json::parse(r#"{"op": "replace", "target": "box.holes", "text": "cut hole(d: 3) on body.top through"}"#).unwrap();
        assert_eq!(ops_of(&b).unwrap().len(), 1);
        let c = Json::parse(r#"{"edits": "[{\"op\": \"set\", \"target\": \"h\", \"value\": \"25\"}]"}"#).unwrap();
        assert_eq!(ops_of(&c).unwrap(), vec![Op::Set { target: "h".into(), value: "25".into() }]);
        let e = ops_of(&Json::parse(r#"{"edits": [{"op": "replcae", "target": "x", "text": "y"}]}"#).unwrap()).unwrap_err();
        assert!(e.contains("did you mean `replace`"), "{e}");
    }

    #[test]
    fn listed_and_refused_over_the_protocol() {
        let p = Path::new("ploceus");
        let list = crate::mcp::handle(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#, p).unwrap();
        assert!(list.contains(r#""name": "edit""#) && list.contains(r#""name": "build""#), "{list}");
        let r = crate::mcp::handle(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"edit","arguments":{"file":"/no/such/file.weave","edits":[{"op":"set","target":"w","text":"1"}]}}}"#, p).unwrap();
        assert!(r.contains("not edited: no file /no/such/file.weave") && r.contains(r#""isError": true"#), "{r}");
    }
}
