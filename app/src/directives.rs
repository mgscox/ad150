//! uBlock's lists wrap some rules in `!#if … !#endif`, for particular browsers or
//! abilities. The engine takes those lines for comments and would apply them all.

/// What is true of us, in uBlock's terms. Anything not listed is false.
const TRUE: [&str; 3] = ["ext_ublock", "env_chromium", "cap_user_stylesheet"];

/// Handles `!`, `&&`, `||` and parentheses. `&&` binds tighter.
fn holds(expression: &str) -> bool {
    fn any(text: &mut &str) -> bool {
        let mut value = all(text);
        while let Some(rest) = text.trim_start().strip_prefix("||") {
            *text = rest;
            value |= all(text);
        }
        value
    }
    fn all(text: &mut &str) -> bool {
        let mut value = one(text);
        while let Some(rest) = text.trim_start().strip_prefix("&&") {
            *text = rest;
            value &= one(text);
        }
        value
    }
    fn one(text: &mut &str) -> bool {
        *text = text.trim_start();
        if let Some(rest) = text.strip_prefix('!') {
            *text = rest;
            return !one(text);
        }
        if let Some(rest) = text.strip_prefix('(') {
            *text = rest;
            let value = any(text);
            *text = text.trim_start();
            *text = text.strip_prefix(')').unwrap_or(text);
            return value;
        }
        let end = text.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(text.len());
        let (name, rest) = text.split_at(end);
        *text = rest;
        TRUE.contains(&name)
    }
    any(&mut &expression[..])
}

/// The list without the rules meant for others.
pub fn applicable(list: &str) -> String {
    let mut kept = String::with_capacity(list.len());
    // One entry per open `!#if`: whether its current branch applies.
    let mut open: Vec<bool> = Vec::new();
    for line in list.lines() {
        if let Some(expression) = line.strip_prefix("!#if ") {
            open.push(holds(expression));
        } else if line.starts_with("!#else") {
            if let Some(branch) = open.last_mut() {
                *branch = !*branch;
            }
        } else if line.starts_with("!#endif") {
            open.pop();
        } else if open.iter().all(|applies| *applies) {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_conditions() {
        for (expression, expected) in [
            ("env_chromium", true),
            ("env_firefox", false),
            ("!env_firefox", true),
            ("env_firefox || env_chromium", true),
            ("env_chromium && !cap_html_filtering", true),
            ("env_chromium && (env_mobile || ext_ubol)", false),
            ("env_chromium || env_mobile && env_safari", true),
        ] {
            assert_eq!(holds(expression), expected, "{expression}");
        }
    }

    #[test]
    fn keeps_the_branches_that_apply() {
        let list = "a\n!#if env_firefox\nb\n!#if env_chromium\nc\n!#endif\n!#else\nd\n!#endif\ne\n";
        assert_eq!(applicable(list), "a\nd\ne\n");
    }
}
