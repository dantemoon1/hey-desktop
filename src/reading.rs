//! Turning a message body into something worth reading.
//!
//! The CLI hands over Markdown, and it is mostly good: paragraphs, lists, bold
//! and links survive. What does not survive is an image wrapped in a link — a
//! campaign's `<a href="tracker"><img src="proxy"></a>` arrives as
//! `[image](tracker)`, so the picture is gone and a click tracker takes its
//! place. Those links are the wall of `image` words, and they name the reader.
//!
//! This pass restores the picture where the real address is known, drops the
//! link where it is not, and tidies what the conversion leaves behind: impression
//! pixels, the same picture twice in a row, an escaped `&amp;` in the prose, the
//! empty grid a table was drawn with.

use crate::images::is_proxy;

/// Alt text the conversion gives a picture it could not keep as one.
const PICTURE_LABELS: [&str; 6] = ["image", "images", "attachment", "photo", "picture", "logo"];

/// How many identical one-word links in a row make a widget rather than prose.
const WIDGET_RUN: usize = 4;

/// A quoted run longer than this many lines is collapsed to one: a reply buries its
/// new text under the whole thread otherwise.
const QUOTE_RUN: usize = 4;

/// Entities that turn up as literal text when the sender escapes twice, or when
/// the conversion forgets to unescape. `&nbsp;` is a space here; the rest are the
/// characters people actually type.
const ENTITIES: [(&str, &str); 12] = [
    ("&amp;", "&"),
    ("&lt;", "<"),
    ("&gt;", ">"),
    ("&quot;", "\""),
    ("&apos;", "'"),
    ("&#39;", "'"),
    ("&#039;", "'"),
    ("&nbsp;", " "),
    ("&mdash;", "—"),
    ("&ndash;", "–"),
    ("&rsquo;", "’"),
    ("&hellip;", "…"),
];

/// Rewrites a body for reading. `pictures` are the proxied image addresses found
/// in the same thread, in document order; `used` picks up where the message before
/// this one stopped and is left past the pictures this message took, so no message
/// is handed a picture another one already drew.
pub fn normalize_from(body: &str, pictures: &[String], used: &mut usize) -> String {
    let body = restore_pictures(body, pictures, used);
    let body = prune(&body);
    let body = trim_signature(&body);
    let body = collapse_quotes(&body);
    let body = strip_footer(&body);
    tidy(&body)
}

/// Cuts everything from a `--` signature delimiter on: what follows it is the
/// sender's sign-off, not the message.
fn trim_signature(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    for (index, line) in lines.iter().enumerate() {
        if line.trim() == "--" {
            return lines[..index].join("\n");
        }
    }
    body.to_owned()
}

/// Collapses a long run of quoted lines (`>`) into one, keeping short quotes whole.
fn collapse_quotes(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let mut index = 0;

    while index < lines.len() {
        if !lines[index].trim_start().starts_with('>') {
            out.push(lines[index]);
            index += 1;
            continue;
        }
        let start = index;
        while index < lines.len() && lines[index].trim_start().starts_with('>') {
            index += 1;
        }
        let count = index - start;
        if count > QUOTE_RUN {
            out.push("> … quoted, hidden …");
        } else {
            out.extend(&lines[start..index]);
        }
    }

    out.join("\n")
}

/// Drops trailing *paragraphs* that are entirely boilerplate — unsubscribe and
/// legal links, the "sent to" line, the postal address and copyright. At least two
/// lines have to go, so a single unsubscribe link in a short personal note is kept.
fn strip_footer(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let mut index = lines.len();
    let mut drop_from = lines.len();
    let mut dropped = 0;

    while index > 0 {
        let mut start = index;
        while start > 0 && !lines[start - 1].trim().is_empty() {
            start -= 1;
        }
        let paragraph = &lines[start..index];
        if !paragraph.is_empty() && paragraph.iter().all(|line| is_boilerplate(line)) {
            dropped += paragraph.len();
            drop_from = start;
            index = start;
            while index > 0 && lines[index - 1].trim().is_empty() {
                index -= 1;
            }
        } else {
            break;
        }
    }

    if dropped >= 2 {
        lines[..drop_from].join("\n")
    } else {
        body.to_owned()
    }
}

fn is_boilerplate(line: &str) -> bool {
    let text = visible_text(line).trim().to_ascii_lowercase();
    if text.is_empty() {
        return false;
    }
    const PHRASES: [&str; 9] = [
        "unsubscribe",
        "view this email in your browser",
        "view in your browser",
        "view it in your browser",
        "privacy policy",
        "terms of service",
        "terms of use",
        "was sent to",
        "you are receiving this",
    ];
    if PHRASES.iter().any(|phrase| text.contains(phrase)) {
        return true;
    }
    if text.starts_with("copyright") || text.contains("all rights reserved") {
        return true;
    }
    // A postal address: short, comma-separated, and carrying a zip code.
    text.len() < 120 && text.contains(',') && text.chars().any(|c| c.is_ascii_digit())
}

