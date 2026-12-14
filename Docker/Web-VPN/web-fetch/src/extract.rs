use scraper::{Html, Node, Selector};
use ego_tree::NodeRef;

const SKIP: [&str; 14] = ["head", "script", "style", "noscript", "template", "svg", "nav", "footer", "iframe", "object", "canvas", "button", "select", "form"];
const BLOCK: [&str; 30] = [
    "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "ul", "ol", "br", "tr", "td", "th", "table", "section", "article", "header",
    "main", "aside", "blockquote", "pre", "dd", "dt", "dl", "figure", "figcaption", "hr", "body",
];

pub struct Extracted {
    pub title: Option<String>,
    pub text: String,
}

fn walk(node: NodeRef<Node>, out: &mut String) {
    match node.value() {
        Node::Text(t) => out.push_str(&t.text),
        Node::Element(e) => {
            let name = e.name();
            if SKIP.contains(&name) {
                return;
            }
            let block = BLOCK.contains(&name);
            if block {
                out.push('\n');
            }
            for child in node.children() {
                walk(child, out);
            }
            if block {
                out.push('\n');
            }
        }
        _ => {
            for child in node.children() {
                walk(child, out);
            }
        }
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn html_to_text(html: &str) -> Extracted {
    let doc = Html::parse_document(html);
    let title = Selector::parse("title")
        .ok()
        .and_then(|sel| doc.select(&sel).next().map(|t| collapse(&t.text().collect::<String>())))
        .filter(|t| !t.is_empty());
    let mut raw = String::new();
    walk(doc.tree.root(), &mut raw);
    let text = raw.lines().map(collapse).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    Extracted { title, text }
}

pub fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((cut, _)) => format!("{} …", &text[..cut]),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<!doctype html><html><head><title> Bern weather </title>
        <style>body{color:red}</style><script>var secret = 1;</script></head>
        <body><nav>Home | About</nav><h1>Forecast</h1><p>Sunny,   <b>12 °C</b>.</p>
        <noscript>enable js</noscript><ul><li>Mon</li><li>Tue</li></ul>
        <template><p>hidden</p></template><svg><text>chart</text></svg><footer>(c) site</footer></body></html>"#;

    #[test]
    fn title_is_trimmed() {
        assert_eq!(html_to_text(PAGE).title.as_deref(), Some("Bern weather"));
    }

    #[test]
    fn visible_text_is_kept_in_order_with_blocks_on_own_lines() {
        let t = html_to_text(PAGE).text;
        assert_eq!(t, "Forecast\nSunny, 12 °C.\nMon\nTue");
    }

    #[test]
    fn page_without_title_has_none() {
        assert_eq!(html_to_text("<p>hi</p>").title, None);
        assert_eq!(html_to_text("<p>hi</p>").text, "hi");
    }

    #[test]
    fn truncation_counts_characters_not_bytes() {
        assert_eq!(truncate_chars("äöüäöü", 3), "äöü …");
        assert_eq!(truncate_chars("short", 10), "short");
    }
}
