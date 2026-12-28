//! Makes room for one inline script in a page's Content Security Policy.
//!
//! Naming a script in a policy makes browsers ignore `'unsafe-inline'` beside it. So a policy that
//! lets inline scripts in already must be left as it is, or the site's own would stop working.

use hyper::{HeaderMap, header::HeaderValue};

const HEADERS: [&str; 2] = ["content-security-policy", "content-security-policy-report-only"];

/// How a script gets past a page's policies.
#[derive(Debug, PartialEq, Default)]
pub struct Pass {
    /// What the script has to carry.
    pub nonce: Option<String>,
    /// The headers that have to change, with all their new values.
    pub changed: Vec<(&'static str, Vec<HeaderValue>)>,
}

/// `hash` is that of the script, as `'sha256-…'`. None if there is no way in.
pub fn pass(headers: &HeaderMap, hash: &str) -> Option<Pass> {
    let mut read = Vec::new();
    for name in HEADERS {
        let values: Option<Vec<&str>> =
            headers.get_all(name).iter().map(|value| value.to_str().ok()).collect();
        read.push((name, values?));
    }
    if policies(&read[0].1).any(forbids_scripts) {
        return None;
    }
    // A script can carry only one, so other policies may still need the hash.
    let nonce = read.iter().flat_map(|(_, values)| policies(values)).find_map(|policy| {
        let (_, sources) = governing(policy)?;
        sources.iter().find_map(|source| nonce(source)).map(str::to_owned)
    });
    let mut changed = Vec::new();
    for (name, values) in read {
        let admit = |policy: &str| admitting(policy, nonce.as_deref(), hash);
        if policies(&values).any(|policy| admit(policy).is_some()) {
            let value = |value: &&str| {
                let policies =
                    value.split(',').map(|policy| admit(policy).unwrap_or_else(|| policy.to_owned()));
                HeaderValue::try_from(policies.collect::<Vec<_>>().join(",")).ok()
            };
            changed.push((name, values.iter().map(value).collect::<Option<_>>()?));
        }
    }
    Some(Pass { nonce, changed })
}

fn policies<'a>(values: &'a [&'a str]) -> impl Iterator<Item = &'a str> {
    values.iter().flat_map(|value| value.split(','))
}

/// The directive called `wanted`: where it is in the policy, and what it says. Only the first counts.
fn directive<'a>(policy: &'a str, wanted: &str) -> Option<(usize, Vec<&'a str>)> {
    policy.split(';').enumerate().find_map(|(index, directive)| {
        let mut words = directive.split_ascii_whitespace();
        words.next()?.eq_ignore_ascii_case(wanted).then(|| (index, words.collect()))
    })
}

fn forbids_scripts(policy: &str) -> bool {
    directive(policy, "sandbox")
        .is_some_and(|(_, allowed)| !allowed.iter().any(|word| word.eq_ignore_ascii_case("allow-scripts")))
}

/// What decides about a `<script>`: the directive's place, or None for `default-src`, which decides
/// about more than scripts, and the sources it allows.
fn governing(policy: &str) -> Option<(Option<usize>, Vec<&str>)> {
    ["script-src-elem", "script-src"]
        .into_iter()
        .find_map(|name| directive(policy, name))
        .map(|(index, sources)| (Some(index), sources))
        .or_else(|| directive(policy, "default-src").map(|(_, sources)| (None, sources)))
}

fn starts_with(source: &str, start: &str) -> bool {
    source.get(..start.len()).is_some_and(|found| found.eq_ignore_ascii_case(start))
}

/// Only what browsers accept as one, which is also safe to write into the page.
fn nonce(source: &str) -> Option<&str> {
    let nonce = source.strip_suffix('\'').filter(|_| starts_with(source, "'nonce-"))?.get(7..)?;
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"+/-_=".contains(&byte);
    (!nonce.is_empty() && nonce.bytes().all(plain)).then_some(nonce)
}

fn lets_inline_in(sources: &[&str]) -> bool {
    let names_scripts = |source: &&str| {
        nonce(source).is_some()
            || ["'sha256-", "'sha384-", "'sha512-"].iter().any(|hash| starts_with(source, hash))
            || source.eq_ignore_ascii_case("'strict-dynamic'")
    };
    sources.iter().any(|source| source.eq_ignore_ascii_case("'unsafe-inline'"))
        && !sources.iter().any(names_scripts)
}

/// The policy with the hash added, or None if the script gets in without.
fn admitting(policy: &str, carried: Option<&str>, hash: &str) -> Option<String> {
    let (index, sources) = governing(policy)?;
    let known = carried.is_some() && sources.iter().any(|source| nonce(source) == carried);
    if known || lets_inline_in(&sources) {
        return None;
    }
    // 'none' only means something by itself.
    let sources = sources.into_iter().filter(|source| !source.eq_ignore_ascii_case("'none'"));
    let sources = sources.chain([hash]).collect::<Vec<_>>().join(" ");
    let mut directives: Vec<_> = policy.split(';').map(str::to_owned).collect();
    match index {
        Some(index) => {
            let name = directives[index].split_ascii_whitespace().next().unwrap_or_default().to_owned();
            directives[index] = format!(" {name} {sources}");
        }
        None => directives.push(format!(" script-src {sources}")),
    }
    Some(directives.join(";").trim_start().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "'sha256-abc='";

    fn headers(values: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in values {
            headers.append(*name, HeaderValue::from_static(value));
        }
        headers
    }

    /// The nonce to carry, and the policy afterwards.
    fn after(policy: &'static str) -> (Option<String>, String) {
        let pass = pass(&headers(&[(HEADERS[0], policy)]), HASH).unwrap();
        let new = pass.changed.first().map_or(policy, |(_, values)| values[0].to_str().unwrap()).to_owned();
        (pass.nonce, new)
    }

    #[track_caller]
    fn stays(policy: &'static str, nonce: Option<&str>) {
        assert_eq!(after(policy), (nonce.map(str::to_owned), policy.to_owned()));
    }

    #[track_caller]
    fn becomes(policy: &'static str, expected: &str) {
        assert_eq!(after(policy), (None, expected.to_owned()));
    }

    #[test]
    fn leaves_policies_alone_that_let_the_script_in() {
        assert_eq!(pass(&HeaderMap::new(), HASH), Some(Pass::default()));
        stays("img-src 'self'; frame-ancestors 'none'", None);
        stays("script-src 'self' 'unsafe-inline'", None);
        stays("default-src 'self' 'UNSAFE-INLINE'", None);
        stays("script-src 'none'; script-src-elem 'unsafe-inline'", None);
    }

    #[test]
    fn carries_the_sites_nonce() {
        stays("script-src 'nonce-r4nd+/=' 'strict-dynamic' 'unsafe-inline' https:", Some("r4nd+/="));
        stays("default-src 'self' 'NONCE-abc'", Some("abc"));
        // Not one, to browsers. It must not end up in the page either.
        stays("script-src 'nonce-\"><b>' 'unsafe-inline'", None);
    }

    #[test]
    fn adds_the_hash_where_inline_scripts_are_kept_out() {
        becomes("script-src 'self'", "script-src 'self' 'sha256-abc='");
        becomes(
            "img-src *; Script-Src https://a.test; base-uri 'self'",
            "img-src *; Script-Src https://a.test 'sha256-abc='; base-uri 'self'",
        );
        becomes("script-src 'none'", "script-src 'sha256-abc='");
        becomes("script-src", "script-src 'sha256-abc='");
        becomes(
            "script-src 'sha256-x=' 'unsafe-inline'",
            "script-src 'sha256-x=' 'unsafe-inline' 'sha256-abc='",
        );
        becomes(
            "script-src 'strict-dynamic' 'unsafe-inline'",
            "script-src 'strict-dynamic' 'unsafe-inline' 'sha256-abc='",
        );
        // Only the first of a kind counts, and the most exact one decides.
        becomes("script-src 'self'; script-src *", "script-src 'self' 'sha256-abc='; script-src *");
        becomes(
            "script-src 'unsafe-inline'; script-src-elem 'self'",
            "script-src 'unsafe-inline'; script-src-elem 'self' 'sha256-abc='",
        );
    }

    #[test]
    fn does_not_loosen_default_src_for_anything_else() {
        becomes("default-src 'self'", "default-src 'self'; script-src 'self' 'sha256-abc='");
        becomes("default-src 'none'; img-src *", "default-src 'none'; img-src *; script-src 'sha256-abc='");
    }

    #[test]
    fn satisfies_every_policy() {
        let given = headers(&[
            (HEADERS[0], "script-src 'nonce-one', script-src 'self'"),
            (HEADERS[0], "default-src 'unsafe-inline'"),
            (HEADERS[1], "script-src 'nonce-two'"),
        ]);
        let pass = pass(&given, HASH).unwrap();
        assert_eq!(pass.nonce.as_deref(), Some("one"));
        assert_eq!(
            pass.changed,
            [
                (
                    HEADERS[0],
                    vec![
                        HeaderValue::from_static("script-src 'nonce-one',script-src 'self' 'sha256-abc='"),
                        HeaderValue::from_static("default-src 'unsafe-inline'"),
                    ]
                ),
                (HEADERS[1], vec![HeaderValue::from_static("script-src 'nonce-two' 'sha256-abc='")]),
            ]
        );
    }

    #[test]
    fn stays_out_of_a_sandbox_without_scripts() {
        for (header, policy, expected) in [
            (HEADERS[0], "sandbox", false),
            (HEADERS[0], "sandbox allow-forms; script-src 'unsafe-inline'", false),
            (HEADERS[0], "sandbox allow-scripts", true),
            // Browsers ignore it there.
            (HEADERS[1], "sandbox", true),
        ] {
            assert_eq!(pass(&headers(&[(header, policy)]), HASH).is_some(), expected, "{header}: {policy}");
        }
        // One that cannot be read could say anything.
        let mut odd = HeaderMap::new();
        odd.insert(HEADERS[0], HeaderValue::from_bytes(b"script-src \xE9").unwrap());
        assert_eq!(pass(&odd, HASH), None);
    }
}
