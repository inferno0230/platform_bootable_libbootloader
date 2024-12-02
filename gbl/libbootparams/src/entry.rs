// Copyright 2024, The Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Entities to parse and iterate over both kernel command line and bootconfig.

use core::{fmt, str};
use liberror::{Error, Result};

/// A struct representing a key-value entry inside kernel command line or bootconfig.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    /// Boot parameters entry key.
    pub key: &'a str,
    /// Boot parameters entry value (may be not presented).
    pub value: Option<&'a str>,
}

impl<'a> TryFrom<&'a str> for Entry<'a> {
    type Error = liberror::Error;

    /// Parses a kernel command line or boot config line into a key-value pair.
    fn try_from(s: &'a str) -> Result<Self> {
        let (key, value) = match s.split_once('=') {
            Some((k, v)) => {
                let key = k.trim();
                // The value may be wrapped in quotes to
                // protect spaces, following kernel command line conventions:
                // https://www.kernel.org/doc/html/v4.14/admin-guide/kernel-parameters.html#the-kernel-s-command-line-parameters
                let value = unquote_and_trim(v);

                if key.is_empty() || value.is_empty() {
                    return Err(Error::InvalidInput);
                }

                (key, Some(value))
            }
            None => {
                let key = s.trim();

                if key.is_empty() {
                    return Err(Error::InvalidInput);
                }

                (key, None)
            }
        };

        Ok(Entry { key, value })
    }
}

impl<'a> fmt::Display for Entry<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.value {
            Some(value) => write!(f, "{}={}", self.key, value),
            None => write!(f, "{}", self.key),
        }
    }
}

fn unquote_and_trim(v: &str) -> &str {
    v.trim()
        .strip_prefix('"')
        .unwrap_or_else(|| v.trim())
        .strip_suffix('"')
        .unwrap_or_else(|| v.trim())
        .trim()
}

#[cfg(test)]
mod tests {
    use super::*;
    use liberror::Error;

    #[test]
    fn test_valid_key_value() {
        let entry = Entry::try_from("foo=bar").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: Some("bar") });
    }

    #[test]
    fn test_value_with_equals() {
        let entry = Entry::try_from("foo=bar=test").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: Some("bar=test") });
    }

    #[test]
    fn test_valid_key_value_with_spaces() {
        let entry = Entry::try_from("  foo  =  bar  ").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: Some("bar") });
    }

    #[test]
    fn test_key_with_no_value() {
        let entry = Entry::try_from("foo").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: None });
    }

    #[test]
    fn test_key_with_quoted_value() {
        let entry = Entry::try_from("foo=\"bar\"").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: Some("bar") });
    }

    #[test]
    fn test_key_with_quoted_value_and_spaces() {
        let entry = Entry::try_from("  foo  =  \"  bar baz  \"  ").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: Some("bar baz") });
    }

    #[test]
    fn test_key_with_unmatched_quotes() {
        let entry = Entry::try_from("foo=\"bar").unwrap();
        assert_eq!(entry, Entry { key: "foo", value: Some("\"bar") });
    }

    #[test]
    fn test_key_with_empty_value() {
        let result = Entry::try_from("foo=");
        assert!(matches!(result, Err(Error::InvalidInput)));
    }

    #[test]
    fn test_key_with_empty_quoted_value() {
        let result = Entry::try_from("foo=\"\"");
        assert!(matches!(result, Err(Error::InvalidInput)));
    }

    #[test]
    fn test_empty_input() {
        let result = Entry::try_from("");
        assert!(matches!(result, Err(Error::InvalidInput)));
    }

    #[test]
    fn test_input_with_only_spaces() {
        let result = Entry::try_from("    ");
        assert!(matches!(result, Err(Error::InvalidInput)));
    }

    #[test]
    fn test_input_with_empty_key() {
        let result = Entry::try_from("=bar");
        assert!(matches!(result, Err(Error::InvalidInput)));
    }
}
