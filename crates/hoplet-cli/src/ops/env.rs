//! Environment variable operations for CLI commands, adding stdin `KEY=-`
//! parsing on top of `hoplet_mcp::ops::env`.

use std::io::Read;

pub use hoplet_mcp::ops::env::{
    DiffKind, EnvDiffEntry, diff_env, format_dotenv, parse_dotenv, set_batch,
};

use crate::error::{CliError, CliResult};

/// Parses and validates every `KEY=VALUE` argument before any API call is sent.
///
/// Supports `KEY=-` (at most once) to read the value from stdin, trimming a
/// single trailing newline if present.
pub fn parse_pairs(pairs: &[String]) -> CliResult<Vec<(String, String)>> {
    let mut stdin_used = false;
    let mut out = Vec::with_capacity(pairs.len());
    for pair in pairs {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(CliError::message(format!("`{pair}` is not KEY=VALUE")));
        };
        if key.trim().is_empty() {
            return Err(CliError::message(format!(
                "`{pair}` has an empty variable name"
            )));
        }
        let resolved_val = if value == "-" {
            if stdin_used {
                return Err(CliError::message(
                    "only one variable can read its value from stdin (`KEY=-`)",
                ));
            }
            stdin_used = true;
            let mut buf = String::new();
            std::io::stdin().read_to_string(&mut buf)?;
            buf.trim_end_matches(['\r', '\n']).to_string()
        } else {
            value.to_string()
        };
        out.push((key.to_string(), resolved_val));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_and_rejects_bad_pairs() {
        let parsed = parse_pairs(&["FOO=bar=baz".into(), "EMPTY=".into()]).unwrap();
        assert_eq!(
            parsed,
            vec![
                ("FOO".into(), "bar=baz".into()),
                ("EMPTY".into(), "".into()),
            ]
        );
        assert!(parse_pairs(&["NO_EQUALS".into()]).is_err());
        assert!(parse_pairs(&["=val".into()]).is_err());
    }
}