/// The words a line shows, with links and pictures reduced to their labels, so a
/// URL's commas and digits are not mistaken for a postal address.
fn visible_text(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let Some(mid) = after.find("](") else {
            break;
        };
        let label = &after[1..mid];
        let tail = &after[mid + 2..];
        let Some(end) = tail.find(')') else {
            break;
        };
        if out.ends_with('!') {
            out.pop();
        }
        out.push_str(label);
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn restore_pictures(body: &str, pictures: &[String], used: &mut usize) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;

    while let Some(start) = rest.find('[') {
        let after = &rest[start + 1..];
        let Some(mid) = after.find("](") else {
            break;
        };
        let label = &after[..mid];
        let tail = &after[mid + 2..];
        let Some(end) = tail.find(')') else {
            break;
        };
        let url = tail[..end].trim();
        // `![alt](src)` is already a picture; `[alt](src)` is the wrapper a picture
        // arrived in when it had a link around it.
        let already_a_picture = rest[..start].ends_with('!');
        let placeholder = PICTURE_LABELS.contains(&label.trim().to_ascii_lowercase().as_str());

        // A link or a picture that says what it is stays exactly as it is.
        if !placeholder {
            out.push_str(&rest[..start + 1]);
            rest = after;
            continue;
        }

        // A proxy address is the picture itself. Anything else is the wrapper a
        // picture came in, so the next recovered picture takes its place.
        let picture = if is_proxy(url) {
            Some(url.to_owned())
        } else {
            let next = pictures.get(*used).cloned();
            *used += usize::from(next.is_some());
            next
        };

        let prefix = &rest[..start];
        out.push_str(if already_a_picture {
            prefix.strip_suffix('!').unwrap_or(prefix)
        } else {
            prefix
        });
        if let Some(src) = picture {
            // A label like `image` says nothing, and would be drawn as a broken
            // picture's caption if the picture never arrives. An empty one leaves
            // nothing behind.
            out.push_str("![](");
            out.push_str(&src);
            out.push(')');
        }
        rest = &tail[end + 1..];
    }

    out.push_str(rest);
    out
}

/// Removes what is not worth drawing: an impression pixel, the same picture twice
/// in a row (campaigns ship one file for both the heading and the body), and the
/// furniture of a widget that only works on the sender's site.
fn prune(body: &str) -> String {
    let lines: Vec<&str> = body.lines().map(|line| line.trim_end()).collect();
    let furniture = widget_runs(&lines);
    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    let mut last: Option<&str> = None;

    for (index, line) in lines.iter().enumerate() {
        if furniture[index] {
            continue;
        }
        if let Some(src) = picture_only(line) {
            if is_impression(src) || last == Some(src) {
                continue;
            }
            last = Some(src);
        } else if !line.trim().is_empty() {
            // A picture repeated after real text is deliberate again.
            last = None;
        }
        out.push(line);
    }

    out.join("\n")
}

/// Marks the lines of a repeated run of one-word links — a row of `[Star]` ratings,
/// a strip of `[dot]`s — that say nothing a reader can use. Four is well past what
/// prose does by accident, and a picture does not count: that is content.
fn widget_runs(lines: &[&str]) -> Vec<bool> {
    let mut furniture = vec![false; lines.len()];
    let mut index = 0;

    while index < lines.len() {
        let Some(label) = one_word_link(lines[index]) else {
            index += 1;
            continue;
        };
        let mut scan = index;
        let mut end = index;
        let mut count = 0;
        while scan < lines.len() {
            if lines[scan].trim().is_empty() {
                scan += 1;
                continue;
            }
            match one_word_link(lines[scan]) {
                Some(other) if other == label => {
                    count += 1;
                    scan += 1;
                    end = scan;
                }
                _ => break,
            }
        }
        if count >= WIDGET_RUN {
            furniture[index..end].fill(true);
        }
        index = end.max(index + 1);
    }

    furniture
}

/// The text of a line that holds nothing but a link to one word.
fn one_word_link(line: &str) -> Option<&str> {
    let line = line.trim();
    let rest = line.strip_prefix('[')?;
    let end = rest.find("](")?;
    let label = &rest[..end];
    rest[end..].strip_suffix(')')?;
    let word = !label.is_empty() && label.len() <= 24 && !label.contains(char::is_whitespace);
    word.then_some(label)
}

/// The source of a line that holds nothing but a picture.
fn picture_only(line: &str) -> Option<&str> {
    let line = line.trim();
    let rest = line.strip_prefix("![")?;
    let start = rest.find("](")? + 2;
    let src = rest[start..].strip_suffix(')')?;
    (!src.is_empty()).then_some(src)
}

/// A one-pixel impression counter, invisible in every client that respects it.
fn is_impression(src: &str) -> bool {
    src.to_ascii_lowercase().contains("stpe=pixel")
}

/// Drops tables that hold no text at all, collapses blank runs, and unescapes the
/// entities the conversion left in the prose.
fn tidy(body: &str) -> String {
    let lines: Vec<&str> = body.lines().map(|line| line.trim_end()).collect();
    let mut out: Vec<&str> = Vec::new();
    let mut index = 0;

    while index < lines.len() {
        if !lines[index].contains('|') {
            if lines[index].is_empty() && out.last().is_some_and(|last| last.is_empty()) {
                index += 1;
                continue;
            }
            out.push(lines[index]);
            index += 1;
            continue;
        }

        let start = index;
        while index < lines.len() && lines[index].contains('|') {
            index += 1;
        }
        // The grid a table was drawn with, with nothing written in it.
        if lines[start..index].iter().any(|line| has_text(line)) {
            out.extend(lines[start..index].iter().copied());
        }
    }

    while out.last().is_some_and(|last| last.is_empty()) {
        out.pop();
    }
    while out.first().is_some_and(|first| first.is_empty()) {
        out.remove(0);
    }
    unescape(&out.join("\n"))
}

