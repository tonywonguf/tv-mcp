//! Parse a uiautomator dump into a compact list for the model.

#[derive(Debug, Clone)]
pub struct Node {
    pub idx: usize,
    pub text: String,
    pub desc: String,
    pub rid: String,
    pub class: String,
    pub bounds: (i32, i32, i32, i32),
    pub focusable: bool,
    pub focused: bool,
    pub clickable: bool,
    pub selected: bool,
    pub checked: Option<bool>,
    pub scrollable: bool,
    /// Index of the nearest focusable ancestor (or self).
    pub focus_owner: Option<usize>,
}

impl Node {
    pub fn center(&self) -> (i32, i32) {
        (
            (self.bounds.0 + self.bounds.2) / 2,
            (self.bounds.1 + self.bounds.3) / 2,
        )
    }
    pub fn label(&self) -> String {
        let t = self.text.trim();
        let d = self.desc.trim();
        if !t.is_empty() && !d.is_empty() && t != d {
            format!("{t} / {d}")
        } else if !t.is_empty() {
            t.to_string()
        } else {
            d.to_string()
        }
    }
    pub fn contains(&self, p: (i32, i32)) -> bool {
        p.0 >= self.bounds.0 && p.0 <= self.bounds.2 && p.1 >= self.bounds.1 && p.1 <= self.bounds.3
    }
}

fn parse_bounds(s: &str) -> (i32, i32, i32, i32) {
    let n: Vec<i32> = s
        .split(|c: char| !c.is_ascii_digit() && c != '-')
        .filter(|x| !x.is_empty())
        .filter_map(|x| x.parse().ok())
        .collect();
    if n.len() == 4 {
        (n[0], n[1], n[2], n[3])
    } else {
        (0, 0, 0, 0)
    }
}

pub fn parse(xml: &str) -> Result<Vec<Node>, String> {
    let start = xml
        .find("<?xml")
        .or_else(|| xml.find("<hierarchy"))
        .ok_or("no UI hierarchy in the dump")?;
    let end = xml
        .rfind("</hierarchy>")
        .map(|i| i + "</hierarchy>".len())
        .ok_or("truncated UI dump")?;
    let doc =
        roxmltree::Document::parse(&xml[start..end]).map_err(|e| format!("bad UI XML: {e}"))?;
    let mut out = vec![];
    fn walk(n: roxmltree::Node, owner: Option<usize>, out: &mut Vec<Node>) {
        let mut owner = owner;
        if n.has_tag_name("node") {
            let a = |k: &str| n.attribute(k).unwrap_or("").to_string();
            let b = |k: &str| n.attribute(k) == Some("true");
            let idx = out.len();
            let focusable = b("focusable");
            if focusable {
                owner = Some(idx);
            }
            out.push(Node {
                idx,
                text: a("text"),
                desc: a("content-desc"),
                rid: a("resource-id"),
                class: a("class"),
                bounds: parse_bounds(&a("bounds")),
                focusable,
                focused: b("focused"),
                clickable: b("clickable"),
                selected: b("selected"),
                checked: if b("checkable") {
                    Some(b("checked"))
                } else {
                    None
                },
                scrollable: b("scrollable"),
                focus_owner: owner,
            });
        }
        for c in n.children() {
            walk(c, owner, out);
        }
    }
    walk(doc.root(), None, &mut out);
    Ok(out)
}

fn short_class(c: &str) -> &str {
    c.rsplit('.').next().unwrap_or(c)
}

fn short_rid(r: &str) -> &str {
    r.rsplit('/').next().unwrap_or(r)
}

