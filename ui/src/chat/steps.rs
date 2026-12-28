//! What the calls of a run say of themselves: what each was for, in the agent's own words where it
//! gave them, with what it thought on the way to it.

use super::*;

/// How many calls an open run shows before "And 7 more".
pub(super) const FIRST: usize = 5;

/// What a shell command is for, as the agent put it (its `title`). None: it did not say.
/// (A command keeps it as what it worked on, a build as what it is called while it runs.)
pub(super) fn title(item: &Item) -> Option<&str> {
    let Item::Tool { name, label, detail, args: Some(args), .. } = item else { return None };
    let command = args.strip_prefix("$ ")?;
    match *name {
        "bash" => Some(detail.as_str()).filter(|d| *d != command),
        "build" | "render" | "test" => Some(label.as_str()).filter(|l| !matches!(*l, "" | "Building" | "Rendering" | "Checking")),
        _ => None,
    }
}

/// A finished call in words: what was done, what to, and what is worth knowing besides.
pub(super) struct Said {
    pub verb: String,
    pub what: String,
    pub more: String,
    /// `what` is a command, in the fixed-width face.
    pub raw: bool,
}

pub(super) fn said(item: &Item) -> Said {
    let Item::Tool { name, detail, output, built, .. } = item else { return Said { verb: String::new(), what: String::new(), more: String::new(), raw: false } };
    let failed = built.is_some_and(Built::bad);
    let mut s = Said {
        verb: match (failed, *name) {
            (true, "render") => "Failed to render",
            (true, _) => "Failed to build",
            _ => verb(name),
        }
        .into(),
        what: detail.clone(),
        more: built.map_or(String::new(), Built::trouble),
        raw: *name == "bash",
    };
    if let Some(t) = title(item) {
        (s.verb, s.what, s.raw) = (String::new(), t.into(), false);
    } else if s.raw && detail.trim().contains('\n') {
        (s.what, s.raw) = ("a script".into(), false);
    } else if *name == "browser_open" {
        (s.what, s.more) = page(detail, output.as_deref());
    }
    s
}

/// A web page by its site and its title (a file without one by its name).
fn page(url: &str, output: Option<&str>) -> (String, String) {
    let url = url.trim_start_matches("https://").trim_start_matches("http://");
    let (host, path) = url.split_once('/').unwrap_or((url, ""));
    let title = output.into_iter().flat_map(|o| o.lines().take(4)).find_map(|l| l.strip_prefix("Title: ")).map(str::trim).filter(|t| !t.is_empty());
    let last = path.split(['?', '#']).next().unwrap_or("").rsplit('/').find(|p| !p.is_empty()).unwrap_or("");
    (host.trim_start_matches("www.").into(), title.unwrap_or(last).into())
}

/// A call, with what was thought on the way to it.
#[derive(Debug, PartialEq)]
pub(super) struct Step {
    pub led: Vec<usize>,
    pub call: usize,
}

/// A run's calls, each with the thinking that led to it.
pub(super) fn steps(items: &[Item], run: &[usize]) -> Vec<Step> {
    let (mut out, mut thought): (Vec<Step>, _) = (vec![], vec![]);
    for &i in run {
        match &items[i] {
            Item::Thinking { .. } => thought.push(i),
            _ => out.push(Step { led: std::mem::take(&mut thought), call: i }),
        }
    }
    out
}

/// What a call showed the agent.
pub(super) fn pictures(item: &Item) -> &[String] {
    if let Item::Tool { pictures, .. } = item { pictures } else { &[] }
}

/// What a command printed, without what is there for the agent alone: that it ended well, the
/// workbench's tally, and (in chats from before) that there was a picture. None: nothing.
pub(super) fn printed(output: &str) -> Option<String> {
    let aside = |(n, l): (usize, &str)| (n == 0 && l == "Shell exit 0") || (l.starts_with("[meter: ") && l.ends_with(']')) || l == "[the views of the design, as a picture]";
    let lines: Vec<&str> = output.lines().enumerate().filter(|l| !aside(*l)).map(|l| l.1).collect();
    Some(lines.join("\n").trim_matches('\n').to_string()).filter(|o| !o.trim().is_empty())
}

