//! Minimal XML support for UPnP: escaping for output, and reading the arguments of a SOAP
//! action from a request body.

/// Escapes text for XML element content and attribute values.
#[must_use]
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => out.push(c),
        }
    }
    out
}

/// Decodes the five predefined entities and numeric character references; unknown
/// entities are kept as written.
#[must_use]
pub fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(end) = after.find(';').filter(|&end| end <= 10) else {
            out.push('&');
            rest = &after[1..];
            continue;
        };
        let entity = &after[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .map(|hex| u32::from_str_radix(hex, 16))
                .or_else(|| entity.strip_prefix('#').map(str::parse::<u32>))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => out.push(c),
            None => out.push_str(&after[..=end]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Removes a namespace prefix from a tag name (`u:Browse` → `Browse`).
fn local_name(tag: &str) -> &str {
    tag.rsplit(':').next().unwrap_or(tag)
}

/// A SOAP action call: the action name and its arguments in order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SoapCall {
    /// The action (local name of the first element inside `Body`).
    pub action: String,
    /// The arguments (local names and unescaped text of the action's child elements).
    pub arguments: Vec<(String, String)>,
}

impl SoapCall {
    /// Returns the value of an argument, when present.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&str> {
        self.arguments
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Reads the action and arguments from a SOAP envelope. Only the flat structure UPnP
/// actions use is understood: `Envelope/Body/Action/Argument*`, arguments holding text.
#[must_use]
pub fn parse_soap(body: &str) -> Option<SoapCall> {
    let mut depth_in_body: Option<usize> = None;
    let mut depth = 0_usize;
    let mut action: Option<String> = None;
    let mut arguments = Vec::new();
    let mut current: Option<(String, String)> = None;
    let mut rest = body;
    while let Some(open) = rest.find('<') {
        let text = &rest[..open];
        if let Some((_, value)) = current.as_mut() {
            value.push_str(text);
        }
        let after = &rest[open + 1..];
        if let Some(stripped) = after.strip_prefix("![CDATA[") {
            let end = stripped.find("]]>")?;
            if let Some((_, value)) = current.as_mut() {
                // CDATA is literal; escape it so the final unescape restores it.
                value.push_str(&escape(&stripped[..end]));
            }
            rest = &stripped[end + 3..];
            continue;
        }
        let close = after.find('>')?;
        let tag = &after[..close];
        rest = &after[close + 1..];
        if tag.starts_with('?') || tag.starts_with('!') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let name = local_name(name.trim());
            if let Some((key, value)) = current.take().filter(|(key, _)| key == name) {
                arguments.push((key, unescape(value.trim())));
            }
            depth = depth.saturating_sub(1);
            if depth_in_body == Some(depth) {
                depth_in_body = None;
            }
            continue;
        }
        let self_closing = tag.ends_with('/');
        let name = local_name(
            tag.trim_end_matches('/')
                .split_whitespace()
                .next()
                .unwrap_or(""),
        );
        match depth_in_body {
            None if name == "Body" => depth_in_body = Some(depth),
            Some(body_depth) if depth == body_depth + 1 && action.is_none() => {
                action = Some(name.to_owned());
            }
            Some(body_depth) if depth == body_depth + 2 => {
                if self_closing {
                    arguments.push((name.to_owned(), String::new()));
                } else {
                    current = Some((name.to_owned(), String::new()));
                }
            }
            _ => {}
        }
        if !self_closing {
            depth += 1;
        }
    }
    action.map(|action| SoapCall { action, arguments })
}

/// Unit tests for escaping and SOAP parsing.
#[cfg(test)]
mod tests {
    use super::{escape, parse_soap, unescape};

    /// Escaping and unescaping round-trip, including numeric references.
    #[test]
    fn escaping() {
        let text = "Tom & Jerry <\"'>";
        assert_eq!(escape(text), "Tom &amp; Jerry &lt;&quot;&apos;&gt;");
        assert_eq!(unescape(&escape(text)), text);
        assert_eq!(unescape("&#65;&#x42;&unknown; & x"), "AB&unknown; & x");
        assert_eq!(escape("a\u{1}b"), "ab");
    }

    /// A typical Browse call with prefixes, an escaped value and an empty argument.
    #[test]
    fn browse_call() {
        let body = r#"<?xml version="1.0"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
  <s:Body>
    <u:Browse xmlns:u="urn:schemas-upnp-org:service:ContentDirectory:1">
      <ObjectID>s/Tom%20&amp;%20Jerry</ObjectID>
      <BrowseFlag>BrowseDirectChildren</BrowseFlag>
      <Filter>*</Filter>
      <StartingIndex>0</StartingIndex>
      <RequestedCount>50</RequestedCount>
      <SortCriteria/>
    </u:Browse>
  </s:Body>
</s:Envelope>"#;
        let call = parse_soap(body).unwrap();
        assert_eq!(call.action, "Browse");
        assert_eq!(call.argument("ObjectID"), Some("s/Tom%20&%20Jerry"));
        assert_eq!(call.argument("RequestedCount"), Some("50"));
        assert_eq!(call.argument("SortCriteria"), Some(""));
        assert_eq!(call.argument("Missing"), None);
    }

    /// Bodies without an action, or broken markup, give nothing.
    #[test]
    fn invalid_bodies() {
        assert!(parse_soap("<Envelope><Body></Body></Envelope>").is_none());
        assert!(parse_soap("not xml").is_none());
        assert!(parse_soap("<Envelope><Body><X").is_none());
    }
}