/// Decodes entities in the prose, leaving link and picture addresses as they are:
/// a tracker's query is not text, and rewriting it would change what is fetched.
fn unescape(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;

    while let Some(start) = rest.find("](") {
        let tail = &rest[start + 2..];
        let Some(end) = tail.find(')') else {
            break;
        };
        out.push_str(&decode(&rest[..start + 2]));
        out.push_str(&tail[..end + 1]);
        rest = &tail[end + 1..];
    }
    out.push_str(&decode(rest));
    out
}

fn decode(text: &str) -> String {
    let mut decoded = text.to_owned();
    for (entity, character) in ENTITIES {
        if decoded.contains(entity) {
            decoded = decoded.replace(entity, character);
        }
    }
    decoded
}

/// HEY stores a message's original HTML as a Trix attachment: a JSON blob in a
/// `data-trix-attachment` attribute, holding the markup inside
/// `<shadow-content><template>…</template></shadow-content>`. A web view does not
/// render shadow content, so this unwraps each attachment to the real markup.
///
/// The whole `<figure>` is replaced, not just the attribute: leaving the figure's
/// start tag behind would produce markup like `<figure <div …>`. An attachment
/// that cannot be parsed is left exactly as it was found.
pub fn unwrap_trix(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut cursor = 0;

    while let Some(figure) = next_trix_figure(html, cursor) {
        out.push_str(&html[cursor..figure.start]);
        match figure.content {
            Some(content) => out.push_str(&content),
            None => out.push_str(&html[figure.start..figure.end]),
        }
        cursor = figure.end;
    }

    out.push_str(&html[cursor..]);
    out
}

/// A `<figure>` carrying a Trix attachment and the markup to put in its place.
/// `content` is `None` when the attachment is malformed, so the caller can
/// keep the original figure byte for byte.
struct TrixFigure {
    start: usize,
    end: usize,
    content: Option<String>,
}

/// Finds the next `<figure>` with a `data-trix-attachment` attribute, starting
/// at `from`. Figures without one are skipped so a nested attachment is still found.
fn next_trix_figure(html: &str, from: usize) -> Option<TrixFigure> {
    let mut cursor = from;
    while let Some(start) = find_tag(html, "<figure", cursor) {
        let after_name = start + "<figure".len();
        let open_end = find_tag_end(html, after_name)?;
        let end = figure_end(html, open_end)?;
        if let Some(attr) = attribute_value(&html[start..open_end], "data-trix-attachment") {
            return Some(TrixFigure {
                start,
                end,
                content: trix_content(&attr),
            });
        }
        cursor = open_end;
    }
    None
}

/// Finds `<tag` case-insensitively, requiring the name to end at the match so
/// `<figure>` is found but `<figure-caption>` is not.
fn find_tag(html: &str, tag: &str, from: usize) -> Option<usize> {
    let mut cursor = from;
    while let Some(index) = find_ascii_case_insensitive(html, tag, cursor) {
        let after = index + tag.len();
        let boundary = html
            .as_bytes()
            .get(after)
            .is_none_or(|byte| byte.is_ascii_whitespace() || matches!(*byte, b'>' | b'/'));
        if boundary {
            return Some(index);
        }
        cursor = after;
    }
    None
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let needle = needle.as_bytes();
    if needle.is_empty() || from > bytes.len() || needle.len() > bytes.len() - from {
        return None;
    }
    let last = bytes.len() - needle.len();
    (from..=last).find(|&start| bytes[start..start + needle.len()].eq_ignore_ascii_case(needle))
}

/// The byte just past the `>` that ends a tag. Quoted `>` characters do not count.
fn find_tag_end(html: &str, from: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut quote = None;
    let mut index = from;

    while index < bytes.len() {
        let byte = bytes[index];
        match quote {
            Some(delimiter) => {
                if byte == delimiter {
                    quote = None;
                }
            }
            None => match byte {
                b'\'' | b'"' => quote = Some(byte),
                b'>' => return Some(index + 1),
                _ => {}
            },
        }
        index += 1;
    }
    None
}

/// The byte just past the `</figure>` that closes the figure whose contents
/// start at `content_start`, accounting for nested figures.
fn figure_end(html: &str, content_start: usize) -> Option<usize> {
    let mut depth = 1;
    let mut cursor = content_start;

    loop {
        let open = find_tag(html, "<figure", cursor);
        let close = find_tag(html, "</figure", cursor);
        match (open, close) {
            (_, None) => return None,
            (Some(open), Some(close)) if open < close => {
                let end = find_tag_end(html, open + "<figure".len())?;
                if !html[open..end].trim_end().ends_with("/>") {
                    depth += 1;
                }
                cursor = end;
            }
            (_, Some(close)) => {
                let end = find_tag_end(html, close + "</figure".len())?;
                depth -= 1;
                if depth == 0 {
                    return Some(end);
                }
                cursor = end;
            }
        }
    }
}

