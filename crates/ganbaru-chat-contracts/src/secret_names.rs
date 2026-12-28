//! Classification of environment variable names that usually hold secrets.
//!
//! The secret-like classifier only drives warnings and display masking. Plaintext values stay valid because
//! name matching cannot tell a credential from an ordinary setting with a similar name.
//!
//! The names live in `apps/client/src/lib/chat/secret-names.json`, which the frontend's
//! `chat/provider-setup.ts` reads too.

use serde::Deserialize;
use std::sync::LazyLock;

const TABLE_JSON: &str = include_str!("../../../apps/client/src/lib/chat/secret-names.json");

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SecretNameTable {
    /// Name segments that mark a variable as secret-like when they appear as a whole segment.
    ///
    /// Plural forms such as `TOKENS` are left out so limits like `MAX_THINKING_TOKENS` stay ordinary.
    secret_segments: Vec<String>,
    /// Variables that carry a vendor account's sign-in token rather than an API key.
    ///
    /// Vendors do not let other programs collect or store these tokens, so Ganbaru accepts them only
    /// as inherited entries that name the person's own environment.
    vendor_sign_in_token_variables: Vec<String>,
}

static TABLE: LazyLock<SecretNameTable> = LazyLock::new(|| {
    serde_json::from_str(TABLE_JSON).expect("the embedded secret name table is valid")
});

/// Whether a variable carries a vendor account's sign-in token.
///
/// The comparison ignores case because Windows resolves variable names that way.
pub fn is_vendor_sign_in_token_variable(name: &str) -> bool {
    TABLE
        .vendor_sign_in_token_variables
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether an environment variable name looks like it holds a secret.
///
/// Names are split on underscores and compared per segment without regard to case.
pub fn is_secret_like_environment_name(name: &str) -> bool {
    name.split('_').any(|segment| {
        TABLE
            .secret_segments
            .iter()
            .any(|known| segment.eq_ignore_ascii_case(known))
    })
}

#[cfg(test)]
mod tests {
    use super::{is_secret_like_environment_name, is_vendor_sign_in_token_variable};

    #[test]
    fn sign_in_tokens_are_told_apart_from_api_keys() {
        assert!(is_vendor_sign_in_token_variable("CLAUDE_CODE_OAUTH_TOKEN"));
        assert!(is_vendor_sign_in_token_variable("GROK_AUTH"));
        assert!(is_vendor_sign_in_token_variable("claude_code_oauth_token"));
        for name in ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "API_TOKEN", ""] {
            assert!(!is_vendor_sign_in_token_variable(name), "{name}");
        }
    }

    #[test]
    fn credential_names_are_secret_like() {
        for name in [
            "OPENAI_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "OPENCODE_SERVER_PASSWORD",
            "GITHUB_PAT",
            "client_secret",
            "AWS_SECRET_ACCESS_KEY",
            "DEEPSEEK_APIKEY",
        ] {
            assert!(is_secret_like_environment_name(name), "{name}");
        }
    }

    #[test]
    fn ordinary_settings_with_similar_names_are_not_secret_like() {
        for name in [
            "MAX_THINKING_TOKENS",
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
            "MCP_TIMEOUT",
            "KEYBOARD_LAYOUT",
            "AUTHOR_NAME",
            "PATH",
            "NODE_OPTIONS",
            "",
        ] {
            assert!(!is_secret_like_environment_name(name), "{name}");
        }
    }
}
