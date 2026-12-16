//! Words as a feed gives them, made plain: markup and entities taken out, and long text cut.

/// Text with its markup taken out and its entities resolved, on one line. A tag that ends a
/// line or a block stands for a space, and one inside a word for nothing.
pub fn plain(marked_up: &str) -> String {
    let mut out = String::with_capacity(marked_up.len().min(4096));
    let mut rest = marked_up;
    // Once a search to the end of the text finds nothing, it is not made again.
    let (mut ends_left, mut closes_left) = (true, [true; 2]);
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        // A tag opens with a letter, a slash or an exclamation mark; any other is a plain sign.
        let opens = after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!');
        let tag = if opens && ends_left { after.find('>') } else { None };
        ends_left &= !opens || tag.is_some();
        let Some(end) = tag else {
            out.push('<');
            rest = after;
            continue;
        };
        let closing = after.starts_with('/');
        let name = after[..end].trim_start_matches('/').chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
        if ["br", "p", "div", "li", "tr", "td", "ul", "ol", "h1", "h2", "h3", "h4", "figcaption", "blockquote"].contains(&name.as_str()) {
            out.push(' ');
        }
        rest = &after[end + 1..];
        // What a script or a style holds is not words to read.
        if let Some(which) = ["script", "style"].iter().position(|skip| !closing && name == *skip).filter(|which| closes_left[*which]) {
            match close_of(rest, ["script", "style"][which]) {
                Some(close) => rest = rest[close..].find('>').map_or("", |end| &rest[close + end + 1..]),
                None => closes_left[which] = false,
            }
        }
    }
    out.push_str(rest);
    // Marks that take no room, which some feeds open a headline with, are dropped.
    let unseen = |c: char| matches!(c, '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}' | '\u{ad}') || (c.is_control() && !c.is_whitespace());
    entities(&out).replace(unseen, "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where the tag that closes `name` starts, in small letters or large.
fn close_of(text: &str, name: &str) -> Option<usize> {
    text.as_bytes().windows(name.len() + 2).position(|at| at.starts_with(b"</") && at[2..].eq_ignore_ascii_case(name.as_bytes()))
}

/// The start of a text, of at most `most` bytes.
pub fn start(text: &str, most: usize) -> &str {
    let end = (0..=text.len().min(most)).rev().find(|at| text.is_char_boundary(*at)).unwrap_or(0);
    &text[..end]
}

/// Text with the entities a feed's words carry resolved, by name or by number. One that is not
/// known is left as written.
pub fn entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        // An entity's name is short, so its end is looked for only nearby.
        let meant = rest.as_bytes()[1..].iter().take(11).position(|byte| *byte == b';').and_then(|end| {
            let name = &rest[1..1 + end];
            let text = match name {
                "amp" => "&".to_string(),
                "lt" => "<".to_string(),
                "gt" => ">".to_string(),
                "quot" => "\"".to_string(),
                "apos" => "'".to_string(),
                "nbsp" => " ".to_string(),
                "rsquo" => "\u{2019}".to_string(),
                "lsquo" => "\u{2018}".to_string(),
                "rdquo" => "\u{201d}".to_string(),
                "ldquo" => "\u{201c}".to_string(),
                "ndash" => "\u{2013}".to_string(),
                "mdash" => "\u{2014}".to_string(),
                "hellip" => "\u{2026}".to_string(),
                n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32)?.to_string(),
                n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32)?.to_string(),
                _ => return None,
            };
            Some((text, end + 2))
        });
        match meant {
            Some((text, used)) => {
                out.push_str(&text);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Text of at most `most` characters, cut near a word's end with a mark that more followed.
/// The cut falls back to a space only when one is near, since some writing has none.
pub fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let kept: String = text.chars().take(most.saturating_sub(1)).collect();
    let kept = match kept.char_indices().rev().take(24).find(|(_, c)| *c == ' ') {
        Some((space, _)) => &kept[..space],
        None => kept.as_str(),
    };
    format!("{}…", kept.trim_end_matches([',', ';', ':', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_goes_and_plain_signs_stay() {
        assert_eq!(plain("<p>Rain is <b>likely</b>.</p><br>More at <a href=\"https://x/\">the site</a>"), "Rain is likely. More at the site");
        assert_eq!(plain("If x < 5 and y > 3, send <3"), "If x < 5 and y > 3, send <3");
        assert_eq!(plain("Before<script>var a = '<p>';</script>After<style>p{}</style>."), "BeforeAfter.");
        assert_eq!(plain("  Two\n\tlines  "), "Two lines");
        assert_eq!(plain("An unclosed <b tag"), "An unclosed <b tag");
        assert_eq!(plain("\u{200b}The dam\u{ad}age &#8203;done"), "The damage done");
        assert_eq!(plain("One<STYLE>p{}</Style >two<script>never closed"), "Onetwonever closed");
        assert_eq!((start("caf\u{e9}", 4), start("caf\u{e9}", 5), start("", 3)), ("caf", "caf\u{e9}", ""));
    }

    #[test]
    fn entities_are_resolved_by_name_and_by_number() {
        assert_eq!(entities("Tom &amp; Jo&#39;s &quot;do&quot; &lt;soon&gt; &#8217;&#x2019;&rsquo; &mdash; Q&A &unknown; &"), "Tom & Jo's \"do\" <soon> \u{2019}\u{2019}\u{2019} \u{2014} Q&A &unknown; &");
        // What a feed escaped twice comes out as text, not as a tag.
        assert_eq!(plain("AT&amp;T &amp;lt;b&amp;gt;"), "AT&T &lt;b&gt;");
    }

    #[test]
    fn text_made_to_be_slow_is_still_read_quickly() {
        let started = std::time::Instant::now();
        for hostile in ["&".repeat(400_000), "<a ".repeat(300_000), "<style></style>".repeat(60_000), "<script>".repeat(100_000), "<".repeat(400_000)] {
            plain(&hostile);
        }
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }

    #[test]
    fn long_text_is_cut_near_a_word_s_end() {
        assert_eq!(cut("Short", 10), "Short");
        assert_eq!(cut("The council voted on Tuesday, after hours of debate, to close the road", 40), "The council voted on Tuesday, after…");
        let unspaced = "会議の議題について話し合います。".repeat(10);
        let kept = cut(&unspaced, 30);
        assert!(kept.chars().count() == 30 && kept.ends_with('…'), "{kept}");
    }
}
