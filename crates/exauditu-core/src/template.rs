//! Putting the details of a detection into the text of an action: `{{reference}}`. What was
//! spoken is escaped for the place it lands in, so it can never become more than a value.

use exauditu_plugin::Value;

/// Where a text is going.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A web address after its host, or a form.
    Address,
    Json,
    Xml,
    /// One line: a header.
    Line,
    /// One argument of a program, or plain text.
    Plain,
}

#[derive(Debug, PartialEq)]
enum Part<'a> {
    Text(&'a str),
    Field(&'a str),
}

fn parts(template: &str) -> Vec<Part<'_>> {
    let mut out = Vec::new();
    let mut plain = 0;
    let mut from = 0;
    while let Some(open) = template[from..].find("{{").map(|i| i + from) {
        let name = template[open + 2..]
            .find("}}")
            .map(|n| &template[open + 2..open + 2 + n])
            .filter(|n| {
                let n = n.trim();
                !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_')
            });
        let Some(name) = name else {
            // Two brackets that hold no name, as JSON may have.
            from = open + 1;
            continue;
        };
        if open > plain {
            out.push(Part::Text(&template[plain..open]));
        }
        out.push(Part::Field(name.trim()));
        plain = open + 2 + name.len() + 2;
        from = plain;
    }
    if plain < template.len() {
        out.push(Part::Text(&template[plain..]));
    }
    out
}

/// The names used in a text.
pub fn names(template: &str) -> Vec<&str> {
    parts(template)
        .into_iter()
        .filter_map(|p| match p {
            Part::Field(n) => Some(n),
            Part::Text(_) => None,
        })
        .collect()
}

/// The text with each `{{name}}` filled in. One that this detection does not have is left
/// empty; in JSON outside quotation marks it is `null`.
pub fn fill(template: &str, place: Place, value: impl Fn(&str) -> Option<Value>) -> String {
    let mut out = String::new();
    let mut quoted = false;
    for part in parts(template) {
        let name = match part {
            Part::Field(name) => name,
            Part::Text(t) => {
                out.push_str(t);
                if place == Place::Json {
                    quoted = in_quotes(t, quoted);
                }
                continue;
            }
        };
        let v = value(name);
        if place == Place::Json && !quoted {
            out.push_str(&serde_json::to_string(&v).unwrap_or_else(|_| "null".into()));
            continue;
        }
        let v = v.map(|v| v.to_string()).unwrap_or_default();
        match place {
            Place::Json => {
                let q = serde_json::Value::String(v).to_string();
                out.push_str(&q[1..q.len() - 1]);
            }
            Place::Address => {
                for b in v.bytes() {
                    if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                        out.push(b as char);
                    } else {
                        out.push_str(&format!("%{b:02X}"));
                    }
                }
            }
            Place::Xml => {
                for c in v.chars() {
                    match c {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        '"' => out.push_str("&quot;"),
                        '\'' => out.push_str("&apos;"),
                        c if c.is_control() && !c.is_whitespace() => {}
                        c => out.push(c),
                    }
                }
            }
            Place::Line => out.extend(v.chars().map(|c| if c.is_control() { ' ' } else { c })),
            Place::Plain => out.extend(v.chars().filter(|c| *c != '\0')),
        }
    }
    out
}

/// Whether the end of `text` is inside a JSON string, given whether its beginning is.
fn in_quotes(text: &str, mut quoted: bool) -> bool {
    let mut escaped = false;
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            _ => {}
        }
    }
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    const NASTY: &str = "\"; rm -rf / #\n\\ ' </a> ${x} é";

    fn with(template: &str, place: Place) -> String {
        fill(template, place, |n| match n {
            "nasty" => Some(NASTY.into()),
            "chapter" => Some(3u32.into()),
            "yes" => Some(true.into()),
            _ => None,
        })
    }

    #[test]
    fn json() {
        let body = with(
            r#"{"a": "say {{nasty}} \" {{ chapter }}", "b": {{chapter}}, "c": {{nasty}}, "d": {{none}}, "e": "{{none}}", "f": {"g": {{yes}}}}"#,
            Place::Json,
        );
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["a"], format!("say {NASTY} \" 3"));
        assert_eq!((&v["b"], &v["c"]), (&3.into(), &NASTY.into()));
        assert!(v["d"].is_null() && v["e"] == "" && v["f"]["g"] == true);
    }

    #[test]
    fn address() {
        let a = with("/v?q={{nasty}}&c={{chapter}}", Place::Address);
        assert_eq!(
            a,
            "/v?q=%22%3B%20rm%20-rf%20%2F%20%23%0A%5C%20%27%20%3C%2Fa%3E%20%24%7Bx%7D%20%C3%A9&c=3"
        );
    }

    #[test]
    fn the_rest() {
        assert_eq!(with("{{nasty}}", Place::Plain), NASTY);
        assert!(!with("{{nasty}}", Place::Line).contains('\n'));
        assert!(!with("{{nasty}}", Place::Xml).contains(['<', '"', '\'']));
        assert_eq!(
            with("{{ {{no name}} {{chapter}}", Place::Plain),
            "{{ {{no name}} 3"
        );
        assert_eq!(names("{\"a\":{\"b\":{{x}}}} {{y}}"), ["x", "y"]);
    }

    #[test]
    fn what_is_put_in_is_not_filled_in_again() {
        let out = fill("{{a}}", Place::Plain, |_| Some("{{a}}".into()));
        assert_eq!(out, "{{a}}");
    }
}
