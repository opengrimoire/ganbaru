//! The values of the user's own configuration and environment that replace
//! repository settings for HTTP connections.
//!
//! Git applies the `http.<url>.<name>` entry whose URL matches best, and a
//! plain `http.<name>` entry only when no URL entry matches. An override
//! therefore keeps the exact key of the setting it replaces, and takes the
//! user's value that Git would use for the same URL.

use super::{GitConfigEntry, GitInheritedEnvironment};

/// The user's `http` configuration and proxy environment of one run.
pub(super) struct UserConnection<'a> {
    pub entries: &'a [GitConfigEntry],
    pub inherited: &'a GitInheritedEnvironment,
}

impl<'a> UserConnection<'a> {
    /// The user's value of the setting that `key` names, where the inner
    /// `None` is a key written without `=`.
    pub fn value(&self, key: &str) -> Option<Option<&'a str>> {
        let (url, name) = http_key(key)?;
        self.value_for(url, &name)
    }

    /// Every user value of the multi-valued setting that `key` names, in
    /// order.
    pub fn values(&self, key: &str) -> Vec<&'a str> {
        let Some((url, name)) = http_key(key) else {
            return Vec::new();
        };
        self.matching(url, &name)
            .filter_map(|(_, value)| value)
            .collect()
    }

    /// The proxy that replaces a repository `http.proxy`,
    /// `http.<url>.proxy`, or `remote.<name>.proxy`. An empty proxy would
    /// also turn off the one of the environment, so that one is used first.
    pub fn proxy(&self, key: &str) -> String {
        let url = match http_key(key) {
            Some((url, _)) => url,
            None => remote_name(key).and_then(|remote| self.remote_url(remote)),
        };
        if let Some(value) = self.value_for(url, "proxy").flatten() {
            return value.to_string();
        }
        let scheme_proxy = if self.connects_without_tls(url) {
            &self.inherited.http_proxy
        } else {
            &self.inherited.https_proxy
        };
        scheme_proxy
            .as_ref()
            .or(self.inherited.all_proxy.as_ref())
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    fn value_for(&self, url: Option<&str>, name: &str) -> Option<Option<&'a str>> {
        self.matching(url, name)
            .max_by_key(|(specificity, _)| *specificity)
            .map(|(_, value)| value)
    }

    /// The user's entries for the setting `name` that apply to `url`, with
    /// how well each one matches.
    fn matching<'b>(
        &self,
        url: Option<&'b str>,
        name: &'b str,
    ) -> impl Iterator<Item = (usize, Option<&'a str>)> + use<'a, 'b> {
        self.entries
            .iter()
            .filter(|entry| !entry.scope.is_repository())
            .filter_map(move |entry| {
                let (pattern, entry_name) = http_key(&entry.key)?;
                if entry_name != name {
                    return None;
                }
                let specificity = match (pattern, url) {
                    (None, _) => 0,
                    (Some(pattern), Some(url)) => url_match(pattern, url)?,
                    (Some(_), None) => return None,
                };
                Some((specificity, entry.value.as_deref()))
            })
    }

    fn remote_url(&self, remote: &str) -> Option<&'a str> {
        self.entries
            .iter()
            .filter(|entry| remote_url_name(&entry.key) == Some(remote))
            .find_map(|entry| entry.value.as_deref())
    }

    /// Whether a proxy setting for `url` serves plain HTTP. A setting for
    /// every URL follows the configured remotes.
    fn connects_without_tls(&self, url: Option<&str>) -> bool {
        if let Some(url) = url {
            return has_scheme(url, "http");
        }
        let mut remotes = self
            .entries
            .iter()
            .filter(|entry| remote_url_name(&entry.key).is_some())
            .filter_map(|entry| entry.value.as_deref())
            .filter(|url| has_scheme(url, "http") || has_scheme(url, "https"))
            .peekable();
        remotes.peek().is_some() && remotes.all(|url| has_scheme(url, "http"))
    }
}

/// Splits `http.<name>` and `http.<url>.<name>` into the URL and the
/// lowercase name.
fn http_key(key: &str) -> Option<(Option<&str>, String)> {
    let (section, rest) = key.split_once('.')?;
    if !section.eq_ignore_ascii_case("http") {
        return None;
    }
    let (url, name) = match rest.rsplit_once('.') {
        Some((url, name)) => (Some(url), name),
        None => (None, rest),
    };
    Some((url, name.to_ascii_lowercase()))
}

/// The remote of a `remote.<name>.<variable>` key.
fn remote_name(key: &str) -> Option<&str> {
    let (section, rest) = key.split_once('.')?;
    let (name, _) = rest.rsplit_once('.')?;
    section.eq_ignore_ascii_case("remote").then_some(name)
}

/// The remote whose URL `key` sets.
fn remote_url_name(key: &str) -> Option<&str> {
    let (_, variable) = key.rsplit_once('.')?;
    variable
        .eq_ignore_ascii_case("url")
        .then(|| remote_name(key))
        .flatten()
}

fn has_scheme(url: &str, scheme: &str) -> bool {
    url.split_once("://")
        .is_some_and(|(candidate, _)| candidate.eq_ignore_ascii_case(scheme))
}

/// How much of `url` the configured `pattern` covers, or `None` when it names
/// another scheme, host, or path.
fn url_match(pattern: &str, url: &str) -> Option<usize> {
    let pattern = comparable_url(pattern);
    let url = comparable_url(url);
    let rest = url.strip_prefix(pattern.as_str())?;
    (rest.is_empty() || rest.starts_with('/')).then_some(pattern.len())
}

/// `url` with a lowercase scheme and host, and without user information or a
/// final slash.
fn comparable_url(url: &str) -> String {
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    format!(
        "{}://{}{}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase(),
        path.trim_end_matches('/')
    )
}