/// Thoughts one right after another are one thought.
pub(super) fn join_thoughts(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::with_capacity(items.len());
    for it in items {
        if let Item::Thinking { text, seconds, streaming: false, .. } = &it
            && let Some(Item::Thinking { text: t, seconds: s, streaming: false, .. }) = out.last_mut()
        {
            if !t.is_empty() && !text.is_empty() {
                t.push_str("\n\n");
            }
            t.push_str(text);
            *s += seconds;
            continue;
        }
        out.push(it);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &'static str, label: &str, detail: &str, command: Option<&str>, output: Option<&str>, built: Option<Built>) -> Item {
        Item::Tool { id: 1, name, label: label.into(), detail: detail.into(), status: Status::Done, writing: false, args: command.map(|c| format!("$ {c}")), output: output.map(Into::into), error: false, built, pictures: vec![] }
    }

    fn line(item: &Item) -> String {
        let s = said(item);
        [s.verb, s.what, s.more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" | ")
    }

    #[test]
    fn a_call_says_what_it_was_for() {
        assert_eq!(line(&call("bash", "", "Read the drawing", Some("sips k.pdf"), None, None)), "Read the drawing");
        assert_eq!(line(&call("bash", "", "ls", Some("ls"), None, None)), "Ran | ls");
        assert_eq!(line(&call("bash", "", "cat <<E\na\nE", Some("cat <<E\na\nE"), None, None)), "Ran | a script", "from before the agent named them");
        let bad = Some(Built::Counts { errors: 3, warnings: 2, failed: 0 });
        assert_eq!(line(&call("build", "Lay out the deck", "a.weave", Some("ploceus build a.weave"), None, bad)), "Lay out the deck | 3 errors");
        assert_eq!(line(&call("build", "Building", "a.weave", Some("ploceus build a.weave"), None, bad)), "Failed to build | a.weave | 3 errors");
        assert_eq!(line(&call("test", "Checking", "a.weave", Some("ploceus test a.weave"), None, Some(Built::Tested { failed: 1, open: 0 }))), "Checked | a.weave | 1 check failed");
        assert_eq!(line(&call("browser_open", "", "www.pololu.com/product/954", None, Some("URL: x\nTitle: Ball Caster\n"), None)), "Opened | pololu.com | Ball Caster");
        assert_eq!(line(&call("browser_open", "", "https://a.com/files/K75.pdf?x=1", None, Some("URL: x\nTitle: \n"), None)), "Opened | a.com | K75.pdf");
        assert_eq!(line(&call("browser_open", "", "a.com", None, None, None)), "Opened | a.com");
    }

    #[test]
    fn thinking_goes_with_the_call_it_led_to() {
        let think = |id, text: &str| Item::Thinking { id, text: text.into(), seconds: 2, streaming: false, started: 0.0 };
        let c = || call("bash", "", "ls", Some("ls"), None, None);
        let items = join_thoughts(vec![think(1, "a"), think(2, "b"), c(), c(), think(3, "d")]);
        assert_eq!(items.len(), 4);
        assert!(matches!(&items[0], Item::Thinking { id: 1, text, seconds: 4, .. } if text == "a\n\nb"));
        assert_eq!(steps(&items, &[0, 1, 2, 3]), [Step { led: vec![0], call: 1 }, Step { led: vec![], call: 2 }]);
    }

    #[test]
    fn what_is_for_the_agent_alone_is_left_out() {
        assert_eq!(printed("Shell exit 0\na\n\nb\n[meter: call 3 | 1.2s elapsed]").as_deref(), Some("a\n\nb"));
        assert_eq!(printed("Shell exit 0\n\n[the views of the design, as a picture]"), None);
        assert_eq!(printed("Shell exit 1\nno such file").as_deref(), Some("Shell exit 1\nno such file"));
    }

    #[test]
    fn the_shell_says_what_a_command_is_for_once_it_is_written() {
        let view = |v: serde_json::Value| tool_view("mcp__ploceus__shell", &v).2;
        assert_eq!(view(serde_json::json!({"title": "Read the dra"})), "");
        assert_eq!(view(serde_json::json!({"title": "Read the drawing", "command": "si"})), "Read the drawing");
        assert_eq!(view(serde_json::json!({"command": "ls"})), "ls");
    }
}