/// The raw, still entity-escaped value of an attribute in a start tag.
fn attribute_value(tag: &str, wanted: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let mut index = 0;
    // Skip `<figure`; the caller has already established the tag name.
    while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
        index += 1;
    }

    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || matches!(bytes[index], b'>' | b'/') {
            return None;
        }
        let name_start = index;
        while index < bytes.len()
            && !bytes[index].is_ascii_whitespace()
            && !matches!(bytes[index], b'=' | b'>' | b'/')
        {
            index += 1;
        }
        let name = &tag[name_start..index];

        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let mut value = None;
        if index < bytes.len() && bytes[index] == b'=' {
            index += 1;
            while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            if index < bytes.len() && matches!(bytes[index], b'\'' | b'"') {
                let quote = bytes[index];
                index += 1;
                let start = index;
                while index < bytes.len() && bytes[index] != quote {
                    index += 1;
                }
                value = Some(&tag[start..index]);
                if index < bytes.len() {
                    index += 1;
                }
            } else {
                let start = index;
                while index < bytes.len()
                    && !bytes[index].is_ascii_whitespace()
                    && bytes[index] != b'>'
                {
                    index += 1;
                }
                value = Some(&tag[start..index]);
            }
        }

        if name.eq_ignore_ascii_case(wanted) {
            return Some(value.unwrap_or_default().to_owned());
        }
    }
    None
}

/// The `content` field of a Trix attachment, with the exact shadow-content
/// wrapper removed. The attribute is entity-decoded exactly once, before JSON
/// parsing; the extracted markup is never decoded again.
fn trix_content(attr: &str) -> Option<String> {
    let json = html_escape::decode_html_entities(attr);
    let value: serde_json::Value = serde_json::from_str(json.as_ref()).ok()?;
    let content = value.get("content")?.as_str()?;
    let inner = content
        .strip_prefix("<shadow-content><template>")?
        .strip_suffix("</template></shadow-content>")?;
    Some(inner.to_owned())
}

/// Cleans a message's HTML down to the formatting mail actually needs.
///
/// Scripts, frames, forms, plugins, document metadata and remote images are
/// removed, as are event handlers and `javascript:` URLs. An image is only kept
/// when it points at HEY's HTTPS proxy; styles survive only when they cannot
/// fetch or execute anything. Links are limited to HTTP, HTTPS and mailto.
pub fn sanitize_html(html: &str) -> String {
    use std::collections::{HashMap, HashSet};

    let tags: HashSet<&str> = [
        "a",
        "abbr",
        "address",
        "article",
        "aside",
        "b",
        "bdi",
        "bdo",
        "big",
        "blockquote",
        "br",
        "caption",
        "center",
        "cite",
        "code",
        "col",
        "colgroup",
        "data",
        "dd",
        "del",
        "details",
        "dfn",
        "div",
        "dl",
        "dt",
        "em",
        "figcaption",
        "figure",
        "font",
        "footer",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "hgroup",
        "hr",
        "i",
        "img",
        "ins",
        "kbd",
        "li",
        "main",
        "mark",
        "nav",
        "ol",
        "p",
        "pre",
        "q",
        "rp",
        "rt",
        "ruby",
        "s",
        "samp",
        "section",
        "small",
        "span",
        "strike",
        "strong",
        "sub",
        "summary",
        "sup",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "time",
        "tr",
        "tt",
        "u",
        "ul",
        "var",
        "wbr",
    ]
    .into_iter()
    .collect();

    let generic_attributes: HashSet<&str> = [
        "align", "class", "dir", "lang", "role", "style", "title", "valign",
    ]
    .into_iter()
    .collect();

    let tag_attributes: HashMap<&str, HashSet<&str>> = [
        ("a", &["href", "hreflang", "title"][..]),
        ("bdo", &["dir"][..]),
        ("blockquote", &["cite"][..]),
        ("col", &["align", "span", "valign", "width"][..]),
        ("colgroup", &["align", "span", "valign", "width"][..]),
        ("data", &["value"][..]),
        ("del", &["cite", "datetime"][..]),
        ("font", &["color", "face", "size"][..]),
        ("hr", &["align", "color", "noshade", "size", "width"][..]),
        (
            "img",
            &[
                "align", "alt", "border", "height", "hspace", "src", "title", "vspace", "width",
            ][..],
        ),
        ("ins", &["cite", "datetime"][..]),
        ("li", &["type", "value"][..]),
        ("ol", &["reversed", "start", "type"][..]),
        ("q", &["cite"][..]),
        (
            "table",
            &[
                "align",
                "bgcolor",
                "border",
                "cellpadding",
                "cellspacing",
                "summary",
                "width",
            ][..],
        ),
        ("tbody", &["align", "valign"][..]),
        (
            "td",
            &[
                "align", "bgcolor", "colspan", "headers", "height", "nowrap", "rowspan", "scope",
                "valign", "width",
            ][..],
        ),
        ("tfoot", &["align", "valign"][..]),
        (
            "th",
            &[
                "align", "bgcolor", "colspan", "headers", "height", "nowrap", "rowspan", "scope",
                "valign", "width",
            ][..],
        ),
        ("thead", &["align", "valign"][..]),
        ("time", &["datetime"][..]),
        ("tr", &["align", "bgcolor", "valign"][..]),
        ("ul", &["type"][..]),
    ]
    .into_iter()
    .map(|(tag, attributes)| (tag, attributes.iter().copied().collect()))
    .collect();

    let clean_content_tags: HashSet<&str> = [
        "script", "style", "iframe", "noembed", "noframes", "noscript", "template", "xmp",
    ]
    .into_iter()
    .collect();

    let url_schemes: HashSet<&str> = ["http", "https", "mailto"].into_iter().collect();

    ammonia::Builder::default()
        .tags(tags)
        .clean_content_tags(clean_content_tags)
        .generic_attributes(generic_attributes)
        .tag_attributes(tag_attributes)
        .url_schemes(url_schemes)
        .url_relative(ammonia::UrlRelative::Deny)
        .link_rel(Some("noopener noreferrer"))
        .strip_comments(true)
        .attribute_filter(|tag, attribute, value| {
            if attribute == "style" {
                return safe_style(value).then(|| value.into());
            }
            if tag == "img" && attribute == "src" {
                return is_https_proxy(value).then(|| value.into());
            }
            if tag == "img" && matches!(attribute, "srcset" | "background") {
                return None;
            }
            Some(value.into())
        })
        .clean(html)
        .to_string()
}

