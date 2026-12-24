//! Reads requests, one JSON object a line, and says whether the filters block each:
//!   decide [--filter-list | --trusted-list | --hosts-list FILE]... < requests
//! Each has `method`, `url` and `headers`, and `alias` if the host is another name.
use ad150::filter::{Filters, List, ListKind};
use hyper::{
    HeaderMap,
    header::{HeaderName, HeaderValue},
};
use serde_json::Value;
use std::io::{BufRead, stdin};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let lists = args.as_chunks::<2>().0.iter().map(|pair| {
        let kind = match pair[0].as_str() {
            "--trusted-list" => ListKind::Trusted,
            "--hosts-list" => ListKind::Hosts,
            _ => ListKind::Ordinary,
        };
        Ok(List { text: std::fs::read_to_string(&pair[1])?, kind })
    });
    let filters = Filters::new(lists.collect::<std::io::Result<Vec<_>>>()?);
    for line in stdin().lock().lines() {
        let request: Value = serde_json::from_str(&line?)?;
        let mut headers = HeaderMap::new();
        for (name, value) in request["headers"].as_object().into_iter().flatten() {
            headers.insert(HeaderName::try_from(name)?, HeaderValue::from_str(value.as_str().unwrap_or(""))?);
        }
        let text = |name: &str| request[name].as_str().unwrap_or("");
        println!("{}", filters.blocks(text("method"), text("url"), &headers, request["alias"].as_str()));
    }
    Ok(())
}
