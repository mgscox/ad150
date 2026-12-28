//! Finds where a script can go in a page so that it runs before any other.

/// Where the script goes, going by the start of a page.
#[derive(Debug, PartialEq)]
pub enum Place {
    At(usize),
    /// It takes more of the page to tell. If there is no more, here, or nowhere.
    Unsure(Option<usize>),
    Nowhere,
}

/// First thing in the head, but after what says how the page is encoded, if the head opens with
/// that: browsers only look for it near the start. A page need not write out its head.
/// Never before the doctype, without which browsers lay a page out as in the 1990s.
pub fn place(page: &[u8]) -> Place {
    // Nothing here is in UTF-16, whatever the headers say.
    if matches!(page.first(), Some(0xFE | 0xFF)) || page.contains(&0) {
        return Place::Nowhere;
    }
    const BYTE_ORDER_MARK: &[u8] = b"\xEF\xBB\xBF";
    if page.len() < 3 && BYTE_ORDER_MARK.starts_with(page) {
        return Place::Unsure(None);
    }
    let mut at = if page.starts_with(BYTE_ORDER_MARK) { 3 } else { 0 };
    let mut head = None;
    loop {
        at += page[at..].iter().take_while(|byte| byte.is_ascii_whitespace()).count();
        match token(&page[at..]) {
            None => return Place::Unsure(head),
            Some(Token::Skipped(length)) => at += length,
            Some(Token::Start { name, length, .. }) if name == "html" && head.is_none() => at += length,
            Some(Token::Start { name, length, .. }) if name == "head" && head.is_none() => {
                at += length;
                head = Some(at);
            }
            Some(Token::Start { name, attributes, length }) if name == "meta" => {
                let value = |wanted: &str| {
                    let found = attributes.iter().find(|(name, _)| name == wanted);
                    found.map(|(_, value)| value.to_ascii_lowercase())
                };
                let says = value("http-equiv").unwrap_or_default();
                let encoding = value("charset").is_some()
                    || says == "content-type" && value("content").is_some_and(|it| it.contains("charset"));
                if encoding {
                    return Place::At(at + length);
                }
                let head = *head.get_or_insert(at);
                // This could forbid the script if it came first.
                if says == "content-security-policy" {
                    return Place::At(head);
                }
                at += length;
            }
            Some(_) => return Place::At(head.unwrap_or(at)),
        }
    }
}

enum Token {
    /// A comment, a doctype, or something that browsers take for a comment.
    Skipped(usize),
    Start {
        name: String,
        attributes: Vec<(String, String)>,
        length: usize,
    },
    /// Text or an end tag.
    Other,
}

/// What `page` begins with, or None if that is not all there yet.
fn token(page: &[u8]) -> Option<Token> {
    let ends = |mark: &[u8], from: usize| {
        let found = page.get(from..)?.windows(mark.len()).position(|part| part == mark)?;
        Some(from + found + mark.len())
    };
    if *page.first()? != b'<' {
        return Some(Token::Other);
    }
    match *page.get(1)? {
        b'!' if page.len() < 4 && b"<!--".starts_with(page) => None,
        // `<!-->` is a whole comment.
        b'!' if page.starts_with(b"<!--") => {
            let end = [ends(b"-->", 2), ends(b"--!>", 4)].into_iter().flatten().min()?;
            Some(Token::Skipped(end))
        }
        b'!' | b'?' => Some(Token::Skipped(ends(b">", 2)?)),
        byte if byte.is_ascii_alphabetic() => start_tag(page),
        _ => Some(Token::Other),
    }
}