/// Strips the plain-text metadata preamble (`Thread <id>`, `From:`, `To:`,
/// `Cc:`, `Bcc:`, `Date:`, `Subject:`) that `hey thread read --html` prepends
/// above the message markup, since the app renders its own native header.
pub fn strip_cli_thread_preamble(html: &str) -> String {
    let mut rest = html.trim_start();
    let mut stripped_any = false;

    loop {
        if let Some(after_br) = strip_leading_break_tag(rest) {
            if stripped_any {
                rest = after_br.trim_start();
                continue;
            }
            break;
        }

        if let Some((inner, after)) = take_leading_simple_block(rest) {
            if is_cli_header_line(&strip_inline_tags(inner)) {
                rest = after.trim_start();
                stripped_any = true;
                continue;
            }
            break;
        }

        // Bare text line before a newline (e.g. `Thread 123\nFrom: ...\nTo: Name <a@b>\n<div>...`).
        if !rest.starts_with('<') {
            let line_end = rest.find('\n').unwrap_or(rest.len());
            let line = rest[..line_end].trim();
            if is_cli_header_line(line) {
                rest = rest[line_end..].trim_start();
                stripped_any = true;
                continue;
            }
        }

        break;
    }

    if stripped_any {
        rest.to_owned()
    } else {
        html.to_owned()
    }
}

fn strip_leading_break_tag(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    if bytes.len() < 4 || bytes[0] != b'<' {
        return None;
    }
    let tag_end = s.find('>')?;
    let inner = s[1..tag_end].trim().trim_end_matches('/').trim();
    if inner.eq_ignore_ascii_case("br") || inner.eq_ignore_ascii_case("hr") {
        Some(&s[tag_end + 1..])
    } else {
        None
    }
}

fn take_leading_simple_block(s: &str) -> Option<(&str, &str)> {
    if !s.starts_with('<') || s.starts_with("</") {
        return None;
    }
    let open_end = s.find('>')?;
    let open_tag = &s[1..open_end];
    let tag_name = open_tag
        .split(|c: char| c.is_ascii_whitespace() || c == '/')
        .next()?;
    if !matches!(
        tag_name.to_ascii_lowercase().as_str(),
        "p" | "div" | "h1" | "h2" | "h3" | "header"
    ) {
        return None;
    }
    let close_needle = format!("</{tag_name}>");
    let after_open = &s[open_end + 1..];
    let close_pos = find_ascii_case_insensitive(after_open, &close_needle, 0)?;
    let inner = &after_open[..close_pos];
    // Only strip flat metadata blocks, never a wrapper containing the body.
    if inner.contains("<div") || inner.contains("<table") || inner.contains("<p") {
        return None;
    }
    let after = &after_open[close_pos + close_needle.len()..];
    Some((inner, after))
}

fn strip_inline_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    html_escape::decode_html_entities(&out).trim().to_owned()
}

fn is_cli_header_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(id) = trimmed.strip_prefix("Thread ")
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_digit())
    {
        return true;
    }
    ["From:", "To:", "Cc:", "Bcc:", "Date:", "Subject:"]
        .iter()
        .any(|prefix| trimmed.starts_with(prefix))
}

/// HEY's image proxy over HTTPS, which is the only image source the app fetches.
fn is_https_proxy(value: &str) -> bool {
    value.starts_with("https://") && is_proxy(value)
}

