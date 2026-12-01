//! Name templates such as `{date}_{n:03}_{name}.{ext}`.

use chrono::{DateTime, Local};
use thiserror::Error;

#[derive(Debug, Error, PartialEq)]
pub enum TemplateError {
    #[error("unclosed '{{' in template")]
    Unclosed,
    #[error("unknown placeholder {{{0}}} (use name, ext, n, date, mtime, parent, orig)")]
    Unknown(String),
    #[error("invalid counter format {{{0}}} (examples: {{n}}, {{n:03}})")]
    BadCounter(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Text(String),
    Name,
    Ext,
    Orig,
    Parent,
    /// zero-padded width
    Counter(usize),
    Date(String),
    Mtime(String),
}

/// Values available to a template for one file.
#[derive(Debug, Clone)]
pub struct Context<'a> {
    /// Stem after regex and case rules.
    pub name: &'a str,
    pub ext: &'a str,
    /// Original stem.
    pub orig: &'a str,
    pub parent: &'a str,
    pub n: u64,
    pub now: DateTime<Local>,
    pub mtime: Option<DateTime<Local>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Template(Vec<Token>);

const DEFAULT_DATE: &str = "%Y-%m-%d";

impl Template {
    pub fn parse(s: &str) -> Result<Self, TemplateError> {
        let mut tokens = Vec::new();
        let mut text = String::new();
        let mut rest = s;
        while let Some(start) = rest.find(['{', '}']) {
            let (before, after) = rest.split_at(start);
            text.push_str(before);
            // `{{` and `}}` are literal braces.
            if after.starts_with("{{") || after.starts_with("}}") {
                text.push(after.chars().next().unwrap());
                rest = &after[2..];
                continue;
            }
            if let Some(stripped) = after.strip_prefix('}') {
                text.push('}');
                rest = stripped;
                continue;
            }
            let end = after.find('}').ok_or(TemplateError::Unclosed)?;
            let inner = &after[1..end];
            if !text.is_empty() {
                tokens.push(Token::Text(std::mem::take(&mut text)));
            }
            tokens.push(parse_placeholder(inner)?);
            rest = &after[end + 1..];
        }
        text.push_str(rest);
        if !text.is_empty() {
            tokens.push(Token::Text(text));
        }
        Ok(Template(tokens))
    }

    pub fn uses_counter(&self) -> bool {
        self.0.iter().any(|t| matches!(t, Token::Counter(_)))
    }

    pub fn render(&self, ctx: &Context) -> String {
        let mut out = String::new();
        for t in &self.0 {
            match t {
                Token::Text(s) => out.push_str(s),
                Token::Name => out.push_str(ctx.name),
                Token::Ext => out.push_str(ctx.ext),
                Token::Orig => out.push_str(ctx.orig),
                Token::Parent => out.push_str(ctx.parent),
                Token::Counter(width) => out.push_str(&format!("{:0width$}", ctx.n)),
                Token::Date(fmt) => out.push_str(&ctx.now.format(fmt).to_string()),
                Token::Mtime(fmt) => {
                    let t = ctx.mtime.unwrap_or(ctx.now);
                    out.push_str(&t.format(fmt).to_string())
                }
            }
        }
        out
    }
}

fn parse_placeholder(inner: &str) -> Result<Token, TemplateError> {
    let (key, arg) = match inner.split_once(':') {
        Some((k, a)) => (k.trim(), Some(a)),
        None => (inner.trim(), None),
    };
    Ok(match (key, arg) {
        ("name", None) => Token::Name,
        ("ext", None) => Token::Ext,
        ("orig", None) => Token::Orig,
        ("parent", None) => Token::Parent,
        ("n", None) => Token::Counter(1),
        ("n", Some(w)) => {
            let w = w.trim();
            if !w.chars().all(|c| c.is_ascii_digit()) || w.is_empty() {
                return Err(TemplateError::BadCounter(inner.to_string()));
            }
            Token::Counter(
                w.parse()
                    .map_err(|_| TemplateError::BadCounter(inner.to_string()))?,
            )
        }
        ("date", f) => Token::Date(f.unwrap_or(DEFAULT_DATE).to_string()),
        ("mtime", f) => Token::Mtime(f.unwrap_or(DEFAULT_DATE).to_string()),
        _ => return Err(TemplateError::Unknown(inner.to_string())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn ctx(n: u64) -> Context<'static> {
        Context {
            name: "beach",
            ext: "jpg",
            orig: "IMG_0042",
            parent: "summer",
            n,
            now: Local.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap(),
            mtime: Some(Local.with_ymd_and_hms(2024, 7, 14, 18, 30, 0).unwrap()),
        }
    }

    #[test]
    fn renders_placeholders() {
        let t = Template::parse("{mtime}_{n:03}_{name}.{ext}").unwrap();
        assert_eq!(t.render(&ctx(7)), "2024-07-14_007_beach.jpg");
        let t = Template::parse("{parent}-{orig}-{date:%Y%m%d}-{n}").unwrap();
        assert_eq!(t.render(&ctx(12)), "summer-IMG_0042-20261201-12");
        assert!(t.uses_counter());
    }

    #[test]
    fn literal_braces_and_text() {
        let t = Template::parse("{{x}} {name}").unwrap();
        assert_eq!(t.render(&ctx(1)), "{x} beach");
        assert!(!Template::parse("plain").unwrap().uses_counter());
    }

    #[test]
    fn errors() {
        assert_eq!(Template::parse("{name"), Err(TemplateError::Unclosed));
        assert_eq!(
            Template::parse("{nope}"),
            Err(TemplateError::Unknown("nope".into()))
        );
        assert_eq!(
            Template::parse("{n:abc}"),
            Err(TemplateError::BadCounter("n:abc".into()))
        );
    }
}