fn start_tag(page: &[u8]) -> Option<Token> {
    let text = |from: usize, to: usize| String::from_utf8_lossy(&page[from..to]).into_owned();
    // The first place from `from` on with one of `marks`, or white space if that counts.
    let until = |from: usize, marks: &[u8], space: bool| {
        let stops = |byte: &u8| marks.contains(byte) || space && byte.is_ascii_whitespace();
        Some(from + page.get(from..)?.iter().position(stops)?)
    };
    let past_space =
        |from: usize| Some(from + page.get(from..)?.iter().position(|byte| !byte.is_ascii_whitespace())?);

    let mut at = until(1, b"/>", true)?;
    let name = text(1, at).to_ascii_lowercase();
    let mut attributes = Vec::new();
    loop {
        at = past_space(at)?;
        match page[at] {
            b'>' => return Some(Token::Start { name, attributes, length: at + 1 }),
            b'/' => {
                at += 1;
                continue;
            }
            _ => {}
        }
        // An equals sign at the start belongs to the name.
        let end = until(at + 1, b"/>=", true)?;
        let attribute = text(at, end).to_ascii_lowercase();
        at = past_space(end)?;
        let mut value = String::new();
        if page[at] == b'=' {
            at = past_space(at + 1)?;
            let (from, end) = match page[at] {
                quote @ (b'"' | b'\'') => (at + 1, until(at + 1, &[quote], false)?),
                _ => (at, until(at, b">", true)?),
            };
            value = text(from, end);
            at = if from > at { end + 1 } else { end };
        }
        attributes.push((attribute, value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks the place.
    #[track_caller]
    fn goes(marked: &str) {
        let at = marked.find('|').unwrap();
        let page = marked.replacen('|', "", 1);
        assert_eq!(place(page.as_bytes()), Place::At(at), "{page}");
        // However little of it there is, the answer is that or not yet.
        for length in 0..page.len() {
            let early = place(&page.as_bytes()[..length]);
            assert!(
                early == Place::At(at) || matches!(early, Place::Unsure(_)),
                "{early:?} for {}",
                &page[..length]
            );
        }
    }

    #[test]
    fn first_in_the_head() {
        goes("<!doctype html><html><head>|<title>x</title></head>");
        goes("<!DOCTYPE html>\n<HTML Lang=en>\n<HeAd data-x='a>b' y=\"</head>\">|<script>1</script>");
        goes("<!-- <head> --><!doctype html><!-->\n<html manifest = x ><!-- a --!><head/>|\n<link>");
        goes("\u{feff}<!doctype html><head>|<title>");
        goes("<?xml version=\"1.0\"?><!DOCTYPE html PUBLIC \"-//W3C\" \"http://x\"><head>|</head>");
        goes("<!doctype html><head>|</head>");
    }

    #[test]
    fn after_what_says_the_encoding_but_not_after_a_policy() {
        goes("<!doctype html><head><meta charset=utf-8>|<title>");
        goes("<!doctype html><head>\n<!-- x --><META NAME=a content=b>\n<meta CharSet='UTF-8' />|<title>");
        goes("<head><meta http-equiv=Content-Type content='text/html; charset=utf-8'>|<title>");
        goes("<!doctype html><meta charset=utf-8>|<title>");
        goes("<head>|<meta name=a content=b><title>x</title><meta charset=utf-8>");
        goes(
            "<head>|<meta http-equiv=Content-Security-Policy content=\"script-src 'none'\"><meta charset=a>",
        );
    }

    #[test]
    fn without_a_head() {
        goes("<!doctype html>|<p>hello");
        goes("<!doctype html><html>\n|<body>hello");
        goes("|hello");
        goes("<!doctype html>|<header>not a head</header>");
        goes("<!doctype html>|<meta name=viewport content=x><p>");
        goes("<!doctype html>|</html>");
        goes("|< b");
    }

    #[test]
    fn waits_for_more_and_knows_when_to_give_up() {
        for page in ["", " \n", "<", "<!", "<!-", "<!-- <head>", "<!doctype html", "<html", "<head a='>'"] {
            assert_eq!(place(page.as_bytes()), Place::Unsure(None), "{page}");
        }
        assert_eq!(place(b"<head>"), Place::Unsure(Some(6)));
        assert_eq!(place(b"<head><meta name=a>"), Place::Unsure(Some(6)));
        assert_eq!(place(b"\xFF\xFE<\0h\0"), Place::Nowhere);
        assert_eq!(place(b"<\0h\0e\0a\0d\0>\0"), Place::Nowhere);
    }
}