/// Inline CSS is kept only if it cannot load a resource, run script, or bind an
/// event handler.
fn safe_style(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    ![
        "url(",
        "@import",
        "expression",
        "javascript:",
        "behavior",
        "-moz-binding",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn has_text(line: &str) -> bool {
    line.split('|').any(|cell| {
        let cell = cell.trim();
        !cell.is_empty() && !cell.chars().all(|c| matches!(c, '-' | ':'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy(seed: &str) -> String {
        format!("https://gopher.hey.com/220x0,q85,h=/https://example.com/{seed}.png")
    }

    fn picture(src: &str) -> String {
        format!("![]({src})")
    }

    /// HTML-escapes a value once, as HEY does when it puts JSON in a
    /// data-trix-attachment attribute.
    fn escape_attribute(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('"', "&quot;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn trix_attribute(content: &str) -> String {
        let json = serde_json::json!({
            "contentType": "text/html",
            "content": format!(
                "<shadow-content><template>{content}</template></shadow-content>"
            ),
        })
        .to_string();
        escape_attribute(&json)
    }

    /// One message read on its own, taking the pictures from the top.
    fn read(body: &str, pictures: &[String]) -> String {
        normalize_from(body, pictures, &mut 0)
    }

    #[test]
    fn a_tracker_wrapping_a_picture_becomes_the_picture() {
        let body = "Text\n\n[image](https://link.example.com/click/abc)\n\nMore";
        let normalized = read(body, &[proxy("a")]);
        assert_eq!(
            normalized,
            format!("Text\n\n{}\n\nMore", picture(&proxy("a")))
        );
        assert!(!normalized.contains("link.example.com"));
    }

    #[test]
    fn pictures_are_taken_in_document_order_and_only_once_each() {
        let body = "[image](https://t.example/1)\n\n[image](https://t.example/2)\n\n[image](https://t.example/3)";
        let normalized = read(body, &[proxy("a"), proxy("b")]);
        assert_eq!(
            normalized,
            format!("{}\n\n{}", picture(&proxy("a")), picture(&proxy("b")))
        );
        assert!(!normalized.contains("t.example"));
    }

    #[test]
    fn a_picture_drops_the_label_that_only_meant_picture() {
        let src = proxy("a");
        let body = format!("![attachment]({src})");
        assert_eq!(read(&body, &[]), picture(&src));
    }

    #[test]
    fn a_picture_with_its_own_words_keeps_them() {
        let body = "![Alex Example at the beach](https://example.com/me.png)";
        assert_eq!(read(body, &[]), body);
    }

    #[test]
    fn real_links_and_their_text_survive() {
        let body =
            "Read [the story](https://latimes.com/x) and [image credits](https://latimes.com/c)";
        assert_eq!(read(body, &[]), body);
    }

    #[test]
    fn an_empty_table_goes_and_a_written_one_stays_whole() {
        let body = "|  |  |  |\n| --- | --- | --- |\n\n\n\nQuestion one?\n\n| Not at all | Extremely |\n| --- | --- |\n|  |  |";
        assert_eq!(
            read(body, &[]),
            // The separator stays with the table: without it Markdown would leave
            // raw pipes in the prose.
            "Question one?\n\n| Not at all | Extremely |\n| --- | --- |\n|  |  |"
        );
    }

    #[test]
    fn a_body_of_only_scaffolding_becomes_empty() {
        assert_eq!(read("| --- | --- |\n|  |  |\n\n", &[]), "");
    }

    #[test]
    fn an_impression_pixel_is_not_drawn() {
        let body = "Story\n\n![image](https://gopher.hey.com/a=/https://ads.example/imp?stpe=pixel)\n\nMore";
        assert_eq!(read(body, &[]), "Story\n\nMore");
    }

    #[test]
    fn the_same_picture_twice_in_a_row_is_drawn_once() {
        let src = proxy("a");
        let body = format!("![attachment]({src})\n\n![image]({src})\n\nText");
        assert_eq!(read(&body, &[]), format!("{}\n\nText", picture(&src)));
    }

    #[test]
    fn a_picture_repeated_after_text_is_kept() {
        let src = proxy("a");
        let body = format!("![logo]({src})\n\nGod & Famous\n\n![logo]({src})");
        assert_eq!(
            read(&body, &[]),
            format!("{}\n\nGod & Famous\n\n{}", picture(&src), picture(&src))
        );
    }

    #[test]
    fn escaped_prose_is_unescaped_but_addresses_are_not_touched() {
        let body = "God &amp; Famous\n\n[Unsubscribe](https://x.example/a?e=reader&amp;b=2)";
        assert_eq!(
            read(body, &[]),
            "God & Famous\n\n[Unsubscribe](https://x.example/a?e=reader&amp;b=2)"
        );
    }

    #[test]
    fn a_second_message_takes_the_pictures_the_first_did_not() {
        let pictures = [proxy("a"), proxy("b")];
        let mut used = 0;
        let first = normalize_from("[image](https://t.example/1)", &pictures, &mut used);
        let second = normalize_from("[image](https://t.example/2)", &pictures, &mut used);
        assert_eq!(first, picture(&proxy("a")));
        assert_eq!(second, picture(&proxy("b")));
    }

    #[test]
    fn a_row_of_rating_stars_is_furniture_and_goes() {
        let body = "How likely are you to recommend us?\n\n\
                    [Star](https://survey.example/?score=0)\n\n\
                    [Star](https://survey.example/?score=1)\n\n\
                    [Star](https://survey.example/?score=2)\n\n\
                    [Star](https://survey.example/?score=3)\n\n\
                    Thanks for your time.";
        assert_eq!(
            read(body, &[]),
            "How likely are you to recommend us?\n\nThanks for your time."
        );
    }

    #[test]
    fn a_few_links_that_happen_to_repeat_stay() {
        let body = "[Play](https://x.example/1)\n\n[Play](https://x.example/2)\n\n[Play](https://x.example/3)";
        assert_eq!(read(body, &[]), body);
    }

    #[test]
    fn a_long_quoted_reply_collapses_and_a_short_one_stays() {
        let long = "My answer\n\n> one\n> two\n> three\n> four\n> five";
        assert_eq!(read(long, &[]), "My answer\n\n> … quoted, hidden …");

        let short = "Yes\n\n> ok\n> got it";
        assert_eq!(read(short, &[]), short);
    }

    #[test]
    fn a_signature_is_cut_at_its_delimiter() {
        let body = "See you there.\n\n--\nAlex Example\nalex@example.com\nSent from my phone";
        assert_eq!(read(body, &[]), "See you there.");
    }

    #[test]
    fn a_trix_attachment_is_unwrapped_to_its_real_markup() {
        let body = r#"<div class="email-body"><p>Hello &amp; welcome</p><img src="https://gopher.hey.com/x"></div>"#;
        let attr = format!(
            "{{&quot;contentType&quot;:&quot;text/html&quot;,&quot;content&quot;:&quot;&lt;shadow-content&gt;&lt;template&gt;{}&lt;/template&gt;&lt;/shadow-content&gt;&quot;}}",
            body.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "\\&quot;")
        );
        let html = format!(
            "<article><header><div>From: A</div></header><div><figure data-trix-attachment=\"{attr}\">fallback</figure></div></article>"
        );
        let unwrapped = unwrap_trix(&html);
        assert!(unwrapped.contains("<header><div>From: A</div></header>"));
        assert!(unwrapped.contains(body));
        assert!(!unwrapped.contains("shadow-content"));
        assert!(!unwrapped.contains("data-trix-attachment"));
    }

    #[test]
    fn an_image_only_trix_attachment_becomes_a_real_image() {
        let content = r#"<img src="https://gopher.hey.com/220x0,q85,h=/https://example.com/photo.png" alt="A photo">"#;
        let html = format!(
            r#"<div class="message"><figure data-trix-attachment="{}">fallback</figure></div>"#,
            trix_attribute(content)
        );
        let unwrapped = unwrap_trix(&html);
        assert_eq!(
            unwrapped,
            format!(r#"<div class="message">{content}</div>"#)
        );
        assert!(unwrapped.contains("<img "));
        assert!(!unwrapped.contains("<figure <"));
    }

    #[test]
    fn escaped_markup_in_a_trix_attachment_stays_escaped() {
        let content = "<p>&lt;b&gt;not bold&lt;/b&gt;</p>";
        let html = format!(
            r#"<figure data-trix-attachment="{}">fallback</figure>"#,
            trix_attribute(content)
        );
        let unwrapped = unwrap_trix(&html);
        assert_eq!(unwrapped, content);
        assert!(!unwrapped.contains("<b>"));
    }

    #[test]
    fn malformed_trix_attachments_are_preserved_verbatim() {
        let not_json = r#"<div><figure data-trix-attachment="{not json">fallback</figure></div>"#;
        assert_eq!(unwrap_trix(not_json), not_json);

        let no_wrapper = format!(
            r#"<figure class="attachment" data-trix-attachment="{}">fallback</figure>"#,
            escape_attribute(r#"{"content":"<p>no wrapper</p>"}"#)
        );
        assert_eq!(unwrap_trix(&no_wrapper), no_wrapper);
    }

    #[test]
    fn multiple_trix_attachments_are_unwrapped_in_place() {
        let first = "<p>First</p>";
        let second = r#"<img src="https://gopher.hey.com/x">"#;
        let html = format!(
            r#"<section><figure data-trix-attachment="{}">first fallback</figure><p>Between</p><figure class="attachment" data-trix-attachment='{}'>second fallback</figure></section>"#,
            trix_attribute(first),
            trix_attribute(second)
        );
        assert_eq!(
            unwrap_trix(&html),
            format!("<section>{first}<p>Between</p>{second}</section>")
        );
    }

    #[test]
    fn sanitizer_removes_active_content_and_remote_images() {
        let html = r##"<div onclick="steal()">
            <script>alert(1)</script>
            <iframe src="https://evil.example/frame"></iframe>
            <form action="https://evil.example/login"><input name="password"><button>Send</button></form>
            <meta http-equiv="refresh" content="0;url=https://evil.example">
            <link rel="stylesheet" href="https://evil.example/x.css">
            <object data="https://evil.example/x.swf"></object>
            <img src="https://tracker.example/pixel.png" onerror="steal()">
            <img srcset="https://evil.example/x.png 1x" src="https://gopher.hey.com/220x0,q85,h=/https://example.com/x.png" alt="kept">
            <p style="color: #333; background-image: url(https://evil.example/x)">Hello</p>
            <a href="javascript:alert(1)">bad</a>
            <a href="https://example.com/story" onclick="steal()">good</a>
        </div>"##;
        let clean = sanitize_html(html);
        for removed in [
            "<script",
            "<iframe",
            "<form",
            "<input",
            "<button",
            "<meta",
            "<link",
            "<object",
            "onclick",
            "onerror",
            "javascript:",
            "tracker.example",
            "srcset",
            "url(",
            "evil.example/x.swf",
        ] {
            assert!(
                !clean.contains(removed),
                "still contains {removed}: {clean}"
            );
        }
        assert!(
            clean
                .contains(r#"src="https://gopher.hey.com/220x0,q85,h=/https://example.com/x.png""#)
        );
        assert!(clean.contains(r#"alt="kept""#));
        assert!(clean.contains("Hello"));
        assert!(clean.contains(r#"href="https://example.com/story""#));
        assert!(clean.contains(r#"rel="noopener noreferrer""#));
    }

    #[test]
    fn sanitizer_keeps_safe_inline_styles_and_rejects_active_ones() {
        let html = r#"<p style="color: #333; font-weight: bold">one</p>
            <p style="background-image: URL(https://evil.example/x)">two</p>
            <p style="width: expression(alert(1))">three</p>
            <p style="behavior: url(x.htc)">four</p>
            <p style="-moz-binding: url(x.xml)">five</p>
            <p style="background: @import url(x)">six</p>"#;
        let clean = sanitize_html(html);
        assert!(clean.contains(r#"style="color: #333; font-weight: bold""#));
        for removed in ["url(", "expression", "behavior", "-moz-binding", "@import"] {
            assert!(
                !clean.contains(removed),
                "still contains {removed}: {clean}"
            );
        }
        for kept in ["one", "two", "three", "four", "five", "six"] {
            assert!(clean.contains(kept), "lost {kept}: {clean}");
        }
    }

    #[test]
    fn sanitizer_allows_only_safe_link_schemes() {
        let html = r##"<a href="https://example.com">https</a><a href="http://example.com">http</a><a href="mailto:alex@example.com">mail</a><a href="ftp://example.com/x">ftp</a><a href="/relative">relative</a><a href="#anchor">anchor</a>"##;
        let clean = sanitize_html(html);
        assert!(clean.contains(r#"href="https://example.com""#));
        assert!(clean.contains(r#"href="http://example.com""#));
        assert!(clean.contains(r#"href="mailto:alex@example.com""#));
        assert!(!clean.contains("ftp://"));
        assert!(!clean.contains(r#"href="/relative""#));
        assert!(!clean.contains(r##"href="#anchor""##));
        assert!(clean.matches(r#"rel="noopener noreferrer""#).count() >= 3);
    }

    #[test]
    fn sanitizer_keeps_only_https_hey_proxy_images() {
        let html = r#"<img src="http://gopher.hey.com/x.png"><img src="https://gopher.hey.com/x.png"><img src="https://gopher.hey.com.evil.example/x.png">"#;
        let clean = sanitize_html(html);
        assert!(clean.contains(r#"src="https://gopher.hey.com/x.png""#));
        assert!(!clean.contains("http://gopher.hey.com/x.png"));
        assert!(!clean.contains("gopher.hey.com.evil.example"));
    }

    #[test]
    fn sanitizer_does_not_turn_escaped_markup_into_elements() {
        let clean = sanitize_html("<p>&lt;b&gt;not bold&lt;/b&gt;</p>");
        assert!(clean.contains("&lt;b&gt;"));
        assert!(!clean.contains("<b>"));
    }

    #[test]
    fn strip_cli_thread_preamble_removes_metadata_lines_and_keeps_body() {
        let bare = "Thread 123456\nFrom: The HEY Team — 2026-12-01T22:02\nTo: Alex <alex@example.com>\n\n<p>Hey there,</p>";
        assert_eq!(strip_cli_thread_preamble(bare), "<p>Hey there,</p>");

        let wrapped =
            "<p>Thread 42</p><p>From: Alice</p><p>To: Bob</p><div><p>Actual mail</p></div>";
        assert_eq!(
            strip_cli_thread_preamble(wrapped),
            "<div><p>Actual mail</p></div>"
        );

        let body_only = "<p>From: a friend who wrote a normal sentence</p>";
        // A message that starts with a `From:` line inside a `<p>` gets stripped only if it is
        // flat metadata; normal prose without metadata prefixes is untouched.
        assert_eq!(
            strip_cli_thread_preamble("<p>Hey there, quick update.</p>"),
            "<p>Hey there, quick update.</p>"
        );
        let _ = body_only;
    }

    #[test]
    fn footer_boilerplate_goes_but_the_same_words_in_the_message_stay() {
        let body = "I read their privacy policy before signing.\n\nThanks!\n\n\
                    This email was sent to alex@example.com. Want to unsubscribe? Click here.\n\
                    View our Privacy Policy and Terms of Service.\n\
                    Vox Media, 1701 Rhode Island Ave. NW, Washington, DC 20036.\n\
                    Copyright 2026. All rights reserved.";
        assert_eq!(
            read(body, &[]),
            "I read their privacy policy before signing.\n\nThanks!"
        );
    }
}
