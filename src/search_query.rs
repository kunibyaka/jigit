//! Parsing and matching of lightweight search qualifiers.
//!
//! Supported qualifiers: `is:pr`, `is:issue`, `author:<user>`, `repo:<owner/repo>`.
//! They are stripped before calling forge search APIs and applied locally to
//! normalized [`GlobalSearchHit`] values, so every forge behaves consistently.

use crate::model::GlobalSearchHit;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedSearch {
    /// Free-text query without qualifiers.
    pub text: String,
    pub is_pull: bool,
    pub is_issue: bool,
    pub author: Option<String>,
    pub repo: Option<String>,
}

pub fn parse(raw: &str) -> ParsedSearch {
    let mut parsed = ParsedSearch::default();
    let mut words = Vec::new();
    for token in raw.split_whitespace() {
        let lower = token.to_ascii_lowercase();
        if lower == "is:pr" {
            parsed.is_pull = true;
        } else if lower == "is:issue" {
            parsed.is_issue = true;
        } else if let Some(value) = token.strip_prefix("author:").or_else(|| {
            token
                .to_ascii_lowercase()
                .starts_with("author:")
                .then(|| &token[7..])
        }) {
            let value = value.trim_start_matches('@').trim();
            if !value.is_empty() {
                parsed.author = Some(value.to_owned());
            }
        } else if let Some(value) = token.strip_prefix("repo:").or_else(|| {
            token
                .to_ascii_lowercase()
                .starts_with("repo:")
                .then(|| &token[5..])
        }) {
            let value = value.trim().trim_end_matches(".git").trim_matches('/');
            if !value.is_empty() {
                parsed.repo = Some(value.to_owned());
            }
        } else {
            words.push(token);
        }
    }
    if parsed.repo.is_none() && parsed.author.is_none() && words.len() == 1 {
        let candidate = words[0].trim_end_matches(".git");
        if looks_like_bare_repo(candidate) {
            parsed.repo = Some(candidate.to_owned());
            words.clear();
        }
    }
    parsed.text = words.join(" ");
    parsed
}

fn looks_like_bare_repo(token: &str) -> bool {
    let Some((owner, repo)) = token.split_once('/') else {
        return false;
    };
    if owner.is_empty() || repo.is_empty() || repo.contains('/') {
        return false;
    }
    let valid = |value: &str| {
        !value.starts_with('.')
            && value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    };
    valid(owner) && valid(repo)
}

pub fn matches(hit: &GlobalSearchHit, parsed: &ParsedSearch) -> bool {
    if parsed.is_pull && hit.kind != "pull" {
        return false;
    }
    if parsed.is_issue && hit.kind != "issue" {
        return false;
    }
    if let Some(repo) = &parsed.repo
        && (hit.kind == "user" || !hit.repo_full_name.eq_ignore_ascii_case(repo))
    {
        return false;
    }
    if let Some(author) = &parsed.author {
        let matches_author = if hit.kind == "user" {
            hit.author.eq_ignore_ascii_case(author) || hit.title.eq_ignore_ascii_case(author)
        } else {
            !hit.author.is_empty() && hit.author.eq_ignore_ascii_case(author)
        };
        if !matches_author {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(kind: &str, author: &str, repo: &str) -> GlobalSearchHit {
        GlobalSearchHit {
            account_id: "github:me".into(),
            kind: kind.into(),
            title: "Title".into(),
            subtitle: String::new(),
            html_url: "https://example.test".into(),
            author: author.into(),
            repo_full_name: repo.into(),
        }
    }

    #[test]
    fn parses_qualifiers_and_free_text() {
        let parsed = parse("is:pr author:alice repo:acme/demo fix crash");
        assert_eq!(parsed.text, "fix crash");
        assert!(parsed.is_pull);
        assert!(!parsed.is_issue);
        assert_eq!(parsed.author.as_deref(), Some("alice"));
        assert_eq!(parsed.repo.as_deref(), Some("acme/demo"));

        let parsed = parse("IS:ISSUE @?");
        assert!(parsed.is_issue);
        assert_eq!(parsed.text, "@?");
    }

    #[test]
    fn parses_bare_owner_repo_shorthand() {
        let parsed = parse("acme/relay");
        assert_eq!(parsed.repo.as_deref(), Some("acme/relay"));
        assert!(parsed.text.is_empty());
        let parsed = parse("acme/relay.git");
        assert_eq!(parsed.repo.as_deref(), Some("acme/relay"));
        let parsed = parse("src/main.rs");
        assert_eq!(parsed.repo, None);
        assert_eq!(parsed.text, "src/main.rs");
        let parsed = parse("acme/relay is:pr");
        assert_eq!(parsed.repo.as_deref(), Some("acme/relay"));
        assert!(parsed.is_pull);
    }

    #[test]
    fn matches_kind_author_and_repo() {
        let parsed = parse("is:pr author:alice repo:acme/demo");
        assert!(matches(&hit("pull", "alice", "acme/demo"), &parsed));
        assert!(!matches(&hit("issue", "alice", "acme/demo"), &parsed));
        assert!(!matches(&hit("pull", "bob", "acme/demo"), &parsed));
        assert!(!matches(&hit("pull", "alice", "acme/other"), &parsed));
        assert!(!matches(&hit("user", "alice", ""), &parsed));

        let parsed = parse("author:alice");
        assert!(matches(&hit("user", "alice", ""), &parsed));
        assert!(matches(&hit("code", "alice", "acme/demo"), &parsed));
        assert!(matches(&hit("issue", "alice", "acme/demo"), &parsed));
    }
}