fn trunc(s: &str, n: usize) -> String {
    let s = s.replace('\n', " ");
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// Compact text. One line per useful node:
/// `[i] Label (rid) Class @x,y flags` where flags: F focused, f focusable, c clickable,
/// s selected, ✓/☐ checked, ↕ scrollable.
pub fn compact(nodes: &[Node], filter: Option<&str>, all: bool, max: usize) -> String {
    let f = filter.map(|s| s.to_lowercase());
    let mut lines = vec![];
    let mut focused_line = None;
    for n in nodes {
        let label = n.label();
        let useful = all
            || !label.is_empty()
            || n.focused
            || (n.focusable && !n.rid.is_empty())
            || n.scrollable;
        if !useful {
            continue;
        }
        if n.bounds.2 <= n.bounds.0 || n.bounds.3 <= n.bounds.1 {
            continue;
        }
        if let Some(f) = &f {
            let hay = format!("{} {} {}", label, n.rid, n.class).to_lowercase();
            if !hay.contains(f.as_str()) {
                continue;
            }
        }
        let mut flags = String::new();
        if n.focused {
            flags.push('F');
        } else if n.focusable {
            flags.push('f');
        }
        if n.clickable {
            flags.push('c');
        }
        if n.selected {
            flags.push('s');
        }
        match n.checked {
            Some(true) => flags.push('✓'),
            Some(false) => flags.push('☐'),
            None => {}
        }
        if n.scrollable {
            flags.push('↕');
        }
        let in_focus = n.focus_owner.map(|o| nodes[o].focused).unwrap_or(false) && !n.focused;
        if in_focus {
            flags.push('*');
        }
        let (x, y) = n.center();
        let mut line = format!("[{}]", n.idx);
        if !label.is_empty() {
            line.push_str(&format!(" \"{}\"", trunc(&label, 70)));
        }
        if !n.rid.is_empty() {
            line.push_str(&format!(" #{}", short_rid(&n.rid)));
        }
        line.push_str(&format!(" {} @{x},{y}", short_class(&n.class)));
        if !flags.is_empty() {
            line.push(' ');
            line.push_str(&flags);
        }
        if n.focused {
            focused_line = Some(lines.len());
        }
        lines.push(line);
    }
    let total = lines.len();
    if total > max {
        // Keep a window around the focused line.
        let c = focused_line.unwrap_or(0);
        let lo = c.saturating_sub(max / 3).min(total - max);
        let mut v: Vec<String> = lines[lo..lo + max].to_vec();
        v.push(format!("… {} more lines (use filter, or max)", total - max));
        return v.join("\n");
    }
    lines.join("\n")
}

/// Find the best node for a text query: exact label first, then substring.
pub fn find<'a>(nodes: &'a [Node], q: &str) -> Option<&'a Node> {
    let ql = q.to_lowercase();
    let vis = |n: &&Node| n.bounds.2 > n.bounds.0 && n.bounds.3 > n.bounds.1;
    nodes
        .iter()
        .filter(vis)
        .find(|n| n.text.to_lowercase() == ql || n.desc.to_lowercase() == ql)
        .or_else(|| {
            nodes
                .iter()
                .filter(vis)
                .find(|n| n.rid.to_lowercase().ends_with(&format!("/{ql}")))
        })
        .or_else(|| {
            nodes
                .iter()
                .filter(vis)
                .find(|n| n.label().to_lowercase().contains(&ql))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    const X: &str = r#"<?xml version='1.0' encoding='UTF-8' standalone='yes' ?><hierarchy rotation="0"><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="p" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1920,1080]"><node index="0" text="" resource-id="p:id/card" class="android.widget.FrameLayout" package="p" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="true" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[100,100][300,200]"><node index="0" text="Home" resource-id="p:id/title" class="android.widget.TextView" package="p" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[110,110][290,190]" /></node><node index="1" text="Search" resource-id="" class="android.widget.Button" package="p" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[400,100][600,200]" /></node></hierarchy>UI hierchary dumped to: /dev/tty"#;

    #[test]
    fn parses_and_compacts() {
        let n = parse(X).unwrap();
        assert_eq!(n.len(), 4);
        assert_eq!(n[2].focus_owner, Some(1));
        let c = compact(&n, None, false, 100);
        assert!(c.contains("\"Home\" #title TextView @200,150 *"), "{c}");
        assert!(c.contains("#card FrameLayout @200,150 Fc"), "{c}");
        assert!(c.contains("\"Search\" Button @500,150 fc"), "{c}");
        assert_eq!(find(&n, "search").unwrap().idx, 3);
        assert_eq!(find(&n, "hom").unwrap().idx, 2);
    }
}
